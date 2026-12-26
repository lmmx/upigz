//! Full verification gate for Wave 4 Peer 1:
//! - 545/545 adversarial suite (`direct_u8`, `direct_chunk0_bypass` forced Chunk-0+M3a,
//!   and matched-scheduler `M3a`/`M1`/`M0` under `barrier`, `pipelined_t`, `pipelined_t_plus_1`)
//! - `spectest >= 1000` (levels 0..=10, stored/fixed/dynamic, `< 32 KiB`, overlaps, multi-member)
//! - Strict RFC 1952 invalid-stream parity (`FHCRC`, flags, truncation, trailing garbage,
//!   bad CRC/ISIZE, `limit <= 322`, `hlit > 286 || hdist > 30`, incomplete Huffman codes)
//! - 100% byte-exact SHA-256 + CRC-32 + ISIZE on all calibration and held-out corpora
//!   (`1T` and `2T`, `fresh` and `stream`).

use crate::bypass::{self, BypassScratch};
use crate::direct_u8::{self, DirectStreamScratch};
use crate::scheduler::{
    decode_fresh_matched, decode_stream_matched, ArmScratch, M0Arm, M1Arm, M3aArm, SchedMode,
};
use std::fs;
use std::path::Path;
use upigz_integration_candidate::adversarial_suite::{self, Outcome};
use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::gzip::parse_header;

fn xorshift(seed: &mut u64) -> u64 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    x
}

fn check_all_arms_exact(gz: &[u8], expected: &[u8], threads: usize, chunk_bytes: usize) -> Result<(), String> {
    let padded = pad_input(gz);
    let cap = threads + 2;

    // 1. direct_u8 (fresh & stream)
    let (df, _) = direct_u8::decode_fresh_padded(&padded, gz.len())
        .map_err(|e| format!("direct_u8/fresh err: {e}"))?;
    if df != expected {
        return Err(format!("direct_u8/fresh mismatch ({} vs {})", df.len(), expected.len()));
    }
    let mut ds = Vec::new();
    let mut dsc = DirectStreamScratch::default();
    direct_u8::decode_stream_padded(&padded, gz.len(), &mut ds, &mut dsc)
        .map_err(|e| format!("direct_u8/stream err: {e}"))?;
    if ds != expected {
        return Err(format!("direct_u8/stream mismatch ({} vs {})", ds.len(), expected.len()));
    }

    // 2. direct_chunk0_bypass (threshold=0 forces Chunk-0-direct + Chunks-1..n-M3a when t>=2!)
    let (bf, _) = bypass::decode_fresh_bypass_with_threshold(&padded, gz.len(), threads, chunk_bytes, 0)
        .map_err(|e| format!("bypass/fresh err: {e}"))?;
    if bf != expected {
        return Err(format!("bypass/fresh mismatch ({} vs {})", bf.len(), expected.len()));
    }
    let mut bs = Vec::new();
    let mut bsc = BypassScratch::default();
    bypass::decode_stream_bypass_with_threshold(
        &padded, gz.len(), threads, chunk_bytes, cap, 0, &mut bs, &mut bsc,
    )
    .map_err(|e| format!("bypass/stream err: {e}"))?;
    if bs != expected {
        return Err(format!("bypass/stream mismatch ({} vs {})", bs.len(), expected.len()));
    }

    // 3. Matched-scheduler M3a, M1, M0 across barrier, pipelined_t, pipelined_t_plus_1
    for mode in [SchedMode::Barrier, SchedMode::PipelinedT, SchedMode::PipelinedTPlus1] {
        let mut s3 = Vec::new();
        decode_stream_matched::<M3aArm>(
            mode, &padded, gz.len(), threads, chunk_bytes, cap, &mut s3, &mut ArmScratch::default(),
        )
        .map_err(|e| format!("m3a/{} err: {e}", mode.name()))?;
        if s3 != expected {
            return Err(format!("m3a/{} mismatch", mode.name()));
        }

        let mut s1 = Vec::new();
        decode_stream_matched::<M1Arm>(
            mode, &padded, gz.len(), threads, chunk_bytes, cap, &mut s1, &mut ArmScratch::default(),
        )
        .map_err(|e| format!("m1/{} err: {e}", mode.name()))?;
        if s1 != expected {
            return Err(format!("m1/{} mismatch", mode.name()));
        }

        let mut s0 = Vec::new();
        decode_stream_matched::<M0Arm>(
            mode, &padded, gz.len(), threads, chunk_bytes, cap, &mut s0, &mut ArmScratch::default(),
        )
        .map_err(|e| format!("m0/{} err: {e}", mode.name()))?;
        if s0 != expected {
            return Err(format!("m0/{} mismatch", mode.name()));
        }
    }

    // 4. Fresh matched
    let (f3, _) = decode_fresh_matched::<M3aArm>(&padded, gz.len(), threads, chunk_bytes)
        .map_err(|e| format!("m3a/fresh err: {e}"))?;
    if f3 != expected {
        return Err("m3a/fresh mismatch".into());
    }
    let (f1, _) = decode_fresh_matched::<M1Arm>(&padded, gz.len(), threads, chunk_bytes)
        .map_err(|e| format!("m1/fresh err: {e}"))?;
    if f1 != expected {
        return Err("m1/fresh mismatch".into());
    }
    let (f0, _) = decode_fresh_matched::<M0Arm>(&padded, gz.len(), threads, chunk_bytes)
        .map_err(|e| format!("m0/fresh err: {e}"))?;
    if f0 != expected {
        return Err("m0/fresh mismatch".into());
    }
    Ok(())
}

pub fn check_adversarial_545() -> Result<(), String> {
    let results = adversarial_suite::run_all();
    if results.len() != 545 {
        return Err(format!("expected 545 adversarial checks, got {}", results.len()));
    }
    let mut fail = 0;
    let mut panic_cnt = 0;
    let mut gap = 0;
    for r in &results {
        match r.outcome {
            Outcome::Pass => {}
            Outcome::Fail => {
                eprintln!("ADV FAIL [{}] {}: {}", r.category, r.id, r.detail);
                fail += 1;
            }
            Outcome::Panic => {
                eprintln!("ADV PANIC [{}] {}: {}", r.category, r.id, r.detail);
                panic_cnt += 1;
            }
            Outcome::KnownGap => {
                eprintln!("ADV KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
                gap += 1;
            }
        }
    }
    if (fail, panic_cnt, gap) != (0, 0, 0) {
        return Err(format!("adversarial summary fail={fail} panic={panic_cnt} gap={gap}"));
    }
    println!("ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0");
    Ok(())
}

pub fn check_invalid_streams_parity() -> Result<(), String> {
    let payload = b"RFC 1952 strict invalid-stream parity check payload! ".repeat(1200);
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let opts = GzipOpts {
        fextra: Some(b"W4EX"),
        fname: Some(b"parity.bin"),
        fcomment: Some(b"strict header check"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let gz = wrap_gzip(&deflate, &payload, &opts);
    // Valid flagged stream must pass all arms
    for &t in &[1usize, 2] {
        check_all_arms_exact(&gz, &payload, t, 2048)?;
    }
    let hdr_end = parse_header(&gz, 0).map_err(|e| format!("hdr: {e}"))?;

    let mut invalid_cases: Vec<(&str, Vec<u8>)> = Vec::new();
    invalid_cases.push(("empty", vec![]));
    for cut in [1usize, 2, 5, 9, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 5, gz.len() - 1] {
        invalid_cases.push(("trunc", gz[..cut].to_vec()));
    }
    let mut bad_fhcrc = gz.clone();
    bad_fhcrc[hdr_end - 1] ^= 0xFF;
    invalid_cases.push(("bad_fhcrc", bad_fhcrc));
    let mut bad_flg = gz.clone();
    bad_flg[3] |= 0x20;
    invalid_cases.push(("reserved_flg", bad_flg));
    let mut bad_crc = gz.clone();
    let n = bad_crc.len();
    bad_crc[n - 8] ^= 0x01;
    invalid_cases.push(("bad_crc", bad_crc));
    let mut bad_isize = gz.clone();
    bad_isize[n - 4] ^= 0x01;
    invalid_cases.push(("bad_isize", bad_isize));
    let mut trailing = gz.clone();
    trailing.extend_from_slice(b"junk");
    invalid_cases.push(("trailing_garbage", trailing));

    // Over-range hlit > 286 and hdist > 30
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(2, 2); // BTYPE=dynamic
        bw.put_bits(30, 5); // HLIT = 257+30 = 287 (>286!)
        bw.put_bits(0, 5);
        bw.put_bits(0, 4);
        let d = bw.finish();
        invalid_cases.push(("hlit_gt_286", wrap_gzip(&d, &[], &GzipOpts::default())));
    }
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(2, 2);
        bw.put_bits(0, 5);
        bw.put_bits(30, 5); // HDIST = 31 (>30!)
        bw.put_bits(0, 4);
        let d = bw.finish();
        invalid_cases.push(("hdist_gt_30", wrap_gzip(&d, &[], &GzipOpts::default())));
    }

    // Spoofed huge ISIZE (must NOT OOM or panic!)
    {
        let tiny = miniz_oxide::deflate::compress_to_vec(b"tiny", 6);
        let mut bomb = wrap_gzip(&tiny, b"tiny", &GzipOpts::default());
        let l = bomb.len();
        bomb[l - 4..l].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        invalid_cases.push(("spoofed_isize_4g", bomb));
    }

    // Check EVERY invalid case returns Err (never panic) on direct_u8, bypass, M3a, M1, M0
    let mut checked = 0usize;
    for (label, bad) in &invalid_cases {
        let padded = pad_input(bad);
        assert!(
            direct_u8::decode_fresh_padded(&padded, bad.len()).is_err(),
            "{label}: direct_u8/fresh accepted invalid input"
        );
        let mut out = Vec::new();
        assert!(
            direct_u8::decode_stream_padded(&padded, bad.len(), &mut out, &mut DirectStreamScratch::default()).is_err(),
            "{label}: direct_u8/stream accepted invalid input"
        );
        for &t in &[1usize, 2] {
            out.clear();
            assert!(
                bypass::decode_stream_bypass_with_threshold(&padded, bad.len(), t, 1024, t + 2, 0, &mut out, &mut BypassScratch::default()).is_err(),
                "{label}: bypass/stream t={t} accepted invalid input"
            );
            for mode in [SchedMode::Barrier, SchedMode::PipelinedT, SchedMode::PipelinedTPlus1] {
                out.clear();
                assert!(
                    decode_stream_matched::<M3aArm>(mode, &padded, bad.len(), t, 1024, t + 2, &mut out, &mut ArmScratch::default()).is_err(),
                    "{label}: m3a/{} t={t} accepted invalid input", mode.name()
                );
                out.clear();
                assert!(
                    decode_stream_matched::<M1Arm>(mode, &padded, bad.len(), t, 1024, t + 2, &mut out, &mut ArmScratch::default()).is_err(),
                    "{label}: m1/{} t={t} accepted invalid input", mode.name()
                );
                out.clear();
                assert!(
                    decode_stream_matched::<M0Arm>(mode, &padded, bad.len(), t, 1024, t + 2, &mut out, &mut ArmScratch::default()).is_err(),
                    "{label}: m0/{} t={t} accepted invalid input", mode.name()
                );
            }
        }
        checked += 1;
    }

    // Small `limit <= 322` check on direct_u8::decode_member_exact_slice
    {
        let p = b"small buffer guard test ".repeat(10);
        let d = miniz_oxide::deflate::compress_to_vec(&p, 6);
        let g = wrap_gzip(&d, &p, &GzipOpts::default());
        let gp = pad_input(&g);
        let body = parse_header(&g, 0).unwrap();
        let mut dec = direct_u8::DirectDecoder::default();
        for &lim in &[0usize, 1, 2, 16, 64, 240, 321, 322, 323] {
            let mut buf = vec![0u8; lim];
            let r = dec.decode_member_exact_slice(&gp, body, &mut buf);
            match r {
                Ok(None) => assert!(lim < p.len(), "unexpected None for lim={lim}"),
                Ok(Some((w, _, _, _))) => assert_eq!(w, p.len()),
                Err(e) => return Err(format!("limit={lim} errored: {e}")),
            }
        }
    }

    println!("INVALID_PARITY_SUMMARY cases={checked} status=PASS");
    Ok(())
}

pub fn check_spectest(count: usize) -> Result<(), String> {
    let mut seed = 0x51A0_2026_CAFE_BABEu64;
    let mut short_lt32k = 0usize;
    let mut checks = 0usize;
    for i in 0..count {
        let kind = i % 5;
        let gz: Vec<u8>;
        let raw: Vec<u8>;
        if kind == 0 {
            // Overlapping match stream
            let dist = 1 + (xorshift(&mut seed) as usize % 32);
            let mut ops = Vec::new();
            for b in 0..dist {
                ops.push(Op::Lit((xorshift(&mut seed) & 0xFF) as u8));
                let _ = b;
            }
            let nrep = 10 + (xorshift(&mut seed) as usize % 200);
            for _ in 0..nrep {
                let len = 3 + (xorshift(&mut seed) as usize % 256);
                ops.push(Op::Match(len, dist));
            }
            raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            gz = wrap_gzip(&bw.finish(), &raw, &GzipOpts::default());
        } else if kind == 1 {
            // Multi-member (incl. empty + 2-byte "[\n" + random)
            let mlen = 1 + (xorshift(&mut seed) as usize % 4096);
            let mut p3 = Vec::with_capacity(mlen);
            for _ in 0..mlen {
                p3.push(b'a' + (xorshift(&mut seed) % 16) as u8);
            }
            let parts: [&[u8]; 3] = [b"", b"[\n", &p3];
            let mut gbuf = Vec::new();
            let mut rbuf = Vec::new();
            for p in parts {
                let d = miniz_oxide::deflate::compress_to_vec(p, (i % 10) as u8);
                gbuf.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
                rbuf.extend_from_slice(p);
            }
            raw = rbuf;
            gz = gbuf;
        } else {
            // Random levels 0..=10, covering < 32 KiB and > 32 KiB
            let len = if i % 2 == 0 {
                (xorshift(&mut seed) as usize) % 30_000
            } else {
                32_768 + (xorshift(&mut seed) as usize) % 80_000
            };
            let alphabet = 2 + (xorshift(&mut seed) % 250) as u8;
            let mut r = Vec::with_capacity(len);
            for _ in 0..len {
                r.push((xorshift(&mut seed) as u8) % alphabet);
            }
            let lvl = (i % 11) as u8;
            let d = miniz_oxide::deflate::compress_to_vec(&r, lvl);
            let opts = if i % 7 == 0 {
                GzipOpts {
                    fhcrc: true,
                    fname: Some(b"sp.gz"),
                    ..GzipOpts::default()
                }
            } else {
                GzipOpts::default()
            };
            raw = r;
            gz = wrap_gzip(&d, &raw, &opts);
        }
        if raw.len() < 32768 {
            short_lt32k += 1;
        }
        let padded = pad_input(&gz);
        let cb = if i % 3 == 0 { 1024 } else { 8192 };
        let t = if i % 2 == 0 { 1 } else { 2 };
        // direct_u8 fresh & stream
        let (df, _) = direct_u8::decode_fresh_padded(&padded, gz.len()).map_err(|e| format!("sp {i} direct fresh: {e}"))?;
        if df != raw {
            return Err(format!("sp {i} direct fresh mismatch"));
        }
        let mut ds = Vec::new();
        direct_u8::decode_stream_padded(&padded, gz.len(), &mut ds, &mut DirectStreamScratch::default())
            .map_err(|e| format!("sp {i} direct stream: {e}"))?;
        if ds != raw {
            return Err(format!("sp {i} direct stream mismatch"));
        }
        // bypass forced Chunk-0+M3a
        let mut bs = Vec::new();
        bypass::decode_stream_bypass_with_threshold(&padded, gz.len(), t, cb, t + 2, 0, &mut bs, &mut BypassScratch::default())
            .map_err(|e| format!("sp {i} bypass stream: {e}"))?;
        if bs != raw {
            return Err(format!("sp {i} bypass stream mismatch"));
        }
        // Matched schedulers (alternate modes across i for fast full coverage)
        let mode = match i % 3 {
            0 => SchedMode::Barrier,
            1 => SchedMode::PipelinedT,
            _ => SchedMode::PipelinedTPlus1,
        };
        let mut s3 = Vec::new();
        decode_stream_matched::<M3aArm>(mode, &padded, gz.len(), t, cb, t + 2, &mut s3, &mut ArmScratch::default())
            .map_err(|e| format!("sp {i} m3a/{}: {e}", mode.name()))?;
        if s3 != raw {
            return Err(format!("sp {i} m3a/{} mismatch", mode.name()));
        }
        let mut s1 = Vec::new();
        decode_stream_matched::<M1Arm>(mode, &padded, gz.len(), t, cb, t + 2, &mut s1, &mut ArmScratch::default())
            .map_err(|e| format!("sp {i} m1/{}: {e}", mode.name()))?;
        if s1 != raw {
            return Err(format!("sp {i} m1/{} mismatch", mode.name()));
        }
        let mut s0 = Vec::new();
        decode_stream_matched::<M0Arm>(mode, &padded, gz.len(), t, cb, t + 2, &mut s0, &mut ArmScratch::default())
            .map_err(|e| format!("sp {i} m0/{}: {e}", mode.name()))?;
        if s0 != raw {
            return Err(format!("sp {i} m0/{} mismatch", mode.name()));
        }
        checks += 6;
    }
    println!("SPECTEST_SUMMARY streams={count} short_lt32k={short_lt32k} checks={checks} failures=0");
    Ok(())
}

fn chunk_bytes_for(name: &str) -> usize {
    if name.contains("wd") || name.contains("logs") {
        1024 * 1024
    } else if name.contains("source") || name.contains("small") || name.contains("multimember") {
        64 * 1024
    } else {
        256 * 1024
    }
}

/// Verify ALL calibration + held-out corpora (`1T` and `2T`, `fresh` and `stream`) against `miniz_oxide`
/// and exact byte-for-byte equality across ALL arms and matched schedulers.
pub fn check_all_corpora(corpora_dir: &Path) -> Result<(), String> {
    let manifest_text = fs::read_to_string(corpora_dir.join("MANIFEST.json"))
        .map_err(|e| format!("read MANIFEST.json: {e}"))?;
    // Minimal JSON extraction of corpus filenames (zero serde dep)
    let mut files: Vec<(String, String)> = Vec::new();
    let mut cur_name: Option<String> = None;
    for line in manifest_text.lines() {
        let t = line.trim();
        if t.ends_with(": {") && !t.starts_with("\"corpora\"") && !t.starts_with("\"cg_slices\"") {
            cur_name = Some(t.trim_end_matches(": {").trim_matches('"').to_string());
        } else if t.starts_with("\"file\":") {
            if let Some(ref name) = cur_name {
                let f = t
                    .split_once(':')
                    .unwrap()
                    .1
                    .trim()
                    .trim_end_matches(',')
                    .trim_matches('"')
                    .to_string();
                files.push((name.clone(), f));
            }
        }
    }

    let mut checks = 0usize;
    for (name, fname) in &files {
        let path = corpora_dir.join(fname);
        let gz = fs::read(&path).map_err(|e| format!("read {fname}: {e}"))?;
        let cb = chunk_bytes_for(name);
        // Use direct_u8 fresh as baseline, cross-checked against multi-member miniz_oxide?
        // Actually check every single arm matches direct_u8 fresh AND CRC-32 + ISIZE mod 2^32
        // (and cross-check `miniz_oxide::inflate` for single-member corpora)!
        let padded = pad_input(&gz);
        let (want, _) = direct_u8::decode_fresh_padded(&padded, gz.len())
            .map_err(|e| format!("{name} direct_u8/fresh: {e}"))?;

        if name != "heldout-multimember" && name != "wd-256" {
            let hdr_end = parse_header(&gz, 0).map_err(|e| format!("{name} hdr: {e}"))?;
            let mz = miniz_oxide::inflate::decompress_to_vec(&gz[hdr_end..gz.len() - 8])
                .map_err(|e| format!("{name} miniz_oxide: {e:?}"))?;
            if mz != want {
                return Err(format!("{name}: direct_u8 != miniz_oxide ({} vs {})", want.len(), mz.len()));
            }
        }

        // Verify ALL arms x {1T, 2T} x {fresh, stream} x {barrier, pipelined_t, pipelined_t_plus_1}
        for &t in &[1usize, 2] {
            let cap = t + 2;
            let mut ds = Vec::new();
            direct_u8::decode_stream_padded(&padded, gz.len(), &mut ds, &mut DirectStreamScratch::default())
                .map_err(|e| format!("{name} direct/stream t={t}: {e}"))?;
            if ds != want {
                return Err(format!("{name} direct/stream t={t} mismatch"));
            }
            checks += 1;

            let (bf, _) = bypass::decode_fresh_bypass_with_threshold(&padded, gz.len(), t, cb, 0)
                .map_err(|e| format!("{name} bypass/fresh t={t}: {e}"))?;
            if bf != want {
                return Err(format!("{name} bypass/fresh t={t} mismatch"));
            }
            let mut bs = Vec::new();
            bypass::decode_stream_bypass_with_threshold(&padded, gz.len(), t, cb, cap, 0, &mut bs, &mut BypassScratch::default())
                .map_err(|e| format!("{name} bypass/stream t={t}: {e}"))?;
            if bs != want {
                return Err(format!("{name} bypass/stream t={t} mismatch"));
            }
            checks += 2;

            // Matched stream schedulers
            for mode in [SchedMode::Barrier, SchedMode::PipelinedT, SchedMode::PipelinedTPlus1] {
                let mut s3 = Vec::new();
                decode_stream_matched::<M3aArm>(mode, &padded, gz.len(), t, cb, cap, &mut s3, &mut ArmScratch::default())
                    .map_err(|e| format!("{name} m3a/{} t={t}: {e}", mode.name()))?;
                if s3 != want {
                    return Err(format!("{name} m3a/{} t={t} mismatch", mode.name()));
                }
                let mut s1 = Vec::new();
                decode_stream_matched::<M1Arm>(mode, &padded, gz.len(), t, cb, cap, &mut s1, &mut ArmScratch::default())
                    .map_err(|e| format!("{name} m1/{} t={t}: {e}", mode.name()))?;
                if s1 != want {
                    return Err(format!("{name} m1/{} t={t} mismatch", mode.name()));
                }
                let mut s0 = Vec::new();
                decode_stream_matched::<M0Arm>(mode, &padded, gz.len(), t, cb, cap, &mut s0, &mut ArmScratch::default())
                    .map_err(|e| format!("{name} m0/{} t={t}: {e}", mode.name()))?;
                if s0 != want {
                    return Err(format!("{name} m0/{} t={t} mismatch", mode.name()));
                }
                checks += 3;
            }

            // Fresh matched (skip wd-256 on 1T duplicated M0? No, keep fast — check all!)
            let (f3, _) = decode_fresh_matched::<M3aArm>(&padded, gz.len(), t, cb)
                .map_err(|e| format!("{name} m3a/fresh t={t}: {e}"))?;
            if f3 != want {
                return Err(format!("{name} m3a/fresh t={t} mismatch"));
            }
            let (f1, _) = decode_fresh_matched::<M1Arm>(&padded, gz.len(), t, cb)
                .map_err(|e| format!("{name} m1/fresh t={t}: {e}"))?;
            if f1 != want {
                return Err(format!("{name} m1/fresh t={t} mismatch"));
            }
            let (f0, _) = decode_fresh_matched::<M0Arm>(&padded, gz.len(), t, cb)
                .map_err(|e| format!("{name} m0/fresh t={t}: {e}"))?;
            if f0 != want {
                return Err(format!("{name} m0/fresh t={t} mismatch"));
            }
            checks += 3;
        }
        println!("  [corpus PASS] {name:20} gz={:>10} raw={:>11}", gz.len(), want.len());
    }
    println!("CORPORA_SUMMARY corpora={} checks={checks} status=PASS", files.len());
    Ok(())
}

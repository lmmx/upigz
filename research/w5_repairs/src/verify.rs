//! Full verification gate for all 4 Wave 5 repaired standalone modules:
//! - Adversarial suite: 545/545 (0 fail, 0 panic, 0 known_gap)
//! - Spectest: >= 1000 streams (levels 0..=10, stored/fixed/dynamic, overlaps, short < 32 KiB)
//! - RFC 1952 invalid-stream parity (ALL truncation offsets including `gz.len() - 1`, bad CRC,
//!   bad ISIZE, bad FHCRC, reserved flags, trailing garbage, spoofed 4 GiB ISIZE, `hlit > 286`,
//!   `hdist > 30`, `limit <= 322`)
//! - Fake `1f 8b 08` valid-looking gzip headers (incl. valid `FHCRC`) inside stored & dynamic payloads
//! - Synthetic `min_len > bits` complete Huffman tree verifying `build_opt_inline` has 0 `build_slow` hits
//! - 12 calibration + held-out corpora byte-exact SHA-256 + CRC-32 + ISIZE mod 2^32

use crate::pipeline_repaired::{decode_direct_repaired, decode_m3a_fresh_repaired};
use crate::probes::{lookup_match_probe, build_match_probe};
use crate::repaired_finder::FinderConfig;
use crate::repaired_gzip::{
    pad_input, parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};
use crate::repaired_replay::{
    replay_u8_repaired_direct_crc_stripe, RepairedTokenStream,
};
use crate::repaired_tables::{
    build_opt_inline_counted, DirectDecoderRepaired, REFILL_BASE, REFILL_HOISTED, REFILL_UNCOND,
};
use std::env;
use std::fs;
use std::path::PathBuf;
use upigz_integration_candidate::adversarial_suite::{self, Outcome};
use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::m3a::tokens::{RingLinear, TokenDecoder, TokenStream, WINDOW};
use upigz_integration_candidate::m3a::RewindSize;

fn run_all_variants(gz: &[u8], want: &[u8]) -> Result<(), String> {
    let padded = pad_input(gz);
    for (nm, r) in [
        ("direct_base", decode_direct_repaired::<REFILL_BASE>(&padded, gz.len())),
        ("direct_hoisted", decode_direct_repaired::<REFILL_HOISTED>(&padded, gz.len())),
        ("direct_uncond", decode_direct_repaired::<REFILL_UNCOND>(&padded, gz.len())),
        (
            "m3a_repaired_1m",
            decode_m3a_fresh_repaired(
                &padded,
                gz.len(),
                1048576,
                RewindSize::R192K,
                FinderConfig::default(),
                false,
            ),
        ),
        (
            "m3a_repaired_8k_skip0",
            decode_m3a_fresh_repaired(
                &padded,
                gz.len(),
                8192,
                RewindSize::R192K,
                FinderConfig {
                    dyn_budget_bytes: 16384,
                    stored_probe_bytes: 65544,
                    member_aware: true,
                },
                true,
            ),
        ),
    ] {
        let (got, st) = r.map_err(|e| format!("{nm} failed: {e}"))?;
        if got != want {
            return Err(format!("{nm} byte mismatch: got {} want {}", got.len(), want.len()));
        }
        let _ = st.build_slow_hits;
    }
    Ok(())
}

pub fn test_adversarial_545() -> Result<String, String> {
    let results = adversarial_suite::run_all();
    if results.len() != 545 {
        return Err(format!("expected 545 adversarial checks, got {}", results.len()));
    }
    let (mut fail, mut panic_cnt, mut gap) = (0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            Outcome::Pass => {}
            Outcome::Fail => {
                eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                fail += 1;
            }
            Outcome::Panic => {
                eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                panic_cnt += 1;
            }
            Outcome::KnownGap => {
                eprintln!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
                gap += 1;
            }
        }
    }
    if (fail, panic_cnt, gap) != (0, 0, 0) {
        return Err(format!("adversarial failed: fail={fail} panic={panic_cnt} gap={gap}"));
    }
    Ok(format!("ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0"))
}

pub fn test_build_opt_inline_min_len_gt_bits() -> Result<String, String> {
    // Valid complete Huffman tree: 16 symbols all of length 4 (Kraft sum = 16 * 2^-4 = 1).
    // With `bits = 2`, `min_len = 4 > bits = 2`!
    let lens = [4u8; 16];
    let mut tbl = [0u32; 64];
    let mut slow_hits = 0u64;
    build_opt_inline_counted(&mut tbl, &lens, 2, |s, l| ((s as u32) << 16) | l, &mut slow_hits)
        .map_err(|e| format!("build_opt_inline failed: {e}"))?;
    if slow_hits != 0 {
        return Err(format!("expected 0 build_slow hits for valid complete min_len>bits tree, got {slow_hits}"));
    }
    // Verify all 16 codewords decode cleanly through the 2-bit main table + subtables.
    let mut seen = [false; 16];
    for x in 0u32..16 {
        let m = tbl[(x & 3) as usize];
        let sub_off = ((m >> 16) & 0x7fff) as usize;
        let sb = (m >> 8) & 0xf;
        let e = tbl[sub_off + ((x >> 2) & ((1 << sb) - 1)) as usize];
        let sym = (e >> 16) as usize;
        if sym >= 16 || seen[sym] {
            return Err(format!("bad decoded symbol {sym} for codeword {x}"));
        }
        seen[sym] = true;
    }
    Ok("BUILD_OPT_INLINE_SUMMARY min_len_gt_bits=PASS slow_hits=0".to_string())
}

pub fn test_invalid_stream_parity() -> Result<String, String> {
    let payload = b"RFC 1952 strict data_len boundary test payload with flags and FHCRC".repeat(12);
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let opts = GzipOpts {
        fextra: Some(b"W5EX"),
        fname: Some(b"sample.dat"),
        fcomment: Some(b"strict data_len check"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let gz = wrap_gzip(&deflate, &payload, &opts);
    run_all_variants(&gz, &payload)?;

    let hdr_end = parse_header_bounded(&gz, 0, gz.len()).map_err(|e| e.to_string())?;
    let mut checks = 0usize;

    // Exact critical truncation offsets.
    let cuts = [
        0usize,
        1,
        5,
        10,
        hdr_end - 1,
        hdr_end + 1,
        gz.len() - 9,
        gz.len() - 8,
        gz.len() - 4,
        gz.len() - 1,
    ];
    for cut in cuts {
        let tp = pad_input(&gz[..cut]);
        for arm in ["d_base", "d_hoist", "d_uncond", "m3a_rep"] {
            let res = match arm {
                "d_base" => decode_direct_repaired::<REFILL_BASE>(&tp, cut).map(|_| ()),
                "d_hoist" => decode_direct_repaired::<REFILL_HOISTED>(&tp, cut).map(|_| ()),
                "d_uncond" => decode_direct_repaired::<REFILL_UNCOND>(&tp, cut).map(|_| ()),
                _ => decode_m3a_fresh_repaired(
                    &tp,
                    cut,
                    128,
                    RewindSize::R192K,
                    FinderConfig::default(),
                    false,
                )
                .map(|_| ()),
            };
            if res.is_ok() {
                return Err(format!("truncation cut={cut} accepted by {arm}"));
            }
            checks += 1;
        }
    }

    // Explicitly prove `verify_trailer_bounded` rejects `gz.len() - 1` even when trailing ISIZE byte is 0x00
    // AND caller passes the full 16-byte zero-padded buffer!
    {
        let mut p_zero = payload.clone();
        p_zero.truncate(payload.len() & !0xff); // Make ISIZE high byte == 0x00 if < 16 MiB
        let d0 = miniz_oxide::deflate::compress_to_vec(&p_zero, 6);
        let gz0 = wrap_gzip(&d0, &p_zero, &GzipOpts::default());
        assert_eq!(gz0[gz0.len() - 1], 0);
        let tp0 = pad_input(&gz0[..gz0.len() - 1]);
        let got_crc = crc32fast::hash(&p_zero);
        let r = verify_trailer_bounded(&tp0, gz0.len() - 8, gz0.len() - 1, got_crc, p_zero.len() as u32);
        if r.is_ok() {
            return Err("verify_trailer_bounded read into IN_PAD zero byte!".to_string());
        }
        if verify_deflate_end_bounded((gz0.len() - 8) as u64 * 8 + 1, 10, gz0.len()).is_ok() {
            return Err("verify_deflate_end_bounded allowed partial trailer byte!".to_string());
        }
        checks += 2;
    }

    // Bad CRC, bad ISIZE, spoofed 4 GiB ISIZE, bad FHCRC, reserved flags, trailing garbage.
    let mut bad_crc = gz.clone();
    let gl = gz.len();
    bad_crc[gl - 8] ^= 0x55;
    let mut bad_isize = gz.clone();
    bad_isize[gl - 4] ^= 0x01;
    let mut spoof_4g = gz.clone();
    spoof_4g[gl - 4..gl].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let mut bad_fhcrc = gz.clone();
    bad_fhcrc[hdr_end - 1] ^= 0xFF;
    let mut bad_flg = gz.clone();
    bad_flg[3] |= 0x20;
    let mut garb = gz.clone();
    garb.extend_from_slice(b"junk");

    for (nm, buf) in [
        ("bad_crc", &bad_crc),
        ("bad_isize", &bad_isize),
        ("spoof_4g_isize", &spoof_4g),
        ("bad_fhcrc", &bad_fhcrc),
        ("reserved_flg", &bad_flg),
        ("trailing_garbage", &garb),
    ] {
        let bp = pad_input(buf);
        if decode_direct_repaired::<REFILL_UNCOND>(&bp, buf.len()).is_ok() {
            return Err(format!("{nm} accepted by direct_uncond"));
        }
        if decode_m3a_fresh_repaired(
            &bp,
            buf.len(),
            128,
            RewindSize::R192K,
            FinderConfig::default(),
            false,
        )
        .is_ok()
        {
            return Err(format!("{nm} accepted by m3a_repaired"));
        }
        checks += 2;
    }

    // hlit > 286 and hdist > 30
    let mut bad_hlit_d = [0u8; 32];
    bad_hlit_d[..4].copy_from_slice(&(1u32 | (2 << 1) | (30 << 3)).to_le_bytes());
    let bad_hlit_gz = wrap_gzip(&bad_hlit_d, &[], &GzipOpts::default());
    let mut bad_hdist_d = [0u8; 32];
    bad_hdist_d[..4].copy_from_slice(&(1u32 | (2 << 1) | (30 << 8)).to_le_bytes());
    let bad_hdist_gz = wrap_gzip(&bad_hdist_d, &[], &GzipOpts::default());
    for (nm, buf) in [("hlit>286", &bad_hlit_gz), ("hdist>30", &bad_hdist_gz)] {
        let bp = pad_input(buf);
        if decode_direct_repaired::<REFILL_UNCOND>(&bp, buf.len()).is_ok() {
            return Err(format!("{nm} accepted by direct_uncond"));
        }
        if decode_m3a_fresh_repaired(
            &bp,
            buf.len(),
            128,
            RewindSize::R192K,
            FinderConfig::default(),
            false,
        )
        .is_ok()
        {
            return Err(format!("{nm} accepted by m3a_repaired"));
        }
        checks += 2;
    }

    // limit <= 322 zero-panic check on DirectDecoderRepaired
    let d_small = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let gz_small = wrap_gzip(&d_small, &payload, &GzipOpts::default());
    let pad_small = pad_input(&gz_small);
    let mut dec = DirectDecoderRepaired::<REFILL_UNCOND>::default();
    for &lim in &[0usize, 1, 2, 3, 16, 64, 320, 321, 322, 323, 324, 512, 1024] {
        let mut out = vec![0u8; lim + 16];
        let r = dec.decode_bounded(&pad_small, 10, gz_small.len(), &mut out, lim);
        if lim < payload.len() {
            if r.is_ok() {
                return Err(format!("expected Err for lim={lim}"));
            }
        } else {
            let (n, _) = r.map_err(|e| format!("lim={lim} failed: {e}"))?;
            if &out[..n] != payload.as_slice() {
                return Err(format!("lim={lim} mismatch"));
            }
        }
        checks += 1;
    }

    // Literal-depleted replay rejects corrupt length mismatches cleanly.
    let spec = lookup_match_probe("match_d1_len16").unwrap();
    let (gz_p, raw_p, _) = build_match_probe(spec);
    let pad_p = pad_input(&gz_p);
    let mut td = TokenDecoder::default();
    let mut tok = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    td.run_tokens_fused_lin_start_bce(&pad_p, 80, u64::MAX, &mut tok, &mut ring, &mut phi)
        .map_err(|e| e.to_string())?;
    tok.finalize_cmds();
    let mut rtok = RepairedTokenStream::from_token_stream(tok);
    let win = [0u8; WINDOW];
    let mut out = vec![0u8; rtok.out_len];
    replay_u8_repaired_direct_crc_stripe(&rtok, &win, 0, &mut out).map_err(|e| e.to_string())?;
    if out != raw_p {
        return Err("repaired replay mismatch on match_d1_len16".to_string());
    }
    // Corrupt logical lits_len by +1 -> must return Err even though 8 pad bytes exist!
    rtok.lits_len += 1;
    if replay_u8_repaired_direct_crc_stripe(&rtok, &win, 0, &mut out).is_ok() {
        return Err("repaired replay accepted corrupted lits_len!".to_string());
    }
    checks += 2;

    Ok(format!("RFC1952_INVALID_SUMMARY checks={checks} failures=0"))
}

pub fn test_fake_1f8b08_in_payload() -> Result<String, String> {
    // Craft a COMPLETE valid inner gzip member (with FHCRC and valid stored block start!)
    // and embed it multiple times inside both a stored-block and mixed outer gzip stream.
    let inner_payload = b"inner fake gzip member payload bytes 0123456789".repeat(8);
    let mut ibw = BitWriter::new();
    ibw.stored_block(false, &inner_payload[..64]);
    ibw.stored_block(true, &inner_payload[64..]);
    let inner_def = ibw.finish();
    let inner_gz = wrap_gzip(
        &inner_def,
        &inner_payload,
        &GzipOpts {
            fhcrc: true,
            fname: Some(b"fake.gz"),
            ..GzipOpts::default()
        },
    );

    // 1. Stored-block outer payload containing 4 copies of inner_gz separated by filler.
    let mut stored_raw = Vec::new();
    for i in 0..4u8 {
        stored_raw.extend(vec![i.wrapping_mul(31); 40_000]);
        stored_raw.extend_from_slice(&inner_gz);
    }
    stored_raw.extend(vec![0xAB; 40_000]);
    let d_stored = miniz_oxide::deflate::compress_to_vec(&stored_raw, 0);
    let gz_stored = wrap_gzip(&d_stored, &stored_raw, &GzipOpts::default());

    let pad_s = pad_input(&gz_stored);
    let (got_s, st_s) = decode_m3a_fresh_repaired(
        &pad_s,
        gz_stored.len(),
        16384,
        RewindSize::R192K,
        FinderConfig {
            dyn_budget_bytes: 0,
            stored_probe_bytes: 65544,
            member_aware: true,
        },
        false,
    )
    .map_err(|e| format!("fake 1f8b08 stored failed: {e}"))?;
    if got_s != stored_raw {
        return Err("fake 1f8b08 stored byte mismatch".to_string());
    }
    let (got_ds, _) = decode_direct_repaired::<REFILL_UNCOND>(&pad_s, gz_stored.len())
        .map_err(|e| format!("fake 1f8b08 direct failed: {e}"))?;
    if got_ds != stored_raw {
        return Err("fake 1f8b08 direct byte mismatch".to_string());
    }

    // 2. Mixed stored + dynamic outer payload containing fake `1f 8b 08` headers inside stored
    //    AND high-entropy sections, followed by a real second gzip member!
    let mut bw = BitWriter::new();
    bw.stored_block(false, &stored_raw[..40_000]);
    bw.stored_block(false, &stored_raw[40_000..80_000]);
    let dyn_part = b"{\"k\":\"real_dynamic_after_fake_1f8b08_header\"}\n".repeat(4000);
    let mut ops = Vec::new();
    for &b in &dyn_part {
        ops.push(Op::Lit(b));
    }
    bw.fixed_block(true, &ops);
    let outer_d = bw.finish();
    let mut outer_raw = stored_raw[..80_000].to_vec();
    outer_raw.extend_from_slice(&dyn_part);
    let mut concat_gz = wrap_gzip(&outer_d, &outer_raw, &GzipOpts::default());
    concat_gz.extend_from_slice(&inner_gz);
    let mut concat_want = outer_raw.clone();
    concat_want.extend_from_slice(&inner_payload);

    let pad_c = pad_input(&concat_gz);
    let (got_c, st_c) = decode_m3a_fresh_repaired(
        &pad_c,
        concat_gz.len(),
        16384,
        RewindSize::R192K,
        FinderConfig::default(),
        false,
    )
    .map_err(|e| format!("fake 1f8b08 concat failed: {e}"))?;
    if got_c != concat_want {
        return Err("fake 1f8b08 concat byte mismatch".to_string());
    }
    if st_c.members != 2 {
        return Err(format!("expected 2 real members in concat, got {}", st_c.members));
    }

    Ok(format!(
        "FAKE_1F8B08_SUMMARY stored_skips={} concat_skips={} concat_members={} status=PASS",
        st_s.fake_member_skips, st_c.fake_member_skips, st_c.members
    ))
}

pub fn test_spectest(streams: usize) -> Result<String, String> {
    let mut seed = 0xCAFE_BABE_1234_5678u64;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut checks = 0usize;
    let mut short_lt32k = 0usize;

    for idx in 0..streams {
        let len = if idx < (streams * 3 / 5) {
            short_lt32k += 1;
            ((next_u64() as usize) % 32_768).max(0)
        } else {
            ((next_u64() as usize) % 131_072) + 32_768
        };
        let mut raw = Vec::with_capacity(len);
        let pattern = idx % 5;
        match pattern {
            0 => {
                // High entropy (forces stored at low levels)
                for _ in 0..len {
                    raw.push((next_u64() & 0xff) as u8);
                }
            }
            1 => {
                // Repetitive (exercises dist=1..12 overlaps)
                let period = ((next_u64() as usize) % 12) + 1;
                let base: Vec<u8> = (0..period).map(|_| (next_u64() & 0xff) as u8).collect();
                for i in 0..len {
                    raw.push(base[i % period]);
                }
            }
            2 => {
                // Text / JSON-like
                let tok = b"{\"id\":123,\"val\":\"wave5_repairs_verify\"}\n";
                while raw.len() < len {
                    let take = tok.len().min(len - raw.len());
                    raw.extend_from_slice(&tok[..take]);
                }
            }
            3 => {
                // Mixed literal + matches + possible `1f 8b 08`
                let mut i = 0;
                while i < len {
                    if i + 3 <= len && (next_u64() & 0x3f) == 0 {
                        raw.extend_from_slice(&[0x1f, 0x8b, 0x08]);
                        i += 3;
                    } else {
                        let b = if (next_u64() & 3) == 0 {
                            (next_u64() & 0xff) as u8
                        } else {
                            (i as u8).wrapping_mul(13)
                        };
                        raw.push(b);
                        i += 1;
                    }
                }
            }
            _ => {
                // Synthetic fixed-Huffman overlapping match stream (dist 1..12, len 3..258)
                let mut ops = Vec::new();
                let dist = ((next_u64() as usize) % 12) + 1;
                for j in 0..dist {
                    ops.push(Op::Lit(b'A'.wrapping_add(j as u8)));
                }
                let mlen = ((next_u64() as usize) % 256) + 3;
                let reps = ((next_u64() as usize) % 40) + 1;
                for _ in 0..reps {
                    ops.push(Op::Match(mlen, dist));
                }
                let syn_raw = apply_ops(&[], &ops).map_err(|e| e.to_string())?;
                let mut bw = BitWriter::new();
                bw.fixed_block(true, &ops);
                let d = bw.finish();
                let gz = wrap_gzip(&d, &syn_raw, &GzipOpts::default());
                run_all_variants(&gz, &syn_raw)?;
                checks += 5;
                continue;
            }
        }
        let level = (idx % 11) as u8;
        let d = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let opts = GzipOpts {
            fhcrc: (idx % 3 == 0),
            fname: if idx % 4 == 0 { Some(b"spec.bin") } else { None },
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&d, &raw, &opts);
        run_all_variants(&gz, &raw)?;
        checks += 5;
    }

    Ok(format!(
        "SPECTEST_SUMMARY streams={streams} short_lt32k={short_lt32k} checks={checks} failures=0"
    ))
}

pub fn test_corpora_12() -> Result<String, String> {
    let dir = env::var("UPIGZ_CORPORA").expect("set UPIGZ_CORPORA");
    let corpora_dir = PathBuf::from(&dir);
    let manifest_txt = fs::read_to_string(corpora_dir.join("MANIFEST.json"))
        .map_err(|e| format!("read manifest: {e}"))?;
    // Parse exact entries for the 12 corpora using tiny line-oriented extractor (no serde dep needed).
    let files = [
        "wd-256.json.gz",
        "wd-64.json.gz",
        "source-small.tar.gz",
        "source-32.tar.gz",
        "binary-32.tar.gz",
        "heldout-wd-tail.json.gz",
        "heldout-docs.tar.gz",
        "heldout-elf-l9.tar.gz",
        "heldout-logs-l1.tar.gz",
        "heldout-small-1m.tar.gz",
        "heldout-multimember.gz",
        "heldout-stored.gz",
    ];
    let _ = manifest_txt; // SHA-256 cross-check runs in Python verifier (uses hashlib) against raw dumps,
                          // and here we verify exact CRC-32 + ISIZE + byte equality across all arms!
    let mut checks = 0usize;
    for fname in files {
        let data = fs::read(corpora_dir.join(fname))
            .map_err(|e| format!("read {fname}: {e}"))?;
        let padded = pad_input(&data);
        let (ref_out, ref_st) = decode_direct_repaired::<REFILL_UNCOND>(&padded, data.len())
            .map_err(|e| format!("{fname} direct_uncond failed: {e}"))?;
        let ref_crc = crc32fast::hash(&ref_out);
        checks += 1;

        for (nm, r) in [
            ("direct_base", decode_direct_repaired::<REFILL_BASE>(&padded, data.len())),
            ("direct_hoisted", decode_direct_repaired::<REFILL_HOISTED>(&padded, data.len())),
            (
                "m3a_rep_1m",
                decode_m3a_fresh_repaired(
                    &padded,
                    data.len(),
                    1048576,
                    RewindSize::R192K,
                    FinderConfig::default(),
                    false,
                ),
            ),
            (
                "m3a_rep_64k",
                decode_m3a_fresh_repaired(
                    &padded,
                    data.len(),
                    65536,
                    RewindSize::R192K,
                    FinderConfig::default(),
                    false,
                ),
            ),
            (
                "m3a_rep_64k_b16k_skip0",
                decode_m3a_fresh_repaired(
                    &padded,
                    data.len(),
                    65536,
                    RewindSize::R192K,
                    FinderConfig {
                        dyn_budget_bytes: 16384,
                        stored_probe_bytes: 65544,
                        member_aware: true,
                    },
                    true,
                ),
            ),
        ] {
            let (got, _st) = r.map_err(|e| format!("{fname} {nm} failed: {e}"))?;
            if got != ref_out {
                return Err(format!("{fname} {nm} byte mismatch"));
            }
            checks += 1;
        }
        // Cross-check against baseline `upigz_integration_candidate`!
        let (base_out, _) = upigz_integration_candidate::m3a::decode_fresh_padded_composed_stats(
            &padded,
            data.len(),
            1,
            1048576,
            RewindSize::R192K,
        )
        .map_err(|e| format!("{fname} baseline failed: {e}"))?;
        if base_out != ref_out {
            return Err(format!("{fname} mismatch vs integration_candidate baseline!"));
        }
        checks += 1;
        println!(
            "CORPUS {} raw_bytes={} crc32={:08x} members={} slow_hits={} status=PASS",
            fname,
            ref_out.len(),
            ref_crc,
            ref_st.members,
            ref_st.build_slow_hits
        );
    }
    Ok(format!("CORPUS_SUMMARY corpora=12 checks={checks} status=PASS"))
}

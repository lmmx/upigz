#![forbid(unsafe_code)]
//! Deep adversarial, edge-case, RFC 1952 parity, and panic-freedom stress suite
//! auditing `upigz_w5_candidate` across all 5 Wave 5 arms.

use std::panic::{catch_unwind, AssertUnwindSafe};
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_w5_candidate::highthread::pipeline::{decode_fresh_w5, decode_stream_pipelined_w5, W5StreamScratch};
use upigz_w5_candidate::highthread::tokens::RewindSize;
use upigz_w5_candidate::lowthread::decoupled_spsc_2t::{
    decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, LITS_16K,
};
use upigz_w5_candidate::lowthread::direct_1t::{
    bomb_safe_prealloc_cap, decode_stream_l4_ring, L4_RING_128K, L4_RING_192K,
};
use upigz_w5_candidate::lowthread::sha256::sha256_hex;
use upigz_w5_candidate::lowthread::split_direct_2t::{
    decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
    SplitStreamScratch,
};
use upigz_w5_candidate::repairs::repaired_finder::{find_chunks_repaired, FinderConfig};
use upigz_w5_candidate::{
    pad_input, run_fresh, run_stream, Arm, CandidatePools, W5_BYPASS_B2_BYTES,
};

use crate::deflate_gen::{
    make_bad_dynamic_counts, make_bad_lit_tree, make_bad_precode,
    make_literal_only_dynamic_all_zero_dist, put_fixed_lit, put_fixed_match, wrap_gz,
    wrap_gz_custom_trailer, wrap_gz_with_flg, write_stored_block, BitW, Rng,
};

pub const ALL_W5_ARMS: [Arm; 5] = [
    Arm::W5Candidate,
    Arm::W5Direct1t,
    Arm::W5SplitDirect2t,
    Arm::W5DecoupledSpsc2t,
    Arm::W5HighThread,
];

/// Assert exact byte equality & SHA-256 across all 5 W5 arms (`fresh` & `stream`, `t=1,2,4`).
pub fn assert_all_w5_arms_exact(label: &str, gz: &[u8], expected: &[u8], chunk_bytes: usize) {
    let padded = pad_input(gz);
    let want_sha = sha256_hex(expected);
    for arm in ALL_W5_ARMS {
        let threads_list: &[usize] = match arm {
            Arm::W5Direct1t => &[1],
            Arm::W5SplitDirect2t | Arm::W5DecoupledSpsc2t => &[2],
            Arm::W5Candidate | Arm::W5HighThread => &[1, 2, 4],
            _ => &[1],
        };
        for &t in threads_list {
            let (out, n) = run_fresh(arm, &padded, gz.len(), t, chunk_bytes)
                .unwrap_or_else(|e| panic!("{label} {} fresh t={t} failed: {e}", arm.name()));
            assert_eq!(n as usize, expected.len(), "{label} {} fresh len", arm.name());
            assert_eq!(
                out.len(),
                expected.len(),
                "{label} {} fresh vec len",
                arm.name()
            );
            assert_eq!(
                sha256_hex(&out),
                want_sha,
                "{label} {} fresh sha mismatch",
                arm.name()
            );

            let mut sout = Vec::new();
            let mut pools = CandidatePools::default();
            let sn = run_stream(arm, &padded, gz.len(), t, chunk_bytes, &mut sout, &mut pools)
                .unwrap_or_else(|e| panic!("{label} {} stream t={t} failed: {e}", arm.name()));
            assert_eq!(
                sn as usize,
                expected.len(),
                "{label} {} stream len",
                arm.name()
            );
            assert_eq!(
                sout.len(),
                expected.len(),
                "{label} {} stream vec len",
                arm.name()
            );
            assert_eq!(
                sha256_hex(&sout),
                want_sha,
                "{label} {} stream sha mismatch",
                arm.name()
            );
        }
    }
}

/// Assert every W5 arm returns a clean `Err(...)` (zero panics!) across `fresh` & `stream`.
/// Returns number of arm-mode checks executed.
pub fn assert_all_w5_arms_err_no_panic(label: &str, gz: &[u8], chunk_bytes: usize) -> usize {
    let padded = pad_input(gz);
    let mut checks = 0usize;
    for arm in ALL_W5_ARMS {
        let threads_list: &[usize] = match arm {
            Arm::W5Direct1t => &[1],
            Arm::W5SplitDirect2t | Arm::W5DecoupledSpsc2t => &[2],
            Arm::W5Candidate | Arm::W5HighThread => &[1, 2, 4],
            _ => &[1],
        };
        for &t in threads_list {
            let pf = catch_unwind(AssertUnwindSafe(|| {
                run_fresh(arm, &padded, gz.len(), t, chunk_bytes)
            }));
            match pf {
                Ok(Err(_)) => {}
                Ok(Ok((o, n))) => panic!(
                    "{label} {} fresh t={t}: expected Err, got Ok(len={}, n={n})",
                    arm.name(),
                    o.len()
                ),
                Err(_) => panic!("{label} {} fresh t={t}: PANICKED!", arm.name()),
            }
            checks += 1;

            let ps = catch_unwind(AssertUnwindSafe(|| {
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                run_stream(arm, &padded, gz.len(), t, chunk_bytes, &mut sout, &mut pools)
            }));
            match ps {
                Ok(Err(_)) => {}
                Ok(Ok(n)) => panic!(
                    "{label} {} stream t={t}: expected Err, got Ok(n={n})",
                    arm.name()
                ),
                Err(_) => panic!("{label} {} stream t={t}: PANICKED!", arm.name()),
            }
            checks += 1;
        }
    }
    checks
}

/// Probe a malformed case across all 5 W5 arms and return `(panics, oks, errs)` without aborting.
pub fn probe_malformed_arms(gz: &[u8], chunk_bytes: usize) -> (usize, usize, usize) {
    let padded = pad_input(gz);
    let (mut panics, mut oks, mut errs) = (0usize, 0usize, 0usize);
    for arm in ALL_W5_ARMS {
        let threads_list: &[usize] = match arm {
            Arm::W5Direct1t => &[1],
            Arm::W5SplitDirect2t | Arm::W5DecoupledSpsc2t => &[2],
            Arm::W5Candidate | Arm::W5HighThread => &[1, 2, 4],
            _ => &[1],
        };
        for &t in threads_list {
            match catch_unwind(AssertUnwindSafe(|| {
                run_fresh(arm, &padded, gz.len(), t, chunk_bytes)
            })) {
                Ok(Err(_)) => errs += 1,
                Ok(Ok(_)) => oks += 1,
                Err(_) => panics += 1,
            }
            match catch_unwind(AssertUnwindSafe(|| {
                let mut sout = Vec::new();
                let mut pools = CandidatePools::default();
                run_stream(arm, &padded, gz.len(), t, chunk_bytes, &mut sout, &mut pools)
            })) {
                Ok(Err(_)) => errs += 1,
                Ok(Ok(_)) => oks += 1,
                Err(_) => panics += 1,
            }
        }
    }
    (panics, oks, errs)
}

// ---------------------------------------------------------------------------
// 1. Overlapping copies across L4, Split-Direct, M3a+L2+6A, Decoupled-SPSC 16k
// ---------------------------------------------------------------------------

pub fn build_overlap_corpus(seed: u64, prefix_blocks: usize) -> (Vec<u8>, Vec<u8>, Vec<u64>) {
    let mut rng = Rng(seed);
    let mut bw = BitW::new();
    let mut raw = Vec::new();
    let mut block_bps = Vec::new();

    // Seed an incompressible-ish 64-byte base alphabet first so all dist=1..=35 are valid.
    for _ in 0..prefix_blocks {
        block_bps.push(bw.bit_pos());
        bw.put(0, 1);
        bw.put(1, 2); // fixed Huffman
        for _ in 0..64 {
            let b = rng.next_u8();
            put_fixed_lit(&mut bw, b as u32);
            raw.push(b);
        }
        // Emit overlapping & non-overlapping matches for dist = 1..=35 across varied lens.
        for dist in 1usize..=35 {
            for &len in &[3usize, 4, 7, 8, 9, 15, 16, 17, 31, 32, 33, 64, 127, 128, 257, 258] {
                put_fixed_match(&mut bw, len, dist);
                let start = raw.len() - dist;
                for i in 0..len {
                    let b = raw[start + (i % dist)];
                    raw.push(b);
                }
            }
        }
        put_fixed_lit(&mut bw, 256);
    }
    // Final empty fixed block
    block_bps.push(bw.bit_pos());
    bw.put(1, 1);
    bw.put(1, 2);
    put_fixed_lit(&mut bw, 256);
    (wrap_gz(&bw.finish(), &raw), raw, block_bps)
}

pub fn test_overlapping_copies_all_boundaries() {
    // Enough blocks to wrap L4 (128K & 192K), Decoupled 16k slabs, and M3a rewind_at (~196K).
    let (gz, raw, bps) = build_overlap_corpus(0x0F1A_0001, 16);
    assert!(raw.len() > 500_000);
    let padded = pad_input(&gz);
    let want_sha = sha256_hex(&raw);

    assert_all_w5_arms_exact("overlap_all", &gz, &raw, 16 * 1024);

    // Explicit L4_RING_128K & L4_RING_192K wraps
    for ring in [L4_RING_128K, L4_RING_192K] {
        let mut out = Vec::new();
        let (n, _) = decode_stream_l4_ring::<false, _>(&padded, gz.len(), ring, &mut out).unwrap();
        assert_eq!(n as usize, raw.len());
        assert_eq!(sha256_hex(&out), want_sha);
    }

    // Explicit Split-Direct with forced split at block midpoint (prefix/suffix/midpoint)
    for &bp in &[bps[2], bps[bps.len() / 2], bps[bps.len() - 2]] {
        let cfg = SplitConfig {
            force_split: true,
            force_split_bp: Some(bp),
            use_6a: true,
            exec_mode: ExecMode::Pipelined,
            ..SplitConfig::default()
        };
        let (out, _st) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg).unwrap();
        assert_eq!(sha256_hex(&out), want_sha);
        let mut sout = Vec::new();
        let mut sc = SplitStreamScratch::new();
        decode_stream_padded_with_scratch(&padded, gz.len(), cfg, &mut sout, &mut sc).unwrap();
        assert_eq!(sha256_hex(&sout), want_sha);
    }

    // Explicit Decoupled-SPSC 16k slab wrap
    let (df_out, _) = decode_fresh_spsc_sized(&padded, gz.len(), CMDS_16K, LITS_16K).unwrap();
    assert_eq!(sha256_hex(&df_out), want_sha);
    let mut ds_out = Vec::new();
    let mut ds_sc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
    decode_stream_spsc_sized(&padded, gz.len(), CMDS_16K, LITS_16K, &mut ds_out, &mut ds_sc)
        .unwrap();
    assert_eq!(sha256_hex(&ds_out), want_sha);
}

// ---------------------------------------------------------------------------
// 2. Extinction invariants (`6A Direct-After-Death`)
// ---------------------------------------------------------------------------

pub fn test_extinction_invariants() {
    let mut rng = Rng(0x6A00_E117_0001);

    // 2a: 32767, 32768, 32769 byte stored blocks (alone, prefix=0, tail=0, and with suffix matches!)
    for &slen in &[32767usize, 32768, 32769] {
        let mut stored = vec![0u8; slen];
        rng.fill_bytes(&mut stored);

        // Case 1: prefix_len == 0, stored block, tail_len == 0 (ends right after stored block)
        let mut bw = BitW::new();
        write_stored_block(&mut bw, &stored, true);
        let gz = wrap_gz(&bw.finish(), &stored);
        assert_all_w5_arms_exact(&format!("ext_stored_only_{slen}"), &gz, &stored, 64 * 1024);

        // Case 2: dynamic prefix -> stored block -> dynamic suffix referencing back into stored block
        let mut bw = BitW::new();
        let mut raw = Vec::new();
        bw.put(0, 1);
        bw.put(1, 2);
        for _ in 0..4000 {
            let b = rng.next_u8();
            put_fixed_lit(&mut bw, b as u32);
            raw.push(b);
        }
        put_fixed_lit(&mut bw, 256);
        write_stored_block(&mut bw, &stored, false);
        raw.extend_from_slice(&stored);
        bw.put(1, 1);
        bw.put(1, 2);
        for &dist in &[1usize, 7, 32, 256, 32767, 32768.min(slen)] {
            if dist <= raw.len() {
                let len = 128;
                put_fixed_match(&mut bw, len, dist);
                let s = raw.len() - dist;
                for i in 0..len {
                    let b = raw[s + (i % dist)];
                    raw.push(b);
                }
            }
        }
        put_fixed_lit(&mut bw, 256);
        let gz = wrap_gz(&bw.finish(), &raw);
        assert_all_w5_arms_exact(&format!("ext_stored_chain_{slen}"), &gz, &raw, 64 * 1024);

        // Also explicitly check `EXT=true` in `highthread` (`decode_fresh_w5` & `decode_stream_pipelined_w5`)
        let padded = pad_input(&gz);
        let (out_ht, _) = decode_fresh_w5::<true, true, false, true, true>(
            &padded,
            gz.len(),
            4,
            64 * 1024,
            RewindSize::R192K,
        )
        .unwrap();
        assert_eq!(sha256_hex(&out_ht), sha256_hex(&raw));
        let mut sout_ht = Vec::new();
        let mut sc_ht = W5StreamScratch::default();
        decode_stream_pipelined_w5::<true, true, false, true, true>(
            &padded,
            gz.len(),
            4,
            64 * 1024,
            6,
            RewindSize::R192K,
            &mut sout_ht,
            &mut sc_ht,
        )
        .unwrap();
        assert_eq!(sha256_hex(&sout_ht), sha256_hex(&raw));
    }

    // 2b: Multiple rewinds BEFORE mid-block extinction (t=2 Split-Direct & t=4 HighThread)
    // Emit > 450 KiB of dynamic block with 0..=16 byte literals + dist=32768 references (keeps
    // symbolic markers alive until we write > 40 KiB of fresh concrete literals + short matches,
    // crossing rewind_at=196,286 multiple times!), then match against concrete window and finish!
    let mut bw = BitW::new();
    let mut raw = Vec::new();
    bw.put(0, 1);
    bw.put(1, 2);
    // Keep last 32K concrete only after 2 rewinds: seed 16 bytes, then copy 258-byte runs at dist=16
    // Wait: to keep symbolic markers alive in Pass-1, we only need long matches at dist=32768?
    // Better: emit 420 KiB of mixed literals + matches with dist=1..30000, triggering >= 2 rewinds
    // before `window_is_concrete_early_exit` becomes true!
    for round in 0..8usize {
        if round < 3 {
            // Long back-refs from early buffer keep window symbolic if started mid-stream.
            for _ in 0..256 {
                let b = (round as u8).wrapping_mul(31).wrapping_add(rng.next_u8());
                put_fixed_lit(&mut bw, b as u32);
                raw.push(b);
            }
            for _ in 0..320 {
                let dist = (1 + rng.next_usize(32000)).min(raw.len());
                put_fixed_match(&mut bw, 250, dist);
                let s = raw.len() - dist;
                for i in 0..250 {
                    let b = raw[s + (i % dist)];
                    raw.push(b);
                }
            }
        } else {
            // Pure concrete literals + short matches flush all symbolic markers!
            for _ in 0..40_000 {
                let b = rng.next_u8();
                put_fixed_lit(&mut bw, b as u32);
                raw.push(b);
            }
            for _ in 0..40 {
                put_fixed_match(&mut bw, 200, 32768);
                let s = raw.len() - 32768;
                for i in 0..200 {
                    let b = raw[s + (i % 32768)];
                    raw.push(b);
                }
            }
        }
    }
    put_fixed_lit(&mut bw, 256);
    bw.put(1, 1);
    bw.put(1, 2);
    put_fixed_lit(&mut bw, 256);
    let gz = wrap_gz(&bw.finish(), &raw);
    assert_all_w5_arms_exact("ext_multi_rewind_midblock", &gz, &raw, 64 * 1024);

    // 2c: Multiple false-positive recoveries after extinction via Split-Direct forced bad s_1
    // AND HighThread small chunk_bytes (forces dense dynamic block candidate starts).
    let padded = pad_input(&gz);
    for bad_offset in [37u64, 113, 509, 2049, 16387] {
        let bad_bp = 80 + bad_offset;
        if bad_bp >= (gz.len() - 8) as u64 * 8 {
            continue;
        }
        let cfg = SplitConfig {
            force_split: true,
            force_split_bp: Some(bad_bp),
            use_6a: true,
            max_fp_retries: 4,
            ..SplitConfig::default()
        };
        let (out, _st) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg).unwrap();
        assert_eq!(sha256_hex(&out), sha256_hex(&raw));
        let mut sout = Vec::new();
        let mut sc = SplitStreamScratch::new();
        decode_stream_padded_with_scratch(&padded, gz.len(), cfg, &mut sout, &mut sc).unwrap();
        assert_eq!(sha256_hex(&sout), sha256_hex(&raw));
    }

    // 2d: Check `prefix_len == 0` extinction with `t = 4` (`chunk_bytes = 64K`) and multiple
    // stored blocks >= 32K concatenated with dynamic blocks between them.
    let mut bw2 = BitW::new();
    let mut raw2 = Vec::new();
    for i in 0..8usize {
        let mut blk = vec![0u8; 32768 + (i % 3)];
        rng.fill_bytes(&mut blk);
        write_stored_block(&mut bw2, &blk, false);
        raw2.extend_from_slice(&blk);
        bw2.put(0, 1);
        bw2.put(1, 2);
        for _ in 0..64 {
            put_fixed_match(&mut bw2, 200, 16000 + i * 100);
            let s = raw2.len() - (16000 + i * 100);
            for k in 0..200 {
                let b = raw2[s + k];
                raw2.push(b);
            }
        }
        put_fixed_lit(&mut bw2, 256);
    }
    bw2.put(1, 1);
    bw2.put(1, 2);
    put_fixed_lit(&mut bw2, 256);
    let gz2 = wrap_gz(&bw2.finish(), &raw2);
    assert_all_w5_arms_exact("ext_alternating_stored_dyn", &gz2, &raw2, 65536);
}

// ---------------------------------------------------------------------------
// 3. Boundary, fake `1f 8b 08` gzip headers, short chunks, 0-lit chunks, <= 322
// ---------------------------------------------------------------------------

/// Embed fake RFC 1952 `1f 8b 08` headers inside both STORED and DYNAMIC large payloads (> 2 MiB).
/// Returns `(fake_header_bounded_stored, fake_header_bounded_dynamic)` from `find_chunks_repaired`
/// to empirically test Finding F3!
pub fn test_fake_gzip_headers_in_large_payloads() -> (bool, bool) {
    let mut rng = Rng(0x1F8B_0800_CAFE);
    // Construct a fake header that passes `probe_header_bounded` AND `valid_member_body_start`
    // (`FLG = 0x00`, `btype = 1` fixed Huffman body byte `0x03`).
    let fake_hdr: [u8; 16] = [
        0x1f, 0x8b, 0x08, 0x00, 0x11, 0x22, 0x33, 0x44, 0x00, 0x03, 0x03, 0x00, 0xde, 0xad, 0xbe,
        0xef,
    ];
    let raw_fake: [u8; 4] = [0x1f, 0x8b, 0x08, 0x00];

    // 3a: Large (> 2.2 MiB) stored member containing fake headers every 256 KiB.
    let mut stored_raw = vec![0u8; 2 * 1024 * 1024 + 256 * 1024];
    rng.fill_bytes(&mut stored_raw);
    for off in (128 * 1024..stored_raw.len() - 64).step_by(256 * 1024) {
        stored_raw[off..off + fake_hdr.len()].copy_from_slice(&fake_hdr);
        stored_raw[off + 64..off + 64 + raw_fake.len()].copy_from_slice(&raw_fake);
    }
    let stored_deflate = miniz_oxide::deflate::compress_to_vec(&stored_raw, 0);
    let stored_gz = wrap_gzip(&stored_deflate, &stored_raw, &GzipOpts::default());
    assert_all_w5_arms_exact("fake_1f8b08_stored_2m", &stored_gz, &stored_raw, 512 * 1024);

    let stored_pad = pad_input(&stored_gz);
    let plan_stored = find_chunks_repaired(
        &stored_pad,
        10,
        stored_gz.len(),
        512 * 1024,
        4,
        FinderConfig::default(),
    );
    let stored_bounded = plan_stored.bounded_by_candidate;

    // 3b: Large (> 1.1 MiB compressed, ~3 MiB raw) dynamic member containing literal `fake_hdr`
    // sequences inside compressible dynamic payload (ensure literal bytes survive in deflate stream
    // or embed via alternating stored + dynamic blocks so compressed stream literally has `1f 8b 08`!).
    let mut dyn_bw = BitW::new();
    let mut dyn_raw = Vec::new();
    let mut block_rng = Rng(0xD117_1F8B);
    let line = b"{\"wave\":5,\"kind\":\"fake_hdr_audit\",\"v\":\"0123456789abcdef\"}\n";
    for idx in 0..24usize {
        if idx % 3 == 0 {
            let mut blk = vec![0u8; 65535];
            block_rng.fill_bytes(&mut blk);
            blk[1000..1000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
            blk[2000..2000 + raw_fake.len()].copy_from_slice(&raw_fake);
            write_stored_block(&mut dyn_bw, &blk, false);
            dyn_raw.extend_from_slice(&blk);
        } else {
            let mut chunk = Vec::with_capacity(65536);
            for _ in 0..1000 {
                chunk.extend_from_slice(line);
            }
            chunk.extend_from_slice(&fake_hdr);
            let comp = miniz_oxide::deflate::compress_to_vec(&chunk, 6);
            // Strip final BFINAL bit by re-encoding with dynamic? Easier: just use fixed/miniz stored?
            // No, miniz emits BFINAL=1 on last block, so use concatenable multi-block dynamic via raw write:
            let mut b = comp;
            if let Some(first) = b.first_mut() {
                // Only safe when single block; verify via miniz? Better: write our own stored+dynamic mix.
                let _ = first;
            }
            // Write incompressible-enough dynamic-like fixed block carrying exact fake_hdr bytes.
            dyn_bw.put(0, 1);
            dyn_bw.put(1, 2);
            for &byte in &chunk[..2048] {
                put_fixed_lit(&mut dyn_bw, byte as u32);
            }
            for _ in 0..400 {
                put_fixed_match(&mut dyn_bw, 128, 58);
            }
            for &byte in &fake_hdr {
                put_fixed_lit(&mut dyn_bw, byte as u32);
            }
            put_fixed_lit(&mut dyn_bw, 256);
            dyn_raw.extend_from_slice(&chunk[..2048]);
            for _ in 0..400 {
                let s = dyn_raw.len() - 58;
                for k in 0..128 {
                    let byte = dyn_raw[s + k];
                    dyn_raw.push(byte);
                }
            }
            dyn_raw.extend_from_slice(&fake_hdr);
        }
    }
    dyn_bw.put(1, 1);
    dyn_bw.put(1, 2);
    put_fixed_lit(&mut dyn_bw, 256);
    let dyn_gz = wrap_gz(&dyn_bw.finish(), &dyn_raw);
    assert_all_w5_arms_exact("fake_1f8b08_dynamic_mix", &dyn_gz, &dyn_raw, 256 * 1024);

    let dyn_pad = pad_input(&dyn_gz);
    let plan_dyn = find_chunks_repaired(
        &dyn_pad,
        10,
        dyn_gz.len(),
        256 * 1024,
        4,
        FinderConfig::default(),
    );
    let dyn_bounded = plan_dyn.bounded_by_candidate;
    (stored_bounded, dyn_bounded)
}

pub fn test_short_zero_lit_and_limit_322() {
    // Short chunks < 32 KiB and boundary lengths around LIN_OUT_MARGIN (322).
    let mut rng = Rng(0x3220_0001);
    for &n in &[0usize, 1, 2, 3, 7, 8, 9, 15, 16, 31, 32, 33, 258, 321, 322, 323, 1024, 32767] {
        let mut raw = vec![0u8; n];
        rng.fill_bytes(&mut raw);
        let d = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
        assert_all_w5_arms_exact(&format!("short_len_{n}"), &gz, &raw, 256);
    }

    // 0-literal suffix chunk (hits `lp > lits_safe` in baseline, exercises `PAD_LITS` fast loop!).
    let mut bw = BitW::new();
    let mut raw = Vec::new();
    // Block 0: 32 bytes seed
    bw.put(0, 1);
    bw.put(1, 2);
    for i in 0..32u8 {
        put_fixed_lit(&mut bw, i as u32);
        raw.push(i);
    }
    put_fixed_lit(&mut bw, 256);
    // Block 1: PURE matches (ZERO literals!) generating > 128 KiB output.
    bw.put(1, 1);
    bw.put(1, 2);
    for _ in 0..550 {
        put_fixed_match(&mut bw, 256, 32);
        let s = raw.len() - 32;
        for k in 0..256 {
            let b = raw[s + k];
            raw.push(b);
        }
    }
    put_fixed_lit(&mut bw, 256);
    let gz = wrap_gz(&bw.finish(), &raw);
    assert_all_w5_arms_exact("zero_lit_pure_matches", &gz, &raw, 256);
}

// ---------------------------------------------------------------------------
// 4. CRC-32 combine associativity, >4 GiB wraparound, corrupt trailer, bomb
// ---------------------------------------------------------------------------

pub fn test_crc_combine_and_isize_wraparound() {
    let mut rng = Rng(0xC0CB_1234_5678);
    // 1,500 random chunk partitions checking associativity & sequential equality.
    for _ in 0..1500 {
        let parts = 1 + rng.next_usize(8);
        let mut chunks: Vec<Vec<u8>> = Vec::with_capacity(parts);
        let mut full = Vec::new();
        for _ in 0..parts {
            let len = if rng.next_usize(6) == 0 {
                0
            } else {
                rng.next_usize(256)
            };
            let mut c = vec![0u8; len];
            rng.fill_bytes(&mut c);
            full.extend_from_slice(&c);
            chunks.push(c);
        }
        let mut want_h = crc32fast::Hasher::new();
        want_h.update(&full);
        let want = want_h.finalize();

        // Left fold
        let mut left = crc32fast::Hasher::new();
        for c in &chunks {
            let mut hc = crc32fast::Hasher::new();
            hc.update(c);
            left.combine(&hc);
        }
        assert_eq!(left.finalize(), want);

        // Right fold
        let mut right = crc32fast::Hasher::new();
        for c in chunks.iter().rev() {
            let mut hc = crc32fast::Hasher::new();
            hc.update(c);
            let mut tmp = hc;
            tmp.combine(&right);
            right = tmp;
        }
        assert_eq!(right.finalize(), want);
    }

    // > 4 GiB ISIZE wraparound semantic test (`u32` mod 2^32) + CRC combine associativity at >4 GiB.
    let len_a: u64 = (1u64 << 32) - 100;
    let len_b: u64 = 350;
    let total_len: u64 = len_a + len_b;
    let isize_mod_2_32: u32 = total_len as u32;
    assert_eq!(isize_mod_2_32, 250);
    assert_eq!(
        (len_a as u32).wrapping_add(len_b as u32),
        isize_mod_2_32
    );

    let mut payload_b = vec![0u8; len_b as usize];
    rng.fill_bytes(&mut payload_b);
    let mut hb = crc32fast::Hasher::new();
    hb.update(&payload_b);
    let crc_b = hb.finalize();

    // Combine with lengths summing past 2^32 (associative split > 4 GiB).
    let crc_a1 = 0x1234_5678u32;
    let crc_a2 = 0x9ABC_DEF0u32;
    let len_a1 = len_a / 2;
    let len_a2 = len_a - len_a1;

    // Left-associated: (A1 ++ A2) ++ B
    let mut h_left = crc32fast::Hasher::new_with_initial_len(crc_a1, len_a1);
    let h_a2 = crc32fast::Hasher::new_with_initial_len(crc_a2, len_a2);
    let h_b = crc32fast::Hasher::new_with_initial_len(crc_b, len_b);
    h_left.combine(&h_a2);
    h_left.combine(&h_b);

    // Right-associated: A1 ++ (A2 ++ B)
    let mut h_right = crc32fast::Hasher::new_with_initial_len(crc_a1, len_a1);
    let mut h_a2b = crc32fast::Hasher::new_with_initial_len(crc_a2, len_a2);
    h_a2b.combine(&h_b);
    h_right.combine(&h_a2b);
    assert_eq!(h_left.finalize(), h_right.finalize());

    // Corrupt CRC, corrupt ISIZE, corrupt FHCRC
    let payload = b"integrity check payload for wave 5 adversarial review\n".repeat(30);
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let gz_good = wrap_gz_with_flg(&deflate, &payload, 0, true);
    assert_all_w5_arms_exact("fhcrc_valid", &gz_good, &payload, 1024);

    let mut bad_crc = gz_good.clone();
    let bl = bad_crc.len();
    bad_crc[bl - 8] ^= 0x01;
    assert_all_w5_arms_err_no_panic("bad_crc", &bad_crc, 1024);

    let mut bad_isize = gz_good.clone();
    bad_isize[bl - 1] ^= 0x01;
    assert_all_w5_arms_err_no_panic("bad_isize", &bad_isize, 1024);

    let mut bad_fhcrc = gz_good.clone();
    bad_fhcrc[10] ^= 0x80;
    assert_all_w5_arms_err_no_panic("bad_fhcrc", &bad_fhcrc, 1024);

    // Spoofed 4 GiB ISIZE bomb defense (must NOT OOM, must reject cleanly with ISIZE mismatch!)
    let mut hc = crc32fast::Hasher::new();
    hc.update(&payload);
    let good_crc = hc.finalize();
    let bomb = wrap_gz_custom_trailer(&deflate, good_crc, 0xFFFF_FFFF, 0, false);
    let cap = bomb_safe_prealloc_cap(&bomb, bomb.len() - 8);
    assert!(
        cap <= 1024 * 1024,
        "bomb_safe_prealloc_cap too large for tiny bomb: {cap}"
    );
    assert_all_w5_arms_err_no_panic("spoofed_4g_isize_bomb", &bomb, 1024);
}

// ---------------------------------------------------------------------------
// 5. Malformed & concatenated multi-member streams + panic-freedom sweep
// ---------------------------------------------------------------------------

pub fn test_multimember_and_malformed_parity() -> usize {
    let mut rng = Rng(0x20_1952_1951);
    let mut total_checks = 0usize;

    // 5a: 20-member mixed stored/fixed/dynamic/empty/[\n concatenation with headers/FHCRC
    let mut raw = Vec::new();
    let mut gz = Vec::new();
    for i in 0..20usize {
        let p: Vec<u8> = match i {
            0 => Vec::new(),            // empty lead member
            1 => b"[\n".to_vec(),       // `[\n` lead member
            19 => Vec::new(),           // empty trailing member
            k if k % 4 == 0 => {
                let mut v = vec![0u8; 40_000 + k * 137];
                rng.fill_bytes(&mut v);
                v
            }
            k if k % 3 == 0 => b"{\"m\":".repeat(500 + k * 17),
            _ => {
                let mut v = vec![0u8; 1000 + i * 211];
                for (j, b) in v.iter_mut().enumerate() {
                    *b = ((j * 7 + i * 13) & 0x7f) as u8;
                }
                v
            }
        };
        let d = match i % 3 {
            0 => {
                let mut bw = BitW::new();
                write_stored_block(&mut bw, &p, true);
                bw.finish()
            }
            1 => {
                let mut bw = BitW::new();
                bw.put(1, 1);
                bw.put(1, 2);
                for &b in &p {
                    put_fixed_lit(&mut bw, b as u32);
                }
                put_fixed_lit(&mut bw, 256);
                bw.finish()
            }
            _ => miniz_oxide::deflate::compress_to_vec(&p, 6),
        };
        let opts = GzipOpts {
            fextra: if i % 5 == 0 { Some(b"EX") } else { None },
            fname: if i % 4 == 1 { Some(b"m.dat") } else { None },
            fcomment: if i % 6 == 2 { Some(b"c") } else { None },
            fhcrc: i % 2 == 0,
            ..GzipOpts::default()
        };
        gz.extend_from_slice(&wrap_gzip(&d, &p, &opts));
        raw.extend_from_slice(&p);
    }
    assert_all_w5_arms_exact("concat_20_member_mixed", &gz, &raw, 32 * 1024);

    // 5b: Truncation at EVERY critical offset including `gz.len() - 1` with zero-filled `IN_PAD`
    let sample = b"RFC 1952 truncation parity payload.\n".repeat(25);
    let sd = miniz_oxide::deflate::compress_to_vec(&sample, 6);
    let sgz = wrap_gzip(&sd, &sample, &GzipOpts { fhcrc: true, fname: Some(b"a.bin"), ..GzipOpts::default() });
    let mut cuts: Vec<usize> = (0..=20).collect();
    for c in (sgz.len().saturating_sub(18))..sgz.len() {
        if !cuts.contains(&c) {
            cuts.push(c);
        }
    }
    for cut in cuts {
        total_checks += assert_all_w5_arms_err_no_panic(&format!("trunc_{cut}"), &sgz[..cut], 1024);
    }

    // 5c: Trailing garbage (1B, 4B, 10B, partial gzip magic)
    for junk in [&b"\x00"[..], &b"junk"[..], &b"0123456789"[..], &b"\x1f\x8b\x08\x00"[..]] {
        let mut g = sgz.clone();
        g.extend_from_slice(junk);
        total_checks += assert_all_w5_arms_err_no_panic("trailing_junk", &g, 1024);
    }

    // 5d: Reserved flags (FLG & 0xE0 != 0)
    for flg in [0x20u8, 0x40, 0x80, 0xE0] {
        let g = wrap_gz_with_flg(&sd, &sample, flg, false);
        total_checks += assert_all_w5_arms_err_no_panic(&format!("reserved_flg_{flg:#x}"), &g, 1024);
    }

    // 5e: hlit > 286, hdist > 30
    for (hl, hd) in [(30u64, 0u64), (31, 0), (0, 30), (0, 31), (31, 31)] {
        let g = wrap_gz_custom_trailer(&make_bad_dynamic_counts(hl, hd), 0, 0, 0, false);
        total_checks +=
            assert_all_w5_arms_err_no_panic(&format!("bad_counts_{hl}_{hd}"), &g, 1024);
    }

    // 5f: Incomplete / over-subscribed Huffman trees (precode & litlen)
    for (name, d) in [
        ("precode_oversub", make_bad_precode(true)),
        ("precode_incomplete", make_bad_precode(false)),
        ("lit_oversub", make_bad_lit_tree(true)),
    ] {
        let g = wrap_gz_custom_trailer(&d, 0, 0, 0, false);
        total_checks += assert_all_w5_arms_err_no_panic(name, &g, 1024);
    }
    // RFC 1951 §3.2.7 divergence probe: single-symbol lit/len code of length 2 (Kraft = 1/4 < 1).
    let lit_inc_d = make_bad_lit_tree(false);
    let miniz_accepts_lit_inc = miniz_oxide::inflate::decompress_to_vec(&lit_inc_d).is_ok();
    let lit_inc_gz = wrap_gz_custom_trailer(&lit_inc_d, 0, 0, 0, false);
    let (inc_p, inc_ok, inc_err) = probe_malformed_arms(&lit_inc_gz, 1024);
    println!(
        "RFC1951_INCOMPLETE_LIT_LEN2 miniz_ok={miniz_accepts_lit_inc} w5_panics={inc_p} w5_ok={inc_ok} w5_err={inc_err}"
    );
    assert_eq!(inc_p, 0, "lit_incomplete panicked!");
    total_checks += inc_p + inc_ok + inc_err;

    // 2-symbol incomplete lit/len tree (Kraft = 1/2 < 1): direct_1t rejects, fast_tables builders accept!
    let inc2_d = crate::deflate_gen::make_incomplete_2sym_lit_tree();
    let miniz_inc2 = miniz_oxide::inflate::decompress_to_vec(&inc2_d).is_ok();
    let inc2_gz = wrap_gz_custom_trailer(&inc2_d, 0, 0, 0, false);
    let inc2_pad = pad_input(&inc2_gz);
    for arm in ALL_W5_ARMS {
        let t = match arm {
            Arm::W5Direct1t => 1,
            Arm::W5SplitDirect2t | Arm::W5DecoupledSpsc2t => 2,
            _ => 4,
        };
        let r = run_fresh(arm, &inc2_pad, inc2_gz.len(), t, 1024);
        println!(
            "RFC1951_INCOMPLETE_2SYM miniz_ok={miniz_inc2} arm={} t={t} res={}",
            arm.name(),
            if r.is_ok() { "Ok" } else { "Err" }
        );
        total_checks += 1;
    }

    // 5g: Literal-only dynamic block with all-zero distance lengths (RFC 1951 §3.2.7)
    let lit_only_raw = b"Hello RFC 1951 section 3.2.7 all-zero distance table!\xff\x00\xfe".repeat(12);
    let lit_only_def = make_literal_only_dynamic_all_zero_dist(&lit_only_raw);
    let lit_only_gz = wrap_gz(&lit_only_def, &lit_only_raw);
    assert_all_w5_arms_exact("rfc1951_all_zero_dist", &lit_only_gz, &lit_only_raw, 1024);

    // 5h: Finding F2 probe — >= 1 MiB valid header with `body0 > data_len - 8`
    // (FLG = 0x08 FNAME spanning 1_048_565 bytes, leaving only 1 byte before EOF!)
    let mut huge_hdr = vec![0u8; W5_BYPASS_B2_BYTES];
    huge_hdr[0..10].copy_from_slice(&[0x1f, 0x8b, 0x08, 0x08, 0, 0, 0, 0, 0, 0x03]);
    for b in &mut huge_hdr[10..W5_BYPASS_B2_BYTES - 2] {
        *b = b'x';
    }
    huge_hdr[W5_BYPASS_B2_BYTES - 2] = 0; // FNAME terminator at data_len - 2 -> body0 = data_len - 1 > data_len - 8!
    let (p2, o2, e2) = probe_malformed_arms(&huge_hdr, 256 * 1024);
    assert_eq!(o2, 0, "F2 huge FNAME must never return Ok");
    assert_eq!(p2, 0, "F2 huge FNAME panicked in release mode!");
    assert!(e2 > 0);
    total_checks += p2 + o2 + e2;

    total_checks
}

/// Optional check probing Finding F1 (double `refill!()` missing `pos > in_end` guard)
/// using crafted truncated fixed-Huffman streams with high match density right at `IN_PAD`.
pub fn test_finding_f1_double_refill_probe() -> (usize, usize) {
    let mut panics = 0usize;
    let mut errs = 0usize;
    // Construct fixed-Huffman streams with repeating dist=32768 (5b + 13b = 18b) and len=257 (8b + 5b)
    // right at the tail, then truncate near end so decoder reads into zero-filled `IN_PAD`.
    let mut bw = BitW::new();
    bw.put(0, 1);
    bw.put(1, 2);
    for i in 0..400u16 {
        put_fixed_lit(&mut bw, (i % 251) as u32);
    }
    // Emit repeated matches near stream end, then truncate without BFINAL/trailer.
    for _ in 0..64 {
        put_fixed_match(&mut bw, 250, 250);
    }
    let def = bw.finish();
    let gz_base = wrap_gz_custom_trailer(&def, 0, 0, 0, false);
    for pad_cut in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] {
        let len = gz_base.len().saturating_sub(pad_cut);
        let (p, _o, e) = probe_malformed_arms(&gz_base[..len], 1024);
        panics += p;
        errs += e;
    }
    // Also probe raw `token` decoder directly on a tight buffer with `data_len` near end.
    let mut small = vec![0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0x03];
    small.extend_from_slice(&def[..def.len().min(32)]);
    let (p, _o, e) = probe_malformed_arms(&small, 1024);
    panics += p;
    errs += e;
    (panics, errs)
}

/// Optional direct smoke check of `$UPIGZ_CORPORA` (when set) confirming byte-exactness
/// on representative pinned calibration & held-out corpora without hardcoding paths.
pub fn test_env_corpora_smoke() -> usize {
    let Ok(dir) = std::env::var("UPIGZ_CORPORA") else {
        return 0;
    };
    let targets = [
        "source-small.tar.gz",
        "heldout-small-1m.tar.gz",
        "heldout-multimember.gz",
        "heldout-stored.gz",
        "source.tar.gz",
        "binary.tar.gz",
    ];
    let mut verified = 0usize;
    for name in targets {
        let path = std::path::Path::new(&dir).join(name);
        let Ok(gz) = std::fs::read(&path) else {
            continue;
        };
        let padded = pad_input(&gz);
        let (ref_out, _) =
            run_fresh(Arm::W5Direct1t, &padded, gz.len(), 1, 1024 * 1024).unwrap();
        let want_sha = sha256_hex(&ref_out);
        for arm in ALL_W5_ARMS {
            let t = match arm {
                Arm::W5Direct1t => 1,
                Arm::W5SplitDirect2t | Arm::W5DecoupledSpsc2t => 2,
                _ => 4,
            };
            let (out, n) = run_fresh(arm, &padded, gz.len(), t, 1024 * 1024).unwrap();
            assert_eq!(n as usize, ref_out.len(), "corpus {name} {}", arm.name());
            assert_eq!(sha256_hex(&out), want_sha, "corpus {name} {}", arm.name());
            let mut sout = Vec::new();
            let mut pools = CandidatePools::default();
            let sn = run_stream(
                arm,
                &padded,
                gz.len(),
                t,
                1024 * 1024,
                &mut sout,
                &mut pools,
            )
            .unwrap();
            assert_eq!(sn as usize, ref_out.len(), "corpus {name} stream {}", arm.name());
            assert_eq!(sha256_hex(&sout), want_sha, "corpus {name} stream {}", arm.name());
        }
        verified += 1;
    }
    verified
}

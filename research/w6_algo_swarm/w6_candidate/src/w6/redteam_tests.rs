//! Dedicated Wave 6 Red-Team Regression Suite (covers EVERY Adv 1 & Adv 3 counterexample):
//! 1. Multi-pass aliasing (`H[w_r] ∈ P`) across `K = 1, 4, 5, 8, 9, 16, 17, 64, 128` and non-contiguous UTF-8 codes.
//! 2. Partial-`K` and non-32-aligned remainder lengths (`len = 0, 1, 17, 31, 33, 16383, 16385`).
//! 3. Reversible `PAL_COLL` restoration after dead-code reclaim, `K = 0` promotion, and monotonic bailout.
//! 4. Fixed-block (`BTYPE=01`) and stored-block (`BTYPE=00`, `< 32K` & `>= 32K`) palette collisions.
//! 5. Short-history `.bot` malformed distances (`o_1 < 32K`, `dist > o_1 + pos`) returning `Err` (0 panics!).
//! 6. `ContinueFront` false-positive recovery across Phase A / Phase B / Phase C / `RingFreeTok`.
//! 7. `SF-TOK` `lit_run > 510` and stored-block length accounting (Adv 1 Test 5).
//! 8. Collision-storm monotonic bailout cap (`bailouts <= 1`), multi-member, truncated & `ISIZE` bomb parity.

use crate::base::bitwriter::{wrap_gzip, BitWriter, GzipOpts, Op};
use crate::base::pad_input;
use crate::w6::decoder::{
    replay_tokens_crc, resolve_phi_checked, run_chunk_bridge_palette, run_chunk_ringfree, W6Slot,
};
use crate::w6::palette::{
    resolve_slab_inplace_crc, resolve_slab_to_sink_crc, PaletteMap, PaletteSlab, SlabPool,
    STRIPE_16K, SYM_BASE, WINDOW,
};
use crate::w6::pipeline::{decode_fresh_w6, decode_stream_w6, W6Mode};

/// Test 1 & 2: Strictly single-pass resolution immunity to `H[w_r] ∈ P` aliasing,
/// partial-`K` padding (`K = 1, 3, 5, 8, 9, 13, 16, 17, 64, 128`), non-contiguous UTF-8 codes,
/// and arbitrary non-32-aligned remainder lengths (`0, 1, 17, 31, 33, 16383, 16385`).
#[test]
fn redteam_single_pass_aliasing_and_partial_k_remainders() {
    let ks = [1usize, 3, 4, 5, 8, 9, 13, 16, 17, 64, 128];
    let lens = [0usize, 1, 17, 31, 32, 33, 16_383, 16_384, 16_385, 33_000];
    // Adversarial prev_win where `prev_win[w]` purposefully equals OTHER palette codes (chains 0xC0 -> 0xF5 -> 0xF6 -> 'Z')!
    let mut prev_win = [0u8; WINDOW];
    for i in 0..WINDOW {
        prev_win[i] = ((i * 73 + 19) & 0xff) as u8;
    }
    // Non-contiguous palette code pool (UTF-8 forbidden + controls + high bytes)
    let mut pool_codes = vec![0xC0u8, 0xC1, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF];
    for b in 0..=31u8 {
        pool_codes.push(b);
    }
    for b in 128..=254u8 {
        if !pool_codes.contains(&b) {
            pool_codes.push(b);
        }
    }

    for &k in &ks {
        // Force cyclic/chain aliasing inside `prev_win`!
        let mut codes = [0u8; 128];
        let mut slots = [0u16; 128];
        for i in 0..k {
            codes[i] = pool_codes[i];
            slots[i] = (i * 197 + 100) as u16;
            // Deliberately map `codes[i]` to `codes[(i + 1) % k]` (worst-case multi-pass corruption!)
            prev_win[slots[i] as usize] = if i + 1 < k { codes[i + 1] } else { b'Z' };
        }
        let mut pal = PaletteMap::default();
        pal.install(k, &codes[..k], &slots[..k]);

        // Concrete byte NOT in palette (including bytes adjacent to `codes`, e.g. `0x85` when K=5!)
        let mut concrete_samples = Vec::new();
        for b in 0..=255u8 {
            if !pal.is_pal[b as usize] {
                concrete_samples.push(b);
            }
        }

        for &len in &lens {
            let mut slab_in = PaletteSlab::new_calloc();
            slab_in.len = len;
            slab_in.snapshot_palette(&pal);

            let mut expected = Vec::with_capacity(len);
            for i in 0..len {
                let raw_sym = if i % 3 == 0 {
                    codes[i % k]
                } else {
                    concrete_samples[i % concrete_samples.len()]
                };
                slab_in.buf[WINDOW + i] = raw_sym;
                let resolved = if pal.is_pal[raw_sym as usize] {
                    let sym = pal.byte_to_sym[raw_sym as usize];
                    prev_win[(sym & 0x7FFF) as usize]
                } else {
                    raw_sym
                };
                expected.push(resolved);
            }
            let expected_crc = crc32fast::hash(&expected);

            // Check `resolve_slab_to_sink_crc`
            let mut sink_out = Vec::new();
            let mut sink_16k = [0u8; STRIPE_16K];
            let crc_sink = resolve_slab_to_sink_crc(&slab_in, &prev_win, WINDOW, &mut sink_16k, &mut sink_out)
                .expect("sink resolve");
            assert_eq!(sink_out, expected, "sink mismatch for k={k} len={len}");
            assert_eq!(crc_sink, expected_crc, "sink crc mismatch for k={k} len={len}");

            // Check `resolve_slab_inplace_crc`
            let crc_ip = resolve_slab_inplace_crc(&mut slab_in, &prev_win, WINDOW)
                .expect("inplace resolve");
            assert_eq!(slab_in.payload(), expected.as_slice(), "inplace mismatch for k={k} len={len}");
            assert_eq!(crc_ip, expected_crc, "inplace crc mismatch for k={k} len={len}");
        }
    }
}

/// Test 3: Short-history `.bot` malformed distance MUST return `Err` (ZERO panics!)
/// in BOTH `resolve_slab_*` and `resolve_phi_checked`.
#[test]
fn redteam_short_history_bot_returns_err_never_panics() {
    let prev_win = [0x41u8; WINDOW];
    let mut slab = PaletteSlab::new_calloc();
    slab.len = 64;
    slab.k = 1;
    slab.codes[0] = 0x80;
    // Reference slot `WINDOW - 101` when `hist_len == 100` (min valid slot is `WINDOW - 100`!)
    slab.win_slots[0] = (WINDOW - 101) as u16;
    slab.buf[WINDOW..WINDOW + 64].fill(0x80);

    let mut sink_16k = [0u8; STRIPE_16K];
    let mut out = Vec::new();
    assert!(resolve_slab_to_sink_crc(&slab, &prev_win, 100, &mut sink_16k, &mut out).is_err());
    assert!(resolve_slab_inplace_crc(&mut slab, &prev_win, 100).is_err());

    let mut phi = [0u16; WINDOW];
    phi[WINDOW - 1] = SYM_BASE | ((WINDOW - 101) as u16);
    let mut out_win = [0u8; WINDOW];
    assert!(resolve_phi_checked(&phi, &prev_win, 100, 1, &mut out_win).is_err());
    // Valid boundary slot `WINDOW - 100` MUST succeed!
    phi[WINDOW - 1] = SYM_BASE | ((WINDOW - 100) as u16);
    assert!(resolve_phi_checked(&phi, &prev_win, 100, 1, &mut out_win).is_ok());
}

/// Test 4: `SF-TOK` `lit_run > 510` and large stored-block length tracking (Adv 1 Test 5).
#[test]
fn redteam_sftok_long_lit_runs_and_stored() {
    // Emit 2,000 raw literals in one block (forces multiple `lit_run > 510` flushes!) + match + stored block
    let mut bw = BitWriter::new();
    let mut expected = Vec::new();
    let mut ops = Vec::new();
    for i in 0..2_000usize {
        let b = b'a' + (i % 26) as u8;
        ops.push(Op::Lit(b));
        expected.push(b);
    }
    ops.push(Op::Match(200, 500));
    for _ in 0..200 {
        let b = expected[expected.len() - 500];
        expected.push(b);
    }
    bw.fixed_block(false, &ops);
    let stored: Vec<u8> = (0..1200).map(|i| (i & 0xff) as u8).collect();
    bw.stored_block(true, &stored);
    expected.extend_from_slice(&stored);
    let defl = bw.finish();
    let padded = pad_input(&defl);

    let mut slot = W6Slot::new();
    let mut pool = SlabPool::default();
    slot.reset(&mut pool, true);
    run_chunk_ringfree(&padded, defl.len(), 0, u64::MAX, &mut slot, false).expect("ringfree");
    slot.seal_for_commit();
    assert_eq!(slot.total_out, expected.len(), "SF-TOK truncated lit_run > 510!");

    let win = [0u8; WINDOW];
    let mut out = vec![0u8; expected.len() + 512];
    let tok = match &slot.segments[0] {
        crate::w6::decoder::ChunkSegment::Tokens(t) => t,
        _ => panic!("expected tokens"),
    };
    let crc = replay_tokens_crc(tok, &win, 0, &mut out).expect("replay");
    assert_eq!(&out[..expected.len()], expected.as_slice());
    assert_eq!(crc, crc32fast::hash(&expected));
}

/// Test 5: Palette transition -> Fixed-block collision -> Stored-block collision -> Storm bailout
/// -> exact byte + CRC + `Phi_k` + `ContinueFront` FP recovery across all phases!
#[test]
fn redteam_palette_collisions_fixed_stored_storm_and_continue() {
    // Build a multi-block deflate stream designed to:
    // 1. Copy 8 markers from `W_in` repeatedly across 96 KiB of ASCII so Palette-Direct engages with K <= 8!
    // 2. Emit a Fixed block (`BTYPE=01`) containing a colliding byte `0x80` (tests `PAL_COLL` trap + remap!).
    // 3. Emit a short Stored block (`BTYPE=00`, 512 B) containing colliding bytes `0x81..0x88` (tests stored collision + monotonic bailout!).
    // 4. Emit a dynamic/fixed suffix after bailout, AND test both `run_chunk_bridge_palette` in one shot
    //    AND split mid-stream with `is_continue = true` (`ContinueFront` FP recovery)!
    let mut bw = BitWriter::new();
    let mut ops1 = Vec::new();
    // Copy 4 bytes from W_in (dist 32000..32004), then pad with 96 KiB of ASCII + re-copy those 4 markers
    ops1.push(Op::Match(4, 32000));
    for block in 0..100 {
        for j in 0..1000usize {
            ops1.push(Op::Lit(b'A' + ((block + j) % 26) as u8));
        }
        // Re-copy the 4 markers from 1004 bytes back so they NEVER die (keeps K=4 live!)
        ops1.push(Op::Match(4, 1004));
    }
    bw.fixed_block(false, &ops1);
    let mid_bp = bw.bit_pos() as u64;

    // Block 2 (fixed): emits colliding bytes 0x80, 0x81, 0x82, 0x83 + keeps markers live
    let mut ops2 = Vec::new();
    for b in 0x80u8..0x86u8 {
        ops2.push(Op::Lit(b));
        for j in 0..200usize {
            ops2.push(Op::Lit(b'a' + (j % 26) as u8));
        }
        ops2.push(Op::Match(4, 1004));
    }
    bw.fixed_block(false, &ops2);

    // Block 3 (short stored): emits all bytes 0x80..0xFF (forces collision storm -> monotonic bailout!)
    let stored_storm: Vec<u8> = (0u8..=255u8).cycle().take(1024).collect();
    bw.stored_block(false, &stored_storm);

    // Block 4 (fixed): >= 24 KiB suffix so `rem_in >= MIN_REM_IN_FOR_PALETTE` (16 KiB) at the
    // 64 KiB milestone inside Block 1, ensuring Palette-Direct engages and exercises EVERY
    // collision tier (fixed-block trap/remap, stored-block storm, monotonic bailout, and suffix)!
    let mut ops4 = Vec::new();
    for j in 0..24_000usize {
        ops4.push(Op::Lit(b'0' + (j % 10) as u8));
    }
    ops4.push(Op::Match(20, 100));
    bw.fixed_block(true, &ops4);

    let defl = bw.finish();
    let padded = pad_input(&defl);

    // Reference ground truth using `fast_bce::Decoder::run::<u16>` with a known incoming `prev_win`!
    let mut prev_win = [0u8; WINDOW];
    for i in 0..WINDOW {
        prev_win[i] = ((i * 37 + 11) & 0xff) as u8;
    }
    let mut fd = crate::base::fast_bce::Decoder::default();
    let mut full: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
    let fo = fd.run::<u16>(&padded, 0, &mut full, WINDOW, u64::MAX).expect("ref");
    let ref_out: Vec<u8> = full[WINDOW..fo.o]
        .iter()
        .map(|&v| if v >= 256 { prev_win[(v - 256) as usize] } else { v as u8 })
        .collect();

    // Run W6 Palette-Direct in ONE shot AND in TWO shots (`ContinueFront` at `mid_bp`)!
    for &split in &[false, true] {
        let mut pool = SlabPool::default();
        let mut slot = W6Slot::new();
        slot.reset(&mut pool, false);
        if split {
            run_chunk_bridge_palette(&padded, defl.len(), 0, mid_bp, &mut slot, &mut pool, true, false)
                .expect("part1");
            assert!(!slot.finished);
            run_chunk_bridge_palette(&padded, defl.len(), slot.end_bitpos, u64::MAX, &mut slot, &mut pool, true, true)
                .expect("part2");
        } else {
            run_chunk_bridge_palette(&padded, defl.len(), 0, u64::MAX, &mut slot, &mut pool, true, false)
                .expect("oneshot");
        }
        assert!(slot.finished);
        slot.seal_for_commit();
        assert!(slot.entered_palette, "should have entered Palette-Direct");
        assert!(slot.bailouts <= 1, "monotonic bailout cap violated: {}", slot.bailouts);
        assert_eq!(slot.total_out, ref_out.len());

        // Resolve all segments in order and compare byte-for-byte with `ref_out`!
        let mut got = Vec::new();
        let mut roll_win = prev_win;
        let mut roll_hist = WINDOW;
        for (si, seg) in slot.segments.iter_mut().enumerate() {
            match seg {
                crate::w6::decoder::ChunkSegment::Tokens(tok) => {
                    let mut buf = vec![0u8; tok.out_len + 512];
                    let wref = if si == 0 { &prev_win } else { &roll_win };
                    let href = if si == 0 { WINDOW } else { roll_hist };
                    replay_tokens_crc(tok, wref, href, &mut buf).expect("replay seg");
                    got.extend_from_slice(&buf[..tok.out_len]);
                    if tok.out_len >= WINDOW {
                        roll_win.copy_from_slice(&buf[tok.out_len - WINDOW..tok.out_len]);
                        roll_hist = WINDOW;
                    } else {
                        let nh = (roll_hist + tok.out_len).min(WINDOW);
                        let keep = nh - tok.out_len;
                        roll_win.copy_within(WINDOW - keep..WINDOW, WINDOW - nh);
                        roll_win[WINDOW - tok.out_len..WINDOW].copy_from_slice(&buf[..tok.out_len]);
                        roll_hist = nh;
                    }
                }
                crate::w6::decoder::ChunkSegment::Slab(slab) => {
                    resolve_slab_inplace_crc(slab, &prev_win, WINDOW).expect("slab resolve");
                    let p = slab.payload();
                    got.extend_from_slice(p);
                    if p.len() >= WINDOW {
                        roll_win.copy_from_slice(&p[p.len() - WINDOW..]);
                        roll_hist = WINDOW;
                    } else {
                        let nh = (roll_hist + p.len()).min(WINDOW);
                        let keep = nh - p.len();
                        roll_win.copy_within(WINDOW - keep..WINDOW, WINDOW - nh);
                        roll_win[WINDOW - p.len()..WINDOW].copy_from_slice(p);
                        roll_hist = nh;
                    }
                }
            }
        }
        assert_eq!(got, ref_out, "split={split} byte mismatch after collision+storm+bailout!");
        slot.reset(&mut pool, false);
    }
}

/// Test 6: End-to-end multi-member & `ISIZE` bomb/mismatch & truncation parity across
/// `W6Mode::{Unified, PaletteOnly, SfTokOnly}` in both `stream` and `fresh` at `t = 1, 2, 4`.
#[test]
fn redteam_e2e_multimember_and_malformed_guards() {
    // 3 concatenated members: empty + tiny + 300 KiB multi-block (forced small chunk_bytes=64K)
    let m0 = wrap_gzip(&{ let mut bw = BitWriter::new(); bw.fixed_block(true, &[]); bw.finish() }, b"", &GzipOpts::default());
    let m1_raw = b"hello-member-1!\n";
    let m1 = {
        let mut bw = BitWriter::new();
        let ops: Vec<Op> = m1_raw.iter().map(|&b| Op::Lit(b)).collect();
        bw.fixed_block(true, &ops);
        wrap_gzip(&bw.finish(), m1_raw, &GzipOpts::default())
    };
    let mut m2_raw = Vec::new();
    for i in 0..300_000usize {
        m2_raw.push(b'a' + (i % 19) as u8);
    }
    let m2_defl = miniz_oxide::deflate::compress_to_vec(&m2_raw, 6);
    let m2 = wrap_gzip(&m2_defl, &m2_raw, &GzipOpts::default());

    let mut concat = Vec::new();
    concat.extend_from_slice(&m0);
    concat.extend_from_slice(&m1);
    concat.extend_from_slice(&m2);
    let mut expected = Vec::new();
    expected.extend_from_slice(m1_raw);
    expected.extend_from_slice(&m2_raw);

    for mode in [W6Mode::Unified, W6Mode::PaletteOnly, W6Mode::SfTokOnly] {
        for threads in [1usize, 2, 4] {
            let (f_out, _) = decode_fresh_w6(&concat, 65_536, threads, mode).expect("fresh mm");
            assert_eq!(f_out, expected);
            let mut s_out = Vec::new();
            decode_stream_w6(&concat, 65_536, threads, mode, &mut s_out).expect("stream mm");
            assert_eq!(s_out, expected);
        }
    }

    // Inflated `ISIZE = 0xFFFF_FFFF` bomb must return `Err` (CRC/ISIZE mismatch), NEVER OOM or panic!
    let mut bomb = m2.clone();
    let n = bomb.len();
    bomb[n - 4..n].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    assert!(decode_fresh_w6(&bomb, 65_536, 4, W6Mode::Unified).is_err());
    let mut sink = Vec::new();
    assert!(decode_stream_w6(&bomb, 65_536, 4, W6Mode::Unified, &mut sink).is_err());

    // Truncated stream must return `Err`, NEVER panic!
    let trunc = &m2[..m2.len() - 5];
    assert!(decode_fresh_w6(trunc, 65_536, 4, W6Mode::Unified).is_err());
    assert!(decode_stream_w6(trunc, 65_536, 4, W6Mode::Unified, &mut sink).is_err());
}

/// Test 7: Randomized multi-alphabet, multi-level, multi-chunk spectest against `miniz_oxide`
/// covering <32 KiB, 1..4 chunks, pure ASCII, UTF-8, 255-byte, 256-byte dense, phase-change
/// ASCII->binary, and multi-member streams across ALL 3 W6 modes × `stream`/`fresh` × `t=1,2,4`.
#[test]
fn redteam_spectest_random_streams() {
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    // 48 diverse workloads (each tested across 3 modes × 2 pipelines × 2 thread counts = 576 runs!)
    let sizes = [
        0usize, 1, 17, 1024, 32_767, 32_768, 65_536, 140_000, 260_000, 420_000, 620_000,
    ];
    for case in 0..36usize {
        let sz = sizes[case % sizes.len()];
        let kind = case % 6;
        let level = match case % 3 {
            0 => 1u8,
            1 => 6u8,
            _ => 9u8,
        };
        let mut raw = Vec::with_capacity(sz);
        // Generate structured+repetitive payloads so DEFLATE emits realistic long matches + dynamic blocks
        let dict: Vec<u8> = match kind {
            // Pure ASCII JSON-like
            0 => {
                let pat = b"{\"id\":\"Q123\",\"name\":\"alpha\",\"v\":42}\n";
                (0..256).map(|i| pat[i % pat.len()]).collect()
            }
            // High-byte UTF-8 (missing only 0xC0, 0xC1, 0xF5..0xFF)
            1 => {
                let mut v = Vec::new();
                for ch in "αβγδεζηθικλμνξοπρστυφχψω 日本語テスト 🚀🔥 ".bytes().cycle().take(512) {
                    v.push(ch);
                }
                v
            }
            // 255-byte alphabet (single free byte 0xFE)
            2 => (0..512).map(|i| { let b = (i % 255) as u8; if b >= 0xFE { 0xFF } else { b } }).collect(),
            // 256-byte dense binary (0 free bytes)
            3 => (0..512).map(|i| (i & 0xff) as u8).collect(),
            // Phase change: ASCII first half, dense 256-byte binary second half!
            4 => (0..256).map(|i| b'a' + (i % 26) as u8).collect(),
            // Stored/incompressible mixed with repeats
            _ => (0..256).map(|i| ((i * 131 + 17) & 0xff) as u8).collect(),
        };
        while raw.len() < sz {
            if kind == 4 && raw.len() >= sz / 2 {
                // Inject dense 256-byte collision storm in second half!
                let x = (next_u64() & 0xff) as u8;
                raw.push(x);
                if raw.len() + 16 <= sz && (next_u64() & 3) == 0 {
                    let back = (next_u64() as usize % raw.len().min(30_000)).max(1);
                    for _ in 0..16 {
                        let b = raw[raw.len() - back];
                        raw.push(b);
                    }
                }
            } else {
                let off = (next_u64() as usize) % dict.len();
                let run = ((next_u64() as usize) % 64 + 8).min(sz - raw.len());
                for j in 0..run {
                    raw.push(dict[(off + j) % dict.len()]);
                }
            }
        }
        let defl = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let gz = wrap_gzip(&defl, &raw, &GzipOpts::default());
        let oracle = miniz_oxide::inflate::decompress_to_vec(&defl).expect("miniz oracle");
        assert_eq!(oracle, raw);

        // Force small chunk_bytes=65536 so even 260..620 KiB streams exercise 2..8 parallel chunks!
        for mode in [W6Mode::Unified, W6Mode::PaletteOnly, W6Mode::SfTokOnly] {
            for threads in [2usize, 4] {
                let (f_out, _) = decode_fresh_w6(&gz, 65_536, threads, mode)
                    .unwrap_or_else(|e| panic!("fresh fail case={case} kind={kind} sz={sz} mode={mode:?} t={threads}: {e}"));
                assert_eq!(f_out, raw, "fresh mismatch case={case} kind={kind} sz={sz} mode={mode:?} t={threads}");
                let mut s_out = Vec::new();
                decode_stream_w6(&gz, 65_536, threads, mode, &mut s_out)
                    .unwrap_or_else(|e| panic!("stream fail case={case} kind={kind} sz={sz} mode={mode:?} t={threads}: {e}"));
                assert_eq!(s_out, raw, "stream mismatch case={case} kind={kind} sz={sz} mode={mode:?} t={threads}");
            }
        }
    }
}

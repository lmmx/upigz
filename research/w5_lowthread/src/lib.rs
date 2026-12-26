#![forbid(unsafe_code)]
//! Wave 5 Low-Thread Composition (`1T` & `2T`) — 100% Safe Rust (`0 unsafe`).
//!
//! Composes surviving Wave 4 low-thread mechanisms:
//! - `direct_1t`: `direct_u8` + `L2` two-tier copy + inline `build_opt` + optional
//!   3-step-preserving `UNCOND_DIST_REFILL` (`L983` cleanup) + `L4` (`128–192 KiB` ring
//!   + inline `64 KiB` stripe CRC-32) + bomb-safe `ISIZE` prealloc + strict `data_len` bounds.
//! - `split_direct_2t`: Asymmetric `Split-Direct` 2T upgraded with `L2` copy on Core 0 and
//!   replay, inline `build_opt`, 8-byte zero-padded `lits`, reusable `Box<[u16; WINDOW]>`
//!   slots + single persistent worker thread across super-chunks, and explicit `no-6A` vs
//!   `with-6A` extinction ablation.
//! - `decoupled_spsc_2t`: Non-speculative `TokensOnlyParser -> SafeSpscRing -> ReplayWindow+CRC`
//!   with safe bounded-spin atomic SPSC ring (`CachePadded<AtomicUsize>` + `spin_loop()` before
//!   `Condvar` park), `L2` replay copy, 8-byte zero-padded `lits`, and `16k`/`64k` slabs.
//! - `m3a_lin_composed_2t`: Matched read-only baseline from `upigz_integration_candidate`.
//!
//! Preserves all W1–W4 STOPs (no `L1`, no `6B`/`6C`, no `2-lit` / 2-step loop, no `CRC-offload`).

pub mod decoupled_spsc_2t;
pub mod direct_1t;
pub mod fast_tables;
pub mod l2_copy;
pub mod sha256;
pub mod split_direct_2t;
pub mod tokens_6a;
pub mod tokens_only;

#[cfg(test)]
mod tests {
    use crate::decoupled_spsc_2t::{
        decode_fresh_spsc_sized, decode_stream_spsc_sized, DecoupledScratch, CMDS_16K, CMDS_64K,
        LITS_16K, LITS_64K,
    };
    use crate::direct_1t::{
        decode_fresh_l4_ring, decode_fresh_prealloc, decode_stream_l4_ring, pad_input,
        DirectDecoder, L4_RING_128K, L4_RING_192K,
    };
    use crate::split_direct_2t::{
        decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, ExecMode, SplitConfig,
        SplitStreamScratch,
    };
    use upigz_integration_candidate::adversarial_suite;
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};

    #[test]
    fn adversarial_suite_all_545_zero_gaps() {
        let results = adversarial_suite::run_all();
        assert_eq!(results.len(), 545, "expected 545 checks, got {}", results.len());
        let mut fail = 0;
        let mut panic_cnt = 0;
        let mut gap = 0;
        for r in &results {
            match r.outcome {
                adversarial_suite::Outcome::Pass => {}
                adversarial_suite::Outcome::Fail => {
                    eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                    fail += 1;
                }
                adversarial_suite::Outcome::Panic => {
                    eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                    panic_cnt += 1;
                }
                adversarial_suite::Outcome::KnownGap => {
                    eprintln!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
                    gap += 1;
                }
            }
        }
        assert_eq!((fail, panic_cnt, gap), (0, 0, 0));
    }

    #[test]
    fn limit_le_out_margin_zero_panic() {
        let payload = b"hello world! ".repeat(50);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let padded = pad_input(&deflate);
        let mut dec = DirectDecoder::new();
        for &lim in &[0usize, 1, 2, 3, 16, 64, 320, 321, 322, 323, 324, 512] {
            let mut out = vec![0u8; lim + 16];
            let r = dec.decode_raw(&padded, 0, deflate.len(), &mut out, lim);
            if lim < payload.len() {
                assert!(r.is_err(), "expected Err for lim={lim}");
            } else {
                let (n, _) = r.expect("expected Ok");
                assert_eq!(&out[..n], &payload[..]);
            }
        }
    }

    #[test]
    fn strict_rfc1952_invalid_parity_all_w5_engines() {
        let payload = b"RFC 1952 header verification payload with flags and FHCRC".repeat(12);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"ABCD"),
            fname: Some(b"w5.bin"),
            fcomment: Some(b"lowthread composition"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = pad_input(&gz);
        let hdr_end = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0).unwrap();

        let check_ok = |label: &str, buf: &[u8], len: usize| {
            let (a, _) = decode_fresh_prealloc::<false>(buf, len).expect(label);
            assert_eq!(a, payload, "{label} direct_prealloc");
            let (b, _) = decode_fresh_prealloc::<true>(buf, len).expect(label);
            assert_eq!(b, payload, "{label} direct_prealloc_sr");
            let (c, _) = decode_fresh_l4_ring::<false>(buf, len, L4_RING_192K).expect(label);
            assert_eq!(c, payload, "{label} direct_l4_192k");
            let mut s = Vec::new();
            decode_stream_l4_ring::<false, _>(buf, len, L4_RING_128K, &mut s).expect(label);
            assert_eq!(s, payload, "{label} direct_l4_128k");
            for use_6a in [false, true] {
                let cfg = SplitConfig {
                    use_6a,
                    ..SplitConfig::default()
                };
                let (d, _) = decode_fresh_padded_with_stats(buf, len, cfg).expect(label);
                assert_eq!(d, payload, "{label} sd_fresh 6a={use_6a}");
                let mut sc = SplitStreamScratch::new();
                s.clear();
                decode_stream_padded_with_scratch(buf, len, cfg, &mut s, &mut sc).expect(label);
                assert_eq!(s, payload, "{label} sd_stream 6a={use_6a}");
            }
            let (e, _) = decode_fresh_spsc_sized(buf, len, CMDS_16K, LITS_16K).expect(label);
            assert_eq!(e, payload, "{label} spsc_16k_fresh");
            let mut dsc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
            s.clear();
            decode_stream_spsc_sized(buf, len, CMDS_16K, LITS_16K, &mut s, &mut dsc).expect(label);
            assert_eq!(s, payload, "{label} spsc_16k_stream");
        };
        check_ok("valid_flagged", &padded, gz.len());

        let check_err = |label: &str, bad: &[u8]| {
            let bp = pad_input(bad);
            let n = bad.len();
            assert!(decode_fresh_prealloc::<false>(&bp, n).is_err(), "{label} direct_prealloc");
            assert!(decode_fresh_prealloc::<true>(&bp, n).is_err(), "{label} direct_prealloc_sr");
            assert!(decode_fresh_l4_ring::<false>(&bp, n, L4_RING_192K).is_err(), "{label} direct_l4");
            let mut sink = Vec::new();
            assert!(decode_stream_l4_ring::<false, _>(&bp, n, L4_RING_192K, &mut sink).is_err(), "{label} direct_l4_s");
            for use_6a in [false, true] {
                let cfg = SplitConfig { use_6a, ..SplitConfig::default() };
                assert!(decode_fresh_padded_with_stats(&bp, n, cfg).is_err(), "{label} sd_fresh 6a={use_6a}");
                let mut sc = SplitStreamScratch::new();
                sink.clear();
                assert!(decode_stream_padded_with_scratch(&bp, n, cfg, &mut sink, &mut sc).is_err(), "{label} sd_stream 6a={use_6a}");
            }
            assert!(decode_fresh_spsc_sized(&bp, n, CMDS_16K, LITS_16K).is_err(), "{label} spsc_fresh");
            let mut dsc = DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K);
            sink.clear();
            assert!(decode_stream_spsc_sized(&bp, n, CMDS_16K, LITS_16K, &mut sink, &mut dsc).is_err(), "{label} spsc_stream");
        };

        // Corrupt FHCRC.
        let mut bad_fhcrc = gz.clone();
        bad_fhcrc[hdr_end - 1] ^= 0xFF;
        check_err("bad_fhcrc", &bad_fhcrc);

        // Corrupt CRC-32 and ISIZE.
        let mut bad_crc = gz.clone();
        let len = bad_crc.len();
        bad_crc[len - 8] ^= 1;
        check_err("bad_crc", &bad_crc);
        let mut bad_isize = gz.clone();
        bad_isize[len - 1] ^= 1;
        check_err("bad_isize", &bad_isize);

        // Reserved flags.
        let mut bad_flg = gz.clone();
        bad_flg[3] |= 0x20;
        check_err("reserved_flg", &bad_flg);

        // Truncations including `gz.len() - 1` (never reading into `IN_PAD`!).
        for cut in [0usize, 1, 5, 10, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 4, gz.len() - 1] {
            check_err(&format!("trunc_{cut}"), &gz[..cut]);
        }

        // Trailing garbage.
        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        check_err("trailing_garbage", &garb);
    }

    #[test]
    fn injected_false_positive_s1_recovers_byte_exact() {
        // Multi-block stream > 128 KiB raw so we can inject a guaranteed wrong bit position.
        let mut raw = Vec::new();
        for i in 0..8000usize {
            raw.extend_from_slice(format!("{{\"id\":{i},\"msg\":\"alpha beta gamma delta {i}\"}}\n").as_bytes());
        }
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);
        let hdr_end = upigz_integration_candidate::m3a::gzip::parse_header(&gz, 0).unwrap();
        let fake_bp = (hdr_end as u64 + (deflate.len() as u64) / 3) * 8 + 3;

        for use_6a in [false, true] {
            let cfg = SplitConfig {
                use_6a,
                force_split: true,
                force_split_bp: Some(fake_bp),
                ..SplitConfig::default()
            };
            let (out_f, st_f) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg).unwrap();
            assert_eq!(out_f, raw, "fresh FP recovery mismatch 6a={use_6a}");
            assert_eq!(st_f.fp_fallbacks + st_f.c1_fallbacks, 1, "expected fallback 6a={use_6a}");

            let mut out_s = Vec::new();
            let mut sc = SplitStreamScratch::new();
            let st_s = decode_stream_padded_with_scratch(&padded, gz.len(), cfg, &mut out_s, &mut sc).unwrap();
            assert_eq!(out_s, raw, "stream FP recovery mismatch 6a={use_6a}");
            assert_eq!(st_s.fp_fallbacks + st_s.c1_fallbacks, 1, "expected stream fallback 6a={use_6a}");
        }
    }

    #[test]
    fn concat_multimember_and_overlapping_copies() {
        let mut ops = Vec::new();
        for dist in 1usize..=12 {
            for b in 0..dist {
                ops.push(Op::Lit(b'A' + b as u8));
            }
            for _ in 0..40 {
                ops.push(Op::Match(258, dist));
            }
        }
        let overlap_raw = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &ops);
        let overlap_def = bw.finish();

        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let p_main = b"{\"k\":\"wave5_lowthread_composition\"}\n".repeat(4000);
        let mut gz = Vec::new();
        for (p, d) in [
            (p_empty, miniz_oxide::deflate::compress_to_vec(p_empty, 6)),
            (p_short, miniz_oxide::deflate::compress_to_vec(p_short, 6)),
            (overlap_raw.as_slice(), overlap_def),
            (p_main.as_slice(), miniz_oxide::deflate::compress_to_vec(&p_main, 6)),
        ] {
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
        }
        let mut want = Vec::new();
        want.extend_from_slice(p_empty);
        want.extend_from_slice(p_short);
        want.extend_from_slice(&overlap_raw);
        want.extend_from_slice(&p_main);
        let padded = pad_input(&gz);

        let (a, _) = decode_fresh_prealloc::<false>(&padded, gz.len()).unwrap();
        assert_eq!(a, want);
        let (a2, _) = decode_fresh_prealloc::<true>(&padded, gz.len()).unwrap();
        assert_eq!(a2, want);
        let mut s = Vec::new();
        decode_stream_l4_ring::<false, _>(&padded, gz.len(), L4_RING_192K, &mut s).unwrap();
        assert_eq!(s, want);
        s.clear();
        decode_stream_l4_ring::<true, _>(&padded, gz.len(), L4_RING_128K, &mut s).unwrap();
        assert_eq!(s, want);

        for use_6a in [false, true] {
            for mode in [ExecMode::Pipelined, ExecMode::Barrier] {
                let cfg = SplitConfig {
                    use_6a,
                    exec_mode: mode,
                    force_split: true,
                    ..SplitConfig::default()
                };
                let (b, _) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg).unwrap();
                assert_eq!(b, want, "sd fresh 6a={use_6a} mode={mode:?}");
                s.clear();
                let mut sc = SplitStreamScratch::new();
                decode_stream_padded_with_scratch(&padded, gz.len(), cfg, &mut s, &mut sc).unwrap();
                assert_eq!(s, want, "sd stream 6a={use_6a} mode={mode:?}");
            }
        }

        for (cc, lc) in [(CMDS_16K, LITS_16K), (CMDS_64K, LITS_64K)] {
            let (c, _) = decode_fresh_spsc_sized(&padded, gz.len(), cc, lc).unwrap();
            assert_eq!(c, want, "spsc fresh {cc}");
            s.clear();
            let mut dsc = DecoupledScratch::with_slab_size(cc, lc);
            decode_stream_spsc_sized(&padded, gz.len(), cc, lc, &mut s, &mut dsc).unwrap();
            assert_eq!(s, want, "spsc stream {cc}");
        }
    }

    #[test]
    fn literal_depleted_match_storm_zero_regression_correctness() {
        // Exercises the 8-byte zero-pad `lits` fix on `dist=1, len=258` and `dist=16, len=64`!
        let mut raw = Vec::new();
        raw.extend(std::iter::repeat(b'X').take(200_000));
        let d = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);

        let (a, _) = decode_fresh_prealloc::<false>(&padded, gz.len()).unwrap();
        assert_eq!(a, raw);
        for use_6a in [false, true] {
            let cfg = SplitConfig {
                use_6a,
                force_split: true,
                small_fallback_gz: 0,
                ..SplitConfig::default()
            };
            let (b, _) = decode_fresh_padded_with_stats(&padded, gz.len(), cfg).unwrap();
            assert_eq!(b, raw);
            let mut s = Vec::new();
            let mut sc = SplitStreamScratch::new();
            decode_stream_padded_with_scratch(&padded, gz.len(), cfg, &mut s, &mut sc).unwrap();
            assert_eq!(s, raw);
        }
        let (c, _) = decode_fresh_spsc_sized(&padded, gz.len(), CMDS_16K, LITS_16K).unwrap();
        assert_eq!(c, raw);
    }
}

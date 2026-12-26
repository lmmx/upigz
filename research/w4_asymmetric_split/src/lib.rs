#![forbid(unsafe_code)]
//! Wave 4 Asymmetric `Split-Direct` Hybrid (`#![forbid(unsafe_code)]`, zero `unsafe`).

pub mod direct_u8;
pub mod sha256;
pub mod split_direct;

#[cfg(test)]
mod tests {
    use crate::direct_u8::{DirectDecoder, DirectOutcome};
    use crate::split_direct::{
        decode_direct_1t_fresh_padded, decode_fresh_padded_with_stats,
        decode_stream_padded_with_scratch, ExecMode, SplitConfig, SplitStreamScratch,
    };
    use upigz_integration_candidate::adversarial_suite;
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
    use upigz_integration_candidate::m3a::finder::pad_input;
    use upigz_integration_candidate::m3a::gzip::parse_header;

    #[test]
    fn limit_le_out_margin_zero_panic() {
        let payload = b"hello split-direct! ".repeat(50);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let padded = pad_input(&deflate);
        let mut dec = DirectDecoder::new();
        for &lim in &[0usize, 1, 2, 3, 16, 64, 320, 321, 322, 323, 324, 512] {
            let mut out = vec![0u8; lim.max(322 + 4096)];
            // Test full fresh decode on small buffer path as well via `fast_bce::Decoder`.
            let mut fdec = upigz_integration_candidate::fast_bce::Decoder::default();
            let mut small_out = vec![0u8; lim + 16];
            let r = fdec.decode(&padded, 0, &mut small_out, lim);
            if lim < payload.len() {
                assert!(r.is_err(), "expected Err for lim={lim}");
            } else {
                let (n, _) = r.expect("expected Ok");
                assert_eq!(&small_out[..n], &payload[..]);
            }
            if lim >= payload.len() {
                let res = dec.decode_fresh_direct(&padded, 0, &mut out, None).unwrap();
                match res {
                    DirectOutcome::Eof { out_len, .. } => assert_eq!(&out[..out_len], &payload[..]),
                    _ => panic!("expected Eof"),
                }
            }
        }
    }

    #[test]
    fn strict_fhcrc_flags_truncation_trailing_garbage() {
        let payload = b"RFC 1952 Split-Direct header and trailer parity test ".repeat(20);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"W4SD"),
            fname: Some(b"split.bin"),
            fcomment: Some(b"asymmetric hybrid"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = pad_input(&gz);
        let cfg = SplitConfig {
            force_split: true,
            ..SplitConfig::default()
        };
        let (out, _) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg).unwrap();
        assert_eq!(out, payload);

        let mut sout = Vec::new();
        let mut sc = SplitStreamScratch::new();
        decode_stream_padded_with_scratch(&padded, gz.len(), &cfg, &mut sout, &mut sc).unwrap();
        assert_eq!(sout, payload);

        let hdr_end = parse_header(&gz, 0).unwrap();
        let mut bad_crc = gz.clone();
        bad_crc[hdr_end - 1] ^= 0xFF;
        let bad_pad = pad_input(&bad_crc);
        assert!(decode_fresh_padded_with_stats(&bad_pad, bad_crc.len(), &cfg).is_err());

        for cut in [
            0usize,
            1,
            5,
            10,
            hdr_end - 1,
            hdr_end + 1,
            gz.len() - 9,
            gz.len() - 4,
            gz.len() - 1,
        ] {
            let t = &gz[..cut];
            let tp = pad_input(t);
            assert!(
                decode_fresh_padded_with_stats(&tp, t.len(), &cfg).is_err(),
                "expected Err at cut={cut}"
            );
            let mut tmp = Vec::new();
            assert!(
                decode_stream_padded_with_scratch(&tp, t.len(), &cfg, &mut tmp, &mut sc).is_err(),
                "expected stream Err at cut={cut}"
            );
        }

        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        let gp = pad_input(&garb);
        assert!(decode_fresh_padded_with_stats(&gp, garb.len(), &cfg).is_err());
    }

    #[test]
    fn injected_false_positive_s1_recovers_byte_exact() {
        // Construct a multi-block payload (~1.5 MiB) so Core 0 actually crosses the injected
        // false-positive `s_1` bit position (13 bits inside block 1, NOT a block boundary).
        let mut raw = Vec::with_capacity(1536 * 1024);
        let mut seed = 0xCAFE_BABE_1234_5678u64;
        for i in 0..(1536 * 1024) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            raw.push(((i as u64 ^ (seed >> 58)) & 0x7F) as u8);
        }
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let body = parse_header(&gz, 0).unwrap();
        let padded = pad_input(&gz);

        // Inject a guaranteed non-boundary bit position mid-stream (offset ~50% + 3 bits).
        let fake_bp = (body as u64 * 8) + ((gz.len() - 8 - body) as u64 * 4) + 3;
        let cfg = SplitConfig {
            force_split: true,
            force_split_bp: Some(fake_bp),
            ..SplitConfig::default()
        };

        // Fresh mode: must cross `fake_bp`, abort Core 1, recover seamlessly, match byte-exact!
        let (out, stats) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg).unwrap();
        assert_eq!(out, raw, "fresh mismatch after injected FP s_1");
        assert_eq!(
            stats.fp_fallbacks, 1,
            "expected exactly 1 fp_fallback, got {stats:?}"
        );

        // Stream mode: same exact recovery!
        let mut sout = Vec::new();
        let mut sc = SplitStreamScratch::new();
        let sstats =
            decode_stream_padded_with_scratch(&padded, gz.len(), &cfg, &mut sout, &mut sc).unwrap();
        assert_eq!(sout, raw, "stream mismatch after injected FP s_1");
        assert_eq!(
            sstats.fp_fallbacks, 1,
            "expected exactly 1 stream fp_fallback, got {sstats:?}"
        );
    }

    #[test]
    fn real_split_hit_fresh_and_stream_barrier_and_pipelined() {
        let _ = crate::split_direct::shared_lut();
        // Multi-block moderately compressible stream (~1 MiB compressed, multiple dynamic blocks).
        let mut raw = Vec::with_capacity(2 * 1024 * 1024);
        let mut seed = 0xDEAD_BEEF_9988_7766u64;
        for blk in 0..16usize {
            // Alternate semi-random alphabet blocks so deflate flushes multiple dynamic blocks.
            let base = b'a' + (blk as u8 % 8) * 3;
            let span = 20 + (blk as u64 % 32);
            for j in 0..(128 * 1024) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if j % 5 == 0 {
                    raw.push(b'\n');
                } else {
                    raw.push(base.wrapping_add((seed >> 40) as u8 % span as u8));
                }
            }
        }
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);

        for mode in [ExecMode::Pipelined, ExecMode::Barrier] {
            let cfg = SplitConfig {
                force_split: true,
                exec_mode: mode,
                ..SplitConfig::default()
            };
            let (out, stats) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg).unwrap();
            assert_eq!(out, raw, "fresh mismatch mode={mode:?}");
            assert_eq!(stats.split_hits, 1, "expected split hit in {mode:?}: {stats:?}");

            let mut sout = Vec::new();
            let mut sc = SplitStreamScratch::new();
            let sstats =
                decode_stream_padded_with_scratch(&padded, gz.len(), &cfg, &mut sout, &mut sc)
                    .unwrap();
            assert_eq!(sout, raw, "stream mismatch mode={mode:?}");
            assert_eq!(sstats.split_hits, 1, "expected stream split hit in {mode:?}: {sstats:?}");
        }

        let (d1, _) = decode_direct_1t_fresh_padded(&padded, gz.len()).unwrap();
        assert_eq!(d1, raw);
    }

    #[test]
    fn concat_multimember_and_overlapping_copies() {
        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let p_main = b"{\"k\":\"w4_split_direct_multimember\"}\n".repeat(4000);
        let mut gz = Vec::new();
        let mut want = Vec::new();
        for p in [p_empty, p_short, p_main.as_slice()] {
            let d = miniz_oxide::deflate::compress_to_vec(p, 6);
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
            want.extend_from_slice(p);
        }
        let padded = pad_input(&gz);
        let cfg = SplitConfig::default();
        let (out, _) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg).unwrap();
        assert_eq!(out, want);
        let mut sout = Vec::new();
        let mut sc = SplitStreamScratch::new();
        decode_stream_padded_with_scratch(&padded, gz.len(), &cfg, &mut sout, &mut sc).unwrap();
        assert_eq!(sout, want);

        for dist in 1usize..=12 {
            let mut ops = Vec::new();
            for b in 0..dist {
                ops.push(Op::Lit(b'A' + b as u8));
            }
            for _ in 0..160 {
                ops.push(Op::Match(258, dist));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
            let padded = pad_input(&gz);
            let (out, _) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg).unwrap();
            assert_eq!(out, raw, "overlap mismatch dist={dist}");
        }
    }

    #[test]
    fn adversarial_suite_all_545_zero_gaps() {
        let results = adversarial_suite::run_all();
        assert_eq!(results.len(), 545);
        let mut bad = 0;
        for r in &results {
            if !matches!(r.outcome, adversarial_suite::Outcome::Pass) {
                eprintln!("NON-PASS [{}] {}: {:?}", r.category, r.id, r.outcome);
                bad += 1;
            }
        }
        assert_eq!(bad, 0);
    }
}

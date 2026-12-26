#![forbid(unsafe_code)]
//! Wave 4 research crate: non-speculative 2-thread Decoupled Functional Pipeline.
//!
//! 100% safe Rust (`#![forbid(unsafe_code)]`, zero `unsafe`).

pub mod pipeline;
pub mod tokens_only;

#[cfg(test)]
mod tests {
    use super::*;
    use upigz_integration_candidate::adversarial_suite;
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
    use upigz_integration_candidate::fast_bce;
    use upigz_integration_candidate::m3a::finder::pad_input;
    use upigz_integration_candidate::m3a::gzip::parse_header;

    fn decode_all_arms(padded: &[u8], data_len: usize) -> Result<Vec<u8>, &'static str> {
        let (f2, _) = pipeline::decode_decoupled_2t_fresh(padded, data_len)?;
        let mut s2 = Vec::new();
        pipeline::decode_decoupled_2t_stream(padded, data_len, &mut s2)?;
        assert_eq!(s2, f2, "decoupled_2t stream != fresh");

        let (fb, _) = pipeline::decode_barrier_1t_fresh(padded, data_len)?;
        assert_eq!(fb, f2, "barrier_1t fresh != decoupled_2t");
        let mut sb = Vec::new();
        let mut sc = pipeline::DecoupledScratch::default();
        pipeline::decode_barrier_1t_stream(padded, data_len, &mut sb, &mut sc)?;
        assert_eq!(sb, f2, "barrier_1t stream != decoupled_2t");

        let (fd, _) = pipeline::decode_direct_u8_1t_fresh(padded, data_len)?;
        assert_eq!(fd, f2, "direct_u8_1t fresh != decoupled_2t");
        let mut sd = Vec::new();
        pipeline::decode_direct_u8_1t_stream(padded, data_len, &mut sd)?;
        assert_eq!(sd, f2, "direct_u8_1t stream != decoupled_2t");

        let mut sco = Vec::new();
        pipeline::decode_crc_offload_2t_stream(padded, data_len, &mut sco)?;
        assert_eq!(sco, f2, "crc_offload_2t stream != decoupled_2t");

        Ok(f2)
    }

    #[test]
    fn limit_le_322_zero_panic() {
        let payload = b"hello world! ".repeat(50);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let padded = pad_input(&deflate);
        let mut dec = fast_bce::Decoder::default();
        for &lim in &[0usize, 1, 2, 3, 16, 64, 320, 321, 322, 323, 324, 512] {
            let mut out = vec![0u8; lim + 16];
            let r = dec.decode(&padded, 0, &mut out, lim);
            if lim < payload.len() {
                assert!(r.is_err(), "expected Err for lim={lim}");
            } else {
                let (n, _) = r.expect("expected Ok");
                assert_eq!(&out[..n], &payload[..]);
            }
        }
    }

    #[test]
    fn strict_rfc1952_invalid_stream_parity() {
        let payload = b"RFC 1952 strict header/trailer/flags/truncation payload!".repeat(12);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"ABCD"),
            fname: Some(b"w4.bin"),
            fcomment: Some(b"decoupled pipeline test"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = pad_input(&gz);
        assert_eq!(decode_all_arms(&padded, gz.len()).unwrap(), payload);

        let hdr_end = parse_header(&gz, 0).unwrap();

        // Corrupt FHCRC.
        let mut bad_fhcrc = gz.clone();
        bad_fhcrc[hdr_end - 1] ^= 0xFF;
        let p = pad_input(&bad_fhcrc);
        assert!(pipeline::decode_decoupled_2t_fresh(&p, bad_fhcrc.len()).is_err());
        assert!(pipeline::decode_decoupled_2t_stream(&p, bad_fhcrc.len(), &mut Vec::new()).is_err());

        // Reserved header flag bits set.
        let mut bad_flg = gz.clone();
        bad_flg[3] |= 0x20;
        let p = pad_input(&bad_flg);
        assert!(pipeline::decode_decoupled_2t_fresh(&p, bad_flg.len()).is_err());

        // Corrupt CRC-32 trailer.
        let mut bad_crc = gz.clone();
        let n = bad_crc.len();
        bad_crc[n - 8] ^= 0x01;
        let p = pad_input(&bad_crc);
        assert!(pipeline::decode_decoupled_2t_fresh(&p, n).is_err());
        assert!(pipeline::decode_decoupled_2t_stream(&p, n, &mut Vec::new()).is_err());
        assert!(pipeline::decode_crc_offload_2t_stream(&p, n, &mut Vec::new()).is_err());

        // Corrupt ISIZE trailer.
        let mut bad_isize = gz.clone();
        bad_isize[n - 1] ^= 0x01;
        let p = pad_input(&bad_isize);
        assert!(pipeline::decode_decoupled_2t_fresh(&p, n).is_err());
        assert!(pipeline::decode_decoupled_2t_stream(&p, n, &mut Vec::new()).is_err());

        // Truncations at every boundary.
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
            let tp = pad_input(&gz[..cut]);
            assert!(
                pipeline::decode_decoupled_2t_fresh(&tp, cut).is_err(),
                "fresh cut={cut}"
            );
            assert!(
                pipeline::decode_decoupled_2t_stream(&tp, cut, &mut Vec::new()).is_err(),
                "stream cut={cut}"
            );
        }

        // Trailing garbage rejected.
        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        let gp = pad_input(&garb);
        assert!(pipeline::decode_decoupled_2t_fresh(&gp, garb.len()).is_err());
        assert!(pipeline::decode_decoupled_2t_stream(&gp, garb.len(), &mut Vec::new()).is_err());

        // Invalid hlit > 286 and hdist > 30 dynamic block headers.
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(2, 2); // BTYPE=2 (dynamic)
        bw.put_bits(30, 5); // HLIT = 287 (> 286!)
        bw.put_bits(0, 5);
        bw.put_bits(0, 4);
        let d_bad = bw.finish();
        let g_bad = wrap_gzip(&d_bad, b"", &GzipOpts::default());
        let p_bad = pad_input(&g_bad);
        assert!(pipeline::decode_decoupled_2t_fresh(&p_bad, g_bad.len()).is_err());
    }

    #[test]
    fn multimember_and_stored_and_overlaps() {
        // Multi-member: empty + 2-byte "[\n" + payload + stored block.
        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let p_main = b"{\"k\":\"w4_decoupled_pipeline_value\"}\n".repeat(4000);
        let mut seed = 0xDEAD_BEEF_CAFE_BABEu64;
        let mut p_stored = Vec::with_capacity(200_000);
        for _ in 0..200_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            p_stored.push((seed & 0xFF) as u8);
        }
        let mut gz = Vec::new();
        let mut want = Vec::new();
        for (p, lvl) in [
            (p_empty, 6u8),
            (p_short, 6),
            (p_main.as_slice(), 6),
            (p_stored.as_slice(), 0),
        ] {
            let d = miniz_oxide::deflate::compress_to_vec(p, lvl);
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
            want.extend_from_slice(p);
        }
        let padded = pad_input(&gz);
        assert_eq!(decode_all_arms(&padded, gz.len()).unwrap(), want);

        // Overlapping matches dist=1..=12, len=258.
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
            assert_eq!(decode_all_arms(&padded, gz.len()).unwrap(), raw);
        }
    }

    #[test]
    fn adversarial_suite_545_zero_gaps() {
        let results = adversarial_suite::run_all();
        assert_eq!(results.len(), 545);
        let mut fail = 0;
        let mut panic_cnt = 0;
        let mut gap = 0;
        for r in &results {
            match r.outcome {
                adversarial_suite::Outcome::Pass => {}
                adversarial_suite::Outcome::Fail => fail += 1,
                adversarial_suite::Outcome::Panic => panic_cnt += 1,
                adversarial_suite::Outcome::KnownGap => gap += 1,
            }
        }
        assert_eq!((fail, panic_cnt, gap), (0, 0, 0));
    }

    #[test]
    fn invalid_incomplete_and_oversubscribed_huffman() {
        // Single-symbol dynamic block with EOB only (RFC 1951 incomplete code, valid!)
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(2, 2); // BTYPE=2
        bw.put_bits(0, 5); // HLIT=257
        bw.put_bits(0, 5); // HDIST=1
        bw.put_bits(15, 4); // HCLEN=19
        let ord: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        // Precode: sym 1 -> len 1, sym 18 -> len 1 (complete!)
        let mut pl = [0u32; 19];
        pl[0] = 1;
        pl[1] = 2;
        pl[18] = 2;
        for &idx in &ord {
            bw.put_bits(pl[idx], 3);
        }
        // Codewords: sym 0 -> 0 (1b), sym 1 -> 10 (2b), sym 18 -> 11 (2b)
        // Encode 256 zeros: 138 + 118
        bw.put_bits(0b11, 2); // sym 18
        bw.put_bits(127, 7); // 138 zeros
        bw.put_bits(0b11, 2); // sym 18
        bw.put_bits(107, 7); // 118 zeros
        bw.put_bits(0b01, 2); // sym 1 (10 reversed = 01) -> len 1 for sym 256 (EOB)
        bw.put_bits(0, 1); // sym 0 -> dist[0] = 0
        bw.put_bits(0, 1); // EOB (sym 256, codeword 0)
        let d = bw.finish();
        let gz = wrap_gzip(&d, b"", &GzipOpts::default());
        let p = pad_input(&gz);
        assert_eq!(decode_all_arms(&p, gz.len()).unwrap(), b"");

        // Over-subscribed precode: 3 symbols all length 1 -> must return Err!
        let mut bw2 = BitWriter::new();
        bw2.put_bits(1, 1);
        bw2.put_bits(2, 2);
        bw2.put_bits(0, 5);
        bw2.put_bits(0, 5);
        bw2.put_bits(0, 4); // HCLEN=4 -> syms 16, 17, 18, 0
        bw2.put_bits(1, 3);
        bw2.put_bits(1, 3);
        bw2.put_bits(1, 3);
        bw2.put_bits(0, 3);
        let d2 = bw2.finish();
        let g2 = wrap_gzip(&d2, b"", &GzipOpts::default());
        let p2 = pad_input(&g2);
        assert!(pipeline::decode_decoupled_2t_fresh(&p2, g2.len()).is_err());
        assert!(pipeline::decode_decoupled_2t_stream(&p2, g2.len(), &mut Vec::new()).is_err());
    }
}

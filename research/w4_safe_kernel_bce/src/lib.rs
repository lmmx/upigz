#![forbid(unsafe_code)]
//! Wave 4 safe-build kernel + BCE research crate (`w4_safe_kernel_bce`).
//!
//! 100% safe Rust (`#![forbid(unsafe_code)]`, zero `unsafe`).

pub mod ctrl;
pub mod safe_v2;
pub mod stats;

#[cfg(test)]
mod tests {
    use super::*;
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
    use upigz_integration_candidate::m3a::gzip::parse_header;

    #[test]
    fn limit_le_out_margin_zero_panic_all_arms() {
        let payload = b"hello world! ".repeat(50);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let padded = ctrl::pad_input(&deflate);
        let mut d0 = safe_v2::Decoder::<false, false, false>::default();
        let mut d1 = safe_v2::Decoder::<true, false, false>::default();
        let mut d2 = safe_v2::Decoder::<false, true, false>::default();
        let mut d3 = safe_v2::Decoder::<false, false, true>::default();
        let mut dc = safe_v2::Decoder::<true, true, true>::default();
        for &lim in &[0usize, 1, 2, 3, 16, 64, 320, 321, 322, 323, 324, 512, 650, 1024] {
            for arm in 0..5 {
                let mut out = vec![0u8; lim + 16];
                let r = match arm {
                    0 => d0.decode(&padded, 0, &mut out, lim),
                    1 => d1.decode(&padded, 0, &mut out, lim),
                    2 => d2.decode(&padded, 0, &mut out, lim),
                    3 => d3.decode(&padded, 0, &mut out, lim),
                    _ => dc.decode(&padded, 0, &mut out, lim),
                };
                if lim < payload.len() {
                    assert!(r.is_err(), "arm={arm} lim={lim} expected Err");
                } else {
                    let (n, _) = r.expect("expected Ok");
                    assert_eq!(&out[..n], &payload[..], "arm={arm} lim={lim}");
                }
            }
        }
    }

    #[test]
    fn strict_rfc1952_fhcrc_flags_truncation_invalid() {
        let payload = b"RFC 1952 header verification payload with flags and FHCRC".repeat(12);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"W4EX"),
            fname: Some(b"safe_v2.bin"),
            fcomment: Some(b"w4 safe kernel bce"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = ctrl::pad_input(&gz);
        let mut buf = vec![0u8; payload.len() + 1024];
        let (n, _) = ctrl::decode_safe_v2_prealloc::<true, true, true>(&padded, gz.len(), &mut buf)
            .expect("valid flagged gzip");
        assert_eq!(&buf[..n], &payload[..]);

        let mut ring = vec![0u8; 65536];
        let mut sink = Vec::new();
        ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
            &padded,
            gz.len(),
            65536,
            &mut ring,
            &mut sink,
        )
        .expect("valid ring gzip");
        assert_eq!(sink, payload);

        // Corrupt FHCRC.
        let hdr_end = parse_header(&gz, 0).unwrap();
        let mut bad = gz.clone();
        bad[hdr_end - 1] ^= 0xFF;
        let bad_pad = ctrl::pad_input(&bad);
        assert!(ctrl::decode_safe_v2_prealloc::<true, true, true>(&bad_pad, bad.len(), &mut buf).is_err());

        // Truncated streams.
        for cut in [0usize, 1, 5, 10, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 4, gz.len() - 1] {
            let t = &gz[..cut];
            let tp = ctrl::pad_input(t);
            assert!(
                ctrl::decode_safe_v2_prealloc::<true, true, true>(&tp, t.len(), &mut buf).is_err(),
                "expected Err at cut={cut}"
            );
            sink.clear();
            assert!(
                ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(&tp, t.len(), 65536, &mut ring, &mut sink).is_err(),
                "ring expected Err at cut={cut}"
            );
        }

        // Trailing garbage.
        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        let gp = ctrl::pad_input(&garb);
        assert!(ctrl::decode_safe_v2_prealloc::<true, true, true>(&gp, garb.len(), &mut buf).is_err());

        // Bad CRC / ISIZE.
        let mut bad_crc = gz.clone();
        let g = bad_crc.len();
        bad_crc[g - 8] ^= 1;
        let bcp = ctrl::pad_input(&bad_crc);
        assert!(ctrl::decode_safe_v2_prealloc::<true, true, true>(&bcp, bad_crc.len(), &mut buf).is_err());
        let mut bad_isize = gz.clone();
        bad_isize[g - 1] ^= 1;
        let bip = ctrl::pad_input(&bad_isize);
        assert!(ctrl::decode_safe_v2_prealloc::<true, true, true>(&bip, bad_isize.len(), &mut buf).is_err());
    }

    #[test]
    fn header_ok_rejects_hlit_hdist_and_incomplete() {
        let mut dec = safe_v2::Decoder::<true, true, true>::default();
        // hlit = 287 (> 286): bfinal=0, btype=2 (10), hlit-257=30 (11110)
        let mut bw = BitWriter::new();
        bw.put_bits(0, 1);
        bw.put_bits(2, 2);
        bw.put_bits(30, 5);
        bw.put_bits(0, 5);
        bw.put_bits(0, 4);
        bw.put_bits(0, 32);
        let d = bw.finish();
        let p = ctrl::pad_input(&d);
        assert!(!dec.header_ok(&p, 0));

        // hdist = 31 (> 30)
        let mut bw2 = BitWriter::new();
        bw2.put_bits(0, 1);
        bw2.put_bits(2, 2);
        bw2.put_bits(0, 5);
        bw2.put_bits(30, 5);
        bw2.put_bits(0, 4);
        bw2.put_bits(0, 32);
        let d2 = bw2.finish();
        let p2 = ctrl::pad_input(&d2);
        assert!(!dec.header_ok(&p2, 0));

        // Incomplete precode (single symbol length 1)
        let mut bw3 = BitWriter::new();
        bw3.put_bits(0, 1);
        bw3.put_bits(2, 2);
        bw3.put_bits(0, 5);
        bw3.put_bits(0, 5);
        bw3.put_bits(0, 4); // hclen = 4
        bw3.put_bits(1, 3);
        bw3.put_bits(0, 3);
        bw3.put_bits(0, 3);
        bw3.put_bits(0, 3);
        bw3.put_bits(0, 32);
        let d3 = bw3.finish();
        let p3 = ctrl::pad_input(&d3);
        assert!(!dec.header_ok(&p3, 0));
    }

    #[test]
    fn overlapping_matches_dist_1_to_35_len_3_to_258() {
        let mut dec_c = safe_v2::Decoder::<true, true, true>::default();
        let mut dec_2 = safe_v2::Decoder::<false, true, false>::default();
        let mut buf = vec![0u8; 65536];
        let blen = buf.len();
        let mut ring = vec![0u8; 65536];
        for dist in 1usize..=35 {
            for &len in &[3usize, 4, 7, 8, 9, 15, 16, 17, 31, 32, 33, 64, 129, 258] {
                let mut ops = Vec::new();
                for b in 0..dist {
                    ops.push(Op::Lit((b'A' + (b % 26) as u8) as u8));
                }
                for _ in 0..6 {
                    ops.push(Op::Match(len, dist));
                }
                let raw = apply_ops(&[], &ops).unwrap();
                let mut bw = BitWriter::new();
                bw.fixed_block(true, &ops);
                let d = bw.finish();
                let p = ctrl::pad_input(&d);
                let (n1, _) = dec_c.decode(&p, 0, &mut buf, blen).unwrap();
                assert_eq!(&buf[..n1], &raw[..], "composed dist={dist} len={len}");
                let (n2, _) = dec_2.decode(&p, 0, &mut buf, blen).unwrap();
                assert_eq!(&buf[..n2], &raw[..], "l2 dist={dist} len={len}");
                let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
                let gzp = ctrl::pad_input(&gz);
                let mut sink = Vec::new();
                ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                    &gzp, gz.len(), 65536, &mut ring, &mut sink,
                ).unwrap();
                assert_eq!(sink, raw, "ring dist={dist} len={len}");
            }
        }
    }

    #[test]
    fn multimember_and_stored_ring_wrap() {
        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let mut seed = 0xDEAD_BEEF_CAFE_BABEu64;
        let mut p_rand = Vec::with_capacity(200_000);
        for _ in 0..200_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            p_rand.push((seed & 0xFF) as u8);
        }
        let p_rep = b"{\"alpha\":123,\"beta\":\"safe_v2_ring_test\"}\n".repeat(4000);
        let mut gz = Vec::new();
        let mut want = Vec::new();
        for (p, lvl) in [(p_empty, 6), (p_short, 6), (p_rand.as_slice(), 0), (p_rep.as_slice(), 6)] {
            let d = miniz_oxide::deflate::compress_to_vec(p, lvl);
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
            want.extend_from_slice(p);
        }
        let padded = ctrl::pad_input(&gz);
        for &cap in &[65536usize, 131072, 196608, 262144] {
            let mut ring = vec![0u8; cap];
            let mut sink = Vec::new();
            ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                &padded, gz.len(), cap, &mut ring, &mut sink,
            ).unwrap();
            assert_eq!(sink, want, "ring cap={cap}");
        }
    }
}

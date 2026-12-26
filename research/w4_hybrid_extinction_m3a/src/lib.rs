#![forbid(unsafe_code)]
//! Wave 4 Peer 6: Hybrid Extinction (6A) & Slice-Backed Token Constructor (6B) for M3a-lin.
//!
//! Zero `unsafe` (`#![forbid(unsafe_code)]`).

pub mod census;
pub mod fast_tables;
pub mod pipeline;
pub mod sha256;
pub mod tokens;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{decode_fresh_padded_w4, decode_stream_padded_w4, W4StreamScratch};
    use crate::tokens::{window_is_concrete_early_exit, RewindSize, WINDOW};
    use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
    use upigz_integration_candidate::m3a::finder::pad_input;
    use upigz_integration_candidate::m3a::gzip::parse_header;

    #[test]
    fn sha256_empty_and_abc() {
        assert_eq!(
            sha256::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn window_or_scan_exact() {
        let mut w = vec![0u16; WINDOW];
        assert!(window_is_concrete_early_exit(&w));
        w[WINDOW - 1] = 256;
        assert!(!window_is_concrete_early_exit(&w));
        w[WINDOW - 1] = 255;
        assert!(window_is_concrete_early_exit(&w));
        w[0] = 33023;
        assert!(!window_is_concrete_early_exit(&w));
        w[0] = 0;
        w[12345] = 0x0100;
        assert!(!window_is_concrete_early_exit(&w));
    }

    #[test]
    fn extinction_midblock_and_stored_boundaries() {
        // Construct a gzip with:
        //  1. 100 KiB of concrete literals/matches (triggers rewind extinction at ~64 KiB)
        //  2. Stored block of length 32767 (just under WINDOW) followed by match
        //  3. Stored block of length 32768 (exact WINDOW, O(1) trigger!) followed by matches
        //  4. Stored block of length 65535 (max RFC 1951 stored block)
        let mut seed = 0xDEAD_BEEF_1234_5678u64;
        let mut raw = Vec::new();
        let mut bw = BitWriter::new();

        // Block 1: 100 KiB dynamic/fixed concrete payload (no references to initial window).
        let mut ops1 = Vec::new();
        for i in 0..70_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ops1.push(Op::Lit(((seed ^ i as u64) & 0xFF) as u8));
        }
        for _ in 0..200 {
            ops1.push(Op::Match(200, 100));
        }
        raw = apply_ops(&raw, &ops1).unwrap();
        bw.fixed_block(false, &ops1);

        // Block 2: stored block of exact length 32768 (triggers O(1) stored extinction on chunk boundaries too).
        let mut s32k = Vec::with_capacity(WINDOW);
        for i in 0..WINDOW {
            s32k.push(((i * 37 + 13) & 0xFF) as u8);
        }
        raw.extend_from_slice(&s32k);
        bw.stored_block(false, &s32k);

        // Block 3: matches reaching back up to 32768 into stored block.
        let ops3 = vec![Op::Match(258, 32768), Op::Match(258, 12345), Op::Lit(0x42), Op::Match(200, 1)];
        let more3 = apply_ops(&raw, &ops3).unwrap();
        raw.extend_from_slice(&more3);
        bw.fixed_block(false, &ops3);

        // Block 4: stored block of length 32767 (just below threshold).
        let s32k_m1 = &s32k[..WINDOW - 1];
        raw.extend_from_slice(s32k_m1);
        bw.stored_block(true, s32k_m1);

        let deflate = bw.finish();
        let ref_dec = miniz_oxide::inflate::decompress_to_vec(&deflate).expect("miniz ref");
        assert_eq!(ref_dec, raw, "miniz_oxide disagrees with test fixture");
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = pad_input(&gz);

        for &cb in &[16 * 1024usize, 64 * 1024usize, 1024 * 1024usize] {
            for &t in &[1usize, 2, 4] {
                let r00 = decode_fresh_padded_w4::<false, false>(&padded, gz.len(), t, cb, RewindSize::R192K);
                let r10 = decode_fresh_padded_w4::<true, false>(&padded, gz.len(), t, cb, RewindSize::R192K);
                let r01 = decode_fresh_padded_w4::<false, true>(&padded, gz.len(), t, cb, RewindSize::R192K);
                let r11 = decode_fresh_padded_w4::<true, true>(&padded, gz.len(), t, cb, RewindSize::R192K);
                eprintln!("cb={cb} t={t} 00={:?} 6A={:?} 6B={:?} 6AB={:?}", r00.as_ref().map(|x| x.1.extinct_chunks), r10.as_ref().map(|x| x.1.extinct_chunks), r01.as_ref().map(|x| x.1.extinct_chunks), r11.as_ref().map(|x| x.1.extinct_chunks));
                let (out, st) = r11.expect("fresh 6AB");
                assert_eq!(out, raw, "fresh mismatch cb={cb} t={t}");
                assert!(st.extinct_chunks > 0, "expected extinction cb={cb} t={t}");

                let mut s_out = Vec::new();
                let sst = decode_stream_padded_w4::<true, true>(
                    &padded, gz.len(), t, cb, t + 2, RewindSize::R192K, &mut s_out, &mut W4StreamScratch::default(),
                )
                .expect("stream 6AB");
                assert_eq!(s_out, raw, "stream mismatch cb={cb} t={t}");
                assert!(sst.extinct_chunks > 0, "expected stream extinction cb={cb} t={t}");
            }
        }
    }

    #[test]
    fn fp_recovery_after_extinction_preserves_tail() {
        // Build a stream starting with a stored block >= 32K containing fake dynamic block headers
        // (0b100 = BFINAL=0, BTYPE=2 with valid HLIT/HDIST/precode patterns) inside its payload,
        // forcing the finder to plant speculative starts inside an extinct chunk's tail.
        let mut raw = Vec::with_capacity(600 * 1024);
        // Embed realistic dynamic-header bit patterns repeatedly.
        let pattern = [0x04u8, 0x00, 0x6d, 0xdb, 0xb6, 0x6d, 0xdb, 0xb6, 0x00, 0x00, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc];
        while raw.len() < 400 * 1024 {
            raw.extend_from_slice(&pattern);
        }
        // Add 200 KiB of repetitive compressible data after stored block.
        let tail_pat = b"extinct_fp_recovery_test_payload_0123456789abcdef\n";
        while raw.len() < 600 * 1024 {
            raw.extend_from_slice(tail_pat);
        }
        let mut bw = BitWriter::new();
        let fake_hdr = upigz_integration_candidate::bitwriter::make_fake_dynamic_header_bytes();
        let mut stored_fp = Vec::with_capacity(400 * 1024);
        while stored_fp.len() < 400 * 1024 {
            stored_fp.extend_from_slice(&fake_hdr);
            stored_fp.extend_from_slice(&pattern);
        }
        stored_fp.truncate(400 * 1024);
        for (idx, chunk) in stored_fp.chunks(40_000).enumerate() {
            let is_last = idx == 9;
            let _ = is_last;
            bw.stored_block(false, chunk);
        }
        let ops_end = vec![Op::Lit(0x55), Op::Match(258, 32768), Op::Match(258, 1234)];
        let mut raw_fp = stored_fp.clone();
        raw_fp.extend_from_slice(&apply_ops(&raw_fp, &ops_end).unwrap());
        bw.fixed_block(true, &ops_end);
        let d_fp = bw.finish();
        let gz_fp = wrap_gzip(&d_fp, &raw_fp, &GzipOpts::default());
        let pad_fp = pad_input(&gz_fp);

        // Also build a single-member stream that starts with a 40 KiB stored block (triggers
        // extinction with prefix_len == 0!) and immediately follows with a fixed block.
        let mut bw2 = BitWriter::new();
        bw2.stored_block(false, &raw[..40_000]);
        let ops_after = vec![Op::Lit(0xAA), Op::Match(258, 32768), Op::Match(258, 100)];
        let mut raw2 = raw[..40_000].to_vec();
        raw2.extend_from_slice(&apply_ops(&raw2, &ops_after).unwrap());
        bw2.fixed_block(true, &ops_after);
        let d2 = bw2.finish();
        let gz2 = wrap_gzip(&d2, &raw2, &GzipOpts::default());
        let pad2 = pad_input(&gz2);

        for (name, p, len, want) in [
            ("stored_40k_with_fake_headers", &pad_fp, gz_fp.len(), &raw_fp),
            ("prefix_zero_stored_plus_fixed", &pad2, gz2.len(), &raw2),
        ] {
            for &t in &[1usize, 2, 4] {
                let (out, st) = decode_fresh_padded_w4::<true, true>(
                    p, len, t, 64 * 1024, RewindSize::R192K,
                )
                .unwrap_or_else(|e| panic!("{name} fresh t={t}: {e}"));
                assert_eq!(&out, want, "{name} fresh mismatch t={t}");
                eprintln!("{name} t={t}: ext={} stored={} fp={}", st.extinct_chunks, st.extinct_by_stored, st.fp_recoveries);
                assert!(st.extinct_by_stored > 0, "{name} expected stored extinction");

                let mut s_out = Vec::new();
                let sst = decode_stream_padded_w4::<true, true>(
                    p, len, t, 64 * 1024, t + 2, RewindSize::R192K, &mut s_out, &mut W4StreamScratch::default(),
                )
                .unwrap_or_else(|e| panic!("{name} stream t={t}: {e}"));
                assert_eq!(&s_out, want, "{name} stream mismatch t={t}");
                assert!(sst.extinct_by_stored > 0, "{name} expected stream stored extinction");
            }
        }
    }

    #[test]
    fn rfc1952_invalid_stream_parity_all_w4_arms() {
        let payload = b"RFC 1952 invalid-stream parity check across W4 arms".repeat(20);
        let d = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"EX"),
            fname: Some(b"f.bin"),
            fcomment: Some(b"cm"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&d, &payload, &opts);
        let hdr_end = parse_header(&gz, 0).unwrap();

        let mut bad_fhcrc = gz.clone();
        bad_fhcrc[hdr_end - 1] ^= 0xFF;
        let mut bad_flags = gz.clone();
        bad_flags[3] |= 0x20;
        let mut bad_crc = gz.clone();
        let n = bad_crc.len();
        bad_crc[n - 8] ^= 0x01;
        let mut bad_isize = gz.clone();
        bad_isize[n - 1] ^= 0x01;
        let mut trailing = gz.clone();
        trailing.extend_from_slice(b"junk");

        let mut cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", vec![]),
            ("bad_fhcrc", bad_fhcrc),
            ("bad_flags", bad_flags),
            ("bad_crc", bad_crc),
            ("bad_isize", bad_isize),
            ("trailing", trailing),
        ];
        for cut in [1usize, 5, hdr_end - 1, hdr_end + 1, n - 9, n - 1] {
            cases.push(("trunc", gz[..cut].to_vec()));
        }

        // Dynamic block with hlit > 286 (HLIT=30 => 287).
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(2, 2); // BTYPE=2
        bw.put_bits(30, 5); // HLIT=30 -> 287 (>286)
        bw.put_bits(0, 5);
        bw.put_bits(0, 4);
        cases.push(("hlit_gt_286", wrap_gzip(&bw.finish(), &[], &GzipOpts::default())));

        // Dynamic block with hdist > 30 (HDIST=30 => 31).
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(2, 2);
        bw.put_bits(0, 5);
        bw.put_bits(30, 5); // HDIST=30 -> 31 (>30)
        bw.put_bits(0, 4);
        cases.push(("hdist_gt_30", wrap_gzip(&bw.finish(), &[], &GzipOpts::default())));

        // Dynamic block with incomplete Huffman code (only symbol 256 with length 1 -> unused branch).
        let mut bw = BitWriter::new();
        let mut lit_lens = [0u8; 257];
        lit_lens[256] = 1;
        let dist_lens = [0u8; 1];
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        // Note: a valid single-symbol EOB block is accepted by RFC 1951 (unused code 1),
        // so test an over-subscribed precode/code that MUST return Err.
        let _ = bw;
        let mut bw_over = BitWriter::new();
        let mut over_lens = [0u8; 257];
        over_lens[0] = 1;
        over_lens[1] = 1;
        over_lens[256] = 1; // sum = 3/2 > 1 (over-subscribed)
        bw_over.dynamic_block_simple(true, &over_lens, &[0], &[]);
        cases.push(("oversubscribed", wrap_gzip(&bw_over.finish(), &[], &GzipOpts::default())));

        for (label, data) in cases {
            let p = pad_input(&data);
            assert!(decode_fresh_padded_w4::<false, false>(&p, data.len(), 2, 128, RewindSize::R192K).is_err(), "00 fresh {label}");
            assert!(decode_fresh_padded_w4::<true, false>(&p, data.len(), 2, 128, RewindSize::R192K).is_err(), "6A fresh {label}");
            assert!(decode_fresh_padded_w4::<false, true>(&p, data.len(), 2, 128, RewindSize::R192K).is_err(), "6B fresh {label}");
            assert!(decode_fresh_padded_w4::<true, true>(&p, data.len(), 2, 128, RewindSize::R192K).is_err(), "6AB fresh {label}");

            let mut out = Vec::new();
            assert!(decode_stream_padded_w4::<true, true>(&p, data.len(), 2, 128, 4, RewindSize::R192K, &mut out, &mut W4StreamScratch::default()).is_err(), "6AB stream {label}");
        }
    }
}

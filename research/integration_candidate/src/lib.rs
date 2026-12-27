#![forbid(unsafe_code)]
//! Wave 3 100% safe-Rust (`#![forbid(unsafe_code)]`) integration candidate crate for `lmmx/upigz`.
//!
//! Zero `csrc/isal_shim.c` requirement, zero `unsafe` anywhere.
//! Exposes all 5 matched composition arms in one binary:
//! - `m3a_lin_composed`: `R192K` + `fast_bce` + `replay_bce` + `build_opt` (1-lit) + `lut16_nib`
//!   (32 KiB L1d + stored fallback) + stripe-CRC + reusable `M3aStreamScratch`
//! - `m1_lin_composed`: `R192K` + `fast_bce` + `build_opt` + `lut16_nib` + stripe-CRC +
//!   reusable `StreamScratch`
//! - `m0_branchless_composed`: `u16` + `fast_bce` + `build_opt` + `lut16_nib` +
//!   `resolve_m0_fastskip_8x` + stripe-CRC + reusable `M0StreamScratch`
//! - `m3a_lin_base`: uncomposed W2 `M3a-lin` ablation arm
//! - `m0_master`: unmodified control semantics reference

pub mod adv_shims;
pub mod adversarial_suite;
pub mod bitwriter;
pub mod fast_bce;
pub mod lut_finder;
pub mod m0_e2e;
pub mod m1;
pub mod m3a;
pub mod resolve_m0;
pub mod stream_io;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitwriter::{wrap_gzip, GzipOpts};
    use crate::m0_e2e::{M0StreamScratch, ResolveMode};
    use crate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
    use crate::m3a::{M3aStreamScratch, RewindSize};

    #[test]
    fn limit_le_out_margin_zero_panic() {
        let payload = b"hello world! ".repeat(50);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let padded = m3a::finder::pad_input(&deflate);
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
    fn strict_fhcrc_and_flags_and_truncation() {
        let payload = b"RFC 1952 header verification payload with flags and FHCRC".repeat(10);
        let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let opts = GzipOpts {
            fextra: Some(b"ABCD"),
            fname: Some(b"test.bin"),
            fcomment: Some(b"integration candidate"),
            fhcrc: true,
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&deflate, &payload, &opts);
        let padded = m3a::finder::pad_input(&gz);
        let (out, _) = m3a::decode_fresh_padded_composed_stats(
            &padded,
            gz.len(),
            2,
            128,
            RewindSize::R192K,
        )
        .expect("valid flagged gzip");
        assert_eq!(out, payload);

        // Corrupt FHCRC (2 bytes immediately before deflate body).
        let hdr_end = m3a::gzip::parse_header(&gz, 0).unwrap();
        let mut bad_crc = gz.clone();
        bad_crc[hdr_end - 1] ^= 0xFF;
        let bad_pad = m3a::finder::pad_input(&bad_crc);
        assert!(m3a::decode_fresh_padded_composed_stats(
            &bad_pad,
            bad_crc.len(),
            2,
            128,
            RewindSize::R192K
        )
        .is_err());

        // Truncated inputs must return clean Err (never panic).
        for cut in [0usize, 1, 5, 10, hdr_end - 1, hdr_end + 1, gz.len() - 9, gz.len() - 4, gz.len() - 1] {
            let t = &gz[..cut];
            let tp = m3a::finder::pad_input(t);
            assert!(
                m3a::decode_fresh_padded_composed_stats(&tp, t.len(), 2, 128, RewindSize::R192K)
                    .is_err(),
                "expected Err at truncation cut={cut}"
            );
        }

        // Trailing garbage must be rejected.
        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        let gp = m3a::finder::pad_input(&garb);
        assert!(m3a::decode_fresh_padded_composed_stats(
            &gp,
            garb.len(),
            2,
            128,
            RewindSize::R192K
        )
        .is_err());
    }

    #[test]
    fn concat_multimember_all_five_arms() {
        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let p_main = b"{\"k\":\"integration_candidate_value\"}\n".repeat(4000);
        let mut gz = Vec::new();
        for p in [p_empty, p_short, p_main.as_slice()] {
            let d = miniz_oxide::deflate::compress_to_vec(p, 6);
            gz.extend_from_slice(&wrap_gzip(&d, p, &GzipOpts::default()));
        }
        let mut want = Vec::new();
        want.extend_from_slice(p_empty);
        want.extend_from_slice(p_short);
        want.extend_from_slice(&p_main);
        let padded = m3a::finder::pad_input(&gz);

        for &t in &[1usize, 2, 4] {
            let cap = t + 2;
            let (a, _) = m3a::decode_fresh_padded_composed_stats(&padded, gz.len(), t, 8192, RewindSize::R192K).unwrap();
            assert_eq!(a, want);
            let mut s = Vec::new();
            m3a::decode_stream_padded_composed_with_scratch(&padded, gz.len(), t, 8192, cap, RewindSize::R192K, &mut s, &mut M3aStreamScratch::default()).unwrap();
            assert_eq!(s, want);

            let (b, _) = m1_lin::decode_fresh_padded(&padded, gz.len(), t, 8192).unwrap();
            assert_eq!(b, want);
            s.clear();
            m1_lin::decode_stream_padded_with_scratch(&padded, gz.len(), t, 8192, cap, &mut s, &mut M1StreamScratch::default()).unwrap();
            assert_eq!(s, want);

            let (c, _) = m0_e2e::decode_fresh_padded(&padded, gz.len(), t, 8192, ResolveMode::BranchlessComposed).unwrap();
            assert_eq!(c, want);
            s.clear();
            m0_e2e::decode_stream_padded(&padded, gz.len(), t, 8192, cap, ResolveMode::BranchlessComposed, &mut s, &mut M0StreamScratch::default()).unwrap();
            assert_eq!(s, want);

            let (d, _) = m3a::decode_fresh_padded_stats(&padded, gz.len(), t, 8192, RewindSize::R192K).unwrap();
            assert_eq!(d, want);
            let (e, _) = m0_e2e::decode_fresh_padded(&padded, gz.len(), t, 8192, ResolveMode::MasterHardBranch).unwrap();
            assert_eq!(e, want);
        }
    }

    #[test]
    fn stored_4m_lut16_nib_fallback_exact() {
        // Incompressible pseudo-random 1 MiB stream compressed at level 0 (stored blocks).
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let mut raw = Vec::with_capacity(1 << 20);
        for _ in 0..(1 << 20) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            raw.push((seed & 0xFF) as u8);
        }
        let d = miniz_oxide::deflate::compress_to_vec(&raw, 0);
        let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
        let padded = m3a::finder::pad_input(&gz);
        let body = m3a::gzip::parse_header(&gz, 0).unwrap();
        let starts = lut_finder::find_chunks_parallel_nibble(&padded, body, gz.len() - 8, 128 * 1024, 4);
        assert!(starts.len() >= 4, "expected stored fallback to find multiple chunks, got {}", starts.len() - 1);
        let (out, _) = m3a::decode_fresh_padded_composed_stats(&padded, gz.len(), 4, 128 * 1024, RewindSize::R192K).unwrap();
        assert_eq!(out, raw);
    }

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
    fn overlapping_copies_dist_1_to_12_len_258() {
        use crate::bitwriter::{apply_ops, BitWriter, Op};
        for dist in 1usize..=12 {
            let mut ops = Vec::new();
            for b in 0..dist {
                ops.push(Op::Lit((b'A' + b as u8) as u8));
            }
            for _ in 0..160 {
                ops.push(Op::Match(258, dist));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
            let padded = m3a::finder::pad_input(&gz);
            let (out, _) = m3a::decode_fresh_padded_composed_stats(
                &padded, gz.len(), 2, 1024, RewindSize::R192K,
            ).unwrap();
            assert_eq!(out, raw, "overlap mismatch dist={dist}");
        }
    }

    #[test]
    fn stream_io_tiny_window_multimember_flags_overlap_and_errors() {
        use std::io::Cursor;

        // 1. Multi-member: empty + "[\n" + flagged FHCRC member + >1 MiB compressible member
        //    decoded through a tiny 256 KiB compressed-input window (1T and 4T).
        let p_empty: &[u8] = b"";
        let p_short: &[u8] = b"[\n";
        let mut p_big = Vec::with_capacity(2 * 1024 * 1024);
        let mut seed = 0xCAFE_BABE_1234_5678u64;
        let sample = b"{\"entity\":\"Q42\",\"label\":\"Douglas Adams\",\"n\":123}\n";
        for i in 0..(2 * 1024 * 1024) {
            if i % 97 < 60 {
                p_big.push(sample[i % sample.len()]);
            } else {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                p_big.push(b'a' + ((seed & 15) as u8));
            }
        }
        let d_empty = miniz_oxide::deflate::compress_to_vec(p_empty, 6);
        let d_short = miniz_oxide::deflate::compress_to_vec(p_short, 6);
        let d_big = miniz_oxide::deflate::compress_to_vec(&p_big, 6);

        let mut gz = Vec::new();
        gz.extend_from_slice(&wrap_gzip(&d_empty, p_empty, &GzipOpts::default()));
        gz.extend_from_slice(&wrap_gzip(&d_short, p_short, &GzipOpts::default()));
        gz.extend_from_slice(&wrap_gzip(
            &d_big,
            &p_big,
            &GzipOpts {
                fextra: Some(b"EXTRA"),
                fname: Some(b"big.json"),
                fcomment: Some(b"bounded stream test"),
                fhcrc: true,
                ..GzipOpts::default()
            },
        ));
        let mut want = Vec::with_capacity(p_short.len() + p_big.len());
        want.extend_from_slice(p_empty);
        want.extend_from_slice(p_short);
        want.extend_from_slice(&p_big);

        for &t in &[1usize, 4] {
            let mut got = Vec::new();
            let st = stream_io::decode_stream_reader_with_window(
                Cursor::new(&gz),
                &mut got,
                t,
                64 * 1024,
                t + 2,
                RewindSize::R192K,
                256 * 1024,
            )
            .unwrap_or_else(|e| panic!("tiny window t={t} failed: {e}"));
            assert_eq!(st.members, 3);
            assert_eq!(got, want, "tiny window mismatch t={t}");
        }

        // 2. Truncated EOF at multiple points must return clean Err (never panic).
        //    Note: byte 20 is the exact end of member 1 (complete valid empty gzip member: 10+2+8 B).
        for &cut in &[0usize, 1, 9, 19, 21, 50, gz.len() / 2, gz.len() - 9, gz.len() - 4, gz.len() - 1] {
            let mut got = Vec::new();
            assert!(
                stream_io::decode_stream_reader_with_window(
                    Cursor::new(&gz[..cut]),
                    &mut got,
                    2,
                    64 * 1024,
                    4,
                    RewindSize::R192K,
                    256 * 1024,
                )
                .is_err(),
                "expected Err at truncation cut={cut}"
            );
        }

        // 3. Trailing garbage must return clean Err.
        let mut garb = gz.clone();
        garb.extend_from_slice(b"junk");
        let mut got = Vec::new();
        assert!(stream_io::decode_stream_reader_with_window(
            Cursor::new(&garb),
            &mut got,
            2,
            64 * 1024,
            4,
            RewindSize::R192K,
            256 * 1024,
        )
        .is_err());

        // 4. Corrupt FHCRC on member 3 must return clean Err.
        let m3_off = wrap_gzip(&d_empty, p_empty, &GzipOpts::default()).len()
            + wrap_gzip(&d_short, p_short, &GzipOpts::default()).len();
        let hdr_end = m3a::gzip::parse_header(&gz, m3_off).unwrap();
        let mut bad_fhcrc = gz.clone();
        bad_fhcrc[hdr_end - 1] ^= 0xFF;
        got.clear();
        assert!(stream_io::decode_stream_reader_with_window(
            Cursor::new(&bad_fhcrc),
            &mut got,
            2,
            64 * 1024,
            4,
            RewindSize::R192K,
            256 * 1024,
        )
        .is_err());

        // 5. Corrupt CRC-32 trailer must return clean Err.
        let mut bad_crc = gz.clone();
        let n = bad_crc.len();
        bad_crc[n - 8] ^= 0x01;
        got.clear();
        assert!(stream_io::decode_stream_reader_with_window(
            Cursor::new(&bad_crc),
            &mut got,
            2,
            64 * 1024,
            4,
            RewindSize::R192K,
            256 * 1024,
        )
        .is_err());

        // 6. Stored-block incompressible >512 KiB stream across 256 KiB window.
        let mut raw_s = Vec::with_capacity(600 * 1024);
        let mut s2 = 0x9988_7766_5544_3322u64;
        for _ in 0..(600 * 1024) {
            s2 ^= s2 << 13;
            s2 ^= s2 >> 7;
            s2 ^= s2 << 17;
            raw_s.push((s2 & 0xFF) as u8);
        }
        let d_s = miniz_oxide::deflate::compress_to_vec(&raw_s, 0);
        let gz_s = wrap_gzip(&d_s, &raw_s, &GzipOpts::default());
        got.clear();
        stream_io::decode_stream_reader_with_window(
            Cursor::new(&gz_s),
            &mut got,
            4,
            64 * 1024,
            6,
            RewindSize::R192K,
            256 * 1024,
        )
        .expect("stored block tiny window failed");
        assert_eq!(got, raw_s);
    }

    #[test]
    fn stream_io_tiny_window_overlapping_copies_dist_1_to_12() {
        use crate::bitwriter::{apply_ops, BitWriter, Op};
        use std::io::Cursor;

        // Multi-block stream exceeding 256 KiB compressed window isn't needed for overlap,
        // so concatenate many overlapping blocks > 300 KiB raw and force 256 KiB window.
        for dist in 1usize..=12 {
            let mut ops = Vec::new();
            for b in 0..dist {
                ops.push(Op::Lit(b'A' + (b as u8)));
            }
            for _ in 0..2000 {
                ops.push(Op::Match(258, dist));
            }
            let raw = apply_ops(&[], &ops).unwrap();
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
            let mut got = Vec::new();
            stream_io::decode_stream_reader_with_window(
                Cursor::new(&gz),
                &mut got,
                2,
                64 * 1024,
                4,
                RewindSize::R192K,
                256 * 1024,
            )
            .unwrap_or_else(|e| panic!("overlap tiny window dist={dist} failed: {e}"));
            assert_eq!(got, raw, "overlap tiny window mismatch dist={dist}");
        }
    }

    #[test]
    fn stream_io_tiny_window_wd64_exact_if_present() {
        let path = std::path::Path::new("/home/antigravity/upigz-corpora/wd-64.json.gz");
        if !path.exists() {
            return;
        }
        let gz = std::fs::read(path).expect("read wd-64.json.gz");
        let padded = m3a::finder::pad_input(&gz);
        let (want, _) = m3a::decode_fresh_padded_composed_stats(
            &padded,
            gz.len(),
            4,
            1024 * 1024,
            RewindSize::R192K,
        )
        .expect("fresh wd-64");

        let file = std::fs::File::open(path).expect("open wd-64.json.gz");
        let mut got = Vec::with_capacity(want.len());
        let st = stream_io::decode_stream_reader_with_window(
            file,
            &mut got,
            4,
            1024 * 1024,
            6,
            RewindSize::R192K,
            256 * 1024,
        )
        .expect("tiny-window stream_io wd-64");
        assert_eq!(st.out_bytes as usize, want.len());
        assert_eq!(got, want, "wd-64 tiny-window output mismatch");
    }

    #[test]
    fn decode_fresh_into_padded_all_arms_and_too_small_err() {
        let payload = b"Direct slice output verification payload for fresh backing modes!\n".repeat(4000);
        let d = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let gz = wrap_gzip(&d, &payload, &GzipOpts::default());
        let padded = m3a::finder::pad_input(&gz);

        let mut dst = vec![0u8; payload.len()];
        m3a::decode_fresh_into_padded_composed_stats(
            &padded,
            gz.len(),
            4,
            32 * 1024,
            RewindSize::R192K,
            &mut dst,
        )
        .unwrap();
        assert_eq!(dst, payload);

        dst.fill(0);
        m1_lin::decode_fresh_into_padded(&padded, gz.len(), 4, 32 * 1024, &mut dst).unwrap();
        assert_eq!(dst, payload);

        dst.fill(0);
        m0_e2e::decode_fresh_into_padded(
            &padded,
            gz.len(),
            4,
            32 * 1024,
            ResolveMode::BranchlessComposed,
            &mut dst,
        )
        .unwrap();
        assert_eq!(dst, payload);

        let mut tiny = vec![0u8; payload.len() - 1];
        assert!(m3a::decode_fresh_into_padded_composed_stats(
            &padded,
            gz.len(),
            4,
            32 * 1024,
            RewindSize::R192K,
            &mut tiny,
        )
        .is_err());
        assert!(m1_lin::decode_fresh_into_padded(&padded, gz.len(), 4, 32 * 1024, &mut tiny).is_err());
        assert!(m0_e2e::decode_fresh_into_padded(
            &padded,
            gz.len(),
            4,
            32 * 1024,
            ResolveMode::BranchlessComposed,
            &mut tiny,
        )
        .is_err());
    }
}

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
}

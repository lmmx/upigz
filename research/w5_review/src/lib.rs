#![forbid(unsafe_code)]
//! Independent Wave 5 Adversarial, Mathematical & Lean Semantic Twin Review (`upigz_w5_review`).
//!
//! Depends read-only on `upigz_w5_candidate` and `upigz_integration_candidate`.
//! Mirrors `lean/Wave5Composition.lean` line-by-line in `semantic_twin.rs`.

pub mod deflate_gen;
pub mod semantic_twin;
pub mod stress;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lean_semantic_twins_ge_25000_checks() {
        let (c1, c2, c3, c4) = semantic_twin::run_all_semantic_twins();
        let total = c1 + c2 + c3 + c4;
        println!(
            "SEMANTIC_TWIN_SUMMARY direct_after_death={c1} split_direct={c2} l2_copy={c3} zero_pad_lits={c4} total={total}"
        );
        assert!(total >= 25_000, "expected >= 25,000 twin checks, got {total}");
    }

    #[test]
    fn stress_overlapping_copies_all_boundaries() {
        stress::test_overlapping_copies_all_boundaries();
        println!("STRESS_OK overlapping_copies_all_boundaries");
    }

    #[test]
    fn stress_extinction_6a_invariants() {
        stress::test_extinction_invariants();
        println!("STRESS_OK extinction_6a_invariants");
    }

    #[test]
    fn stress_fake_gzip_headers_in_large_payloads() {
        let (stored_bounded, dyn_bounded) = stress::test_fake_gzip_headers_in_large_payloads();
        println!(
            "FAKE_HDR_FINDING stored_bounded_by_candidate={stored_bounded} dyn_bounded_by_candidate={dyn_bounded}"
        );
        // Correctness MUST hold regardless; log whether Finding F3 triggered parallelism loss.
    }

    #[test]
    fn stress_short_zero_lit_and_limit_322() {
        stress::test_short_zero_lit_and_limit_322();
        println!("STRESS_OK short_zero_lit_and_limit_322");
    }

    #[test]
    fn stress_crc_combine_and_isize_wraparound() {
        stress::test_crc_combine_and_isize_wraparound();
        println!("STRESS_OK crc_combine_and_isize_wraparound");
    }

    #[test]
    fn stress_multimember_and_malformed_parity() {
        let checks = stress::test_multimember_and_malformed_parity();
        println!("STRESS_OK multimember_and_malformed_parity checks={checks}");
        assert!(checks >= 500);
    }

    #[test]
    fn stress_finding_f1_double_refill_probe() {
        let (panics, errs) = stress::test_finding_f1_double_refill_probe();
        println!("F1_DOUBLE_REFILL_PROBE panics={panics} errs={errs}");
        assert_eq!(panics, 0, "double-refill probe panicked {panics} times");
    }

    #[test]
    fn stress_env_corpora_smoke() {
        let n = stress::test_env_corpora_smoke();
        println!("ENV_CORPORA_SMOKE verified={n}");
    }

    #[test]
    fn exact_head_f2_f3_f5_f8_closure_checks() {
        use upigz_w5_candidate::highthread::pipeline::{
            decode_fresh_w5, decode_stream_barrier_w5, decode_stream_pipelined_w5, W5StreamScratch,
        };
        use upigz_w5_candidate::highthread::tokens::RewindSize;
        use upigz_w5_candidate::lowthread::sha256::sha256_hex;
        use upigz_w5_candidate::lowthread::split_direct_2t::{
            decode_fresh_padded_with_stats, decode_stream_padded_with_scratch, SplitStreamScratch,
        };
        use upigz_w5_candidate::repairs::repaired_finder::{find_chunks_repaired, FinderConfig};
        use upigz_w5_candidate::{
            pad_input, run_fresh, run_stream, split_cfg, split_cfg_barrier, Arm, CandidatePools,
        };
        use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};

        // F2: Valid >= 1 MiB FNAME header w/ truncated body -> Err, zero panics (debug & release).
        let mut fname_gz = vec![0x1f, 0x8b, 0x08, 0x08, 0, 0, 0, 0, 0, 0x03];
        fname_gz.extend(std::iter::repeat_n(b'x', 1024 * 1024 + 32));
        fname_gz.push(0);
        let fp = pad_input(&fname_gz);
        for arm in [Arm::W5Candidate, Arm::W5SplitDirect2t, Arm::W5SplitDirect2tBarrier, Arm::W5Direct1t] {
            assert!(run_fresh(arm, &fp, fname_gz.len(), 2, 1024 * 1024).is_err());
            let mut o = Vec::new();
            let mut pools = CandidatePools::default();
            assert!(run_stream(arm, &fp, fname_gz.len(), 2, 1024 * 1024, &mut o, &mut pools).is_err());
        }

        // F3: Embedded valid 1f 8b 08 + stored block inside > 4 MiB single-member stored payload keeps >= 4 chunks at t=4.
        let fake_hdr: [u8; 17] = [
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03,
            0x01, 0x02, 0x00, 0xfd, 0xff, b'Z', b'Q',
        ];
        let mut raw = vec![0u8; 4 * 1024 * 1024 + 128 * 1024];
        let mut seed = 0xA0D1_7F3F_1122_3344u64;
        for b in &mut raw {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        raw[900_000..900_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        raw[2_400_000..2_400_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        let gz = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&raw, 0), &raw, &GzipOpts::default());
        let p = pad_input(&gz);
        let want_sha = sha256_hex(&raw);
        let plan = find_chunks_repaired(&p, 10, gz.len(), 512 * 1024, 4, FinderConfig::default());
        assert!(plan.bounded_by_candidate, "expected fake-header candidate bound");

        let mut o1 = Vec::new();
        let mut ht1 = W5StreamScratch::default();
        let st1 = decode_stream_pipelined_w5::<true, true, false, false, true>(
            &p, gz.len(), 4, 512 * 1024, 6, RewindSize::R192K, &mut o1, &mut ht1,
        ).unwrap();
        assert_eq!(sha256_hex(&o1), want_sha);
        assert!(st1.chunks_kept >= 4, "F3 pipelined chunks_kept={}", st1.chunks_kept);

        let mut o2 = Vec::new();
        let mut ht2 = W5StreamScratch::default();
        let st2 = decode_stream_barrier_w5::<true, true, false, false, true>(
            &p, gz.len(), 4, 512 * 1024, 6, RewindSize::R192K, &mut o2, &mut ht2,
        ).unwrap();
        assert_eq!(sha256_hex(&o2), want_sha);
        assert!(st2.chunks_kept >= 4, "F3 barrier chunks_kept={}", st2.chunks_kept);

        let (o3, st3) = decode_fresh_w5::<false, true, false, false, true>(
            &p, gz.len(), 4, 512 * 1024, RewindSize::R192K,
        ).unwrap();
        assert_eq!(sha256_hex(&o3), want_sha);
        assert!(st3.chunks_kept >= 4, "F3 fresh chunks_kept={}", st3.chunks_kept);

        // F5: Genuine Barrier ablation (barrier_syncs == split_hits >= 1 vs 0 in Pipelined).
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 \n";
        let mut d_raw = vec![0u8; 2 * 1024 * 1024];
        for b in &mut d_raw {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        let d_gz = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&d_raw, 6), &d_raw, &GzipOpts::default());
        let dp = pad_input(&d_gz);
        let d_sha = sha256_hex(&d_raw);
        let (f_pip, sp_pip) = decode_fresh_padded_with_stats(&dp, d_gz.len(), split_cfg(2)).unwrap();
        let (f_bar, sp_bar) = decode_fresh_padded_with_stats(&dp, d_gz.len(), split_cfg_barrier(2)).unwrap();
        assert_eq!(sha256_hex(&f_pip), d_sha);
        assert_eq!(sha256_hex(&f_bar), d_sha);
        assert!(sp_pip.split_hits >= 1 && sp_pip.barrier_syncs == 0);
        assert!(sp_bar.split_hits >= 1 && sp_bar.barrier_syncs == sp_bar.split_hits);
        let mut s_pip = Vec::new();
        let mut sc_pip = SplitStreamScratch::new();
        let ss_pip = decode_stream_padded_with_scratch(&dp, d_gz.len(), split_cfg(2), &mut s_pip, &mut sc_pip).unwrap();
        let mut s_bar = Vec::new();
        let mut sc_bar = SplitStreamScratch::new();
        let ss_bar = decode_stream_padded_with_scratch(&dp, d_gz.len(), split_cfg_barrier(2), &mut s_bar, &mut sc_bar).unwrap();
        assert_eq!(sha256_hex(&s_pip), d_sha);
        assert_eq!(sha256_hex(&s_bar), d_sha);
        assert!(ss_pip.split_hits >= 1 && ss_pip.barrier_syncs == 0);
        assert!(ss_bar.split_hits >= 1 && ss_bar.barrier_syncs == ss_bar.split_hits);

        // F9: Exact-head W3 parity check on fresh t=4 w5_candidate vs w3_m3a_lin_composed.
        let (fc, _) = run_fresh(Arm::W5Candidate, &dp, d_gz.len(), 4, 512 * 1024).unwrap();
        let (fw3, _) = run_fresh(Arm::W3M3aComposed, &dp, d_gz.len(), 4, 512 * 1024).unwrap();
        assert_eq!(sha256_hex(&fc), d_sha);
        assert_eq!(sha256_hex(&fw3), d_sha);
        println!(
            "CLOSURE_CHECKS_OK f2_panics=0 f3_chunks={}/{}/{} f5_pip_bs={} f5_bar_bs={}/{} f9_parity=ok",
            st1.chunks_kept, st2.chunks_kept, st3.chunks_kept,
            ss_pip.barrier_syncs, ss_bar.barrier_syncs, ss_bar.split_hits
        );
    }
}

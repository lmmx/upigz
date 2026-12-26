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
}

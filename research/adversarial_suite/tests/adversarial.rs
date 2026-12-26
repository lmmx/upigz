use upigz_adversarial_suite::suite::{self, Outcome};

#[test]
fn adversarial_suite_matches_control_baseline() {
    let results = suite::run_all();
    assert_eq!(results.len(), 545, "expected 545 deterministic checks");
    let unexpected: Vec<_> = results
        .iter()
        .filter(|r| match r.outcome {
            Outcome::Pass | Outcome::KnownGap => false,
            Outcome::Panic if r.id == "dyn_single_dist_incomplete/fast_decode" => false,
            Outcome::Fail | Outcome::Panic => true,
        })
        .collect();
    if !unexpected.is_empty() {
        for r in &unexpected {
            eprintln!("[{}] {} ({}): {}", r.outcome.as_str(), r.id, r.target, r.detail);
        }
        panic!("{} unexpected failures/panics out of {} checks", unexpected.len(), results.len());
    }
    let known_gaps = results.iter().filter(|r| r.outcome == Outcome::KnownGap).count();
    assert_eq!(known_gaps, 9, "expected 9 documented F4/speculative known gaps on control");
}

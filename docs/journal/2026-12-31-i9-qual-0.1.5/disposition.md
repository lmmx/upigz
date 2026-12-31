# If the re-run fails on the same cell: who decides, and on what (written before its data)

**31 December 2026, about 17:50 UTC.** The re-run had not started. Its [rule](rerun.md) said that on a second failure the Coordinator doesn't
adopt the candidate, and Louis is asked. Louis has since answered that question for one case (17:46 UTC):

> "Keep the first VALID: FAIL verdict intact; run the already registered recheck at the next workstation opportunity [...]. If the remaining issue
> is only the approximately 0.6% single-thread CLI regression, assess it under our proportionality policy with independent review rather than
> treating it as a reason for indefinite delay. Do not relax correctness or memory gates."

The recipe, gates, scorer and verdicts don't change. This page settles only what follows a verdict:

- **VALID: PASS:** release, as `rerun.md` says.
- **VALID: FAIL, where `primary_no_loss` is the only failed gate and `wd-256:cli:1t` its only failed cell:** the verdict is recorded as a FAIL and
  stays one. The Coordinator may then release by Louis's authority above, as an exception that is named in the release record and the changelog,
  only if all of these hold:
  1. the two runs together put that cell at no more than 1% slower (geometric mean of the two estimates), and neither run's
     own estimate is above 1.5% (the estimates, not their intervals);
  2. every output is exact, and `memory_bound`, `secondary_bounded` and `primary_stream_gain` pass in both runs;
  3. a reviewer who wrote none of the code or the gate judges the loss proportionate.
  It is then reported as a loss that repeated, not as chance: the changelog gives both runs' figures and the two together.
- **Any other failed cell or gate, or a larger loss in that one:** not released. Louis is asked.
- **INVALID or REFUSED:** decides nothing, as `rerun.md` says. Louis is asked.

The 1% and 1.5% are the Coordinator's reading of "approximately 0.6%". They were set after the first run and before the second.
So this is an exception made on Louis's words with the first result in view, not a neutral rule. [The review](proportionality-review.md) asked for
the two clarifications above, and they were added before the re-run started.

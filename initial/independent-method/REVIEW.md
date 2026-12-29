# Independent review of the fresh-only proposal

**29 December 2026. Proceed with local exploration. Revise the registration before final review.** I reviewed the method as a separate statistical reviewer. I neither authored the decoder nor selected or timed an optimization. This review covers the proposal at `fb898e19659262cd5211a8b9c82a7a3371572540`. It gives no clearance to run, signal or adopt. A separately identified final candidate and exact proposal still need review.

## Evidence boundaries

I checked the fresh-only journal and its implementation against the #34 registration at `d669270d4873a3ba7db249c6c55794c9358200c3`, the valid readback and `false-end.patch` at `edeb065b813196abce296573a4f944edbf3b7e1b`, and the two later invalidity reports on master at `f20085fb36548b2eea1a71e66838c68d4dc462b2`. I read the published invalidity reports only. No timings from either invalid attempt enter this analysis.

- #34 stands. Both streaming chunk comparisons and the streaming guard passed. Keep the streaming selection of 256 KiB for a single member of at least 6 MiB compressed from 10 threads, otherwise 1 MiB. Keep the fresh LOSS, including pooled docs API ratios of 1.0985 and 1.0806 at 10T and 20T. The binary 20T ratio of 1.0381 was a slowdown within the 1.05 guard.
- A speculative finish can strand work before the chain identifies a false start. The proposed trailer and next-header or EOF check concerns only issuing more work. A plausible suffix proves neither a valid member nor successful output. Keep checked logical bounds, authoritative chaining, retry on a missing chunk, and CRC and ISIZE validation. The separate correctness review should include a plausible false suffix, truncated trailers, padding, small members, terminal corruption, fallback, and the unchanged streaming path.
- The interrupted pay-once run spent its attempt. There is no evidence for or against its candidates. The independent calibration released no model and warned that process CPU accounting can mislead for short-lived workers. Keep CPU records and the original scorer. A CLOCK label remains a diagnostic heuristic. Derive overlap claims from separate traces of simultaneous work or critical-path phases and include the cost of extra work. A CPU to wall ratio alone cannot establish a scheduling cause.

## Local selection

1. Keep the corrected checkpoint and qualified M3a as distinct references. Compare each scheduling or overlap change under matched compiler, input, chunk, thread, layout and fresh-process settings. Include an identical copy, balanced order and releases. Compare full candidate cost to qualified M3a. Compare the incremental effect to the corrected checkpoint. Never attribute the binary gap to false finishes without matching evidence.
2. Log the mechanism, expected change, falsifier and next decision before each experiment. Preserve failed iterations, repetitions, raw call rows, exactness and build IDs. Keep exploratory runs separate from confirmation. On a final build use new balanced rounds on the full 12-panel guard, ordinary and aligned layouts, and both wall metrics. Report noise, adverse layouts, copy failures and memory as well as favorable results. An oversubscribed VM can select ideas and expose regressions. It cannot award a physical PASS.
3. `heldout-docs` is a tuning input once used for selection. A rule fitted to input features needs a separate unseen local check on genuinely different inputs or shapes. Avoid file identities, magic compressed sizes or thread counts derived solely from this grid. Additional developmental checks stay outside the registered physical decision. A favorable final round on one tuned file cannot erase the exploration history.

## Method that should remain fixed

I reproduced the draft plan SHA-256 `8743514ea79234034d353da0aae7f3532b63e2e118789107d17aec696359eaa0`. All 12 panels match #34's same-chunk fresh guard including descriptors, corpus hashes and thread counts. Only the batch counts change within these panels. Qualified R192K control tree `8214dcd680ab678a146ca40c05cb01e6cdfd2cc3` stays pinned. The draft corrected tree `c948f69853b31ccef6704ab5fa18b7a4e51c9e9c` predates further changes.

| Input | KiB for both | 4T rounds | 10T rounds | 20T rounds |
|---|---:|---:|---:|---:|
| wd-256 | 1024 | 72 | 144 | 120 |
| wd-64 | 1024 | 72 | 216 | 264 |
| binary | 256 | — | 96 | 336 |
| heldout-docs | 1024 | — | 72 | 216 |
| source | 64 | — | 192 | 192 |

Keep one fresh output per process, `calloc_4k`, identical candidate, same and control executables per layout with equalized arguments, seed 341228, 100 ms prespin, one discarded six-arm warm round per batch and 24 measured rounds per batch. Use balanced six-round cycles with reversals. Keep every measured call. Compare paired candidate/control log times within rounds, equally pool the two layouts in log space, and use two-sided 95% Student intervals over six-round cycle means. Same is only for the copy check. API and API plus output release after hashing each count.

- Any machinery, termination, regime, layout, completeness, exactness, load or A/A failure invalidates the single decision. Mean outside load is at most one CPU. At most 10% of batches may exceed two. All 48 candidate/copy intervals must fit wholly inside [0.95, 1.05].
- A pooled primary lower endpoint above 1.03 or a secondary point above 1.05 in either ordinary D or pooled results means LOSS. Either metric can cause LOSS. After exclusions, PASS requires every primary pooled upper endpoint in both metrics at or below 1.03. Otherwise STOP. A lower bound of exactly 1.03 and upper bound above 1.03 gives STOP in isolation. Faster cells earn no credit against a miss.
- List secondary slowdowns and every RSS growth above 10% for explicit weighing. Preserve all variability and machine diagnostics. Safety and correctness remain independent prerequisites. The question is the combined cost of all repairs and the chosen scheduling change. PASS could advance research review only. A non-inferiority allowance cannot establish an optimization gain, change production policy, or establish that each component is beneficial.

## Independent budget and sensitivity

I verified the archived #34 plan and samples by SHA-256 and used its fresh rows only. `precision.py` independently reproduces every round count from the largest per-arm log standard deviation in each panel across both metrics, inflated by 1.25 with a 5% floor. The miss allocation remains 0.02/48. There are 83 batches, 1,992 measured rounds, 11,952 timed calls, 498 warm calls and 72 preflights. Mean archived process time with prespin, warm calls and 2.5 seconds per batch yields 32.025 minutes before preparation, exactness and busy waits.

Under independent normal log times at those planned spreads, integrating the t interval over the estimated variance predicts about 98.6% probability that all 48 A/A intervals fit. This uses the actual asymmetric log bounds. Separate sensitivity calculations give the following approximate chances of clearing every primary upper bound for a common true cost across all six primary panels.

| True cost | One metric | Two independent metrics |
|---|---:|---:|
| 0% | 98.0% | 96.1% |
| +1% | 45.3% | 20.5% |
| +2% | 0.16% | under 0.001% |

These illustrations exclude A/A and secondary gates. The two metrics share the same calls. Batch variation, drift, copy effects and dependence change the calculation. Use the numbers solely to distinguish sizing for validity from probability of a conclusive result. There is no justification here for extensions, adaptive top-ups or a looser gate.

## Required corrections before qualification

1. **Freeze one identity.** Name the exact candidate, all repairs enabled, its mechanism and eligibility, the qualified reference, sources, toolchain, build inputs and recipe. Retain the original machinery unchanged and pin a separate wrapper, plan and digest set. Reject a stale source tree, dirty input, foreign plan, dry receipt, altered recipe or build override. Verify the fresh child actually invokes the selected path. Retain Rust 1.99.1 release, locked dependencies, fat LTO, one codegen unit, x86-64-v3 and both D and J. Verify D has positive crossing count and J has at most D/20. Bind every executable hash to the corresponding build and every input digest to the plan.
2. **Make replay fail closed.** In a synthetic complete-grid test, the inherited `m3a.judge` returned VALID PASS even when exchanging the first two cross-panel batch blocks, replacing all file pins, supplying fake executable hashes, recording 4,150 s total batch effort, omitting a timed termination, writing a failed preflight with zero length or leaving an empty completion marker. Each was a separate mutation. Bad timed length and bad preflight path did fail, and release-only source slowdown produced LOSS. These are replay gaps in the inherited functions. They imply no error in the valid #34 run. The fb898e1 draft CLI deliberately scores only a dry plan.
3. **Check the complete receipt.** Compare batch and contiguous sample block order against `panels.schedule`, then validate within-batch order with the original grid check. Require successful termination and empty error data, pinned output hash and byte count, plus decoded SHA-256 and route for every preflight. Require one stretch and at least two kept chunks for candidate and copy. Keep the timed hash, length, duration and machine gates. Verify the target i9, all 20 logical CPUs available, stable regime and matching logs. Require a real completion record with matching batch count and waits, a unique attempt identity, full checksums, and independent replay from the archive.
4. **Bound the attempt.** Keep one new timestamped bundle, a 60-minute total deadline covering preparation and measurements and a 900-second cumulative busy wait inside it. Report interruptions and budget exhaustion without a qualification verdict. Preserve failed and partial bundles. Once the first batch starts the attempt is spent. No retries, extensions, partial contrasts, inherited queue identities or reruns.
5. **Test and review before any release.** Use full synthetic fixtures including last-panel, A/A, release-only, exact threshold, mixed-metric and replay failure cases. Require an exact-build machinery dry receipt. The earlier two-cell dry exercise had A/A misses and provided no performance evidence. Distinguish structural success from a valid physical result. A later release still needs review of the exact head and method, green checks, fresh explicit authority for the attempt and 3% exception, and the owner's C5 execution. No ready signal, queue entry or dispatch belongs to this preparation.

## Review artifacts

The scratch files `precision.py`, `precision.txt`, `plan-fb898e1.json`, `replay.py` and `replay.txt` contain the independent calculations and synthetic cases. `precision.py` uses SciPy and accepts the verified #34 run directory and the fresh plan as arguments. `replay.py` uses the original fb898e1 modules exported into scratch, including `bench/qual_corpus.py`. All checks ran on CPU 4. No decoder, physical attempt, timing run, production edit or external submission was made by this reviewer.

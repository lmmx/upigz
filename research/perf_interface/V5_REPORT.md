# CFAR v5 results

**Keep v5 as a research forecast.** The strict 15% median wall target
failed on the primary i9 panel (27.12%), the W6 archive (22.30%) and
six new VM inputs (15.59%). V5 usually gets the sign right when it
chooses. It abstained on **every comparison it forecast within a factor
of 1.10 of parity**. The evidence does not justify using it to choose
among close W3, W5 and W6 implementations. The two supplementary
VM panels on familiar inputs did clear the wall target (10.04% and
10.23%). All their measured-close comparisons were abstentions.

The isolated branch is `research/cfar-v5-cp11`, from
[`6ca48382`](https://github.com/lmmx/upigz/commit/6ca483827a44195061bdb454105453ff86fd1160).
The [plan](V5_PROTOCOL.md), [prices and forecasts](evidence/v5/frozen/)
and [decision rule](v5/VALIDATION.md) were on origin at
[`40314950`](https://github.com/lmmx/upigz/commit/4031495067d8780c84bb33b0eb7e1d999cd6e479)
before reading measurement rows or timing the six new inputs.
No i9 run was dispatched. No queue entry, tag or production change was made.

[Replay instructions](v5/README.md#checking-the-published-results) ·
[Cost derivation](v5/COSTS.md) · [All rankings](v5/RANKING.md) ·
[Matched transfer](v5/TRANSFER.md) · [Measured rows](evidence/v5/readback/README.md) ·
[Scorecard](evidence/v5/readback/scorecard.json)

## What passed offline

CP11 W1 was a mismatch between runner filenames and forecast keys.
The runner, synthetic fixtures and scorer now share [one grid](i9_calibration/grid.py).
The join checks both layouts, the exact sets of cells and contrasts,
input and output identity, PMU fields and the timing boundary. A fresh
process supplies both its call and its call plus the same release.
Duplicate, missing or unmatched records fail the join.

| Synthetic grid, per layout | Processes | Walls | Pairs | Calls | Abstentions | Missing |
|---|---:|---:|---:|---:|---:|---:|
| v2 | 20 | 20 | 0 | 0 | 0 | 0 |
| v3 | 126 | 208 | 0 | 0 | 0 | 0 |
| CP11 v4 | 147 | 223 | 149 | 110 | 39 | 0 |
| v5 on the same CP11 keys | 147 | 223 | 149 | 88 | 61 | 0 |

Both default and JCC layouts passed G1–G4 on the v4 and v5 central
round trips. Unrelated synthetic clocks failed G2 as intended. The
[full scorer fixture](evidence/v5/scorer_dry_run.json) uses 71 stream,
44 base-page and 32 THP commands per layout for CP11. Some v3 backing
choices exist only for schema tests. Real i9 PMU availability and
scheduling remain untested. See the [offline protocol](i9_calibration/PROTOCOL.md#cp12-resolves-peer-7-w1).

A separate [expanded check](evidence/v5/audit/audit.json) exercised
all 641 i9 wall keys and 543 directed comparison records in each layout,
including overlaps among registrations. Across layouts that gives 830
simulated processes, 1,282 walls and 1,086 comparisons. The evaluator
matched every key, recovered all 520 predicted directions at the
centers, counted zero successes on ties and kept all 566 abstentions.
These counts test the software only.

## Evidence and separation

* **Calibration.** Prices use ten allowlisted inputs, system probes
  and unrelated [hardware measurements](v5/i9_primitives.json). The
  [block audit](evidence/v5/calibration/block_overlap.json) found 142
  aligned 4 KiB blocks of `source` in one initial candidate,
  `source-small`. It was excluded from every final fit, trace and
  sensitivity calculation. No old decoder walls, residuals, counters
  or hit rates set a price. The [forecast seal](evidence/v5/frozen/seal.json)
  covers 108 inputs and 26 products. The four designs required 40,123
  schedule executions including sensitivity and diagnostic cases.
* **Retrospective i9.** The W3 headline results were already public in
  this project. The primary study at `269128ff` has 67,536 processes.
  The [earlier qualification](v5/QUALIFICATION.md) at `832366c2` is
  scored separately. The W6 study at `8f1a13e9` had already finished
  when v5 froze. Its archive was first fetched afterward. The
  [supplement](v5/W6_SUPPLEMENT.md) fixed the readback before inspecting
  W6 timing values. All 71,280 processes and 81 panels are retained.
  W5 arms in this study are controls. A separate registered W5 receipt
  is unavailable.
* **Prospective analysis VM.** Six generated inputs with new seeds,
  two layouts and 12 mirrored blocks gave [4,080 processes](evidence/v5/validation/completion.json)
  including 288 A/A replicas. Some generators also appear in training.
  The 316 VM, 288 primary W3 and 486 W6 exactness checks agree with
  the output identities. W6 route, chunk, recovery and direct C0 checks
  found no mismatch. A/A copies never enter accuracy scores.
* **Further VM tests on familiar inputs.** A [matched W3 run](evidence/v5/matched_w3/)
  and a [W3/W5/W6 run](evidence/v5/matched_waves/) add 1,728 and
  2,112 processes. Both completed in a separate session after a
  workspace disconnect. No partial attempt was scored. All 248 output
  checks passed. These studies measure transfer and repeatability.
  Keep them separate from the six new inputs.

## Wall accuracy

For predicted and measured walls X and Y use 100 × (X/Y − 1).
The headline is the median absolute value. Negative signed error means
the forecast is too fast. Throughput MAPE instead takes the mean of
100 × |Y/X − 1|. Brackets are 95% percentile intervals from 4,096
whole-corpus resamples. The final column counts observations within the
frozen sensitivity bands, which have no nominal confidence level.

| Study | Walls | Median absolute error [95%] | Signed median | p90 absolute | Throughput MAPE | In band |
|---|---:|---:|---:|---:|---:|---:|
| CP11 on primary W3 | 320 | 32.23% [24.84, 49.36] | +29.24% | 86.99% | 29.11% | 186 |
| v5 on primary W3 | 320 | **27.12% [25.78, 32.83]** | −27.12% | 41.83% | 40.59% | 58 |
| W6 registration with controls | 374 | **22.30% [18.73, 31.65]** | −22.30% | 35.80% | 32.35% | 120 |
| ↳ W6 producer-valid routes | 274 | 21.11% [16.20, 33.35] | −21.11% | 36.93% | 31.32% | 116 |
| Six new VM inputs | 454 | **15.59% [13.57, 17.05]** | −15.29% | 30.43% | 22.12% | 247 |

For W6 the unit is a unique configuration, layout and timing protocol.
Take the median of its opponent-specific medians. Counting all 464
endpoint positions gives 23.10%. Ignoring protocol gives 22.18% over
372 rows. The 152 W6 decoder rows alone give 25.50%. No study is
pooled with another. With only four primary W3 corpora, eight W6
corpora and six new VM inputs, the intervals describe limited evidence.

| Median absolute error | Stream | 4 KiB call | 4 KiB inclusive | THP call | THP inclusive | Default | JCC |
|---|---:|---:|---:|---:|---:|---:|---:|
| CP11 on W3 | 60.95% | 27.79% | 24.59% | 29.24% | 29.32% | 32.45% | 31.79% |
| v5 on W3 | 15.98% | 26.26% | 27.47% | 30.97% | 31.13% | 26.94% | 27.32% |
| W6 with controls | 13.71% | 25.81% | 27.67% | — | — | 21.76% | 23.17% |
| New VM | 16.20% | 15.87% | 15.12% | — | — | 15.58% | 15.63% |

On identical W3 observations, 183 walls improved and 137 worsened.
The main improvement is streaming, where 60 of 64 improved. Both
THP boundaries and 4 KiB inclusive regressed in median error. Throughput
MAPE rose by 11.48 points. All 262 W3 misses outside the band measured
**slower** than the upper wall bound. For 140 walls, even the nearest
point of the band misses the 15% cell target. The same pattern appears in both layouts.

![W3 errors by thread count and boundary for CP11 and v5](evidence/v5/readback/primary.svg)

## Which deltas can be trusted?

Compute R = time(B) / time(A) within each common scenario. R above one
favors A. Combine the log sensitivity to each source in quadrature,
including the CP11 alignment floor of −log(1 − 0.085). If the resulting
range includes one, abstain. A measured ratio is **resolved** when
its separate 95% matched-cluster interval excludes one. The clusters
are batches on the i9 and pairs of mirrored blocks on the VM. Keep
both layouts. Shared inputs and repeated arms limit independence.

| Direct panel | Pairs | Correct / called | Abstain | Forced hits | Median absolute ratio error |
|---|---:|---:|---:|---:|---:|
| W3 M3a vs M0 | 160 | 146/146 | 14 | 156 | 14.67% |
| W6 all routes | 232 | 88/88 | 144 | 210 | 4.75% |
| ↳ W6 producer-valid routes | 160 | 16/16 | 144 | 138 | 3.43% |
| New VM | 404 | 222/224 | 180 | 361 | 5.93% |

The pooled hit rates exceed the 80% conditional target. The **72
stored-route calls** in the W6 total cannot support adoption. Panel
47, `stored-6` at ten threads, needed 216 rounds and had 192 on both
fresh boundaries. The producer’s verdict remains INVALID for that route
and LOSS for the other three. Excluding the invalid route leaves 16
calls on 160 pairs.

* **Observed within 1.10× of parity.** W6 got 4/4 calls right out
  of 104 pairs. The VM got 6/6 out of 140, only three of those resolved.
  Descriptive Wilson intervals for those hit rates are [51%, 100%]
  and [61%, 100%]. Neither establishes 80% reliability. Selecting
  closeness by forecast instead leaves zero calls on 118 W6 and
  148 VM pairs.
* **Streaming W3/W5/W6.** In the [i9 comparisons](evidence/v5/readback/retained.svg),
  v5 skipped all 36 W6 versus W3 pairs and called two of 48 versus W5
  high. Both calls are the same `heldout-docs` setting. Forecast
  1.499 [1.222, 1.839], measured 1.066 and 1.073. There is no direct
  matched W5 versus W3 edge in that archive. In the [new VM triples](evidence/v5/readback/vm.svg),
  v5 chose a winner with two direct wins on 8/34 triples. All eight
  were correct and came from just two inputs.
* **Wrong calls.** W6 quarter-size versus 1 MiB on `test5-noise` at
  four threads was wrong in both layouts. Choosing the recommended
  256 KiB chunks cost 36.98% and 40.72% extra time. Both directions
  remained wrong under every single-cluster omission and every frozen
  scenario. This family achieved 6/8, below 80%.
* **Matched to CP11.** Of 298 paired positions, 252 have direct
  observations and [46 are missing](evidence/v5/readback/cp11_missing.tsv).
  On the [same 252](evidence/v5/readback/cp11.tsv), CP11 had 166/194
  correct calls and v5 had 154/154. Of the 28 old errors, two were
  corrected and 26 became abstentions. V5 retained 148 old hits,
  skipped 18 and gained four hits where CP11 had abstained. Forced
  hits increased from 186 to 234. Do not count missing pairs as
  abstentions or combine unpaired estimates with these results.

See [all families, uncertainty and regret](v5/RANKING.md), including
the earlier chunk tests, low threads and unpaired W5 estimates.

## What accounts for the misses?

The [worked costs](v5/COSTS.md) follow a bit range into the fitted hot
stage, independent CPU transfer, overlapping fills, SMT, scheduling
and first writes. The [residual partition](v5/ATTRIBUTION.md) compares
modeled busy slot time and concurrency with measured process CPU and
CPU per API wall. It locates errors without identifying a unique cause.

1. **Fresh output.** On W3 4 KiB inclusive walls, the *mean signed
   shortfall* is 29.46 points of measured time. Work accounts for
   12.50, concurrency 13.65, release 2.98 and the nonadditivity of
   medians 0.33. On THP the release term is only 0.16 points. A single
   teardown or fault multiplier would miss most of the problem.
   Earlier repeated-process measurements also show substantial
   [allocator sensitivity](v5/QUALIFICATION.md#one-wrong-configuration-counted-twice).
2. **Scheduling.** The new VM median absolute wall error rises from
   5.57% at one thread to 21.23% at four, with different arm mixes.
   The [clock control](v5/CLOCK_RESULTS.md) shows that process CPU
   can depend on whether workers sample a CPU clock before exit.
   The VM work and concurrency terms cannot establish how much of
   this miss comes from scheduling. The [i9 placement controls](v5/PLACEMENT_RESULTS.md)
   show a W3 case with ten useful chunks where twenty workers lose
   despite a predicted tie. Idle workers awakened to check queues
   are a candidate for missing work.
3. **Relative work.** At ten threads, W6 versus W3 or W5 high has
   13 wrong central stream signs in 28 comparisons, all abstained.
   Relative work contributes 11.10 log points on average, concurrency
   0.88. Sixty-two W3 control walls recur with identical protocols
   across archives. Their median absolute change is 0.53%, while
   median signed forecast error remains around −21%. The [batch and
   thermal sensitivity check](v5/STABILITY.md) found no called sign
   change from omitting any one marked physical batch.
4. **Machine transfer.** On the [same 160 W3 wall positions](v5/TRANSFER.md)
   at one and four threads, median error rises from 10.04% [8.83, 10.94]
   on the VM to 24.93% on the i9. Both the local forecast and the
   predicted i9 / VM time ratio are too low on every row. Even with
   one thread the transfer error is 19.05% on M0 and 7.59% on M3a.
5. **Scaling on fresh output.** The [elapsed-time comparison](v5/WALL_ONLY.md)
   shows a split at ten i9 threads. Relative to t1, streaming speeds
   up 3.85× versus 3.58× predicted. Fresh THP calls speed up 3.58×
   versus 4.27× predicted. The fresh gap is present before release.
6. **W6 chunk size.** [Two additional VM experiments](v5/CHUNK_RESULTS.md)
   reproduced the wrong choice on `test5-noise`. Smaller chunks saved
   time during discovery and the first chunk. The rest of the API
   took an extra 239–245 µs in a reporting build, versus 17 µs predicted.
   In a separate probe, mutex ownership rose by 146–161 µs. Recording
   the holds also increased the measured gap. The loss persisted on
   new inputs with direct suffix decoding disabled after chunk zero.

On the second [familiar-input VM study](v5/TRANSFER.md), v5 reached
10.23% median absolute wall error [6.37, 12.02]. It was right on all
54 calls out of 186 pairs, all low-thread controls or bypasses. It
abstained on all 118 measured-close pairs. The forced winner matched
the median on all 12 streaming triples, seven with a resolved winner.
The frozen rule picked none. This result does not change the primary
wall or close-ranking verdict.

For a future version, check CPU accounting on each machine before
attributing work. Measure idle wakeups and work under the shared
pipeline mutex, model contention for ordered history updates and
map first touches to allocation lifetimes. Use new calibration data and
a fresh test split. No residual, ablation or selection from this
report changes v5.

## Verification

With the [pinned archive objects](v5/README.md#checking-the-published-results)
available locally, run `python3 -m v5.verify --reprice --scores` from
`research/perf_interface`. The replay reproduced 27 frozen files,
15 audit files and both synthetic scorer summaries byte for byte.
It checked all seven studies, nine readback tables, the matched and
scaling results, 4,224 clock controls and 14,016 further W6 diagnostic
calls. The separate Python and Rust suites passed all 127 tests.
Without the archives, use
`python3 -m v5.verify --reprice` to check the model and scorer alone.

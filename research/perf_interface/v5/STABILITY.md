# Sensitivity to a missing batch

This is an independent post-freeze check of the point estimates. It uses
a second receipt join and a deterministic omission test. All prices,
bands, directions and abstentions come from CP28. The [original evaluation
rules](VALIDATION.md) specify a 4,096-draw bootstrap. Its intervals and
the omission test answer different questions.

Run from `research/perf_interface` with Node 20 or newer, Git and GNU tar.

```sh
node v5/stability.mjs > /tmp/cfar-stability.json
diff -u evidence/v5/stability.json /tmp/cfar-stability.json
```

With only the research branch checked out, use `node v5/stability.mjs vm`.
The complete check also reads the two pinned archives from the local
Git object store. No worktree switch, download, decoder invocation or
benchmark is involved. The input loader checks SHA-256 of the seal, every
consumed product, the local trials and each archive. It checks physical
registrations, output identities, process counts, batch structure and
the forecast join. The primary readers separately check protocol details
such as exactness and A/A qualification.

## Interpretation

* The independent units for this check are six consecutive pairs of
  mirrored blocks on the VM, or all the rounds from one registered batch
  within a single physical panel. For each pair, drop one unit from both
  sides together, recalculate each full median and divide B by A. Repeat
  for every unit in turn. A result is `stable` when **all** these ratios
  have the original nonzero direction. An exact tie never counts as a
  success. No omitted estimate is used for the main score.
* The omission range is a deterministic sensitivity check. It does not
  estimate a confidence level. Shared trials, layouts and clusters can
  leave a systematic error stable. The 4,096 resamples and the forecast
  sensitivity ranges are separate. No threshold changes here.
* `forced_correct` scores the central sign on every measured comparison.
  `correct` scores only registered calls. A call's regret is the extra
  wall time of the chosen arm divided by the faster measured wall.
  `widest_source_abstained` counts the largest component of each frozen
  log-ratio band among abstentions. The other components still contribute.
  A large term alone does not establish why the sign was wrong.
* The W6 summary uses the [preannounced repeated-key rule](W6_SUPPLEMENT.md).
  Each repeated candidate retains its opponent-specific batches for
  comparisons. Only `scores`, `by_boundary`, `by_layout`, `by_decoder`, route
  wall errors and wall ablations collapse duplicate positions. Each unique
  configuration, layout and timing protocol gets one vote. API occupancy
  uses every endpoint position with its matching process counters. W6's
  `producer_valid` view flags the effect of the original stored-route A/A
  failure. Every trial is retained in the full results.
* Occupied work is the product of model wall and mean occupied slots.
  Concurrency is compared with process CPU divided by API time. The two
  relative factors divide to give the wall error factor, row by row.
  Their separately computed medians need not obey this identity. Inclusive
  release times have no matching CPU counter and are excluded here.
  [Clock controls](CLOCK_RESULTS.md) show sensitivity to worker clock
  reads on the VM. Use the VM CPU split as an accounting check only.
  A removal is a separately rescheduled forecast. Its savings cannot
  be added to another removal or used to choose a replacement model.

## Interpreting the cost checks

* `critical_path` gives the mean share of each mechanism over the API
  positions. Occupancy, elapsed time on the limiting path and the
  minimum time under solo prices are different quantities. The slot,
  worker restriction and precedence increments sum to the bound.
  The separate cost shares sum to the simulated API time.
* `band_outside_15pct` counts walls where even the nearest point of
  the sensitivity band misses the strict target for that individual
  cell. This count cannot substitute for the median criterion.
* `hardware` compares the W3 wall at 20 versus 10 threads, THP versus
  4 KiB, and fresh 4 KiB calls versus stream. Observed and forecast
  ratios use the second condition divided by the first. CPU and
  concurrency ratios use first over second on the API subset.
  These changes cross panels, with no paired sampling claim.
* `relative_stream_cost` applies the occupied-time and concurrency
  identity to the W6 streaming pairs. Its entries are medians of
  row-level signed errors in percent. The `wrong_signs` subset uses
  forced central signs even when the model abstained.
* With both archives selected, `overlap` compares W3 M3a observations
  that recur as W6 controls. Require the identical decoder, chunk size,
  corpus, thread count, layout, API boundary and warmup protocol.
  The change uses the later wall divided by the earlier wall. For W6
  candidates with several opponents, the span is the largest divided
  by the smallest panel median, less one. Neither diagnostic changes
  the forecasts or creates an extra trial.

## Output identities and measurement conditions

The second reader also links **288 W3, 486 W6 and 316 VM** exactness
records to the sealed decoded digests and lengths. The short output
hash must match again in every timed process, including replicas.
On W6 and the VM, verify the reported path and, where available,
surviving chunks, false-positive recoveries and direct C0 against the
prediction. The W3 archived child lacks those extra fields. The W6
receipt has 324 high-thread W6 checks including same-arm replicas.
The VM has 56 high-thread and two direct W6 checks. No route or chunk
counter differed. One VM quota event of 1,479 µs affected only the
JCC A/A process at step 591. Every observation is retained.

The [physical runner](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/bench/physical/run.py#L248-L273)
samples the cumulative sum of kernel core throttle counters at the end
of a batch. Mark the later batch when this sum increases between
consecutive samples, in archive order. The first batch has no baseline.
A mark can include inter-batch activity and warmups. The increment
is neither elapsed throttled time nor a count of affected decodes.

| Archive | Transitions | Sum of increments | Marked batches | Panels touched | Matched omissions | Median / max ratio move | Sign flips | Called flips |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Primary W3 | 468 | 172 | 20 | 14 | 76 | 0.038% / 0.340% | 0 | 0 |
| W6 | 494 | 104 | 19 | 17 | 68 | 0.116% / 5.161% | 2 | 0 |

Each omission here removes just one marked batch in both alternatives
when calculating that layout and boundary's ratio. A batch can enter
several such comparisons. Neither archive had a called sign flip.
Of 28 ten-thread W6 stream comparisons against W3 or W5 high, four
were on panels with at least one marked batch. Only two of the 13
wrong central signs were among those four. The package temperature
readings peaked at 89 °C in both archives.

These are post-freeze checks of the existing omission analysis.
They cannot exclude clock effects within a batch or attribute
the misses to temperature. The full score includes all batches.

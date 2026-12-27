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
  A removal is a separately rescheduled forecast. Its savings cannot
  be added to another removal or used to choose a replacement model.

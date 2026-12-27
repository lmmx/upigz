# CFAR v5 evaluation plan

Recorded from CP11 at `6ca483827a44195061bdb454105453ff86fd1160`. This is a research
forecast. The prior reports have already described the W3 errors. The old receipts can
test a revised mechanism on known cases, but cannot furnish a new blind test. No
workstation recipe, queue operation, tag, adoption decision or physical run is part
of this plan.

## Order and separation

1. Exercise the runner and scorer together with invented counters and times. Cover
   both layouts, every CP11 cell, every contrast and the older schema contracts.
   Include failing bundles. These fixtures carry no accuracy evidence.
2. Inspect the frozen code, independently measure primitives and time stages on
   **calibration inputs only**. Use the original allowlisted calibration split,
   new generated calibration inputs and system microbenchmarks. Reject old
   validation names and compressed or decoded digests. Declare any shared source
   material. Never optimize against a validation wall, a receipt counter, a
   per-corpus residual, the previous directional misses or the pass thresholds.
   Use independent architectural assumptions where local probes cannot identify
   a physical i9 parameter. Keep the VM and i9 price sheets distinguishable.
3. Freeze the model, prices, input identities, uncertainty rule, per-cell forecasts
   and paired calls in Git before loading prior measurement rows for evaluation
   or timing the new validation inputs. Only input geometry, code paths and
   semantic counters may enter prediction. A separate command scores read-only
   predictions. Preserve all existing evidence, forecasts and gates byte for byte.
4. Evaluate and explain errors by mechanism and matched slices. Show the impact
   of removing mechanisms without using that exercise to select a new v5.
   Label unavailable observations and failed checks explicitly. A subsequent
   model change would need a new version and fresh validation.

## Measurements and decisions

* The primary i9 retrospective panel is `269128ff`, candidate and control in D
  and J, four corpora, four thread counts and five boundaries (320 rows).
  Exclude the A/A replica from accuracy. Also report the earlier `832366c2`
  separately where comparable. Do not pool overlapping runs as independent trials.
* The primary error is `median(100 * abs(predicted_wall / observed_wall - 1))`,
  target **strictly below 15%**. From GB/s this is `abs(observed / predicted - 1)`.
  Report signed bias, tail error, throughput MAPE and interval coverage as well.
  Count call and call plus release separately, and show all five slices.
* Keep CP11's 80% directional threshold and ±8.5% alignment allowance. Use
  `R = wall_B / wall_A` on equal output sizes. Predict A faster only if the
  **whole** paired range exceeds one, B faster only if it is below one.
  An interval touching one abstains. Include common parameter movement and
  differential uncertainty. Report hit count, total, abstentions, missing pairs,
  magnitude errors, and accuracy conditional on calling. Ties are not wins.
  Zero calls yield no direction verdict. Include the forced central sign as a
  diagnostic. Separate the broad M3a/M0 comparison from close contrasts.
* Cover W6 fixed-chunk stream against W5 highthread and W3, W5 highthread
  against W3, W3 quarter chunks against 1 MiB and W6, W6 fresh against W3
  and the low-thread controls. Also show the subset within 10% of parity
  in either direction (symmetric factor 1.10). Score close tests on this
  local machine separately from i9 projections. Use new, disjoint validation
  inputs, matched conditions, exact output checks, balanced order, independent
  processes and repeat-level uncertainty. Keep unresolved measured ties
  visible even when a raw central sign is available. Give counts and
  uncertainty by family so that easy pairs cannot certify close ranking.
* No W5/W6 physical claim without the corresponding independent receipt.
  Synthetic tests, Cachegrind, VM timings, primary physical retrospectives
  and prospective physical predictions are separate kinds of evidence.

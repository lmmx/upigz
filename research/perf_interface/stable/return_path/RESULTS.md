# The first tour behaves differently

**Transfer remains unsupported.** All 936 processes completed in 86.97 s
on the four-lane VM. No cgroup throttle increment. The 42 failed checks
and all 38 p90 flags are retained in the [review](vm/review.json).
Both output maps are empty. See the [prior plan](PLAN.md) pushed at
`a1a9b96` and [independent source review](../signal/REVIEW.md).
Repeat only the readback with `python3 -I study.py check` here.

## Change reuse, hold the queue fixed

Median within-block private / lane-shared elapsed ratios follow.
Each entry also gives the third and tenth of 12 mirrored-pair
means. Both treatments allocated and checked every worker's cycle.
With 20 workers, private rotates among five chains per VM lane.
The alternative reuses one chain on each lane. One outstanding
ticket limits the number of active jobs to one.

|Workers|Zero tours|One tour|Five tours|
|---|---:|---:|---:|
|8|0.916 [0.79, 1.18]|1.465 [1.15, 2.07]|1.172 [1.06, 1.39]|
|20|1.029 [0.90, 1.34]|8.112 [6.40, 9.20]|3.492 [3.03, 4.23]|

The corresponding 20-worker CPU ratios were 1.025, 9.276 and
3.815. Changing chain ownership had little central effect at zero
tours and a large one at one tour. The gap shrank proportionally
when each ticket immediately continued through four more tours.
The experiment changes reuse distance, active footprint and
which permutations are visited. It cannot distinguish guest page
placement, physical cache conflicts, TLB effects or scheduling.
The i9 would have 20 distinct logical CPUs. There is no basis for
applying these ratios to that host.

## Disjoint five-tour challenge

The two equations differ in how they handle the first traversal.
The warm-only equation adds five isolated walk increments to the
zero-tour observation. The alternative starts with a joint handoff
and one tour, adding four isolated increments. The target uses a
different random cycle (6602 instead of 6601). The signed errors
below are percentages of that target, whole-cell medians.
No coefficients were estimated or changed.

|Workers and ownership|Warm-only wall|First separate wall|Warm-only CPU|First separate CPU|
|---|---:|---:|---:|---:|
|1 private|+4.05|+3.87|+3.91|+3.79|
|4 private|−19.07|−15.22|−10.55|−8.73|
|8 private|−29.68|−1.06|−21.66|+4.33|
|8 lane|−20.70|−14.17|−11.94|−7.57|
|20 private|−78.25|+3.59|−78.10|+7.44|
|20 lane|−21.15|−12.76|−14.72|−9.35|
|Median absolute|20.92|8.32|13.33|7.51|

The second identity reduced absolute discrepancies across all six
cases on both clocks. The eight-worker private paired wall spread
still spans −22.38% to +35.41%. Even with the large 20-worker private
effect, median absolute A/A wall error at zero and five tours was
12.80% and 9.57%. Preserve the idea of measuring first use in the
owning queue separately from steady traversal. No time from either
refused panel is eligible as a service price.

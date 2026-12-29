# Disjoint VM test of longer trains of short-lived threads

The first VM study at `40331e5` retained all 1,824 observations,
including a dual-clock failure. Each boundary failed every four-worker
configuration. Raw visibility of CPU depended on the observer. The
yield and park interventions brought all CPU checks into range but
failed wall checks. Short two-wave yield wall A/A median absolute error
was 23.81%. No choice from that study is qualified.

Test new four-worker cases with **64 waves of 2¹⁷ iterations** or
**16 waves of 2²¹ iterations** per worker. Each wave creates and joins
four fresh threads. No worker grows longer. Each child measures the
entire train once. The question is whether many separate lifetimes in
one clock interval, including all initiation and retirement costs, let
us see CPU closure despite noisy VM scheduling. This is an estimand
for a train, not isolated launch latency. This study never replaces
the two-wave or eight-wave results. Keep 3 × 2¹⁵ and 3 × 2¹⁹ iteration
lengths outside it for the integrated validation.

Run all three boundaries and four observer arms as in [PLAN.md](PLAN.md).
The four independent launches within an arm group share a boundary,
iteration count and wave count. Shuffle the groups and the arms inside
each group with seed 87620 and follow each of twelve draws by its
reverse. Keep all 576 samples. Use the same C binary source and flags,
VM environment checks, record schema, ring of 24 blocks and gates.

Add an explicit A/A precision condition in line with the integrated
protocol. Require median absolute deviation of the individual replica
/ plain ratios from one ≤8.5% for each of CPU and wall. Flag a
nearest-rank 90th percentile above 15% separately. On dual-clock
failure mark that configuration failed and retain the row for
descriptive summaries. Score all three boundaries independently.
Prefer yield if it passes both configurations, because it requires
no new file descriptors or /proc polling, then park if it passes.
Raw is the launch control. No pass means no qualified mechanism.
Even a pass here cannot qualify an i9 experiment or a different
set of workloads. Estimate 50–100 s plus lock wait on this VM.

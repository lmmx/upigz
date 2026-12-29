# Does observer rotation help a 20-worker pool?

The CP62 disjoint test failed shared signal A/A precision and CP63
suggested a benefit of rotating treatments within a process for CPU
trains. Test this mechanism on an independent **queue** workload. No
decoder or model, no change to either study or to CP64, no retry.

Use 20 pinned workers on VM lanes 0–3 and the same ticket arbitration
and dependent product as the original handoff screen. Each fresh pool
does 800 warm tickets. Measure 18 windows of 1,200 tickets each at a
new K of 12,288. Within the mutex reset the completed ticket state
between windows. Recheck every product, measured and warm. Hold issuer
ownership until the next issue. Actual returns count wakeups that have
reacquired the mutex. Windows can inherit already notified waiters.
This experiment measures a warmed pool over a sustained request,
never an isolated dispatch. No bookkeeping or clock cost is subtracted.

A and B have identical plain issuer logic. O adds elapsed reads every
200 tickets. Each arm occurs six times. Grouped runs all six A, B and O
windows respectively in a random order of arms. Rotated runs every
permutation of A, B, O once, each arm twice in each within-triplet
position. Preserve all windows. Bracket the whole process work including
creation, warm, validation and join separately. Each worker records
its CPU lifetime just before return **after** the 18 windows. Check
issuer plus worker readings against that enclosing process interval.
This observer cannot certify the shorter windows or untreated exits.

Cross grouped and rotated with signal and broadcast. Randomize case and
arm orders by SHA-256 seed 6901 over twelve draws, then reverse both
orders for each mirror. 96 fresh processes. Twenty seconds per child
maximum. Expect about 2–4 minutes plus lock wait. No other VM study
under the same lock. Preserve the raw records and throttle deltas.

Apply all CP62 per-row timing and work checks to every window, and
clock, major-fault and positivity checks to the enclosing interval.
Require process CPU ≥ issuer plus lifetime sum and median enclosing
coverage of that sum in [0.85,1.5]. For each arm retain its six
ordinal positions across 24 blocks, and its separate sum over the six
non-overlapping windows per child. Apply the original 22/24 joint
accounting, 1 µs median floor, 15% MAD and 20% split limits to every
position, arm sum and enclosing interval. Apply [0.85,1.15] median
B/A and O/A and ≤8.5% median absolute B/A error to each position
and sum, for wall and CPU separately. Report nearest-rank p90.
Position failures count even if the sum passes.

Compare the median absolute B/A elapsed error on sums, rotated minus
grouped. Require a strict improvement for both policies to report
a common precision gain. Require that gain, no quota throttling and
both rotated configurations passing all checks to recommend use.
Keep all failed checks and both policies separate. Neither a clean
nor a failed VM result permits calibration or hardware release.

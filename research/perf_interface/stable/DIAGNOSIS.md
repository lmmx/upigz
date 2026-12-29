# CP57 · Readback of the spent attempt

**INVALID.** The archive at [9d395291](https://github.com/lmmx/upigz/commit/9d39529146403dd95ab99f9babcebeff8c23f098)
contains a complete run of [a736602](../independent_i9/README.md) on top of
CP56. Both output maps remain empty. The earlier review head 70cf697 has
different refusal rules. Never rerun this attempt or import any of these
observations into calibration, including individually quiet cells.

From here run `git fetch origin evidence` if the evidence object is absent,
then `python3 -I audit39.py | diff - diagnosis.json`. The reader pins
the outer digest, reads only named files, runs the exact offline checker
in a temporary local clone and requires the terminal quality refusal after
bytewise review verification. Neither archived program runs. It then
independently decodes 24 × 85 samples, checks 113 phases × two clocks,
and requires exact agreement on the lists of failures. The archived
review saw no throttled blocks and a maximum of 76 °C. Across 2,712 phase
observations no process-vs-usage or capacity misses were counted.
Agreement between these counters cannot certify coverage.

## Nine failures on six cells

[Diagnostics](diagnosis.json) give percentages of the cell median in order
MAD, absolute chronological half gap and absolute alternating whole-pair
half gap. Limits are 15, 20 and 20 percent. Each line below counts once.
The final two lines test ratios, independently of the dispersion checks.

|Cell, spread|Clock or check|Observation|Refusal|
|---|---|---:|---|
|128 KiB × 1|wall|6.39 / 21.42 / 7.99|chronological|
|128 KiB × 1|CPU|6.43 / 21.44 / 8.00|chronological|
|128 KiB × 2|wall|14.25 / 1.60 / 27.63|alternating|
|128 KiB × 4|wall|20.97 / 5.10 / 7.61|MAD|
|128 KiB × 10|wall|15.24 / 22.99 / 14.95|MAD and chronological|
|signal, 4096 × 20|wall|8.95 / 4.41 / 21.98|alternating|
|plain, 2¹⁸ × 4|CPU|20.34 / 3.58 / 8.36|MAD|
|same|CPU / summed loop wall|0.467|below 0.85|
|same|paired exit / plain CPU|2.460|above 1.15|

* **Chase.** One lane's process and wall drift move together. At ten
  spread lanes CPU MAD is 4.67% while barrier wall MAD exceeds 15%.
  A slow lane can affect the maximum more than the sum. Neither 1 nor
  8 MiB shows the same refusals. This isolates a footprint/placement
  interaction worth testing. The receipt lacks per-lane spans, physical
  colors, backing checks on the chain and miss events. It cannot identify
  the responsible cache level, page placement or scheduler event.
* **Signal.** All 24 have 800 returns. Alternating CPU gap is only 2.19%.
  Of 924 labelled balanced partitions of whole order pairs only 12
  exceed 20% wall gap here, versus 260 for single-lane small chase.
  This is sensitivity to grouping, neither a significance test nor a
  replacement split. A return count cannot separate dispatch latency,
  issuer rescheduling and mutex reacquisition. In broadcast, a notified
  waiter still trying to regain the lock can count as sleeping.
* **Exit.** All 24 short four-worker plain CPU/loop ratios are below
  0.85. Exit coverage is 1.173. Paired exit/plain ratios are 1.012 wall,
  1.002 summed loop spans and 2.462 getrusage. Two waves of newly
  created workers and explicit joins do not protect the process reading.
  This reproduces the observer signature of [CP50](../v5/CLOCK_RESULTS.md)
  on another kernel. The long four-worker CPU ratio is still 1.090.
  A worker-side read may settle uncharged service. Loop wall also includes
  descheduling and the receipt has no independent thread charge ledger.
  Neither a correction factor nor an exact kernel cause follows.

## What to carry forward

`positive_tie` lists [positive, tied] counts for wall then CPU, out of
12 sums of forward and reverse within-block differences, left minus
right. Negative is the remainder. All 48 contrasts are included without
a price table. These signs are exploratory and share observations.

* Inside vs outside ordered history staging at 4, 10 and 20 workers
  increases elapsed in 71 of 72 pair sums and reduces process CPU in all
  72. Serializing work can reduce concurrency. A fixed additive lock cost
  cannot express both movements. Allocation increments vary in sign.
* Broadcast vs signal increases CPU in all 72 and wall in only 12.
  Counting unproductive wakes alone cannot give a wall prediction.
* First writes exceed rewrites for both clocks throughout. Placement and
  release need separate controls. Packed vs spread changes direction
  between 1 MiB and 8 MiB at ten lanes. Avoid a universal SMT multiplier.

No decoder outcomes, estimates, model parameters or adoption decisions
are updated by this readback.

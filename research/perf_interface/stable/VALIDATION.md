# Predeclared combined VM test

This is a one-panel diagnostic, separate from any physical calibration.
No decoder, corpus, previous timing table or fitted coefficient is an input.
Use the research VM only. Run once from the pushed source with
`python3 -I panel.py vm NEW_DIRECTORY`. Never overwrite a directory.
Replay with `python3 -I panel.py check DIRECTORY`. A matching replay
can report failed quality. Success of the command means reproducibility.
Both release maps are always empty. No retries or noise-based cuts.

## What is new

The studies in cache, cpu and signal are development data. Their tested
cases and controls inform the choices below. For cache use the first
screen's verified 2 MiB backing, 128 KiB active per lane and 2²³ steps.
Randomize the adjacent A, B and observer group as well as case order.
Longer cache schedules are a separate stress check. Keep the same
6,400-ticket steady signal and broadcast design, with 800 warmups.
Use yield for worker closure. It leaves no extra reader or rendezvous
in the plain worker and recovers CPU coverage in development, with
unresolved elapsed and precision failures. The caller has no retirement.
Grouping many short lifetimes measures total train service. Yield
can itself change service. Neither feature corrects unobserved CPU.

Use the closed `vm_cases` in interface.py, seed 6105, twelve shuffled
orders followed by their exact mirrors. Each arm is one fresh process.
34 cases × 24 blocks, 94 arms per block, 2,256 children. Estimate
3–6 minutes on this VM including build, plus lock wait. Use CPUs 0–3
under the existing four-CPU quota. Record cgroup throttling in each
block. No i9 topology, thermal, idle or frequency claim is possible.

* CPU controls use new loop lengths 98,304 and 1,572,864 per wave of
  four dependent multiplies per iteration. Run 48 short or 12 long
  waves, with caller, 1, 2 and 4 workers. Record issuer, spans,
  lifetime exit and entry readings as applicable. Each wave joins
  all workers before the next. A and B omit worker CPU clock reads,
  E reads before yield, X reads before work and before yield.
* Walk seeds 6101, 6102 and 6103 have never been used for screening.
  The first two change both cycle and length at 128 KiB. Include
  a separate 1 MiB base-page control. One and four lanes. O adds
  worker elapsed and CPU readings.
* 20 workers share four VM lanes, using 8,192 multiplies per ticket
  and 6,400 or 9,600 tickets for each condition policy. O reads
  issuer wall every 200 tickets. B in every family repeats A exactly.
* Mixed cases use a separate executable and seed 6104. A fresh pool
  processes 200 warm and 1,200 measured jobs with 8,192 multiplies
  each. Each has zero, one or four full private 128 KiB tours.
  Single uses a shared signal with one ticket outstanding among 20
  workers. The other policies broadcast bursts of four to four
  workers. Stage 32 KiB per job twice through a private buffer,
  either before ordered publication, inside the drain, or with a
  fresh allocation in the drain. Verify all bytes. Preserve actual
  wait returns, bursts and per-worker job counts. Claims can be
  unequal. Returning waiters need not have acquired the mutex yet.
* Reuse the original guarded 80 MiB touch and unmap mechanism at
  **two** lanes, absent from #39's page panel. Both page modes and
  both stripe schedules. Keep all three phases separate.

## Refusals and hypotheses

Retain #39's per-observation work, backing, fault and clock checks.
Use the same positive CPU and usage condition, at most two joint
capacity or agreement misses per 24, same 1 µs median floor, 15% MAD,
20% chronological and alternating-pair half differences on every
phase and arm. Capacity uses distinct lanes, one on release. Require
median CPU / summed busy spans in [0.85, 1.5], upper bound 2 on the
short creation controls. Also check recorded thread interval coverage.
For workers require nonnegative process minus issuer minus summed
exit readings on E and X. For the caller require issuer coverage of X
intervals. No double counting. Require each within-block E/A, X/A,
O/A and B/A median in [0.85, 1.15] separately on both clocks.

Add median absolute B/A error ≤8.5% per clock. Report the nearest-rank
90th percentile and flag values above 15%. No close ranking claim.
Any failed check or any quota throttle withholds a clean VM verdict.
If a row fails parsing, retain it, mark the entire case unscored and
fail the panel. Keep the other diagnostics. No substitutions.

Check three dimensionless identities with A only. Neither B nor
observers enter a forecast. Use the same rule on wall and CPU.

1. 1.5× steps with a new cycle gives 1.5× total walk time.
2. 1.5× jobs gives 1.5× total queue time.
3. With J measured jobs, t tours per job, S steps in the isolated
   6101 walk, and w active lanes (one for single and four for
   team), test the balance
   `mixed(t) − mixed(0) = (2048 J t / (S w)) × isolated(w)`.
   This assumes a balanced drain, one private chain per active lane
   and independent service. It can be wrong when contention, working
   set or effective parallelism changes. Do not sum waits or infer
   per-lock prices.

Report (left baseline + hypothesized increment − target) / target
using cell medians. Also compute this residual within each block
and give the third, middle and tenth of 12 mirrored-pair means,
plus the number of positive observed increments in 24 blocks.
These are diagnostic checks of fixed equations, including after a
quality failure. No measured rate is exported or applied to a decoder.
Use the strict <15% median absolute wall discrepancy as a descriptive
reference across all twelve challenges. Only a clean panel and all
twelve present can support a VM transfer verdict. Show each family
and tail separately. Do not fit a revised rule on these cases.

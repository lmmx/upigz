# Local fresh-output log

All ratios below are candidate time divided by the named comparison. Lower
is better. These are exploratory local comparisons under PLAN.md. See
[the separate record branch](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence)
for raw samples, builds, check results and individual decisions.

## Initial traces

At `fb898e1` the pass-1 barrier leaves three independent recoveries for
the caller on docs. Across 18 D traces per decoder and cell, median chain
times were 9.69 and 10.19 ms at 10 and 20 threads, respectively. On binary
20T the chain took 0.004 ms and there were no continuations. Binary
finder, pass 1, window handoff and replay took 6.22, 19.31, 0.39 and 8.90 ms.
Only 4, 14.5 and 8 workers respectively claimed any searches, pass-1 jobs and
replays (medians). Worker times include preemption. Treat the trace as a
mechanism check, never as an estimate of relative speed. Windows contained
no markers in 13/13 non-final docs chunks and 15/18 binary chunks. Both
Wikidata files and source have markers in every non-final window.

## R1. Overlap one recovery

If pass 1 ends strictly between the next two guesses, try continuing in
the worker to the second guess. Never extend to the stretch sentinel or
cascade speculative work. Count the false start only if chained. Expect
less caller work on docs, with a possible longer worker tail. Reject if
the tail or additional work costs the gain. No binary improvement expected.

Price `b0d56bc`, 16 mirrored pairs per cell per layout, seed 2901,
768 fresh processes and 24 exact preflights. Ratios are API / with drop.

| cell | vs fb898e1 | vs qualified | copy API |
|---|---:|---:|---:|
| docs 10T | 0.848 / 0.852 | 0.939 / 0.939 | 0.967 |
| docs 20T | 0.951 / 0.953 | 1.004 / 1.006 | 1.036 |
| binary 20T | 1.033 / 1.030 | 1.050 / 1.049 | 1.013 |

Exploratory intervals vs fb898e1 for docs API were [0.795, 0.905]
and [0.905, 0.999]. Including release the latter reaches 1.0001.
Binary is inconclusive [0.973, 1.096]. Every pooled copy interval
extends beyond 5% in at least one direction. Carry the docs improvement
forward for replication. This Xeon Platinum 8573C VM has a four-CPU
quota. Do not pool prices with the earlier EPYC or with the i9.

Ten new D traces per cell at b0d56bc using 23b543f's instrumenter
found extensions at 1, 5 and 13 on every docs call and nowhere else.
Median docs chain times fell to 0.009 and 0.008 ms. The longest pass-1
worker grew to 36.4 and 41.0 ms, so total time is the relevant test.
Independent review notes that the cap bounds continuation calls. A single
block can still cross an arbitrary number of bits.

## R2. Keep the caller working

With R1 as the incumbent, count the caller toward the requested limit
for pass 1 and replay, stop starting workers on exhausted queues and
allocate worker scratch only on first claim. Test whether short replays
and binary gain from fewer launches. Retain only with a consistent
advantage or a demonstrable benefit in combination. Test the ordinary
and failed-spawn paths before any selection.

Price `a796166` vs R1, seed 2902, 15 mirrored pairs per layout,
1,500 new processes, 50 exact preflights. API / with drop were
1.029 / 1.030 and 1.011 / 1.010 for docs 10T and 20T, 1.051 / 1.048 for
binary 20T, 1.014 / 1.008 for wd-64 20T and 0.980 / 0.987 for source
20T. All five API intervals cross 1. The docs 20T copy itself reads
1.073 [1.016, 1.133]. Binary was slower in both layouts. There is
no convincing benefit. **Reject R2** and remove its worker changes.

## R3. Overlap finder and token decoding

Compare directly to R1 to isolate the change. One fresh-only worker wave
takes search slots in order. Each slot's lookup is cached exactly once,
with no nested lock. Each worker looks up the right edge first so a ready
pair of boundaries can begin pass 1 before slower searches finish. Every
search still runs. Claim the index and stop permission together under a
short lock to prevent a delayed worker from creating a hole. Only present
starts scan across gaps to their next successor, and optionally one more
for R1. Preserve the ordered retry, exact allocation and separate replay.
Streaming uses the same search intervals in its original two steps.

Predict earlier token work and fewer launches. Reject if the extra storage
or waits for adjacent lookups outweigh the benefit on the target cells.
Confirm actual simultaneous search and token spans in a separate trace.

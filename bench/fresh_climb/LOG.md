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

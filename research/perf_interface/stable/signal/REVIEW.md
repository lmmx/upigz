# Independent review of CP62 queue and shared state

Scope is the [CP62 source](https://github.com/lmmx/upigz/commit/19947f462ad8e8ecf3ed1176b2ec64d522e3e710)
for the disjoint VM test. This review covers the execution paths in
`mix.c`, `signal/probe.c`, their parsers, the queue/mix parts of
`interface.py` and the paired checks in `panel.py`. It provides no
workstation clearance.

## Findings before validation

* Early mixed output derived burst count from jobs and width. The
  reviewed source counts actual issues and completed inner-loop
  iterations under the mutex, separately from per-worker claim counts.
  The parser checks each total. Independent modular products, byte
  checks, a 255 sentinel outside the source byte range and ordered prefix
  checks also cover the unmeasured warm tickets.
* One worker can claim another job in the same team burst before a
  delayed waiter gets the mutex. Summing claims is correct. Equal
  per-worker claims would be an unwarranted acceptance criterion.
  The reviewed interface records the maximum claim share, minimum
  number of participating workers and median returns per job.
* The wait predicates operate under one mutex and recheck completion
  and the waiter count after condition returns. A worker still waiting
  to reacquire can contribute to the waiter count. Thus broadcast
  observations are whole-service measurements under this predicate.
  They cannot establish a fixed number of separately completed wakeups.
* Both 6,400 and 9,600 at 8,192 multiplies have 800 warm jobs,
  all below the handoff probe limit. The mixed probe's smaller
  8,192-ticket limit includes warmup. Its 1,400 total is safe and
  each count separately divides evenly into the required bursts.
  The queue comparison uses the updated 9,600 and 6,400 keys. In the
  mixed comparison, evenly distributed service is a hypothesis and
  cannot be inferred from the team size.
* The composed replay checks order, arguments, source digests,
  validity of the elapsed boundary, and completion. A parse failure
  takes the whole case out of the identities and fails the clean-panel
  gate. Dispersed but structurally valid cases remain diagnostic.

## Independent test

Run `python3 -I review.py` here on the analysis VM with GCC's undefined
behavior sanitizer. The check uses its own VM lock. It tests 19
multiplies per ticket, seed 173, 1, 3 or 20 workers, one warm and
two measured jobs per worker in aggregate, with zero or one tour for
the mixed variants. All 48 mixed and 18 handoff children produced
valid witnesses with no sanitizer diagnostics. For each row, changing
one field at a time in the second clock, major faults, jobs, bursts,
returns, checksum, lookup or stamp count, backing or longest gap, and
first worker claim gave 594 rejections in 594 trials. These tiny,
off-grid smoke cases do not test timing quality or prove absence of
data races.

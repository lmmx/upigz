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

## CP64 independent protocol review

Reviewed commit [f8bb3f0bb71e90fe6ddf71a4bb43ca1c1f0759a0](https://github.com/lmmx/upigz/commit/f8bb3f0bb71e90fe6ddf71a4bb43ca1c1f0759a0).
I compared the [proposed calibration](../CALIBRATION.md), registry,
signal and mixed binaries, parser contracts, receipt handling and
contrast calculations. I authored the signal probe and its local screen.
This is a peer review of the composition and proposed protocol.
The queue implementation itself still needs external review before
physical use.

* The 15 input files match their Git objects. Independent SHA-256
  over the canonical digest map gave
  `ccb11d5b213bb4268e4c02d377e051f8ba111cbddd490069d081dc834a38e6ca`.
* Independently translating the written registry and sorting 79 cases
  and their arms, reversing both orders every second block, gave
  205 observations per block, 4,920 children and order digest
  `33abf53cfd9172cb9fffb40df1030f2a96ce802ec6c8fa3482140bc9f6408eec`.
  Both values match [design.json](../design.json).
* The 1,008 queue children entail 7,257,600 handoffs including
  warmup and 252,680,601,600 dependent multiplies. The 1,152 history
  children issue 564,480 bursts. The estimated 18–32 min for the
  complete grid is plausible given the stated planning assumptions.
  Pre-spins and first quiet readings consume 540 s before probe
  and launch costs. A full wait for quiet can add 432 s.
* All 11 protocol tests passed. An additional [independent
  check](protocol_review.py) uses the protocol's invented raw fixture
  with varying signed perturbations of both clocks. After mirroring,
  the 12 intended pair factors span −5 to +6. All 96 signed results
  matched the expected third, median and tenth values, including
  the sign reversal for negative factors, CPU denominators and the
  direction of both history contrasts. The synthetic success retained
  the hold.
* The offline receipt reader requires external pins and compares
  binary hashes without executing archived programs. Its elapsed and
  telemetry bounds cannot establish actual execution of every spin,
  placement, inherited quota or operator authenticity. The proposed
  future collection boundary explicitly retains these responsibilities.

**Keep HOLD.** No blocking discrepancy was found between the
written proposal and these offline checks. The disjoint VM panel failed
quality. Readback and algebra tests do not qualify transfer, release a
table, or authorize a workstation attempt. No physical launcher was
tested or requested.

To check the protocol reviewer from here, run
`python3 -I protocol_review.py` and `python3 -I ../test_protocol.py`.
The former requires the exact CP64 input digests.

## CP67 first-tour intervention

I also read [a1a9b96d3a3c39df05c957725ecdff8d9bc03414](https://github.com/lmmx/upigz/commit/a1a9b96d3a3c39df05c957725ecdff8d9bc03414)
against the [intervention plan](../return_path/PLAN.md). The first
draft selected a chain with a conditional modulo on every ticket.
The frozen version computes the owner once before entering the queue.
Each worker builds and verifies its own cycle before entering the mutex.
The issuer waits for all workers to enter their condition waits before
publishing work. A worker dereferences the selected read-only cycle
only after obtaining a ticket. These operations establish initialization
before sharing. A lane owner is on the same pinned CPU.

The schedule has 18 handoff groups with two replicas and one three-arm
control per block, 936 children in total. The conversion factor is
800 × 2,048 / 2²³ for one additional tour per ticket with one ticket
outstanding. Comparing five tours against one plus four such increments
also changes the permutation seed. Locality is evaluated separately
by comparing private with lane-shared within each tour count. Neither
test identifies a hardware cache level or a lock price. This review
used source inspection only and initiated no additional measurements.

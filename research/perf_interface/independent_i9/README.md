# Independent i9 calibration after CP56

Frozen for review. One attempt may collect synthetic service measurements.
No production decision, decoder timing, refit, model update or winner follows.
Base commit `67b99e1dec8ab6e9dba6bfc708b9c0c1ef1ed2c3`. The launcher
checks the v5 implementation and evidence trees. The only dependency on
v5 code is its unmodified [CP50 clock control](../v5/checks/clock_effect.c).

## Release and replay

From the repository root, on the exact review head, run
`just bench-i9-independent 1` for the offline build and synthetic tests.
Python 3.10+, GCC on x86-64 Linux, glibc, taskset, GNU coreutils, git and
just are required. Compare `bash bench/i9-independent-digest.sh` with
`bench/i9-independent.frozen`. The digest includes this protocol, both
sources, runner, order, checks and scorer. Keep the branch at the reviewed
commit. Any change requires fresh clearance.

Release requires independent review of that SHA, passing Actions and
statuses, the decision rule on #2 and a single entry through the shared
workstation queue under PROTOCOL §9. Reconcile both repositories' active
work, ready and hold tags, evidence and existing attempt markers first.
The queue resolves the ready tag to the exact commit and invokes
`just submit bench-i9-independent` under the machine lock. The recipe
requires that inherited lock and atomically consumes a second marker inside
the runner's once-per-commit directory. Never invoke collection directly.
No restart, automatic retry or replacement of an invalid attempt.
No 3% exception applies here. That permission belongs only to the same-chunk
correctness guard in M3a #34.

Expect **6–10 minutes** on an idle i9. 2,040 fresh samples incur 204 s
of pre-spin plus 48 s of quiet checks. Allow about 50–140 ms per sample
on average for setup, computation, full memory checks, process launch and
telemetry, plus build and bundle overhead. This is a planning estimate.
The collection timeout is 1,200 s. Queue wait and upload are additional.

Keep even a failed attempt's one tarball. Verify the submitted SHA-256 and
revision against #2 independently before trusting any inner hash. On the
same clean checkout, replay without executing any archived binary using
`python3 -I research/perf_interface/independent_i9/recipe.py check RUN_DIR`.
Require a successful launcher outcome, exact manifest, canonical raw records
in scheduled order, complete receipt and byte-identical recomputed review.
The receipt hashes detect corruption. They do not authenticate the operator.

## Measurements and contrasts

Each of 12 orders sorts the 85 unique cells by SHA-256 with seed 5701.
Follow each by its reverse. Each process receives one cell, after 100 ms
of all-lane pre-spin. No separate warm measurement. Read Linux sibling
pairs, selecting first siblings before second siblings for spread and
filling pairs consecutively for packed. The issuer shares lane zero.
New probes pin each worker. CP50 restricts the process to its lane set.

* **Coordination.** Workers start asleep. Issue 800 useful tickets,
  each with 4,096 or 65,536 dependent multiplies. Compare signal with
  broadcast at one ready job per burst. Count actual condition returns.
  The single-waiter signal supplies the baseline. Each burst ends when
  all jobs have completed and no worker holds one. After a broadcast, a
  woken worker may still be returning to its wait.
* **Shared state.** Issue a team-sized burst to 1, 4, 10 or 20 workers.
  Claim and publish under one mutex. Drain only the ready ordered prefix.
  Move identical 32 KiB history staging and copying from outside the mutex
  to that drain, then add malloc/free inside it. Check all output bytes,
  products, ticket counts and commits. Compare inside minus outside and
  allocated minus inside. These are changes in whole-burst service,
  including scheduling and cache effects. Never add overlapping waits to
  elapsed time or treat a recorded CP56 hold as a mutex price.
* **Cache and SMT.** Each lane walks a verified private random cycle of
  64-byte lines for 2²⁰ dependent accesses. Use 128 KiB, 1 MiB and 8 MiB
  per lane at 1, 2, 4, 10 and 20 lanes. Contrast packed minus spread
  at fixed 2 and 10 lanes. At 20 both placements occupy the full chip.
  These are footprint controls, without claims about hardware miss counts.
* **First touch and unmap.** One fresh guarded 80 MiB mapping per child,
  4 KiB or THP advice. Write contiguous partitions aligned to 2 MiB or
  interleave 4 KiB stripes across workers. Elide duplicate single-lane
  stripes. Time first write, rewrite and munmap separately. Verify every
  byte and VMA-specific AnonHugePages after each write outside timing.
  Keep workers alive through release. Compare first minus rewrite and
  striped minus contiguous. Never fold release into the first-write price.
* **Clock control.** Reuse CP50 in caller, one-worker and four-worker
  forms at 2¹⁸ and 2²² iterations with no worker CPU clock or an exit
  read. Verify the modulo product and summed loop span. The same executable
  handles both observers. No process CPU rescaling.

The raw lines alternate a block header, its scheduled samples and a block
trailer. Each sample carries block, cell, placement, package temperature
and throttle count, MHz and integer counters. See `FIELDS` and `parse`
for units and suffix checks. CPU is process time, including the issuer.
Wall is elapsed time. Report per-cell medians in ns and paired changes in
ns per ticket, per lookup per lane (aggregate CPU divided by steps per
lane), or per byte. Average paired changes across each forward and reverse
order. Report the median and third through tenth order statistics of the
12 averages as a descriptive spread. Preserve negative contrasts.

## Predeclared refusal rules

* Require the full 10900K, ten sibling pairs, unlimited cgroup quota,
  4 KiB pages, madvise THP, intel_pstate powersave, balance_performance
  and turbo. A cgroup level without `cpu.max` sets no quota. Refuse
  missing telemetry, a new core throttle in more than 4 of the 24 blocks,
  or a block whose median post-spin mean frequency is outside 3.5–5.5 GHz.
  Report the throttled blocks and highest package temperature. Before each
  block wait for two quiet seconds with at most 1.5 busy CPUs and at most
  half of each CPU, refusing after ten readings. Block-wide busy time less self and child CPU
  must lie within −0.5 to +1.5 CPUs including accounting tolerance.
* Refuse incomplete or extra rows, major faults in new measurements,
  arithmetic or placement failures, mixed backing and invalid fault counts.
  Require 20,480 base faults or 40 huge faults, allowing concurrent first
  faults per striped huge page up to lane count, plus 2 per lane and 4
  incidental. Rewrite allows only that incidental budget, unmap at most 2.
* New raw and monotonic elapsed readings must agree within 1% plus 3 µs.
  For each phase and both clocks require median at least 1 µs, median
  absolute deviation at most 15%, chronological half and alternating
  order-pair half median differences each at most 20% of the median.
  The median paired exit/plain ratio must lie in [0.85, 1.15] separately
  for elapsed and CPU at each control size and placement.
* Require positive CPU and getrusage in every observation. In at least 22
  of each phase's 24, require agreement within 10% plus 20 µs, and CPU
  within 110% of elapsed times available lanes plus 50 µs (one lane for
  unmap). Median control CPU divided by summed busy-loop walls must
  lie in [0.85, 1.5], upper bound 2 for short controls including thread
  creation. Report wall and CPU failures separately. Any failure withholds
  all calibration. No outlier removal, imputation, silent fallback or retry.

### Correction before any data

Independent review held `70cf69750288989fb187d9bbeb4266da6b9839df`. Four
rules would probably have spent the attempt for reasons unrelated to the
data. The cells, order, probe, stability gates and contrasts are unchanged.

* **Frequency** was judged on every reading. In `i9-physical` and `i9-w6`,
  529 of 138,816 readings of the same mean after the same spin were below
  3.5 GHz, because a CPU idle for 20 ms reads as the policy minimum. Every
  disjoint run of 2,040 had one. Every disjoint run of 85 had a median of
  4,900 MHz. The pre-spin now blocks on exit instead of polling.
* **Throttling** was refused at one event. Both of those runs were accepted
  with about 20 batches in which the counter rose, never more than 4 in any
  24 in a row. The separate 90 °C limit is gone: the counter records the
  slowdown itself.
* **`cpu.max`** is absent where the parent does not delegate the controller.
* **CPU accounting** was refused at one disagreement in 24. Linux leaves out
  the pending time of other running threads.

The quiet check now waits, as the earlier runner did, before a block has
any samples.

Keep CP11's mixed grid, v5 studies, CP56 observations, #34 and pay-once
qualification entirely outside this input space. No second cache, wake,
fault or release suite runs alongside it. Freeze a valid probe table and
any future prediction rule before opening any separately registered,
previously unseen decoder holdout. This attempt has no decoder holdout
reader and cannot validate transfer to decoding.

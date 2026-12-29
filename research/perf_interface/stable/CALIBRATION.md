# Proposed decoder-free calibration after #39

**HOLD · offline design only.** No hardware entry point, queue change,
tag, second attempt or production adoption. #39 remains INVALID and
spent. The new design has its own identity. The quality of a VM
prototype cannot clear a workstation run. A separate implementation
and authorization of collection would require a new review.

From this directory, `python3 -I protocol.py` computes the design
digest, order hash and counts without collecting anything.
`python3 -I test_protocol.py` uses invented counters. Python 3.10+,
Linux x86-64 and gcc with the flags from a736602 are the target.
Review the complete source and tests at the exact pinned commit.
No random input file, decoder, measured residual, coefficient update or
decoder holdout reader belongs in this program.

## Size and expected time

Expect **about 18–32 minutes** on an idle i9, excluding queue and upload,
with a proposed one-shot timeout of **3,600 s**, no restart. These
are workload estimates, independent of #39 sample times. Each of
4,920 children requires a separate 100 ms preparation spin across
20 logical CPUs. This alone adds 492 seconds. Twenty-four initial
quiet checks add 48 seconds. Waiting the full ten quiet checks
adds up to 432 more seconds. The following per-child budgets include
launch, initialization, work, checks and telemetry after spin.

|Family|Groups|Children|Assumed mean ms|Total s|
|---|---:|---:|---:|---:|
|Clock closure|6|576|50–115|29–66|
|Cache and SMT|21|1,512|50–140|76–212|
|Signal and broadcast|14|1,008|250–550|252–554|
|Ordered history|24|1,152|75–180|86–207|
|Page service|14|672|75–220|50–148|

With quiet at first check this gives 1,033–1,727 s before build
and bundle. Allow 30–120 s for those. As a scale check, queue work alone contains 252.68 billion
serial dependent multiplies including warm jobs, roughly 155 seconds
at an assumed three cycles and 4.9 GHz before any scheduler work.
These assumptions size the experiment only. No timing or quality
decision adapts to them.

## Registry and measurements

The executable registry `interface.proposal` is closed. Order 205
children in each block by `interface.order(b, True)`. SHA-256
of canonical JSON with seed 6203 and the order-pair number sorts
groups, then arms within group. Reverse the complete list on the
next block. Twelve draws and their mirrors. Fresh process per arm,
all clocks in ns. A and B are identical launches including seeds
and CPU IDs. Only A contributes to a table. No pooling with B,
or with the observer arms. Use the real sibling map in first-CPU
order. Spread takes first siblings before second siblings. Packed
fills both siblings consecutively. All workers and the caller have
singleton placements, issuer sharing the first CPU. Each group
retains the same lane set across arms.

* **Closure.** Caller, one and four workers. Each worker executes
  2¹⁷ or 2²¹ iterations of four dependent multiplies. Use 64 short or
  16 long waves of fresh threads with explicit joins. Workers call
  sched_yield after the measured loop and before exit. Caller-only
  controls never yield. Include all creation, yield and join time.
  A and B omit worker CPU reads. E reads at loop exit, X at both
  ends. Verify products, placement, per-wave spans and lifetime
  readings. A yield requests scheduling without guaranteeing a
  switch. The experiment qualifies these boundaries alone, **never**
  unmodified short-lived threads, decoder CPU or a multiplier.
* **Cache.** Private fully checked 64-byte-line cycles, seed 6201
  with lane offsets, one pass to warm. 128 KiB active in verified
  2 MiB backing for 2²³ loads per lane, 1 and 8 MiB active in base
  pages for 2²⁰. Keep backing in the key. Changing from the small
  to a larger footprint also changes backing and duration. At
  1/2/4/10/20 lanes use spread, also packed at 2 and 10. Caller walks
  lane zero. O adds worker raw wall and thread CPU bracketing.
* **Handoff.** K = 4,096 and 65,536 dependent multiplies per job.
  One ready ticket, shared signal at 1/4/10/20 workers and broadcast
  at 4/10/20. Prime 800, measure 6,400. O clocks the issuer after
  every 200 tickets. Count actual returns and per-worker claims.
  After notification some waiters may still be reacquiring the
  mutex. Neither wait counts nor observed gaps are additive costs.
* **Ordered state.** Same K and team widths. Mix binary with seed
  6202, zero timed tours, private chains initialized and checked
  before timing. Issue 200 warm and 1,200 measured tickets in
  team-sized bursts. Stage and copy 32 KiB per ticket outside the
  mutex, inside the ordered drain, or with allocation inside.
  Verify products, all bytes, claims, bursts and lookups.
  A burst can distribute unevenly. No combined cache contention
  price follows from this zero-tour control.
* **Pages.** The unchanged guarded 80 MiB mechanism in
  ../independent_i9/probe.c only supplies page tests and the planned
  preparation spin. 1/4/10/20 workers, 4 KiB and huge, contiguous
  and striped except duplicate single-lane stripes. First write,
  rewrite and release are three distinct phases. Keep workers alive
  through release, verify every byte and VMA-specific backing.
  Refuse wrong faults under the original exact budgets.

## Refusal and output

Apply the unmodified host rules in [a736602](../independent_i9/README.md),
including full 10900K, 20 CPUs in ten pairs, no inherited cgroup
quota, THP madvise, 4 KiB, turbo and policy checks. Check all levels
even when mounted at the cgroup root. Require 2 s quiet with at most
0.5 busy per CPU and 1.5 in total in at most ten readings before
each block. Check outside load −0.5 to +1.5 CPUs, complete thermal
telemetry and monotone throttle counters, at most four affected
blocks, median post-spin mean 3,500–5,500 MHz per block. Report
highest temperature. Check all clocks, work, coverage, exit
accounting, drift and A/A precision as in [CP62](VALIDATION.md#refusals-and-hypotheses).
All 261 arm × phase series must pass. Require issuer CPU within process CPU and enough elapsed time for
all inter-block quiet checks. The short upper coverage
limit is 2 and long 1.5. There is no quota exception, threshold
adjustment, new clock rescaling, deleted cell or validity by subset.

Any structural failure rejects the bundle. Any measurement refusal
withholds **both** output maps. Even a complete success returns
`release=false` at this review stage. A passing fixture exercises
101 whole-phase medians for both clocks and 96 signed contrasts.
For each of 48 differences, average forward and reverse within-block
changes and report third, median and tenth of 12 means per clock.
Broadcast minus signal, inside minus outside and allocated minus
inside use ns per ticket. Packed minus spread uses ns per step per
lane (aggregate process CPU divided by steps per lane). First minus
rewrite and striped minus contiguous first use ns per byte. Keep
negative values. Release remains separate. No decoder prediction,
close ranking, additive price interpretation or hardware transfer.

## Future receipt contract

The executable reader is `protocol.readback(path, revision, machinery,
completion_digest)`. Require independent authentication of the archive,
review SHA, machinery and completion digest. Keep binaries as bytes
for hashing only. Canonical sorted compact JSON, LF terminated.
The manifest binds revision, machinery, flags, compiler, binary hashes
by family, initial throttle count and machine. Include affinity, online
CPUs and quota status. The completion file binds manifest and raw
SHA-256. Require byte-equivalent canonical recomputed review.
The full synthetic fixture in test_protocol.py specifies these fields.

Each block in raw.jsonl has a header [index, machine, quiet per mille,
tries, effort], scheduled records [index, case key, arm, argv excluding
binary, thermal pair, MHz, raw counters, enclosing monotonic child ns]
and a trailer [index, thermal pair, effort]. Use a 20 s child timeout.
The page probe's all-CPU pre-spin must complete successfully before
reading MHz and thermal counters and launching **each** child.
Effort is [monotonic ns, busy ns, self plus children CPU ns]. Require
enough time for every spin and child, in addition to the host gates.
Timing bounds alone cannot prove a spin, placement or unlimited quota.
The future launcher must enforce these, check clean pins, retain
platform metadata and archive success or failure under the shared
machine lock with one atomic attempt marker and no retries. Require
new independent review, statuses, a separate decision and fresh
authorization through the workstation protocol before that work.

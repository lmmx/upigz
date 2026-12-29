# Fresh contiguous output on the i9-10900K

**HOLD for physical use.** The strongest structural successor is
[N38 at dcee5fd8](https://github.com/lmmx/upigz/commit/dcee5fd8ca43ff7ae0cde6ef472a18a648b40b25).
It lowers constructor and complete decode work on both Wikidata sizes at
the target geometries. Its 10T and 20T median CPU and API-plus-release
times on a four-CPU VM both exceed W3 at 1 MiB in all four comparisons.
**There is no demonstrated 10/20T speedup.** Keep the decoder in research.

The [original #37 registration](../../docs/journal/2026-12-28-i9-pay-once-registration.md)
at `6e1f79a0c23e72ea34e0b40fd2d18a73cfb61a96` is spent and unchanged.
Its [readback](https://github.com/lmmx/upigz/blob/f20085fb36548b2eea1a71e66838c68d4dc462b2/docs/journal/2026-12-28-i9-pay-once-result.md)
is **INVALID (MACHINERY)**, interrupted after 61 of 167 batches.
The [archive check](data/spent.json) verifies SHA-256 and absence of the
completion marker by name. No extraction or use of partial timings, no
cause inferred, no retry. PO below always means a **new local build of
the original code**. Only the old source, input definitions and
pre-interruption design inform the successor.

## What was reduced

[Full report by control](data/chosen/report.md) ·
[Raw native records](data/chosen/raw.jsonl) ·
[Quartiles and deltas](data/chosen/comparisons.json) ·
[Split audit](data/chosen/routes.json) ·
[Environment](data/chosen/build.log)

The values in each pair below are **PO → N38**. Ir/B counts simulated
instructions per decoded byte in separate single-worker processes on
the same deterministic compressed boundaries. The thread column names
the target geometry. Build includes construction and teardown. Full
also resolves histories, creates the contiguous output, checks the
trailer and frees the storage. Both include setup. Do not subtract
these totals. The last two columns are medians of independent **threaded**
calls with each decoder's actual split policy.

| File | T | Cut KiB | Build Ir/B | Full Ir/B | Minor faults | Above nominal pages |
|---|---:|---:|---:|---:|---:|---:|
| wd-64 | 10 | 192 | 8.1638 → 7.0215 | 11.4530 → 10.2995 | 18,589 → 17,782 | 2,207 → 1,400 |
| wd-64 | 20 | 160 | 8.1652 → 7.0223 | 11.4899 → 10.3338 | 20,072 → 18,852 | 3,690 → 2,470 |
| wd-256 | 10 | 192 | 8.0423 → 6.9241 | 11.2792 → 10.1545 | 68,962 → 66,938 | 3,438 → 1,414 |
| wd-256 | 20 | 160 | 8.0437 → 6.9248 | 11.3174 → 10.1915 | 69,648 → 68,033 | 4,124 → 2,509 |

This removes 13.9–14.0% of constructor instructions and 9.95–10.07%
of full instructions. Write references fall 25.6–25.7% and 20.7–20.9%
respectively. A write can span multiple bytes. The rebuilt PO control
uses identical cuts and token volume here. Its whole-process split
varied, so all seven instrumented whole-process PO contrasts are withheld.

A [clean rebuild](data/rebuild/comparison.json) at a different path
repeated all 16 target profiles. The largest change in the N38 versus PO
reduction was 0.000005 percentage points for instructions and 0.000094
for writes. The binary hashes changed. All 60 exact outputs and 156
preflights passed. The D/J branch crossings moved to 2,546/11. Original
PO splits varied again. [Two cold builds](data/cold/result.json) at the
original absolute source location reproduce all original executable
hashes. Pin that location and the final binaries in any new dry receipt.
Preserve each measurement with its own binaries.

Total native minor faults fall **2.3–6.1%**. Subtracting
`ceil(decoded bytes / 4096)` gives a 33.1–58.9% reduction in the
remainder. This subtraction is a scale reference. It cannot identify
the pages involved. The [allocation probes](data/chosen/resources.txt)
charge a fresh allocation, one touch per page and a complete fill
separately. A fresh caller still needs all output pages.

### Whole process, independent W3 controls

Each structural value is the median Ir/B of three whole processes
including input setup, finder, workers, allocation, decode and release.
The two W3 sizes are independent comparisons. Neither exposes actual
splits. The life columns are 15-process native medians in milliseconds
from padded input through API and immediate drop. They exclude any
hash or consumer. Peak memory includes input setup.

| File | T | N38 Ir/B | W3 1 MiB | W3 256 KiB | N38 life | PO life | W3 1 MiB life | W3 256 KiB life |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| wd-64 | 10 | 10.5423 | 12.4236 | 12.9327 | 33.59 | 34.29 | 32.59 | 33.40 |
| wd-64 | 20 | 10.8210 | 12.3823 | 12.8758 | 40.13 | 37.99 | 32.04 | 34.78 |
| wd-256 | 10 | 10.4488 | 12.0236 | — | 131.18 | 118.56 | 125.47 | — |
| wd-256 | 20 | 10.6108 | 12.0286 | — | 148.30 | 131.85 | 127.15 | — |

All six instruction ranges separate. Against 1 MiB W3, N38 uses
11.8–15.1% fewer instructions, 52.3–56.5% fewer write references and
13.2–17.0% lower native peak memory. Simulated conditional misses rise
7.5–12.5%. Against 256 KiB W3 on wd-64, instructions fall 16.0–18.5%
and writes fall 56.7–58.8%. Model counts cannot value contention or
predict physical timing. On heldout-docs 10T the instruction ranges
overlap, N38's median is 1.3% higher and conditional misses rise about
58% against W3. Binary 20T has 16 more median minor faults than PO.
Keep all transfer, multi-member and low-thread controls.

## Why keep this version

* The [scheduler](src/pay_once.rs) waits at the earliest possible split
  for the finder. N5 exposed an exact result that missed the parallel
  route. A false start can continue on the live builder across workers.
  A high expansion hint of at least four at eight or more threads caps
  requested cuts at 192 KiB, or 160 KiB from 12 threads. The hint
  changes scheduling and reservations only.
* The [constructor](src/pay_once_kernels.rs) seeds the initialized
  65,536-symbol ring once per start. Only the small overshoot folds
  back. A 16-symbol read for a match of distance at least 16 precedes
  its dependent write, including overlaps. Short distances and wrapped
  sources keep their own paths. The final vector ends at the exact match
  limit. The pending literal run derives from the append cursor.
* Ordered commit resolves up to 32 KiB of valid history from at most two
  ring slices. Marker-free lanes resolve directly. Other lanes consult
  the preceding window. Moving the old window to replay and recycling
  the builder removes a 32 KiB history copy and a 64 KiB symbolic
  snapshot per retained suffix. Replay gets disjoint mutable output
  slices. Slot count follows thread count on the target cells.
* Four-byte commands and separate literals remain growable. In the
  [reservation experiment](data/reserve/summary.txt), pooled token
  capacity at 10/20T falls from 4,833,280 / 8,137,360 bytes to
  4,014,080 / 6,717,440. N38 holds that capacity on both target files.
  Cumulative wd-256 suffix tokens are 60,640,628 / 60,725,248 bytes.
  Capacity, cumulative payload and resident memory answer different
  questions.

The [journal](../../docs/journal/2026-12-29-fresh-next.md) retains the
failed [N5 route](data/cyclic/routing-failure.txt), source history and
every decision. [Tail reconstruction](data/tail/) repeated too much
dependency work. [Zero retained commands](data/again/) saved more
faults but paid for a second entropy traversal. [Packed commands](data/packed/)
saved about 7.4% of payload and cost 12.8% more full work on wd8/192.
[Compact history](data/guard/) exceeded its 1% work allowance.
[Vector replay](data/replay/) and [interior replay](data/interior/)
lost on instructions or conditional misses. These remain useful
tradeoffs if the objective changes.

The [N49 retest](data/modern/summary.json) eliminates all token buffers
on the N38 constructor. Compared with N38 in the same checkout it saves
23.9% of constructor instructions on Wikidata and 1.2–7.1% of total
threaded minor faults. The second entropy decode costs 7.8–8.2% more
full instructions, 38–39% more simulated conditional misses and
21.7–25.5% more native CPU. All transfer cuts also lose on instructions.
Keep the [patch](data/modern/interval.patch.gz) as a memory alternative.

## Semantics and evidence limits

The decoder crate forbids unsafe code and keeps the system allocator.
Distances refer only to valid history in the current member. A speculative
boundary is checked before commitment. CRC parts combine in order.
Each trailer checks CRC and length modulo 2³². A short hint spills in
order and still returns a contiguous result. Members are isolated.
The existing strict zlib-compatible header and dynamic-tree checks remain,
including the 30-distance-code header limit. Address space and available
memory still constrain fresh output.

* [Release tests](data/chosen/tests-release.log) and
  [debug tests](data/chosen/tests-debug.log) exercise short histories,
  long literal runs, malformed codes, stored blocks, false starts, header
  fields, BGZF, concatenations, continuations and CRC/ISIZE failures.
  A [real 4 GiB + 123 byte member](data/chosen/wrap.log) matches at
  10/20T with 361/345 spills. The eight planned files require zero
  candidate spills.
* [Generated differential](data/chosen/differential/) checks 1,024
  valid streams comprising 3,968 members, 2,304 fresh calls and 512
  damaged calls. [Overlap checks](data/chosen/overlaps/summary.json)
  put all 8,388,608 legal length/distance pairs in parallel suffixes at
  both targets, with a scalar oracle, Python gzip and 1,615 separate
  history checks. This is coverage, not a proof for every bitstream.
* The [selected screen](data/chosen/) records 60 exact checks before
  900 independent no-consumer lifetimes and 45 page probes, 80 fixed
  profiles and 69 simulated processes with separate trace and exact
  runs. No elapsed result from instrumentation enters the selection.
  See the [offline audit](data/audit/complete.json) and [reproduction
  instructions](README.md).

## Decision requested at a future review

**Review the new design only. Do not run, tag or enqueue this checkout.**
The [draft 6 protocol](qualification/PROTOCOL.md), [plan](qualification/plan.json)
and [review](qualification/REVIEW.md) describe an offline comparative
research screen. The [manifest](qualification/review_manifest.json)
binds its implementation and retained evidence. The plan digest is
`d1d46e00542d6317f378be326fa547619b507497b188675f95e5e0b03c46f80c`.
Dispatch is disabled. The author review and local adversarial checks
do not grant independent clearance.

The [cost and decision review](qualification/DECISION.md) projects 134
minutes of work before contingency, down from 173 in the retained draft
5. A schedule with half the rounds on every transfer missed the A/A
target. Draft 6 shortens only the 13 lower-variation transfers. Report
all nominal loss signals. The 16 transfer panels use a one-sided family
of 64 lower bounds for formal losses, plus an ordinary 95% upper bound
below 1.05 on every D and pooled ratio to advance. A single uncertain
transfer can hold the decision. The sensitivity study finds limited
power for 2% effects. It does not estimate real decoder speed.

1. Independently check this source, controls, resource gates, layout
   treatment, score rules and precision assumptions. Preserve the 22
   original panels and four new PO comparisons. The future child hashes
   between API and release clocks. Keep that lifetime distinct from
   immediate drop here.
2. Implement and review a trusted physical adapter under the existing
   machine lock. Bind a unique spent start before preflight, an external
   current witness, monotonic watchdog, archive readback and immutable
   evidence commits. Test actual crash and restart at setup, mid-round,
   after archive and before final publication. The local
   [restart drill](data/review-v6/drill.jsonl) and [pinned mibz2
   recovery](data/review-v6/upstream.json) cover offline state only.
3. Require a **new** owner-approved registration at the exact future
   adapter, source, plan, binaries and input pins. Require independent
   review, exact-commit CI, byte parity, a fresh dry receipt and explicit
   workstation authorization. Both local D/J passes were 156/156 with
   2,550/11 crossings. One PO split changed between them. Both are retained.
   Do not repeat, replace or filter any failed physical process.
4. Only a verified whole batch can resume. Each of 24 balanced units
   visits all 26 panels, with 156 warmups, 1,476 timed calls and 273
   progress markers. Archive before yielding. An unresolved opening
   blocks advancement. Preserve partial evidence without comparing it.
   Reserve a full 900 seconds per next unit inside the four-hour active
   budget, including quiet waits, preparation and archive readback.
5. Only final evidence can enter the 104 A/A checks. Require all to
   pass before any A/B contrast. Keep API and API plus release separate,
   and W3 full, W3 quarter and PO decisions distinct. Only ADVANCE on
   both metrics merits consideration of a separate atomic qualification.
   Adoption, merge and release remain outside this investigation.

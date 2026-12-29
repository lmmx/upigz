# Offline review of the fresh-next comparative protocol

Reviewed 2026-12-29 against the N19, N28, N40 and N48 receipt contracts. Disposition **HOLD
for physical use**. This is an author review backed by independent schedule
construction, known-answer tests and adversarial replay. Independent approval and permission to spend a workstation attempt
remain outstanding.

Run `python3 -I qualification/test_review.py` from research/fresh_next.
[Current receipt test log](../data/review-v6/receipt-tests.log). Only artificial
exported data and the frozen plan enter this suite.

| Review question | Check and disposition |
|---|---|
| Does the successor silently reuse an old registration or omit an awkward control? | Compare a multiset of all 22 original file/thread/control tuples plus the four PO arms. D and J are layouts, never independent clocks for uncertainty. Quarter, full, PO, W5 and W3 remain separate. Registration alterations are refused. The attempt is explicitly exploratory. |
| Can an interrupted prefix drive selection? | No result on one, several, or even all 24 sealed units without final evidence. A stale trusted tip, missing bundle, gap, arm swap, altered hardware, invocation, pin or evidence hash is refused. An opening, partial trace or awaiting-publication trace enters recovery. |
| Is every batch balanced on its own? | A separate integer construction from the seed checks each of 35,424 positions. It uses neither the grid producer nor the mibz2 order functions. Every panel visits every position. Short panels reverse each rotation in paired units. Paired batches invert panel order. |
| Can a cursor be reused for timing? | Restart goes only to a clean boundary with a matching latest witness. Tests exercise repeated or skipped markers, cursor rewinds, partial warmup, interruption, overwrites, stale predecessors and missing open markers. Stalled, held, superseded and ended receipts have distinct outcomes. |
| Can an implausible measurement pass? | Reject changes to output, preflight, routing, effective chunks, spills, process order, counters, temperatures, frequency, durations, executable hashes, JSON uniqueness and finite numeric values. Check quiet, per-unit cap, cumulative wait and active cap. Rebuilt complete archives exceeding either background-load guard fail. |
| Are verdicts observable only after the A/A gate? | A constant copy offset triggers bias and alternating noise triggers imprecision. Neither emits A/B results. A deliberately slower quarter control comparison stays visible even with a gain on the same input against the full control. Added drop cost independently changes the decision. |
| Is a positive result a production decision? | The all-positive synthetic case reports ten primary gains on each metric, marks adoption false and cannot satisfy an adoption continuation. Adoption requires a separate atomic experiment. |

## Changes prompted by review

N18 corrected the initial budget and precision tradeoff without consulting
interrupted observations. N19 moved start ahead of preflight, charged
preparation and bound progress to an external current receipt digest. A
self-consistent but stale export alone had been indistinguishable from a
clean yield. The second readback now takes the trusted digest and an explicit
open trace or null. Restoring an old archive with its own old digest still
requires a current trusted source to catch the rollback. Do not obtain that
digest from the archive under test.

N28 pins the selected N26 source and replays the same design on new
fixtures. It adds a raw quiet-probe trace, derivation of outside load and
an explicit archive timestamp. The active stop inside the bundle cannot
certify how long publishing that very bundle took. The following witness
now also charges that interval and prohibits starting a new unit during
it. The synthetic case spends 500 seconds doing work and 20 archiving,
leaving 1,920 seconds after 24 units. This is a test clock. It carries no
information about machine performance. All 15 review groups pass.

## Outstanding boundaries

* The trusted writer, machine lock, watchdog, attempt uniqueness across
  stores, ordering of durable publication, evidence commit fetch and outer
  archive verification belong to the physical adapter. Offline replay
  checks the exported records and cannot establish those facts alone.
* Run a crash drill at start, mid-warmup, mid-round, after archival and
  before final publication on the reviewed adapter before any owner-approved
  experiment. Exercise loss of local state and a runner restart at a clean
  boundary. Check both current and missing witness. Preserve every failure.
* The D/J preflight here certifies only the local binaries and inputs. Repeat
  for the exact final build in an authorized environment. Verify toolchain,
  machine and quiet instrumentation against the workstation policy.
* False positives, scheduling noise, allocator and branch layout matter.
  The W3-based precision simulation is prospective. A failed precision or
  machine gate means no comparison, even when measured data look promising.
* The loss rule is deliberately conservative across transfer cells. Layout
  differences are visible as separate D and J values. Adjacent panel
  inversion removes one source of order bias but cannot guarantee stationary
  errors between batches. Report both halves without changing the rule.

## Upstream transport drill

`python3 -I qualification/upstream.py /path/to/mibz2` reads the three
files at cb1d3f1beb1ce35c269798c526f4488a40e6f488 through git show.
The local copies of the lifecycle and grid code must be identical. The
driver must satisfy a separate SHA-256 pin. Compare the
[original drill](../data/review-n26/upstream.json) with its
[draft 6 replay](../data/review-v6/upstream.json).

The existing cooperative driver represents one uniform measure grid.
The full fresh-output design has different controls for the same file,
different effective sizes and a longer binary panel. The drill projects
each panel into its own synthetic measure grid after verifying the
aggregate record. These checks deliberately have separate synthetic
registration digests. They convey neither compatibility with an
unmodified scheduler nor authority to dispatch 26 separate experiments.

In a temporary Git repository without a remote, upstream recover reads
the tarballs by tree ID with fetch disabled, after the local state has
been set aside. The 26 views cover restart indices 1 through 23. All
282 restored panel records match byte for byte, with exactly the prior
effort and next index. Upstream verify and verify_bundle accept the
624 completed panel records in both versions. N29 covered 46,656
synthetic timed positions. Draft 6 covers 35,424.
An open marker, local disagreement, changed archive and incomplete final
are refused. No build, measurement or submission hook is called. The
successor verifier additionally enforces total occupancy, progress,
preflight, outer order and a trusted current witness.

## Whole-grid persistence drill

`python3 -I qualification/drill.py` replays the current synthetic fixture
in a temporary directory. Draft 6 publishes 6,552 progress files and 24
bundles with the same create-once writer as the receipts. A new isolated
reader opens the files for each [snapshot](../data/review-v6/drill.jsonl).
The [original N30 drill](../data/review-n26/drill.jsonl) used 8,424 markers.
A spent start with no setup, opening, interrupted warmup or round, and
the last round without an archive block advancement. A complete archived
unit without its receipt also blocks. In that case reconstructing and
publishing the receipt from retained bytes recovers the clean boundary.
The reader yields next indices 1, 2, 12 and 23. Even the complete prefix
with all 24 batches needs final publication. Only then does the judge
reproduce the expected final digest.

These are file snapshots and fresh reader processes on a local filesystem.
No power loss, lock service, network or workstation was involved. The
trusted journal and payloads are separate directories under one temporary
root. This checks the protocol state transitions and leaves the external
custody, crash and watchdog tests above open.

## Statistical cross-check

The [expanded suite](../data/review-n26/statistical-tests.log) also
constructs a nonconstant 24-batch example with known intervals, after
rebuilding all dependent markers, receipts and the final witness. The
12-round wd-256 10T and 24-round binary 20T panels receive the same
batch-level effect. A log perturbation of ±0.15 alternates by round.
Within each batch this cancels. The first 12 batches have log shifts
+0.08 and −0.04 on D and J respectively. The second half reverses them.
The expected pooled log half-width is 2.068657610419 × 0.02 / √23.
Both panels reproduce the analytic points, intervals and half ratios to
ten decimal places. A separate neutral PO cell in the same example makes
the overall API verdict and PO group HOLD while the full W3 group still
advances. All 16 groups pass. Synthetic only.

## Draft 5, selected decoder

The N40 projection names dcee5fd and preserves all 26 panels. The
[19 review groups](../data/review-n38/receipt-tests.log) include these
additional challenges.

* wd-64 and mm-10x-wd have the same decoded SHA-256. A verified output
  alone cannot distinguish them. Record the input path's filename and
  compressed SHA-256, tied to the checked input set. A substitution even
  on a control with the same decoder is refused. Record both sizes and
  digests in [preflight](../data/dry-v5/inputs.json).
* Verify every warmup, including arm rotation over the 24 batches, and
  check every timed ordinal independently. The former fixed warmup order
  could leave the same arm last in every panel.
* Reconstruct the earliest possible completion through each six-process
  interval. Moving the last four markers into one second after a pause
  fails even when overall duration is plausible.
* Verify signed outside CPU from system busy and child CPU counters.
  Three high-load batches already exceed 10% of the 24 allowed units.
  The third fails even when all subsequent outside load could be zero.
* Show sealed CPU-load records, charged occupancy, cumulative warmups,
  timed calls, quiet allowance and last marker digest. A partial cursor
  exposes a lower bound on unsealed time with no permission to continue.

For draft 5, both [upstream recovery](../data/review-n38/upstream.json) and the
[whole-grid file drill](../data/review-n38/drill.jsonl) are repeated at
this registration. The closed synthetic case charges 12,480 s, 3,744
warmups and 46,656 timed child positions. These are test values. The
earlier logs remain at their own revisions. The disposition for the
workstation remains **HOLD** pending an independent review, a real
trusted adapter and explicit owner clearance.

### Crossed witnesses

Two independent local dry passes use identical executables. The first
checked both digests and output size. The second also checks compressed
size against the original input registration and rehashes the locked
input set after preflight. Both pass 156/156. The outputs agree. Six PO
control rows vary in kept chunks and recoveries. No selected decoder
row changed those fields. These local preflights ran during profiling.
No timing is used. A failed physical preflight would still end its attempt.

[Cross-check](../data/review-n38/cross-check.json) both dry files and
the two artificial chains they generated at
[the draft 5 pin](https://github.com/lmmx/upigz/commit/50c7d4e791c9fcb204207d86dd32ba6860a21401). Both chains verify separately.
Neither accepts the other chain's trusted tip or setup. This demonstrates
why the registration digest alone cannot identify the latest progress.
The two synthetic fixtures reuse a test identity to exercise this check.
Real attempt uniqueness remains the trusted writer's responsibility.

## Handoff consistency check

The [handoff](../HANDOFF.md) names the same decoder as the plan and
the [retained build](../data/chosen/build.log). The [offline audit](verify.py)
checks its source and test tree IDs, the unchanged original freeze and the
mapping between retained measurements, binaries and the plan. The
[review manifest](review_manifest.json) covers the tracked lab implementation,
documentation and data, grouped by directory. Its Git commit is the
reference for this author review. Editing the manifest along with a file
would require a new independent review of the resulting commit.

* The PO fixed-cut profiles share boundaries and token counts. Whole PO
  profiles with differing splits are excluded. The two W3 sizes and PO
  keep distinct rows. VM timing regressions and the heldout-docs result
  remain visible. The nominal output-page subtraction never substitutes
  for total faults.
* The local no-consumer drop clock and future hashed-output drop clock
  differ. A fresh preflight on the final layout is still required.
* The original spent identity, synthetic status, missing independent
  approval, disabled dispatch and outstanding physical-adapter work
  are explicit. A successful audit does not change any of them.

### Separate build of the reviewed pin

The [clean rebuild](../data/rebuild/comparison.json) uses the same source
and test trees and a fresh target directory. All 60 exact checks and
156 D/J preflights pass. Default crossings change from 2,550 to 2,546
of 19,232. Aligned crossings stay at 11. Seven local PO decoder records
and four PO D/J records change split details relative to their previous
counterparts. All candidate routes reproduce. These are extra local
checks with their own hashes. They cannot amend or replace a preflight
observation during a spent attempt.

### Source location sensitivity

[Remapping test](remap.sh) uses Rust's path-prefix option to map each
of two different source locations to the same logical root. Cold
release builds use their own target directories on the same host with
the same toolchain, crate trees and flags except for the original prefix.
Compare [first](../data/remap/one/) and [second](../data/remap/independent/)
whole files and objcopy dumps of their executable sections. All four ELF
digests differ. Only the cuts executable's .text digest matches.
[Disassembly](layout.py) finds 2,527 and 2,531 default crossings and
11 aligned crossings each. Passing a crossing threshold alone cannot
identify the executable. No observations from these binaries enter
any decoder comparison. Retain the original measured hashes.

### Holding the source path fixed

The [cold build script](cold.sh) creates two independent empty sets of
target directories, uses the unchanged checkout location and original
rustflags, builds from the locked offline cache and compares the three
release binaries and both D/J builds byte for byte by SHA-256.
[Both attempts reproduce the selected identities](../data/cold/result.json)
including crossing counts. This is a same-host reproducibility result.
For any future physical adapter record the absolute source location,
toolchain, lockfile, linker, target flags and binary digests. Retain
the final dry executable set, verify the exact copies on each batch
and fail on any mismatch. Rebuilding elsewhere requires fresh review
before spending an attempt. No change to the original freeze.


### Cost and loss-family review

[Decision review](DECISION.md) links each panel to a mechanism and
estimates the cost from the W3 prior. Artificial neutral transfers
show a high family loss rate under the draft 5 rule. Keep the plan
on HOLD while checking a joint protection against both false flags
and missed regressions. No change to either the original registration
or the draft 5 score in this review.

## Draft 6 review

**Current decision remains HOLD for physical use.** Draft 6 keeps
mibz2 lifecycle schema 2. A separate policy name, plan and digest bind
the reduced rounds and transfer decision. The [decision audit](DECISION.md)
used a fresh simulation seed with predeclared criteria. The 24 units keep
all 26 panels. Thirteen transfer panels have one six-round cycle.
The next paired unit reverses the arm order for every rotation of
those panels. Every batch balances each arm and position.

* The [two dry passes](../data/review-v6/cross-check.json) are both
  156/156. Their builds match N38. One original PO control at p04/D
  has 153 versus 151 chunks. No selected arm changed its route.
  Both synthetic chains verify separately and reject all four witness
  or setup substitutions. Registration equality does not imply
  interchangeable receipt histories.
* The [file drill](../data/review-v6/drill.jsonl) covers 6,552 durable
  markers and 12 fresh-reader snapshots. The [unmodified upstream
  reader](../data/review-v6/upstream.json) verifies all 35,424 timed
  positions across 624 panel archives and restores 282 records byte
  for byte. The simulated clocks include 12,480 seconds charged and
  are deliberately unrelated to the W3 budget projection.
* [All 23 groups](../data/review-v6/receipt-tests.log) pass. The new
  checks independently enumerate the short cycles, reject the prior
  draft's identity, compare against the df 23 one-sided Student
  critical value 3.586057212489, check the strict 1.05 upper limit,
  retain nominal warnings and distinguish API advancement from a
  drop-inclusive hold. A default-only transfer loss defeats ten
  primary gains while each primary control group remains visible.
* This is an author review. The trusted physical adapter, actual
  interruption tests, independent statistical and decoder review,
  budget decision, new signed-off pins, CI, fresh dry receipt and
  explicit workstation authorization are outstanding. Neither the
  earlier review nor a simulated result grants that authority.

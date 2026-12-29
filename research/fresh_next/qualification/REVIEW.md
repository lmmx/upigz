# Offline review of the fresh-next comparative protocol

Reviewed 2026-12-29 against the N19 and N28 receipt contracts. Disposition **HOLD
for physical use**. This is an author review backed by independent schedule
construction, known-answer tests and adversarial replay. It is not a sign-off
from another person or permission to spend a workstation attempt.

Run `python3 -I qualification/test_review.py` from research/fresh_next.
[Receipt test log](../data/review-n26/receipt-tests.log). Only artificial
exported data and the frozen plan enter this suite.

| Review question | Check and disposition |
|---|---|
| Does the successor silently reuse an old registration or omit an awkward control? | Compare a multiset of all 22 original file/thread/control tuples plus the four PO arms. D and J are layouts, never independent clocks for uncertainty. Quarter, full, PO, W5 and W3 remain separate. Registration alterations are refused. The attempt is explicitly exploratory. |
| Can an interrupted prefix drive selection? | No result on one, several, or even all 24 sealed units without final evidence. A stale trusted tip, missing bundle, gap, arm swap, altered hardware, invocation, pin or evidence hash is refused. An opening, partial trace or awaiting-publication trace enters recovery. |
| Is every batch balanced on its own? | A separate integer construction from the seed checks each of 46,656 positions. It uses neither the grid producer nor the mibz2 order functions. Both halves of each panel cycle visit every position. Paired batches invert panel order. |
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

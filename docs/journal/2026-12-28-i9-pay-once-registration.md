# Fresh pay-once on the i9-10900K, one attempt

**Frozen for review. Hold dispatch until independent clearance, exact-commit CI and dry receipt.**
The [W6 readback](2026-12-27-i9-w6-result.md) at ceadb51 closed that attempt.
Keep the repaired finder. Reuse the W3 receipt only as the existing planning anchor.
No adoption, production change or speed waiver follows from this registration.

## What will run

Run only through the shared workstation queue and machine lock, once, with
`bench-i9-pay-once` at the reviewed SHA. Expected 1h20, cap 28,800 seconds
including preparation, at most 3,600 seconds of quiet-machine wait.
Batch zero spends the attempt. Preserve every stop and bundle. No retries.

The [protocol](../../research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md),
[original plan](../../research/fresh_output_pay_once/qualification/plan_frozen.json)
and [adapter plan](../../bench/physical_pay_once/plan.json) are unchanged from
87acb042b1d733200aaa8ac80b6d76a8c465cc19. The [manifest](../../bench/i9-pay-once.frozen)
pins the measured trees and machinery. All crate paths resolve inside the checkout.
The child uses the two decoder descriptors for thread and chunk arguments.
The generic chunk field is unused. The qualified W3 and repaired W5 controls stay fixed.

All 22 cells are fresh oneshot calloc_4k. Keep 14 high-thread, three two-thread and
five multi-member comparisons, 167 batches, 4,008 rounds, 24,048 processes and
88 A/A intervals. Preserve both wd-64 quarter-chunk controls and both two-thread
controls. Follow sections 4 and 5 and the [original handoff](../../research/fresh_output_pay_once/HANDOFF_QUALIFICATION.md).
Judge API and drop-inclusive time independently. Keep per-control STOP on zero
gains and list losses even on STOP. The secondary exception requires every
same-thread Wikidata comparison. Report faults, peak memory, drop and tails separately.

## Preflight interpretation

Use the [audit](../reviews/pay-once-87acb042/REVIEW.md) and its original records.
J targets zero crossings. The existing handoff and shared runner require D positive
and J at most D/20, including boundary endings. Report both counts.
All six arms per cell must pass before sampling. Require exact lengths, SHA-256
and output hashes, the registered paths, effective chunk bytes, member counts
and zero candidate spills. The source file exceeds twice 65,536 bytes.
The 15 one-chunk results in the 80 archived probes remain failures even with
correct bytes. A front worker finishing early can still cause a preflight stop.
Do not filter, substitute or repeat it. The check covers preflight, not every
timed process. The dry rehearsal retains this cell.

## Input pins

The recipe checks compressed and decoded sizes and SHA-256 against the original
freeze before building. The output hashes complete the adapter projection.

| File | Output hash |
|---|---|
| `wd-256.json.gz` | `f31e51a9e6a1ca71` |
| `wd-64.json.gz` | `38d6689956c661e8` |
| `binary.tar.gz` | `5d7610468cd66e43` |
| `source.tar.gz` | `6260e35954c45454` |
| `heldout-docs.tar.gz` | `d3732b969155dbf7` |
| `mm-lead2b-wd64.gz` | `a2edbe4451ca3e29` |
| `mm-10x-wd.gz` | `38d6689956c661e8` |
| `mm-bgzf-64k.gz` | `99633325c3c2bba9` |

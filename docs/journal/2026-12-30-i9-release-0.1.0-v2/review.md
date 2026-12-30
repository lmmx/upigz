# Independent methods review · release scaling v2 · 30 December 2026

**PROCEED to freeze** the [new diagnostic](registration.md). A separate reviewer
examined the implementation and evidence in read-only mode before any v2 timing.
The verdict covers the method only. Coordinator admission, the exact ready tag
and Louis's physical execution are separate.

## Reproducible scope

The reviewed files are the first 13 lines of the
[final manifest](../../../bench/i9-release-0.1.0-v2.frozen).
Their manifest SHA-256 was
`ab52db746295a7a8db199b1ccbf4828fc980f38cac62988d9635e060bdbf422e`.
This note is appended as line 14. Check from the repository root at the registered head.

```sh
head -n 13 bench/i9-release-0.1.0-v2.frozen | sha256sum
sha256sum -c bench/i9-release-0.1.0-v2.frozen
```

## Findings

- The reviewer checked the v1 archive digest and sidecar and recovered the three
  paired control means, sample SDs and intervals, including the failed streaming
  interval of 0.95120833–1.05557759. V1 stays closed and excluded from every curve.
- Independent numerical integration over chi-square sample variances reproduced
  the [noncentral t calculation](budget.py). The joint lower bounds under the
  stressed model were 0.98068820, 0.98882122 and 0.99355042 at 48, 52 and 56 batches.
  Independently indexing and grouping the circular sensitivity check reproduced
  49,967 of 50,000. These model calculations support the sample budget only.
- The independently generated order has 32 warmups, 1,232 fresh-output observations,
  2,464 CLI observations and 4,480 streaming observations. Its compact JSON SHA-256 is
  `be49c91328fbbb9c0f8a3a7ac981d72afcbe8c3ee9e05769e08f15ae22542d6e`.
  Every comparison uses the same round. libdeflate appears once at one thread in
  each active matched contract and never in streaming.
- All 50 intervals on synthetic data agreed with a separate SciPy calculation
  within 2 × 10⁻¹². All contracts accepted the exact endpoints 0.95 and 1.05
  and rejected values 10⁻⁸ outside them. The wider of the pair and batch intervals
  applies even when a control's center is one. All 12 release tests passed.
- The reviewer inspected the untimed development bundle `20261230T103542Z`,
  SHA-256 `21881f68736bd4df2757c8c0519172424dae9a43afb3078a386db822b7267f3e`.
  All 32 complete outputs matched, all 14 recorded C invocations used the required
  flags and there were no timing samples. The reader rejected that dry bundle
  and the real invalid v1 receipt, even under the replacement recipe name.
  A separate untimed check at the committed head precedes admission.

## Proposed queue entry

Only after the checks and signal in [PROTOCOL §9](../../team/PROTOCOL.md#9-the-workstation-queue)
and a read-back of the remote tag on the reviewed commit may the coordinator add this row.

```text
bench-i9-release-0-1-0-v2  master  expect=30m  Published upigz 0.1.0 vs libdeflate 1.25 on wd-256, release scaling v2
```

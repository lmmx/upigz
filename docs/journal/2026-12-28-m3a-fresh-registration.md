# Corrected M3a, fresh output only • draft registration, 28 December 2026

**HOLD.** One proposed question for the i9-10900K. No approval, freeze, queue entry or signal.
Louis's permission for #34 and its 3% exception expired with that attempt. Both need new,
explicit approval. Before release require an independent C6 review of the exact proposed
head and method, a separately pinned executable recipe, clean dry run and green checks.
Only a local dry check is provided here. Any later release must preserve this design or
return for review before data.

## Decision

Would fresh output with all correctness repairs and the pass-1 scheduling hint meet a
**proposed** non-inferiority exception against the qualified M3a? This measures their
combined cost. There is no speed claim or adoption decision. The reference is unchanged
even though its known faults rule it out for adoption.

The [valid readback at edeb065b](https://github.com/lmmx/upigz/blob/edeb065b813196abce296573a4f944edbf3b7e1b/docs/journal/2026-12-28-i9-m3a-repaired-result.md)
stands, including its fresh LOSS, both chunk PASSes and streaming guard PASS. Streaming
retains the qualified choice of 256 KiB from 10 threads for one member of at least 6 MiB
compressed, 1 MiB otherwise. No streaming, chunk comparison or cross-run pooling here.

## Comparison and scope

Inputs at 3200d0b6f46ad6b4cb0a68473d3b6c4122860d3a, identified by git tree or blob

| Input | Object |
|---|---|
| Candidate, research/m3a_repaired, Repairs::default() | c948f69853b31ccef6704ab5fa18b7a4e51c9e9c |
| Qualified control, research/integration_candidate, composed R192K | 8214dcd680ab678a146ca40c05cb01e6cdfd2cc3 |
| .cargo | 1854a3f087a94d3d653b4b6e5c832e899b262079 |
| rust-toolchain.toml | 2531363066597da03db142233145f41d1ce1d143 |

Reuse the unmodified child, corpus pins, runner, statistics and guard rule from d669270d
([method](../../bench/physical_m3a/README.md), old machinery SHA-256
`6dd72e54d4580a7ba871e2f866abb959eb2affe1612332812393485123018908`).
The old recipe is spent. The new plan is emitted by
`python3 -I bench/fresh_followup/fresh.py plan`, SHA-256
`8743514ea79234034d353da0aae7f3532b63e2e118789107d17aec696359eaa0`.
Only the twelve original same-chunk fresh panels remain. Numbers are rounds per thread count.

| Input | KiB both arms | 4T | 10T | 20T | Why include it |
|---|---:|---:|---:|---:|---|
| wd-256 | 1024 | 72 | 144 | 120 | long primary, many chunks per worker at 4T |
| wd-64 | 1024 | 72 | 216 | 264 | short primary, prior 20T upper endpoint 1.0281 |
| binary | 256 | | 96 | 336 | 19 jobs, prior 20T API ratio 1.0381 with no false ends |
| heldout-docs | 1024 | | 72 | 216 | two speculative finishes, original fresh loss |
| source | 64 | | 192 | 192 | five chunks, small-call overhead |

The edit changes pass-1 issuance on docs. Even where it leaves starts and stops alone,
the new branch, code layout, worker scheduling, allocation and release can affect a fresh
process. The low-thread primary, physical-core and SMT cases exercise different ratios
of workers to available work. Smaller panels would omit either a primary or a known risk.
Correctness, small-member scaling and stored-block fallback remain separate prerequisites.
Traces and a four-CPU quota cannot price the repaired path on ten physical cores and SMT.
The previous run never measured this code. No broader grid is justified.

## Method and actions fixed before data

- One attempt, spent at the first batch. Keep all records, including failures. Use a new
  timestamped directory and bundle identity, immutable source and machinery digests, toolchain
  and build logs, machine and load records, raw samples, exactness, scores and checksums.
  Matching checksums and independent recomputation are required for a receipt. No retry.
- Clean locked release builds, pinned Rust 1.99.1, x86-64-v3, fat LTO, one codegen unit.
  Ordinary D and branch-aligned J as in #34. All CPUs available to the scheduler.
  Check both input and decoded hashes. All 72 preflights must give exact bytes by SHA-256,
  correct paths and, on candidate copies, one stretch with at least two kept chunks.
  Every timed call checks the output hash and length. CRC and ISIZE stay mandatory.
- Seed 341228. In each layout, copies of one binary run candidate, identical candidate
  and control, one fresh call per process, same calloc_4k path. Balanced six-arm cycles
  and reversals, 24 rounds per batch, 100 ms prespin, one discarded warm round per batch.
  Include both API and API plus output release. No outlier trimming. Paired log ratios
  by round, equal log weighting across layouts, exponentiated means and two-sided 95%
  Student intervals over six-round cycle means. No cell selection or averaging over files.
- INVALID takes precedence. Require the exact registered plan, complete grid, verified
  machine regime, passing layout, termination, exactness, timing and digest checks.
  Wait at most 900 s for quiet within the total budget. Mean outside load at most one CPU,
  at most 10% of batches above two CPUs. All 48 candidate/copy intervals must fit wholly in
  [0.95, 1.05]. Any miss, including BIAS, invalidates the sole decision.
- LOSS if **either** metric has any Wikidata pooled lower endpoint above 1.03, or
  any secondary's worse of pooled and D point ratios above 1.05. Otherwise PASS only
  if **every** primary pooled upper endpoint in both metrics is at most 1.03.
  Otherwise STOP. Equality at the lower boundary with an upper endpoint above it is
  inconclusive. This is a proposed one-off repair margin. Prior gains give no credit.
- Report all losses, variability, clock, heat, throttling and peak RSS. Growth above
  10% requires an explicit trade-off decision under PERFORMANCE-POLICY. PASS advances
  the research candidate to separate adoption review only. LOSS or STOP keeps adoption
  blocked and sends cell costs for owner judgment. INVALID gives no recommendation.
  Safety or correctness failure blocks every outcome.

## Cost

From #34's existing samples, [receipt.py](../../bench/fresh_followup/receipt.py) takes the
largest within-arm log SD across layouts and both metrics per panel, inflates by 1.25
with a 5% floor, and uses the physical planner with miss budget 0.02/48. At that spread,
981 of 1,000 simulations passed every A/A check, 833 with 2% batch-shared variance,
902 with 1% persistent copy variation and 508 at another 1.25× spread, each perturbation
alone. This sizes the validity check. It does not guarantee a conclusive primary result.

83 batches, 1,992 rounds, 11,952 timed processes. About 32 minutes from mean process
wall time plus prespin, warm rounds and 2.5 s per batch. Allow **60 minutes total**
including preparation and waits. Exhaustion is a stop without qualification. No extension.

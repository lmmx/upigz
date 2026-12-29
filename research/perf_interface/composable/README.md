# Composable Structural Performance Interface (`CP72`–`CP77`)

**Status:** `HOLD` | **Spent i9 archive `#39`:** `INVALID` | **Hardware calibration map:** `{}` (empty)

This directory continues directly from `research/cfar-v5-cp57` (`f39027c`) without altering any file in the reviewed hardware calibration protocol (`stable/`, `independent_i9/`, `v5/`, `evidence/`, `src/`, `bench/`, `.just/`). No workstation dispatch, physical rerun, decoder optimization, or production merge was performed; all new measurements ran exclusively on cloud VM compute.

![Three-Host Identifiability and Model Falsification](identifiability.svg)

## Core Question and Finding

Rather than fitting another speculative set of unit prices to noisy VM traces, this work tests **which performance costs are structurally identifiable without physical hardware calibration** across **26,280 observation records** (`19,464` recovered CP56–CP71 EPYC VM + spent `#39` diagnostic records, plus `6,816` new records from an independent 4-vCPU Skylake-SP Xeon VM control suite; **`0` calibration-eligible**):

1. **Executable Five-Mechanism Inventory ([`inventory.py`](inventory.py)):** Separates every trace and control into typed, validated components:
   - `InherentWork` (`mult_ops`, `steady_steps`, `stage_bytes`, `rewrite_bytes`, `unmap_bytes`, `out_of_lock_alloc_ops`)
   - `CacheFirstUse` (`first_tour_steps`, `chains_per_lane`, `colliding_peers`, `first_touch_bytes`, `backing`, `striped`)
   - `ParallelOccupancy` (`workers`, `active_lanes`, `physical_cores`, `smt_packed_fraction`, `concurrent_bw_lanes`, `claim_imbalance`)
   - `Signalling` (`policy`, `bursts`, `jobs`, `unproductive_wakes`, `cross_cpu_wake_fraction`, switches)
   - `SerializedCommit` (`policy`, `mutex_acquisitions`, `serial_commit_bytes`, `in_lock_alloc_ops`, `burst_contention_width`, `span_ns`, `held_ns`, `drain_ns`, `wait_sum_ns`)
   - `Observability` (`host_id`, `study_id`, `arm`, `clock_closure_status`, `calibration_eligible`, `throttled`, `aa_wall_mad`, `aa_cpu_mad`)
2. **Exact Algebraic Rank Audit & Orthogonal Deconfounding ([`identifiability.py`](identifiability.py), [`controls/`](controls/)):**
   - Recovered EPYC traces are algebraically rank-deficient (`panel_vm`: rank `12/16`, `nullity=4`; `epyc_combined`: rank `14/16`, `nullity=2`, `cond=inf`, plus `2` unexercised mechanisms and `|cos|=0.993` collinearity on first-use conflict).
   - Preregistered orthogonal Xeon VM controls (`S1`–`S5`, `6,240` children across `24` mirrored blocks, committed at CP74 `b5b3d0b` before collection) break every null-space vector and achieve **exact full algebraic rank `18/18` (`nullity=0`, `cond=15.804`)**.
3. **Decisive Negative Result on Speculative Linear Coefficient Fits ([`models.py`](models.py), [`interface.py`](interface.py)):**
   - Even after eliminating algebraic rank deficiency (`18/18`, `nullity=0`) and using fair zero-intercept, per-lane parallel-normalized, relative-weighted **NNLS** (`0` negative weights), cross-host transfer on matched non-page targets still collapses: **`58.9%` median / `175.8%` worst wall error** (`Xeon 18/18 -> EPYC`, `30` cells; clean-ratio trained `58.8%` / `174.2%`) and **`129.6%` median / `1,676.8%` worst wall error** (`Xeon 18/18 -> #39`, `70` cells). EPYC-trained `FairNNLS` likewise fails prospectively on unseen Xeon (`55.4%` median / `102.6%` worst wall).
   - **Conclusion:** Cross-host failure of additive price fits is physical and structural (occupancy nonlinearity, KVM IPI/futex vs memory-bandwidth crossovers, cache hierarchy geometry, kernel clock-closure regimes), not a missing-column rank problem.
4. **Validated Composable Interface ([`interface.py`](interface.py)):**
   - Exports **zero** speculative price coefficients (`calibration = {}`), enforces hard `#39 INVALID` / `HOLD` / clock-closure / stability gates, and classifies every mechanism into four identifiability tiers (`2` Tier-1 exact invariants, `4` Tier-2 portable signs, `1` Tier-3 host-local anchored mechanism, `7` Tier-4 non-identifiable mechanisms requiring target-host measurement).
   - Prospectively on unseen Xeon VM directional contrasts (`40` contrasts, frozen `models.py`), `M3_ComposableInterface` achieved **`18/18` (`100.0%`) accuracy, `0` wrong calls, and `0` calls on unresolved ties** (refusing all `22` Tier-4 contrasts, including all `7` unresolved ties and a newly discovered single-host sign flip on `broadcast - signal` wall). Retrospectively across EPYC + `#39` (`62` contrasts), it achieved **`25/25` (`100.0%`) with `0` wrong calls**.

## Quick Reproduction and Verification

All scripts require only Python 3.10+ stdlib (`python3 -I` safe) and `gcc`:

```bash
# Full end-to-end replay, frozen-protocol zero-diff check, receipt pinning,
# byte-exact SVG check, and all unit + UBSan + corruption tests:
python3 -I research/perf_interface/composable/verify.py --tests

# Fast replay without running unit/UBSan test suites:
python3 -I research/perf_interface/composable/verify.py

# Inspect full three-host synthesis JSON:
python3 -I research/perf_interface/composable/interface.py

# Inspect preregistered Xeon prospective H1-H6 evaluation:
python3 -I research/perf_interface/composable/xeon_eval.py
```

## Module and Document Map

| Path | Role |
|---|---|
| [`inventory.py`](inventory.py) | Typed 5-mechanism + observability dataclasses, 18 deterministic design features, per-lane wall normalization, hard calibration & diagnostic fit guards |
| [`recover.py`](recover.py) | Hash-pinned recovery of all 12 preserved CP56–CP71 datasets (`19,464` records, `0` calibration-eligible) |
| [`identifiability.py`](identifiability.py) | Pure-stdlib Jacobi eigensolver, raw-unit null space, pseudoinverse VIF, 4-tier identifiability classifier |
| [`models.py`](models.py) | Six competing falsifiable models (`M0`, `M1`, rejected `M2`, proposed `M3`, fair negative controls `M4_FairRidge` and `M4_FairNNLS`) |
| [`evaluate.py`](evaluate.py) | Retrospective falsification harness across recovered traces (Suites A–D) |
| [`controls/`](controls/) | Preregistered full-rank (`18/18`) Xeon VM controls (`S1`–`S5`), C11 probes (`firstuse_probe.c`, `signal_ctrl.c`, `commit_ctrl.c`), `PLAN.md`, `design.json`, sealed `xeon-vm/` receipts, UBSan/corruption tests |
| [`xeon_eval.py`](xeon_eval.py) | Prospective evaluator for preregistered hypotheses `H1`–`H6` on unseen Xeon VM controls |
| [`interface.py`](interface.py) | Public `ComposableInterface` facade (with strict closure, orthogonality, and stability guards) and three-host synthesis |
| [`chart.py`](chart.py), [`identifiability.svg`](identifiability.svg) | Deterministic pure-stdlib 4-panel SVG generator and verified output |
| [`verify.py`](verify.py), [`receipts.json`](receipts.json) | End-to-end replay verifier, frozen-tree zero-diff guard vs `f39027c`, CP74 collector git-blob check, and SHA-256 receipts |
| [`IDENTIFIABILITY.md`](IDENTIFIABILITY.md) | Algebraic rank proofs, 3-host 4-tier identifiability matrix, and Xeon `H1`–`H6` findings (including honest negatives) |
| [`ALTERNATIVES.md`](ALTERNATIVES.md) | Side-by-side comparison of all 6 competing alternatives (`M0`–`M4`) across retrospective, prospective, and full-rank cross-host suites |
| [`REVIEW.md`](REVIEW.md) | Complete record of all three independent adversarial reviews, bugs caught and fixed, and post-collection audit trail |

## Checkpoint Lineage (`research/cfar-v5-cp72`)

- **Base (`f39027c`):** CP71 handoff (`#39 INVALID`, calibration `HOLD`, frozen hardware protocol untouched).
- **CP72 (`abfa463`):** Executable structural inventories, recovery of all 12 CP56–CP71 datasets (`19,464` records), algebraic rank/null-space audit.
- **CP73 (`8b80db9`):** Six competing falsifiable models (`M0`–`M4`), fair NNLS/Ridge negative controls, retrospective harness, and Independent Review Round 1 fixes.
- **CP74 (`b5b3d0b`):** Independent Review Round 2 fixes and preregistered full-rank (`18/18`, `nullity=0`) Xeon VM controls (`S1`–`S5`, `design.json`, `PLAN.md`, `xeon_eval.py`) pushed before collection.
- **CP75 (`3be9a6a`):** One-shot sealed Xeon VM collection (`6,240` children, `6,816` records, realized rank `18/18`) and prospective `H1`–`H6` evaluation.
- **CP76 (`a567313`):** `ComposableInterface` facade, 4-panel deterministic SVG chart, hardened `verify.py` + `receipts.json`, and all Independent Review Round 3 fixes.
- **CP77 (HEAD):** Final evidence-grounded documentation (`README.md`, `IDENTIFIABILITY.md`, `ALTERNATIVES.md`, `REVIEW.md`) and full integrity verification.

# Independent Adversarial Review Log (`Rounds 1–3`)

Three independent, read-only adversarial reviews were executed across the development lifecycle—after initial recovery/modeling (CP72), before executing Xeon control collection (CP74), and after collection and interface assembly (CP75–CP76). Every blocking finding was resolved and verified by automated tests before checkpointing.

---

## Review Round 1 — Structural Inventory, Recovery & Competing Models (`CP72 -> CP73`)

**Blocking flaws caught and fixed in `8b80db9`:**
1. **Covert host proxy in `M2`:** Removed `physical_cores >= 4` heuristic proxy so `M2` compares strictly against workload/topology parameters (`workers <= physical_cores`).
2. **Physically backwards `1/base_occ` scaling in `M3`:** Removed `occ_factor = 1/base_occ` from `M3_ComposableInterface` and retained it honestly in rejected alternative `M2_OccScaledHeuristic`, exposing its degradation on EPYC `8/single/wall` (`-1.06% -> +9.48%`).
3. **Target-cell noise leakage in Suite A:** Restricted `M3`'s `ABSTAIN_NOISE` gate strictly to the `t=1` anchor's A/A MAD (`anchor_aa_floor`); zero target-cell metadata is ever read.
4. **Cross-CPU unicast wake wall falsification on `#39`:** Discovered `#39 signal/4096/4 vs 1` is `0.9426x` wall (`2/24` positive, `22/24` negative because eliminating same-CPU issuer/worker preemption outweighs cross-CPU wake latency); demoted `signalling.cross_cpu_wake_wall_direction` from Tier 2 to Tier 4.
5. **Antisymmetry & matched-work preconditions:** Made `predict_contrast_sign` strictly antisymmetric with explicit matched-work guards.
6. **Fair linear negative controls:** Replaced strawman OLS with zero-intercept, per-lane parallel-normalized, relative-weighted `M4_FairRidge` and `M4_FairNNLS` guarded by `enforce_diagnostic_fit_guard()`.
7. **Recovery & rank-audit precision:** Fixed `rotation` A/A MAD lookup and throttling metadata, tagged `48` long raw `cpu_trains` rows as `failed_short_exit`, fixed `v5_sections` `late_visits`/`late_commits` clipping and `span_ns`, added deterministic design deduplication (fixing `rotation` `98 -> 4` and `panel_vm` `224 -> 29`), extracted raw-unit null spaces, switched VIF to rotation-invariant pseudoinverse diagonals, and reported `"inf"` condition number whenever rank-deficient.

---

## Review Round 2 — Pre-Collection Controls Audit (`Before CP74 b5b3d0b`)

**Blocking flaws caught and fixed before any Xeon sample was collected:**
1. **Feature-map sync (`B1`):** Aligned `xeon_controls.py`, `test_controls.py`, `PLAN.md`, and `xeon_eval.py` to all 18 features (`colliding_peers`, `out_of_lock_alloc_ops`), proving pre-collection exact rank `18/18` (`nullity=0`, `cond=15.804`).
2. **Inverted clock nesting in `signal_ctrl.c` (`B2`):** Nested `CLOCK_THREAD_CPUTIME_ID` strictly inside `CLOCK_PROCESS_CPUTIME_ID` so `issuer_cpu <= process_cpu` holds cleanly.
3. **Per-phase A/A MAD in `S5_pages` (`B3`):** Fixed `aa_by_phase` lookup so `first`, `rewrite`, and `unmap` each carry their own distinct A/A noise floor.
4. **Single-ticket SMT & parallel lane accounting (`B4`):** Zeroed `smt_packed_fraction` on single-ticket serial queues (`S2` queue modes, `S3_signal`) and ensured single-ticket `broadcast` (`bursts == jobs`) uses `par_lanes = 1.0`.
5. **Parser hardening & UBSan coverage (`B5`):** Tightened `S1_closure`, `S2 walk`, and `S3_signal` parsers; expanded `controls/test_controls.py` to compile all 5 C binaries with `-fsanitize=undefined -fno-sanitize-recover=all` and test `>100` single-field corruptions.
6. **Non-blocking `N1`–`N4`:** Added Skylake-SP L2/L3 microarchitectural scope caveat to `PLAN.md`, aligned `xeon_eval.py` H2 classification and `t=0` invariance check, set `S3_JOBS=1800, S3_WARM=240` (divisible by `3`, `12`, and `200`), added `direct` control to `xeon_eval.py`, and expanded the pre-collection dirty-tree guard.

---

## Review Round 3 — Post-Collection & Interface Audit (`CP75 -> CP76 a567313`)

**Collection execution & post-collection audit trail (transparent disclosure):**
- An initial shell invocation hit the 10-minute single-command timeout at block `20/24`; that incomplete directory was discarded without inspecting any timing data, and the unmodified CP74 (`b5b3d0b`) schedule ran uninterrupted in `tmux` to completion (`24/24` blocks, `741.236s`, `6,240` children, `complete.json` sealing untouched `manifest.json` and `raw.jsonl`).
- Two minimal post-collection replay edits (zero changes to any C source, schedule, `PLAN.md`, `models.py`, or sealed raw data):
  1. `xeon_eval.py:314` fixed a 1-field key typo (missing `/0` in `S5_pages/huge/2/0/0/0/0/0/0/spread/A/rewrite`).
  2. `controls/xeon_controls.py:438-441` allowed `en >= 0 and lv > en` with `any(en > 0)` in `S1_closure` arm `X` solely for `5/7,200` (`0.069%`) Linux `6.18.65` immediate-entry `0 ns` worker threads (`raw.jsonl` lines `353`, `3360`, `3793`, `4251`, `6199` — all `yield` cases with exact `threads == sum(leave) - sum(entry)`), pinning `CP74_COLLECTOR_REVISION` (`b5b3d0b4...`) and `CP74_COLLECTOR_SHA256` verified directly against git commit history in `verify.py`.

**Blocking flaws caught in Round 3 and fixed in `a567313`:**
1. **Failure arithmetic & hidden THP carryover artifact (`interface.py`):** Replaced miscounted hardcoded failure text (`109` → live `99` wall / `20` CPU across `S1`–`S4`; `136` wall / `43` CPU total across `S1`–`S5`, including `5` ratio failures) and exposed the back-to-back Linux THP compaction carryover on `S5_pages/huge/first` (`292.67 ms` first child vs `42.07 ms` second child on `spread`, `B/A = 4.49x` wall / `5.02x` CPU).
2. **Mislabeled `s1_raw_4w_expected_closure_failures` (`xeon_controls.py`, `review.json`, `prospective.json`):** Restricted filter from broad case prefix to true closure suffixes (`loops coverage` or arm `E`/`X` `cpu ratio`), correcting `4 -> 0` to match Linux `6.18.65` H1 closure.
3. **Hardcoded `allocate_minus_inside` summary (`interface.py`):** Replaced hardcoded `"All 12 ... unresolved ties"` with live computation over all `24` contrasts (`12` in-lock + `12` out-of-lock, wall `[0.87x, 1.04x]`, `1` resolved negative on `n2_spread_s32768_out_alloc_over_out = 0.8691x` `7/24`, `23` ties).
4. **Confounded private-cache steady-tour guard (`interface.py`):** Round 3 proved `firstuse_probe.c` executes all 5 tours serially while other workers sleep, EPYC `20/single` (`640 KiB > 512 KiB` L2) succeeded (`+0.10%` CPU), and Xeon `n=20 t=5` ran at `65.33 ms` across blocks `0–8` before a `+57%` chronological bimodal shift at blocks `9–23` (`drift = 38.6%` CPU). Replaced the confounded footprint guard with CP62's `20%` `anchor_half_drift` stability guard validated *after* core argument checks.
5. **Cross-module Tier-4 consistency (`interface.py`):** Restored `first_use.capacity_vs_set_index_conflict` to `TIER_4` cross-host (consistent with `identifiability.py`, `models.py`, and `test_inventory.py`), recording Xeon's Skylake-SP local deconfounding in `xeon_local_identifiability`.
6. **Apples-to-apples non-page full-rank negative controls (`interface.py`, `chart.py`):** Included `#39` verified-closure `cpu` rows (`70` matched non-page cells, `112` all-family cells), reported matched non-page targets alongside all-family targets, and added the `113`-cell clean-ratio Xeon `18/18` sensitivity check (`58.8%` EPYC, `129.6%` `#39`).
7. **SVG layout & accuracy (`chart.py`, `identifiability.svg`):** Fixed docstring (`Four panels`), live header record interpolation, Card A/B footer widths (zero overflow), Panel B matched non-page comparison, Panel D `Inside/outside CPU` label separation, and added `#39 short 1.11x` to `Allocate / inside` so every Tier-4 row crosses `1.0x`.
8. **Verifier hardening (`verify.py`, `receipts.json`):** Added `identifiability.svg` to `receipts.json`, added live `git show b5b3d0b` verification of `CP74_COLLECTOR_SHA256`, complete `design.json` schema verification, and a zero-diff check against `f39027c` across all frozen protocol, evidence, `src/`, `bench/`, and `.just/` paths.
9. **Facade guards (`interface.py`, `test_interface.py`):** Refused CPU contrasts on any non-`"verified"` `clock_closure_status`, refused cross-host Tier-3 contrasts, added single-factor orthogonality checks on `compare_contrast`, and aligned two stale rounded strings in `identifiability.py` (`+10.3%`, `+167%`).

---

## Final Automated Verification Coverage

`python3 -I research/perf_interface/composable/verify.py --tests` enforces:
- Zero diff vs `f39027c` outside `research/perf_interface/composable/`
- `stable/verify.py --tests` and `stable/protocol.py` (frozen CP71 protocol & `#39 INVALID`)
- Git-blob verification of `CP74_COLLECTOR_SHA256` against `b5b3d0b` and `xeon-vm/manifest.json`
- SHA-256 receipt pinning (`receipts.json`, `7` files including `identifiability.svg`)
- Exact replays of `design.json`, `xeon-vm/review.json`, `xeon-vm/prospective.json`, `interface.py`, and byte-exact `identifiability.svg`
- All `25` unit/contract/UBSan tests (`test_inventory.py`, `test_models.py`, `test_interface.py`, `controls/test_controls.py` with UBSan compilation of all 5 C probes and `>100` corruption rejections)

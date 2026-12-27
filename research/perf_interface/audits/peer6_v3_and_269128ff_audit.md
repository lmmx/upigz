# Peer 6 Independent Audit — Cost Model v3 & Two-Layout Physical i9-10900K Readback (`269128ff`)

- **Verdict:** **`PASS WITH WARNINGS`** (`0` blockers, `4` warnings, `1` informational note)
- **Repository:** `/home/antigravity/lmmx/upigz`
- **Branch / Base Commit:** `research/cfar-perf-interface` @ `6b02c4e` (with uncommitted CP10 work)
- **Scope:** Strictly read-only verification across all CP10 artifacts, scripts, raw tarball `269128ff:i9-physical/20261227T055836Z.tar.gz`, frozen reference worktrees, and test suites. Only this audit report was written.

---

## Executive Summary

| Check | Result | Notes |
|---|---|---|
| 1. Preserved original forecasts (8 files, 0-byte diff vs `6b02c4e`) | **PASS** | `git diff --stat 6b02c4e -- <8 files>` returned empty (`0` bytes diff). |
| 2a. Unit tests (`test_price_model_v3.py`) | **PASS** | `5/5` passed in `0.003s`. |
| 2b. Zero-refit & Phase 1 → Phase 2 ordering audit | **PASS** | No parameter fitted to `269128ff` or `832366c2`; `reconcile_v3.py` loads `w3_i9_physical_269128ff_readout.json` at line 418 strictly after Phase 1 completes. See `W3`. |
| 2c. Disjoint corpus splits (`v1`/`v2`/`v3`) | **PASS** | `0` overlap in `name`, `gz_sha256`, and `raw_sha256` across `v1` (`17`), `v2` (`13`), and `v3` (`10`). |
| 3. Raw tarball `269128ff` spot-check & scorecard recomputation | **PASS** | `67,536/67,536` samples succeeded, `aa_failures={}`, `80/80` `aa_pass=True`, all `480` rows match raw `samples.jsonl` within `0.000050 ms` / `0.000050 GB/s`, `layout_j_over_d_range` matches `report.json['cells']`, and all CP4/CP9/v3 MAPEs/biases/hits reproduce exactly. See `W4`. |
| 4a. Rust projector tests (`cargo test`) | **PASS** | `13/13` passed, `0` failed, `0` ignored. |
| 4b. Lean-Rust cross-check (`lean_cost_verify.py`) | **PASS** | `34/34` rows `0-FAIL`. |
| 4c. i9 calibration tests (`test_score_i9_cal`) | **PASS** | `3/3` passed in `0.003s`. |
| 4d. Honest reporting in `validation_deltas_v3.json` | **PASS** | High residuals on `Bcm`, `stored`, `tiny`, `sub16k` and both `ERROR` rows (`master_fast_u8_t1` on multi-member) disclosed. See `W2`. |
| 5a. Five distinct boundaries kept separate | **PASS** | `streaming`, `fresh_4k_call`, `fresh_4k_drop`, `fresh_thp_call`, `fresh_thp_drop` strictly separated in all outputs. |
| 5b. W5/W6 provisional labeling | **PASS** | `0` W5/W6 cells missing `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)`. |
| 5c. Seven physical probes status | **PASS** | Marked `PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED` in `RECONCILIATION_V3.md`, `REPORT.md`, `PROTOCOL.md`, and `reconciliation_v3.json`. |
| 5d. Three disclosed faults & frozen reference trees | **PASS** | All 3 faults disclosed; all 4 reference worktrees clean at pinned commits (`7e092a6`, `ca4c8a7`, `cc8d264`, `08209bd`). |
| 5e. Protected paths (`git status -sb`) | **PASS** | Zero edits outside `research/perf_interface/` (ignoring untracked `research/w6_candidate/`). |
| 5f. AI/model/tool attribution scan | **PASS** | Zero attribution hits across all CP10 files. |

---

## Findings

### Warnings (Non-Blocking)

- **W1 (Medium) — `thp_contention_slope_per_worker = 0.0` masked by cold `t=1` THP spike (`evidence/vm_alloc_drop_probe_v3.json`):**
  In `probe_alloc_drop_v3.py`, `64m` THP `t=1` reports `touch_p50_us = 67635.61` (`16m t=1`: `32932.82`) while `64m` THP `t=2` is `5291.48` and `t=4` is `2709.49` (~25× faster at `t=4` than `t=1`). Because `thp_norm_at_cap = (2709.49 * 4) / 67635.61 ≈ 0.160`, `max(0.0, ...)` clamps `thp_contention_slope_per_worker` to `0.0`. In addition, the 4-vCPU VM cannot observe Comet Lake `t=10/20` THP contention. Note that this did **not** touch i9 data, and `thp_over_4k_munmap_ratio = 0.0711` is unaffected (derived from `drop_p50_us` medians across `t in {1,2,4,8,10,20}`). For any future probe revision, discard warmup iterations before recording `t=1` (no refit applied to v3).
- **W2 (Low) — Truncated `ERROR` notes and extreme denominator artifact (`evidence/validation_deltas_v3.json`):**
  Both `ERROR` rows (`val3-bgzf-64m` and `val3-multimember-16` on `master_fast_u8_t1`) are honestly flagged as `"status": "ERROR"` (`n_ok=88`, `n_non_ok=2`), but their `note` field is truncated at 200 characters inside the Valgrind argv list, omitting the return code / stderr reason. Separately, `mechanism_deltas` contains an unclipped near-zero-denominator outlier (`val3-stored-4` `m0_to_m3a_dlm20m`: `obs=-57.32%`, `pred=+617528.57%`, `sign_match=False`) caused by `m0` predicting `DLm_20M=4.2` vs `m3a` predicting `25940.4`.
- **W3 (Low) — `reconcile_v3.py` docstring bundles 3 new constants under "verbatim from CP4 `I9_PARAMS`":**
  All 13 constants shared with CP4 (`63f6fc5a:research/perf_interface/reconcile_w3_w5.py`) are value-identical (`ghz_1core=5.2`, `ghz_all_core=4.9`, `smt_gain=1.22`, `l2_hit_cyc=12.0`, `l3_hit_cyc=55.0`, `dram_lat_cyc=200.0`, `dram_rw_gbs=[32,35,38]`, `dram_exposed=[1.0,0.45,0.131]`, `coherence_ns=[80,40,25]`, `pf_4k_lock_ns=[600,300,100]`, `thp_ns_per_b=[0.045,0.015,0.008]`, `munmap_ns_per_b=[0.070,0.045,0.025]`, `spawn_us_per_worker=20.0`, `lock_us_per_chunk=1.5`). Three additional constants (`branch_penalty_cyc=16.0`, `l2_exposed=[0.50,0.25,0.10]`, `pf_4k_touch_ns_per_b=0.12`) are new in v3 `ARCH`; none are fitted to `269128ff` or `832366c2`. Separating those three into a labeled sub-section would improve traceability.
- **W4 (Low) — `streaming` MAPE / `cand-D` hit-count regression and `layout_j_over_d_range` sign convention:**
  As honestly disclosed in `RECONCILIATION_V3.md`, `cand-D` `streaming` MAPE rose slightly vs CP9 (`32.39% → 35.24%`, bias `-10.78% → -25.30%`) and overall `cand-D` in-band hits moved `33/80 → 24/80` (while overall `cand-D` MAPE improved `34.46% → 28.44%` and all four fresh boundaries improved strongly). Separately, `layout_j_over_d_range` (`cand: [0.99723, 1.02054]`, `ctrl: [0.99754, 1.02930]`) accurately reproduces `report.json['cells'][*]['layout'][{cand,ctrl}][0]`, which is a time-like ratio (`>1` means `J` slightly slower); naive pooled-median throughput `J/D` is `[0.97787, 1.00064]` (`cand`) and `[0.98086, 1.00530]` (`ctrl`). Either way, the layout effect is `<= ~2.9%`, well inside the `±8.5%` resolution floor.

### Informational

- **I1 (Info) — Dead conditional in `price_model_v3.py:250`:**
  `"w6_direct_1t" if False else "w5_direct_1t"` always evaluates to `"w5_direct_1t"`. No functional impact.

---

## Detailed Verification Evidence

### 1. Preserved Original Forecasts (0-Byte Diff vs `6b02c4e`)

Command:
```bash
git diff --stat 6b02c4e -- \
  research/perf_interface/evidence/frozen_primitive_prices.json \
  research/perf_interface/evidence/frozen_primitive_prices_v2.json \
  research/perf_interface/evidence/reconciliation.json \
  research/perf_interface/RECONCILIATION.md \
  research/perf_interface/evidence/w3_i9_oos_readout.json \
  research/perf_interface/evidence/w3_i9_oos_readout.tsv \
  research/perf_interface/i9_calibration/predictions_frozen.json \
  research/perf_interface/i9_calibration/predictions_frozen.tsv
```
Result: empty output (`0` bytes diff across all 8 files).

Modified tracked files vs `6b02c4e` (`git diff --name-only 6b02c4e`):
- `research/perf_interface/REPORT.md`
- `research/perf_interface/distillate/src/decoder.rs`
- `research/perf_interface/i9_calibration/PROTOCOL.md`
- `research/perf_interface/projectors/src/critpath.rs`
- `research/perf_interface/projectors/src/main.rs`

All untracked CP10 files are inside `research/perf_interface/` (aside from pre-existing untracked `research/w6_candidate/`).

### 2. Triple Zero-Leakage Guard & Zero-Refit Audit

- `python3 -m unittest research/perf_interface/test_price_model_v3.py` → `Ran 5 tests in 0.003s — OK`.
- **Code inspection:**
  - `price_model_v3.py`: fits 16 arm families using only the 5 `calibration` corpora (`['cal_wd-2', 'cg_binary-8', 'cg_source-8', 'cg_wd-16', 'source-small']`) and synthetic micro-probes. `assert_calibration_only_v3` enforces `name`, `gz_sha256`, and `raw_sha256` exclusions across `corpus_split.json`, `corpus_split_v2.json`, and `corpus_split_v3.json`. Provenance flags in `frozen_primitive_prices_v3.json`: `calibration_only=True`, `validation_v1_touched=False`, `validation_v2_touched=False`, `validation_v3_touched=False`, `refit_on_832366c2=False`, `refit_on_269128ff=False`.
  - `scripts/probe_alloc_drop_v3.py`: compiles a standalone C `mmap`/`madvise`/`munmap` micro-benchmark on the local 4-vCPU Linux VM (`vm_thp_enabled="always [madvise] never"`, `thp_actually_backed_in_vm=true`). Zero reference to `269128ff` or `832366c2` data (`refit_on_i9=False`, `refit_on_832366c2=False`, `refit_on_269128ff=False`).
  - `reconcile_v3.py`: `READOUT_269128FF_JSON` is declared as a path constant at line 50. Phase 1a (`v3_bench`, lines 356–362) and Phase 1b (`w356_cells`, lines 364–412) execute completely before `READOUT_269128FF_JSON.read_text()` is called at line 418 (Phase 2). Lines 419–495 only score frozen predictions against `readout["rows"]`.
- **Corpus split disjointness check:**
  - `Counts: v1=17 (cal=5, val=12), v2=13, v3=10`
  - `Overlap name: v3&v1=set(), v3&v2=set(), v2&v1=set()`
  - `Overlap gz_sha256: v3&v1=set(), v3&v2=set(), v2&v1=set()`
  - `Overlap raw_sha256: v3&v1=set(), v3&v2=set(), v2&v1=set()`

### 3. Direct Spot-Check of `269128ff:i9-physical/20261227T055836Z.tar.gz`

Tarball integrity & report metadata (`6,302,493` bytes, `21` members):
- `len(run/samples.jsonl)` = **`67,536`** (all `termination == "success"`), matching `readout['total_samples'] = 67536`.
- `report['aa_failures']` = **`{}`**; `report['cells']` `aa_pass` = **`80/80 True`**.
- `report['outcome']` = `"VALID: oneshot calloc_4k api PASS; oneshot calloc_4k drop_inc PASS; oneshot madv_hugepage api PASS; oneshot madv_hugepage drop_inc PASS; stream api PASS. Candidate variable in 9 of 48 cells"` (`16/80` rows in `report['cells']` have `variable=True`).
- `core_throttles = 172`, `package_c_max = 89.0`, `clock_mhz = {'p1': 4900, 'p5': 4900, 'p50': 4900, 'p95': 4900}`, `outside = {'mean_cpus': 0.17993591534633147, 'max_cpus': 1.311870233351606, 'batches_over_2': 0.0}`.
- `report['cells']` `layout.{cand,ctrl}[0]` ranges: `cand=[0.99723, 1.02054]`, `ctrl=[0.99754, 1.02930]` (exact match to `readout['layout_j_over_d_range']`).

Spot-checked cells (recomputed directly from `run/samples.jsonl` vs `evidence/w3_i9_physical_269128ff_readout.json`):

| Cell `(boundary, corpus, threads, arm)` | `n_procs` | `n_calls` | Tarball `p50_ms` / `GB/s` | Readout `p50_ms` / `GB/s` | `|Δp50_ms|` / `|ΔGB/s|` |
|---|---:|---:|---:|---:|---:|
| `('streaming', 'source', 1, 'cand-D')` | 96 | 288 | `7.6458` / `0.1862` | `7.6458` / `0.1862` | `0.000000` / `0.000038` |
| `('streaming', 'wd-256', 10, 'cand-D')` | 96 | 768 | `40.4410` / `6.6365` | `40.4410` / `6.6365` | `0.000050` / `0.000026` |
| `('fresh_4k_call', 'wd-64', 10, 'cand-D')` | 672 | 672 | `12.3665` / `5.4259` | `12.3665` / `5.4259` | `0.000050` / `0.000015` |
| `('fresh_4k_drop', 'wd-256', 20, 'cand-J')` | 144 | 144 | `50.3049` / `5.3352` | `50.3049` / `5.3352` | `0.000000` / `0.000028` |
| `('fresh_thp_drop', 'wd-64', 4, 'ctrl-D')` | 288 | 288 | `59.9976` / `1.1184` | `59.9976` / `1.1184` | `0.000000` / `0.000040` |

Exhaustive check across **all `480` readout rows**:
- Max `|p50_ms diff|` = `0.000050 ms` (rounding to 4 dp, at `('streaming', 'wd-64', 1, 'ctrl-D')`)
- Max `|gbs diff|` = `0.000050 GB/s`

Independent recomputation of CP4 / CP9 / v3 scorecard (`reconciliation_v3.json` & `RECONCILIATION_V3.md`):

| Slice | Hits | MAPE | Signed Bias | Matches Reported |
|---|---:|---:|---:|---|
| `cand-D` CP4 (v1 preserved) | `49/80` | `89.95%` | `+82.56%` | Exact |
| `cand-D` CP9 (v2 preserved) | `33/80` | `34.46%` | `-16.82%` | Exact |
| `cand-D` v3 (zero refit) | `24/80` | `28.44%` | `-13.45%` | Exact |
| `cand-J` v3 (zero refit) | `24/80` | `27.95%` | `-12.68%` | Exact |
| `ctrl-D` v3 (zero refit) | `57/80` | `30.26%` | `-20.17%` | Exact |
| `ctrl-J` v3 (zero refit) | `57/80` | `30.12%` | `-20.02%` | Exact |
| All `320` v3 cells | `162/320` | `29.19%` | `-16.58%` | Exact |

Per-boundary `cand-D` (`CP4` → `CP9` → `v3`):
- `streaming`: `4/16 (148.74%, +147.15%)` → `5/16 (32.39%, -10.78%)` → `2/16 (35.24%, -25.30%)`
- `fresh_4k_call`: `11/16 (76.86%, +60.53%)` → `6/16 (37.97%, -21.30%)` → `4/16 (26.86%, -12.72%)`
- `fresh_4k_drop`: `11/16 (72.12%, +58.47%)` → `6/16 (35.44%, -19.21%)` → `8/16 (24.92%, -11.12%)`
- `fresh_thp_call`: `11/16 (81.19%, +81.19%)` → `8/16 (31.28%, -13.88%)` → `5/16 (27.60%, -8.99%)`
- `fresh_thp_drop`: `12/16 (70.86%, +65.48%)` → `8/16 (35.23%, -18.90%)` → `5/16 (27.56%, -9.11%)`

### 4. Tests, Validators, & `validation_deltas_v3.json`

- `cargo test --manifest-path research/perf_interface/projectors/Cargo.toml` → `13 passed; 0 failed; 0 ignored` (includes `critpath::tests::v3_coord_models_aux_and_thp_munmap`).
- `python3 research/perf_interface/scripts/lean_cost_verify.py` → `34/34 rows 0-FAIL` (`thm_output_conservation 34/34`, `thm_crc_eq 34/34`, `thm_token_m3a_vs_m0 22/22`, `thm_ring_rewind_bound 25/25`, `thm_6a_direct_after_death 7/7`, `chk_6a_gated_off_fresh 5/5`, `thm_pages_4k 34/34`).
- `PYTHONPATH=research/perf_interface/i9_calibration python3 -m unittest test_score_i9_cal` → `Ran 3 tests in 0.003s — OK`.
- `validation_deltas_v3.json` (`n_jobs=90`, `n_ok=88`, `n_non_ok=2`, `refit_on_v3=False`):
  - Standard dynamic 4-bucket means match `REPORT.md`: `Ir=4.43%`, `Bcm=96.00%`, `L2m_256K=13.33%`, `DLm_20M=18.05%`.
  - Mechanism deltas sign match: `17/20`.
  - Honestly disclosed high relative residuals:
    - `stored` (`n=9`): `Ir` `19.5%`, `Bcm` `6291.8%` (max `56103.7%`, `obs=1` vs `pred=562.0`), `L2m_256K` `43.3%`, `DLm_20M` `71.5%`.
    - `tiny` (`n=9`): `Ir` `94.6%`, `Bcm` `92.2%`, `L2m_256K` `112.9%`, `DLm_20M` `148.2%`.
    - `sub16k` (`n=9`): `Ir` `265.1%`, `Bcm` `224.7%`, `L2m_256K` `77.8%`, `DLm_20M` `144.8%`.
    - `bgzf_multimember` (`n=8`): `Ir` `35.1%`, `Bcm` `87.4%`, `L2m_256K` `132.6%`, `DLm_20M` `390.7%`.
    - `dynamic_text_l9` `Bcm`: `236.5%` (max `543.3%`); `dynamic_fast_l1` `Bcm`: `93.9%`.
  - Both `ERROR` rows (`master_fast_u8_t1` on `val3-bgzf-64m` and `val3-multimember-16`) retained in `rows` and counted in `n_non_ok=2`.

### 5. Boundaries, Disclosures, Frozen Trees, & Attribution

- **5 distinct boundaries verified separate:** `['fresh_4k_call', 'fresh_4k_drop', 'fresh_thp_call', 'fresh_thp_drop', 'streaming']`; coordination models map cleanly (`streaming` → `broadcast_coord` / `targeted_w6`, all four fresh boundaries → `lockfree_fresh`).
- **Provisional status:** All W5/W6 cells in `predictions_frozen_v3.json` (`0` missing) and `reconciliation_v3.json` carry `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)`.
- **Seven physical probes:** Explicitly marked `PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`.
- **Disclosed faults:** `FAULT-1-MATCH-BEFORE-MEMBER-START` (PR `#32` `230aa59`), `FAULT-2-BGZF-HEADER-OK-OM2`, and `FAULT-3-INCOMPLETE-DYNAMIC-HUFFMAN` documented in `RECONCILIATION_V3.md`, `REPORT.md`, and `reconciliation_v3.json`.
- **Frozen reference worktrees verified clean:**
  - `/home/antigravity/wt/ref-master` @ `7e092a6` (only untracked `target-safe/`, `target-unchecked/`)
  - `/home/antigravity/wt/ref-w3` @ `ca4c8a7` (clean)
  - `/home/antigravity/wt/ref-w5-cc8d` @ `cc8d264` (clean)
  - `/home/antigravity/wt/ref-w6-08209bd` @ `08209bd` (clean)
- **AI/model/tool attribution scan:** `rg -in` across all 23 CP10 source, evidence, script, and doc files found zero attribution strings (only filesystem paths under `/home/antigravity` and the English word `cursor` in two Rust comments).

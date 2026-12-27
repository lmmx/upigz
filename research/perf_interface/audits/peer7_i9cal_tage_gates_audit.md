# Peer 7 Independent Audit — CP11 (`i9_calibration`, Genson v2.2 TAGE/ITTAGE Transfer, & Frozen Mixed Contrasts)

- **Branch / Base:** `research/cfar-perf-interface` at `e5b080f0bd99302cabe1558bb944adefc0277ef4` (uncommitted CP11 working tree)
- **Role:** Independent read-only auditor (Peer 7); only this report was written. No i9 dispatch, queue edit, tag, or code change performed.
- **Verdict:** **`PASS WITH WARNINGS`**

All core CP11 invariants passed independent verification with exact numeric reproduction and zero leakage or preservation regressions. Four non-blocking warnings were identified (most notably a cell-key mismatch between `run_i9_cal.sh` output labels and `predictions_frozen_v4_contrasts.json` cell keys, which the hardened zero-cell gate safely rejects rather than mis-scoring, plus missing `wd-256/256K` streaming cells in `run_i9_cal.sh`).

---

## Findings Summary

| ID | Severity | Area | Finding |
|---|---|---|---|
| **W1** | **MEDIUM** | `run_i9_cal.sh` / `PROTOCOL.md` / `v4` integration | Cell labels emitted by `run_i9_cal.sh` (e.g., `w3_m3a_stream_source_64k_t4`, `w6_stream_ht_wd64_1m_t4`, `w6_fresh_w3_swar_wd64_1m_t4`) do **not** match cell keys in `predictions_frozen_v4_contrasts.json` (e.g., `w3_m3a_source_64k_t4_streaming`, `w6_stream_ht_wd-64_1024k_t4_streaming`, `w6_fresh_w3_swar_wd-64_1024k_t4_fresh_4k_drop`). Invoking `score_i9_cal.py` per `PROTOCOL.md` rule 9 would safely return `INVALID` (`reason="zero_cells_scored"`). Align labels or add an explicit mapping before any physical i9 dispatch. |
| **W2** | **LOW** | `run_i9_cal.sh` coverage | `predictions_frozen_v4_contrasts.json` defines `wd-256` `256k` streaming contrasts (`w6_stream_vs_w3_m3a`, `quarter_chunk_w3_vs_w3`, `quarter_chunk_w3_vs_w6`), but `run_i9_cal.sh` only emits `wd-256` at `1m` (`w3_m3a_stream_wd256_1m_t*`, `w6_stream_ht_wd256_1m_t*`). |
| **W3** | **LOW** | `score_i9_cal.py` edge-case handling | Lines 412 and 418 evaluate `call_wall_s` arithmetic (`drop_inc_wall_s + 1e-12 < call_wall_s` and `call_wall_s + drop_wall_s`) when `call_wall_s` may be `None` (invalid `call_wall_s` in `wall_*.json`), which would raise `TypeError` instead of cleanly returning `INVALID`. Guard with `if call_wall_s is not None:`. |
| **W4** | **LOW** | `score_i9_cal.py` PMU non-positive check & G4 test | `validate_pmu_events` (line 112) enforces `value <= 0.0` only on `cycles` and `instructions` (not negative values on `branches`, `branch-misses`, `LONGEST_LAT_CACHE.REFERENCE`, or `LONGEST_LAT_CACHE.MISS`). Also, `test_score_i9_cal.py` covers `G4_boundary_monotonicity` passing but lacks a dedicated failing `obs_gbs_drop > obs_gbs_call` test case. |
| **I1** | **INFO** | `projectors/src/branch.rs` naming | Line 1 doc comment and struct name `HaswellCbp` retain upstream Genson naming, though lines 16–20 explicitly document that the `[22, 58, 186]` 186-bit PHR + 3×4-way PHT geometry is published for Skylake/Comet Lake-S and embeds zero Genson VM prices. |
| **I2** | **INFO** | VM path string | `scripts/build_contrasts_and_gates.py:46` and `scripts/calibrate_tage_i9.py:41` reference `/home/antigravity/upigz-perf-corpora` (local VM user path, not model/AI attribution). Consider making it overridable via env var for portability. |

---

## Detailed Independent Checks

### 1. Hardened `i9_calibration` (`score_i9_cal.py`, `run_i9_cal.sh`, `test_score_i9_cal.py`)

- **Zero `cycles / GHz` fallback:** Confirmed by full-file read and regex scan (`ghz|cycles\s*/`) on `research/perf_interface/i9_calibration/score_i9_cal.py`. Remaining `ghz` references are:
  - `L130–131`, `L339`: idle probe `ghz_1core` reporting.
  - `L496`, `L505`: `dram_lat_cyc = (derived.get("dram_64m_med_ns", 82.0) or 82.0) * ghz_all` (latency ns → cycles conversion inside `dram_exposed_estimate`, not wall-time derivation).
  - `L5`, `L377`, `L421`, `L427`, `L519`: comments, rejection reason string `missing_actual_wall_time_no_cycles_ghz_fallback`, and explicit `"cycles_ghz_fallback_used": False`.
- **Strict PMU validation:** `REQUIRED_PMU_EVENTS = ("cycles", "instructions", "branches", "branch-misses", "LONGEST_LAT_CACHE.REFERENCE", "LONGEST_LAT_CACHE.MISS")`. `validate_pmu_events` rejects missing events, `<not supported>`, `<not counted>`, empty/non-numeric values, non-positive `cycles`/`instructions` (see W4), `pct_running < 80.0`, and `running_ns <= 0.0`.
- **Zero-cell rejection:** Lines 485–493 return `{"status": "INVALID", "reason": "zero_cells_scored", ...}` when `len(band_checks) == 0`.
- **Fresh `drop_wall_s` & G4 monotonicity:** `_requires_drop_wall` checks `*_drop` boundary and `mode == "fresh"`, rejecting absent/negative `drop_wall_s` with `missing_drop_wall_s` and missing `wall_*.json` with `missing_wall_json_for_drop_boundary`. G4 checks `obs_gbs_drop > obs_gbs_call * 1.0001`.
- **Unit tests & syntax check:**
  - Command: `PYTHONPATH=research/perf_interface/i9_calibration python3 -m unittest -v test_score_i9_cal`
  - Result: **`Ran 6 tests in 0.011s — OK`** (including `test_synthetic_10_worker_regression_actual_wall_vs_cycles_ghz`, verifying rejection without wall timing and accurate `5.5916 GB/s` call / `4.4733 GB/s` drop with `588M` aggregate cycles).
  - Command: `bash -n research/perf_interface/i9_calibration/run_i9_cal.sh`
  - Result: **exit 0 (`bash -n PASS`)**.
- **`run_i9_cal.sh` static checks:**
  - Header explicitly states `STATUS: PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`.
  - Records `duration_time` in `EVENTS` (L87), saves stdout to `$DIR/stdout_${label}.txt` (L103), writes `$DIR/wall_${label}.json` (L106–149), runs `core-branch-probe --out "$DIR/core_branch_probe_i9.json"` (L68).
  - `Justfile`: **0 matches** for `i9_cal` / `run_i9_cal`.
  - `bench/workstation-queue.txt`: **0 matches** for `i9_cal` / `run_i9_cal`.
  - Integration caveat logged as **W1** and **W2**.

### 2. Genson v2.2 TAGE/ITTAGE Transfer (`lmmx/polars-genson@2ce636d`)

- **Zero Genson Haswell VM price/clock literals:** Scanned `projectors/src/branch.rs`, `distillate/src/branch_trace.rs`, `distillate/src/core_branch_probe.rs`, `evidence/tage_branch_calibration_i9.json`, `scripts/calibrate_tage_i9.py`, and `scripts/build_contrasts_and_gates.py` for `2.5012`, `1.7 cyc`, `2.50*`, `1.70`, `18.*`/`19.*`/`20.*`, and related patterns. **Zero** VM price/clock literals found; only comments documenting absence of Genson VM prices and the published Skylake/Comet Lake-S architectural bounds (`cond_mispredict_cyc={low:19.0, central:16.0, high:14.0}`, `ind_mispredict_cyc={low:21.0, central:18.0, high:16.0}`, `fe_uop_width_fused=4.0`, `fe_taken_branch_cyc=0.5`).
- **`branch-sim` PIE-slide modes:** Verified in `distillate/src/branch_trace.rs` (L287–313, L444–502) and `distillate/src/main.rs` (L120–141): supports optional `--pie-base <hex>` (`cli_pie_base`), `DSTL_PIE_REF <sym>:<addr>` (`dstl_pie_ref`), and automatic ELF `_start` PIE-slide detection (`auto_elf_start`).
- **`evidence/tage_branch_calibration_i9.json`:**
  - `schema`: `upigz-tage-branch-calibration-i9-v1`
  - `source_commit_genson`: `2ce636d135f2f4e8dfb42c176644155af364873b`
  - `genson_vm_prices_used`: `false`
  - `calibration_only`: `true`
  - `validation_v1_touched` / `validation_v2_touched` / `validation_v3_touched`: all `false`
  - `refit_on_832366c2`: `false`, `refit_on_269128ff`: `false`
  - `calibration_corpora`: `["source-small", "cal_wd-2"]` (exact match to corpora inside `raw_decoder_traces`)
  - `raw_decoder_traces`: **14/14** passed (`7` arm families × `2` calibration corpora), all `slide_ready=true`, `slide_source="auto_elf_start"`, `insns_in_text > 0`.
  - `archetype_verification`: **5/5** passed (`br_periodic16`, `br_prng50`, `ind_fsm16`, `ind_prng8`, `loop_periodic8`), all `slide_ready=true`, `slide_source="dstl_pie_ref"`.
- **Rust & Lean tests:**
  - Command: `cargo test --manifest-path research/perf_interface/projectors/Cargo.toml`
  - Result: **`test result: ok. 15 passed; 0 failed`** (includes `branch::tests::tage_and_ittage_match_haswell_probe_archetypes` and `branch::tests::haswell_cbp_matches_probe_archetypes`).
  - Command: `python3 research/perf_interface/scripts/lean_cost_verify.py`
  - Result: **`LEAN-RUST STRICT CROSS-CHECK: 34/34 rows 0-FAIL`** (`lean_rust_crosscheck.tsv` remained `0`-byte diff vs `e5b080f0`).

### 3. Mixed Contrasts, Frozen Gates G1–G4, & Zero-Refit `269128ff` Readback

- **Strict two-phase ordering in `scripts/build_contrasts_and_gates.py`:**
  - Phase 1 writes `predictions_frozen_v4_contrasts.json` (L453), `predictions_frozen_v4_contrasts.tsv` (L464), `rank_abstention_gates_frozen.json` (L495), and `rank_abstention_gates_frozen.md` (L513).
  - Phase 2 reads `w3_i9_physical_269128ff_readout.json` strictly afterwards at **L520**.
- **Independent recomputation vs `w3_i9_physical_269128ff_readout.json`:**

| Metric | Independent Recomp | `tage_v4_269128ff_readback.json` | Match |
|---|---:|---:|---|
| `cand-D` (80) | `33/80`, MAPE `28.35%`, bias `-13.25%` | `33/80`, MAPE `28.35%`, bias `-13.25%` | EXACT |
| `cand-J` (80) | `35/80`, MAPE `27.86%`, bias `-12.48%` | `35/80`, MAPE `27.86%`, bias `-12.48%` | EXACT |
| `ctrl-D` (80) | `59/80`, MAPE `30.19%`, bias `-20.00%` | `59/80`, MAPE `30.19%`, bias `-20.0%` | EXACT |
| `ctrl-J` (80) | `59/80`, MAPE `30.05%`, bias `-19.85%` | `59/80`, MAPE `30.05%`, bias `-19.85%` | EXACT |
| `all-320` | `186/320`, MAPE `29.11%`, bias `-16.40%` | `186/320`, MAPE `29.11%`, bias `-16.4%` | EXACT |
| Gate `G2` (`m3a` vs `m0`, 80) | `78/80 = 0.9750` (`0` abstained) | `78/80 = 0.975` (`0` abstained, `PASS`) | EXACT |

  - Verified exact 2 `G2` misses (both `t=1` streaming):
    - `m3a_vs_m0_source_64k_t1_streaming`: pred `[1.3744, 1.7635, 2.2373]`, obs ratio `0.9936` (`cand=0.1862`, `ctrl=0.1874`), pred `PREDICT_A_FASTER`, actual `PREDICT_B_FASTER`.
    - `m3a_vs_m0_binary_256k_t1_streaming`: pred `[1.4084, 1.9675, 2.7296]`, obs ratio `0.9560` (`cand=0.5755`, `ctrl=0.6020`), pred `PREDICT_A_FASTER`, actual `PREDICT_B_FASTER`.
- **Contrast coverage, boundaries, & `PROVISIONAL` labels:**
  - `predictions_frozen_v4_contrasts.json` contains **223** cells and **149** contrasts across all 8 groups, covering `source/64K`, `binary/256K`, `wd-64/1M&256K`, and `wd-256/1M&256K`.
  - All 5 distinct boundaries present: `['fresh_4k_call', 'fresh_4k_drop', 'fresh_thp_call', 'fresh_thp_drop', 'streaming']`.
  - All **54/54** unmeasured W5/W6 cells and **all** W5/W6 contrasts carry `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)` (`0` missing).

### 4. Preservation, Protected Paths, & Attribution

- **CP4/CP9 preservation vs `6b02c4e` (`0`-byte diff):**
  - `research/perf_interface/i9_calibration/predictions_frozen.json` (`16761B`, `0`-byte diff)
  - `research/perf_interface/i9_calibration/predictions_frozen.tsv` (`3742B`, `0`-byte diff)
  - `research/perf_interface/evidence/frozen_primitive_prices.json`, `frozen_primitive_prices_v2.json`, `reconciliation.json`, `validation_deltas.{json,tsv}`, `validation_deltas_v2.{json,tsv}` (all `0`-byte diff via `git diff --stat 6b02c4e`).
- **CP10 evidence preservation vs `e5b080f0` (`0`-byte diff):**
  - All **33/33** files in `research/perf_interface/evidence/` at `e5b080f0` verified byte-identical (`Total diffs in evidence/ vs e5b080f0: 0`).
  - `research/perf_interface/i9_calibration/predictions_frozen_v3.{json,tsv}` verified byte-identical (`154741B` / `41240B`).
- **Protected paths / scope:**
  - `git status --short -- ':!research/perf_interface' ':!research/w6_candidate'` returned **empty** (zero edits outside `research/perf_interface/`).
- **AI/model/tool attribution scan:**
  - Regex scan across all 21 CP11 modified/added files found **zero** attribution strings (only `/home/antigravity/upigz-perf-corpora` VM path literal in `build_contrasts_and_gates.py:46` and `calibrate_tage_i9.py:41`; see I2).

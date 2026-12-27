# Peer 5 Audit Report: V2 Validation, i9-Readout & Reconciliation (CP8 `52afe99` + CP9 Working Tree)

**Scope:** `/home/antigravity/lmmx/upigz/research/perf_interface/`  
**Audited revision:** CP8 commit `52afe99143b59e5028b9319d446c745371e8e10e` plus CP9 uncommitted working-tree updates on branch `research/cfar-perf-interface` (10 modified files, 3 untracked files; zero diffs outside `research/perf_interface/`).  
**Mode:** Read-only verification (only this report file written; no code, evidence, or git state modified).

---

## Verdict

**`PASS WITH WARNINGS`** (0 Blockers, 6 Warnings)

All five audit areas pass core integrity checks: double v1/v2 corpus isolation holds on disk across both `gz_sha256` and `raw_sha256`; measured micro-probe prices contain zero hardcoded shared primitives and zero proxy arms; `validation_v2` evaluates frozen prices without refitting; `I9_PARAMS` is value-identical to `63f6fc5a` with zero refit on `832366c2`; all 5 i9 readout boundaries and `w5_candidate` fresh-`t>=3` vs `w5_highthread` fresh-ablation roles are kept strictly distinct; `i9_calibration/` remains prepared-only and unwired; and `REPORT.md` honestly marks the interface unfinished with clean author/committer hygiene.

---

## Blockers

None.

---

## Warnings

1. **W1 — Leakage guard checks `gz_sha256` only, not `raw_sha256` (`price_model.py:112-136`, `validate_deltas_v2.py:670-675`):**  
   `assert_calibration_only()` and `validate_deltas_v2.main()` enforce name and `gz_sha256` disjointness against both `corpus_split.json` and `corpus_split_v2.json`, but do not inspect `raw_sha256`. Independent on-disk hashing confirmed **0** `raw_sha256` and **0** `gz_sha256` collisions across all 30 corpora (`5` v1-cal, `12` v1-val, `13` v2), so no actual leakage occurred. Adding `raw_sha256` to the programmatic guard would protect against re-compressed duplicates.
2. **W2 — `finder_repaired = 67.21 Ir/B` absorbs multi-chunk/worker overhead (`price_model.py:286-298`, `evidence/frozen_primitive_prices_v2.json`):**  
   The W5 repaired-finder probe computes `(18,984,925 - 12,341,185) / 98,856 = 67.2062 Ir/B` by comparing `cb=1M` (3 chunks) against `cb=4M` (1 chunk) on `w5_highthread` (`t=4`). Because `w5_highthread` fits `ir_per_spawned_worker = 606,871.9` and `ir_per_extra_chunk = 735,901.6`, roughly `3.29M Ir` of the `6.64M Ir` delta is chunk/worker overhead rather than pure scan cost, divided over only `98,856` scan bytes (making `67.21 Ir/B` an upper bound rather than an isolated scan slope). Note also that lines 295-296 subtract `none_w5_s3` (`w5_direct_1t` none), which cancels cleanly in `cb1m - cb4m`.
3. **W3 — Low degrees of freedom (`df=0..2`) and `w5_decoupled_spsc_2t` fit residual (`evidence/frozen_primitive_prices_v2.json`):**  
   The three `t=1` families (`master_fast_u8`, `w3_fast_bce_direct`, `w5_direct_1t`) fit 8 NNLS features on `n=5` calibration rows (`df=0`), and the remaining 9 families fit 8 features on `n=10` rows (`df=2`). This contributes to `w5_decoupled_spsc_2t` shrinking 5 terms (`token_cmd`, `ring_rewind`, `spawned_worker`, `extra_chunk`, `call_base`) to `0.0` (`cal_MAPE = 18.13%`), and to `val2-tiny-48k` (`+123.56%`) / `val2-sub32k-16k` (`+195.32%`) overpredictions where `w5_highthread`'s `ir_call_base = 3,526,083 Ir` fires on single-chunk inputs.
4. **W4 — `M14a`/`M14b` bypass `classify_delta()`; distillate under-counts W3 scan on `val2-multimember-large` (`validate_deltas_v2.py:606-655`):**  
   - On `val2-multimember-large`, the distillate reports only `finder_scan_bytes = 85` for W3 `m3a_lin_composed`, yielding `pred_ir = 134.5M` vs `obs_ir = 430.4M` (`-68.76%`). Consequently `M13` matches sign (`pred_d_ir = -46.3M`, `obs_d_ir = -347.5M`) while underpredicting magnitude by ~7.5x. `REPORT.md` discloses this honestly.
   - `M14a`/`M14b` hardcode `"classification": "machine-realized"` (`validate_deltas_v2.py:649`) instead of passing through `classify_delta()`. Observed `drop_ms` (`+2.538 ms`, `+3.851 ms`) and `drop_only: True` support the label physically, but routing through `classify_delta()` would keep classification uniform.
5. **W5 — `I9_PARAMS` comment stripping & 5 fallback multi-member rows (`reconcile_w3_w5.py:330-331`):**  
   Parsed Python AST evaluation confirms `I9_PARAMS` is **value-identical** to `git show 63f6fc5a:research/perf_interface/reconcile_w3_w5.py` (zero refit on `832366c2`), though the verbatim source text differs because 7 inline `#` comment lines were removed. In `evidence/reconciliation.json`, `heldout-multimember` uses native `critpath.json` (`40` exact + `4` interpolated rows, `w_eff = 1.023` at `t=10`), while `5` `heldout-multimember w5 split_direct_2t fresh t=2` rows still hit `fallback_multimember_serial` (`w_eff = 1.0`) because those keys are absent from `critpath.json`.
6. **W6 — Minor wording / rounding caveats in prose (`PROTOCOL.md:4`, `RECONCILIATION.md:61`, `REPORT.md:41`):**  
   - `i9_calibration/PROTOCOL.md:4` retains `"WHILE FROZEN W3 QUALIFICATION (PR #24, commits ce34024c / e08462a3) IS PENDING OR ACTIVE"` (conservative/safe, though lines 16-20 reflect that `832366c2` already completed).
   - `RECONCILIATION.md:61` cites `calloc_4k drop_ns_b = 0.049–0.060 ns/B` and `madv_hugepage = 0.0016–0.0019 ns/B`; these ranges describe `wd-64`/`wd-256` at `t>=4` (at `t=1`, `calloc_4k` is `0.0359–0.0374 ns/B`, `madv_hugepage` is `0.00156–0.00179 ns/B`).
   - `REPORT.md:41` notes the strongest `stored_mixed` rows (`val2-stored-6`: W3 M3a `-0.07%`, W5 HT `-2.55%`, W5 `direct_1t` `-0.64%`) alongside the bucket MAPE (`8.13%`), omitting mention of the two larger residuals inside that bucket (`val2-stored-6 w3_fast_bce_direct -34.47%`, `val2-mixed-stored-dyn-6 w5_highthread -18.13%`).

---

## Detailed Findings

### 1. Double v1/v2 Zero-Leakage & Measured Prices
- **Independent split & disk SHA-256 check (`corpus_split.json`, `corpus_split_v2.json`):**
  - `v1`: 17 corpora (`5` calibration: `cal_wd-2`, `cg_binary-8`, `cg_source-8`, `cg_wd-16`, `source-small`; `12` validation).
  - `v2`: 13 corpora (all `split == "validation_v2"`).
  - Every file on disk matched its recorded `gz_sha256` and `raw_sha256`. Overlaps for `v1_cal ∩ v2`, `v1_val ∩ v2`, and `v1_cal ∩ v1_val` are all empty (`set()`) across `gz_sha256`, `raw_sha256`, `filename`, and corpus name.
- **Frozen metadata (`evidence/frozen_primitive_prices_v2.json`):**
  - `schema == "upigz-frozen-primitive-prices-v2"`, `w5_commit == "cc8d264347bedfdbda8453a08cd823c16d9fecdf"`.
  - `calibration_only == True`, `validation_v1_touched == False`, `validation_v2_touched == False`, `hardcoded_shared_primitives == 0`.
  - `calibration_corpora` matches the exact 5 v1 calibration corpora; `validation_v1_corpora_excluded` matches all 12 v1 validation corpora; `validation_v2_corpora_excluded` matches all 13 v2 corpora.
- **Measured micro-probes verified from `raw_probes`:**
  - `stored+crc`: `(1,770,587 - 584,744) / 786,432 = 1.507877` -> `1.5079 Ir/B`.
  - `dyn_blk`: `(760,572 - 384,903) / 31 = 12,118.35` -> `12,118.4 Ir`.
  - `fix_blk`: `(1,476,866 - 249,657) / 64 = 19,175.14` -> `19,175.1 Ir` (`direct_1t.rs:270-280` inline table rebuild noted).
  - `finder_w3`: `(338,117,864 - 8,514,326) / 2,097,397 = 157.14885` -> `157.1489 Ir/B`.
  - `finder_repaired`: `(18,984,925 - 12,341,185) / 98,856 = 67.20624` -> `67.2062 Ir/B` (see W2).
- **12 dedicated arm families, zero proxy arms (`price_model.py:525-538`, `calibration_measurements` = 105 rows):**
  - `t=1` (5 rows each, `df=0`): `master_fast_u8` (`2.74%`), `w3_fast_bce_direct` (`0.46%`), `w5_direct_1t` (`0.52%`).
  - `t>=2` (10 rows each, `df=2`): `w3_m0_master` (`3.37%`), `w3_m1_lin_composed` (`1.71%`), `w3_m3a_lin_base` (`2.55%`), `w3_m3a_lin_composed` (`1.59%`), `w5_split_direct_2t` (`7.22%`), `w5_split_direct_2t_barrier` (`2.15%`), `w5_decoupled_spsc_2t` (`18.13%`), `w5_highthread` (`4.14%`), `w5_highthread_barrier` (`3.91%`).
- **Unit tests:** `python3 -m unittest test_price_model.py -v` (run from `research/perf_interface/`) passed **6/6** in `0.002s`.

### 2. Zero-Refit `validation_v2` & 14 Mechanism Deltas
- **No refit & leakage assertions (`validate_deltas_v2.py:665-675`):** Loads `evidence/frozen_primitive_prices_v2.json` read-only, asserts `calibration_only`, `validation_v1_touched == False`, `validation_v2_touched == False`, `hardcoded_shared_primitives == 0`, and checks name/`gz_sha256` disjointness against `corpus_split_v2.json` (see W1). No fitting code exists in `validate_deltas_v2.py`.
- **Same-corpus CG + wall (`eval_pair`, lines 346-430):** Every delta pair `M1..M13` runs Cachegrind and 5-round uninstrumented wall timings (`measure_wall_ms`) on identical input path `path`. `classify_delta()` (lines 129-204) checks sign alignment across `Ir` (`0.5%` tol), `D1m`, `LLdm`, `DRAM` (`d_lldm * 64`), and `wall_ms` (`8.5%` significance threshold).
- **M9a / M9b separation (lines 536-558):**
  - `M9a` compares `w3_m3a_lin_composed` vs `w5_candidate` (`fresh`, `t=4`, `val2-jsonl-16`) with `expect_equivalent=True`: `obs_d_ir = -205` (`0.0%`), `dD1m = -2`, `dLLdm = +3`, `dWall = -0.958 ms` (`-3.87%`) -> `dispatch-equivalence-verified`.
  - `M9b` separates unselected `w5_highthread` fresh ablation from `w5_candidate` fresh (retained W3): `pred_d_ir = +4,531,860.4`, `obs_d_ir = -7,087,107` (`-2.76%`), `dWall = +0.641 ms` (`+2.81%`) -> `residual-unmodeled`.
- **Honest OOS reporting (`evidence/validation_deltas_v2.{json,tsv}`):** 54 OOS rows across 4 buckets match `REPORT.md` exactly (`clean_dynamic`: `n=26`, `2.03%`; `stored_mixed`: `n=8`, `8.13%`; `multimember`: `n=4`, `20.11%`; `tiny_short_bypass`: `n=16`, `41.25%`; overall `15.89%`). `val2-multimember-large` W3 M3a (`-68.76%`), `val2-tiny-48k` (`+58.34%` W3 M3a, `+123.56%` W5 HT, `+35.33%` master, `-18.82%` W5 `direct_1t`, `-4.07%` W3 `fast_bce_direct`), `val2-sub32k-16k` (`+91.96%` W3 M3a, `+195.32%` W5 HT, `+41.18%` master, `-35.59%` W5 `direct_1t`, `-26.55%` W3 `fast_bce_direct`), and `M9b` are all reported transparently. Large archive VM wall timings (`val2-large-48m` + pinned W3 `#24`) match `REPORT.md` (`t=1` stream `1.51x–1.60x`, `t=1` fresh `1.39x–1.45x`, `t=4` stream `0.91x–0.95x`, `t=4` fresh retained-W3 `0.94x–1.03x`).

### 3. Zero Refit on `832366c2` & 5 Distinct Boundaries
- **`I9_PARAMS` check (`reconcile_w3_w5.py` vs `git show 63f6fc5a:research/perf_interface/reconcile_w3_w5.py`):** AST literal comparison returns `old_val == new_val == True` (every numeric value, key, and string identical; only 7 inline `#` comments stripped — see W5).
- **`reconciliation.json` contract (`evidence/reconciliation.json`):**
  - `schema == "upigz-w3-w5-reconciliation-v2"`, `prices_source == "evidence/frozen_primitive_prices_v2.json"`, `hardcoded_shared_primitives == 0`, `refit_on_832366c2 == False`, `fresh_vs_stream_inversions == []`, `total_cells == 1183`.
  - Multi-member barriers come natively from `critpath.json` (`heldout-multimember` `t=10`: `w_eff = 1.023`, `w_eff_source = "critpath:heldout-multimember.gz:..."`; 5 `w5 split_direct_2t fresh t=2` rows absent from `critpath.json` use `fallback_multimember_serial`, see W5).
  - Dispatch roles: all `255` `('w5', 'highthread', 'fresh')` cells are tagged `dispatch_role == "ablation"` and `actual_resolved_path == "w5/highthread"`. On `wd-64 t=10`, `waterfall_wd64_t10.unified_cfar_t10` prices `w5_cand_fresh_selected_retained_w3_t10` as `w3/m3a_lin_composed` (`dispatch_role == "selected"`, `2.746` call / `2.444` drop) and `w5_ht_fresh_ablation_t10` as `w5/highthread` (`dispatch_role == "ablation"`, `3.343` call / `2.906` drop).
- **Zero-refit `832366c2` scorer (`scripts/score_w3_i9_receipt.py`, `evidence/w3_i9_oos_readout.{json,tsv}`):**
  - Scores receipt `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` directly against CP4 frozen predictions fetched via `git show 63f6fc5a4fa930501717eac370ce07876b886837:research/perf_interface/evidence/reconciliation.json` (`refit_performed == False`).
  - All 5 boundaries are distinct across 128 total rows (80 scored `m3a_lin_composed` + 48 unscored `m0_branchless_composed` control rows):
    - `streaming`: `4/16` in-band, MAPE `155.31%`
    - `fresh_4k_call`: `13/16` in-band, MAPE `64.69%`
    - `fresh_4k_drop`: `12/16` in-band, MAPE `59.59%`
    - `fresh_thp_call`: `12/16` in-band, MAPE `68.71%`
    - `fresh_thp_drop`: `12/16` in-band, MAPE `61.7%`
    - Total: **`53/80`** in-band; `reconciliation.json["w3_i9_oos_readout_summary"]` matches `w3_i9_oos_readout.json` identically.
  - All `d1-*.perf` diagnostic rows in `RECONCILIATION.md:48-57` and `wd-256 t=4` errors (`-1.76%`, `+0.9%`, `+1.76%`, `-10.48%`) match `w3_i9_oos_readout.json`.

### 4. `i9_calibration/` Preparation Status
- **Cross-file consistency (`predictions_frozen.{json,tsv}`, `run_i9_cal.sh`, `PROTOCOL.md`):**
  - `schema == "upigz-i9-cal-frozen-predictions-v2"`, `refit_on_832366c2 == False`, `20` cells.
  - Exact 20/20 cell-label match across `predictions_frozen.json`, `predictions_frozen.tsv`, and expanded `run_i9_cal.sh` loops.
  - `w5_cand_fresh_t10` -> `dispatch_role="selected"`, `actual_resolved_path="w3/m3a_lin_composed"`, `impl="w3"`, `arm="m3a_lin_composed"`.
  - `w5_ht_fresh_ablation_t10` -> `dispatch_role="ablation"`, `actual_resolved_path="w5/highthread"`, `impl="w5"`, `arm="highthread"`.
  - `w5_cand_fresh_t1` -> `w5/direct_1t` (`selected`); `w5_cand_fresh_t2` -> `w5/split_direct_2t` (`selected`, consistent with `wd-64 gz_bytes = 10,152,896 >= 1 MiB`).
- **Preparation & isolation:** Marked `PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED` in `PROTOCOL.md`, `run_i9_cal.sh`, `RECONCILIATION.md`, and `REPORT.md`. Zero stale branch references remain in `PROTOCOL.md` (the only `research/` branch cited is `origin/research/i9-qualification-ready`, confirmed present). Zero edits to `Justfile`, `bench/workstation-queue.txt`, or `src/`; zero `i9_cal` / `perf_interface` entries in `Justfile`, `bench/workstation-queue.txt`, or `git tag -l` (only pre-existing `ready/bench-i9-race`).
- **Unit tests:** `python3 -m unittest test_score_i9_cal.py -v` (run from `research/perf_interface/i9_calibration/`) passed **3/3** in `0.004s`.

### 5. `REPORT.md` Honesty & Attribution Hygiene
- `REPORT.md` explicitly declares **`Status: NOT FINISHED.`** (line 11) and enumerates five concrete reasons why the instrument is incomplete (Section 4, lines 104-110).
- Every spot-checked number matches JSON/TSV evidence: Check/CP8 micro-probes, NNLS calibration MAPEs, OOS-v2 bucket MAPEs, `M1..M14b` table, `832366c2` `53/80` boundary counts and MAPEs, `wd-64` CP4 (`8.777`) -> physical i9 (`5.372`) -> CP9 v2 (`4.420`), `wd-64`/`wd-256` `t=10->20` stream drops (`5.372->4.492`, `6.574->6.278`), `quarter-chunks-10-stream` (`12.30->9.22 ms` = `+33.4%`, `40.65->30.87 ms` = `+31.7%`), and `wd-64` fresh tail (`26.2%` -> `5.3%` `one-a-core-10`, `3.1–5.8%` `quarter-chunks`).
- **Attribution hygiene:** Commits `63f6fc5a`, `40eb89d`, and `52afe99` are authored and committed solely by `Louis Maddox <louismmx@gmail.com>`. Regex scan across `git log --format=fuller 63f6fc5a~1..HEAD` returned 0 hits; scanning all 12 core markdown/code files returned only the benign phrase `"generated by reconcile_w3_w5.py"` in `i9_calibration/PROTOCOL.md:70`.

---

## Verified Spot-Checks

| Check | Result |
|---|---|
| `git log --format=fuller 63f6fc5a~1..HEAD` | 3 commits (`63f6fc5a`, `40eb89d`, `52afe99`), all `Louis Maddox <louismmx@gmail.com>`, 0 attribution hits |
| `git diff --stat -- ':!research/perf_interface'` | Empty (0 changes outside `research/perf_interface/`) |
| On-disk SHA-256 overlap (`gz_sha256` & `raw_sha256`, 30 corpora) | 0 collisions across `v1_cal`, `v1_val`, `v2` |
| `python3 -m unittest test_price_model.py -v` | 6/6 OK (`0.002s`) |
| `python3 -m unittest test_score_i9_cal.py -v` | 3/3 OK (`0.004s`) |
| `I9_PARAMS` AST comparison (`63f6fc5a` vs working tree) | Parsed dict equal (`True`); verbatim differs only by 7 removed comment lines |
| `reconciliation.json` invariants | `1183` cells, `0` inversions, `hardcoded_shared_primitives=0`, `refit_on_832366c2=False`, `255/255` fresh HT = `ablation` |
| `w3_i9_oos_readout.json` vs `reconciliation.json` summary | Exact match (`53/80`; `4/16`, `13/16`, `12/16`, `12/16`, `12/16`) |
| `predictions_frozen.{json,tsv}` vs `run_i9_cal.sh` | Exact 20/20 cell-label match (`upigz-i9-cal-frozen-predictions-v2`) |
| `Justfile`, `bench/workstation-queue.txt`, `git tag -l` | 0 `i9_cal` / `perf_interface` entries |

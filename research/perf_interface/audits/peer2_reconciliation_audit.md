VERDICT: PASS WITH NOTES

# Independent Peer Review 2: W3/W5 Reconciliation & i9 Calibration Protocol

## Scope

Audited read-only on branch `research/cfar-perf-interface` (`HEAD` = `8eed17b`, CP4 files untracked):

- `research/perf_interface/reconcile_w3_w5.py`
- `research/perf_interface/RECONCILIATION.md`
- `research/perf_interface/evidence/reconciliation.json` (1,080 cells)
- `research/perf_interface/i9_calibration/{PROTOCOL.md, run_i9_cal.sh, score_i9_cal.py, test_score_i9_cal.py, predictions_frozen.json, predictions_frozen.tsv}`
- Historical baselines: `/home/antigravity/wt/ref-synthesis/research/cost_model/baseline_predictions.json` (`model.py`), `/home/antigravity/wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json`, and `w5_price_model.py:42,51-53,58,704-710,757-760`
- Reference CLIs and projector sources: `src/main.rs:514-559`, `research/perf_interface/projectors/src/cache.rs:380-428`, `research/perf_interface/distillate/src/probe.rs:191-207`, `wt/ref-w3/research/integration_candidate/src/main.rs:52-73,429-444`, `wt/ref-w5/research/w5_candidate/src/main.rs:304-329`

No source code or evidence files were modified.

---

## Summary Table

| ID | Severity | Area | Finding |
|---|---|---|---|
| W1 | `WARNING` | Frozen predictions / `run_i9_cal.sh` | `master_fast_u8_t1` models `par_m0` multi-chunk `u16` (`+3.8 IR/B`, `dram_rw_bb=5.151`, `run::<u16>` IPC) instead of single-threaded `fast::Decoder::run::<u8>` |
| W2 | `WARNING` | `effective_ipc_for` / `parse_core_summary` | Inner-loop `llvm-mca` IPC is multiplied by `1.15×` for non-`direct_1t` arms, and W5 `highthread` inherits `direct_1t::body_u8` instead of `body_tokens` |
| W3 | `WARNING` | `cache_miss_rates_per_byte` / DRAM latency | All 17 corpora reuse `*_cal_wd2` traces (ignoring corpus-specific `cache.json` entries), and line 379 double-counts `load_L3miss` inside `DRAM` (`+13.3%` to `+14.3%`) |
| W4 | `WARNING` | `dag_eff_workers` fallback | Missing `critpath.json` entries (`t=6,7` and 5 corpora incl. `wd-256`) fall back to `dag_scaling_curve`, creating a non-monotonic `w_eff` bump on `wd-64 master` (`t=6,7 > t=8`) and unvalidated `wd-256 t=20` scaling |
| W5 | `WARNING` | `score_i9_cal.py` | Loads `predictions_frozen.json` cleanly but only reports `frozen_targets_count`; does not score observed cells against frozen `[low, central, high]` bands or derive `dram_exposed_upigz` |
| W6 | `WARNING` | Equation uniformity | Two hardcoded `impl_k == "master" and arm == "par_m0"` branches (`reconcile_w3_w5.py:211-212,343-344`) bypass `CostOps` to charge `u16` buffer overhead |
| N1 | `NOTE` | Waterfall verification | All historical W3 and W5 baseline numbers and the W5 fresh-vs-stream bug match archived worktrees exactly |
| N2 | `NOTE` | Invariants & labeling | Zero `fresh > stream` inversions across all 1,080 cells (all 3 bands/metrics), `0` band/drop/stream-eq violations, `100%` `PROVISIONAL` stamping, `136/136` `fresh_madv_hugepage` caveats |
| N3 | `NOTE` | `predictions_frozen.tsv` | Reports `gbs_call_{low,central,high}` and `gbs_drop_central`, omitting `gbs_drop_{low,high}` (present in JSON) |
| N4 | `NOTE` | Calibration harness & isolation | `test_score_i9_cal.py` passes (2/2), `bash -n run_i9_cal.sh` passes, 16/16 `perf_*` cell names match, W3/W5 `cg` & `distillate` CLIs match, `git diff master -- Justfile bench/ src/` is empty, not queued/dispatched/tagged |
| N5 | `NOTE` | Attribution hygiene | Clean across CP4 artifacts; only two benign non-attribution references (`PROTOCOL.md:51` branch name `claude/project-thread-ic1szz`; `reconcile_w3_w5.py` `/home/antigravity/...` paths) |

---

## Detailed Findings

### Warnings

#### W1 (`WARNING`): `master_fast_u8_t1` frozen prediction does not match `run_i9_cal.sh:89`
- **Evidence:** `reconcile_w3_w5.py:136,211-212,343-344,487`; `predictions_frozen.json:96-114`; `run_i9_cal.sh:89`; `src/main.rs:525-542`.
- `run_i9_cal.sh:89` runs `upigz zcat "$WD64" 1 1024`. In `src/main.rs:525-542`, `threads == 1` bypasses `par::stream` and invokes `fast::Decoder::run::<u8>` directly (no chunk speculation, no `u16` symbol buffers).
- However, `reconcile_w3_w5.py:487` constructs the frozen cell `master_fast_u8_t1` from `("wd-64", "master", "par_m0", "stream", "streaming_reused", 1)`, reusing `CostOps` recorded at `t=4` (`n_chunks = 10`). Because `ops["chunks"] > 1` and `n_chunks > 1`, lines `211-212` add `+3.8 IR/B` (`ir_per_b_prior = 9.582`) and lines `343-344` force `tok_b_per_b = 2.0` (`dram_rw_bb = 5.151`).
- In addition, `parse_core_summary` selects `<upigz::fast::Decoder>::run::<u16>` (`eff_ipc = 1.590`) rather than `<upigz::fast::Decoder>::run::<u8>` (`eff_ipc = 1.448` in `core.json`).
- **Recommendation:** Record `master` `t=1` with single-chunk `u8` CostOps (or gate lines `211` and `343` on `t > 1`) and use `run::<u8>` IPC for `master_fast_u8_t1` before freezing the final pre-data prediction.

#### W2 (`WARNING`): `effective_ipc_for` inflates inner-loop `llvm-mca` IPC by `1.15×` and mis-assigns W5's loop
- **Evidence:** `reconcile_w3_w5.py:116,216-229`; `evidence/projections/core.json`.
- `parse_core_summary` selects the row with the largest `insns_per_iter`. For `w5`, that picks `<upigz_w5_candidate::lowthread::direct_1t::DirectDecoder>::body_u8::<false>` (`84.3` insns, `eff_ipc = 2.488` Skylake) and applies it to `highthread` and `split_direct_2t`, rather than selecting `highthread::tokens::TokenDecoder::body_tokens` (`49–50` insns, `3.997` MCA IPC).
- `effective_ipc_for` (`lines 226-228`) then scales `ipc_raw * 0.85` for `direct_1t` (`2.115`) and `ipc_raw * 1.15` for all other arms (`2.861` for W5 `highthread`/`split_direct_2t`, `2.604` for W3, `1.829` for `master`), contradicting its own comment that real whole-function IPC is lower than tight inner-loop `llvm-mca` throughput.
- **Recommendation:** Map each arm to its actual hottest loop in `core.json` and document the empirical/structural basis for any `0.85×` vs `1.15×` multiplier (or apply one uniform factor across all arms).

#### W3 (`WARNING`): `cache_miss_rates_per_byte` reuses `cal_wd2` across all corpora and double-counts `load_L3miss` in `DRAM`
- **Evidence:** `reconcile_w3_w5.py:231-270,377-380`; `projectors/src/cache.rs:380-428`; `evidence/projections/cache.json`.
- All 17 corpora (including `wd-64`, `wd-256`, `w3_binary`, `w3_source`, `heldout-stored`, `heldout-multimember`) read `*_cal_wd2` (`raw = 1,958,817.0`), even though `cache.json` already contains corpus-specific runs (`w3_m3a_comp_stream_bin8`, `w3_m3a_comp_stream_src_small`, `w5_direct_1t_stream_src_small`, `w5_ht_stream_bin8`, `w5_ht_fresh_bin8`, `w5_ht_stream_multimember`, `w5_ht_stream_stored`).
- Line `379` computes `(cm["l3_miss_per_b"] + cm["dram_lines_per_b"]) * I9_PARAMS["dram_lat_cyc"] * dram_exp`. In `cache.rs:380-428`, `DRAM` counts all level-4 accesses (loads and stores), which already includes `load_L3miss`. On `w5_ht_fresh_t4_cb128k_cal_wd2` (`load_L3miss = 5,635`, `DRAM = 42,524`), this double-counts load L3 misses by `+13.3%` (and on `master_par_m0_fresh_t4_cb128k_cal_wd2`, `8,714 / 61,002`, `+14.3%`).
- Line `377` also hardcodes `* 0.35` on `l1_miss_per_b * l2_hit_cyc` outside `I9_PARAMS` (shared identically across all models, so no cross-model bias, but opaque).
- **Recommendation:** Use `max(l3_miss_per_b, dram_lines_per_b)` (or split read misses from writebacks explicitly) and document the `cal_wd2` proxy where corpus-specific traces exist.

#### W4 (`WARNING`): `dag_scaling_curve` fallback causes non-monotonic `w_eff(t)` at `t=6,7` and drives `wd-256` scaling
- **Evidence:** `reconcile_w3_w5.py:273-309`; `evidence/reconciliation.json`.
- Breakdown of `w_eff_source` across 1,080 cells: `single_chunk_or_1t = 526`, `dag_scaling_curve = 285`, `critpath = 225`, `multimember_sequential_barrier_override = 44`.
- Missing `critpath.json` entries affect 5 entire multi-chunk corpora (`cg_heldout-docs-8`, `cg_heldout-elf-l9-8`, `cg_heldout-logs-l1-8`, `heldout-wd-tail`, `wd-256`) plus `t ∈ {6, 7}` on `cg_binary-8`, `cg_source-8`, `cg_wd-16`, `w3_binary`, and `wd-64`.
- On `wd-64` `master par_m0 stream`, this creates a non-monotonic jump across thread counts: `t=4: 2.439 (critpath) -> t=6: 3.871 (fallback) -> t=7: 4.516 (fallback) -> t=8: 3.504 (critpath) -> t=10: 4.213 (critpath)`.
- On `wd-256` (`n_chunks = 39`), `t=10` uses fallback `w_eff = 8.764` (`15.41 GB/s`) and `t=20` uses fallback `w_eff = 10.692` (`18.48 GB/s`, `+20%` SMT gain) without a `critpath.json` run.
- Separately, in `critpath.json` on `wd-64`, `w3 m3a_lin_composed` has slightly higher `w_eff` in `fresh` than `stream` (`t=4`: `3.716` vs `3.556`; `t=10`: `6.016` vs `5.801`; bounded-pool stall in streaming). Compute-only monotonicity still holds (`5.696 <= 9.604` at `t=10`).
- **Recommendation:** Either emit `t=6,7` (and `wd-256`) into `critpath.json` or interpolate between adjacent `critpath` points instead of jumping to the generic analytic curve at `t=6,7`.

#### W5 (`WARNING`): `score_i9_cal.py` does not evaluate observations against `predictions_frozen.json` bands
- **Evidence:** `research/perf_interface/i9_calibration/score_i9_cal.py:59-126`.
- `score_bundle()` loads `predictions_frozen.json` cleanly (verified against the real frozen file: `frozen_targets_count: 16`) and computes `derived_parameters`, `perf_summaries`, and `alignment_checks` (`±8.5%` `jcc32/default` flag). However, it never compares measured throughput/cycles against the frozen `[gbs_call_low, gbs_call_high]` intervals or computes `dram_exposed_upigz` from the `t ∈ {1, 6, 7, 10}` sweep.
- **Recommendation:** Before dispatching the i9 run, extend `score_i9_cal.py` (and `test_score_i9_cal.py`) to compute per-cell band coverage and extract `dram_exposed_upigz` deterministically.

#### W6 (`WARNING`): Two hardcoded `master / par_m0` branches inside unified cost equations
- **Evidence:** `reconcile_w3_w5.py:210-212,343-344`.
- W3 and W5 share strictly identical boundary equations with zero per-model fudge constants. Only `master / par_m0` has two special-case branches (`+3.8 IR/B` and `tok_b_per_b = 2.0` when `chunks > 1`) to represent `u16` speculative buffer traffic omitted from `CostOps`.
- **Recommendation:** Record `u16` buffer writes/bytes directly in `CostOps` (and gate on active multi-chunk execution `t > 1`) so all three implementations execute branch-free unified equations.

---

### Notes

#### N1 (`NOTE`): Waterfall matches historical baselines exactly
- `wt/ref-synthesis/research/cost_model/baseline_predictions.json` (`wd-64` = `wikidata_6`, `t=10`): `M3_tokens = 10.975 GB/s`, `M3a_lin_w3_composed = 13.111 GB/s` (stream) / `10.393 GB/s` (fresh 4K call-only). `model.py:93` confirms `eff_cores(10) = 10 / (1 + 0.015 * 9) ≈ 8.81`.
- `wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json` (`wd-64`, `t=10`): stream `proj_gbs = 5.66`, `ir_per_b = 13.21`, `coh_cyc_per_b = 0.648`, `dram_rw_bb = 1.566`; fresh `compute_only_gbs = 8.08` (`+42.76%`, rounded to `+42.8%`).
- `wt/ref-w5-pricing/research/w5_pricing/w5_price_model.py:42,51-53,58,704-710,757-760` confirms that fresh mode omitted `d1mr_b * 10`, `dlmr_b * 180`, `dlmw_b * 90`, `coh_lines_per_b * 196`, and `spawn_cyc_b` while streaming charged all five at 100% exposure; `munmap_ns_per_byte` was `0.035 ns/B`.

#### N2 (`NOTE`): Monotonicity, uncertainty bands, `PROVISIONAL` stamps, and THP caveat verified
- Across all `1,080` cells in `evidence/reconciliation.json`:
  - `fresh > stream` inversions (all 3 bands `low/central/high`): `0` for `gbs_compute_only`, `0` for `gbs_call`, `0` for `gbs_drop`. (Note: 85 `w5 highthread fresh t=1` cells have no same-arm `stream` pair because `stream t=1` uses `direct_1t`; comparing against `w5 direct_1t stream t=1` also yields `0` inversions.)
  - `low <= central <= high` violations: `0`.
  - `gbs_drop > gbs_call` violations: `0`.
  - `stream` `call == drop == compute_only` violations: `0`.
  - Missing exact string `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`: `0/1,080` in `reconciliation.json`, `0/16` in `predictions_frozen.json`, `0/16` in `predictions_frozen.tsv`, and prominent header/section stamps in `RECONCILIATION.md`.
  - `fresh_madv_hugepage` bimodal compaction caveat: present on `136/136` THP cells in `reconciliation.json` (`0` missing, `0` leaked to non-THP cells) and documented in `RECONCILIATION.md:22,61`.

#### N3 (`NOTE`): `predictions_frozen.tsv` omits `gbs_drop_{low,high}`
- `predictions_frozen.tsv` includes `gbs_call_low`, `gbs_call_central`, `gbs_call_high`, and `gbs_drop_central`, omitting `gbs_drop_low` and `gbs_drop_high` (both are present in `predictions_frozen.json`).

#### N4 (`NOTE`): Calibration protocol verification & repo isolation
- `python3 research/perf_interface/i9_calibration/test_score_i9_cal.py`: `Ran 2 tests in 0.001s — OK`.
- `bash -n research/perf_interface/i9_calibration/run_i9_cal.sh`: passed (exit 0).
- All 16 expanded `perf_*` cell names in `run_i9_cal.sh` match `predictions_frozen.json` 1:1 (`in_sh_not_frozen = ∅`, `in_frozen_not_sh = ∅`).
- `cg <mode> <arm> <path> <chunk_bytes> <threads>` matches both `upigz_integration_candidate` (`m3a_lin_composed`) and `upigz_w5_candidate` (`w5_candidate`), and `distillate` `probe`/`load` output lines match `parse_probe_tsv`.
- Minor comparability note: `master zcat` writes decoded bytes to stdout (`/dev/null`) via `write_all` (`src/main.rs:540`), whereas W3/W5 `cg stream` use `CountingSink(0)`.
- `git diff master -- Justfile bench/ src/` is empty. Neither `Justfile` nor `bench/workstation-queue.txt` references `i9_cal`/`calibration`, and only tag `ready/bench-i9-race` exists. Protocol is not queued, dispatched, or tagged.

#### N5 (`NOTE`): Attribution hygiene
- Scanned all 9 CP4 files for AI/model/tool attribution strings. Zero attribution strings appear in `RECONCILIATION.md`, `reconciliation.json`, `run_i9_cal.sh`, `score_i9_cal.py`, `test_score_i9_cal.py`, `predictions_frozen.json`, or `predictions_frozen.tsv`.
- Only two benign non-attribution matches exist: `PROTOCOL.md:51` names the existing PR `#24` git branch `claude/project-thread-ic1szz`, and `reconcile_w3_w5.py:8-9,38,40-41` reference the VM user path `/home/antigravity/...`.

---

## Resolution of Findings (Pre-CP4 Commit)

1. **W1 (`master_fast_u8_t1`):** Resolved. Added `("master", "fast_u8", "stream", 1)` to `extract_cost_ops_all()`, projected `fast_u8` at `t=1` (using `run::<u8>` IPC `1.448`), and mapped `master_fast_u8_t1` in `predictions_frozen.{json,tsv}` directly (`ir/b=3.564`, `gbs_call_central=1.721`).
2. **W2 (`effective_ipc_for` & loop selection):** Resolved. Removed both `0.85×` and `1.15×` multipliers; `parse_core_summary()` now records `fast_u8_ipc` (`run::<u8>`), `highthread_ipc` (`TokenDecoder::body_tokens`), and `effective_ipc` directly from `core.json`, clamped uniformly to `[1.2, 3.5]`.
3. **W3 (`cache.json` reuse & `load_L3miss` double-count):** Resolved. `cache_miss_rates_per_byte()` now selects corpus-specific `cache.json` entries when available (`source-small`, `cg_binary-8`, `heldout-stored`, `heldout-multimember`) and falls back to `cal_wd2` elsewhere; DRAM latency now charges `cm["dram_lines_per_b"] * dram_lat_cyc` only (zero double-counting).
4. **W4 (`dag_eff_workers` non-monotonicity):** Resolved. Added monotonic linear interpolation (`critpath_interp`) between neighboring simulated thread counts (`t=4,8` for `t=6,7`) on corpora present in `critpath.json`. Verified `mono=True` across `wd-64` for `master/par_m0`, `w3/m3a_lin_composed`, and `w5/highthread`.
5. **W5 (`score_i9_cal.py` band scoring & `dram_exposed`):** Resolved. Added `band_checks` against `predictions_frozen.json` `[gbs_call_low, gbs_call_high]` and `ipc_prior_skylake`, plus `dram_exposed_estimate` from `t=6` vs `t=7`. Added `test_score_against_frozen_predictions` (`3/3` tests pass).
6. **W6 (hardcoded `master/par_m0` branches):** Resolved. Removed both `if impl_k == "master" and arm == "par_m0"` branches; full-`u16` auxiliary buffer traffic is now derived uniformly from `CostOps` (`max(0, handoff_bytes - win_composes * 32768 - tok_bytes)`).
7. **N3 (`predictions_frozen.tsv` drop bounds):** Resolved. Added `gbs_drop_low` and `gbs_drop_high` columns to `predictions_frozen.tsv`.


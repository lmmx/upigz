# CFAR-Style Performance Interface for `upigz`

> **[CFAR v5 results](V5_REPORT.md)** on `research/cfar-v5-cp11` supersede
> the status below for this branch. CP11 W1 is fixed. The offline grid
> is complete. The frozen model missed the 15% wall target and rarely
> called close comparisons. [Replay the evidence](v5/README.md#checking-the-published-results).
> No i9 job was submitted or queued.

## Earlier checkpoints

**Branch:** `research/cfar-perf-interface`  
**Author:** Louis Maddox `<louismmx@gmail.com>`  
**Checkpoints:** CP6 `63f6fc5a` → CP7 `40eb89d` → CP8 `52afe99` → CP9 *(this update)*  
**Reference implementations (detached read-only worktrees):**
1. Shipped `master`: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` (`safe` + `unchecked`)
2. Frozen W3 integration candidate: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (PR `#24` / frozen commits `ce34024c` & `e08462a3`)
3. Corrected W5 closure candidate: **`cc8d264347bedfdbda8453a08cd823c16d9fecdf`** (reconciled with CP5 evidence `9252e8d9aafaa0d454b8b4419cf27d3d94afbac5` and closed pricing `822fc91766e66408f4959dd5a6682fd225f07831`; historical CP2/CP3b `96a08150` retained read-only)

> **Status: NOT FINISHED.** Physical i9-10900K calibration of W5 `cc8d2643`, isolated per-decode `perf` counters, and the 7 micro-probes remain unmeasured (`i9_calibration/` is **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**). The overnight W3 physical i9-10900K receipt (`832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba`) is attached strictly as a **separately labelled out-of-sample readout against CP4 frozen predictions (`63f6fc5a`) — NO REFIT**.  
> **Isolation:** Zero production merges, zero PR/CI triggers, zero changes to `Justfile`, `bench/workstation-queue.txt`, `src/` on `master`, PR `#24`, `ready/*`, `origin/bench-data`, `origin/research/w5-bench-data`, or `evidence`.

---

## 1. CP7 (`40eb89d`) — Distillate Fidelity, Native Multi-Member Barriers & Strict Lean Cross-Check

- **Check A (`projectors cache` vs Cachegrind 3.22, 7/7 PASS, `DISTORTION_REPORT.md`):** `Ir` `+0.007% to +0.036%`, `D1m` `−0.143% to +0.087%`, `LL256K` `−2.681% to −0.045%`, `LL20M` **`+0.006% to +0.064%`**.
- **Check B (Semantic `dstl 1` vs Isolated Lackey, `truncated=False`, exact `chunk_bytes`, 7/7):**
  - Pooled footprint residuals dropped from **15–50%** (CP2) to **`−2.85% to +7.14%`** (CP7): `master_fast_u8_src_small` `+5.90%` (was `−47.38%`), `w3_m3a_stream_t1_src_small` `+7.14%` (was `−49.28%`), `w3_fast_bce_direct_stream_src_small` `−1.88%`, `w5_direct_1t_stream_src_small` `−2.85%`, `w5_direct_1t_stream_cal_wd2` `−2.63%`, `w3_m3a_stream_t1_cal_wd2` `+5.82%` (was `−32.51%`), `w5_ht_stream_t1_cal_wd2` `−1.64%`.
  - Remaining structural gap: compiled Lackey logs `2.54×–8.26×` more line accesses than semantic `dstl 1` (stack spills, loop counters, bounds checks), and W3 M3a `load_L3miss` is ~38% below Lackey while W5 HT matches within `+2.0%`.
- **Check C (`w5=cc8d2643`, 8/8 CG + 6/6 wall):** `UPIGZ_EVENTS=1` adds `≤0.64% Ir` (`≤0.0012% Ir` on W5 streaming), `≤0.14% D1m`, `≤0.52% LLdm`, and `0.9946×–1.0325×` wall overhead.
- **Exact `cc8d2643` dispatch & geometry:** `select_w5_path()` retains W3 `m3a_lin_composed` for fresh `t>=3` (`dispatch_role=selected`); `w5_highthread` fresh is explicitly `ablation`. W5 HT `RewindSize::R192K` uses 384 KiB (`ring_stride=163,518`), while W3 M3a & W5 lowthread use 192 KiB (`ring_stride=65,214`, `LIN_OUT_MARGIN=322`).
- **Native multi-member barriers (`projectors/src/critpath.rs`, 12/12 tests):** Added 12th `dag 1` column `member_id`, member-scoped `FinderMode::Barrier`, and sequential `CrcCommit` barrier. `heldout-multimember.gz` achieves `max_w_eff=1.0288` (0 configs > 1.05); `heldout-stored.gz` separates W3 (`n_chunks=1`, `w_eff=1.0`) from W5 (`n_chunks=5`, `w_eff=3.3964`). Zero `truncated: true` entries across all 8 projector JSONs.
- **Strict Lean–Rust cross-check (`scripts/lean_cost_verify.py`, `evidence/lean_rust_crosscheck.tsv`):** **34/34 rows, 0 FAIL**, strict `PASS`/`FAIL`/`N/A`, zero vacuous fallbacks, `chunk_bytes` column, zero rewind slack (`thm_output_conservation` 34/34, `thm_crc_eq` 34/34, `thm_token_m3a_vs_m0` 22/22, `thm_ring_rewind_bound` 25/25, `thm_6a_direct_after_death` 7/7, `chk_6a_gated_off_fresh` 5/5, `thm_pages_4k` 34/34). Peer 4 warnings W1 (mutation-sensitive 6A suffix counters) and W2 (`ring_stride=65214`) were resolved before pushing `40eb89d`.

---

## 2. CP8 (`52afe99`) — Measured Primitive Prices v2 & Unseen `validation_v2`

### A. Zero Hardcoded Shared Primitives (`price_model.py`, `evidence/frozen_primitive_prices_v2.json`)
- **Double zero-leakage guard (`test_price_model.py`, 6/6 OK):** `calibration_only=true`, `validation_v1_touched=false`, `validation_v2_touched=false`, `hardcoded_shared_primitives=0` (name + SHA-256 checks against BOTH `corpus_split.json` and `corpus_split_v2.json`).
- **Isolated Cachegrind micro-probes (same-arm `cb=1M vs cb=4M` at `t=4` for finders):**
  - `stored+crc`: **`1.508 Ir/B`** | `dyn_blk`: **`12,118 Ir`** | `fix_blk`: **`19,175 Ir`** (`direct_1t.rs:270-280` rebuilds full inline tables)
  - `finder_w3`: **`157.15 Ir/B`** | `finder_repaired`: **`67.21 Ir/B`** (plus W5 scans ~21× fewer bytes on stored streams)
- **Column-normalized NNLS + `match_bytes` across all 12 dedicated arm families (zero proxy arms):** Calibration MAPE is **`0.46%–7.22%`** across all 11 core/selected/control families (`w3_fast_bce_direct` `0.46%`, `w5_direct_1t` `0.52%`, `w3_m3a_lin_composed` `1.59%`, `w3_m1_lin_composed` `1.71%`, `w5_split_direct_2t_barrier` `2.15%`, `w3_m3a_lin_base` `2.55%`, `master_fast_u8` `2.74%`, `w3_m0_master` `3.37%`, `w5_highthread_barrier` `3.91%`, `w5_highthread` `4.14%`, `w5_split_direct_2t` `7.22%`). Unselected ablation `w5_decoupled_spsc_2t` is `18.13%`.

### B. Zero-Refit Out-of-Sample Validation on 13 Fresh `validation_v2` Corpora (`evidence/validation_deltas_v2.{json,tsv}`)
- **OOS-v2 MAPE by bucket:**
  - `clean_dynamic` (6 corpora): **`2.03%`**
  - `stored_mixed` (`val2-stored-6`, `val2-mixed-stored-dyn-6`): **`8.13%`** (`val2-stored-6`: W3 M3a `−0.07%`, W5 HT `−2.55%`, W5 `direct_1t` `−0.64%`)
  - `multimember` (`val2-multimember-large`, 10 members): **`20.11%`** (W5 HT `+6.28%`, W5 `direct_1t` `+4.32%`, W3 `fast_bce_direct` `+1.06%`; W3 M3a `−68.76%` exposes W3's unmodeled stored-member scan inside a multi-member concat)
  - `tiny_short_bypass`: **`41.25%`** (`val2-short-bypass-1500k` confirms `w5_candidate t=4` `30,621,109 Ir` == `w5_direct_1t` `30,621,108 Ir`; `val2-tiny-48k` & `val2-sub32k-16k` overpredict `+58%..+195%` because `ir_call_base` was fitted on 1–16 MiB corpora)
  - `all_rows` overall: **`15.89%`**
- **Uninstrumented VM wall timings (`ref-w5-cc8d` vs `ref-w3`, `val2-large-48m` + pinned W3 `#24`):**
  - `t=1` stream: W5 wins **`1.51×–1.60×`**; `t=1` fresh: W5 wins **`1.39×–1.45×`**.
  - `t=4` stream: W5 trails W3 slightly (**`0.91×–0.95×`**); `t=4` fresh (`selected-retained-w3`): parity (**`0.94×–1.03×`**).

### C. 14 Multi-Axis Mechanism Deltas (`validation_deltas_v2.tsv`, same-corpus CG + wall)

| ID | Mechanism (`A → B`) | Corpus | Pred `ΔIr` | Obs `ΔIr` | `ΔD1m` | `ΔLLdm` | `ΔWall` (ms) | Classification |
|---|---|---|---:|---:|---:|---:|---:|---|
| `M1` | `M0 u16 → M3a tokens` (`t=4`) | `val2-jsonl-16` | −82.3M | −122.7M | −618K | −1,693,570 | −22.26 | `algorithmic-realized` |
| `M2` | `M1 re-decode → M3a tokens` (`t=4`) | `val2-jsonl-16` | −66.7M | −52.1M | −269K | +1,835 | −5.96 | `algorithmic-realized` |
| `M3` | `M3a base → M3a composed` (`t=4`) | `val2-jsonl-16` | −91.9M | −79.6M | −156K | +473 | +1.23 | `algorithmic-absorbed-by-microarch` |
| `M4` | `W3 m3a t=1 → W3 fast_bce_direct` | `val2-docs-12` | −94.8M | −100.7M | −1,260K | −41,337 | −6.33 | `algorithmic-realized` |
| `M5` | `W3 fast_bce_direct → W5 direct_1t` | `val2-docs-12` | −21.0M | −21.5M | −106K | −203,297 | −8.62 | `algorithmic-realized` |
| `M6` | `W5 direct_1t stream → fresh` | `val2-jsonl-16` | 0 | −5.9M | −115K | +259,156 | +6.81 | `machine-realized` |
| `M7` | `W3 m3a t=2 → W5 split_direct_2t` | `val2-pylib-10` | −101.5M | −101.1M | −1,116K | −213,441 | −4.88 | `algorithmic-realized` |
| `M8` | `W5 ht stream(6A ON) → fresh(6A OFF)` | `val2-bin-elf-10` | +183.0M | +133.8M | +1,127K | +1,026,892 | +16.62 | `algorithmic-realized` |
| `M9a` | `W3 m3a fresh t=4 → w5_cand fresh t=4` | `val2-jsonl-16` | 0 | −205 | −2 | +3 | −0.96 | `dispatch-equivalence-verified` |
| `M9b` | `w5_cand fresh(W3) → w5_ht fresh(abl)` | `val2-jsonl-16` | +4.5M | −7.1M | −362K | +6,443 | +0.64 | `residual-unmodeled` |
| `M10` | `W5 split_2t → decoupled_spsc_2t` | `val2-jsonl-16` | +49.5M | +88.1M | +196K | +1,724 | −1.56 | `algorithmic-absorbed-by-microarch` |
| `M11` | `master fast_u8 safe → unchecked` | `val2-jsonl-16` | 0 | −43.2M | −435 | −25 | −2.21 | `algorithmic-absorbed-by-microarch` |
| `M12` | `W3 → W5 repaired_finder` (`t=4`) | `val2-stored-6` | −799.8M | −788.9M | −1,224K | +37,387 | −77.88 | `algorithmic-realized` |
| `M12b` | `W3 → W5 repaired_finder` (`t=4`) | `val2-mixed-stored-dyn-6` | −344.3M | −339.4M | −892K | −51,223 | −34.40 | `algorithmic-realized` |
| `M13` | `W3 → W5 dispatch` (`t=4`) | `val2-multimember-large` | −46.3M | −347.5M | −1,214K | −16,495 | −70.30 | `algorithmic-realized` |
| `M14a` | `Fresh call → drop` (`t=4`, `w5_cand→W3`) | `val2-large-48m` | 0 | 0 | 0 | 0 | +2.54 *(probe 1.73)* | `machine-realized` |
| `M14b` | `Fresh call → drop` (`t=4`, `w5_cand→W3`) | `wd-64` | 0 | 0 | 0 | 0 | +3.85 *(probe 2.30)* | `machine-realized` |

---

## 3. CP9 — Separately Labelled Physical W3 i9-10900K Readout (`832366c2`, NO REFIT) & Reconciliation

### A. Out-of-Sample Readout vs Original CP4 Frozen Predictions (`evidence/w3_i9_oos_readout.{json,tsv}`)
Receipt: `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` (`i9-qual-overnight/20261227T013206Z.tar.gz`), `Track B VALID_PASS`, `Track A VALID_PASS`, M3a variability persists in 8/48 cells. **`I9_PARAMS` was NOT refitted.** Overall `m3a_lin_composed` band coverage: **`53/80`**.

| Boundary | In-Band | Total | Central MAPE (%) | Key Physical Observation |
|---|---:|---:|---:|---|
| `streaming` | **4** | 16 | 155.31 | `d1-default-10-stream` real `IPC=1.37` vs `2.264` MCA prior (`1.65×` overshoot); `ctxsw=99,386` (2.58× fresh) |
| `fresh_4k_call` | **13** | 16 | 64.69 | `wd-256 t=4`: `2.724` vs `2.676 GB/s` (`−1.76%`); `t=10/20` *beat* CP4 (`pf_4k_lock_ns=300 ns/4K` too pessimistic) |
| `fresh_4k_drop` | **12** | 16 | 59.59 | `wd-256 t=4`: `2.367` vs `2.388 GB/s` (`+0.90%`); physical `drop_ns_b = 0.049–0.060 ns/B` |
| `fresh_thp_call` | **12** | 16 | 68.71 | `wd-256 t=4`: `3.12` vs `3.17 GB/s` (`+1.76%`) |
| `fresh_thp_drop` | **12** | 16 | 61.70 | Physical THP `drop_ns_b = 0.0016–0.0019 ns/B` (~30× lower than 4 KiB) |

**High-thread tail (`d1-*.perf`, cumulative per command invocation):**
- `t=10 → t=20` streaming regression: `d1-default-20-stream` `IPC` drops **`1.37 → 0.82`**, `ctxsw` jumps **`99,386 → 237,192`**, and cumulative `cache-misses` rises **`9.06B → 10.86B`** (`wd-64` stream `5.37 → 4.49 GB/s`, `wd-256` `6.57 → 6.28 GB/s`).
- `quarter-chunks-10-stream` jumps `+32–33%` (`wd-64` `12.30 → 9.22 ms`, `wd-256` `40.65 → 30.87 ms`, `cache-misses 9.06B → 8.45B`, `cpus_util 5.55 → 6.09`).
- `wd-64` fresh `26.2%` p95/p50 tail drops to `5.3%` under `one-a-core-10` and `3.1–5.8%` under `quarter-chunks`.

### B. Reconciled W3 & W5 `cc8d2643` Forecast (`RECONCILIATION.md`, `1,183` cells, `0` inversions)
Using `frozen_primitive_prices_v2.json` (**0 hardcoded shared primitives**), unrefit `I9_PARAMS`, native `critpath.rs` multi-member barriers, and closed W5 CP5 references (`9252e8d9` / `822fc917`), `wd-64 t=10` provisional i9 projections are:
- `w3/m3a_lin_composed` (`stream`, `control`): **`4.420 [3.238, 5.339]` GB/s** *(down from CP4's `8.78 GB/s`; physical i9 observed `5.372 GB/s` — zero refit!)*
- `w5/highthread` (`stream`, `selected`): **`6.725 [4.582, 8.457]` GB/s**
- `w5_candidate` → **`w3/m3a_lin_composed`** (`fresh_calloc_4k_mid`, `selected`): **`2.746 [1.838, 3.683]` call / `2.444 [1.613, 3.397]` drop**
- `w5/highthread` (`fresh_calloc_4k_mid`, **`ablation`**): **`3.343 [2.096, 4.759]` call / `2.906 [1.808, 4.291]` drop**

### C. `i9_calibration/` Status (`upigz-i9-cal-frozen-predictions-v2`, `test_score_i9_cal.py` 3/3 OK)
- Every cell maps explicitly to `cc8d2643` `actual_resolved_path` and `dispatch_role` (adds `w3_fast_bce_direct_stream_t1`, `w5_cand_fresh_t1`, `w5_cand_fresh_t2`, `w5_cand_fresh_t10` → retained W3, and `w5_ht_fresh_ablation_t10` → `ablation`).
- **PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.** `PROTOCOL.md` clearly distinguishes what `832366c2` already observed for W3 from the still-unmeasured W5 paths, isolated per-decode `perf` counters, and 7 micro-probes.

---

## 4. Remaining Uncertainties & Why This Instrument Is Not Yet Finished

1. **Physical i9-10900K measurements missing for W5 `cc8d2643`** and for all 7 isolated micro-probes (loaded L3 curve, coherence ping-pong, isolated `alloc_drop`, `default` vs `jcc32` alignment pairs, `t=6` vs `t=7` `dram_exposed`).
2. **Real W3 `d1` streaming IPC gap (`1.37` observed vs `2.264` `llvm-mca` prior)** and `t=10 → t=20` thread-oversubscription/context-switch collapse are diagnosed from `832366c2` `.perf` logs, not yet folded into a calibrated `Machine::i9_10900k()` model.
3. **Fresh `t=10/20` scaling beats CP4's `pf_4k_lock_ns = 300 ns/4K` ceiling** — physical fault-lock scaling must be measured directly rather than assumed constant across thread counts.
4. **Distillate & v2 model residuals:** compiled Lackey `line_acc` is `2.54×–8.26×` semantic `dstl 1`; W3 M3a `load_L3miss` is ~38% below Lackey; `val2-tiny-48k`/`val2-sub32k-16k` overpredict due to `ir_call_base` fitted on 1–16 MiB corpora; `val2-multimember-large` W3 M3a omits stored-member finder cost (`−68.76%`); `M9b` (`w5_highthread` fresh ablation) uses stream-fitted HT prices (`residual-unmodeled`).
5. **W5 `highthread` trails W3 at `t=4` on 4 vCPU (`0.91×–0.95×`)** despite decisive `1.51×–1.60×` wins at `t=1` stream and `1.39×–1.45×` at `t=1` fresh.

---

## 5. Independent Peer Audits

- **Peer 1 (`audits/peer1_interface_audit.md`):** `PASS WITH NOTES` (0 blockers; resolved pre-CP3).
- **Peer 2 (`audits/peer2_reconciliation_audit.md`):** `PASS WITH NOTES` (0 blockers; resolved pre-CP4).
- **Peer 3 (`audits/peer3_lean_and_model_audit.md`):** `PASS WITH NOTES` (0 blockers; Lean `12/12` jobs, `36/36` standard-axiom theorems).
- **Peer 4 (`audits/peer4_fidelity_and_lean_audit.md`):** `PASS WITH WARNINGS` (0 blockers; W1 & W2 resolved in CP7 `40eb89d`).
- **Peer 5 (`audits/peer5_reconciled_w5_and_cal_audit.md`):** `PASS WITH WARNINGS` (`0` blockers, `6` warnings — verified 0 `gz_sha256`/`raw_sha256` overlap across 30 corpora, `I9_PARAMS` value-identical to `63f6fc5a`, `20/20` cell-label match across `i9_calibration/`, `0` fresh-vs-stream inversions, clean attribution. Minor disclosures: `W1` guard checks `gz_sha256` only; `W2` `finder_repaired=67.21 Ir/B` absorbs ~3.29M multi-chunk/worker Ir; `W3` `df=0` (`t=1`) / `df=2` (`t>=2`) and `w5_decoupled_spsc_2t` `18.13%`; `W4` `M14a/b` direct label and `val2-multimember-large` W3 `finder_scan_bytes=85`; `W5` `5` `heldout-multimember w5 split_direct_2t fresh t=2` rows hit `fallback_multimember_serial`; `W6` `drop_ns_b` range `0.049–0.060` / `0.0016–0.0019` covers `t>=4`, and `stored_mixed` includes sub-rows `w3_fast_bce_direct −34.47%` and `w5_highthread −18.13%`).

## 4. CP10 — Two-Layout `269128ff` Zero-Refit Readback, 4-Axis Diagnosis, & Cost Model v3

- **All 8 original forecast files at `6b02c4e` preserved untouched (`0` bytes diff).**
- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.
- **Two-layout `269128ff` readback (`evidence/w3_i9_physical_269128ff_readout.{json,tsv}`):** `67,536/67,536` fresh-process samples succeeded, `0` A/A failures, `J/D` layout shift `[0.99723, 1.02054]` (`cand`) / `[0.99754, 1.0293]` (`ctrl`) — well inside `±8.5%` resolution floor.
- **4-axis zero-refit diagnosis (`evidence/residual_diagnosis_269128ff.{json,md}`):**
  1. **Branch:** CP9 omitted `Bcm/B * 16.0` Skylake penalty (`+9.74` cyc/B `source 64K`, `+2.51` `binary 256K`, `+1.55` `wd-64 1M`). Caught Valgrind >=3.22 requirement for explicit `--cache-sim=yes` alongside `--branch-sim=yes`.
  2. **Cache:** Streaming fell back to `cal_wd-2` (`L3m=0`); fresh `t=1` forced `DRAM >= 1/64`. `m0_branchless_composed` suffers `3.3–4.6×` higher `DLm_20M/B` than `m3a_lin_composed`.
  3. **Scheduling:** CP9 hardcoded `1 MiB` instead of `plan.json` (`source=64K`, `binary=256K`). Fixed missing `--workers`/`--cap` CLI flags in `projectors/src/main.rs`. Modeled `BroadcastCoord` vs `TargetedW6` vs `LockFreeFresh`.
  4. **Faults:** Added `aux_bytes`, `pf_4k_parallelizable`, separate `munmap_thp_ns_per_b`, and `thp_contention_slope` to `critpath.rs` (`cargo test` `13/13` ok, `lean_cost_verify.py` `34/34` ok).
- **Independent v3 calibration (`price_model_v3.py`, `probe_alloc_drop_v3.py`, `test_price_model_v3.py` `5/5` ok):**
  - Triple zero-leakage guard blocks `name`, `gz_sha256`, and `raw_sha256` across v1 (`17`), v2 (`13`), and fresh disjoint v3 (`10`) corpora.
  - Independent local Linux VM probe (`thp_backed=true`): `thp_over_4k_munmap_ratio=0.0711`, `pf_4k_parallelizable_supported=true` (`t4=3.108×`), `thp_contention_slope=0.0` (4 vCPU).
  - Measured micro-probes: `stored+crc=1.508 Ir/B`, `dyn_blk=12,117`, `fix_blk=19,175`, `finder_w3=157.15`, `finder_rep=67.21`, `finder_w6_swar=52.18 Ir/B`.
- **Held-out `validation_v3` (`evidence/validation_deltas_v3.{json,tsv}`, `88/90 OK`):**
  - Standard dynamic (`n=36`): `Ir` MAPE **4.4%**, `L2m_256K` **13.3%**, `DLm_20M` **18.1%**, `Bcm` **96.0%** (entropy shift on synthetic `text-l9`/`fast-l1`; `json` `9.4%`). Mechanism deltas: **`17/20` sign match** (`m0 → m3a DLm_20M` `-79.9%` obs / `-85.0%` pred; `w3 → w6 fresh_swar Ir` `-96.3%` / `-96.0%` on `val3-stored-4`).
- **Zero-refit `269128ff` scorecard (`RECONCILIATION_V3.md`, `evidence/reconciliation_v3.json`):**
  - `cand-D` (`m3a`, 80 cells): CP4 **`89.95%`** (`49/80`) → CP9 **`34.46%`** (`33/80`) → **v3 `28.44%`** (`24/80`, bias `-13.45%`).
  - `ctrl-D` (`m0`, 80 cells): **v3 `30.26%`** (`57/80`). All 320 cells (`m3a`+`m0`, `D`+`J`): **`162/320` in-band, MAPE `29.19%`**.
- **W3/W5/W6 reconciliation (`i9_calibration/predictions_frozen_v3.{json,tsv}`):** `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`. Discloses the 3 faults from `#32`/`15649f7f` (match-before-member-start, BGZF `header_ok` `O(M^2)`, incomplete dynamic Huffman codes) without modifying frozen reference trees.
- **Peer 6 (`audits/peer6_v3_and_269128ff_audit.md`):** `PASS WITH WARNINGS` (`0` blockers, `4` warnings, `1` info — verified 0-byte diff on all 8 preserved forecasts, `5/5` triple leakage guard, `0` overlap across 40 corpora, `480/480` readout rows match raw `269128ff` tarball within `0.00005`, `13/13` projector tests, `34/34` Lean-Rust check, `3/3` `test_score_i9_cal`, zero protected-path edits, clean attribution). Disclosures: `W1` `64m t=1` cold THP spike (`67.6 ms` vs `5.3 ms` `t=2`, `2.7 ms` `t=4`) masked VM `thp_contention_slope` on 4 vCPU; `W2` 200-char truncated `ERROR` notes on 2 `master` multi-member rows and near-zero-denom outlier `val3-stored-4` `m0_to_m3a_dlm20m` `+617,528.57%`; `W3` `ARCH` shares 13 CP4 constants verbatim plus 3 new unrefit v3 priors (`branch_penalty_cyc=16.0`, `l2_exposed`, `pf_4k_touch_ns_per_b=0.12`); `W4` `layout_j_over_d_range` is time-ratio `J/D` from `report.json` (throughput `J/D` is `cand [0.97787, 1.00064]`, `ctrl [0.98086, 1.00530]`). `I1` dead conditional removed from `price_model_v3.py`.

## 5. CP11 — Hardened `i9_calibration`, Genson v2.2 TAGE/ITTAGE Transfer, & Frozen Mixed Contrasts

- **All W3/W6 receipts, all 8 CP4/CP9 forecast files (`6b02c4e`), and all 12 CP10 evidence files (`e5b080f0`) preserved untouched (`0`-byte diff).**
- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.
- **Hardened `i9_calibration` (`score_i9_cal.py`, `run_i9_cal.sh`, `test_score_i9_cal.py` `6/6` ok):**
  - Removed aggregate `cycles / GHz` fallback completely; requires actual call/drop wall (`wall_*.json`, or `duration_time` for non-drop calls only).
  - Rejects missing / `<not supported>` / `<not counted>` / non-positive / poorly scheduled (`pct_running < 80%`) PMU events and zero-cell scores (`INVALID`, `reason="zero_cells_scored"`).
  - Synthetic 10-worker regression test verifies `588M` aggregate cycles with `call_wall_s=0.0120` scores accurately at `5.5916 GB/s` call / `4.4733 GB/s` drop (and rejects when wall timing is absent).
  - `run_i9_cal.sh` adds `duration_time`, saves stdout, writes `wall_*.json`, runs `core-branch-probe`, and adds mixed `source/64K`, `binary/256K`, `wd-64/1M&256K`, and `wd-256/1M` cells.
- **Genson v2.2 TAGE/ITTAGE transfer (`lmmx/polars-genson@2ce636d`, zero Genson VM prices):**
  - Transferred `projectors/src/branch.rs` (`cargo test` `15/15` ok), `distillate/src/branch_trace.rs` (with automatic ELF `_start` PIE-slide detection + `--pie-base`), and single-thread `distillate/src/core_branch_probe.rs` (zero `rayon`, zero VM clock literal).
  - Independent calibration-only tracing (`evidence/tage_branch_calibration_i9.{json,md}`, `source-small` & `cal_wd-2`, `14/14` unmodified frozen decoder traces passed with `auto_elf_start`): `skylake_phr / toy` spans `0.885–1.079` (`w3_m3a`: `1.027 / 0.944`, `w3_m0`: `1.026 / 0.914`, `w5_ht`: `0.961 / 0.885`, `w6_stream_ht`: `1.068 / 1.048`), showing DEFLATE branch misses are dominated by real Huffman entropy rather than Callgrind's toy predictor.
- **Mixed contrasts, frozen Gates G1–G4, & zero-refit `269128ff` readback (`predictions_frozen_v4_contrasts.{json,tsv}`, `rank_abstention_gates_frozen.{json,md}`, `evidence/tage_v4_269128ff_readback.{json,md}`):**
  - Phase 1 froze `223` cells and `149` paired contrasts strictly prior to reading `269128ff` (`w6_stream_vs_w5_ht`: `9/9 PREDICT_ABSTAIN`; `w6_fresh_dynamic_guard`: `22/24 PREDICT_ABSTAIN`).
  - Zero-refit `cand-D` (`m3a`, 80 cells): CP4 `49/80` (`89.95%`) → CP9 `33/80` (`34.46%`) → CP10 v3 `24/80` (`28.44%`) → **CP11 v4-TAGE `33/80` (`28.35%`, bias `-13.25%`)**.
  - `ctrl-D` (`m0`, 80): **`59/80` (`30.19%`)**. All `320` cells (`m3a`+`m0`, `D`+`J`): **`186/320` (`29.11%`)**.
  - Gate `G2` (`m3a` vs `m0`, 80 paired contrasts): **`PASS` (`78/80 = 97.5%`, `0` abstained)**; the only 2 misses are the 2 registered accepted `t=1` streaming losses (`source/64k` `obs=0.994`, `binary/256k` `obs=0.956`).
- **Peer 7 (`audits/peer7_i9cal_tage_gates_audit.md`):** `PASS WITH WARNINGS` (`0` blockers, `4` warnings, `2` info — verified zero `cycles / GHz` fallback, PMU scheduling/missing/zero-cell rejection, zero Genson VM price literals, `14/14` unmodified frozen decoder traces, Phase 1 frozen strictly prior to `269128ff` read, exact reproduction of `cand-D 33/80 MAPE 28.35%` / `all-320 186/320 MAPE 29.11%` / `G2 78/80`, `0`-byte diff on all preserved CP4/CP9/CP10 files, clean attribution). Addressed `W2` (`wd-256/256K` cells added to `run_i9_cal.sh`), `W3` (`call_wall_s is not None` guard), and `W4` (non-negativity on all required PMU events + edge-case tests). `W1` (label mapping between `run_i9_cal.sh` filenames and `predictions_frozen_v4_contrasts.json` keys) remains documented as a pre-dispatch requirement before any physical i9 calibration run.



## CP12 — complete offline i9 grid

Peer 7 W1 is resolved by [one measurement plan and a strict grid join](i9_calibration/PROTOCOL.md#cp12-resolves-peer-7-w1).
Both layouts scored all 20 v2, 208 v3 and 223 v4 cells in the
[synthetic replay](evidence/i9_grid_dry_run.json). Each v4 layout accounts for all
149 pairs (110 directions, 39 abstentions). The positive round trip passed G1–G4
and the unrelated fixture failed G2 as intended. Both compiled wrappers passed
calibration-only byte checks and mock counter control on the VM. No i9 dispatch,
queue change, tag or physical result is implied.

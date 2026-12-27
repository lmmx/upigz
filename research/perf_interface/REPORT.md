# CFAR-Style Performance Interface for `upigz`

**Branch:** `research/cfar-perf-interface`  
**Author:** Louis Maddox `<louismmx@gmail.com>`  
**Reference implementations (detached read-only worktrees):**
1. Shipped `master`: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` (`safe` + `unchecked`)
2. Frozen W3 integration candidate: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`research/w3-integration-candidate`; PR `#24` / `research/i9-qualification-ready` `ce34024c` adds caller-buffer `decode_fresh_into_padded` + `upigz_qual` harness only)
3. W5 integration candidate: `96a08150cda708c32002a90ea0023eeb57172a30` (`research/w5-integration-candidate`)

> **Deliverable Scope:** A reusable, independently audited performance instrument linking faithful execution distillates (`dstl 1` + `dag 1`), six independent microarchitectural projectors, W3/W5 forecast reconciliation, an un-dispatched preregistered i9-10900K calibration protocol, Lean `v4.35.0-rc2` cost semantics, and calibration-only primitive-price delta validation.  
> **Hardware Status:** **ALL i9-10900K projections are `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`.** Cloud VM timings are used strictly for same-binary ratios, distortion bounds, and mechanism classification — never as i9 acceptance evidence.  
> **Isolation:** Zero production merges, zero PRs/CI triggers, zero changes to `master`, `Justfile`, `bench/workstation-queue.txt`, `src/`, PR `#24`, `origin/bench-data`, `origin/research/w5-bench-data`, or `ready/*` tags.

---

## 1. Architecture: Reused `lmmx/mibz2` Machinery vs `upigz`-Specific Semantics

| Layer | Reused from `lmmx/mibz2` | Derived for `upigz` |
|---|---|---|
| Trace format & core projectors (`research/perf_interface/projectors/`) | Zero-dep `footprint`, `cache`, `latency`, `core` (`llvm-mca` + Callgrind branch profiles), `compute`, `combine` | `llvm-mca-18 --dispatch 4` auto-detection, configurable `--cg-d1`/`--cg-ll` geometries, new `critpath.rs` (`dag 1` discrete-event list scheduler with `cap` backpressure, coherence/lock edges, SMT slowdown clamp, separate `streaming_reused` vs `fresh_calloc_4k`/`madv_hugepage`/`map_hugetlb`, `call_only` vs `drop_included`, genuine `mean_active_workers`) |
| Execution distillate (`research/perf_interface/distillate/`) | `dstl 1` binary log format, streaming Lackey converter (`lackey`), pointer-chase / coherence / alloc-drop micro-probe (`probe`), 8-lane L3 loader (`load`) | Safe-Rust faithful decoders for all 3 impls (`master`: `fast_u8`/`par_m0`; `w3`: `m0_branchless_composed`/`m1_lin_composed`/`m3a_lin_base`/`m3a_lin_composed`; `w5`: `direct_1t`/`split_direct_2t`/`highthread`/`decoupled_spsc_2t`), real `HuffTable::decode` `e_dep` propagation, 6A extinction on stored/literal/match paths, `L4 192 KiB` ring folding, strict `miniz_oxide` + CRC-32 + ISIZE exactness gate, exact `CostOps` counters, companion `dag 1` emitter |
| Formal proofs (`lean/Upigz/`) | Abstract per-run cost observable methodology (`LeanBwt/Cost.lean`) | `Wave5Composition.lean` compiled on Lean `v4.35.0-rc2` + new `CostSemantics.lean` (8 core theorem groups connected to Rust `CostOps`) |

Unit tests: `projectors` **11/11 passed** (0 warnings); `upigz_distillate` builds with **0 warnings**; `i9_calibration/test_score_i9_cal.py` **3/3 passed**; `test_price_model.py` **3/3 passed**.

---

## 2. Trace Validation & Resolution Floor (`DISTORTION_REPORT.md`)

Retained raw evidence: `evidence/validation/{check_a_simulator,check_b_semantic_vs_lackey,check_c_distortion}.json` and `evidence/vm_probe.tsv` (`3.7279 GHz` VM Xeon Platinum 8581C, L1 `1.50–1.59 ns`, L2 `4.31–4.79 ns`, L3 `46.65–52.19 ns`, 64 MiB `82.47–83.09 ns`, coherence ping-pong `107.67 ns`, 32 MiB alloc/drop `1t: 0.2206/0.0283`, `4t: 0.1148/0.0343 ns/B`).

- **Check A (`projectors cache` vs Cachegrind 3.22, 5/5 PASS):** `Ir` `+0.012% to +0.036%`, `D1m` `−0.143% to +0.020%`, `LLdm` at 256 KiB `−1.601% to −0.121%`, `LLdm` at 20 MiB **`+0.0055% to +0.0175%`**.
- **Check B (Semantic `dstl 1` vs Isolated Lackey, `isolated=True` 5/5):** Folding `out_buf` onto the 192 KiB ring matches `w5_direct_1t` real binary footprint within **`−2.90%`** (`source-small`: `6,953` vs `7,161` lines) and **`−2.68%`** (`cal_wd-2`: `7,540` vs `7,748` lines). Real working set reduction at `t=1` vs W3 `m3a_lin_composed`: **`4.77×`** (`source-small`) to **`6.71×`** (`cal_wd-2`).
- **Check C (Instrumentation Distortion):** `UPIGZ_EVENTS=1` adds `≤1.06%` `Ir`, `≤0.055%` `D1m`, `≤0.27%` `LLdm`, and `0.13–1.75 ms` fixed wall overhead (`1.0066×–1.0771×` on 15–30 ms decodes).
- **Resolution Floors:** Cache sim `±1.6%` (256K) / `±0.2%` (20M); `direct_1t` distillate footprint `±3.0%`; pooled multi-thread distillate footprint `±15–50%` (use Lackey for absolute pool size, distillate for deltas); traced CG `±1.1% Ir`; unpinned VM wall A/B **`±8.5%`** (differences below floor are ties, never wins).

---

## 3. Six-Projector Suite (`evidence/projections/`)

- **`footprint.json`, `cache.json`, `latency.json`:** 22 configs across `master`, `w3`, `w5`, `stream`/`fresh`, `heldout-stored`, `heldout-multimember`, plus `i9_multicore_sweep_cal_wd2` (`1/4/10` cores sharing 20 MiB L3; representative per-core row documented via `i9_multicore_sweep_note`).
  - **`cg_binary-8` 6A ON/OFF comparison (`--max-recs 12000000`):** `w3_m3a_comp_stream_bin8` (`truncated: true`, `extinct_6a=0`, `DRAM=422`, `L2m_ld=163,444`), `w5_ht_stream_bin8` (`truncated: false`, `extinct_6a=3`, `DRAM=3,781`, `L2m_ld=201,044`, `handoff_bytes` `3.71 MB → 658 KB`), `w5_ht_fresh_bin8` (`truncated: true`, `extinct_6a=0`, `DRAM=208,865`, `L2m_ld=162,778`; full `meta` counters complete on all three).
- **`core.json` (`llvm-mca-18 --dispatch 4`, both `skylake` & `sapphirerapids`, all `rc=0`):**
  - `master` `run::<u16>`: `1.590` IPC (Skylake) / `3.271` (SPR); `run::<u8>`: `1.448` (Skylake).
  - `w3` `m3a::tokens`: `2.264` IPC (Skylake) / `3.747` (SPR).
  - `w5` `direct_1t::body_u8`: `2.488` (Skylake) / `2.478` (SPR); `TokenDecoder::body_tokens`: separate `highthread_ipc` tracked in reconciliation.
- **`compute.json` & `combine.json`:** Demonstrate stage-bound and overlap/serial replay cleanly (annotated with `_note` where heuristic CPI/instruction hints are used for standalone projector checks).
- **`critpath.json` & `active_workers_vm.json`:** `70/70` DAG configs on `binary.tar.gz`, `wd-64.json.gz`, and 9 other corpora; `46/70` on `heldout-multimember.gz` (`24` `master par_m0` multi-member rejections honestly excluded). **0/816** active-worker bound violations after clamping SMT slowdown `>= 1.0`. Peer 1 identified known structural divergences vs uninstrumented `os.wait4` VM measurements: `heldout-multimember` flat DAG lacks inter-member barrier (corrected via `multimember_sequential_barrier_override` in CP4), `heldout-stored` `find_dynamic_block()` only matches `BTYPE=2` (`n_chunks=1`), and `cg_wd-16` `master par_m0` unpipelined coherence.

---

## 4. W3 & W5 Reconciliation (`RECONCILIATION.md`, `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`)

Reconciling historical W3 (`model.py`: `M3_tokens` `10.975 GB/s`, `M3a_lin_w3_composed` `13.111 GB/s` stream / `10.393 GB/s` fresh 4K) against historical W5 (`cp3_i9_projections.json`: `5.66 GB/s` stream vs `8.08 GB/s` fresh compute-only):

- **Exact bug found in W5's fresh-vs-stream comparison:** `w5_price_model.py:757-760` omitted `d1mr*10`, `dlmr*180`, `dlmw*90`, `coh*196`, and `spawn_cyc_b` in fresh mode while charging all five at 100% un-overlapped exposure in streaming mode (`lines 704-710`), producing an unphysical **`+42.8%`** fresh-over-stream compute inversion.
- **Unified CFAR boundary equations (`reconcile_w3_w5.py`, 1,081 cells across all 17 corpora):** Zero `impl`-specific fudge branches (all auxiliary traffic derived directly from `CostOps`), zero `0.85×`/`1.15×` IPC multipliers, no `load_L3miss` double-counting, corpus-specific `cache.json` selection, monotonic `critpath_interp` for `t=6,7`, and **`0` `fresh > stream` inversions** across all 1,081 cells and all 3 bands.
- **Reconciled `wd-64` `t=10` (`PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`, `[low, central, high]` GB/s):**
  - `w3 m3a_lin_composed` `streaming_reused`: **`8.78 [5.29, 11.99]`** (`w_eff = 5.80`)
  - `w5 highthread` `streaming_reused`: **`11.85 [6.47, 17.51]`** (`w_eff = 6.02`)
  - `w5 highthread` `fresh_calloc_4k_mid`: **`4.47 [2.54, 7.05]` call / `3.72 [2.13, 6.07]` drop**
  - `master fast_u8` `t=1` `streaming_reused`: **`1.72` central** (`ir/b = 3.564`, `ipc = 1.448`, matches `run_i9_cal.sh:89` 1:1)

---

## 5. Unidentified i9-10900K Parameters & Preregistered Calibration Protocol

`research/perf_interface/i9_calibration/` (**`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**; absent from `Justfile` and `bench/workstation-queue.txt`) targets the exact 7 parameters unidentifiable from a cloud VM, Cachegrind, or `llvm-mca`:
1. `dram_exposed_upigz` (`[0.131, 0.45, 1.0]`)
2. `l3_latency_vs_request_rate` (`11.0–24.6 ns`)
3. `per_stage_core_cycles_ipc_badspec` (`default` vs `jcc32` paired build)
4. `coherence_handoff_ns_per_line` (`[25, 40, 80] ns`)
5. `pf_4k_lock_ns(t)` (`100/300/600 ns`) & `madv_hugepage` compaction tail
6. `munmap_ns_per_byte(t)` (`[0.025, 0.045, 0.070] ns/B`)
7. `freq_ghz(t)` & `smt_factor(20)`

`score_i9_cal.py` checks `±8.5%` alignment sensitivity, scores `perf_*_default` against `predictions_frozen.json` `[low, central, high]` bands, and estimates `dram_exposed_upigz` from `t=6` vs `t=7` (`3/3` unit tests pass).

---

## 6. Lean `v4.35.0-rc2` Verification & Rust Cross-Check

- **Build:** `lake build Zip Upigz` in `lean/` → **12/12 jobs, 0 errors, 0 warnings** (`Zip.Spec.LZ77`, `Upigz.{Speculative,Composition,TokenReplay,RingLinear,BackwardPhi,StreamIntegrity,Wave5Composition,CostSemantics}`). `Wave5Composition.lean` required only import-order and Lean 4.35 tactic updates (zero theorem statements weakened).
- **Axioms (`evidence/lean_cost_axioms.txt`):** **36/36 theorems** across `Wave5Composition` and `CostSemantics` depend **solely** on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`). Zero `sorry`, zero `admit`, zero `native_decide`, zero custom `axiom`.
- **Key `CostSemantics.lean` theorems:** `costOps_add_{assoc,comm}` / `zero_add`, `resolveLZ77WithCost_noninterference`, `output_byte_conservation`, `resolveLZ77_length_eq_emitted`, `token_stream_exact_size`, `m3a_vs_m0_aux_traffic_delta`, `ring_linear_rewind_bound` (+ 192 KiB instantiation), `directAfterDeath_cost_saving`, `streaming_vs_fresh_page_bound`, `par_dag_wall_lower_bound`.
- **Lean–Rust cross-check (`evidence/lean_rust_crosscheck.tsv`):** **23/23 PASS** across `source-small`, `cal_wd-2` (`cb=1M` & `128K`), `cg_wd-16`, `heldout-stored`, `heldout-multimember`, and `binary.tar.gz` (e.g., `binary.tar.gz` `w5 ht stream` vs `fresh`: `tok_bytes` `821,633` vs `5,704,008`, `ring_rewinds` `24` vs `225`, `first_touch_pages` `0` vs `4,255`).

---

## 7. Calibration-Only Primitive-Price Model & 11 Real Mechanism Deltas

### A. Frozen Calibration Fit (`evidence/frozen_primitive_prices.json`)
Strictly fitted on the **5 calibration corpora ONLY** (`calibration_only: true`, `validation_touched: false`; `test_price_model.py` enforces hard `ValueError` leakage guard, **3/3 pass**). Note: the 11 `shared_primitives` weights are fixed structural constants; per arm family, 3 parameters are fitted on `n=5` rows (`df=2`, yielding `−16.7%` to `+16.1%` in-sample spread on `w5_highthread`), `w3_m0_u16` uses an `output_bytes` term instead of a fixed intercept, and `master_fast_u8` skips `none` baseline subtraction.

| Arm Family | `ir_per_lit` | `ir_per_match` | `ir_fixed_overhead` | `ir_per_out_byte` | Cal MAPE (`n=5`) |
|---|---:|---:|---:|---:|---:|
| `direct_1t` | 24.14 | 97.69 | 996,629 | 0.00 | **1.29%** |
| `w5_split_2t` | 20.23 | 100.00 | 746,324 | 0.00 | **1.78%** |
| `master_fast_u8` | 31.29 | 117.01 | 967,709 | 0.00 | **5.27%** |
| `w3_m0_u16` | 13.57 | 95.19 | 0 | 15.04 | **7.73%** |
| `w3_m3a_tokens` | 58.42 | 183.76 | 3,973,511 | 0.00 | **7.81%** |
| `w3_m1_redecode` | 90.81 | 209.95 | 5,560,546 | 0.00 | **10.03%** |
| `w5_highthread` | 63.41 | 97.80 | 5,294,980 | 0.00 | **12.13%** |

### B. Zero-Refit Out-of-Sample Validation (`evidence/validation_deltas.json`)
- **`direct_1t` zero-refit OOS across ALL 8 unseen validation corpora:** `w3_source` **`+1.14%`**, `heldout-small-1m` **`+2.11%`**, `heldout-tiny-64k` **`−0.15%`**, `heldout-multimember` **`+4.44%`**, `heldout-stored` **`+1.32%`**, `cg_heldout-docs-8` **`+8.96%`**, `cg_heldout-elf-l9-8` **`−1.15%`**, `cg_heldout-logs-l1-8` **`+1.30%`** (mean absolute error **`2.57%`**).
- Aggregate clean dynamic OOS MAPE across all families: **`13.04%`** (`24.59%` including edge cases `heldout-stored` W3 `BTYPE=0` scan `−97.51%` and `heldout-tiny-64k` fixed-constructor over-prediction `+94.6%..+167.2%`).
- **Uninstrumented VM Large-Archive Wall Timings (5-round median, 4-vCPU cloud VM — NOT i9):**
  - **`t=1`:** W5 beats W3 by **`1.48×–1.63×`** (`w3_binary` `26.04` vs `42.49 ms`; `wd-64` `62.45` vs `95.34 ms`; `heldout-wd-tail` `64.11` vs `95.17 ms`; `wd-256` `227.96` vs `371.34 ms`).
  - **`t=4`:** W3 beats W5 by **`1.01×–1.13×`** (`w3_binary` `20.50` vs `22.62 ms`; `wd-64` `41.50` vs `46.87 ms`; `heldout-wd-tail` `44.00` vs `44.42 ms`; `wd-256` `137.15` vs `147.28 ms`), confirming why `Ir`-only comparisons are insufficient without multi-threaded wall & microarchitectural validation.

### C. All 11 Real Mechanism Deltas (`evidence/validation_deltas.tsv`)

| ID | Mechanism (`A → B`) | Corpus (Split) | Pred `ΔIr` | Obs `ΔIr` | Obs `ΔLLdm` | Obs `ΔWall` (ms) | Classification |
|---|---|---|---:|---:|---:|---:|---|
| `D1` | `M0 u16 → M3a tokens` (`t=4`) | `cg_wd-16` (`cal`) | −151.1M | −130.6M | −1,782,460 | −23.64 | `algorithmic-realized` |
| `D2` | `M1 re-decode → M3a tokens` (`t=4`) | `cg_wd-16` (`cal`) | −57.7M | −67.8M | +25,214 | −8.18 | `algorithmic-realized` |
| `D3` | `M3a base → M3a composed` (`t=4`) | `cg_wd-16` (`cal`) | 0 *(same CostOps)* | −74.5M | +13,825 | −2.70 | `machine-realized` *(note: LL slightly worse; win is codegen/micro-opt inside identical CostOps)* |
| `D4` | `W3 m3a t=1 → W5 direct_1t` | `cg_heldout-docs-8` (`val`) | −100.7M | −85.5M | −198,372 | −10.62 | `algorithmic-realized` |
| `D5` | `W5 direct_1t stream → fresh` | `cg_wd-16` (`cal`) / `wd-64` (`val` wall) | 0 | +6.0M | +248,847 | +32.29 | `machine-realized` |
| `D6` | `W3 m3a t=2 → W5 split_direct_2t` | `cg_heldout-elf-l9-8` (`val`) | −109.3M | −86.2M | −184,401 | −4.26 | `algorithmic-realized` |
| `D7` | `W5 ht stream (6A ON) → fresh (6A OFF)` | `cg_binary-8` (`cal`) | +13.5M | +65.5M *(4.85×)* | +147,857 | +0.38 | `algorithmic-absorbed-by-microarch` *(wall timed on 8 MB `cg_binary-8`, not `wd-64`)* |
| `D8` | `W5 split_direct_2t → decoupled_spsc_2t` | `cg_wd-16` (`cal`) | +66.9M *(ht proxy)* | +52.1M | −3,534 | −0.41 | `algorithmic-absorbed-by-microarch` |
| `D9` | `master fast_u8 safe → unchecked` | `cg_wd-16` (`cal`) | 0 *(same CostOps)* | −36.3M | −27 | −0.12 | `algorithmic-absorbed-by-microarch` |
| `D10` | `W3 → W5 finder/dispatch` | `heldout-stored` (`val`) | +1.3M | −471.6M | +31,433 | −27.47 | `residual-unmodeled` *(distillate finder `BTYPE=2`-only)* |
| `D10b` | `W3 → W5 dispatch` | `heldout-multimember` (`val`) | −10.5M | −27.3M | −4,411 | −4.66 | `algorithmic-realized` |
| `D11` | `Fresh call_only → drop_included` | `wd-64` (`val`, `t=4`) | 0 | 0 | 0 | +1.90 *(probe 2.30)* | `machine-realized` *(isolated `UPIGZ_EVENTS=1` drop timer)* |

*(For `D11`, `t=1`: `call=75.95 ms`, `drop=1.96 ms` vs `vm_probe.tsv` `1.90 ms`, `+3.2%`; `t=4`: `call=41.19 ms`, `drop=1.90 ms` vs `vm_probe.tsv` `2.30 ms`, `−17.3%`. Note on Peer 3 W2/W3/W5: `D3`'s `classify_delta()` label reflects `obs_d_wall_ms` + non-zero `obs_d_lldm` without checking `obs_d_lldm` sign; `D7` timed `cg_binary-8` rather than `wd-64`; `D8` proxied `decoupled_spsc_2t` with `w5_highthread` prices.)*

---

## 8. Guidance for Future Decoder Optimisation Campaigns

1. **Prioritise mechanisms that showed `algorithmic-realized` or `machine-realized` wins:** eliminating full-`u16` traffic (`D1`, `−1.78M LL`, `−23.6 ms`), avoiding second-pass Huffman (`D2`, `−8.2 ms`), keeping `t=1` inside the bounded `L4 192 KiB` ring (`D4`, `−10.6 ms` / `1.48×–1.63×` on pinned archives), cooperative `2T` split (`D6`, `−4.3 ms`), repaired stored-block scanning (`D10`, `−471.6M Ir`, `−27.5 ms`), and avoiding fresh 4 KiB first-touch/drop (`D5`, `+32.3 ms`; `D11`, `+1.9 ms`).
2. **Do not chase `Ir`-only wins that get absorbed:** bounds-check elision on `master fast_u8` (`D9`: `−36.3M Ir` → `−0.12 ms`!) and SPSC pipeline instruction overhead (`D8`: `+52.1M Ir` → `−0.41 ms`) show that OoO execution and pipelining dominate over raw instruction counts inside `±8.5%`.
3. **Audit W5 `highthread` at `t >= 4` before promoting over W3:** W5 wins decisively at `t=1` (`1.48×–1.63×`), yet trails W3 at `t=4` on 4 vCPU (`0.89×–0.99×`). Investigate `PAD_LITS=true`, `direct_c0` `tail_buf`, and `repaired_finder` dynamic budget (consistent with `ref-w5-pricing`'s adjust items).
4. **Separate fresh vs streaming in every future experiment:** Always report `call_only` and `drop_included` independently, include `madv_hugepage` compaction risk explicitly, and use the same `dram_exposed` and `critpath` active-worker basis across every candidate.
5. **Dispatch `i9_calibration/run_i9_cal.sh` only after PR `#24` completes** to replace the 7 provisional i9-10900K parameters with measured physical values.

---

## 9. Independent Peer Audits

- **Peer 1 (`audits/peer1_interface_audit.md`):** `PASS WITH NOTES` (`0 BLOCKER`, `4 WARNING` — resolved pre-CP3 commit: `cg_binary-8` 6A rerun at `--max-recs 12000000`, SMT slowdown clamp in `critpath.rs`, provenance notes on `compute`/`combine`, `DISTORTION_REPORT` rounding).
- **Peer 2 (`audits/peer2_reconciliation_audit.md`):** `PASS WITH NOTES` (`0 BLOCKER`, `6 WARNING` — all resolved pre-CP4 commit: `master_fast_u8_t1` 1:1 mapping, removed `0.85×`/`1.15×` IPC multipliers, fixed `load_L3miss` double-count + corpus-specific `cache.json`, monotonic `critpath_interp`, removed hardcoded `master/par_m0` branches via `CostOps`, added `band_checks`/`dram_exposed_estimate` to `score_i9_cal.py`, added `gbs_drop_{low,high}` to `predictions_frozen.tsv`).
- **Peer 3 (`audits/peer3_lean_and_model_audit.md`):** `PASS WITH NOTES` (`0 BLOCKER`, `5 WARNING`, `7 NOTE` — Lean `12/12` jobs / `0` warnings / `36/36` live-verified `#print axioms`, `23/23` cross-check `PASS`, zero validation leakage, all `5/5` commits clean `Louis Maddox <louismmx@gmail.com>`, empty `git diff master -- Justfile bench/ src/`; W1–W5 disclosures incorporated above).

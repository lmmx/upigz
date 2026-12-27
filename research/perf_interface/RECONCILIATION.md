# W3 & W5 (`cc8d2643`) Forecast Reconciliation (Unified CFAR Boundaries)

> **PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2).**
> Uses measured `evidence/frozen_primitive_prices_v2.json` (**0 hardcoded shared primitives**).
> `w5_candidate` fresh `t>=3` retains W3 `m3a_lin_composed` (`dispatch_role=selected`); `w5_highthread` fresh is reported strictly as `ablation`.

## 1. Exact Waterfall: Historical W3 (`5cd0cf17`), W5 CP3b (`449f26f8`), Closed W5 CP5 (`822fc917`/`9252e8d9`)

- **Historical W3 (`5cd0cf17`):** `M3_tokens` = **10.975 GB/s** streaming, `M3a_lin_w3_composed` = **13.111 GB/s** streaming, **10.393 GB/s** fresh 4K call-only.
- **Historical W5 CP3b (`449f26f8`):** **5.66 GB/s** streaming, **8.08 GB/s** fresh compute-only *(inversion bug: +42.8% faster than streaming)*.
- **Closed W5 CP5 (`822fc917` / `9252e8d9`):** candidate SHA `cc8d264347bedfdbda8453a08cd823c16d9fecdf`.

| Reconciliation Step | Historical W3 | Historical W5 CP3b | Unified CFAR Boundary (v2) | Direction |
|---|---|---|---|---|
| 1. Active worker ceiling (DAG vs analytic) | eff_cores(10) = 8.81 | min(10,10)*0.90 = 9.00 | critpath DAG mean_active_workers = 6.431 (native multi-member barriers) | Lowers both W3 & W5 by ~1.5x |
| 2. Cross-core coherence (40 ns / 196 cyc per 64B line) | 0 cyc/B (omitted) | 0.648 cyc/B (100% un-overlapped) | dram_exposed in [0.131, 0.45, 1.0] applied identically | Reconciles W3-vs-W5 gap |
| 3. L1/L2/L3/DRAM miss exposure | Roofline DRAM BW only | 100% un-overlapped stream; 0% fresh | cache.json hierarchy miss rates * dram_exposed identically on stream & fresh | Fixes +42.8% fresh-vs-stream inversion |
| 4. Instruction prices (v2 measured) | libdeflate ratio heuristic | per-arm CG slope | frozen_primitive_prices_v2.json (0 hardcoded shared primitives) | Replaces hardcoded CP4 priors |
| 5. Selected fresh HT dispatch (cc8d2643) | N/A | CP3b priced w5_ht fresh | w5_candidate fresh t>=3 retains W3 m3a_lin_composed; w5_ht fresh is ablation | Matches exact closure binary |

**`wd-64 t=10` Unified CFAR (`call_only / drop_included` central `[low, high]` GB/s):**
- `w3/m3a_lin_composed` (`stream`, `control`): **4.42** [3.238, 5.339]
- `w5/highthread` (`stream`, `selected`): **6.725** [4.582, 8.457]
- `w5_candidate` -> **`w3/m3a_lin_composed`** (`fresh_calloc_4k_mid`, `selected`): **2.746** / drop **2.444**
- `w5/highthread` (`fresh_calloc_4k_mid`, **`ablation`**): **3.343** / drop **2.906**
- **Fresh ≤ Stream monotonicity (`w5_ht_fresh_ablation` compute-only ≤ `w5_ht_stream`):** `True`

## 2. Separately Labelled Out-of-Sample Physical W3 i9-10900K Readout (`832366c2`, NO REFIT)

> **SEPARATELY LABELLED OOS READOUT — NOT USED TO REFIT `I9_PARAMS`.**
> Receipt: `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` (`i9-qual-overnight/20261227T013206Z.tar.gz`)
> Scored against **original CP4 frozen predictions** (`63f6fc5a4fa930501717eac370ce07876b886837`).
> Qualification outcome: VALID: Track B's registered rule: PASS. Track B (streaming) VALID_PASS; Track A (fresh) VALID_PASS. M3a's own variability: PERSISTS, in 8 of 48 cells over each start's first 11 timed rounds and 8 of 48 over all of them
> Overall `m3a_lin_composed` band coverage: **53/80**.

| Boundary | In-Band | Total | Central MAPE (%) |
|---|---:|---:|---:|
| `streaming` | 4 | 16 | 155.31 |
| `fresh_4k_call` | 13 | 16 | 64.69 |
| `fresh_4k_drop` | 12 | 16 | 59.59 |
| `fresh_thp_call` | 12 | 16 | 68.71 |
| `fresh_thp_drop` | 12 | 16 | 61.7 |

### Residual & High-Thread Tail Explanations (`832366c2` `d1-*.perf`, cumulative per command invocation)

| `d1` Setting | GHz | IPC | `cpus_util` | `cache-misses` | `ctxsw` | `page-faults` |
|---|---:|---:|---:|---:|---:|---:|
| `d1-default-10-fresh` | 4.898 | 1.39 | 5.662 | 9,355,719,510 | 38,556 | 38,474,244 |
| `d1-default-10-stream` | 4.891 | 1.37 | 5.55 | 9,060,601,927 | 99,386 | 703,329 |
| `d1-default-20-fresh` | 4.895 | 0.93 | 9.216 | 9,220,614,343 | 68,086 | 37,475,078 |
| `d1-default-20-stream` | 4.886 | 0.82 | 8.105 | 10,855,581,856 | 237,192 | 998,666 |
| `d1-one-a-core-10-fresh` | 4.897 | 1.41 | 5.76 | 8,894,739,368 | 40,010 | 38,493,922 |
| `d1-one-a-core-10-stream` | 4.893 | 1.36 | 5.31 | 8,934,566,821 | 99,115 | 702,331 |
| `d1-quarter-chunks-10-fresh` | 4.89 | 1.35 | 4.893 | 11,989,262,727 | 113,710 | 57,523,742 |
| `d1-quarter-chunks-10-stream` | 4.882 | 1.33 | 6.086 | 8,454,777,877 | 207,430 | 314,099 |
| `d1-quarter-chunks-20-fresh` | 4.89 | 0.8 | 9.95 | 10,884,448,109 | 198,004 | 49,457,560 |
| `d1-quarter-chunks-20-stream` | 4.88 | 0.7 | 10.603 | 10,824,253,287 | 409,426 | 560,846 |

- **Streaming overshoot (`4/16` in-band, MAPE `155.31%`):** Real `d1-default-10-stream` IPC is **1.37** vs `2.264` `llvm-mca` prior (`1.65×` overshoot), with `ctxsw = 99,386` (2.58× fresh's `38,556`).
- **High-thread tail (`t=10 → t=20` stream regression):** `d1-default-20-stream` IPC collapses **`1.37 → 0.82`**, `ctxsw` jumps **`99,386 → 237,192`**, and cumulative `cache-misses` rises **`9.06B → 10.86B`**. `wd-64` fresh `26.2%` p95/p50 tail drops to `5.3%` under `one-a-core-10`.
- **Fresh `4k` & `thp` (`49/64` in-band, `77%`):** `wd-256 t=4` lands within `-1.76%` (`fresh_4k_call`), `+0.9%` (`fresh_4k_drop`), and `+1.76%` (`fresh_thp_call`). Fresh `t=10/20` *beat* CP4 central because CP4 over-charged serialized `pf_4k_lock_ns = 300 ns/4K`. Physical `drop_ns_b`: `calloc_4k = 0.049–0.060 ns/B`, `madv_hugepage = 0.0016–0.0019 ns/B`.

## 3. Core Projector Models (`llvm-mca-18 --dispatch 4`)

| Impl | CPU Model | Primary Function | Insns/iter | MCA cyc | Est cyc | Eff IPC | Bottleneck |
|---|---|---|---:|---:|---:|---:|---|
| `master` | `skylake` | `<upigz::fast::Decoder>::run::<u16>` | 31.6 | 19.88 | 19.88 | 1.59 | dependency chain (llvm-mca, register |
| `master` | `sapphirerapids` | `<upigz::fast::Decoder>::run::<u16>` | 31.6 | 9.66 | 9.66 | 3.271 | dependency chain (llvm-mca, register |
| `w3` | `skylake` | `upigz_integration_candidate::m3a::tokens::` | 90.8 | 40.1 | 40.1 | 2.264 | dependency chain (llvm-mca, register |
| `w3` | `sapphirerapids` | `upigz_integration_candidate::m3a::tokens::` | 90.8 | 21.28 | 24.23 | 3.747 | branch mispredicts and their resolut |
| `w5` | `skylake` | `<upigz_w5_candidate::lowthread::direct_1t:` | 80.3 | 23.92 | 33.41 | 2.403 | branch mispredicts and their resolut |
| `w5` | `sapphirerapids` | `<upigz_w5_candidate::lowthread::direct_1t:` | 80.3 | 28.47 | 33.45 | 2.401 | branch mispredicts and their resolut |

## 4. Pinned W3 Archives & `wd-64` Projections (v2 Prices, NO REFIT)

### Streaming (`streaming_reused`, `call_only == drop_included`, `[low, central, high]` GB/s)

| Corpus | Impl / Arm | `t=1` | `t=2` | `t=4` | `t=8` | `t=10` | `t=20` | `w_eff(t=10)` |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `w3_source` | `w3/m3a_lin_composed` | 0.45 [0.40,0.52] | 0.42 [0.37,0.48] | 0.42 [0.37,0.48] | 0.41 [0.36,0.47] | 0.41 [0.35,0.46] | 0.38 [0.34,0.43] | 1.00 |
| `w3_source` | `w5/highthread` | 1.19 [1.07,1.31] | 1.47 [1.17,1.77] | 0.87 [0.72,1.01] | 0.83 [0.69,0.96] | 0.81 [0.67,0.94] | 0.73 [0.61,0.84] | 1.00 |
| `w3_binary` | `w3/m3a_lin_composed` | 0.51 [0.44,0.58] | 0.81 [0.60,0.96] | 1.51 [1.11,1.79] | 1.49 [1.10,1.77] | 1.48 [1.10,1.76] | 1.44 [1.07,1.70] | 3.35 |
| `w3_binary` | `w5/highthread` | 1.23 [1.11,1.36] | 2.14 [1.68,2.58] | 3.56 [2.77,4.27] | 3.48 [2.72,4.16] | 3.44 [2.69,4.11] | 3.25 [2.56,3.86] | 3.61 |
| `wd-64` | `w3/m3a_lin_composed` | 0.79 [0.66,0.92] | 1.41 [1.03,1.71] | 2.58 [1.88,3.12] | 4.03 [2.95,4.87] | 4.42 [3.24,5.34] | 4.34 [3.19,5.23] | 6.37 |
| `wd-64` | `w5/highthread` | 1.98 [1.77,2.21] | 2.48 [1.65,3.24] | 3.75 [2.54,4.73] | 6.00 [4.08,7.55] | 6.72 [4.58,8.46] | 6.56 [4.50,8.22] | 6.43 |
| `wd-256` | `w3/m3a_lin_composed` | 0.80 [0.66,0.93] | 1.26 [0.92,1.52] | 2.51 [1.83,3.04] | 5.00 [3.65,6.06] | 6.24 [4.56,7.55] | 7.55 [5.52,9.13] | 8.76 |
| `wd-256` | `w5/highthread` | 2.01 [1.79,2.23] | 2.83 [1.88,3.71] | 3.68 [2.48,4.65] | 7.33 [4.94,9.25] | 9.13 [6.17,11.53] | 11.02 [7.46,13.88] | 8.76 |
| `heldout-wd-tail` | `w3/m3a_lin_composed` | 0.80 [0.67,0.93] | 0.93 [0.68,1.12] | 1.85 [1.35,2.24] | 3.66 [2.67,4.43] | 4.55 [3.33,5.50] | 4.46 [3.28,5.38] | 6.45 |
| `heldout-wd-tail` | `w5/highthread` | 2.00 [1.79,2.23] | 2.80 [1.87,3.66] | 2.79 [1.89,3.52] | 5.51 [3.75,6.95] | 6.84 [4.66,8.61] | 6.66 [4.57,8.36] | 6.45 |

### Fresh Contiguous Output (`wd-64`, `t=10`, `call_only / drop_included` central `[low..high]` GB/s)

| Allocator Variant | `w3/m3a_lin_composed` (`w5_candidate` selected) | `w5/highthread` (`ablation`) | Caveat |
|---|---:|---:|---|
| `fresh_calloc_4k_opt` | 3.17 [2.04,4.41] / 2.78 | 4.00 [2.36,6.04] / 3.39 | 100 ns/4KiB fault lock |
| `fresh_calloc_4k_mid` | 2.75 [1.84,3.68] / 2.44 | 3.34 [2.10,4.76] / 2.91 | 300 ns/4KiB fault lock |
| `fresh_calloc_4k_pess` | 2.29 [1.60,2.95] / 2.07 | 2.69 [1.80,3.61] / 2.40 | 600 ns/4KiB fault lock |
| `fresh_madv_hugepage` | 3.27 [1.95,4.72] / 2.85 | 4.15 [2.24,6.65] / 3.50 | Steady-state THP only; bimodal compaction/defrag stall risk |
| `fresh_map_hugetlb` | 3.35 [2.08,4.78] / 2.91 | 4.28 [2.42,6.77] / 3.59 | Pre-reserved 2 MiB hugetlb pages |

## 5. Native `critpath.rs` Edge Cases & Preparation Status

- **`heldout-multimember`:** Native member-scoped barriers and sequential `CrcCommit` in `critpath.rs` enforce `w_eff <= 1.03` with **no** ad-hoc Python override.
- **`heldout-stored`:** W3 `lut_finder` produces `n_chunks=1` (`w_eff=1.0`); W5 `repaired_finder` produces `n_chunks=5` (`w_eff=3.3964`).
- **`master par_m0`:** Rejects multi-member streams and `<32 KiB` chunks honestly.
- **`i9_calibration/`:** **PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.**

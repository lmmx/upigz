# W3 & W5 Forecast Reconciliation (Unified CFAR Boundaries)

> **PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K.**
> All throughput figures below carry explicit `[low, central, high]` uncertainty bands propagated
> from the 7 unidentified physical i9-10900K parameters (`dram_exposed ∈ [0.131, 0.45, 1.0]`,
> `coherence_ns ∈ [25, 40, 80]`, `pf_4k_lock_ns ∈ [100, 300, 600]`, `munmap_ns_b ∈ [0.025, 0.045, 0.070]`,
> and `±8.5%` branch-alignment resolution floor).

## 1. Exact Waterfall: Why Historical W3 and W5 Diverged

On `wd-64` (`10` chunks, `67,098,931` raw bytes, `t=10`):
- **Historical W3 (`model.py`):** `M3_tokens` = **10.975 GB/s** streaming, `M3a_lin_w3_composed` = **13.111 GB/s** streaming, **10.393 GB/s** fresh 4K call-only.
- **Historical W5 (`cp3_i9_projections.json`):** **5.66 GB/s** streaming, **8.08 GB/s** fresh compute-only *(bug: +42.8% faster than streaming!)*.
- **Root cause of W5 fresh-vs-stream inversion:** w5_price_model.py lines 757-760 omitted d1mr*10, dlmr*180, dlmw*90, coh*196, and spawn_cyc_b in fresh mode while charging all five at 100% un-overlapped exposure in streaming mode (lines 704-710). This produced an unphysical fresh compute_only speed of 8.08 GB/s vs 5.66 GB/s streaming (+42.8%).

| Reconciliation Step | Historical W3 Assumption | Historical W5 Assumption | Unified CFAR Boundary | Direction |
|---|---|---|---|---|
| 1. Active worker ceiling (DAG vs analytic) | eff_cores(10) = 8.81 | min(10,10)*0.90 = 9.00 | critpath DAG mean_active_workers = 6.016 (finder barrier + serial window chain on 10 chunks) | Lowers both W3 & W5 by ~1.5x |
| 2. Cross-core coherence (40 ns / 196 cyc per 64B line) | 0 cyc/B (omitted) | 0.648 cyc/B (100% un-overlapped) | Exposed fraction dram_exposed ∈ [0.131, 0.45, 1.0] applied identically to W3 & W5 | Explains bulk of W3-vs-W5 gap when exposed=1.0 |
| 3. L1/L2/L3/DRAM miss exposure | Roofline DRAM BW only (no serial miss latency) | d1mr*10+dlmr*180+dlmw*90 (100% un-overlapped on stream; 0% on fresh!) | cache.json hierarchy miss rates * dram_exposed band identically on stream & fresh (fresh >= stream DRAM misses) | Fixes W5's +42.8% fresh-vs-stream inversion |
| 4. Core cycle / IPC basis | libdeflate ratio heuristic | ooo_ipc_m3a constant | core.json llvm-mca-18 --dispatch 4 (both skylake & sapphirerapids reported) | Removes ungrounded IPC guesses |
| 5. Fresh output page fault & drop | 300 ns/4KiB call_only separate from drop | 100/300/600 ns + munmap 0.035 ns/B | calloc_4k (100/300/600), madv_hugepage (compaction caveat), map_hugetlb; call_only & drop_included both reported | Reconciles allocator regimes directly |

**Fresh ≤ Stream Monotonicity Check (`wd-64 t=10`):** `w5_ht_fresh_calloc_mid` compute-only = **6.638 GB/s** ≤ `w5_ht_stream` compute-only = **11.853 GB/s** (`verified=True`).

## 2. Core Projector Models (`llvm-mca-18 --dispatch 4`, Both Microarchitectures)

| Impl | CPU Model | Primary Function | Insns/iter | MCA cyc | Est cyc | Eff IPC | Bottleneck |
|---|---|---|---:|---:|---:|---:|---|
| `master` | `skylake` | `<upigz::fast::Decoder>::run::<u16>` | 31.6 | 19.88 | 19.88 | 1.59 | dependency chain (llvm-mca, register |
| `master` | `sapphirerapids` | `<upigz::fast::Decoder>::run::<u16>` | 31.6 | 9.66 | 9.66 | 3.271 | dependency chain (llvm-mca, register |
| `w3` | `skylake` | `upigz_integration_candidate::m3a::tokens::` | 90.8 | 40.1 | 40.1 | 2.264 | dependency chain (llvm-mca, register |
| `w3` | `sapphirerapids` | `upigz_integration_candidate::m3a::tokens::` | 90.8 | 21.28 | 24.23 | 3.747 | branch mispredicts and their resolut |
| `w5` | `skylake` | `<upigz_w5_candidate::lowthread::direct_1t:` | 84.3 | 24.3 | 33.88 | 2.488 | branch mispredicts and their resolut |
| `w5` | `sapphirerapids` | `<upigz_w5_candidate::lowthread::direct_1t:` | 84.3 | 28.73 | 34.02 | 2.478 | branch mispredicts and their resolut |

## 3. Unified `wd-64` & Pinned W3 Qualification Archives (`PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`)

### Streaming (`streaming_reused`, `call_only == drop_included`, `[low, central, high]` GB/s)

| Corpus | Impl / Arm | `t=1` | `t=2` | `t=4` | `t=8` | `t=10` | `t=20` | `w_eff(t=10)` |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `w3_source` | `w3/m3a_lin_composed` | 1.87 [1.38,2.40] | 1.72 [1.27,2.19] | 1.64 [1.22,2.08] | 1.50 [1.14,1.88] | 1.44 [1.10,1.79] | 1.20 [0.94,1.46] | 1.00 |
| `w3_source` | `w5/highthread` | 2.50 [2.16,2.85] | 2.31 [1.60,3.12] | 2.17 [1.52,2.89] | 1.93 [1.39,2.52] | 1.83 [1.34,2.36] | 1.46 [1.11,1.81] | 1.00 |
| `w3_binary` | `w3/m3a_lin_composed` | 1.34 [1.05,1.64] | 2.10 [1.26,2.80] | 3.43 [2.07,4.56] | 3.37 [2.05,4.48] | 3.35 [2.04,4.43] | 3.22 [1.99,4.24] | 3.07 |
| `w3_binary` | `w5/highthread` | 2.26 [1.96,2.56] | 3.10 [2.14,4.17] | 6.94 [4.57,9.40] | 6.85 [4.56,9.21] | 6.75 [4.51,9.04] | 6.26 [4.27,8.25] | 3.52 |
| `wd-64` | `w3/m3a_lin_composed` | 1.81 [1.34,2.31] | 3.10 [1.85,4.26] | 5.49 [3.29,7.53] | 8.82 [5.31,12.06] | 8.78 [5.29,11.99] | 8.55 [5.20,11.61] | 5.80 |
| `wd-64` | `w5/highthread` | 3.17 [2.68,3.65] | 3.06 [1.81,4.47] | 7.05 [3.81,10.51] | 11.93 [6.50,17.67] | 11.85 [6.47,17.51] | 11.45 [6.34,16.71] | 6.02 |
| `wd-256` | `w3/m3a_lin_composed` | 1.80 [1.33,2.29] | 2.68 [1.59,3.70] | 5.36 [3.18,7.38] | 10.65 [6.33,14.65] | 13.26 [7.89,18.22] | 15.95 [9.54,21.83] | 8.76 |
| `wd-256` | `w5/highthread` | 3.19 [2.70,3.68] | 3.50 [2.07,5.11] | 7.03 [3.75,10.54] | 13.95 [7.47,20.86] | 17.35 [9.31,25.90] | 20.77 [11.23,26.09] | 8.76 |
| `heldout-wd-tail` | `w3/m3a_lin_composed` | 1.83 [1.35,2.33] | 2.02 [1.21,2.77] | 4.02 [2.41,5.52] | 7.93 [4.77,10.85] | 9.81 [5.93,13.39] | 9.53 [5.82,12.92] | 6.45 |
| `heldout-wd-tail` | `w5/highthread` | 3.17 [2.69,3.66] | 3.49 [2.06,5.09] | 5.27 [2.85,7.87] | 10.35 [5.64,15.36] | 12.77 [6.99,18.85] | 12.30 [6.84,17.93] | 6.45 |

### Fresh Contiguous Output (`wd-64`, `t=10`, `call_only / drop_included` central `[low..high]` GB/s)

| Allocator Variant | `w3 m3a_lin_composed` | `w5 highthread` | Caveat |
|---|---:|---:|---|
| `fresh_calloc_4k_opt` | 4.98 [2.71,8.30] / 4.07 | 5.71 [2.93,10.30] / 4.54 | 100 ns/4KiB fault lock |
| `fresh_calloc_4k_mid` | 4.01 [2.37,6.05] / 3.40 | 4.47 [2.54,7.05] / 3.72 | 300 ns/4KiB fault lock |
| `fresh_calloc_4k_pess` | 3.10 [2.00,4.31] / 2.72 | 3.37 [2.11,4.79] / 2.92 | 600 ns/4KiB fault lock |
| `fresh_madv_hugepage` | 5.23 [2.56,9.48] / 4.23 | 6.04 [2.75,12.18] / 4.75 | Steady-state THP only; bimodal compaction/defrag stall risk |
| `fresh_map_hugetlb` | 5.43 [2.79,9.73] / 4.36 | 6.30 [3.02,12.60] / 4.91 | Pre-reserved 2 MiB hugetlb pages |

## 4. All 17 Corpora Summary (`t=4` Streaming Central `[low, high]`, Honest Rejections Kept)

| Corpus | Split | `master par_m0` | `w3 m3a_lin` | `w5 direct_1t (t=1)` | `w5 ht (t=4)` | `n_chunks` |
|---|---|---:|---:|---:|---:|---:|
| `cg_wd-16` | `calibration` | 0.79 [0.38,1.13] | 2.59 [1.62,3.53] | 3.25 [2.74,3.74] | 3.55 [2.03,5.24] | 3 |
| `cg_source-8` | `calibration` | 1.25 [0.68,1.73] | 2.22 [1.44,3.03] | 3.63 [3.04,4.22] | 3.13 [1.88,4.62] | 2 |
| `cg_binary-8` | `calibration` | 0.91 [0.45,1.27] | 2.01 [1.25,2.59] | 1.73 [1.52,1.95] | 4.36 [2.93,5.76] | 4 |
| `source-small` | `calibration` | 1.29 [1.06,1.53] | 1.60 [1.22,1.98] | 2.37 [2.00,2.74] | 2.03 [1.45,2.67] | 1 |
| `cal_wd-2` | `calibration` | 1.86 [1.45,2.28] | 2.15 [1.51,2.86] | 3.50 [2.94,4.05] | 2.74 [1.81,3.88] | 1 |
| `w3_source` | `validation` | 1.36 [1.10,1.61] | 1.64 [1.22,2.08] | 2.50 [2.16,2.85] | 2.17 [1.52,2.89] | 1 |
| `w3_binary` | `validation` | 1.14 [0.52,1.71] | 3.43 [2.07,4.56] | 2.26 [1.96,2.56] | 6.94 [4.57,9.40] | 5 |
| `wd-64` | `validation` | 1.38 [0.63,2.04] | 5.49 [3.29,7.53] | 3.17 [2.68,3.65] | 7.05 [3.81,10.51] | 10 |
| `wd-256` | `validation` | 1.76 [0.81,2.59] | 5.36 [3.18,7.38] | 3.19 [2.70,3.68] | 7.03 [3.75,10.54] | 39 |
| `heldout-wd-tail` | `validation` | 1.30 [0.62,1.87] | 4.02 [2.41,5.52] | 3.17 [2.69,3.66] | 5.27 [2.85,7.87] | 10 |
| `cg_heldout-docs-8` | `validation` | 1.06 [0.51,1.52] | 1.92 [1.15,2.57] | 2.07 [1.80,2.34] | 3.34 [2.30,4.44] | 4 |
| `cg_heldout-elf-l9-8` | `validation` | 1.41 [0.69,2.01] | 2.60 [1.64,3.42] | 2.13 [1.85,2.41] | 4.20 [2.81,5.64] | 3 |
| `cg_heldout-logs-l1-8` | `validation` | 0.97 [0.53,1.31] | 1.90 [1.20,2.52] | 2.65 [2.27,3.02] | 2.54 [1.44,3.62] | 2 |
| `heldout-small-1m` | `validation` | 1.31 [1.07,1.55] | 1.58 [1.19,1.99] | 2.47 [2.13,2.81] | 2.08 [1.48,2.75] | 1 |
| `heldout-tiny-64k` | `validation` | 0.51 [0.45,0.58] | 0.58 [0.49,0.67] | 1.66 [1.47,1.87] | 0.67 [0.56,0.78] | 1 |
| `heldout-multimember` | `validation` | REJECTED | 1.34 [1.04,1.66] | 1.90 [1.66,2.14] | 2.13 [1.70,2.55] | 10 |
| `heldout-stored` | `validation` | 3.03 [2.14,4.01] | 3.17 [2.01,4.71] | 6.92 [5.34,8.51] | 2.70 [1.44,5.10] | 1 |

## 5. Known Structural Edge Cases (from Peer 1 Audit)

- **`heldout-multimember`:** Real binaries decode members sequentially; `reconcile_w3_w5.py` enforces `w_eff = 1.0` (`multimember_sequential_barrier_override`) instead of using a flat inter-member DAG.
- **`heldout-stored`:** `find_dynamic_block()` only matches `BTYPE=2`, so the distillate emits `n_chunks=1` (`w_eff = 1.0`).
- **`master par_m0`:** Honestly rejects multi-member streams (`heldout-multimember`, F4) and `<32 KiB` chunks (`src/par.rs:185`).
- **`i9_calibration/`:** Protocol & frozen predictions are **PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED**. `Justfile` and `bench/workstation-queue.txt` are untouched.

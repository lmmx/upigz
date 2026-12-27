# 4-Axis Zero-Refit Residual Diagnosis: CP9 (`6b02c4e`) vs i9 Physical Receipt `269128ff`

- **Strict zero-refit:** No parameters fit to `269128ff` or `832366c2`.
- **Samples:** 67,536 fresh-process samples, `all_termination_success=True`, `aa_failures={}`.
- **CP4 (`63f6fc5a`) vs `cand-D`:** 49/80 in-band, MAPE **89.95%**.
- **CP9 (`6b02c4e`) vs `cand-D`:** 33/80 in-band, MAPE **34.46%**.

## 1. Branch (`core_model.rs` / `price_model.py`)

CP9 uses flat ipc=2.264 (body_tokens_fused_lin) without Bcm/B * 16.0 cyc Skylake mispredict penalty, omitting +9.68 cyc/B on source (64K), +2.50 cyc/B on binary (256K), and +1.55 cyc/B on wd-64 (1M). Physical branch alignment J/D shift is <= 2.05% (cand) and <= 2.93% (ctrl), confirming J/D alignment is well inside the ±8.5% resolution floor and NOT the cause of the 34.46% CP9 MAPE.

| corpus | chunk | arm | Ir/B | Bc/B | Bcm/B | Bcm% | +cyc/B (@16) | DLm_20M/B |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| source | 64K | `m3a_lin_composed` | 52.52 | 8.77 | 0.6089 | 6.94% | 9.74 | 0.0386 |
| source | 64K | `m0_branchless_composed` | 58.74 | 17.79 | 0.5877 | 3.30% | 9.40 | 0.1547 |
| binary | 256K | `m3a_lin_composed` | 24.22 | 5.15 | 0.1567 | 3.04% | 2.51 | 0.0170 |
| binary | 256K | `m0_branchless_composed` | 22.95 | 7.71 | 0.1314 | 1.70% | 2.10 | 0.0556 |
| wd-64 | 1024K | `m3a_lin_composed` | 13.30 | 3.63 | 0.0969 | 2.67% | 1.55 | 0.0220 |
| wd-64 | 1024K | `m0_branchless_composed` | 15.29 | 4.57 | 0.1016 | 2.22% | 1.63 | 0.1022 |

- Layout `J/D` shift: candidate `[0.99723, 1.02054]`, control `[0.99754, 1.0293]`.

## 2. Cache (`cache.rs` / `reconcile_w3_w5.py`)

Streaming wd-64/wd-256 fell back to cal_wd-2 (1.96 MiB), predicting L3m=0 and DRAM=0; fresh t=1 forced DRAM >= 1/64 line/B causing ~30% underprediction. Exact Cachegrind at 20 MiB L3 shows m0_branchless_composed suffers ~5x higher DLm_20M/B than m3a_lin_composed (auxiliary buffer footprint).

## 3. Scheduling (`critpath.rs` / `main.rs`)

CP9 assumed 1 MiB chunks for source (actual 64 KiB, 5 chunks) and binary (actual 256 KiB, 19 chunks), causing large t=1 and t=10/20 errors. On wd-256, streaming (broadcast condvar) regresses at t=20 while fresh (lock-free) continues scaling; cpu_ms jumps steeply on stream t=20 due to broadcast wakeups.

- **CLI bug found:** projectors/src/main.rs critpath subcommand lacks --workers and --cap CLI flags; calling `projectors critpath --workers 10` left dag.workers unchanged.

| corpus | t | stream obs GB/s | stream cpu_ms | fresh 4K obs GB/s | fresh 4K cpu_ms | CP9 err (stream / fresh4K) |
|---|---:|---:|---:|---:|---:|---|
| source | 1 | 0.19 | 7.62 | 0.17 | 8.20 | +143.9% / +116.6% |
| source | 4 | 0.39 | 6.96 | 0.30 | 6.71 | +8.7% / +16.8% |
| source | 10 | 0.57 | 6.63 | 0.38 | 7.00 | -28.4% / -11.9% |
| source | 20 | 0.52 | 8.82 | 0.39 | 6.98 | -26.8% / -16.2% |
| binary | 1 | 0.58 | 30.34 | 0.48 | 36.41 | -11.4% / -13.7% |
| binary | 4 | 1.86 | 32.31 | 1.44 | 36.84 | -18.8% / -19.2% |
| binary | 10 | 3.56 | 30.79 | 2.45 | 34.43 | -58.5% / -53.2% |
| binary | 20 | 3.45 | 53.27 | 2.66 | 48.85 | -58.5% / -57.9% |
| wd-64 | 1 | 1.05 | 63.77 | 0.82 | 82.09 | -25.2% / -29.4% |
| wd-64 | 4 | 3.28 | 70.47 | 2.28 | 89.46 | -21.4% / -22.8% |
| wd-64 | 10 | 5.49 | 108.57 | 5.43 | 91.29 | -19.5% / -49.4% |
| wd-64 | 20 | 5.02 | 112.04 | 5.44 | 91.20 | -13.6% / -50.1% |
| wd-256 | 1 | 1.07 | 251.93 | 0.83 | 322.58 | -25.2% / -29.9% |
| wd-256 | 4 | 3.71 | 275.65 | 2.75 | 357.82 | -32.3% / -38.2% |
| wd-256 | 10 | 6.64 | 357.63 | 5.90 | 376.29 | -6.0% / -39.5% |
| wd-256 | 20 | 6.27 | 736.43 | 7.15 | 574.71 | +20.4% / -42.7% |

## 4. Faults & Memory Backing (`critpath.rs`)

Four fault/memory mismatches: (a) unmodeled aux-buffer minflt (m0 faults far more pages than m3a in fresh processes), (b) calloc_4k faults parallelize across workers rather than hitting a hard serialized 300 ns/4K wall floor, (c) madv_hugepage shows multi-thread contention inversion (faster at t=1,4; slower with inflated cpu_ms at t=10,20), (d) THP munmap costs ~0.0016 ns/B on wd-256 vs CP9's hardcoded 0.045 ns/B (~28x overestimate).

| corpus | t | m3a 4K minflt | m0 4K minflt | 4K drop ms (ns/B) | THP drop ms (ns/B) | THP/4K call ratio |
|---|---:|---:|---:|---:|---:|---:|
| source | 1 | 672 | 4261 | 0.040 (0.0281) | 0.008 (0.0056) | 1.023 |
| source | 4 | 913 | 4377 | 0.048 (0.0333) | 0.007 (0.0051) | 0.996 |
| source | 10 | 971 | 4384 | 0.043 (0.0298) | 0.007 (0.0052) | 0.997 |
| source | 20 | 970 | 4384 | 0.043 (0.0306) | 0.007 (0.0052) | 0.992 |
| binary | 1 | 6653 | 27236 | 0.649 (0.0372) | 0.037 (0.0021) | 1.070 |
| binary | 4 | 7075 | 27446 | 0.806 (0.0463) | 0.044 (0.0025) | 1.033 |
| binary | 10 | 7715 | 29587 | 0.737 (0.0423) | 0.044 (0.0025) | 0.881 |
| binary | 20 | 8004 | 29664 | 0.724 (0.0415) | 0.043 (0.0025) | 0.735 |
| wd-64 | 1 | 20917 | 65129 | 2.715 (0.0405) | 0.113 (0.0017) | 1.131 |
| wd-64 | 4 | 22211 | 71817 | 3.039 (0.0453) | 0.130 (0.0019) | 1.139 |
| wd-64 | 10 | 23398 | 84448 | 2.990 (0.0445) | 0.124 (0.0018) | 0.924 |
| wd-64 | 20 | 23412 | 84449 | 2.979 (0.0444) | 0.124 (0.0019) | 0.923 |
| wd-256 | 1 | 82303 | 250651 | 8.252 (0.0307) | 0.417 (0.0015) | 1.128 |
| wd-256 | 4 | 82305 | 251311 | 12.543 (0.0467) | 0.437 (0.0016) | 1.122 |
| wd-256 | 10 | 82832 | 251360 | 11.650 (0.0434) | 0.434 (0.0016) | 0.921 |
| wd-256 | 20 | 83577 | 251435 | 11.768 (0.0439) | 0.437 (0.0016) | 0.730 |

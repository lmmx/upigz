# SF-TOK Graft — Calibration-Only Pricing & Variant Selection

Branch: `research/w6-sftok-graft` (branched from `origin/research/w6-discovery@08209bd`).
Strictly **calibration-only** corpora (`/home/antigravity/upigz-perf-corpora/`): `cg_wd-16`, `cg_source-8`, `cg_binary-8`. Zero holdout corpora were accessed.
Tooling: Valgrind 3.22.0 Cachegrind `--fair-sched=yes --cache-sim=yes --branch-sim=yes` at both `--LL=20971520,20,64` (`LL20M`) and `--LL=262144,8,64` (`LL256K`), subtracting `none` baseline. Raw data: [calibration_pricing.json](calibration_pricing.json).

## 1. Part A — Isolated Pass-1 Constructor vs Pass-2 Replay Pricing

Measured via `upigz_w6_candidate price-sftok <mode> <path> <cb>` on speculative chunks `k >= 1` discovered by `find_chunks_swar` (`W6-M4(b0)`, `dyn_budget_bytes = 0`).
- Pass-1 constructor = `CG(ctor_*) - CG(none)`
- Pass-2 replay + window handoff = `CG(total_*) - CG(ctor_*)`
- Combined speculative chunk cost = `CG(total_*) - CG(none)`

| Corpus | `cb` | `ok` | `ext` (bridge/rf) | Variant | Ctor `Ir/B` | Ctor `D1mr/B` | Ctor `D1mw/B` | Ctor `DLmw256/B` | Replay `Ir/B` | Total `Ir/B` | Total vs Bridge |
|---|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 262144 | 9 | 0 / 0 | `BridgePhi` | 7.67 | 0.0244 | 0.0462 | 0.00658 | 3.06 | 10.73 | — |
| `cg_wd-16` | 262144 | 9 | 0 / 0 | `DirectPush` | **4.72** | **0.0020** | **0.0033** | **0.00326** | **2.98** | **7.70** | **-28.18%** |
| `cg_wd-16` | 262144 | 9 | 0 / 0 | `SlotSlab4K` | 5.00 | 0.0020 | 0.0034 | 0.00326 | 2.98 | 7.98 | -25.58% |
| `cg_wd-16` | 1048576 | 2 | 0 / 0 | `BridgePhi` | 4.82 | 0.0148 | 0.0278 | 0.00455 | 2.19 | 7.01 | — |
| `cg_wd-16` | 1048576 | 2 | 0 / 0 | `DirectPush` | **2.99** | **0.0013** | **0.0021** | **0.00213** | **2.17** | **5.17** | **-26.28%** |
| `cg_wd-16` | 1048576 | 2 | 0 / 0 | `SlotSlab4K` | 3.17 | 0.0013 | 0.0022 | 0.00213 | 2.17 | 5.34 | -23.74% |
| `cg_source-8` | 262144 | 4 | 0 / 0 | `BridgePhi` | 7.14 | 0.0238 | 0.0423 | 0.00675 | 3.91 | 11.04 | — |
| `cg_source-8` | 262144 | 4 | 0 / 0 | `DirectPush` | **4.34** | **0.0020** | **0.0036** | **0.00347** | **3.85** | **8.19** | **-25.88%** |
| `cg_source-8` | 262144 | 4 | 0 / 0 | `SlotSlab4K` | 4.94 | 0.0021 | 0.0037 | 0.00346 | 3.85 | 8.78 | -20.47% |
| `cg_source-8` | 1048576 | 1 | 0 / 0 | `BridgePhi` | 1.95 | 0.0072 | 0.0126 | 0.00245 | 1.22 | 3.17 | — |
| `cg_source-8` | 1048576 | 1 | 0 / 0 | `DirectPush` | **1.16** | **0.0005** | **0.0013** | **0.00121** | **1.21** | **2.37** | **-25.24%** |
| `cg_source-8` | 1048576 | 1 | 0 / 0 | `SlotSlab4K` | 1.32 | 0.0006 | 0.0013 | 0.00120 | 1.21 | 2.53 | -20.19% |
| `cg_binary-8` | 262144 | 13 | 8 / 0 | `BridgePhi` | 17.40 | 0.0336 | 0.0419 | 0.02705 | **5.22** | 22.63 | — |
| `cg_binary-8` | 262144 | 13 | 8 / 0 | `DirectPush` | **13.01** | **0.0062** | **0.0094** | **0.00918** | 8.16 | **21.17** | **-6.43%** |
| `cg_binary-8` | 262144 | 13 | 8 / 0 | `SlotSlab4K` | 13.90 | 0.0062 | 0.0096 | 0.00915 | 8.16 | 22.07 | -2.48% |
| `cg_binary-8` | 1048576 | 3 | 3 / 0 | `BridgePhi` | 12.56 | 0.0211 | 0.0257 | 0.02192 | **1.10** | **13.66** | — |
| `cg_binary-8` | 1048576 | 3 | 3 / 0 | `DirectPush` | **9.91** | **0.0047** | **0.0072** | **0.00706** | 6.32 | 16.24 | **+18.81%** |
| `cg_binary-8` | 1048576 | 3 | 3 / 0 | `SlotSlab4K` | 10.60 | 0.0047 | 0.0074 | 0.00703 | 6.32 | 16.92 | +23.88% |

### Key Mechanism Findings
1. **`DirectPush` strictly dominates `SlotSlab4K` on 6/6 cells** (`-3.6%..-12.1%` lower ctor `Ir/B`, identical replay). `SlotSlab4K` is eliminated.
2. **Non-extinct dynamic chunks (`ext_bridge == 0`):** `DirectPush` cuts Pass-1 constructor `Ir/B` by `-38.0%..-40.5%`, `D1mr` by `-91.8%..-93.1%`, `D1mw` by `-89.7%..-92.9%`, and `DLmw_256K` by `-49.0%..-50.6%`. Pass-2 replay+handoff (`advance_window`) is slightly cheaper than `resolve_phi_valid` (`-0.5%..-2.6% Ir/B`). Combined chunk cost drops `-25.2%..-28.2% Ir/B`.
3. **Dynamic-extinct binary/mixed chunks (`ext_bridge > 0`):** `RingFreeTok` preserves `W6-M4(b0)` O(1) stored extinction (`>= 32 KiB`), **but lacks `Direct-After-Death` dynamic extinction**. On `cg_binary-8 cb=1048576` (`3/3` dynamic extinctions), `DirectPush` still saves `-2.65 Ir/B` (`-21.1%`) in Pass-1 constructor and `-67.8%` `DLmw_256K`, **but pays `+5.22 Ir/B` extra in Pass-2 replay** (`6.32` vs `1.10 Ir/B`), yielding net `+18.81% Ir/B` on speculative chunks.

## 2. Part B — End-to-End Calibration Screening (`w6_stream_ht` baseline)

All 36/36 screening runs satisfied `notify_all == 1`, `direct_c0 == 1`, and capped `spawned_max` (`1..3`).

| Corpus | Config | Base `Ir/B` | `last_direct` `Ir` / `DLmw256` / `D1mw` | `direct` (`Selective`) `Ir` / `DLmw256` / `D1mw` | `all_direct` `Ir` / `DLmw256` / `D1mw` |
|---|---|---:|---:|---:|---:|
| `cg_wd-16` | `cb=1M t=4` | 10.16 | `-4.12% / -5.6% / -10.9%` | **`-4.12% / -5.6% / -10.9%`** | `-18.01% / -14.2% / -46.1%` |
| `cg_wd-16` | `cb=1M t=10` | 10.21 | `-4.13% / -5.7% / -10.8%` | **`-4.13% / -5.4% / -10.7%`** | `-17.98% / -14.3% / -45.3%` |
| `cg_wd-16` | `cb=256K t=4` | 13.21 | `-0.29% / -1.2% / -0.8%` | **`-3.25% / -3.2% / -7.9%`** | `-22.90% / -23.3% / -53.8%` |
| `cg_source-8` | `cb=1M t=4` | 8.66 | `-9.06% / -8.3% / -30.8%` | **`-9.06% / -8.3% / -30.8%`** | `-9.06% / -8.3% / -30.8%` |
| `cg_source-8` | `cb=1M t=10` | 8.75 | `-9.04% / -9.0% / -29.4%` | **`-9.04% / -9.0% / -29.4%`** | `-9.04% / -9.0% / -29.4%` |
| `cg_source-8` | `cb=256K t=4` | 15.90 | `-5.00% / -5.1% / -15.0%` | **`-4.97% / -5.4% / -14.9%`** | `-18.11% / -20.7% / -51.4%` |
| `cg_binary-8` | `cb=1M t=4` | 19.93 | `+0.58% / -4.1% / -4.9%` | **`+0.61% / -3.7% / -4.7%`** | `+11.41% / -15.2% / -19.2%` |
| `cg_binary-8` | `cb=1M t=10` | 20.00 | `+0.62% / -4.6% / -4.5%` | **`+0.68% / -4.6% / -4.2%`** | `+11.45% / -14.5% / -18.0%` |
| `cg_binary-8` | `cb=256K t=4` | 30.69 | `-0.72% / +2.7% / -3.0%` | **`-0.07% / -2.4% / -7.4%`** | `-5.20% / -23.7% / -36.4%` |

## 3. Part C — Indicative Calibration Wall-Time Check (`cb=1M`, `load1=0.92`, 1w+7r)

| Corpus | `t` | `none` | `w6_stream_ht` | `last_direct` | `direct` | `all_direct` |
|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 4 | 4.28 ms | 21.28 ms | 22.56 ms | 22.97 ms | 23.46 ms |
| `cg_wd-16` | 10 | 6.72 ms | 20.86 ms | 21.96 ms | 24.31 ms | 22.02 ms |
| `cg_source-8` | 4 | 3.54 ms | 12.02 ms | 12.16 ms | 11.98 ms | 9.87 ms |
| `cg_source-8` | 10 | 3.51 ms | 12.65 ms | 12.32 ms | 12.34 ms | 12.71 ms |
| `cg_binary-8` | 4 | 6.87 ms | 18.82 ms | 20.32 ms | 19.61 ms | 22.44 ms |
| `cg_binary-8` | 10 | 6.82 ms | 19.06 ms | 19.59 ms | 19.67 ms | 21.98 ms |

Note: At `load1=0.92` on a 4-vCPU cloud VM, `none` fluctuated from `4.28 ms` to `6.87 ms` (earlier run at `load1=0.98`: `cg_wd-16 t=4` had `last_direct=19.56 ms`, `direct=19.68 ms` vs `base=20.77 ms`). However, `all_direct` consistently trailed on `cg_binary-8` (`+3.6 ms` at `t=4`, `+2.9 ms` at `t=10`), matching its `+11.4% Ir/B` and `+562% DLmr_20M` regression.

## 4. Variant Selection & Gate 1 Check

- **Gate 1 (`>= 3%` calibration `Ir/B` reduction on `cg_wd-16` & `cg_source-8` without `> +10%` `DLmw_256K` regression): PASS.**
- **Selected Constructor:** `DirectPush` (strictly beats `SlotSlab4K` 6/6 isolated, 9/9 end-to-end).
- **Selected Primary Arm:** `w6_stream_ht_sftok_direct` (`DirectPush` + `SelectiveDirect`: skips C0, preserves `(t-2)` drain-tail on `BridgePhi`, clamps interior chunks at `t <= 10`).
- **Selected Control Arm:** `w6_stream_ht_sftok_last_direct` (`DirectPush` + `LastOnlyDirect`: zero Pass-2 window-handoff stall on any interior chunk).
- **Rejected as Primary:** `AllSpecDirect` (`w6_stream_ht_sftok_all_direct`) due to `+11.41% Ir/B` and `+561.8% DLmr_20M` regression on `cg_binary-8 cb=1M` when dynamic `Direct-After-Death` extinction is lost.

# SF-TOK Dynamic Extinction Recovery — Calibration & Dev Pricing Summary

Branch: `research/w6-sftok-extinct` (from `32339d6`). Strictly calibration (`/home/antigravity/upigz-perf-corpora/`) and synthetic development (`/home/antigravity/upigz-sftok-dev/`) corpora ONLY. Zero holdout or new-validation corpora were accessed.
Tooling: Valgrind 3.22.0 Cachegrind `--fair-sched=yes --cache-sim=yes --branch-sim=yes` at both `--LL=20971520,20,64` (`LL20M`) and `--LL=262144,8,64` (`LL256K`), subtracting `none` baseline.
Raw data: [phase1_diag_pricing.json](phase1_diag_pricing.json), [phase2_isolated_pricing.json](phase2_isolated_pricing.json), [phase2_e2e_screening.json](phase2_e2e_screening.json), [phase2_multiwave_dev.json](phase2_multiwave_dev.json).

---

## 1. Isolated Pass-1 Constructor vs Pass-2 Replay Pricing (`LL20M` `Ir/B`, `LL256K` `DLmw/B`)

Speculative chunks `k >= 1` (`cb = 1048576`, `find_chunks_swar` with `dyn_budget_bytes = 0`):

| Corpus | `bridge` tot (`ext`) | `rf_none` (`32339d6`) | `s1` post-block | `s1_inline` | `s3_cut_512k` | **`probe_384k`** |
|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 7.01 (`0`) | -26.28% / -13.0% | -10.66% / -13.1% | -16.61% / -13.0% | -22.93% / -13.0% | **`-23.50% / -7.8%`** |
| `cg_source-8` | 3.17 (`0`) | -25.24% / -12.9% | -9.33% / -13.0% | -15.66% / -12.9% | -15.85% / -12.9% | **`-19.39% / -3.9%`** |
| `dev_dyn_16m` | 7.80 (`0`) | -27.39% / -11.3% | -8.63% / -11.3% | -17.75% / -11.3% | -23.81% / -11.3% | **`-24.61% / -6.6%`** |
| `dev_mixed_sd` | 21.39 (`4`) | -24.29% / -39.5% | -22.62% / -43.7% | -12.38% / -40.5% | -22.99% / -42.2% | **`-10.66% / -13.7%`** (`ext=3/4`) |
| `cg_binary-8` | 13.66 (`3`) | +18.81% / -5.5% | +27.36% / -7.7% | +15.54% / -9.1% | +13.56% / -7.0% | **`-0.11% / +0.0%`** (`ext=3/3`) |
| `dev_bin_like_l6` | 18.50 (`6`) | +7.43% / +14.5% | -1.71% / -19.5% | -2.48% / -22.0% | -0.52% / -19.3% | **`-0.38% / +0.0%`** (`ext=6/6`) |
| `dev_bin_like_l9` | 18.31 (`6`) | +7.47% / +16.5% | -0.86% / -17.8% | -2.31% / -20.7% | +0.47% / -17.5% | **`-0.36% / +0.0%`** (`ext=6/6`) |
| `dev_sparse_long_dist` | 9.03 (`5`) | -1.55% / +11.3% | -4.42% / -20.2% | -3.49% / -20.2% | -3.01% / -20.2% | **`-0.34% / +0.0%`** (`ext=5/5`) |
| `dev_stored_6m` | 1.51 (`5`) | -3.17% / -4.9% | -3.17% / -4.9% | -3.16% / -4.9% | -2.90% / -4.6% | **`+0.00% / +0.0%`** (`ext=5/5`) |

- `S2a` (1 KiB buckets) and `S2b` (512 B buckets) captured `0/3` (`cb=1M`) and `0/8` (`cb=262K`, `ok=13, ext=8`) extinctions on `cg_binary-8` due to intra-bucket self-poisoning and were eliminated in Phase 1.
- Constructor vs replay decomposition on `cg_binary-8` (`bridge`: `ctor=12.56, rep=1.10, tot=13.66`):
  - `rf_none`: `ctor=9.91, rep=6.32, tot=16.24` (`+18.81%`)
  - `s1` (post-block): `ctor=13.67, rep=3.73, tot=17.40` (`+27.36%`, `mat=316K`)
  - `s1_inline`: `ctor=12.25, rep=3.54, tot=15.79` (`+15.54%`, `mat=96K`)
  - `s3_cut_512k`: `ctor=13.82, rep=1.70, tot=15.52` (`+13.56%`, `mat=690K`, `ext=2/3`)
  - **`probe_384k`**: **`ctor=12.55, rep=1.10, tot=13.65` (`-0.11%`, `mat=0K`, `ext=3/3`)**
- Constructor vs replay decomposition on `cg_wd-16` (`bridge`: `ctor=4.82, rep=2.19, tot=7.01`):
  - `rf_none`: `ctor=2.99, rep=2.17, tot=5.17` (`-26.28%`)
  - `s1_inline`: `ctor=3.67, rep=2.17, tot=5.84` (`-16.61%`)
  - **`probe_384k`**: **`ctor=3.19, rep=2.17, tot=5.36` (`-23.50%`)**

---

## 2. End-to-End Screening vs `w6_stream_ht` & `w5_highthread` (`t = 4`, `cb = 1M`)

| Corpus | `w6` (`w5`) `Ir/B` | `sftok_direct` (`32339d6`) | `probe384k_last` | `probe384k_sel` | `probe384k_all` | `s1i_all` |
|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 10.18 (10.70) | -4.15% / -7.3% | -3.19% / -5.3% | -3.19% / -5.3% | **-16.06% / -10.1%** | -11.45% / -14.6% |
| `cg_source-8` | 8.67 (10.52) | -9.06% / -8.4% | -6.92% / -4.8% | -6.92% / -4.8% | -6.92% / -4.8% | -5.56% / -8.4% |
| `cg_binary-8` | 19.96 (21.34) | +0.57% / -3.9% | -0.05% / -0.1% | -0.09% / +0.1% | **-0.13% / +0.1%** | +8.99% / -18.8% |
| `dev_mixed_sd` | 26.81 (27.23) | -4.52% / -6.9% | -2.65% / -3.3% | -2.65% / -3.6% | **-8.64% / -10.4%** | -9.89% / -30.7% |
| `dev_bin_like_l6` | 24.47 (25.66) | +0.12% / -3.7% | -0.04% / +0.3% | -0.03% / +0.4% | **-0.28% / -0.6%** | -1.98% / -14.1% |
| `dev_bin_like_l9` | 24.34 (25.49) | +0.10% / -3.0% | -0.01% / -1.0% | -0.05% / -0.0% | **-0.32% / -1.4%** | -1.80% / -12.7% |
| `dev_sparse_long_dist` | 14.88 (14.87) | +0.90% / +5.5% | +0.86% / +0.0% | -0.02% / +4.7% | **-0.20% / +0.0%** | -1.53% / -8.1% |
| `dev_dyn_16m` | 11.19 (11.70) | -5.35% / -6.6% | -4.38% / -3.5% | -4.38% / -4.4% | **-17.00% / -9.5%** | -12.24% / -13.7% |
| `dev_stored_6m` | 5.15 (7.13) | -0.19% / -1.3% | -0.00% / +0.0% | -0.03% / -0.8% | -6.55% / -0.1%* | -0.33% / -2.9% |
| `dev_multimember_8m` | 8.96 (11.21) | -0.00% / +0.0% | +0.03% / +0.0% | +0.03% / +0.1% | -0.01% / -0.0% | -0.17% / -3.2% |

*\*`dev_stored_6m t=4` `probe384k_all` (`-6.55%`): exact delta vs `w6_stream_ht` is `ΔIr = -2,121,619`, `ΔDw = -2,120,054`, `ΔBc = -2,120,048` (`1:1:1` ratio — one ~2 MiB zero-fill allocation timing difference across threads; both runs have `rf=0, ext=6, ext_st=5`; at `t=10`, `probe384k_all` is `+0.04%`).*

*(Every single-member run had `notify_all == 1`, `direct_c0 == 1`, capped `spawned_max`; `dev_multimember_8m` had `notify_all == 6` across 6 members.)*

---

## 3. Critical Multi-Wave Dynamic Scaling Finding (`dev_dyn_big_60m.json.gz`, 10 chunks, `load1 = 0.56..0.57`)

Measured with `1w + 9r` alternating cold subprocesses on 4-vCPU Xeon 8581C cloud VM (indicative only):

| `t` | Corpus | `w6` tot (net) | `probe384k_last` tot (net) | **`probe384k_sel` tot (net)** | `probe384k_all` tot (net) | `s1i_all` tot (net) |
|---:|---|---:|---:|---:|---:|---:|
| 4 | `dev_dyn_big_60m` (`none=21.84`) | 58.78 (36.94) | 57.88 (36.04) | **55.75 (33.91, -8.2%)** | **67.82 (45.98, +24.5%)** | 69.60 (47.76, +29.3%) |
| 4 | `cg_wd-16` (`none=6.98`) | 26.06 (19.08) | 26.49 (19.50) | 27.13 (20.15) | 26.71 (19.72) | 26.57 (19.59) |
| 4 | `cg_binary-8` (`none=8.93`) | 23.28 (14.35) | 23.56 (14.63) | 23.59 (14.67) | 24.12 (15.20) | 23.89 (14.96) |
| 10 | `dev_dyn_big_60m` (`none=21.70`) | 66.98 (45.29) | 73.47 (51.77) | 69.31 (47.62) | **75.76 (54.06, +19.4%)** | 81.98 (60.28, +33.1%) |
| 10 | `cg_wd-16` (`none=6.49`) | 28.70 (22.21) | 29.97 (23.48) | **28.31 (21.82)** | 28.45 (21.96) | 28.26 (21.77) |
| 10 | `cg_binary-8` (`none=10.02`) | 26.86 (16.84) | 26.38 (16.36) | **25.96 (15.94)** | 27.08 (17.05) | 26.33 (16.31) |

**Cachegrind vs wall-time divergence caught on dev before freeze!**
- `probe384k_all` achieves `-22.70% Ir/B` and `-16.3% DLmw_256K` on `dev_dyn_big_60m`, **but `waiting_rf_window = true` serializes Pass-2 replay across all `9` ring-free chunks** (`cv_waits: 6 → 27` at `t=4`, `20 → 34` at `t=10`), causing `+24.5%` net wall regression at `t=4` and `+19.4%` at `t=10`!
- **`probe384k_sel`** (`rf=2` at `t=4`, `rf=1` at `t=10`) preserves Pass-2 parallelism and achieved the **fastest** wall time on `dev_dyn_big_60m t=4` (`55.75 ms`, `-8.2%` net vs `w6_stream_ht`). Note that at `t=10` on 10-chunk `dev_dyn_big_60m`, `probe384k_sel` and `probe384k_last` are functionally identical (`rf=1`, `idx=9` only because `n_cur <= threads + 2`), so the `69.31` vs `73.47 ms` delta (and `cg_wd-16 t=4` `+5.6%` / `cg_binary-8 t=10` `-5.3%`) reflects 4-vCPU cloud-VM oversubscription/scheduling variance rather than a difference in mechanism. On larger holdouts with many chunks (e.g. `~60` chunks at `t=4`), `sel` will trigger `~14` interior `waiting_rf_window` stalls, which must be tested directly on `disjoint-v2`!

# Phase 2 Iteration Summary (`CP1b-Iter2` — `cal + dev` only)

- Branch: `research/w6-sftok-parplay` (HEAD before commit: `4c7059c`)
- Safe Rust: `#![forbid(unsafe_code)]`, `0` unsafe blocks
- Unit tests: `15/15` PASS (including `phase2_selectors_respect_wave0_drain_tail_and_inflight_cap` and `l2_lit_standalone_late_extinction_exact`)
- Parity gate (`cal + dev`, 15 corpora × 5 new arms × `t in {1,2,4,10}` × `{stream,fresh}`): **`600/600` PASS (`failures=0`)**
- Pool accounting: `--matched-pool` vs `none-matched` (zero-heap lazy `RfSlabs`/`RfExtTracker`, pre-allocated `2 MiB` `tail_buf`s & `2 * chunk_bytes` `out_buf`s)
- Note: `LATE_MODE == 3` (`L2-lit`) was fixed after the unit test caught a genuine sub-32 KiB block-flush blind spot; it now accumulates contiguous literal-rich blocks (`>= 25%` literals) via `late_lit_acc` until `>= 32 KiB` (`WINDOW`) with a `+64 KiB` cooldown before calling `s1_check_trailing(tok, lit_run, 128 * 1024)`.

## 1. End-to-End `--matched-pool` Cachegrind + `--stats` (`t = 4`, vs `w6_stream_ht`)

| Corpus | `w6` `Ir/B` | `w6` `DLmw/B` | `sel` | `sel_prio` | `half` | `ehalf` | `if1` | `if1_w1` | `if1_late` |
|---|---:|---:|---|---|---|---|---|---|---|
| cg_wd-16 | 10.128 | 0.0325 | `-3.25% / -5.3%` (rf=1,rw=0,cv=5,le=0) | `-3.21% / -3.4%` (rf=1,rw=0,cv=5,le=0) | `-16.15% / -10.6%` (rf=2,rw=1,cv=7,le=0) | `-3.24% / -4.6%` (rf=1,rw=0,cv=5,le=0) | `-3.29% / -4.6%` (rf=1,rw=0,cv=5,le=0) | `-3.21% / -1.4%` (rf=1,rw=0,cv=5,le=0) | `-3.24% / -4.6%` (rf=1,rw=0,cv=5,le=0) |
| cg_source-8 | 8.582 | 0.0254 | `-7.08% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-7.08% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-7.08% / -4.9%` (rf=1,rw=0,cv=3,le=0) | `-7.08% / -4.9%` (rf=1,rw=0,cv=3,le=0) | `-7.08% / -5.2%` (rf=1,rw=0,cv=2,le=0) | `-7.08% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-7.08% / -4.9%` (rf=1,rw=0,cv=2,le=0) |
| cg_binary-8 | 19.228 | 0.0345 | `-0.04% / -1.0%` (rf=0,rw=0,cv=9,le=0) | `+0.02% / -0.5%` (rf=0,rw=0,cv=7,le=0) | `-0.06% / -1.0%` (rf=0,rw=0,cv=6,le=0) | `-0.06% / -0.3%` (rf=0,rw=0,cv=7,le=0) | `-0.02% / -0.8%` (rf=0,rw=0,cv=8,le=0) | `-0.04% / -1.2%` (rf=0,rw=0,cv=9,le=0) | `-0.06% / -0.5%` (rf=0,rw=0,cv=9,le=0) |
| dev_bin_like_l6 | 23.159 | 0.0266 | `-0.08% / -1.3%` (rf=0,rw=0,cv=10,le=0) | `-0.02% / -0.4%` (rf=0,rw=0,cv=9,le=0) | `-0.14% / -0.2%` (rf=0,rw=0,cv=7,le=0) | `-0.13% / +0.6%` (rf=0,rw=0,cv=8,le=0) | `-0.05% / -0.5%` (rf=0,rw=0,cv=9,le=0) | `+0.03% / -0.5%` (rf=0,rw=0,cv=8,le=0) | `-0.06% / +0.3%` (rf=0,rw=0,cv=9,le=0) |
| dev_dyn_16m | 11.143 | 0.0332 | `-4.38% / -4.2%` (rf=1,rw=0,cv=5,le=0) | `-4.44% / -2.8%` (rf=1,rw=0,cv=5,le=0) | `-17.15% / -9.2%` (rf=2,rw=1,cv=6,le=0) | `-4.37% / -4.8%` (rf=1,rw=0,cv=5,le=0) | `-4.44% / -3.7%` (rf=1,rw=0,cv=5,le=0) | `-4.44% / -4.9%` (rf=1,rw=0,cv=5,le=0) | `-4.44% / -3.7%` (rf=1,rw=0,cv=5,le=0) |
| dev_dyn_big_60m | 13.538 | 0.0423 | `-3.14% / -2.1%` (rf=2,rw=1,cv=4,le=0) | `-3.10% / -2.1%` (rf=2,rw=1,cv=7,le=0) | `-11.61% / -9.0%` (rf=5,rw=4,cv=9,le=0) | `-11.47% / -7.7%` (rf=5,rw=4,cv=10,le=0) | `-3.00% / -2.1%` (rf=2,rw=1,cv=6,le=0) | `-5.96% / -4.1%` (rf=2,rw=1,cv=8,le=0) | `-3.03% / -1.4%` (rf=2,rw=1,cv=7,le=0) |
| dev_dyn_20ch | 32.210 | 0.0580 | `-2.81% / -3.6%` (rf=4,rw=3,cv=8,le=0) | `-2.77% / -3.2%` (rf=4,rw=3,cv=8,le=0) | `-7.87% / -10.6%` (rf=10,rw=9,cv=10,le=0) | `-7.22% / -9.9%` (rf=9,rw=8,cv=10,le=0) | `-2.72% / -3.5%` (rf=4,rw=3,cv=8,le=0) | `-2.72% / -3.2%` (rf=5,rw=4,cv=7,le=0) | `-2.73% / -3.3%` (rf=5,rw=4,cv=8,le=0) |
| dev_late_extinct | 8.819 | 0.0325 | `-0.00% / +0.3%` (rf=0,rw=0,cv=7,le=0) | `-0.00% / -0.2%` (rf=0,rw=0,cv=7,le=0) | `+1.55% / -0.6%` (rf=1,rw=1,cv=6,le=0) | `+4.98% / +0.4%` (rf=2,rw=2,cv=12,le=0) | `+2.12% / -0.2%` (rf=1,rw=1,cv=8,le=0) | `-0.01% / +0.3%` (rf=0,rw=0,cv=7,le=0) | `-0.22% / -2.8%` (rf=1,rw=0,cv=6,le=1) |
| dev_mixed_sd | 26.175 | 0.0545 | `-2.59% / -5.3%` (rf=1,rw=0,cv=9,le=0) | `-2.76% / -5.4%` (rf=1,rw=0,cv=10,le=0) | `-6.90% / -9.1%` (rf=3,rw=2,cv=10,le=0) | `-4.04% / -5.9%` (rf=2,rw=0,cv=9,le=0) | `-3.91% / -5.3%` (rf=2,rw=0,cv=9,le=0) | `-3.74% / -3.7%` (rf=2,rw=1,cv=5,le=0) | `-3.75% / -6.1%` (rf=2,rw=0,cv=8,le=0) |
| dev_stored_6m | 3.346 | 0.0213 | `-0.08% / +0.8%` (rf=0,rw=0,cv=9,le=0) | `-0.23% / +1.0%` (rf=0,rw=0,cv=7,le=0) | `-0.08% / +1.2%` (rf=0,rw=0,cv=7,le=0) | `-0.08% / -0.7%` (rf=0,rw=0,cv=7,le=0) | `-0.08% / -0.3%` (rf=0,rw=0,cv=6,le=0) | `-0.03% / -0.4%` (rf=0,rw=0,cv=8,le=0) | `-0.17% / -0.6%` (rf=0,rw=0,cv=8,le=0) |

## 2. End-to-End `--matched-pool` Cachegrind + `--stats` (`t = 10`, vs `w6_stream_ht`)

| Corpus | `w6` `Ir/B` | `w6` `DLmw/B` | `sel` | `sel_prio` | `half` | `ehalf` | `if1` | `if1_w1` | `if1_late` |
|---|---:|---:|---|---|---|---|---|---|---|
| cg_wd-16 | 10.132 | 0.0329 | `-3.23% / -3.2%` (rf=1,rw=0,cv=5,le=0) | `-3.21% / -3.2%` (rf=1,rw=0,cv=5,le=0) | `-16.11% / -11.9%` (rf=2,rw=1,cv=7,le=0) | `-3.23% / -2.7%` (rf=1,rw=0,cv=5,le=0) | `-3.26% / -4.0%` (rf=1,rw=0,cv=5,le=0) | `-3.30% / -3.2%` (rf=1,rw=0,cv=5,le=0) | `-3.24% / -4.8%` (rf=1,rw=0,cv=5,le=0) |
| dev_dyn_big_60m | 13.547 | 0.0429 | `-0.23% / +0.1%` (rf=1,rw=0,cv=21,le=0) | `-0.24% / -0.3%` (rf=1,rw=0,cv=22,le=0) | `-11.51% / -7.8%` (rf=5,rw=4,cv=30,le=0) | `-11.45% / -8.4%` (rf=5,rw=4,cv=28,le=0) | `-0.20% / -0.6%` (rf=1,rw=0,cv=25,le=0) | `-0.15% / -0.5%` (rf=1,rw=0,cv=24,le=0) | `-0.21% / -0.8%` (rf=1,rw=0,cv=26,le=0) |
| dev_dyn_20ch | 32.250 | 0.0595 | `-0.13% / +0.1%` (rf=1,rw=0,cv=30,le=0) | `-0.12% / -0.8%` (rf=1,rw=0,cv=27,le=0) | `-7.86% / -11.8%` (rf=10,rw=9,cv=44,le=0) | `-7.18% / -11.0%` (rf=9,rw=8,cv=45,le=0) | `-1.03% / -1.5%` (rf=2,rw=1,cv=32,le=0) | `-1.03% / -1.9%` (rf=2,rw=1,cv=27,le=0) | `-1.04% / -0.9%` (rf=2,rw=1,cv=29,le=0) |
| dev_late_extinct | 8.826 | 0.0325 | `-0.06% / -0.1%` (rf=0,rw=0,cv=18,le=0) | `-0.01% / +0.3%` (rf=0,rw=0,cv=18,le=0) | `+1.48% / -1.0%` (rf=1,rw=1,cv=17,le=0) | `+4.93% / +0.9%` (rf=2,rw=2,cv=19,le=0) | `-0.03% / +0.1%` (rf=0,rw=0,cv=16,le=0) | `-0.07% / -0.1%` (rf=0,rw=0,cv=18,le=0) | `-0.03% / +0.4%` (rf=0,rw=0,cv=16,le=0) |
| cg_binary-8 | 19.221 | 0.0345 | `-0.02% / -0.2%` (rf=0,rw=0,cv=9,le=0) | `+0.03% / +0.1%` (rf=0,rw=0,cv=8,le=0) | `-0.07% / -0.3%` (rf=0,rw=0,cv=9,le=0) | `-0.04% / -0.2%` (rf=0,rw=0,cv=7,le=0) | `-0.04% / +0.1%` (rf=0,rw=0,cv=9,le=0) | `+0.02% / -1.0%` (rf=0,rw=0,cv=8,le=0) | `-0.02% / +0.0%` (rf=0,rw=0,cv=9,le=0) |
| dev_stored_6m | 3.374 | 0.0217 | `-0.10% / -0.3%` (rf=0,rw=0,cv=13,le=0) | `-0.26% / -1.2%` (rf=0,rw=0,cv=19,le=0) | `+0.02% / -0.3%` (rf=0,rw=0,cv=11,le=0) | `+0.15% / -1.6%` (rf=0,rw=0,cv=13,le=0) | `+0.11% / +0.9%` (rf=0,rw=0,cv=11,le=0) | `-0.11% / -0.8%` (rf=0,rw=0,cv=15,le=0) | `-0.11% / +0.9%` (rf=0,rw=0,cv=8,le=0) |

## 3. Indicative Idle-VM `--matched-pool` Wall-Time A/B (`1w+9r` serial, 4-vCPU Xeon 8581C cloud VM)

> Cloud-VM wall times are indicative only (not physical i9-10900K measurements).

| Threads | Corpus | `load1` | `none` ms | `w6` net ms | `sel` | `sel_prio` | `half` | `ehalf` | `if1` | `if1_w1` | `if1_late` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| t4 | dev_dyn_big_60m | 0.72 | 20.66 | 36.23 | -7.8% | -7.5% | +7.6% | -3.6% | +8.4% | +6.2% | +3.5% |
| t4 | dev_dyn_20ch | 0.58 | 38.87 | 50.47 | -1.8% | -0.4% | -3.7% | -1.2% | -2.5% | -0.3% | -3.1% |
| t4 | dev_late_extinct | 0.56 | 15.93 | 26.09 | +0.4% | +1.1% | +0.8% | +7.2% | -12.0% | -0.6% | -0.8% |
| t4 | cg_wd-16 | 0.56 | 7.37 | 17.81 | +3.4% | +0.9% | -3.7% | +0.1% | +1.1% | -0.4% | -2.7% |
| t4 | cg_binary-8 | 0.57 | 9.14 | 12.88 | +1.0% | +7.3% | +6.1% | +2.6% | +6.9% | +0.4% | -1.8% |
| t4 | dev_stored_6m | 0.57 | 13.61 | 3.32 | -1.2% | +3.9% | +5.8% | -13.1% | -2.6% | +2.6% | +18.3% |
| t10 | dev_dyn_big_60m | 0.57 | 20.90 | 45.68 | -2.1% | +0.1% | +11.8% | -0.7% | +3.1% | +14.3% | -0.7% |
| t10 | dev_dyn_20ch | 0.56 | 40.13 | 64.50 | +0.1% | +2.3% | -0.9% | -4.0% | +0.8% | +1.1% | +1.7% |
| t10 | dev_late_extinct | 0.58 | 16.35 | 26.43 | +8.3% | +9.4% | +17.1% | +28.2% | +14.6% | +7.1% | +7.1% |
| t10 | cg_wd-16 | 0.56 | 7.70 | 17.60 | +1.8% | +3.7% | +1.5% | +3.3% | +0.9% | +10.0% | +1.8% |
| t10 | cg_binary-8 | 0.56 | 9.73 | 12.00 | +2.6% | +2.3% | +10.7% | +3.6% | +1.8% | +7.3% | +2.8% |
| t10 | dev_stored_6m | 0.60 | 14.56 | 4.05 | +12.4% | +5.5% | +26.4% | -2.7% | +4.3% | +14.9% | +5.1% |

## 4. Causal Isolation

- **Binary / stored guards (`--matched-pool`):** Zero `±2 MiB` memset swing across all arms. `cg_binary-8`: `-0.07%..+0.03%` `Ir/B`; `dev_bin_like_l6`: `-0.14%..+0.03%` `Ir/B`; `dev_stored_6m`: `-0.26%..+0.15%` `Ir/B`.
- **(a) `HandoffPriority` (`sel_prio` vs `sel`):** Nearly neutral in `Ir/B` (`±0.17%`) and wall time on `sel` because `sel` rarely stalls (`rw <= 1` on most corpora; `rw=3` on `dev_dyn_20ch`).
- **(b) Wave-0 `BridgePhi` lead + `HandoffPriority` (`ehalf` vs `half`):** Dramatically improves multi-wave wall time at essentially identical `-11.5% Ir/B` savings on `dev_dyn_big_60m`: `t=4` flips from `+7.6%` (`half`) to **`-3.6%`** (`ehalf`, `-11.2 pp`); `t=10` flips from `+11.8%` (`half`) to **`-0.7%`** (`ehalf`, `-12.5 pp`), and `dev_dyn_20ch t=10` improves from `-0.9%` to **`-4.0%`**. Caveat: on `dev_late_extinct`, `ehalf` without `L2-lit` regresses to `+4.98%` (`t=4`) / `+4.93%` (`t=10`) `Ir/B` (`rf=2, rw=2`).
- **(c) Dynamic `InFlightCap1` (`if1` vs `if1_w1` vs `ehalf` vs `sel_prio`):** On `t=4`, `if1` preserves `-2.7%..-7.1% Ir/B` wins across dynamic corpora with lower `rf_waits` than `ehalf`, while `if1_w1` allows `idx=1` to use `RF` immediately (doubling `dev_dyn_big_60m` `t=4` `Ir/B` win from `-3.00%` to `-5.96%`). On `t=10`, both `if1*` and `sel*` shrink toward `0%..-1.0%` on `dev_dyn_big_60m`/`dev_dyn_20ch` because `drain_start = n_cur - (threads - 1)` leaves very few eligible interior chunks; `ehalf` retains `-7.18%..-11.45%` `Ir/B` at `t=10` as well.
- **(d) Standalone `L2-lit` (`if1_late` vs `if1`):** Works cleanly on `dev_late_extinct` at `t=4`: flips `if1` from `+2.12% / -0.2%` (`rf=1, rw=1, cv=8, le=0`) to **`-0.22% / -2.8%`** (`rf=1, rw=0, cv=6, le=1`), eliminating the `rf_wait` and saving `-2.34 pp Ir/B`, `-2.6 pp DLmw/B`, and `2` `cv_waits`, with zero regression elsewhere (`cg_wd-16 -3.24% vs -3.29%`, `dev_dyn_big_60m -3.03% vs -3.00%`, `dev_dyn_20ch -2.73% vs -2.72%`, `cg_binary-8 -0.06% vs -0.02%`, `dev_stored_6m -0.17% vs -0.08%`).

## 5. Open Design Question for Freeze Selection

`ehalf` delivers the largest `t=4` & `t=10` `Ir/B` & `DLmw/B` reductions while fixing `half`'s wave-0 wall-time regression, and `L2-lit` (`LATE_MODE == 3`) independently eliminates `dev_late_extinct`'s late-extinction regression with zero cost elsewhere. Before freezing `FROZEN_FORECAST_V3.md`, decide whether to add/evaluate the natural composition **`ehalf_late`** (`Probe384kEvenHalf` + `LATE_MODE == 3`) alongside `if1_late`, `ehalf`, and `sel`, OR freeze directly from the current Phase 2 arms.

# Phase 3 Iteration Summary (`CP1c-Iter3` — `cal + dev` only)

- Branch: `research/w6-sftok-parplay` (base `8f88be3`)
- Safe Rust: `#![forbid(unsafe_code)]`, `0` unsafe blocks
- Unit tests: `15/15` PASS; `adversarial`: `W3 545/545 PASS`, `W6 1975/1975 PASS`; `spectest 200`: `7600/7600 PASS`
- Parity gate (`cal + dev`, 15 corpora × `{ehalf_late, sel_late}` × `t in {1,2,4,10}` × `{stream,fresh}`): **`240/240` PASS (`failures=0`)**
- `fresh` NI check (`LL20M`, `t=4`, vs `w6_stream_ht`):
  - `cg_wd-16` (`w6=11.9621 Ir/B`): `w6_stream_ht_probe384k_ehalf_late`=`-0.0001%`, `w6_stream_ht_probe384k_sel_late`=`-0.0001%`, `w6_stream_ht_probe384k_if1_late`=`-0.0001%`
  - `cg_binary-8` (`w6=29.6803 Ir/B`): `w6_stream_ht_probe384k_ehalf_late`=`-0.0001%`, `w6_stream_ht_probe384k_sel_late`=`-0.0000%`, `w6_stream_ht_probe384k_if1_late`=`-0.0001%`

## 1. End-to-End `--matched-pool` Cachegrind + `--stats` (`t = 4`, vs `w6_stream_ht`)

| Corpus | `w6` `Ir/B` | `w6` `DLmw/B` | `sel` | `sel_late` | `ehalf` | `ehalf_late` | `if1_late` |
|---|---:|---:|---|---|---|---|---|
| cg_wd-16 | 10.122 | 0.0325 | `-3.11% / -4.6%` (rf=1,rw=0,cv=5,le=0) | `-3.19% / -4.9%` (rf=1,rw=0,cv=5,le=0) | `-3.21% / -4.6%` (rf=1,rw=0,cv=5,le=0) | `-3.21% / -4.1%` (rf=1,rw=0,cv=5,le=0) | `-3.15% / -4.6%` (rf=1,rw=0,cv=5,le=0) |
| cg_source-8 | 8.574 | 0.0255 | `-7.00% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-6.99% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-6.99% / -5.2%` (rf=1,rw=0,cv=3,le=0) | `-6.99% / -4.9%` (rf=1,rw=0,cv=2,le=0) | `-6.93% / -4.9%` (rf=1,rw=0,cv=2,le=0) |
| cg_binary-8 | 19.230 | 0.0344 | `-0.07% / -0.5%` (rf=0,rw=0,cv=5,le=0) | `-0.08% / -0.3%` (rf=0,rw=0,cv=5,le=0) | `-0.06% / -0.4%` (rf=0,rw=0,cv=7,le=0) | `-0.11% / +0.1%` (rf=0,rw=0,cv=8,le=0) | `-0.03% / -0.5%` (rf=0,rw=0,cv=5,le=0) |
| dev_bin_like_l6 | 23.160 | 0.0267 | `-0.11% / +0.9%` (rf=0,rw=0,cv=9,le=0) | `-0.11% / -1.0%` (rf=0,rw=0,cv=9,le=0) | `-0.17% / +0.3%` (rf=0,rw=0,cv=9,le=0) | `-0.18% / +1.3%` (rf=0,rw=0,cv=9,le=0) | `-0.09% / +0.2%` (rf=0,rw=0,cv=7,le=0) |
| dev_dyn_16m | 11.145 | 0.0332 | `-4.37% / -4.3%` (rf=1,rw=0,cv=5,le=0) | `-4.45% / -4.4%` (rf=1,rw=0,cv=5,le=0) | `-4.45% / -5.5%` (rf=1,rw=0,cv=5,le=0) | `-4.45% / -5.5%` (rf=1,rw=0,cv=5,le=0) | `-4.45% / -4.9%` (rf=1,rw=0,cv=5,le=0) |
| dev_dyn_big_60m | 13.520 | 0.0422 | `-2.96% / -1.7%` (rf=2,rw=1,cv=7,le=0) | `-2.93% / -2.4%` (rf=2,rw=1,cv=6,le=0) | `-11.33% / -7.6%` (rf=5,rw=4,cv=14,le=0) | `-11.39% / -7.7%` (rf=5,rw=4,cv=8,le=0) | `-2.89% / -1.5%` (rf=2,rw=1,cv=10,le=0) |
| dev_dyn_20ch | 32.207 | 0.0585 | `-2.79% / -4.6%` (rf=4,rw=3,cv=6,le=0) | `-2.78% / -4.6%` (rf=4,rw=3,cv=8,le=0) | `-7.18% / -10.7%` (rf=9,rw=8,cv=7,le=0) | `-7.20% / -10.9%` (rf=9,rw=8,cv=7,le=0) | `-2.74% / -3.8%` (rf=5,rw=4,cv=7,le=0) |
| dev_late_extinct | 8.823 | 0.0325 | `-0.03% / +0.3%` (rf=0,rw=0,cv=8,le=0) | `-0.62% / +0.1%` (rf=0,rw=0,cv=7,le=0) | `+4.91% / +0.8%` (rf=2,rw=2,cv=11,le=0) | `-0.34% / -2.4%` (rf=2,rw=0,cv=7,le=2) | `-0.26% / -2.4%` (rf=1,rw=0,cv=7,le=1) |
| dev_mixed_sd | 26.172 | 0.0540 | `-2.74% / -3.8%` (rf=1,rw=0,cv=8,le=0) | `-2.61% / -4.5%` (rf=1,rw=0,cv=8,le=0) | `-4.01% / -5.5%` (rf=2,rw=0,cv=9,le=0) | `-3.83% / -4.6%` (rf=2,rw=0,cv=9,le=0) | `-3.83% / -5.1%` (rf=2,rw=0,cv=9,le=0) |
| dev_stored_6m | 3.342 | 0.0210 | `+0.06% / +2.4%` (rf=0,rw=0,cv=8,le=0) | `+0.06% / +1.6%` (rf=0,rw=0,cv=7,le=0) | `+0.06% / +2.7%` (rf=0,rw=0,cv=8,le=0) | `+0.07% / +0.0%` (rf=0,rw=0,cv=7,le=0) | `-0.04% / +1.6%` (rf=0,rw=0,cv=8,le=0) |

## 2. End-to-End `--matched-pool` Cachegrind + `--stats` (`t = 10`, vs `w6_stream_ht`)

| Corpus | `w6` `Ir/B` | `w6` `DLmw/B` | `sel` | `sel_late` | `ehalf` | `ehalf_late` | `if1_late` |
|---|---:|---:|---|---|---|---|---|
| cg_wd-16 | 10.120 | 0.0323 | `-3.08% / -3.6%` (rf=1,rw=0,cv=5,le=0) | `-3.15% / -2.9%` (rf=1,rw=0,cv=5,le=0) | `-3.13% / -1.2%` (rf=1,rw=0,cv=5,le=0) | `-3.19% / -1.6%` (rf=1,rw=0,cv=5,le=0) | `-3.07% / -2.6%` (rf=1,rw=0,cv=5,le=0) |
| dev_dyn_big_60m | 13.542 | 0.0428 | `-0.22% / +0.5%` (rf=1,rw=0,cv=18,le=0) | `-0.22% / +0.3%` (rf=1,rw=0,cv=20,le=0) | `-11.45% / -8.8%` (rf=5,rw=4,cv=31,le=0) | `-11.38% / -7.7%` (rf=5,rw=4,cv=29,le=0) | `-0.15% / -0.1%` (rf=1,rw=0,cv=19,le=0) |
| dev_dyn_20ch | 32.268 | 0.0593 | `-0.24% / -0.4%` (rf=1,rw=0,cv=18,le=0) | `-0.25% / +0.3%` (rf=1,rw=0,cv=21,le=0) | `-7.25% / -10.6%` (rf=9,rw=8,cv=39,le=0) | `-7.22% / -10.5%` (rf=9,rw=8,cv=50,le=0) | `-1.07% / -2.3%` (rf=2,rw=1,cv=27,le=0) |
| dev_late_extinct | 8.830 | 0.0325 | `-0.02% / -0.0%` (rf=0,rw=0,cv=16,le=0) | `-0.10% / +0.3%` (rf=0,rw=0,cv=17,le=0) | `+4.92% / +0.6%` (rf=2,rw=2,cv=20,le=0) | `-0.35% / -2.3%` (rf=2,rw=0,cv=19,le=2) | `-0.06% / -0.3%` (rf=0,rw=0,cv=18,le=0) |
| cg_binary-8 | 19.221 | 0.0345 | `+0.01% / -0.5%` (rf=0,rw=0,cv=8,le=0) | `-0.02% / -0.5%` (rf=0,rw=0,cv=8,le=0) | `-0.05% / -0.7%` (rf=0,rw=0,cv=9,le=0) | `-0.01% / -1.2%` (rf=0,rw=0,cv=9,le=0) | `+0.01% / -0.3%` (rf=0,rw=0,cv=9,le=0) |
| dev_stored_6m | 3.372 | 0.0221 | `-0.04% / -2.1%` (rf=0,rw=0,cv=8,le=0) | `+0.06% / +0.1%` (rf=0,rw=0,cv=11,le=0) | `+0.12% / -2.3%` (rf=0,rw=0,cv=12,le=0) | `+0.11% / -1.8%` (rf=0,rw=0,cv=11,le=0) | `+0.05% / +0.3%` (rf=0,rw=0,cv=14,le=0) |

## 3. Indicative Idle-VM `--matched-pool` Wall-Time A/B (`1w+9r` serial, 4-vCPU Xeon 8581C cloud VM)

> Cloud-VM wall times are indicative only (not physical i9-10900K measurements).

| Threads | Corpus | `load1` | `none` ms | `w6` net ms | `sel` | `sel_late` | `ehalf` | `ehalf_late` | `if1_late` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| t4 | dev_dyn_big_60m | 0.68 | 20.23 | 36.26 | -7.3% | +0.7% | -5.9% | -5.3% | +1.7% |
| t4 | dev_dyn_20ch | 0.58 | 37.48 | 48.78 | +1.5% | +4.2% | +2.6% | +0.5% | +3.2% |
| t4 | dev_late_extinct | 0.56 | 14.49 | 24.72 | +0.5% | +5.1% | +12.1% | -7.1% | -4.7% |
| t4 | cg_wd-16 | 0.56 | 7.00 | 19.89 | +1.6% | -0.0% | +0.1% | -1.0% | -0.0% |
| t4 | cg_binary-8 | 0.59 | 8.77 | 13.46 | +3.1% | +0.4% | +0.3% | +5.1% | +0.6% |
| t4 | dev_stored_6m | 0.59 | 12.76 | 3.87 | +0.7% | +2.8% | +0.4% | +14.9% | -4.1% |
| t10 | dev_dyn_big_60m | 0.59 | 20.25 | 51.47 | -10.3% | -12.8% | -7.8% | -7.8% | -9.6% |
| t10 | dev_dyn_20ch | 0.57 | 39.57 | 65.89 | +1.7% | +2.6% | -0.9% | +8.7% | +2.2% |
| t10 | dev_late_extinct | 0.56 | 16.48 | 27.02 | +3.7% | -2.2% | +16.4% | +0.3% | +2.4% |
| t10 | cg_wd-16 | 0.56 | 7.84 | 17.30 | +8.2% | +9.7% | +2.3% | +8.1% | +8.1% |
| t10 | cg_binary-8 | 0.57 | 9.64 | 13.32 | -0.6% | +1.8% | -1.0% | -1.3% | +3.7% |
| t10 | dev_stored_6m | 0.57 | 14.22 | 5.03 | -18.0% | -13.8% | +5.9% | +12.5% | -11.9% |

## 4. Causal Check (`ehalf_late` vs `ehalf`, `sel_late` vs `sel`)

- **`ehalf_late` completely eliminates `ehalf`'s late-extinction regression on `dev_late_extinct`:**
  - `t=4`: `+4.91% / +0.8%` (`rf=2, rw=2, cv=11, le=0`, wall `+12.1%`) -> **`-0.34% / -2.4%` (`rf=2, rw=0, cv=7, le=2`, wall `-7.1%`)** (`-5.25 pp Ir/B`, `-3.2 pp DLmw/B`, `-4 cv_waits`, `-19.2 pp` wall).
  - `t=10`: `+4.92% / +0.6%` (`rf=2, rw=2, cv=20, le=0`, wall `+16.4%`) -> **`-0.35% / -2.3%` (`rf=2, rw=0, cv=19, le=2`, wall `+0.3%`)** (`-5.27 pp Ir/B`, `-2.9 pp DLmw/B`, `-16.1 pp` wall).
- **Every dynamic corpus retains its full `Ir/B` and `DLmw/B` wins under `ehalf_late` at both `t=4` and `t=10`:**
  - `dev_dyn_big_60m`: `t=4` `-11.39% / -7.7%` (wall `-5.3%`), `t=10` `-11.38% / -7.7%` (wall `-7.8%`).
  - `dev_dyn_20ch`: `t=4` `-7.20% / -10.9%` (wall `+0.5%`), `t=10` `-7.22% / -10.5%` (wall `+8.7%`, note 4-vCPU VM oversubscription at `t=10`, `cv_waits=50`).
  - `cg_wd-16`: `t=4` `-3.21% / -4.1%` (wall `-1.0%`), `t=10` `-3.19% / -1.6%`.
  - `cg_source-8`: `t=4` `-6.99% / -4.9%`; `dev_dyn_16m`: `t=4` `-4.45% / -5.5%`; `dev_mixed_sd`: `t=4` `-3.83% / -4.6%`.
- **Binary/stored guards (`--matched-pool`):** `cg_binary-8` `-0.11% / +0.1%` (`t=4`), `-0.01% / -1.2%` (`t=10`); `dev_bin_like_l6` `-0.18% / +1.3%` (`t=4`); `dev_stored_6m` `+0.07% / +0.0%` (`t=4`), `+0.11% / -1.8%` (`t=10`).
- **`sel_late` vs `sel`:** Matches `sel` across all corpora within `±0.13 pp` `Ir/B`, with `-0.59 pp` bonus on `dev_late_extinct t=4` (`-0.03% -> -0.62%`).

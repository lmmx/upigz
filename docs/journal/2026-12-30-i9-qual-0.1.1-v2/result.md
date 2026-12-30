# Result: Physical i9 Qualification v2 of upigz 0.1.1 Candidate (C1+C2+C3 + Targeted Condvar Wakeup) vs Released 0.1.0

**30 December 2026 · Receipt for `bench-i9-qual-0-1-1-v2` (RULES B4, C2, C3, C5; PROTOCOL.md §11).**

## 1. Verdict, Disposition, and Parking Notice

- **Outcome:** **`VALID: FAIL (primary_no_loss, secondary_bounded)`**
- **Disposition:** Candidate commit `e8d96ab4d57cd372c26aa8ead2d778843d00837d` (head `99382feadd4dd4e5b4af381bd782ee0005c6c42c`) is **not adopted** and **not released as `0.1.1`**. Per RULES B4 and C2, this verdict stands permanently alongside `v1`'s `VALID: FAIL (primary_no_loss)` receipt (`docs/journal/2026-12-30-i9-qual-0.1.1/result.md`).
- **PROTOCOL.md §11 disposition:** This was the single sharpening round for the combined `C1+C2+C3` arm. The arm is now **parked** without merging `src/` changes to `master` and without preparing a `0.1.1` release.
- **Reopening condition:** Reopen as a separate, narrower candidate line — specifically isolating `C2`-only (the safe direct single-worker path, which delivered `1.49–1.63x` on 1T `stream`/`cli`, `1.13–1.34x` on 1T `fresh`, and `-17.1%` to `-19.9%` 1T RSS across both runs while leaving the parallel `pipeline()` untouched), or separately investigating `fresh` 10T/20T scheduling and `Vec` page-fault overlap before combining parallel changes.
- **Submission comment:** PR #2 comment `8228747680` (started `2026-12-30T17:08:48Z`, completed `2026-12-30T17:18:31Z`, 9m 43s wall time)
- **Evidence archive:** `evidence` branch commit `b94c1fb8226a76136ddd75323bf2101c38664d50`, tarball `i9-qual-0-1-1-v2/20261230T170849Z.tar.gz`, SHA-256 `0e82472afc84b1a83c8043f1dc113a112da63f5541d08a36bf039ac26c5fa038`
- **Machine:** `louis-3xs`, `Intel(R) Core(TM) i9-10900K CPU @ 3.70GHz`, 1 socket, 10 cores, 20 logical CPUs (`0..19`), non-virtual, Linux `6.8.0-57-generic`, no CPU quota, THP `always [madvise] never`
- **Baseline:** Exact published `upigz-0.1.0.crate` (`92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`, VCS commit `51a749245555a530501068bec645f311b0f9a322`)
- **Integrity checks (independently replayed):**
  - Tarball SHA-256 matched; 14/14 `SHA256SUMS` entries matched.
  - 48/48 pre-warmup byte-exactness checks (`checks.jsonl`) passed with exact byte lengths and SHA-256 digests.
  - All 3,799 per-sample health snapshots (`health.jsonl`) passed (`max 71.0 °C`, zero thermal throttles, stable governor, no CPU quota).
  - Independent `protocol.score()` replay on all 2,952 `samples.jsonl` rows reproduced `report.json` identically.

## 2. Gate Summary and A/A Controls

| Gate | Status | Details |
|---|---|---|
| `primary_1t_gain` | **PASS** | `wd-256` 1T: `stream` `0.6720 [0.6684, 0.6756]` (`1.488x`), `cli` `0.6569 [0.6533, 0.6604]` (`1.522x`), `fresh` `0.8831 [0.8783, 0.8878]` (`1.132x`) |
| `primary_no_loss` | **FAIL** | 1 failing cell: `wd-256:fresh:10t` `ratio=1.0748 [1.0649, 1.0848]` (`2.982 -> 2.774 GB/s`). Note `wd-256:fresh:20t` cleared (`1.0044 [0.9961, 1.0127]`, CPU `-6.7%`). |
| `secondary_bounded` | **FAIL** | 1 failing cell: `silesia:fresh:10t` `ratio=1.0846 [1.0772, 1.0920]` (`> 1.05`). All other 11 `silesia` cells passed (`1T` `1.634x / 1.332x / 1.578x`, `fresh:20t` `1.018x`). |
| `memory_bound` | **PASS** | All 24 cells `rss_ratio <= 1.001`; 1T `stream`/`cli` median peak RSS `-19.9%` on `wd-256` and `-17.1%` on `silesia`. |

All 6 A/A controls (`base_10 / dup_10`, required inside `[0.95, 1.05]`) passed cleanly:

| Step | A/A ratio [95% CI] | Status |
|---|---|---|
| `wd-256:stream` | `0.9936 [0.9741, 1.0134]` | PASS |
| `wd-256:fresh` | `1.0021 [0.9951, 1.0091]` | PASS |
| `wd-256:cli` | `1.0070 [0.9863, 1.0281]` | PASS |
| `silesia:stream` | `1.0058 [0.9916, 1.0203]` | PASS |
| `silesia:fresh` | `1.0005 [0.9956, 1.0054]` | PASS |
| `silesia:cli` | `0.9981 [0.9836, 1.0129]` | PASS |

## 3. Full 24-Cell Results

Wall ratio is `cand_ns / base_ns` (`< 1.0` faster, `> 1.0` slower); CPU ratio is `cand_cpu_ns / base_cpu_ns`.

| Cell | T | Base GB/s | Cand GB/s | Wall ratio [95% CI] | Speedup | CPU ratio [95% CI] | RSS med MiB (base -> cand) | RSS ratio |
|---|---:|---:|---:|---|---:|---|---|---:|
| `wd-256:stream` | 1 | 1.035 | 1.541 | `0.6720 [0.6684, 0.6756]` | `1.488x` | `0.6877 [0.6843, 0.6912]` | `50.3 -> 40.3` | `0.801` |
| `wd-256:stream` | 4 | 3.616 | 3.712 | `0.9741 [0.9706, 0.9776]` | `1.027x` | `0.9771 [0.9753, 0.9789]` | `80.1 -> 80.0` | `0.999` |
| `wd-256:stream` | 10 | 7.958 | 8.259 | `0.9635 [0.9462, 0.9812]` | `1.038x` | `0.9666 [0.9546, 0.9786]` | `69.5 -> 69.5` | `1.000` |
| `wd-256:stream` | 20 | 7.204 | 7.783 | `0.9255 [0.9107, 0.9406]` | `1.080x` | `0.9427 [0.9289, 0.9568]` | `99.8 -> 99.5` | `0.997` |
| `wd-256:fresh` | 1 | 1.035 | 1.172 | `0.8831 [0.8783, 0.8878]` | `1.132x` | `0.7207 [0.7173, 0.7241]` | `307.8 -> 296.1` | `0.962` |
| `wd-256:fresh` | 4 | 2.865 | 2.889 | `0.9917 [0.9882, 0.9953]` | `1.008x` | `0.9739 [0.9711, 0.9768]` | `352.2 -> 352.3` | `1.000` |
| **`wd-256:fresh`** | **10** | **2.982** | **2.774** | **`1.0748 [1.0649, 1.0848]`** | **`0.930x`** | **`1.0032 [0.9992, 1.0072]`** | **`329.7 -> 329.7`** | **`1.000`** |
| `wd-256:fresh` | 20 | 2.769 | 2.757 | `1.0044 [0.9961, 1.0127]` | `0.996x` | `0.9331 [0.9267, 0.9396]` | `355.7 -> 355.5` | `0.999` |
| `wd-256:cli` | 1 | 0.967 | 1.473 | `0.6569 [0.6533, 0.6604]` | `1.522x` | `0.6560 [0.6525, 0.6596]` | `50.3 -> 40.3` | `0.801` |
| `wd-256:cli` | 4 | 2.916 | 2.975 | `0.9800 [0.9766, 0.9835]` | `1.020x` | `0.9764 [0.9743, 0.9786]` | `80.1 -> 79.7` | `0.995` |
| `wd-256:cli` | 10 | 5.212 | 5.439 | `0.9583 [0.9408, 0.9760]` | `1.044x` | `0.9544 [0.9411, 0.9679]` | `69.7 -> 69.3` | `0.994` |
| `wd-256:cli` | 20 | 4.812 | 5.062 | `0.9507 [0.9392, 0.9623]` | `1.052x` | `0.9327 [0.9197, 0.9458]` | `99.7 -> 99.4` | `0.997` |
| `silesia:stream` | 1 | 0.616 | 1.006 | `0.6121 [0.6099, 0.6144]` | `1.634x` | `0.6363 [0.6340, 0.6386]` | `81.1 -> 67.2` | `0.829` |
| `silesia:stream` | 4 | 2.129 | 2.192 | `0.9711 [0.9695, 0.9728]` | `1.030x` | `0.9726 [0.9710, 0.9742]` | `121.9 -> 121.5` | `0.996` |
| `silesia:stream` | 10 | 3.774 | 3.900 | `0.9677 [0.9531, 0.9827]` | `1.033x` | `0.9681 [0.9621, 0.9741]` | `108.3 -> 107.7` | `0.995` |
| `silesia:stream` | 20 | 4.048 | 4.178 | `0.9687 [0.9625, 0.9750]` | `1.032x` | `0.9859 [0.9805, 0.9913]` | `132.3 -> 131.2` | `0.992` |
| `silesia:fresh` | 1 | 0.618 | 0.823 | `0.7509 [0.7471, 0.7547]` | `1.332x` | `0.6764 [0.6732, 0.6796]` | `283.1 -> 269.2` | `0.951` |
| `silesia:fresh` | 4 | 2.052 | 2.106 | `0.9745 [0.9702, 0.9788]` | `1.026x` | `0.9818 [0.9782, 0.9854]` | `326.9 -> 327.2` | `1.001` |
| **`silesia:fresh`** | **10** | **2.419** | **2.230** | **`1.0846 [1.0772, 1.0920]`** | **`0.922x`** | **`0.9993 [0.9927, 1.0059]`** | **`312.2 -> 312.2`** | **`1.000`** |
| `silesia:fresh` | 20 | 2.246 | 2.288 | `0.9819 [0.9769, 0.9871]` | `1.018x` | `0.9356 [0.9321, 0.9392]` | `335.6 -> 334.9` | `0.998` |
| `silesia:cli` | 1 | 0.573 | 0.904 | `0.6339 [0.6313, 0.6365]` | `1.578x` | `0.6328 [0.6301, 0.6354]` | `81.1 -> 67.2` | `0.829` |
| `silesia:cli` | 4 | 1.662 | 1.695 | `0.9802 [0.9776, 0.9829]` | `1.020x` | `0.9768 [0.9751, 0.9786]` | `121.5 -> 121.3` | `0.998` |
| `silesia:cli` | 10 | 2.535 | 2.572 | `0.9857 [0.9726, 0.9990]` | `1.014x` | `0.9738 [0.9662, 0.9815]` | `108.0 -> 106.8` | `0.989` |
| `silesia:cli` | 20 | 2.597 | 2.636 | `0.9852 [0.9775, 0.9930]` | `1.015x` | `0.9838 [0.9794, 0.9881]` | `132.4 -> 131.1` | `0.990` |

## 4. Comparison vs v1 and What Was Learned (`RULES C3`)

1. **What was expected and what happened:** Targeted `work_cv`/`write_cv` wakeups worked as predicted at `20T` (cutting `fresh:20t` CPU by `-6.7%` on `wd-256` and `-6.4%` on `silesia`, clearing `wd-256:fresh:20t` from `1.0061 [1.0007, 1.0115]` to `1.0044 [0.9961, 1.0127]`, speeding up `silesia:fresh:20t` to `1.018x`, `wd-256:stream:20t` to `1.080x`, and `wd-256:cli:20t` to `1.052x`). However, at `10T` (matching the 10 physical cores of the i9-10900K) under writer-bound `fresh`, targeted `notify_one()` regressed wall time by `+7.5%` on `wd-256` (`2.982 -> 2.774 GB/s`) and `+8.5%` on `silesia` (`2.419 -> 2.230 GB/s`) with neutral CPU (`1.003x` / `0.999x`), dropping active CPU utilization from `4.78 -> 4.46` (`wd-256`) and `7.08 -> 6.52` (`silesia`).
2. **What was learned about the mechanism:** At `T = 10` on a 10C/20T CPU under `fresh` writer backpressure, `notify_one()` wakes a single futex waiter on the kernel's wake-affine path (often co-locating with the waking writer thread or leaving idle cores in deeper C-states/lower clocks), dragging `10T` `fresh` down to `20T`'s throughput (`~2.77 GB/s` on `wd-256`). Meanwhile, across both `v1` and `v2`, `C2` (`src/decode/direct.rs`) reproduced rock-solid single-worker gains (`1.49–1.63x` `stream`/`cli`, `1.13–1.34x` `fresh`, `-17%` to `-20%` RSS), and `C1+C3` reproduced `1.5–8.0%` gains on every `4/10/20T` `stream` and `cli` cell.
3. **Next experiment value:** Under `PROTOCOL.md` §11, no further rescue of this combined arm is run without reopening. The highest-value next candidate (if reopened) is a **strictly narrower `C2`-only** PR (leaving `pipeline()` untouched so parallel `fresh` cannot regress from pipeline changes), or a separate targeted study of `C1`/`C3` vs `fresh` page-faulting.

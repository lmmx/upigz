# Result: Physical i9 Qualification of upigz 0.1.1 Candidate (C1+C2+C3) vs Released 0.1.0

**30 December 2026 · Receipt for `bench-i9-qual-0-1-1` (RULES B4, C2, C5).**

## 1. Verdict and Provenance

- **Outcome:** **`VALID: FAIL (primary_no_loss)`**
- **Disposition:** Candidate commit `80776bee422799fc0653fb907a51f83344bff56c` (head `2087b747227a3e0d14c70a3f26546806dc5cecf4`) is **not adopted** and **not released as `0.1.1`**. Per RULES B4 and C2, this verdict stands permanently without reinterpretation or gate relaxation.
- **Submission comment:** PR #2 comment `8227663490` (started `2026-12-30T16:29:17Z`, completed `2026-12-30T16:39:00Z`, 9m 42s wall time)
- **Readback LOG:** PR #2 comment `8227879834`
- **Evidence archive:** `evidence` branch commit `fd0cd0f2632a16aeed6a28d04948a88bcfcd5324`, tarball `i9-qual-0-1-1/20261230T162918Z.tar.gz`, SHA-256 `30a3b9830293729b350ca8a906bf576a6dec871ae2aff442d91acfd7841b0a44`
- **Machine:** `louis-3xs`, `Intel(R) Core(TM) i9-10900K CPU @ 3.70GHz`, 1 socket, 10 cores, 20 logical CPUs (`0..19`), non-virtual, Linux `6.8.0-57-generic`, no CPU quota, THP `always [madvise] never`
- **Baseline:** Exact published `upigz-0.1.0.crate` (`92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`, VCS commit `51a749245555a530501068bec645f311b0f9a322`)
- **Integrity checks (independently replayed):**
  - Tarball SHA-256 matched; 14/14 `SHA256SUMS` entries matched.
  - 48/48 pre-warmup byte-exactness checks (`checks.jsonl`) returned `true`.
  - All 3,799 per-sample health snapshots (`health.jsonl`) passed (`41.0–73.0 °C`, zero thermal throttles, stable governor, no CPU quota).
  - Independent `protocol.score()` replay on all 2,952 `samples.jsonl` rows reproduced `report.json` identically.

## 2. Gate Summary and A/A Controls

| Gate | Status | Details |
|---|---|---|
| `primary_1t_gain` | **PASS** | `wd-256` 1T: `stream` `0.6701 [0.6669, 0.6734]` (`1.492x`), `cli` `0.6645 [0.6609, 0.6681]` (`1.505x`), `fresh` `0.8852 [0.8815, 0.8889]` (`1.130x`) |
| `primary_no_loss` | **FAIL** | 1 failing cell: `wd-256:fresh:20t` `ratio=1.0061 [1.0007, 1.0115]` (`base 2.764 -> cand 2.747 GB/s`, `+0.56 ms` median wall despite `-0.97%` CPU time) |
| `secondary_bounded` | **PASS** | `silesia` 1T faster beyond noise on all 3 contracts (`1.630x / 1.336x / 1.581x`); worst 4/10/20T point ratio `1.0039` (`fresh:10t`) |
| `memory_bound` | **PASS** | All 24 cells `rss_ratio <= 1.003`; 1T `stream`/`cli` median peak RSS `-19.9%` on `wd-256` and `-17.1%` on `silesia` |

All 6 A/A controls (`base_10 / dup_10`, required inside `[0.95, 1.05]`) passed:

| Step | A/A ratio [95% CI] | Status |
|---|---|---|
| `wd-256:stream` | `1.0279 [1.0073, 1.0491]` | PASS |
| `wd-256:fresh` | `0.9993 [0.9919, 1.0067]` | PASS |
| `wd-256:cli` | `0.9935 [0.9667, 1.0211]` | PASS |
| `silesia:stream` | `1.0016 [0.9920, 1.0112]` | PASS |
| `silesia:fresh` | `1.0010 [0.9942, 1.0079]` | PASS |
| `silesia:cli` | `0.9999 [0.9891, 1.0108]` | PASS |

## 3. Full 24-Cell Results

Wall ratio is `cand_ns / base_ns` (`< 1.0` faster, `> 1.0` slower); CPU ratio is `cand_cpu_ns / base_cpu_ns`.

| Cell | T | Base GB/s | Cand GB/s | Wall ratio [95% CI] | Speedup | CPU ratio [95% CI] | RSS med MiB (base -> cand) | RSS ratio |
|---|---:|---:|---:|---|---:|---|---|---:|
| `wd-256:stream` | 1 | 1.034 | 1.544 | `0.6701 [0.6669, 0.6734]` | `1.492x` | `0.6858 [0.6826, 0.6890]` | `50.3 -> 40.3` | `0.801` |
| `wd-256:stream` | 4 | 3.615 | 3.703 | `0.9763 [0.9702, 0.9824]` | `1.024x` | `0.9800 [0.9777, 0.9823]` | `79.8 -> 79.9` | `1.002` |
| `wd-256:stream` | 10 | 7.818 | 8.355 | `0.9357 [0.9157, 0.9561]` | `1.069x` | `0.9525 [0.9404, 0.9648]` | `69.7 -> 69.5` | `0.998` |
| `wd-256:stream` | 20 | 7.228 | 7.774 | `0.9297 [0.9079, 0.9521]` | `1.076x` | `0.9518 [0.9370, 0.9668]` | `99.8 -> 99.5` | `0.998` |
| `wd-256:fresh` | 1 | 1.042 | 1.177 | `0.8852 [0.8815, 0.8889]` | `1.130x` | `0.7232 [0.7201, 0.7263]` | `307.8 -> 296.1` | `0.962` |
| `wd-256:fresh` | 4 | 2.863 | 2.878 | `0.9947 [0.9884, 1.0011]` | `1.005x` | `0.9773 [0.9725, 0.9820]` | `352.2 -> 352.3` | `1.000` |
| `wd-256:fresh` | 10 | 3.001 | 3.001 | `1.0001 [0.9932, 1.0071]` | `1.000x` | `0.9774 [0.9738, 0.9809]` | `329.7 -> 329.6` | `1.000` |
| **`wd-256:fresh`** | **20** | **2.764** | **2.747** | **`1.0061 [1.0007, 1.0115]`** | **`0.994x`** | **`0.9903 [0.9842, 0.9963]`** | **`355.6 -> 355.5`** | **`1.000`** |
| `wd-256:cli` | 1 | 0.970 | 1.460 | `0.6645 [0.6609, 0.6681]` | `1.505x` | `0.6637 [0.6601, 0.6673]` | `50.3 -> 40.3` | `0.801` |
| `wd-256:cli` | 4 | 2.918 | 2.978 | `0.9797 [0.9759, 0.9834]` | `1.021x` | `0.9781 [0.9752, 0.9810]` | `80.1 -> 79.8` | `0.996` |
| `wd-256:cli` | 10 | 5.220 | 5.384 | `0.9695 [0.9436, 0.9961]` | `1.031x` | `0.9630 [0.9425, 0.9839]` | `69.5 -> 69.4` | `0.998` |
| `wd-256:cli` | 20 | 4.792 | 4.984 | `0.9614 [0.9486, 0.9744]` | `1.040x` | `0.9381 [0.9261, 0.9502]` | `99.8 -> 99.5` | `0.997` |
| `silesia:stream` | 1 | 0.616 | 1.004 | `0.6136 [0.6114, 0.6158]` | `1.630x` | `0.6376 [0.6356, 0.6397]` | `81.1 -> 67.2` | `0.829` |
| `silesia:stream` | 4 | 2.132 | 2.182 | `0.9769 [0.9745, 0.9793]` | `1.024x` | `0.9784 [0.9767, 0.9802]` | `121.2 -> 121.6` | `1.003` |
| `silesia:stream` | 10 | 3.787 | 3.917 | `0.9669 [0.9553, 0.9786]` | `1.034x` | `0.9730 [0.9671, 0.9790]` | `107.6 -> 107.2` | `0.996` |
| `silesia:stream` | 20 | 4.052 | 4.220 | `0.9604 [0.9558, 0.9650]` | `1.041x` | `0.9882 [0.9844, 0.9920]` | `132.2 -> 131.3` | `0.994` |
| `silesia:fresh` | 1 | 0.619 | 0.827 | `0.7483 [0.7451, 0.7515]` | `1.336x` | `0.6746 [0.6720, 0.6772]` | `283.1 -> 269.2` | `0.951` |
| `silesia:fresh` | 4 | 2.048 | 2.094 | `0.9783 [0.9753, 0.9813]` | `1.022x` | `0.9865 [0.9835, 0.9895]` | `326.5 -> 326.8` | `1.001` |
| `silesia:fresh` | 10 | 2.413 | 2.403 | `1.0039 [0.9957, 1.0121]` | `0.996x` | `0.9796 [0.9760, 0.9832]` | `312.3 -> 312.2` | `1.000` |
| `silesia:fresh` | 20 | 2.243 | 2.259 | `0.9928 [0.9862, 0.9994]` | `1.007x` | `0.9868 [0.9833, 0.9903]` | `335.7 -> 335.0` | `0.998` |
| `silesia:cli` | 1 | 0.574 | 0.907 | `0.6324 [0.6299, 0.6350]` | `1.581x` | `0.6313 [0.6288, 0.6339]` | `81.1 -> 67.2` | `0.829` |
| `silesia:cli` | 4 | 1.665 | 1.691 | `0.9844 [0.9817, 0.9871]` | `1.016x` | `0.9810 [0.9793, 0.9827]` | `121.9 -> 121.8` | `1.000` |
| `silesia:cli` | 10 | 2.532 | 2.570 | `0.9852 [0.9744, 0.9960]` | `1.015x` | `0.9777 [0.9709, 0.9845]` | `108.1 -> 107.0` | `0.990` |
| `silesia:cli` | 20 | 2.597 | 2.640 | `0.9836 [0.9759, 0.9912]` | `1.017x` | `0.9872 [0.9836, 0.9909]` | `132.2 -> 131.1` | `0.992` |

## 4. Mechanism Analysis of the Sole Failure (`wd-256:fresh:20t`)

Four observations isolate why `wd-256:fresh:20t` regressed by `+0.56 ms` (`+0.61%`, order-independent: `1.0056` when `cand` ran before `base`, `1.0065` when `base` ran before `cand`) while every `stream` and `cli` cell improved by `1.5–7.6%` at 4/10/20T and all 24 cells reduced CPU time beyond noise:

1. **Writer-bound backpressure at 20T:** On `wd-256:fresh`, the single main thread copies 256 MiB into a newly allocated `Vec<u8>` (65,536 minor page faults, ~95 ms), while 20 workers decode the file in ~34 ms (`wd-256:stream:20t`). For ~60 ms, `st.ready` stays full (`cap = 22`) and ~18 workers sit parked on `cv.wait` waiting for `st.outs` buffers from the main thread. Even in `0.1.0`, `wd-256:fresh` slows from `89.38 ms` at 10T to `97.10 ms` at 20T (`+7.7 ms`).
2. **Condvar broadcast thundering herd:** `src/decode/stream.rs` shares a single `Condvar` (`cv`) across the writer thread and all workers, calling `cv.notify_all()` after every worker step and every main-thread `sink.write_all`. `strace -c -f` on the archived binaries (`wd-256`, `fresh`, `20T`) records `6,738` (`base`) and `6,615` (`cand`) `futex` calls for only ~153 chunks (~43 futex calls per chunk).
3. **Why faster workers worsened the herd on `fresh:20t`:** Because `C1+C3` cuts chunk worker latency by ~5–7% (`stream:20t` `-7.0%` wall, `-4.8%` CPU), workers finish `Work::Replay` sooner and spend more of the 95 ms window parked on `cv.wait`, increasing spurious wakeups on `cv.notify_all()` and shrinking `cand`'s CPU savings on `wd-256:fresh` from `-2.26%` at 10T to `-0.97%` at 20T while disturbing the main thread's page-faulting `extend_from_slice` loop across SMT siblings (`21` threads on `20` logical CPUs).
4. **Sharpening direction (`PROTOCOL.md` §11):** Splitting `cv` into separate worker and writer condvars (`work_cv` / `write_cv`) with targeted `notify_one()` on single-item production (leaving `notify_all()` for shutdown/fatal) directly removes the ~6,600-call futex thundering herd without weakening any correctness, safety, or acceptance invariant.

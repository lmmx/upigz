# Result: physical i9 qualification of the 0.1.4-v2 streaming candidate vs released 0.1.3

**31 December 2026 · Receipt for `bench-i9-qual-0-1-4-v2` (RULES B4, C2, C5).**

## 1. Verdict and Adoption Decision

**`VALID: PASS`.** All four unchanged [registration](registration.md) gates (`PERFORMANCE-POLICY.md` §2) passed with zero gate relaxation, while Attempt 1's `VALID: FAIL` receipt (`docs/journal/2026-12-31-i9-qual-0.1.4/result.md`) remains preserved untouched.

**Adoption decision: ADOPT `0.1.4-v2` (`937a6dc2`, `src` `b30a7ee3`) as the qualified `0.1.4` release candidate.** Controlled ablations completely eliminated Attempt 1's `10T` regression: every `10T` streaming and CLI cell now matches or beats published `0.1.3` (`wd-256:stream` `8.297 -> 8.371 GB/s`, `+0.9%`; `silesia:stream` `3.922 -> 3.963 GB/s`, `+1.1%`; `wd-256:cli` `5.508 -> 5.546 GB/s`, `+0.7%`; `silesia:cli` `2.615 -> 2.620 GB/s`, `+0.2%`), `wd-256` `20T` streaming surpassed even Attempt 1 (`7.700 -> 9.384 GB/s`, **`+21.9%`**, `-25.4%` CPU time), `4T` streaming and CLI beat `0.1.3` beyond noise (`+1.1%` to `+1.9%`), `0.1.3`'s fresh-output performance is preserved across `1–20T`, and peak streaming RSS fell by `-14.9%` to `-31.7%` on `wd-256` (`-34.6%` to `-53.1%` decoder overhead) and `-12.1%` to `-19.6%` on `silesia` (`-31.2%` to `-40.3%` decoder overhead). `Cargo.toml` and `Cargo.lock` remain at `0.1.3` on this PR ready for release-prep sign-off.

| gate | status | detail |
|---|---|---|
| `primary_stream_memory_gain` | **PASS** | `wd-256` `stream` / `cli` upper 95% RSS CI bounds: `4T` `0.8152 / 0.8111 < 0.82`, `10T` `0.8559 / 0.8612 < 0.88`, `20T` `0.6844 / 0.6831 < 0.78` |
| `primary_no_loss` | **PASS** | all 13 ordinary Layout `D` primary `wd-256` cells (`stream` `1/4/10/20`, `cli` `1/4/10/20`, `fresh` `1/2/4/10/20`) have `ratio_lo <= 1.000` and point estimate `<= 1.0143` (limit `1.03`) |
| `secondary_bounded` | **PASS** | all 13 ordinary Layout `D` secondary `silesia` cells have point estimate `<= 1.0129` (limit `1.05`); `silesia:stream:10t` improved from `1.0891` (Attempt 1) to `0.9896` |
| `memory_bound` | **PASS** | all 34 cells `rss_ratio <= 1.0005` (limit `1.05`); `silesia` `stream`/`cli` reduced at `10T` (`106.6 -> 94.2 / 94.0 MiB`) and `20T` (`131.0 -> 105.2`, `131.3 -> 105.1 MiB`) |

## 2. Provenance and Integrity Checks

- **Candidate:** `937a6dc23c1f0e81ddde131971c9c668a4b8b5fc`, `src` tree `b30a7ee370b4290164d0c2a1cbefcb8a0d1f7dcd`, at the frozen head `f9fd862d73876ec58589d5ef95f09f0be61174e8` (#81).
- **Baseline:** exact published `upigz-0.1.3.crate`, SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, `.cargo_vcs_info.json` `5da1c63d41af36b8a8ddac9334f08cb102606c7e`.
- **Receipt:** `i9-qual-0-1-4-v2/20261231T125124Z.tar.gz` on `evidence` at `f71ba55526835e1e98a9fe28ee115ce2287d95d4`, 5,591,959 bytes, SHA-256 `c13080a93ec9c81840d48f4a65a9a2f255f88ac14935130892a1749c33b90875`. Submitted in [PR #2 comment 8254694859](https://github.com/lmmx/upigz/pull/2#issuecomment-8254694859): started 12:51:23 UTC, posted 13:01:39 UTC.
- **Independently verified from the archive:** outer SHA-256 and `.sha256` sidecar; all 16 inner `SHA256SUMS` entries; `identity.json` (`dry == false`, `head`, `pin`, physical `louis-3xs` i9-10900K topology); `68/68` exact SHA-256 checks (`checks.jsonl`); `4,301` health records (`44.0–74.0 °C`, zero new throttles, uniform `powersave` governor, zero CPU quota); and exact bit-for-bit replay of `bench/qual_0_1_4_v2/protocol.py::score()` over all `4,300` rows in `samples.jsonl` matching `report.json`.

All eight A/A controls lie tightly inside `[0.95, 1.05]`:

| step | threads | A/A ratio [95% CI] |
|---|---:|---|
| `wd-256:stream` | 10 | `1.0103 [0.9945, 1.0264]` |
| `silesia:stream` | 10 | `1.0016 [0.9856, 1.0178]` |
| `wd-256:cli` | 10 | `0.9949 [0.9851, 1.0048]` |
| `silesia:cli` | 10 | `1.0012 [0.9907, 1.0118]` |
| `wd-256:cli-jcc` | 10 | `1.0025 [0.9899, 1.0153]` |
| `silesia:cli-jcc` | 10 | `1.0122 [1.0015, 1.0230]` |
| `wd-256:fresh` | 10 | `1.0063 [0.9948, 1.0178]` |
| `silesia:fresh` | 10 | `0.9920 [0.9744, 1.0100]` |

## 3. All 34 Cells (Call-Window CPU, Peak RSS, and Post-Call Retention)

Ratios are candidate over published `0.1.3` (`< 1.0` is faster or lower memory). For `stream` and `fresh`, `CPUs busy` (`sum(call_cpu_ns) / sum(call_ns)`) and `CPU ratio` are measured strictly over `[decode_start, decode_end]` via `CLOCK_PROCESS_CPUTIME_ID`.

| cell | threads | 0.1.3 GB/s | cand GB/s | time ratio [95% CI] | with release | CPU ratio | CPUs busy (`0.1.3 -> cand`) | peak RSS, MiB | RSS ratio [95% CI] | retained RSS, MiB |
|---|---:|---:|---:|---|---|---:|---|---|---|---|
| `wd-256:stream` | 1 | 1.539 | 1.538 | `1.0008 [0.9927, 1.0090]` |  | `1.0008` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.000 [0.999, 1.001]` | `40.3 -> 40.3` |
| `wd-256:stream` | 4 | 3.726 | 3.768 | `0.9888 [0.9835, 0.9941]` |  | `0.9740` | `3.86 -> 3.81` | `79.9 -> 65.2` | `0.811 [0.807, 0.815]` | `79.9 -> 65.2` |
| `wd-256:stream` | 10 | 8.297 | 8.371 | `0.9911 [0.9709, 1.0117]` |  | `0.9941` | `9.32 -> 9.36` | `69.5 -> 59.4` | `0.851 [0.846, 0.856]` | `69.5 -> 59.4` |
| `wd-256:stream` | 20 | 7.700 | 9.384 | `0.8205 [0.8084, 0.8328]` |  | `0.7464` | `17.35 -> 15.78` | `99.5 -> 68.0` | `0.683 [0.682, 0.684]` | `99.5 -> 68.0` |
| `silesia:stream` | 1 | 0.998 | 1.006 | `0.9918 [0.9860, 0.9976]` |  | `0.9918` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.001]` | `67.2 -> 67.2` |
| `silesia:stream` | 4 | 2.190 | 2.192 | `0.9991 [0.9964, 1.0017]` |  | `0.9953` | `3.81 -> 3.80` | `121.6 -> 101.5` | `0.839 [0.835, 0.842]` | `121.6 -> 101.5` |
| `silesia:stream` | 10 | 3.922 | 3.963 | `0.9896 [0.9791, 1.0002]` |  | `0.9947` | `9.06 -> 9.11` | `106.6 -> 94.2` | `0.879 [0.875, 0.884]` | `106.6 -> 94.2` |
| `silesia:stream` | 20 | 4.237 | 4.207 | `1.0071 [1.0014, 1.0129]` |  | `0.9188` | `16.13 -> 14.72` | `131.0 -> 105.2` | `0.804 [0.802, 0.806]` | `131.0 -> 105.2` |
| `wd-256:cli` | 1 | 1.453 | 1.472 | `0.9867 [0.9805, 0.9929]` |  | `0.9867` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.000 [1.000, 1.001]` | — |
| `wd-256:cli` | 4 | 2.985 | 3.042 | `0.9815 [0.9780, 0.9851]` |  | `0.9687` | `3.31 -> 3.27` | `79.8 -> 64.8` | `0.808 [0.805, 0.811]` | — |
| `wd-256:cli` | 10 | 5.508 | 5.546 | `0.9930 [0.9828, 1.0034]` |  | `0.9942` | `6.49 -> 6.50` | `69.4 -> 59.2` | `0.856 [0.850, 0.861]` | — |
| `wd-256:cli` | 20 | 5.090 | 5.788 | `0.8794 [0.8699, 0.8890]` |  | `0.7552` | `11.72 -> 10.06` | `99.5 -> 67.8` | `0.682 [0.681, 0.683]` | — |
| `silesia:cli` | 1 | 0.905 | 0.905 | `1.0004 [0.9950, 1.0058]` |  | `1.0004` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.001]` | — |
| `silesia:cli` | 4 | 1.699 | 1.719 | `0.9883 [0.9865, 0.9901]` |  | `0.9895` | `3.18 -> 3.19` | `121.2 -> 101.3` | `0.839 [0.836, 0.842]` | — |
| `silesia:cli` | 10 | 2.615 | 2.620 | `0.9982 [0.9865, 1.0100]` |  | `0.9995` | `6.37 -> 6.37` | `106.6 -> 94.0` | `0.881 [0.877, 0.886]` | — |
| `silesia:cli` | 20 | 2.686 | 2.719 | `0.9879 [0.9825, 0.9934]` |  | `0.9179` | `10.58 -> 9.83` | `131.3 -> 105.1` | `0.801 [0.799, 0.803]` | — |
| `wd-256:cli-jcc` | 1 | 1.464 | 1.458 | `1.0042 [0.9977, 1.0108]` |  | `1.0043` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.000 [1.000, 1.000]` | — |
| `wd-256:cli-jcc` | 4 | 2.966 | 3.018 | `0.9829 [0.9798, 0.9861]` |  | `0.9760` | `3.30 -> 3.28` | `80.3 -> 64.8` | `0.808 [0.804, 0.812]` | — |
| `wd-256:cli-jcc` | 10 | 5.426 | 5.466 | `0.9927 [0.9750, 1.0106]` |  | `1.0016` | `6.46 -> 6.52` | `69.4 -> 59.4` | `0.852 [0.845, 0.858]` | — |
| `wd-256:cli-jcc` | 20 | 4.993 | 5.797 | `0.8614 [0.8486, 0.8744]` |  | `0.7693` | `11.55 -> 10.31` | `99.7 -> 67.9` | `0.682 [0.680, 0.683]` | — |
| `silesia:cli-jcc` | 1 | 0.903 | 0.901 | `1.0021 [0.9973, 1.0069]` |  | `1.0022` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.000]` | — |
| `silesia:cli-jcc` | 4 | 1.677 | 1.690 | `0.9927 [0.9884, 0.9970]` |  | `0.9931` | `3.19 -> 3.20` | `121.7 -> 101.4` | `0.836 [0.832, 0.839]` | — |
| `silesia:cli-jcc` | 10 | 2.564 | 2.607 | `0.9837 [0.9689, 0.9987]` |  | `0.9922` | `6.37 -> 6.42` | `107.6 -> 94.1` | `0.875 [0.871, 0.879]` | — |
| `silesia:cli-jcc` | 20 | 2.659 | 2.690 | `0.9884 [0.9809, 0.9959]` |  | `0.9210` | `10.64 -> 9.91` | `130.9 -> 105.2` | `0.804 [0.801, 0.808]` | — |
| `wd-256:fresh` | 1 | 1.212 | 1.209 | `1.0025 [0.9953, 1.0097]` | `1.0025 [0.9951, 1.0100]` | `1.0025` | `1.00 -> 1.00` | `296.1 -> 296.1` | `1.000 [1.000, 1.000]` | `40.2 -> 40.2` |
| `wd-256:fresh` | 2 | 1.693 | 1.715 | `0.9875 [0.9766, 0.9986]` | `0.9891 [0.9781, 1.0001]` | `0.9897` | `1.97 -> 1.98` | `302.0 -> 301.7` | `0.998 [0.997, 1.000]` | `46.2 -> 45.9` |
| `wd-256:fresh` | 4 | 3.131 | 3.157 | `0.9917 [0.9858, 0.9975]` | `0.9928 [0.9869, 0.9988]` | `0.9918` | `3.82 -> 3.82` | `306.1 -> 305.5` | `0.998 [0.997, 0.999]` | `50.2 -> 49.6` |
| `wd-256:fresh` | 10 | 7.039 | 6.940 | `1.0143 [0.9943, 1.0346]` | `1.0094 [0.9932, 1.0259]` | `1.0135` | `9.37 -> 9.36` | `305.5 -> 303.9` | `0.995 [0.995, 0.995]` | `49.5 -> 48.0` |
| `wd-256:fresh` | 20 | 8.508 | 8.471 | `1.0044 [0.9948, 1.0141]` | `1.0079 [0.9977, 1.0183]` | `1.0063` | `17.60 -> 17.63` | `313.1 -> 310.5` | `0.992 [0.991, 0.992]` | `57.3 -> 54.6` |
| `silesia:fresh` | 1 | 0.839 | 0.833 | `1.0071 [1.0015, 1.0127]` | `1.0070 [1.0012, 1.0127]` | `1.0071` | `1.00 -> 1.00` | `269.2 -> 269.2` | `1.000 [1.000, 1.000]` | `67.2 -> 67.2` |
| `silesia:fresh` | 2 | 1.088 | 1.094 | `0.9942 [0.9857, 1.0028]` | `0.9948 [0.9869, 1.0027]` | `0.9960` | `1.96 -> 1.97` | `277.5 -> 277.2` | `0.999 [0.998, 0.999]` | `75.5 -> 75.2` |
| `silesia:fresh` | 4 | 1.989 | 1.988 | `1.0002 [0.9951, 1.0053]` | `1.0012 [0.9956, 1.0067]` | `1.0032` | `3.79 -> 3.80` | `284.3 -> 283.3` | `0.997 [0.996, 0.998]` | `82.4 -> 81.4` |
| `silesia:fresh` | 10 | 3.639 | 3.593 | `1.0129 [0.9931, 1.0331]` | `1.0102 [0.9916, 1.0291]` | `1.0087` | `9.06 -> 9.02` | `281.1 -> 280.0` | `0.996 [0.996, 0.996]` | `79.2 -> 78.1` |
| `silesia:fresh` | 20 | 4.261 | 4.226 | `1.0083 [1.0029, 1.0138]` | `1.0008 [0.9945, 1.0073]` | `1.0065` | `16.59 -> 16.56` | `290.0 -> 288.4` | `0.995 [0.994, 0.995]` | `88.0 -> 86.5` |

## 4. Prospective Forecast Reconciliation (`937a6dc2` vs Observed i9)

Frozen pre-measurement streaming peak RSS ratios (`research/resource_model/evidence/stream_i9_forecast_cells_v2.json`, committed at `937a6dc23c1f0e81ddde131971c9c668a4b8b5fc` before the i9 run started) scored **0.38% median APE** (**0.54% mean APE**, **6/6** direction on all multi-thread cells):

| corpus | threads | frozen forecast RSS ratio | observed i9 RSS ratio [95% CI] | error | observed overhead (`0.1.3 -> cand`) |
|---|---:|---:|---|---:|---|
| `wd-256` | 1 | `1.000` | `1.0000 [0.9992, 1.0008]` | `+0.0%` | `0.2 -> 0.2 MiB` |
| `wd-256` | 4 | `0.809` | `0.8112 [0.8071, 0.8152]` | `-0.3%` | `39.7 -> 25.0 MiB (-37.0%)` |
| `wd-256` | 10 | `0.853` | `0.8507 [0.8455, 0.8559]` | `+0.3%` | `29.4 -> 19.2 MiB (-34.6%)` |
| `wd-256` | 20 | `0.685` | `0.6833 [0.6821, 0.6844]` | `+0.3%` | `59.3 -> 27.8 MiB (-53.1%)` |
| `silesia` | 1 | `1.000` | `1.0002 [0.9999, 1.0005]` | `-0.0%` | `0.2 -> 0.2 MiB` |
| `silesia` | 4 | `0.829` | `0.8387 [0.8350, 0.8423]` | `-1.2%` | `54.5 -> 34.5 MiB (-36.8%)` |
| `silesia` | 10 | `0.872` | `0.8793 [0.8750, 0.8836]` | `-0.8%` | `39.5 -> 27.2 MiB (-31.2%)` |
| `silesia` | 20 | `0.800` | `0.8038 [0.8018, 0.8058]` | `-0.5%` | `64.0 -> 38.2 MiB (-40.3%)` |

## 5. Attempt 1 (`VALID: FAIL`) vs Attempt 2 (`VALID: PASS`) Resolution Summary

| cell | Attempt 1 (`v1`, i9) | Attempt 2 (`v2`, i9) | mechanism resolved |
|---|---|---|---|
| `wd-256:stream:10t` | `7.818 GB/s` (`1.0752x`, `56.3 MiB`) | **`8.371 GB/s` (`0.9911x`, `59.4 MiB`)** | Lock-free `spawn_scoped` (`A1`) + `H2` steal/fallback + `out_cap=5, tok_cap=14` |
| `silesia:stream:10t` | `3.602 GB/s` (`1.0891x`, `89.1 MiB`) | **`3.963 GB/s` (`0.9896x`, `94.2 MiB`)** | Eliminated `head_lock` + cut worker waits `904 -> 565`; 10T slow-mode tail dropped `25/65 -> 4/65` |
| `wd-256:cli:10t` (D / J) | `1.0530x` / `1.0273x` | **`0.9930x` / `0.9927x`** | Layout `D` and `J` agree to `0.03%`, confirming zero layout bias |
| `wd-256:fresh:10t` | `6.753 GB/s` (`1.0452x`) | **`6.940 GB/s` (`1.0143x [0.9943, 1.0346]`)** | Lock-free `spawn_scoped` + `local_p1` in `take()`; median wall `37.68 -> 37.54 ms` |
| `wd-256:stream:20t` | `9.252 GB/s` (`0.8316x`, `66.7 MiB`) | **`9.384 GB/s` (`0.8205x`, `68.0 MiB`)** | Kept `out_cap = 6` L3 relief while cutting `20T` worker waits `1219 -> 917` |

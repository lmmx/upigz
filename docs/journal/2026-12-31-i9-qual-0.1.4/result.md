# Result: physical i9 qualification of the 0.1.4 streaming candidate vs released 0.1.3

**31 December 2026 · Receipt for `bench-i9-qual-0-1-4` (RULES B4, C2, C5).**

## 1. Verdict and Adoption Decision

**`VALID: FAIL (primary_no_loss, secondary_bounded)`.** Two of the [registration](registration.md)'s four gates passed with large margins and two failed at `10` threads. The verdict stands verbatim and no gate is changed (RULES C2).

**Adoption decision: Do NOT adopt or release `0.1.4` from this candidate.** Although peak streaming RSS fell by `-18.5%` to `-33.1%` (`-37.3%` to `-55.5%` decoder overhead) across `4/10/20T` and `wd-256` `20T` streaming shattered `0.1.3`'s speed record (`7.693 -> 9.252 GB/s`, `+20.3%`, `-24.9%` CPU time), the `-7.0%` loss on primary `wd-256` `10T` streaming (`8.407 -> 7.818 GB/s`), `-8.2%` loss on `silesia` `10T` streaming (`3.923 -> 3.602 GB/s`), and `-4.3%` loss on `wd-256` `10T` fresh (`7.059 -> 6.753 GB/s`) are disproportionate against the goal of preserving `0.1.3`'s `~8.36–8.41 GB/s` 10-thread streaming throughput. `Cargo.toml` and `Cargo.lock` remain unchanged at `0.1.3`.

| gate | status | detail |
|---|---|---|
| `primary_stream_memory_gain` | **PASS** | `wd-256` `stream` and `cli` upper 95% RSS CI bounds: `4T` `0.815 / 0.810 < 0.82`, `10T` `0.815 / 0.814 < 0.88`, `20T` `0.671 / 0.670 < 0.78` |
| `primary_no_loss` | **FAIL** | `wd-256:stream:10t` `1.0752 [1.0442, 1.1072]`; `wd-256:cli:10t` `1.0530 [1.0305, 1.0760]`; `wd-256:fresh:10t` `1.0452 [1.0200, 1.0710]`; `wd-256:fresh:20t` `1.0089 [1.0006, 1.0173]` |
| `secondary_bounded` | **FAIL** | `silesia:stream:10t` `1.0891` and `silesia:cli:10t` `1.0603` (limit `1.05`) |
| `memory_bound` | **PASS** | all 34 cells `rss_ratio <= 1.001` (limit `1.05`); `silesia` `stream`/`cli` reduced at `10T` (`107.1 -> 89.1 MiB`, `-16.8%`) and `20T` (`131.2 -> 103.7 MiB`, `-21.0%`) |

## 2. Provenance and Integrity Checks

- **Candidate:** `d5e9c8049f107b3b2ccf9a67a9050b237533fb86`, `src` tree `99cc5e65b838c353e735c50e491710aa8a1cd7d6`, at the frozen head `03ed5e1ba84a95d9b9b7a69d2328ce7887c7ac91` (#81).
- **Baseline:** exact published `upigz-0.1.3.crate`, SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, `.cargo_vcs_info.json` `5da1c63d41af36b8a8ddac9334f08cb102606c7e`.
- **Receipt:** `i9-qual-0-1-4/20261231T110949Z.tar.gz` on `evidence` at `2b0ed8e5d95cf7d9b45e5bd1a0ca64be55ff0a7a`, 5,597,847 bytes, SHA-256 `355245975a2a847d05900e4fec5ac455ffd79c25c3a525eb22ee48cb876fbc0a`. Submitted in [PR #2 comment 8252515722](https://github.com/lmmx/upigz/pull/2#issuecomment-8252515722): started 11:09:48 UTC, posted 11:20:08 UTC.
- **Independently verified from the archive:** outer SHA-256 and `.sha256` sidecar; all 16 inner `SHA256SUMS` entries; `identity.json` (`dry == false`, `head`, `pin`, physical `louis-3xs` i9-10900K topology); `68/68` exact SHA-256 checks (`checks.jsonl`); `4,301` health records (`43.0–73.0 °C`, zero throttles, uniform `performance` governor, zero CPU quota); and exact bit-for-bit replay of `protocol.score()` over all `4,300` rows in `samples.jsonl` matching `report.json`.

All eight A/A controls lie tightly inside `[0.95, 1.05]`:

| step | threads | A/A ratio [95% CI] |
|---|---:|---|
| `wd-256:stream` | 10 | `0.9997 [0.9875, 1.0121]` |
| `silesia:stream` | 10 | `1.0013 [0.9866, 1.0162]` |
| `wd-256:cli` | 10 | `1.0063 [0.9966, 1.0160]` |
| `silesia:cli` | 10 | `0.9963 [0.9857, 1.0070]` |
| `wd-256:cli-jcc` | 10 | `0.9981 [0.9804, 1.0160]` |
| `silesia:cli-jcc` | 10 | `1.0013 [0.9897, 1.0130]` |
| `wd-256:fresh` | 10 | `0.9990 [0.9851, 1.0132]` |
| `silesia:fresh` | 10 | `0.9984 [0.9865, 1.0104]` |

## 3. All 34 Cells (Call-Window CPU, Peak RSS, and Post-Call Retention)

Ratios are candidate over published `0.1.3` (`< 1.0` is faster or lower memory). For `stream` and `fresh`, `CPUs busy` (`sum(call_cpu_ns) / sum(call_ns)`) and `CPU ratio` are measured strictly over `[decode_start, decode_end]` via `CLOCK_PROCESS_CPUTIME_ID`, correcting the prior harness's lifetime-CPU occupancy inflation (`0.1.3` `wd-256:stream:10t` true call-window occupancy is `9.39` CPUs = `93.9%`, not `99.4%`). Loaded compressed input floor (`Input::open` `VmRSS`) is `40.2 MiB` on `wd-256` (`13.3 ms`) and `67.0 MiB` on `silesia` (`22.4 ms`); dropping `Decoder` returns RSS to `40.3–41.7 MiB` (`wd-256`, `0.69–1.21 ms`) and `67.2–69.2 MiB` (`silesia`, `0.90–1.59 ms`).

| cell | threads | 0.1.3 GB/s | cand GB/s | time ratio [95% CI] | with release | CPU ratio | CPUs busy (`0.1.3 -> cand`) | peak RSS, MiB | RSS ratio [95% CI] | retained RSS, MiB |
|---|---:|---:|---:|---|---|---:|---|---|---|---|
| `wd-256:stream` | 1 | 1.540 | 1.536 | `1.0030 [0.9975, 1.0085]` |  | `1.0030` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.001 [1.000, 1.001]` | `40.3 -> 40.3` |
| `wd-256:stream` | 4 | 3.719 | 4.019 | `0.9254 [0.9212, 0.9296]` |  | `0.9993` | `3.86 -> 4.17` | `79.9 -> 65.1` | `0.810 [0.805, 0.815]` | `79.9 -> 65.1` |
| `wd-256:stream` | 10 | 8.407 | 7.818 | `1.0752 [1.0442, 1.1072]` |  | `1.0297` | `9.39 -> 8.97` | `69.5 -> 56.3` | `0.810 [0.804, 0.815]` | `69.4 -> 56.3` |
| `wd-256:stream` | 20 | 7.693 | 9.252 | `0.8316 [0.8208, 0.8426]` |  | `0.7514` | `17.25 -> 15.59` | `99.7 -> 66.7` | `0.670 [0.669, 0.671]` | `99.7 -> 66.7` |
| `silesia:stream` | 1 | 0.996 | 1.000 | `0.9963 [0.9924, 1.0002]` |  | `0.9963` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.001]` | `67.2 -> 67.2` |
| `silesia:stream` | 4 | 2.188 | 2.323 | `0.9419 [0.9381, 0.9456]` |  | `1.0021` | `3.81 -> 4.06` | `121.6 -> 101.5` | `0.838 [0.834, 0.843]` | `121.6 -> 101.5` |
| `silesia:stream` | 10 | 3.923 | 3.602 | `1.0891 [1.0723, 1.1062]` |  | `1.0181` | `9.06 -> 8.46` | `107.1 -> 89.1` | `0.833 [0.828, 0.837]` | `107.1 -> 89.1` |
| `silesia:stream` | 20 | 4.220 | 4.189 | `1.0073 [0.9987, 1.0159]` |  | `0.9136` | `16.02 -> 14.53` | `131.2 -> 103.7` | `0.792 [0.789, 0.795]` | `131.2 -> 103.7` |
| `wd-256:cli` | 1 | 1.450 | 1.463 | `0.9916 [0.9848, 0.9985]` |  | `0.9916` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.001 [1.001, 1.002]` | — |
| `wd-256:cli` | 4 | 2.976 | 3.233 | `0.9204 [0.9151, 0.9258]` |  | `0.9775` | `3.30 -> 3.51` | `80.2 -> 64.8` | `0.807 [0.804, 0.810]` | — |
| `wd-256:cli` | 10 | 5.435 | 5.162 | `1.0530 [1.0305, 1.0760]` |  | `1.0236` | `6.45 -> 6.26` | `69.2 -> 56.1` | `0.809 [0.804, 0.814]` | — |
| `wd-256:cli` | 20 | 5.022 | 5.763 | `0.8714 [0.8609, 0.8821]` |  | `0.7490` | `11.68 -> 10.03` | `99.4 -> 66.6` | `0.669 [0.668, 0.670]` | — |
| `silesia:cli` | 1 | 0.904 | 0.903 | `1.0014 [0.9962, 1.0067]` |  | `1.0014` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.001]` | — |
| `silesia:cli` | 4 | 1.696 | 1.793 | `0.9459 [0.9431, 0.9487]` |  | `0.9964` | `3.18 -> 3.35` | `121.3 -> 101.4` | `0.840 [0.836, 0.844]` | — |
| `silesia:cli` | 10 | 2.603 | 2.455 | `1.0603 [1.0457, 1.0750]` |  | `1.0201` | `6.34 -> 6.10` | `107.2 -> 89.0` | `0.832 [0.828, 0.836]` | — |
| `silesia:cli` | 20 | 2.664 | 2.677 | `0.9951 [0.9897, 1.0005]` |  | `0.9115` | `10.51 -> 9.62` | `131.2 -> 103.4` | `0.790 [0.787, 0.793]` | — |
| `wd-256:cli-jcc` | 1 | 1.465 | 1.461 | `1.0024 [0.9954, 1.0094]` |  | `1.0023` | `1.00 -> 1.00` | `40.3 -> 40.3` | `1.000 [1.000, 1.001]` | — |
| `wd-256:cli-jcc` | 4 | 2.966 | 3.221 | `0.9208 [0.9176, 0.9240]` |  | `0.9813` | `3.30 -> 3.52` | `80.2 -> 64.9` | `0.807 [0.803, 0.810]` | — |
| `wd-256:cli-jcc` | 10 | 5.371 | 5.228 | `1.0273 [1.0059, 1.0490]` |  | `1.0097` | `6.43 -> 6.32` | `69.2 -> 56.1` | `0.807 [0.800, 0.814]` | — |
| `wd-256:cli-jcc` | 20 | 4.943 | 5.723 | `0.8637 [0.8532, 0.8743]` |  | `0.7580` | `11.55 -> 10.13` | `99.5 -> 66.6` | `0.670 [0.669, 0.671]` | — |
| `silesia:cli-jcc` | 1 | 0.900 | 0.899 | `1.0011 [0.9947, 1.0075]` |  | `1.0013` | `1.00 -> 1.00` | `67.2 -> 67.2` | `1.000 [1.000, 1.000]` | — |
| `silesia:cli-jcc` | 4 | 1.669 | 1.771 | `0.9425 [0.9395, 0.9456]` |  | `0.9928` | `3.19 -> 3.36` | `121.5 -> 101.4` | `0.837 [0.833, 0.841]` | — |
| `silesia:cli-jcc` | 10 | 2.562 | 2.451 | `1.0454 [1.0262, 1.0649]` |  | `1.0107` | `6.36 -> 6.15` | `107.1 -> 88.9` | `0.833 [0.828, 0.837]` | — |
| `silesia:cli-jcc` | 20 | 2.617 | 2.651 | `0.9872 [0.9814, 0.9931]` |  | `0.9113` | `10.52 -> 9.71` | `131.5 -> 103.5` | `0.789 [0.786, 0.792]` | — |
| `wd-256:fresh` | 1 | 1.208 | 1.206 | `1.0009 [0.9931, 1.0087]` | `1.0010 [0.9936, 1.0086]` | `1.0009` | `1.00 -> 1.00` | `296.1 -> 296.1` | `1.000 [1.000, 1.000]` | `40.2 -> 40.2` |
| `wd-256:fresh` | 2 | 1.706 | 1.699 | `1.0036 [0.9938, 1.0135]` | `1.0027 [0.9929, 1.0126]` | `1.0061` | `1.97 -> 1.98` | `302.0 -> 301.7` | `0.998 [0.998, 0.999]` | `46.1 -> 45.9` |
| `wd-256:fresh` | 4 | 3.138 | 3.127 | `1.0034 [0.9980, 1.0088]` | `1.0043 [0.9972, 1.0115]` | `0.9975` | `3.83 -> 3.81` | `306.0 -> 305.5` | `0.997 [0.996, 0.999]` | `50.1 -> 49.6` |
| `wd-256:fresh` | 10 | 7.059 | 6.753 | `1.0452 [1.0200, 1.0710]` | `1.0393 [1.0165, 1.0626]` | `1.0329` | `9.39 -> 9.27` | `305.5 -> 303.9` | `0.995 [0.995, 0.995]` | `49.5 -> 48.0` |
| `wd-256:fresh` | 20 | 8.459 | 8.384 | `1.0089 [1.0006, 1.0173]` | `1.0105 [0.9905, 1.0310]` | `1.0078` | `17.57 -> 17.55` | `313.2 -> 310.3` | `0.991 [0.991, 0.992]` | `57.3 -> 54.5` |
| `silesia:fresh` | 1 | 0.836 | 0.838 | `0.9979 [0.9916, 1.0043]` | `0.9977 [0.9913, 1.0040]` | `0.9979` | `1.00 -> 1.00` | `269.2 -> 269.2` | `1.000 [1.000, 1.000]` | `67.2 -> 67.2` |
| `silesia:fresh` | 2 | 1.090 | 1.088 | `1.0009 [0.9924, 1.0096]` | `1.0001 [0.9915, 1.0087]` | `1.0025` | `1.96 -> 1.97` | `277.5 -> 277.2` | `0.999 [0.998, 0.999]` | `75.6 -> 75.3` |
| `silesia:fresh` | 4 | 1.988 | 1.991 | `0.9987 [0.9951, 1.0023]` | `0.9983 [0.9931, 1.0036]` | `1.0015` | `3.79 -> 3.80` | `284.4 -> 283.4` | `0.997 [0.996, 0.998]` | `82.4 -> 81.4` |
| `silesia:fresh` | 10 | 3.647 | 3.626 | `1.0057 [0.9906, 1.0211]` | `1.0020 [0.9901, 1.0142]` | `1.0046` | `9.08 -> 9.07` | `281.1 -> 280.0` | `0.996 [0.996, 0.996]` | `79.2 -> 78.1` |
| `silesia:fresh` | 20 | 4.265 | 4.239 | `1.0064 [1.0005, 1.0122]` | `1.0040 [0.9930, 1.0152]` | `1.0055` | `16.60 -> 16.59` | `289.9 -> 288.3` | `0.994 [0.994, 0.995]` | `88.0 -> 86.4` |

## 4. Prospective Forecast Reconciliation (`3dc18b3` vs Observed i9)

Frozen pre-measurement streaming peak RSS ratios (`research/resource_model/evidence/stream_i9_forecast_cells.json`, committed at `3dc18b30f9765b81c21bc5e35a2eedbc85f291af` at `10:51:15Z`, 18 minutes before the i9 run started) scored **4.17% median APE** (**3.79% mean APE**, **6/6** direction on all decided multi-thread cells):

| corpus | threads | frozen forecast RSS ratio | observed i9 RSS ratio [95% CI] | error | observed overhead (`0.1.3 -> cand`) |
|---|---:|---:|---|---:|---:|
| `wd-256` | 1 | `1.000` | `1.0007 [1.0001, 1.0014]` | `-0.1%` | `0.2 -> 0.2 MiB` |
| `wd-256` | 4 | `0.779` | `0.8100 [0.8054, 0.8147]` | `-3.8%` | `39.7 -> 24.9 MiB (-37.3%)` |
| `wd-256` | 10 | `0.814` | `0.8097 [0.8044, 0.8150]` | **`+0.5%`** | `29.3 -> 16.1 MiB (-45.1%)` |
| `wd-256` | 20 | `0.700` | `0.6698 [0.6689, 0.6707]` | `+4.5%` | `59.5 -> 26.5 MiB (-55.5%)` |
| `silesia` | 1 | `1.000` | `1.0002 [0.9997, 1.0007]` | `-0.0%` | `0.2 -> 0.2 MiB` |
| `silesia` | 4 | `0.743` | `0.8384 [0.8343, 0.8425]` | `-11.4%` | `54.6 -> 34.5 MiB (-36.8%)` |
| `silesia` | 10 | `0.873` | `0.8326 [0.8280, 0.8372]` | `+4.9%` | `40.1 -> 22.1 MiB (-44.9%)` |
| `silesia` | 20 | `0.832` | `0.7916 [0.7888, 0.7945]` | `+5.1%` | `64.2 -> 36.7 MiB (-42.8%)` |

The model also correctly predicted the **20-thread L3-relief breakthrough**: `wd-256:stream` jumped from `7.693 -> 9.252 GB/s` (`+20.3%`, with `-24.9%` CPU time and `-43.8%` minor page faults) while shedding `33.0 MiB` of RSS.

## 5. Mechanistic Diagnosis of the `10T` Failure

The phase-separated call-window CPU telemetry, Layout `J` control, and `fresh` `10T` control isolate the `10T` regression (`7.5%` on `wd-256:stream`, `8.9%` on `silesia:stream`, `4.5%` on `wd-256:fresh`) into three concrete mechanisms:

1. **Serial mutex-held worker startup (`shared.lock()` held across `spawn_scoped`):** Both `stream.rs` and `fresh.rs` held `shared.lock()` across the entire thread-spawn loop (`10 × spawn_scoped`) to harden the glibc arena `RLIMIT_AS` OOM edge case. Even on `wd-256:fresh:10t` — which has neither `HeadReplay` nor `out_cap` — this contributed to a `+4.5%` (`1.0452x`) wall slowdown and occupancy drop (`9.39 -> 9.27`).
2. **Tight `out_cap = 4` + 11th compute thread (`HeadReplay`) on 10 physical cores:** At `4T` (10 cores), calling-thread `HeadReplay` uses a free 5th core (`cpus 3.86 -> 4.17`, `+8.1%` faster); at `20T` (hyperthreading already saturated and L3 relieved), `out_cap = 6` wins `+20.3%`. At exactly `10T` (10 physical cores), `HeadReplay` competes as an 11th CPU-intensive thread alongside 10 workers while `out_cap = 4` throttles worker Pass-2 replay, dropping call-window occupancy from `9.39 -> 8.97` (`wd-256`) and `9.06 -> 8.46` (`silesia`) even though total CPU time rose only `+1.8%` to `+3.0%` (`+1.0%` on Layout `J`).
3. **Layout `D` JCC branch alignment (`~2.5%` on `wd-256:cli:10t`):** Diagnostic Layout `J` narrowed `wd-256:cli:10t` from `1.0530x` to `1.0273x` (`silesia:cli:10t` `1.0603x -> 1.0454x`), confirming that roughly half of the `wd-256` CLI `10T` delta was branch alignment and the remainder was the spawn-lock + `out_cap`/11th-thread scheduling cost above.

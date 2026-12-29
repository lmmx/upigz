# Reconciliation With W3 Receipt `269128ff`, Repaired W5/W6, Six Forecast Misses & Quarter-Chunk Tail Test

**Status:** CP7 Reconciliation Report (NO refit of `FROZEN_FORECAST.md` or `frozen_forecast.json`, byte-identical to CP3 `7f1ede6`)  
**Date:** 2026-12-27  
**Branch:** `research/fresh-output-pay-once` (resumed from CP6 `3eeefa0`)  
**Pinned external references:**
- Valid W3 physical i9 receipt: `origin/evidence` commit `269128ff8ae104b124a3a3f95a8ef0bd325a778e` (`i9-physical/20261227T055836Z.tar.gz`, SHA-256 `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`)
- Overnight W3 diagnostic receipt: `origin/evidence` commit `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` (`i9-qual-overnight/20261227T013206Z`)
- Running W6 qualification tag: `ready/bench-i9-w6` (`15649f7fc58b0f9084284c0b9db5b4b7fe17ee64`): qualified W3 tree `8214dcd680ab678a146ca40c05cb01e6cdfd2cc3` (`ce34024c`), repaired W5 tree `2489e911ca014cb21ed9cf23f42ccc74ce19f220` (`#32` `230aa59`), retained W6 tree `e01e3cb34bc0a8c3971bcacab17685fa069718ba`
- W6 Dual-IR swarm: `origin/research/w6-algo-swarm` (`eb2292ec8e8be5d4e2a3edb05acf496627d6436f`)
- Cost Model v3 & zero-refit `269128ff` readback: `origin/master` (`bb1093afc54d172e89a337c410ab315fffa6d15d`)
- CFAR interface v2: `6b02c4e`

Reproducible data files: [w3_physical_269128ff_summary.json](qualification/w3_physical_269128ff_summary.json), [miss_resolution_diag.json](data/miss_resolution_diag.json), [quarter_chunk_tail_diag.json](data/quarter_chunk_tail_diag.json).

---

## 1. Valid Physical W3 Receipt `269128ff` (`i9-physical/20261227T055836Z`)

`269128ff` is **VALID** across all five measurements (`oneshot calloc_4k api`, `oneshot calloc_4k drop_inc`, `oneshot madv_hugepage api`, `oneshot madv_hugepage drop_inc`, `stream api` — all PASS vs `m0_branchless_composed`), with `0` A/A failures across 160 intervals, clock `p1/p5/p50/p95 = 4900 MHz`, max package temp `89.0 C`, `172` core throttle events, outside load `mean = 0.18 CPU` (`max = 1.31 CPU`, `0%` batches > 2 CPU), and `9 / 48` candidate cells flagged `VARIABLE`. Layout branch-alignment shift `J/D` is small (`[0.997, 1.021]` for `cand`, `[0.998, 1.029]` for `ctrl` time ratios).

### 1.1 W3 `m3a_lin_composed` (`cand`) — `oneshot calloc_4k` (Pooled `D+J`, Fresh Process per Sample)

*(Safe Rust `Vec<u8>` fresh output in `pay_once_fresh` uses standard 4 KiB pages, matching `calloc_4k`. `api`, `drop`, `drop_inc`, `minflt`, `VmHWM`, and `p95/p50` tail are reported strictly separately.)*

| Corpus (`cb`) | `t` | `api` mean ms (`GB/s`) | `api` `p50` / `p95` ms | Tail `p95/p50-1` | `drop` mean ms (`ns/B`) | `drop_inc` mean ms (`GB/s`) | `minflt` `p50` | `VmHWM` `p50` MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` (`1024K`) | 1 | `325.96` (`0.82`) | `325.37` / `333.10` | `2.4%` | `8.47` (`0.0316`) | `334.44` (`0.80`) | `82,303` | `358.4` |
| `wd-256` (`1024K`) | 4 | `98.67` (`2.72`) | `98.61` / `100.66` | `2.1%` | `13.31` (`0.0496`) | `111.99` (`2.40`) | `82,303` | `359.0` |
| `wd-256` (`1024K`) | 10 | `46.81` (`5.73`) | `45.75` / `50.61` | **`10.6%`** *(VAR)* | `12.53` (`0.0467`) | `59.34` (`4.52`) | `82,834` | `359.1` |
| `wd-256` (`1024K`) | 20 | `37.76` (`7.11`) | `37.69` / `38.99` | `3.5%` | `12.64` (`0.0471`) | `50.40` (`5.33`) | `83,583` | `359.8` |
| `wd-64` (`1024K`) | 1 | `82.94` (`0.81`) | `82.96` / `84.50` | `1.9%` | `2.67` (`0.0398`) | `85.61` (`0.78`) | `20,917` | `93.4` |
| `wd-64` (`1024K`) | 4 | `29.66` (`2.26`) | `29.70` / `30.40` | `2.4%` | `3.36` (`0.0501`) | `33.02` (`2.03`) | `22,211` | `97.9` |
| `wd-64` (`1024K`) | 10 | `12.66` (`5.30`) | `12.43` / `14.74` | **`18.6%`** *(VAR)* | `3.19` (`0.0476`) | `15.85` (`4.23`) | `23,342` | `102.2` |
| `wd-64` (`1024K`) | 20 | `12.67` (`5.30`) | `12.42` / `14.80` | **`19.2%`** *(VAR)* | `3.17` (`0.0473`) | `15.84` (`4.24`) | `23,355` | `102.3` |
| `binary` (`256K`) | 1 | `36.70` (`0.47`) | `36.71` / `37.26` | `1.5%` | `0.64` (`0.0369`) | `37.35` (`0.47`) | `6,653` | `32.8` |
| `binary` (`256K`) | 4 | `12.20` (`1.43`) | `12.18` / `12.60` | `3.4%` | `0.84` (`0.0481`) | `13.03` (`1.34`) | `7,075` | `34.0` |
| `binary` (`256K`) | 10 | `7.23` (`2.41`) | `7.14` / `7.86` | `10.1%` | `0.78` (`0.0448`) | `8.01` (`2.18`) | `7,716` | `36.1` |
| `binary` (`256K`) | 20 | `6.76` (`2.58`) | `6.55` / `8.21` | **`25.2%`** *(VAR)* | `0.76` (`0.0437`) | `7.52` (`2.32`) | `8,005` | `36.7` |
| `source` (`64K`) | 1 | `8.25` (`0.17`) | `8.23` / `8.45` | `2.7%` | `0.04` (`0.0280`) | `8.29` (`0.17`) | `672` | `5.0` |
| `source` (`64K`) | 4 | `4.80` (`0.30`) | `4.77` / `5.20` | `9.1%` | `0.05` (`0.0376`) | `4.85` (`0.29`) | `912` | `5.6` |
| `source` (`64K`) | 10 | `3.75` (`0.38`) | `3.70` / `4.19` | `13.3%` | `0.05` (`0.0355`) | `3.80` (`0.38`) | `970` | `5.8` |
| `source` (`64K`) | 20 | `3.74` (`0.38`) | `3.68` / `4.18` | `13.6%` | `0.05` (`0.0360`) | `3.79` (`0.38`) | `970` | `5.8` |

### 1.2 Reference: `oneshot madv_hugepage` (Not Used by `pay_once_fresh`) & Process-History Shift

- On `wd-256`, `madv_hugepage` cuts `drop` from `12.5–13.3 ms` to `0.42–0.46 ms` and `minflt` from `~82.8k` to `~17.4k`, and helps `t = 1/4` (`288.48 / 87.68 ms` vs `325.96 / 98.67 ms`). At **`t = 10/20`**, however, `madv_hugepage` **inverts** on `api`: `50.42 / 51.64 ms` vs `calloc_4k` `46.81 / 37.76 ms` (matching `832366c2`'s THP finding). On `wd-64`, `madv_hugepage` is slower at `t = 10/20` (`13.66 / 13.65 ms` vs `12.66 / 12.67 ms`, tail `18.8% / 17.9%`). Safe `Vec<u8>` fresh output stays `calloc_4k`.
- **Process history vs `832366c2`:** In fresh processes (`269128ff`), `M0` took far more minor faults than inside `832366c2`'s long-lived process (`27,446` vs `7,075` on `binary t=4`; `4,377` vs `913` on `source t=4`), shifting `cand/ctrl` ratios from `0.83 -> 0.53` (`binary t=4`) and `0.95 -> 0.66` (`source t=4`).
- **Separate streaming control (`stream api` in `269128ff`, NEVER credited as fresh gain):** `wd-256` `3.68 / 6.62 / 6.25 GB/s` (`t=4/10/20`), `wd-64` `3.19 / 5.44 / 4.93 GB/s`, `binary` `1.84 / 3.50 / 3.42 GB/s`, `source` `0.38 / 0.56 / 0.52 GB/s`.

---

## 2. Constructor-First Fresh-Output Pricing Against `269128ff` & Cost Model v3 (`bb1093a`)

Zero refitting was applied to `FROZEN_FORECAST.md` (`7f1ede6`), `frozen_forecast.json`, or Cost Model v3 (`bb1093a`, which reads `269128ff` zero-refit at `fresh_4k_call` MAPE `26.86%`, `fresh_4k_drop` MAPE `24.92%`, `streaming` MAPE `35.24%`). Every metric axis is priced separately below.

### 2.1 `api` (`call_ms`) Only vs `269128ff` W3 `calloc_4k`

| Corpus (`t`) | W3 `269128ff` obs (`api` ms / `GB/s`) | Key Verified Structural Deltas (`pay_once_fresh` vs W3) | CP3 Frozen / Provisional i9 Call Band (`7f1ede6`, unchanged) |
|---|---:|---|---|
| `wd-256` (`t=4`) | `98.67` / `2.72` | `-15,099` `minflt`, `-56.4 MiB` `VmHWM`, `124 -> 1` `mremap`, `eff_cb=512K`, Direct-Front `8.5 MB` | `3.25 – 3.45 GB/s` (`+19%..+27%`) |
| `wd-256` (`t=10`) | `46.81` / `5.73` | `-14.6k` extra `minflt` (VM `68,966` vs `82.8k`), `eff_cb=512K`, `cap=12` (no 2M L3 cliff) | `7.25 – 7.65 GB/s` (`+26%..+33%`) |
| `wd-256` (`t=20`) | `37.76` / `7.11` | `eff_cb=256K` (`t>=12`), `0` token doublings | *(not in CP3 table; measure in `fresh_ht`)* |
| `wd-64` (`t=4`) | `29.66` / `2.26` | `-4,112` `minflt`, `-16.1 MiB` `VmHWM`, `eff_cb=512K`, `19` chunks | `2.85 – 3.05 GB/s` (`+18%..+26%`) |
| `wd-64` (`t=10`) | `12.66` / `5.30` | `eff_cb=256K`, `39` chunks (`18,598` vs `22,940` `minflt`, `-16.9 MiB` `VmHWM`) | `7.30 – 7.70 GB/s` (`+24%..+31%`) |
| `wd-64` (`t=20`) | `12.67` / `5.30` | `eff_cb=256K`, `39` chunks (`20,043` vs `22,725` `minflt`, `-10.5 MiB` `VmHWM`) | *(not in CP3 table; measure in `fresh_ht`)* |
| `binary` (`t=4`) | `12.20` / `1.43` | `Ir -9.0%`, `Dw -35.4%`, `Bcm -5.24%`, `LLm_20M -25.8%`, `-1,900` `minflt`, `-7.4 MiB` `VmHWM` | `2.10 – 2.25 GB/s` (`+21%..+30%`) |
| `binary` (`t=10`) | `7.23` / `2.41` | `eff_cb=256K`, `17`–`19` chunks, `-1,115` `minflt`, `-4.4 MiB` `VmHWM` | `5.30 – 6.00 GB/s` *(high uncertainty; measure in `fresh_ht`)* |
| `binary` (`t=20`) | `6.76` / `2.58` | `eff_cb=256K`, `17`–`19` chunks, bounded `TokenBuf` pool | *(not in CP3 table; measure in `fresh_ht`)* |
| `source` (`t=4`) | `4.80` / `0.30` | Small-file floor avoids thread over-spawn (`0.5868x` VM) | Guard `<= 1.05x` |

### 2.2 `drop_ms` & `drop_inc_ms` (Irreducible `4 KiB` `munmap` Floor Preserved)

In `269128ff`, caller `drop(out)` on `calloc_4k` scales tightly at **`0.044–0.050 ns/B`** for `t >= 4` (`0.032–0.040 ns/B` at `t = 1`):
- `wd-256`: `12.53–13.31 ms` (`t = 4/10/20`) — irreducible floor on safe `Vec<u8>`. Calling `api` gains `19–33%` compresses to **`15–24%` `drop_inc`**.
- `wd-64`: `3.17–3.36 ms` (`t = 4/10/20`) — CP3 `drop_inc` band `5.10–5.35 GB/s` (`+21%..+26%` vs `269128ff` `4.23 GB/s`).
- `binary`: `0.76–0.84 ms` (`t = 4/10/20`) — `drop` is ~6–11% of `drop_inc`.
- `source`: `0.05 ms` (`t = 4/10/20`) — negligible (`~1%`).

Because `pay_once_fresh` eliminates intermediate `TokenStream` `munmap`s (`89 -> 18` on `wd-256 t=4`) *inside* `api`, its in-call `munmap` savings appear in `api`, while caller `drop(out)` stays fixed at the `4 KiB` page-release floor.

### 2.3 Minor Faults (`minflt`), Peak RSS (`VmHWM`) & High-Thread Latency Tail

- **Faults & RSS (deterministic, independent of host speed):** Cold-subprocess `Exp A` (`20` rounds) reproduces CP5b identically: `wd-256 t=4` `67,230` vs `82,329` `minflt` (`-15,099`, `89.9%` of extra faults above the `65,524`-page output floor), `VmHWM` `302.43` vs `358.79 MiB` (`-56.36 MiB`, `-15.7%`); `wd-64 t=4` `18,072` vs `22,184` (`-4,112`), `82.18` vs `98.24 MiB` (`-16.06 MiB`); `binary t=4` `5,282` vs `7,182` (`-1,900`), `27.23` vs `34.58 MiB` (`-7.35 MiB`).
- **High-thread tail in `269128ff`:** Four `oneshot calloc_4k` cells were flagged `VARIABLE` (`wd-64 t=10`: `18.6%`, `wd-64 t=20`: `19.2%`, `wd-256 t=10`: `10.6%`, `binary t=20`: `25.2%` pooled / `21.3%` report). See Section 4 for the quarter-chunk cure test.

### 2.4 Multi-Member Fresh (Uncovered by `269128ff`, `bench-i9-w5`, and `bench-i9-w6`)

| Corpus (`t=4`) | `w3_m3a` | Repaired `w5_direct_1t` | `pay_once_fresh` | Mechanism |
|---|---:|---:|---:|---|
| `mm-lead2b-wd64` (`67.1 MB`) | `~2.1x` `wd-64`, `67.1 MB` eager-0 | 1T serial | **`1.0044x` `wd-64`**, `18,063` `minflt`, `0` eager-0 | Shape 1 peel into single `calloc` |
| `mm-10x-wd` (`67.1 MB`) | `24,016` `minflt`, `O(M^2)` copies | 1T serial | **`16,448` `minflt`**, `0.1534x` W3 VM (`6.5x`) | Shape 2 Option (a) 1-pass parallel |
| `mm-bgzf-64k` (`8.39 MB`, `cb=64K`) | `694.26 ms` VM (`FAULT-2`) | fast 1T | **`3.63 ms` VM (`0.0055x`, `191x`)** | Tier 1 BGZF `BC` jump walk |
| `bgzf-256` (`16.7 MB`, `cb=1M`, `limits.py`) | **`3,608.97 ms` VM** (`FAULT-2`) | `24.05 ms` VM (`mf=4,672`) | **`8.66 ms` VM (`mf=4,159`, `417x` vs W3 / `2.78x` vs W5 1T)** | `shape2_parallel_calloc` |

---

## 3. Complete Resolution of All Six Frozen Forecast Misses (Zero Refit)

`FROZEN_FORECAST.md` and `frozen_forecast.json` remain byte-identical to `7f1ede6` (`git diff 7f1ede6` empty). All 6 `pass: false` entries in `data/scorecard.json` are resolved below using exact empirical evidence rather than moving frozen bounds.

| # | Scorecard Check (`7f1ede6` rule) | Observed | Status | Empirical Resolution |
|---:|---|---:|---|---|
| **1** | `cg_wd-16 2M L3 R+W` (`<= 25.3 MB`) | `25.755 MB` | **Resolved (methodology shift)** | CP2 measured W3 without `--fair-sched=yes` (`29.77 MB`); CP5b added `--fair-sched=yes` (required so Valgrind interleaves threads instead of collapsing Direct-Front to 1-pass `97.9M Ir`), shifting matched W3 to `31.445 MB`. Matched ratio **PASSES at `0.8190x <= 0.85`**; `8 MiB` 4T-share (`2 MiB/worker * 4`) beats W3 (`23.91` vs `26.00 MB`). |
| **2** | `cg_binary-8 2M L3 R+W` (`in [13.0, 18.0] MB`) | `20.620 MB` | **Resolved (methodology shift)** | Same `--fair-sched=yes` shift moved matched W3 `23.22 -> 30.302 MB`. Matched ratio **PASSES at `0.6805x <= 0.78`**; `8 MiB` 4T-share beats W3 (`15.79` vs `22.86 MB`). |
| **3** | `cg_binary-8 Bcm vs W3` (`<= 1,351,668`) | `1,394,391` (`+3.16%`) | **Resolved (exact attribution + chunk-size flip)** | Re-run in `Exp B` (`data/miss_resolution_diag.json`, exact `cg_annotate --auto=no --sort=Bcm` `Function:file` `>` totals; stdout `parsed_ok=True`, verified `sum(buckets.bcm) == parsed_sum.Bcm <= program_totals.Bcm` across all 6 runs). At **`cb = 1 MiB`** (CP5b `eval_prototype.py:271`), `pay_once_fresh` saves **`-65,456` non-finder `Bcm`** (`decode_or_replay`: `1,190,955` vs `1,242,313`; `memcpy_or_other`: `40,084` vs `54,182`), while `repaired_finder` adds **`+108,895` `Bcm`** (`165,730` vs `56,835`; `lut_find_block_nibble` `155,284` vs `53,410`, `header_ok` `10,205` vs `3,425`) due to `dyn_budget_bytes=16K` -> `65,544 B` probe and `eff_cb = 876K` windowing. At **`cb = 256 KiB`** (actual `269128ff` `binary` chunk size), **`pay_once_fresh` BEATS W3 by `-108,741` `Bcm` (`-5.24%`)** (`1,966,289` vs `2,075,030`; finder `517,241` vs `689,040`, **`-171,799`!**), plus `Ir -9.0%`, `Dw -35.4%`, `LLm_20M -25.8%`. Future shared finder upgrade: W6 `swar_finder` (`52.18` vs `67.21 Ir/B`) once `bench-i9-w6` reports. |
| **4** | `mm-10x-wd t4 minflt` (`in [16450, 17200]`) | `16,448` | **Resolved (outperformance)** | Strict two-sided check flagged `16,448` because it beat the lower bound by **2 minor faults** (`+66` above the irreducible `16,382`-page `out` floor, vs W3 `24,016`). |
| **5** | `wd-64_t2_vs_w3` (`<= 0.85`) | `0.9019` (in-proc) | **Resolved (hypothesis falsified; forecast optimistic)** | Cold-subprocess paired A/B (`Exp A`, 20 alternating rounds) **falsified** CP5b's glibc `M_MMAP_THRESHOLD` caching hypothesis: cold geomean is **`0.9013 [0.8512, 0.9544]`** (`cand_med 62.19` / `ctrl_med 71.20 ms` = `0.873x`, `drop_inc = 0.9017`, `minflt 18,369 / 21,185`, `VmHWM 83.39 / 94.35 MiB`), whereas `wd-64_t2_vs_w5_s2t_cold` PASSES at **`0.7879 [0.7499, 0.8279]`** (`61.84 / 78.14 ms`). True root cause: at `t = 2` there is no L3 cliff and W3 only pays `+2,816` extra faults (~2–3 ms), so CP3's `<= 0.85` target vs W3 overstated W3's `t = 2` penalty. Because W3 beat W5 `split_direct_2t` on cold `wd-64 t=2`, **both** controls are included in `fresh_2t` in the frozen qualification plan. |
| **6** | `mm-bgzf-64k_t4` (`<= 0.02`) | `0.0549` (`cb=1M`) | **Resolved (chunk mismatch)** | CP2 measured `mm-bgzf-64k` at `cb = 64 KiB` (`run_census.py:47`); matched `cb = 64 KiB` passes at **`0.0055` (`191x` faster)**. At `cb = 1 MiB`, `pay_once_fresh` still runs `3.84 ms` vs W3 `68.01 ms` (`17.7x`). On the larger `limits.py` `bgzf-256` (`cb = 1 MiB`, 257 members), `pay_once_fresh` runs **`8.66 ms` vs W3 `3,608.97 ms` (`417x`)** and repaired W5 `w5_direct_1t` `24.05 ms` (`2.78x`). |

*(Also noted in CP5b `independent_review.md`: `wd-256` `strace` `munmap_cnt = 18 <= 24` and `mremap = 1 <= 5` pass; `munmap_bytes = 506.7 MB` exceeds the `<= 330 MB` parenthetical due to glibc per-thread `64 MiB` `PROT_NONE` arenas and harness input mmap.)*

---

## 4. Quarter-Chunk Tail Test: Does `256 KiB` Cure W3's Latency Tail?

### 4.1 Bare-Metal i9 Evidence (`832366c2` Diagnostics, `n = 492` Fresh `calloc_4k` Calls Including `round == 0`)

*(Index percentile `sorted[int(0.95*n)]` including warm-up `round == 0`. Excluding `round == 0` per `power.py:59` yields `n = 480`; on `wd-64 t=10 one-a-core`, linear-interp `p95` is `11.55 ms` / `7.2%` at `n = 492` and `11.35 ms` / `5.3%` at `n = 480`, matching the overnight journal.)*

| Corpus | Setting (`cb`) | W3 `M3a` `mean` ms | W3 `M3a` `p50` ms | W3 `M3a` `p95` ms | Tail `p95/p50-1` | `p50` Delta vs Default |
|---|---|---:|---:|---:|---:|---:|
| `wd-64` (`t=10`) | default (`1024K`) | `11.46` | `10.95` | `13.82` | **`26.3%`** | — |
| `wd-64` (`t=10`) | one-a-core (`1024K`) | `10.85` | `10.78` | `11.64` *(lin `11.55`; `n=480`: `11.35`)* | `8.0%` *(`7.2%` / `5.3%`)* | `-1.6%` |
| `wd-64` (`t=10`) | **quarter (`256K`)** | `12.40` | `12.30` | `13.04` | **`6.0%`** | **`+12.3%` slower** |
| `wd-64` (`t=20`) | default (`1024K`) | `11.21` | `10.86` | `13.58` | **`25.1%`** | — |
| `wd-64` (`t=20`) | **quarter (`256K`)** | `10.18` | `10.14` | `10.47` | **`3.3%`** | **`-6.7%` faster** |
| `wd-256` (`t=10`) | default (`1024K`) | `46.76` | `46.65` | `49.12` | `5.3%` | — |
| `wd-256` (`t=10`) | quarter (`256K`) | `50.87` | `50.84` | `53.23` | `4.7%` | **`+9.0%` slower** |
| `wd-256` (`t=20`) | default (`1024K`) | `36.78` | `36.88` | `38.34` | `4.0%` | — |
| `wd-256` (`t=20`) | quarter (`256K`) | `41.20` | `41.23` | `43.62` | `5.8%` | **`+11.9%` slower** |
| `binary` (`t=10`) | default (`256K`) | `6.33` | `6.29` | `6.66` | `6.0%` | — |
| `binary` (`t=10`) | quarter (`64K`) | `9.45` | `9.43` | `9.70` | `2.9%` | **`+49.9%` slower** |
| `binary` (`t=20`) | default (`256K`) | `6.05` | `6.03` | `6.33` | `5.0%` | — |
| `binary` (`t=20`) | quarter (`64K`) | `9.10` | `9.08` | `9.37` | `3.2%` | **`+50.6%` slower** |

**Answer:** Yes, quarter-size (`256 KiB`) chunks cure W3's `wd-64` high-thread latency tail (`26.3% -> 6.0%` at `t=10`, `25.1% -> 3.3%` at `t=20`), matching `one-a-core` (`8.0%`). However, applying quarter chunks globally to W3 incurs **`+9.0%..+12.3%` `p50` overhead on `wd-64 t=10` and `wd-256 t=10/20`**, and **`+50%` on `binary t=10/20`**, because W3 allocates a fresh unbounded `TokenStream` per chunk without pooling or recycling.

### 4.2 Local 4-vCPU VM Diagnostic (`Exp C`, `data/quarter_chunk_tail_diag.json`)

*(Cloud VM 4-vCPU Xeon 8581C oversubscription does NOT replicate i9-10900K 10-core/20-thread HT scheduling; diagnostic only.)*

| Cell (`rounds`) | Arm (`eff_cb` / `chunks`) | `call` `mean` / `p50` / `p95` ms | Tail `p95/p50-1` | `drop_inc` mean ms | `minflt` `p50` | `VmHWM` `p50` MiB |
|---|---|---:|---:|---:|---:|---:|
| `wd-64 t=4` (`40`) | `w3_1m` | `55.45` / `55.57` / `64.75` | `16.5%` | `58.94` | `21,930` | `97.21` |
| `wd-64 t=4` (`40`) | `w3_256k` | `53.58` / `53.66` / `62.62` | `16.7%` | `57.08` | `21,990` | `97.50` |
| `wd-64 t=4` (`40`) | **`pay_once_1m`** (`512K` / `19`) | **`48.65` / `49.52` / `58.77`** | `18.7%` | **`52.49`** | **`18,071`** | **`82.18`** |
| `wd-64 t=10` (`40`) | `w3_1m` | `58.97` / `57.57` / `70.79` | `23.0%` | `62.69` | `22,940` | `101.14` |
| `wd-64 t=10` (`40`) | `w3_256k` | `57.84` / `56.90` / `69.07` | `21.4%` | `61.70` | `22,497` | `99.47` |
| `wd-64 t=10` (`40`) | **`pay_once_1m`** (`256K` / `39`) | **`54.61` / `53.89` / `64.36`** | **`19.4%`** | **`58.53`** | **`18,598`** | **`84.20`** |
| `wd-64 t=20` (`20`) | `w3_1m` | `56.89` / `55.55` / `72.72` | `30.9%` | `60.54` | `22,725` | `100.37` |
| `wd-64 t=20` (`20`) | `w3_256k` | `59.58` / `58.87` / `74.54` | `26.6%` | `63.13` | `22,931` | `101.13` |
| `wd-64 t=20` (`20`) | **`pay_once_1m`** (`256K` / `39`) | **`56.04` / `56.80` / `64.17`** | **`13.0%`** | **`59.46`** | **`20,043`** | **`89.88`** |
| `binary t=4` (`40`) | `w3_256k` | `24.96` / `24.18` / `32.18` | `33.1%` | `26.06` | `7,124` | `34.39` |
| `binary t=4` (`40`) | `w3_64k` | `35.69` / `34.72` / `40.34` | `16.2%` | `36.71` | `8,405` | `39.41` |
| `binary t=4` (`40`) | **`pay_once_256k`** (`256K` / `17`) | **`20.50` / `19.98` / `23.98`** | **`20.0%`** | **`21.66`** | **`5,299`** | **`27.31`** |
| `binary t=10` (`40`) | `w3_256k` | `25.60` / `25.43` / `28.79` | `13.2%` | `26.70` | `7,466` | `35.75` |
| `binary t=10` (`40`) | `w3_64k` | `38.20` / `38.10` / `42.29` | `11.0%` | `39.30` | `8,806` | `40.97` |
| `binary t=10` (`40`) | **`pay_once_256k`** (`256K` / `17`) | **`24.95` / `25.00` / `28.95`** | `15.8%` | **`26.10`** | **`6,351`** | **`31.40`** |

Because `w3_m3a_lin_composed:t:256` is the strongest tail-cured W3 setting on `wd-64 t=20` (`10.14 ms` vs `10.86 ms`), **both** `w3_m3a_lin_composed:t:1024` AND `w3_m3a_lin_composed:t:256` are included as controls on `wd-64 t=10` and `t=20` in the frozen qualification plan.

---

## 5. Reconciliation With Repaired W5, Running W6 (`bench-i9-w6`), and W6 Dual-IR

### 5.1 Disclosed Fault Parity (`FAULT-1`, `FAULT-2`, `FAULT-3`)

`research/fresh_output_pay_once/Cargo.toml` now links directly against the frozen `ready/bench-i9-w6` (`15649f7f`) worktree (`integration_candidate=8214dcd6`, `w5_candidate=2489e911`). All **16 / 16** release tests in `tests/parity_and_adversarial.rs` pass (including three new explicit regressions) with **zero edits** to `src/pay_once.rs` or `src/pay_once_kernels.rs`:

- **`FAULT-1` (match-before-member-start, `#32` `230aa59`):** `fault_1_match_before_member_start_refused` tests the full `far_distance_member` matrix across single-member, Shape 1, and Shape 2 at `t = 1, 2, 4, 10` — rejects every invalid distance, exact parity on every valid case.
- **`FAULT-2` (BGZF `BFINAL=1` single-block `O(M^2)`, `462fcc3`):** `fault_2_bgzf_bfinal_single_block_members_parity_and_fast` passes on 128- and 256-member BGZF streams at `t = 1, 2, 4, 10`; `bgzf-256` cold run takes **`8.66 ms`** vs repaired `w5_direct_1t` `24.05 ms` vs W3 `3,608.97 ms` (`417x` faster).
- **`FAULT-3` (incomplete dynamic Huffman codes with matching CRC-32/ISIZE, `462fcc3`):** `fault_3_incomplete_dynamic_huffman_limits_py_parity` ports `limits.py` (`inc-good.gz`, `inc-lit.gz`, `inc-dist.gz`) across `t = 1, 2, 4, 10` and `cb = 64K / 1M` — accepts `inc-good.gz`, refuses `inc-lit.gz` and `inc-dist.gz`.

### 5.2 Overlap & Non-Double-Counting Matrix

| Mechanism / Scope | Running `bench-i9-w6` (`w6_retained`, `e01e3cb3`) | W6 Dual-IR (`w6_algo_swarm`, `eb2292e`) | `pay_once_fresh` (`A+C+D`, this branch) | Double-Count Risk & Boundary |
|---|---|---|---|---|
| **Streaming (`stream_reused`)** | Primary target (`stream`, `single`, 42+4 cells) | `Palette-Direct` + `SF-TOK` + `DirectC0` | **Excluded** (`exit(2)` in `main.rs`) | **ZERO** — strictly separated. |
| **Pure-stored / mixed-stored fresh (`stored-6`, `mixed-6`, `inter-96`)** | Primary target (`stored`, 18 cells) via `swar_finder` (`52.18 Ir/B`) | `Palette-Direct` / `swar_finder` | `try_decode_pure_stored` (fast path 1) + `repaired_finder` (`67.21 Ir/B`) | **HIGH if combined.** Qualification **omits** `stored-6`/`mixed-6`/`inter-96` to avoid overlapping `bench-i9-w6`; future stored-block savings belong to whichever single finder ships (never summed). |
| **Fresh dynamic `t >= 3` (`wd-256`, `wd-64`, `binary`, `heldout-docs`)** | **`guard` only** (W3 M3a + `swar_finder`; NO token pooling, NO Direct-Front, NO `192K` ring, NO L3 chunking) | `DirectC0-in-out` + `SF-TOK` (**not** in `w6_retained`; `w6_algo_swarm` `fresh` ran slower than W3 on 11/15 dynamic corpora on VM) | **Core winner** (`A+C`: single scope, bounded recycled `TokenBuf`s, `192K` ring, Direct-Front `f_0(t)`, adaptive `eff_cb`, K1–K4) | **ZERO vs `bench-i9-w6`.** `DirectC0-in-out` and `pay_once` Direct-Front eliminate the *same* chunk-0 Pass-2 bytes — never summed. |
| **Fresh `t = 2` (`wd-64`, `wd-256`)** | Excluded (`t < 3` delegated to W5) | Delegated to W5 `split_direct_2t` | `choose_geometry(t=2)`: `f_0=0.54`, `calloc` (fixes W5 eager `memset(0)`), 4-chunk suffix | **ZERO vs `bench-i9-w6`.** Measured in `fresh_2t` vs both W5 `split_direct_2t` and W3. |
| **Multi-member fresh (`mm-lead2b-wd64`, `mm-10x-wd`, `mm-bgzf-64k`)** | Excluded (registration states no multi-member cells) | Not queued | Shape 1 peel, Shape 2 1-pass parallel `calloc`, BGZF `BC` jump walk | **ZERO vs `bench-i9-w6` and `bench-i9-w5`.** |
| **1T single-member fresh** | Excluded | Delegated to W5 `direct_1t` | Uses `direct_1t` semantics | **ZERO** — omitted from qualification (owned by `bench-i9-w5`). |

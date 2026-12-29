# Quantitative Cost Model: `upigz` on i9-10900K

Base commit: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`  
Model & tests: [model.py](model.py), [test_model.py](test_model.py), [baseline_predictions.json](baseline_predictions.json)

This model follows `lmmx/mibz2`'s cost-map / cost-planner / "Records by the book" methodology: every input carries an explicit provenance tag, every design is priced end-to-end across all stages (constructor included before crediting the consumer), fresh-output and streaming regimes are strictly separated, and call-only vs drop-included (`munmap`/TLB shootdown) boundaries are reported separately.

---

## The Book

### 1. Inputs and provenance

| Parameter / Source | Value | Tag | Origin |
|---|---|---|---|
| i9-10900K cores / threads / clocks | 10C / 20T, 4.9 GHz all-core turbo, 5.2 GHz 1-core turbo | `ARCH_SPEC` | Intel Comet Lake-S spec |
| i9-10900K caches | 32 KiB L1d / 256 KiB L2 per core, 20 MiB shared inclusive L3 | `ARCH_SPEC` | Intel Comet Lake-S spec |
| i9-10900K DDR4-2933/3200 sustained R+W | 35.0 GB/s central `[32.0, 38.0]` | `ARCH_SPEC` | Dual-channel DDR4 realistic mixed bandwidth |
| Linux 4 KiB fresh-output page fault | `3,049 kernel + 892 user = 3,941 cyc / 4 KiB` (0.804 us at 4.9 GHz = 0.962 cyc/B = 0.196 ns/B CPU) | `EXTERNAL_ANCHOR_MIBZ2` | Published `lmmx/mibz2` i9-10900K measurement |
| Fresh-output 4 KiB DRAM traffic | 1.50 B/B central `[1.0, 2.0]` (zero-fill WB + partial/full RFO) | `EXTERNAL_ANCHOR_MIBZ2` | `mibz2` i9 memory model + cacheline RFO physics |
| Concurrent 4 KiB fault-lock ceiling (`ns/4KiB`) | `100` opt (~41 GB/s) / `300` central (~13.7 GB/s) / `600` pess (~6.8 GB/s) | `INFERRED` | `mmap_lock` / `zone->lock` / `lru_lock` contention band |
| THP 2 MiB fault trap + kernel zeroing | ~4,200 cyc/2 MiB trap + `0.35 cyc/B` zeroing; 1.35 B/B DRAM `[1.0, 2.0]` | `INFERRED` | 512x fewer traps; kernel `clear_page` still zeroes 2 MiB |
| `munmap` / TLB shootdown on drop | `0.045 ns/B` (~184 ns/4 KiB) serialized | `INFERRED` | Parametric estimate separating call-only vs drop-included |
| SMT scaling (`t = 20` vs `t = 10`) | `1.22x` ceiling when compute-bound | `INFERRED` | Typical Comet Lake latency-hiding bound on branchy code |
| Single-thread `libdeflate` instruction counts | Wikidata `4.40`, source `8.69`, binary `9.21` insn/B | `MEASURED_REPO` | `valgrind --tool=cachegrind`, `docs/journal/2026-11-22-kernel-parity.md` |
| Single-thread pre-restart throughput | Wikidata `1.106`, source `0.657`, binary `0.546` GB/s (`2.1 GHz` nominal) | `MEASURED_REPO` | `runs/sota-*.txt` (4-vCPU VM; indicative only) |
| Parallel warm throughput (`par-big.txt`) | `fast` `1.032`, `par-t1` `0.473`, `t2` `0.906`, `t3` `1.270`, `t4` `1.693` GB/s | `MEASURED_REPO` | `runs/par-big.txt` (1.34 GB Wikidata, no CRC) |
| Streaming CLI throughput (`race-safe.txt`) | `upigz-P4-safe` `1.148`, `upigz-P4-unchecked` `1.190` GB/s | `MEASURED_REPO` | `runs/race-safe.txt` (1.34 GB Wikidata, CRC + `fs::read`) |
| zbMATH CLI race (`zbmath-race.txt`) | `igzip-1t` `1.449`, `upigz-P4-safe` `1.487` (`26.15 s` CPU), `unchecked` `1.645` (`23.57 s` CPU), `rapidgzip-P4` `1.123` (`34.25 s` CPU) | `MEASURED_REPO` | `runs/zbmath-race.txt` (10.77 GB single member, 1.62 GB gz) |
| CI bench (`7e092a6`, EPYC 7763, `wd-256`) | `upigz-1t` `0.515` (553 MB RSS), `2t` `0.778`, `4t` `0.879`, `libdeflate-1t` `0.814` (296 MB RSS), `igzip-1t` `1.052` (25 MB RSS) | `MEASURED_REPO` | `bench-results:runs/7e092a6ea42377f0f127aa970f9f35c1b10dabfc.json` |
| Symbol & marker census | Wikidata `0.121` sym/B, `24.7` B match, `7-48%` markers (never die in 16 MiB), `~2 B` runs, `1K-6K` refs; source `0.237` sym/B, death `1.6 MiB`; binary `0.249` sym/B, death `4.4 MiB` | `MEASURED_REPO` | `docs/journal/2026-11-22-interleaved-inflate.md`, `kernel-and-parallel.md` |
| Block finder measured cost | `9-23 ms` for 186 chunks on 195 MB input (`~0.12 cyc/B` CPU at 2.1 GHz) | `MEASURED_REPO` | `docs/journal/2026-11-22-kernel-and-parallel.md` |
| `zbMATH` detailed symbol/marker census, `source_6` / `binary_6` compression ratios | Placeholders (`zbmath`: `0.095` sym/B, `22%` markers; `source_6`: `4.5x`; `binary_6`: `3.0x`) | `INFERRED` | Pending Wave 1 census plug-in (`model.py breakeven --census ...`) |
| `post-restart` VM effective clock | `~2.85 GHz` (`1.353x` jump in `libdeflate`: `1.496 / 1.106`) | `INFERRED` | `runs/k1-release-wikidata.json.txt` vs `runs/sota-wikidata.json.txt` |
| `ci_epyc_7763` effective boost clock | `~3.2 GHz` | `INFERRED` | Azure EPYC 7763 boost regime |

No cloud VM or CI runner timing is used as i9 acceptance evidence. Cloud measurements calibrate **same-binary ratios**, instruction counts, and structural overhead terms only; i9 numbers are projections awaiting registered i9 runs.

### 2. Knowingly unrealistic assumptions (and their direction of error)

1. **Uniform chunk work & marker density:** Real chunks vary in compression ratio, dynamic-block count, and marker fraction (`7-48%` on Wikidata). Tail stragglers can lower effective parallelism by ~5-10% below the model's `eff_cores(t)`.
2. **Smooth roofline `min(cpu, dram, pf_lock)`:** Near the crossover where CPU and DRAM bounds sit within ~15%, real execution loses ~5-12% to overlap interference (we do not apply a knee rounding penalty).
3. **Static `pf_4k_lock_ns`:** Real Linux fault scaling depends on kernel version (VMA locks in Linux 6.1+ vs `mmap_lock` in older kernels), NUMA/node zone locks, and allocator fragmentation. The `[100, 300, 600] ns/4KiB` band spans optimistic through heavily contended.
4. **`M1` Pass-1 ratio (`1.22x` `u8`) is unmeasured in isolation (F2 open):** Until F2 times a 64 KiB `u16` ring Pass-1 directly against `u8`, `M1`'s CPU cost is inferred; the break-even table states the exact F2 threshold.
5. **No kernel/OS page-cache disk I/O:** Input is assumed hot in page cache (matching all repo benchmarks). Cold-NVMe reads would add disk latency/BW.
6. **`zbMATH` and `source_6`/`binary_6` ratios use placeholder census fields:** Wave 1 census outputs plug straight into `CorpusProfile.apply_census()`.

---

## Code-Grounded Mechanics and Defects

Every modeled defect and cost comes directly from the code at `7e092a6`:

1. **`src/main.rs:531` + `src/fast.rs:601-603` (1-thread `zcat` memory defect):**
   - `vec![0; want_len as usize + (1 << 17)]` allocates via `calloc` (demand-zero mmap of `want_len + 128 KiB`, also truncating `want_len` mod `2^32` for >4 GiB members).
   - At `o = out.len() - 1 MiB - 16` (~99.6% through `wd-256`), `src/fast.rs:602` runs `out.resize(out.len() * 2, T::default())`, doubling the 256 MiB buffer to **512 MiB** and triggering a second wave of page faults + zeroing.
   - This directly explains the CI `bench-results` anomaly: `upigz` at `t=1` has **`553.3 MiB` peak RSS** (`~512 MiB` doubled output + `~38 MiB` compressed input) and runs at `0.515 GB/s`, vs `libdeflate` `0.814 GB/s` (`295.7 MiB` RSS) and `igzip` `1.052 GB/s` (`24.7 MiB` RSS).
2. **`src/fast.rs:377-406` (`impl Sym for u16`):**
   - `u16` sets `PW = 4` symbols per 8-byte word (half of `u8`'s `PW = 8`). On match-heavy streams (`91.6%` match bytes on Wikidata), `u16` executes ~2x the word copy instructions and writes/reads `2 B/B` + `2 B/B` auxiliary DRAM (`~4.0 B/B` extra when `cap * 24 MiB` spills the 20 MiB L3).
3. **`src/par.rs:421-428` (`Resolve` loop):**
   - Safe bounds-checked scalar loop (`win[(v - 256) as usize]`) even under `--features unchecked`, with unpredictable literal-vs-marker select and random gathers into a 32 KiB window (exact size of i9's L1d, causing L1d->L2 thrashing). Modeled at `0.90 + 2.20 * marker_frac` cyc/B (`1.45 cyc/B` at 25% markers).
4. **`src/par.rs:299-322` (finder barrier) and `src/par.rs:470-486` (serial coordinator):**
   - `par::stream` runs the finder synchronously before Pass 1 starts, then holds `Mutex<State>` / `Condvar` while a single coordinator thread resolves each chunk's 32 KiB tail window and executes `w.write_all(&bytes[..len])` (bypassing the 1 MiB `BufWriter` directly into syscalls on ~6.7 MiB chunks).
5. **`src/main.rs:519-521` (whole-file input read):**
   - `std::fs::read(path)` + `inp.resize(flen + IN_PAD, 0)` copies the entire compressed file into fresh anonymous RAM (`1.88 GiB` RSS on zbMATH's `1.62 GB` `.tar.gz`).

---

## Validation Against Recorded Repo Data

All 16 checks pass inside `test_model.py` (`python3 research/cost_model/model.py validate`):

| Case | Host / Mode | Measured (GB/s) | Predicted (GB/s) | Rel Err |
|---|---|---:|---:|---:|
| `sota-wikidata libdeflate 1t` | `research_host_s1` / `in_memory_warm` | 1.106 | 1.109 | +0.3% |
| `sota-source libdeflate 1t` | `research_host_s1` / `in_memory_warm` | 0.657 | 0.658 | +0.1% |
| `sota-binary libdeflate 1t` | `research_host_s1` / `in_memory_warm` | 0.546 | 0.545 | -0.1% |
| `par-big fast 1t (no CRC)` | `research_host_s1` / `in_memory_warm` | 1.032 | 0.947 | -8.2% |
| `par-big par-t1 (no CRC)` | `research_host_s1` / `in_memory_warm` | 0.473 | 0.451 | -4.7% |
| `par-big par-t2 (no CRC)` | `research_host_s1` / `in_memory_warm` | 0.906 | 0.851 | -6.1% |
| `par-big par-t3 (no CRC)` | `research_host_s1` / `in_memory_warm` | 1.270 | 1.246 | -1.9% |
| `par-big par-t4 (no CRC)` | `research_host_s1` / `in_memory_warm` | 1.693 | 1.626 | -4.0% |
| `race-safe upigz-P4-safe` | `research_host_s1` / `streaming_cli` | 1.148 | 1.123 | -2.2% |
| `race-safe upigz-P4-unchecked` | `research_host_s1` / `streaming_cli` | 1.190 | 1.179 | -1.0% |
| `zbmath igzip-1t` | `research_host_s2` / `streaming_reused` | 1.449 | 1.411 | -2.6% |
| `zbmath upigz-P4 safe` | `research_host_s2` / `streaming_cli` | 1.487 | 1.731 | +16.4% |
| `zbmath upigz-P4 unchecked` | `research_host_s2` / `streaming_cli` | 1.645 | 1.806 | +9.8% |
| `CI 7e092a6 upigz t=1 (main.rs:531)` | `ci_epyc_7763` / `fresh_4k_main_rs_531` | 0.515 | 0.406 | -21.2% |
| `CI 7e092a6 libdeflate t=1 (fresh 4k)` | `ci_epyc_7763` / `fresh_4k_call_only` | 0.814 | 1.014 | +24.5% |
| `CI 7e092a6 igzip t=1 (streaming)` | `ci_epyc_7763` / `streaming_reused` | 1.052 | 1.262 | +19.9% |

Note on `CI 7e092a6 upigz t=4` (0.879 GB/s, not used as a calibration target): `wd-256` is only 40 chunks on a shared 4-vCPU runner where `rapidgzip` itself regresses from `0.833 GB/s` (1t) to `0.614` (2t) to `0.702` (4t).

---

## i9-10900K Multicore Throughput Ceilings (`wikidata_6`, GB/s)

### Streaming bounded-buffer (`streaming_reused`, warm pool, `/dev/null`)

| Strategy | t=1 | t=4 | t=8 | t=10 | t=20 | 10t bound | 10t DRAM (B/B) |
|---|---:|---:|---:|---:|---:|---|---:|
| `libdeflate_1t` (control) | 2.34 | - | - | - | - | - | - |
| `igzip_1t` (control) | 2.05 | - | - | - | - | - | - |
| `rapidgzip_0_16_2` (`--verify`) | 0.69 | 2.21 | 3.79 | 4.43 | 4.10 | cpu | 6.16 |
| `libdeflate_mt_members` (oracle) | 2.34 | 8.56 | 16.48 | 20.22 | 21.22 | cpu | 1.65 |
| `M0_safe` (`src/par.rs` control) | 1.04 | 3.55 | 6.19 | 6.19 | 6.19 | **dram** | 5.66 |
| `M0_unchecked` (`src/par.rs` control) | 1.12 | 3.80 | 6.19 | 6.19 | 6.19 | **dram** | 5.66 |
| `M1_unchecked` (64 KiB ring + re-decode) | 2.23 | 3.71 | 6.94 | 8.41 | 9.03 | cpu | 1.73 |
| `M2_bitmap_sparse` (u8 + bitmap + sparse) | 2.23 | 4.66 | 8.64 | 10.42 | 11.17 | cpu | 2.48 |
| `M2b_dead_switch` | 2.23 | 4.66 | 8.64 | 10.42 | 11.17 | cpu | 2.48 |
| `M3_tokens` (Huffman once + replay) | 2.23 | 5.44 | 10.03 | 12.07 | 12.91 | cpu | 2.46 |
| `M4_monoid_tree` (128 KiB L3-fit) | 2.23 | 4.88 | 9.24 | 11.25 | 12.20 | cpu | 1.69 |
| `M5_kernel_m0` (AVX2/table on M0) | 1.85 | 6.13 | 6.19 | 6.19 | 6.19 | **dram** | 5.66 |
| `M6_finder_m0` (LUT finder on M0) | 1.12 | 3.97 | 6.19 | 6.19 | 6.19 | **dram** | 5.65 |
| `M1_M5_M6` | 2.71 | 4.94 | 9.41 | 11.49 | 12.64 | cpu | 1.73 |
| `M2b_M5_M6` | 2.71 | 6.88 | 13.09 | 14.12 | 14.12 | dram | 2.48 |
| `M3_M5_M6` | 2.71 | 7.83 | 14.27 | 14.27 | 14.27 | dram | 2.45 |

### Fresh-output whole-member (`fresh_4k_call_only` vs `fresh_4k_drop_included` vs `fresh_thp_2m`)

| Strategy | 4k call-only t=10 | 4k drop-inc t=10 | `[low, high]` drop-inc | THP 2 MiB t=10 | 4k call-only bound |
|---|---:|---:|---|---:|---|
| `libdeflate_1t` | 1.67 | 1.56 | `[1.37, 1.74]` | 2.08 | cpu |
| `igzip_1t` | 1.52 | 1.42 | `[1.25, 1.59]` | 1.85 | cpu |
| `rapidgzip_0_16_2` | 3.99 | 3.49 | `[3.07, 3.91]` | 4.28 | cpu |
| `libdeflate_mt_members` | 13.65 | - | - | 18.02 | **pf_lock** |
| `M0_safe` | 6.19 | 5.50 | `[4.35, 6.16]` | 6.36 | **dram** |
| `M0_unchecked` | 6.19 | 5.75 | `[4.35, 6.44]` | 6.36 | **dram** |
| `M1_unchecked` | 7.17 | 5.73 | `[5.05, 6.42]` | 7.98 | cpu |
| `M2_bitmap_sparse` | 8.59 | 6.61 | `[5.81, 7.40]` | 9.78 | cpu |
| `M3_tokens` | 9.68 | 7.23 | `[6.36, 8.10]` | 11.21 | cpu |
| `M4_monoid_tree` | 9.16 | 6.94 | `[6.10, 7.77]` | 10.51 | cpu |
| `M5_kernel_m0` | 6.19 | 6.19 | `[4.35, 8.72]` | 6.36 | **dram** |
| `M6_finder_m0` | 6.19 | 6.02 | `[4.35, 6.75]` | 6.36 | **dram** |
| `M1_M5_M6` | 9.35 | 7.04 | `[6.20, 7.89]` | 10.73 | cpu |
| `M2b_M5_M6` | 12.12 | 8.51 | `[6.83, 9.53]` | 14.55 | cpu |
| `M3_M5_M6` | 13.34 | 9.10 | `[6.83, 10.19]` | 15.20 | cpu (pf_lock @ 20t) |

### Key structural findings across corpora

1. **`M5` (kernel) and `M6` (finder) alone cannot break ~6.2 GB/s on `M0`:** Every `M0` variant hits the exact same `6.19 GB/s` DDR4 wall (`35 / 5.66 B/B`). Changing the intermediate representation (`M1`, `M2`, or `M3`) is mandatory.
2. **Call-only vs drop-included shifts ceilings by 25-32%:** On `fresh_4k`, serialized `munmap`/TLB shootdown pulls `M3_M5_M6` from `13.34` down to `9.10 GB/s`, `M2b_M5_M6` from `12.12` down to `8.51 GB/s`, and `M1_M5_M6` from `9.35` down to `7.04 GB/s`.
3. **L3-spill cliff at `t=20` on `binary_6`:** `M3_M5_M6` fits the 20 MiB L3 at `t=10` (`12.51 GB/s` streaming) but spills at `t=20` (`cap = 22`), dropping to `10.04 GB/s`. Keeping `cap * chunk_ws < 18 MiB` preserves L3 residency.
4. **Corpus split for `M1` vs `M2`/`M3`:** On `wikidata_6` and `zbmath` (`0.10-0.12 sym/B`), `M1` beats `M0` (`1.16x`, `1.39x`) because `M0` is DDR4-bound. On `source_6` and `binary_6` (`0.24-0.25 sym/B`), **`M1` loses to `M0` (`0.82x`, `0.80x`)** because double-decoding Huffman costs more than `M0`'s `u16` pass. `M2` and `M3` win on **all four corpora**.

---

## Exact Budgets: 3-5 GB/s vs 8-10 GB/s Fresh-Output Whole-Member (i9-10900K, 10T, `wikidata_6`)

At 10 physical cores (`4.9 GHz`, `eff_cores = 8.88` with `sync_overhead = 0.014`), total machine budget is `43.51 cyc / wall-cyc` (i.e. `8.88 * 4.9 / target_gbs` CPU cyc/B) and DDR4 mixed budget is `35.0 / target_gbs` B/B:

| Target | Mode | ns/B | Total CPU bud (cyc/B) | Fixed OH (cyc/B) | Decode CPU bud (cyc/B) | `x_libdef` | DRAM bud (B/B) | Aux DRAM bud (B/B) | `pf_lock` opt/mid/pess |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---|
| 3.0 GB/s | `streaming_reused` | 0.333 | 14.51 | 0.38 | 14.13 | 7.45x | 11.67 | 10.02 | Y/Y/Y |
| 3.0 GB/s | `fresh_4k_call_only` | 0.333 | 14.51 | 1.34 | 13.16 | 6.95x | 11.67 | 10.02 | Y/Y/Y |
| 3.0 GB/s | `fresh_4k_drop_included` | 0.333 | 14.51 | 1.56 | 12.94 | 6.83x | 11.67 | 10.02 | Y/Y/Y |
| 5.0 GB/s | `streaming_reused` | 0.200 | 8.70 | 0.38 | 8.32 | 4.39x | 7.00 | 5.35 | Y/Y/Y |
| 5.0 GB/s | `fresh_4k_call_only` | 0.200 | 8.70 | 1.34 | 7.36 | 3.88x | 7.00 | 5.35 | Y/Y/Y |
| 5.0 GB/s | `fresh_4k_drop_included` | 0.200 | 8.70 | 1.56 | 7.14 | 3.77x | 7.00 | 5.35 | Y/Y/Y |
| 8.0 GB/s | `streaming_reused` | 0.125 | 5.44 | 0.38 | 5.06 | 2.67x | 4.38 | 2.73 | Y/Y/Y |
| 8.0 GB/s | `fresh_4k_call_only` | 0.125 | 5.44 | 1.34 | 4.10 | 2.16x | 4.38 | 2.73 | **Y/Y/N** |
| 8.0 GB/s | `fresh_4k_drop_included` | 0.125 | 5.44 | 1.56 | 3.88 | 2.05x | 4.38 | 2.73 | **Y/Y/N** |
| 8.0 GB/s | `fresh_thp_2m` | 0.125 | 5.44 | 0.73 | 4.71 | 2.48x | 4.38 | 2.88 | Y/Y/Y |
| 10.0 GB/s | `streaming_reused` | 0.100 | 4.35 | 0.38 | 3.97 | 2.10x | 3.50 | 1.85 | Y/Y/Y |
| 10.0 GB/s | `fresh_4k_call_only` | 0.100 | 4.35 | 1.34 | 3.01 | 1.59x | 3.50 | 1.85 | **Y/Y/N** |
| 10.0 GB/s | `fresh_4k_drop_included` | 0.100 | 4.35 | 1.56 | 2.79 | 1.47x | 3.50 | 1.85 | **Y/Y/N** |
| 10.0 GB/s | `fresh_thp_2m` | 0.100 | 4.35 | 0.73 | 3.62 | 1.91x | 3.50 | 2.00 | Y/Y/Y |

### What is necessary for 3-5 GB/s fresh-output no-index whole-member?

- **Already achievable** with current `M0_unchecked` (`5.75 GB/s` drop-included, `6.19 GB/s` call-only) and `M0_safe` (`5.50 GB/s` drop-included).
- Decode CPU budget is **`7.14-13.16 cyc/B`** (`3.8-7.0x` `libdeflate`).
- Auxiliary DRAM budget is **`5.35-10.02 B/B`** (just accommodates `M0`'s `4.0 B/B` `u16` buffer at 5 GB/s).
- Page-fault budget (`<= 1.22M faults/s`, `>= 819 ns/fault`) passes even under pessimistic lock contention (`600 ns/4 KiB`).
- Critical path must stay `<= 0.030 cyc/B` (15% of 0.200 ns/B wall).

### What is necessary for 8-10 GB/s fresh-output no-index whole-member?

- **Physically impossible under `M0`:** `M0` consumes `4.0 B/B` auxiliary DRAM vs only `1.85-2.73 B/B` available at 8-10 GB/s (`35 / 10 - 1.50 - 0.15 = 1.85 B/B`).
- **4 KiB page faults become a hard gate:** At `10 GB/s`, 4 KiB fresh output generates **`2.44M faults/s`** (`<= 410 ns/fault`), burning **`1.96` full cores** (`0.962 cyc/B` = `22%` of total 10-core CPU budget!) solely on page faults. Under pessimistic `mmap_lock` / `zone->lock` contention (`600 ns/4 KiB`), fresh 4 KiB pages **physically cap at `6.83 GB/s`** — making **THP / 2 MiB hugepages** (or streaming buffer reuse) **mandatory** to guarantee 8-10 GB/s.
- **CPU budget at 10 GB/s `fresh_4k_drop_included`:** Only **`2.79 cyc/B`** (`1.47x` `libdeflate`) remains for ALL decode + repr + Pass-2 work combined! Even **`M1` (double-decode)** cannot fit inside `2.79 cyc/B` without extreme SIMD speedups.
- **Only viable paths to 8-10 GB/s on i9-10900K:**
  1. **`M2b` / `M3` + `M5` + `M6`** (single Huffman decode, L3-fit chunks, AVX2 kernel/resolve, pipelined LUT finder): reaches `8.51-9.10 GB/s` even in `fresh_4k_drop_included`, `12.12-13.34 GB/s` in `fresh_4k_call_only`, and **`14.55-15.20 GB/s` with THP 2 MiB pages**.
  2. **Streaming bounded-buffer reuse** (eliminating fresh faults and `munmap` completely): lifts `M2b_M5_M6` and `M3_M5_M6` straight to the **`14.12-14.27 GB/s`** DDR4 ceiling.

---

## Pre-Registered Break-Even Constructor Ratios & Falsifiers (`fresh_4k_call_only`, 10T)

Parameterize directly with Wave 1 census outputs via:
`python3 research/cost_model/model.py breakeven --corpus <name> --census <census.json>`

| Lever | Metric | Break-even (`wikidata_6`) | Current est. | Ratio vs M0 | `zbmath` / `source_6` / `binary_6` | Falsifier |
|---|---|---:|---:|---:|---|---|
| **M1** (64 KiB ring + re-decode) | `max_p1_ratio_vs_u8` | `1.233x` | `1.220x` | `1.16x` | `1.39x` / `0.82x` / `0.80x` | Abort CPU-win claim if F2 isolated ring Pass-1 > `1.23x` `u8`; on `source`/`binary`, M1 loses outright. |
| **M2** (u8 + 1-bit bitmap + sparse) | `max_marker_frac_cpu` | `0.706` | `0.250` | `1.39x` | `1.59x` / `1.16x` / `1.14x` | Always beats M0 on DRAM for all `m in [0,1]`; abort CPU win if census `m > 0.71` (`0.50` source). |
| **M2b** (dead-marker switch) | `max_live_chunk_frac` | `0.650` | `1.000` | `1.39x` | `1.59x` / `1.16x` / `1.14x` | Ineffective on Wikidata/zbMATH (markers never die in 16 MiB); only pays when death < 65% of chunk. |
| **M3** (tokens + replay + WindowMap) | `max_token_b_per_b` | `1.818 B/B` | `0.363 B/B` | `1.56x` | `1.79x` / `1.15x` / `1.15x` | Abort DRAM win if `symbols/byte > 0.61` (at 3 B/token) when spilling L3. |
| **M4** (tree `WindowMap` scan) | `max_chunk_raw_bytes` | `715 KiB` | `7,019 KiB` | `1.48x` | `1.71x` / `1.24x` / `1.23x` | Serial 32 KiB window handoff is `<5%` of wall above ~715 KiB raw; tree scan pays only for small L3-fit chunks (`<= 256 KiB` comp). |
| **M5** (AVX2 + no safe tax + build) | `max_kernel_vs_libdef` | `0.950x` | `0.840x` | `1.00x` | `1.00x` / `1.04x` / `1.20x` | Zero gain on Wikidata/zbMATH while stuck on M0's DDR4 wall; pays only once M1/M2/M3 lifts DRAM cap. |
| **M6** (pipelined LUT finder) | `max_finder_cyc_per_b` | `0.060` | `0.045` | `1.00x` | `1.00x` / `1.04x` / `1.08x` | Finder is only `0.12 cyc/B` on Wikidata; pays mainly by removing the phase barrier or on low-ratio binaries. |

---

## Reproduce

```bash
python3 research/cost_model/test_model.py
python3 research/cost_model/model.py validate
python3 research/cost_model/model.py summary --corpus wikidata_6 --mode fresh_4k_drop_included --threads 10
python3 research/cost_model/model.py ceilings --corpus wikidata_6
python3 research/cost_model/model.py budgets --corpus wikidata_6
python3 research/cost_model/model.py breakeven --corpus wikidata_6 --mode fresh_4k_call_only --threads 10
python3 research/cost_model/model.py export --out research/cost_model/baseline_predictions.json
```

---

## Wave 3 Recalibration Addendum (`research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`)

Added **`M3a_lin_w3_composed`** (safe Rust, `R192K` exact L2-resident `RingLinear` + `fast_bce` + `build_opt` + `replay_u8_fast_bce` + `lut16_nib` 32 KiB L1d + stripe-fused CRC-32 + Kraft-complete `header_ok`), calibrated to the matched cloud-VM ablation (`0.857–0.941×` vs uncomposed `m3a_lin_base`, `-26.3%` to `-27.8%` `Ir` on `wd-64`, `2.279 GB/s` stream / `1.828` call / `1.685` drop-inc fresh @ 4T `wd-256`; **indicative only**).

**Updated i9-10900K ceilings (`wikidata_6`, `M3a_lin_w3_composed`, DDR4 `35 GB/s` mixed R+W, inferred):**

| Regime | `t=10` GB/s `[low, high]` | `t=20` GB/s `[low, high]` | DRAM (B/B) | Bound |
|---|---:|---:|---:|---|
| `streaming_reused` | **`13.11 [11.54, 14.68]`** | **`14.40 [11.68, 16.13]`** | 2.12 | cpu |
| `fresh_4k_call_only` | `10.39 [6.83, 11.64]` | `11.42 [6.83, 12.79]` | 2.12 | cpu |
| `fresh_4k_drop_included` | `7.62 [6.71, 8.54]` | `8.17 [6.83, 9.15]` | 2.12 | cpu |
| `fresh_thp_2m` *(bimodal VM caveat)* | `12.13 [10.68, 13.59]` | `13.33 [11.68, 14.93]` | 1.97 | cpu |

**Explicit i9 `4 KiB` fault-lock vs `THP`/`MAP_HUGETLB` uncertainty:**
- `pf_4k_lock` ceiling envelope (`pess / mid / opt`): **`6.83 / 13.65 / 40.96 GB/s`** (`600 / 300 / 100 ns` per 4 KiB page).
- Cloud VM `MADV_HUGEPAGE` showed 100% promotion and `12.1×` faster `munmap` (`11.8` vs `142.7 ns/4 KiB`), **but** exhibited bimodal `sys` spikes (`262 → 5,318 ms`, `compact_stall=0`). Bare-metal i9 testing of `calloc_4k` vs `MADV_HUGEPAGE` vs pre-reserved `MAP_HUGETLB` is mandatory before claiming `> 8.5 GB/s` fresh-output whole-member.

**All 8 stopped/refuted mechanisms preserved permanently in `model.py` (`stopped_mechanisms` & `status="STOPPED"`):** `M2a`, `M2b`, `M2c`, `M3a-Ring64k`, `M3c` (`rev4k`/`rev8k`), `M4` parallel scans (`1 MiB`), `2-lit` multi-literal Huffman entries, and `unsafe` `MaybeUninit`.

`python3 research/cost_model/test_model.py`: **17/17 PASS** (repo validation **16/16 PASS**).

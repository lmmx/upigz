# Fresh-Output Pay-Once Byte-Traffic & Worker-Time Census (`upigz`)

**Date:** 2026-12-27  
**Branch:** `research/fresh-output-pay-once`  
**Baseline compared against:** Actual W3 fresh path retained by W5 closure `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`w3_m3a::decode_fresh_padded_composed_stats` for `t >= 3`, `w5_split_direct_2t::decode_fresh_padded_with_stats` for `t = 2`, `w5_direct_1t::decode_fresh_prealloc` for `t = 1`).  
**Anchors:**
1. Reconciled CFAR performance interface at `6b02c4ee8e006a8476ddfbaa388c2ecc29035eae` (`frozen_primitive_prices_v2.json`, `reconciliation.json`, `cache.json`, `critpath.json`, `w3_i9_oos_readout.json`, unrefitted `I9_PARAMS`).
2. Physical W3 overnight i9-10900K readout at `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` (`i9-qual-overnight/20261227T013206Z.tar.gz`).
3. `mibz2` fresh-output pay-once methodology (`2026-12-22-first-call-output-memory.md`, `2026-12-23-contended-first-touch.md`, `2026-12-23-output-page-install.md`, `#4104` `LEDGER.md` 2 MiB L3-share cliff).

> **Provenance Discipline:** VM timings below (4-vCPU Xeon Platinum 8581C, 4 MiB L2, 260 MiB L3, Linux 6.18.65, THP `madvise`) are **indicative only — never i9-10900K wall claims**. Structural byte counts, `minflt`, `strace` syscalls, peak RSS, and Cachegrind `Ir`/`Dr`/`Dw`/`DLmr`/`DLmw` at i9 geometries (`256 KiB` L2, `2 MiB` 10T L3/worker, `20 MiB` full L3) are deterministic. Streaming / reused-scratch performance is reported strictly separately and never credited as a fresh-output gain.

---

## 1. Physical i9-10900K Readout Anchor (`832366c2`, W3 `m3a_lin_composed`)

Exact observed i9-10900K medians (`call_ms`, `drop_ms`, `drop_inc_ms`, `p95/p50` tail) and `d1-*.perf` counters:

| Corpus | `t` | Stream `call` GB/s | Fresh `4k call` GB/s | Fresh `4k drop_inc` GB/s | `drop` ms (`ns/B`) | Fresh `thp call/drop` GB/s | Fresh `M1 4k` GB/s | `M3a` fresh `p95/p50` tail |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` (67.1 MB) | 1 | 1.05 | 0.85 | 0.83 | 2.41 (`0.036`) | 0.98 / 0.98 | 0.66 | 3.9% |
| `wd-64` (67.1 MB) | 4 | 3.24 | 2.42 | 2.13 | 3.97 (`0.059`) | 2.82 / 2.80 | 1.87 | 2.2% |
| `wd-64` (67.1 MB) | 10 | 5.37 | 5.88 | 4.43 | 3.97 (`0.059`) | 5.50 / 5.44 | 4.92 | **26.2%** (`5.3%` `one-a-core`, `5.8%` `q256k`) |
| `wd-64` (67.1 MB) | 20 | 4.50 | 5.92 | 4.46 | 4.02 (`0.060`) | 5.50 / 5.45 | 4.92 | **25.1%** (`3.1%` `q256k`) |
| `wd-256` (268.4 MB) | 1 | 1.06 | 0.83 | 0.81 | 10.04 (`0.037`) | 0.95 / 0.95 | 0.66 | 1.0% |
| `wd-256` (268.4 MB) | 4 | 3.71 | 2.75 | 2.38 | 14.93 (`0.056`) | 3.13 / 3.12 | 2.25 | 2.8% |
| `wd-256` (268.4 MB) | 10 | 6.57 | 5.77 | 4.40 | 15.01 (`0.056`) | 5.41 / 5.36 | 5.20 | 5.3% |
| `wd-256` (268.4 MB) | 20 | 6.28 | 7.26 | 5.42 | 13.23 (`0.049`) | 5.29 / 5.24 | 6.89 | 3.8% |
| `binary` (17.4 MB) | 10 | 3.26 | 2.75 | 2.75 | 0.00 | 2.45 / 2.43 | 2.44 | 5.7% |

**Physical `d1-*.perf` smoking gun (`832366c2`):**
- `d1-default-10-fresh`: `IPC=1.39`, `cpus_util=5.662`, `cache-misses=9.36B`, `ctxsw=38,556`, `page-faults=38.47M`.
- `d1-quarter-chunks-10-fresh`: `IPC=1.35`, `cpus_util=4.893`, `cache-misses=11.99B` (`+28%`), `page-faults=57.52M` (**`+19.05M` extra page faults!!**), `wd-256` p50 **worsened `46.65 -> 50.85 ms`**.
- Contrast `d1-quarter-chunks-10-stream` (bounded recycled slots!): `cache-misses=8.45B` (`-6.7%`), `cpus_util=6.086`, `wd-256` p50 **improved `40.65 -> 30.87 ms` (`-24.1%`)** and `wd-64` **improved `12.30 -> 9.22 ms` (`-25.0%`)**.
- **Root cause:** W3 fresh holds all `n` `TokenStream`s + `n` `phi`s + `n` `windows` simultaneously across a full Pass-1 barrier with zero reuse, so quarter-chunks multiplied `mmap`/`munmap` regions and intermediate faults 4x; in contrast, bounded slot reuse turns quarter-chunks into an L3-resident win.

---

## 2. Exact Non-Overlapping Byte-Traffic Census of the Complete Public Fresh Call

Source: `data/census_w3_fresh.json` and `data/strace_audit.json` (100% bit-exact FNV-64 parity verified against `w5_candidate::run_fresh`).

### 2A. Single-Member & Multi-Member Byte Accounting (`w3_m3a::decode_fresh_padded_composed_stats`, `t=4`)

| Corpus (`cb`) | Out `N` (MB) | `chunks` (kept/found) | `tok_live` MB (`B/B`) | `tok_cap` MB (slack) | Est. `Vec` realloc copy MB | `fp_disc` cap MB | `ring` + `phi` + `win` zero/alloc MB | `out` calloc DZ MB | `out` eager-zero MB | `out` realloc copy MB | `tok` mmap `>=128K` (# / MB) | `chunk0` share (`%` / `tok_cap`) | Total `minflt` (vs `N/4K`) | Peak RSS inside call vs after call (MiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` (`1M`) | 268.39 | 39/39 | 61.02 (`0.227`) | 83.89 (`+22.87`) | 83.89 | 0.00 | 4.69 | 268.39 | 0.00 | 0.00 | 78 / 83.89 | 2.9% / 2.10 MB | 82,295 (`+16,771`) | 358.6 vs 300.4 (`+58.2`) |
| `wd-256` (`256K`) | 268.39 | 153/153 | 61.02 (`0.227`) | 84.54 (`+23.53`) | 84.54 | 0.00 | 15.90 | 268.39 | 0.00 | 0.00 | 306 / 84.54 | 0.7% / 0.52 MB | 85,778 (`+20,254`) | 370.1 vs 297.2 (`+72.9`) |
| `wd-64` (`1M`) | 67.10 | 10/10 | 15.52 (`0.231`) | 22.02 (`+6.50`) | 22.02 | 0.00 | 1.84 | 67.10 | 0.00 | 0.00 | 20 / 22.02 | 11.7% / 2.10 MB | 21,838 (`+5,456`) | 96.7 vs 96.7 |
| `binary` (`1M`) | 17.43 | 5/5 | 7.26 (`0.416`) | 10.49 (`+3.23`) | 10.49 | 0.00 | 1.35 | 17.43 | 0.00 | 0.00 | 10 / 10.49 | 14.8% / 1.57 MB | 6,804 (`+2,549`) | 33.0 vs 33.0 |
| `binary-32` (`1M`) | 33.73 | 14/14 | 21.22 (`0.629`) | 29.88 (`+8.66`) | 29.88 | 0.00 | 2.23 | 33.73 | 0.00 | 0.00 | 28 / 29.88 | 7.1% / 2.10 MB | 14,572 (`+6,337`) | 72.7 vs 72.7 |
| `heldout-docs` (`1M`) | 33.72 | 14/17 (`fp=6`) | 19.01 (`0.564`) | 24.04 (`+5.03`) | 25.08 | 1.31 | 3.01 | 33.72 | 0.00 | 0.00 | 26 / 23.99 | 7.4% / 1.57 MB | 14,698 (`+6,465`) | 75.1 vs 75.1 |
| `heldout-stored` (`1M`) | 4.19 | 3/4 (`fp=2`) | 4.19 (`1.000`) | 5.24 (`+1.05`) | 5.24 | 0.00 | 1.40 | 4.19 | 0.00 | 0.00 | 3 / 5.24 | 25.8% / 2.10 MB | 2,327 (`+1,303`) | 14.8 vs 14.8 |
| **`mm-lead2b-wd64`** (`1M`) | 67.10 | 11/20 | 15.52 (`0.231`) | 22.02 (`+6.50`) | 22.02 | **19.92** | 3.37 | **0.00** | **67.10** | 0.00 | 20 / 22.02 | 11.7% / 2.10 MB | 23,403 (`+7,021`) | 102.7 vs 102.7 |
| **`mm-10x-wd`** (`1M`) | 67.10 | 11/57 | 15.53 (`0.231`) | 23.27 (`+7.73`) | 23.27 | **65.34** | 11.44 | 6.71 | **60.39** | **301.95** | 21 / 23.20 | 99.3% / 23.07 MB | 23,231 (`+6,849`) | 102.1 vs 102.1 |
| **`mm-bgzf-64k`** (`64K`) | 8.39 | 128/128 | 1.85 (`0.220`) | 2.60 (`+0.75`) | 2.60 | 0.00 | **46.14** | 0.07 | **8.32** | **532.68** | 0 / 0.00 | 100% / 2.60 MB | 2,220 (`+172`) | 11.6 vs 11.6 |

### 2B. `strace` Syscall Audit (`data/strace_audit.json`)

| Case | `mmap(ANON)` (# / MB) | `munmap` (# / MB) | `mremap` (# / moved / new MB) | `madvise` | Key Finding |
|---|---:|---:|---:|---:|---|
| `wd-256` `w3_m3a` (`t=4`) | **71 / 364.8 MB** | **89 / 571.1 MB** | **124 / 109 / 162.2 MB** | 20 | 78 `TokenStream` `Vec`s cross `128 KiB`, causing 124 `mremap`s + 89 `munmap`s inside the call |
| `wd-64` `w3_m3a` (`t=4`) | 18 / 360.2 MB | 14 / 169.0 MB | 1 / 1 / 20.3 MB | 12 | `out` is 1 demand-zero `mmap`; tokens add 16+ MB faults |
| `wd-64` `w5_direct_1t` (`t=1`) | **7 / 87.5 MB** | **4 / 97.6 MB** | 1 / 1 / 20.3 MB | 0 | Near-irreducible floor (input + `out`) |
| `mm-10x-wd` `w3_m3a` (`t=4`) | **68 / 376.4 MB** | **49 / 165.4 MB** | **6 / 1 / 262.0 MB** | 66 | `O(M^2)` `out.reserve_exact` + `resize(0)` + cross-member Pass-1 waste |

### 2C. Exact Cachegrind L2 / 2 MiB-L3-Share / 20 MiB-L3 Eviction Cliff (`data/cachegrind_cliff.json`, net of `cg none`)

| Corpus (`raw` MB) | Arm (`fresh`, `t=4` except `1t`) | `Ir` (M) | `Ir/B` | `Dr` (M) | `Dw` (M) | `256 KiB` L2 `R+W` (MB) | `2 MiB` L3-share `R+W` (MB) | `20 MiB` L3 `R+W` (MB) | `2M - 20M` Cliff (MB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` (`16.71`) | **`w5_direct_1t`** (1-pass floor) | **91.6** | **5.48** | **14.5** | **3.8** | **19.1** (`2.4+16.7`) | **19.1** (`2.4+16.7`) | **16.7** (`0.0+16.7`) | `+2.4` |
| `cg_wd-16` (`16.71`) | **`w3_m3a_lin_composed`** (W5-retained) | 198.4 | 11.88 | 57.7 | 35.1 | 38.1 (`9.5+28.6`) | 29.8 (`6.7+23.1`) | 22.1 (`0.3+21.9`) | **`+7.7`** (`+6.4R +1.2W`) |
| `cg_wd-16` (`16.71`) | `w5_highthread` (ablation) | 195.2 | 11.68 | 50.5 | 25.2 | **76.7** (`12.1+64.6`) | 32.8 (`9.3+23.5`) | 22.2 (`0.1+22.1`) | **`+10.6`** |
| `cg_wd-16` (`16.71`) | `w3_m1_lin_composed` (W3 bug: `resize(0)`) | 280.2 | 16.77 | 52.5 | 54.3 | 43.0 (`6.0+37.0`) | 39.8 (`4.9+34.9`) | 19.1 (`0.8+18.3`) | `+20.7` |
| `cg_binary-8` (`8.39`) | **`w3_m3a_lin_composed`** (W5-retained) | 243.5 | 29.03 | 58.8 | 29.0 | 31.3 (`9.7+21.6`) | 23.2 (`8.8+14.4`) | 14.2 (`0.0+14.2`) | **`+9.0`** |
| `cg_binary-8` (`8.39`) | `w5_highthread` (ablation) | 241.8 | 28.82 | 56.0 | 24.0 | **49.0** (`13.0+36.0`) | 27.0 (`12.4+14.7`) | 14.5 (`0.0+14.5`) | **`+12.5`** |
| `cg_binary-8` (`8.39`) | `w3_m1_lin_composed` (W3 bug: `resize(0)`) | 302.0 | 36.00 | 52.0 | 42.0 | 30.3 (`8.9+21.4`) | 25.9 (`7.2+18.7`) | 10.2 (`0.0+10.2`) | `+15.7` |

---

## 3. Seven Concrete Pay-Once Defects Found by the Census (Zero Double-Counting)

Every defect below is measured directly from the census and non-overlapping:

1. **`O(n)` unrecycled `TokenStream` alloc + `Vec` doubling + Pass-1 barrier spill + in-call `munmap` (`w3_m3a_pipeline.rs:163-318`):**
   - On `wd-256`: `61.0 MB` live tokens -> `83.9 MB` capacity (`+22.9 MB` slack), `~83.9 MB` `Vec` doubling copies (`124` `mremap`s, `109` moved), `78` `mmap` regions (`+16,453` Pass-1 `minflt` = `+67.4 MB` kernel zeroing!), `2.43 ms` in-call `munmap`, `+58.2 MiB` peak RSS bloat, and `+7.7 MB` `2 MiB` L3 eviction cliff on `cg_wd-16` (`+9.0 MB` on `cg_binary-8`).
   - On `wd-64` / `wd-256` with quarter-chunks (`256 KiB`), holding all `n` tokens causes the exact `+19M` extra page faults seen in physical i9 `d1-quarter-chunks-10-fresh`.
2. **Redundant Chunk-0 / Direct-Front speculation (`w3_m3a_pipeline.rs:167-245`):**
   - Chunk 0 starts with known history (`hist_len = 0`), yet runs Pass 1 (`u16` ring + `TokenStream` + `phi` 64 KiB) + Pass 2 replay (`11.88 Ir/B` vs `5.48 Ir/B` in `direct_1t` — **`2.17x` more instructions and `9.2x` more data writes**!). Extending Direct-Front (`Split-Direct-N`) to `f_0 = c_p1 / (c_p1 + (t-1)*c_d)` converts `~28%` (`t=4`) or `~12%` (`t=10`) of the entire stream to 1-pass direct-to-`out` with ZERO Pass 2 delay!
3. **Three separate `std::thread::scope` spawns & hard Pass-1/Pass-2 barrier (`w3_m3a_pipeline.rs:153, 204, 395`):**
   - Spawns & joins OS threads 3x per member (20x on `mm-10x-wd`, 128x on `mm-bgzf-64k`).
   - Serializes `chain_fp` (`8.16 ms` on `heldout-docs`) and `window_map` (`1.66–6.97 ms` on `wd-256`) while `t-1` cores sit idle.
4. **Catastrophic multi-member `base > 0` eager `memset(0)` + `O(M^2)` `reserve_exact` copy + cross-member Pass-1 waste (`w3_m3a_pipeline.rs:151, 333-339`; `w5_ht_pipeline.rs:1589-1595`):**
   - On `mm-lead2b-wd64` (exact real Wikidata dump structure: 2-byte `[\n` + 67.1 MB): eager-zeroes `67.1 MB` on 1 core (`25.9 ms`, `16,382` serial faults!) AND wastes `19.9 MB` speculative Pass 1 on Member 2 during Member 1 -> **2.1x slower than `wd-64`**.
   - On `mm-10x-wd`: copies `302.0 MB` (`4.5x` output), eager-zeroes `60.4 MB`, wastes `65.3 MB` Pass 1 -> **4.7x slower**.
   - On `mm-bgzf-64k`: copies `532.7 MB` (`63.5x` output), `finder = 786.5 ms` -> **~100x slower**.
5. **W5 `highthread` 384 KiB ring bug (`highthread/tokens.rs:34-41`):**
   - `RewindSize::R192K` allocates `196,608 u16` = **384 KiB** (1.5x the i9's 256 KiB L2!), causing `64.6 MB` L2 write misses on `cg_wd-16` vs `w3_m3a`'s `28.6 MB` (`+36.0 MB` pure L2 trash!) and explaining why W5 closure rejected `w5_highthread` fresh.
6. **W5 `split_direct_2t` (`t=2`) and W3 `m1_lin` eager-zeroing bugs (`split_direct_2t.rs:1232,1255`; `m1_lin.rs:963`):**
   - Both call `Vec::with_capacity` / `Vec::new()` followed by `out.resize(len, 0)` instead of `vec![0u8; len]` (`calloc`), forcing single-threaded eager `memset(0)` of the entire output (`+16.7 MB` `DLmw` on `cg_wd-16`; making `w5_split_direct_2t` fresh slower than `w3_m3a` at `t=2`: `75.7` vs `68.5 ms`).
7. **W3 `lut_finder` defect on stored / multi-member streams retained in W5 fresh (`w5_lib.rs:377`):**
   - Because W5 fresh retains W3 verbatim, `heldout-stored` takes `38.1 ms` (`w5_candidate`) vs `5.1 ms` (`w5_highthread`, `7.5x` faster with `repaired_finder`).

---

## 4. Non-Double-Counting Accounting Rules for All Swarm Proposals

Every proposal priced by the perf swarm MUST obey these exact invariants (derived from `mibz2` `#3871`/`#3906`/`#4104` and `upigz` `6b02c4e`/`832366c2`):
1. **Irreducible fresh-output floor (`1.00x N`):** On Linux 4 KiB anonymous `calloc` pages, every decoded byte MUST be written to `out` at least once (`N / 4096` minor faults, kernel `clear_page_erms` + user write; `~1.05 KiB R + 4.12 KiB W` DRAM per 4 KiB page on i9 per `mibz2` `#3906`, plus `0.049–0.060 ns/B` caller `munmap` drop on i9 per `832366c2`). **No safe-Rust change removes `out`'s 1.00x `calloc` faults or caller `drop(out)`** — never claim savings on `out`'s irreducible 1.00x floor!
2. **No double-counting `clear_page_erms` vs RFO:** Fresh-page writes hit cache lines already warmed by `clear_page_erms`; do NOT add cold-DRAM RFO (`4 KiB R`) on top of `out` faults. Only **intermediate** buffers evicted past L3 (e.g., `TokenStream` spill) or **re-written** output (eager `resize(0)` + Pass 2) incur RFO/double-write traffic!
3. **No crediting reused/lent output as fresh gain:** Any caller-supplied buffer reuse (`decode_into`) or streaming ring (`stream_reused`) is a separate API boundary and strictly excluded from fresh-output speedup claims.
4. **Constructor-first pricing:** Every proposal must explicitly price BOTH what it removes (exact `Ir`, `Dw`, `minflt`, `mmap`/`munmap`, L2/2M-L3 misses, `w_eff`) AND what it adds (finder scan, ISIZE-overflow fallback check, dispatch/synchronization locks, extra Pass-2 decode in M1, ring rewind overhead, chunk boundary overhead, struct/code bloat).

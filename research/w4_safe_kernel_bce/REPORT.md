# Wave 4 Safe-Kernel + BCE Report (`research/w4_safe_kernel_bce/REPORT.md`)

100% safe-Rust (`#![forbid(unsafe_code)]`, zero `unsafe` in `src/`) per-lever ablation targeting `ca4c8a7`'s remaining safe-build tax in `fast_bce::body::<u8>` and `fast_bce::tables`, evaluated deterministically via `objdump -d -C`, Valgrind Cachegrind (`--cache-sim=yes --branch-sim=yes`), and a calibrated i9-10900K single-core `cyc/B` model.

> **Environment caveat:** All wall-clock timings below are from a shared 4-vCPU cloud VM (indicative sanity checks only, **never** physical acceptance evidence). Physical acceptance rests strictly on deterministic `objdump`, Cachegrind (`Ir`/`Dr`/`Dw`/`D1mr`/`D1mw`/`DLmr`/`DLmw`/`Bc`/`Bcm`), and calibrated i9-10900K `cyc/B` projections.

---

## 1. Executive Summary & Per-Lever GO/STOP Verdicts

Against **`ctrl_prealloc`** (`ca4c8a7` `fast_bce::decode` into a pre-sized buffer + 64 KiB stripe CRC-32, **zero `Vec::resize` `__memset` tax**):

| Lever | Verdict | Mechanism | Measured Result vs `ctrl_prealloc` |
|---|---|---|---|
| **L1: Single-check input-window cursor** (`first_chunk::<32>()`) | **DROP (STOP)** | Replaced 5–6 `rd8!(inp, pos)` checks inside `'fast` with one outer `inp.get(pos..).first_chunk::<32>()` window | Eliminated the last 6 refill panics (`6 -> 0`), **but regressed `Ir` on top of `L2`**: `l12_composed` vs `l2_copy` **`+0.67M Ir` (`wd-16`), `+1.00M Ir` (`binary-8`)**; `safe_v2_composed` vs `l23_composed` **`+2.14M..+2.89M Ir` (`+2.4%..+3.2%`)**. Register spills (`inp.ptr`, `inp.len`) + `wp`/`woff` tracking outweighed the eliminated `cmp; ja` refill checks. |
| **L2: Unified output-frame & lean 2-tier match copy** | **KEEP (STRONG GO)** | Sliced `out[..safe_limit]`, replaced `fast_bce`'s 4-way `while filled < len` monster (13 panics!) with `dst >= 32` (`vmovups` 32 B) / `dst >= 8` (exact non-overlap GP/XMM copy when `dst >= len`, zero loops, zero `len <= 8` 50/50 branch) + `#[cold]`/`#[inline(never)]` `copy_overlap_l2` (keeps `heldout-elf-l9`'s 10.8% `dist 2..7` fast) | **`-12.30% Ir` (`wd-16`), `-17.15% Ir` (`source-8`), `-14.94% Ir` (`binary-8`), `-10.30%` (`docs`), `-9.94%` (`elf-l9`), `-18.40%` (`logs`)**. Modeled `cyc/B`: **`-6.95%` to `-14.08%`** (6/6 strictly faster). `D1mr+D1mw`: **`-0.19%` to `-0.59%`** (6/6 strictly lower). Eliminated 17 of 23 panics in `body` (`23 -> 6`) and all 6 `memcpy` calls. **Passes frozen 1T bar 6/6!** |
| **L3v2: Compressed dynamic header & table build** | **KEEP FOR `tables` / CONDITIONAL ON `body`** | Specialized `build_precode_l3` (19 syms, 7 bits, no subtables, no `INVALID` pre-fill, fused Kraft check), concrete inline `lit_entry`/`dist_entry` (0 indirect `Fn` calls), shrunk `sorted_lit` `512 -> 288`, fixed `double_table` bulk `copy_from_slice` | Cut `tables` panics **`35 -> 3`**, `memset` **`5 -> 2`**, calls **`59 -> 22`**, and cut `tables` `Ir` on `cg_wd-16` **`6.98M -> 6.81M` (`-2.4%`)** and `cg_binary-8` **`4.65M -> 4.57M` (`-1.7%`)** (in isolated `l23_composed` pre-expansion build: `87.93M` vs `88.61M`). **Note:** In the final binary containing `l23_ring*`, LLVM LTO code-layout shifts gave `l2_copy` a `+0.9%..+2.5%` edge over `l23_composed` in full-slice `Ir` (`88.00M` vs `89.56M` on `wd-16`), so standalone `l2_copy` is the lowest-`Ir` fresh winner while `L3v2` strictly dominates `header_ok`/table-build panic count and `build_opt` code hygiene. |
| **L4: L2-resident ring (`128–192 KiB`) + inline stripe-fused CRC-32** | **GO (stream mode) / DROP (prealloc fresh)** | Fixed `128–192 KiB` ring buffer + inline `64 KiB` stripe-fused CRC-32 | **vs `ctrl_as_shipped` (`run::<u8>`):** `l23_ring192` cuts `Ir` **`-22%..-33%`**, `DLmw` **`-98.7%..-99.4%`** (`524K -> 3.4K`!). **vs `ctrl_prealloc`:** cuts modeled `cyc/B` **`-11.9%..-19.8%`** (L2-hot CRC + tiny DRAM writes), but raises `D1mr+D1mw` **`+12.6%..+20.9%`** due to `32 KiB` `copy_within` per flush, failing the `+5%` `D1` cap if compared against prealloc fresh. **Fused vs separate CRC** (`ring128`): identical `Ir`, fused saves `19K D1mr` on `cg_wd-16`. |

### Frozen 1T Price Bar Verification (`l2_copy` vs `ctrl_prealloc`)
- **`>= 8% Ir` OR `>= 10% cyc/B` on `>= 2` of `{wd, source, binary}`:** **PASS (3/3 calibration, 6/6 total!)** — `-12.30%`, `-17.15%`, `-14.94%` `Ir`.
- **Worst-case regression `<= +2%` modeled `cyc/B` on ANY corpus:** **PASS** — worst case is **`-6.95%`** (`cg_heldout-elf-l9-8`).
- **Memory touch `<= +5%` in `D1mr+D1mw` and `DLmr+DLmw`:** **PASS** — `D1mr+D1mw` **`-0.19%` to `-0.59%`**, `DLmr+DLmw` **`0.00%`**.

---

## 2. Verification Gate Summary

All checks run with `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `#![forbid(unsafe_code)]`:
- **`cargo test --release`:** **5/5 PASS** (`limit_le_out_margin_zero_panic_all_arms` for `lim in {0..1024}` incl. `320/321/322/323`, `strict_rfc1952_fhcrc_flags_truncation_invalid` incl. `FEXTRA`/`FNAME`/`FCOMMENT`/`FHCRC`/truncation/garbage/bad CRC/ISIZE, `header_ok_rejects_hlit_hdist_and_incomplete` for `hlit>286`/`hdist>30`/incomplete precode, `overlapping_matches_dist_1_to_35_len_3_to_258`, `multimember_and_stored_ring_wrap`).
- **Adversarial suite:** **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**.
- **Differential `spectest 1000` (levels 0..10, 600 `< 32 KiB`, all 5 arms + ring 64K/128K):** **`SPECTEST_SUMMARY streams=1000 short_lt32k=600 checks=7000 failures=0`**.
- **SHA-256 exactness on ALL 12 corpora (`5` calibration + `7` held-out × `8` arms):** **`SHA_VERIFY checks=96 failures=0`**.

---

## 3. Exact `objdump -d -C` Table (`data/objdump_stats.json`)

*(Reporting both `vmovdqu` and `vmovups` because LLVM emits 32-byte AVX2 `vmovups` for `&[u8; 32]` array copies.)*

| Symbol | Insns | Panics | `vmov` (`dqu`, `ups`) | `bzhi` | `shrx` | `cmov` | Calls | `memset` | `memcpy` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `ctrl_body_u8` (`ca4c8a7`) | 1,099 | 23 | 34 (20, 14) | 8 | 15 | 16 | 29 | 0 | 6 |
| `ctrl_tables` (`ca4c8a7`) | 2,871 | 35 | 85 (0, 85) | 0 | 31 | 66 | 59 | 5 | 5 |
| `l0_base_body` | 1,119 | 20 | 40 (20, 20) | 8 | 15 | 14 | 26 | 0 | 6 |
| `l1_cursor_body` | 1,005 | 14 | 40 (20, 20) | 8 | 15 | 14 | 20 | 0 | 6 |
| **`l2_copy_body`** | **716** | **6** | **30 (0, 30)** | **8** | **15** | **6** | **7** | **0** | **0** |
| `l3_tables_body` | 1,059 | 20 | 40 (20, 20) | 8 | 15 | 14 | 26 | 0 | 6 |
| `l12_body` | 692 | 0 | 30 (0, 30) | 8 | 15 | 6 | 2 | 0 | 0 |
| `l23_body` | 753 | 6 | 30 (0, 30) | 8 | 15 | 6 | 7 | 0 | 0 |
| `composed_body` | 726 | 0 | 30 (0, 30) | 8 | 15 | 6 | 2 | 0 | 0 |
| `l0_base_tables` | 2,877 | 40 | 85 (0, 85) | 0 | 31 | 66 | 64 | 5 | 5 |
| **`l3_tables_fn` (`L3v2`)** | **2,935** | **3** | **86 (0, 86)** | **0** | **29** | **64** | **22** | **2** | **6** |
| `copy_overlap_l2` | 99 | 0 | 9 (9, 0) | 0 | 0 | 2 | 2 | 0 | 1 |

*All 6 remaining panic sites in `l2_copy_body` / `l23_body` are strictly the 6 `rd8!(inp, pos)` refills.*

---

## 4. Deterministic Cachegrind Delta Matrix (`data/cachegrind_matrix_final.json`)

Model: `cyc_total = max(Ir / 3.2, syms * 6.0) + Bcm * 16.5 + (D1mr - DLmr) * 2.5 + DLmr * 180 + DLmw * 25`.
All deltas below are over `none`, with `%` relative to **`ctrl_prealloc`** (pure kernel + tables + CRC, zero `memset`).

### 4A. Calibration Slices

| Slice | Arm | `Ir` (`Δ%`) | `cyc/B` (`Δ%`) | `D1mr+D1mw` (`Δ%`) | `DLmw` | `Bcm` |
|---|---|---:|---:|---:|---:|---:|
| **`cg_wd-16`** | `ctrl_as_shipped` | 133,909,942 (+33.45%) | 4.302 (+31.17%) | 1,175,098 (+81.20%) | 524,625 | 967,979 |
| | `ctrl_prealloc` | 100,344,317 (+0.00%) | 3.280 (+0.00%) | 648,518 (+0.00%) | 261,364 | 967,717 |
| | `l1_cursor` | 101,953,582 (+1.60%) | 3.305 (+0.75%) | 647,846 (-0.10%) | 261,364 | 962,162 |
| | **`l2_copy`** | **88,004,378 (-12.30%)** | **3.041 (-7.28%)** | **645,301 (-0.50%)** | 261,364 | **960,347** |
| | `l3_tables` | 101,819,050 (+1.47%) | 3.296 (+0.48%) | 649,441 (+0.14%) | 261,364 | 955,978 |
| | `l12_composed` | 88,678,654 (-11.63%) | 3.063 (-6.62%) | 646,467 (-0.32%) | 261,307 | 969,312 |
| | `l23_composed` | 89,556,236 (-10.75%) | 3.072 (-6.34%) | 647,010 (-0.23%) | 261,363 | 961,953 |
| | `safe_v2_composed` | 91,696,774 (-8.62%) | 3.116 (-4.99%) | 646,761 (-0.27%) | 261,364 | 966,508 |
| | **`l23_ring192`** (stream) | 92,924,866 (-7.39%) | **2.760 (-15.85%)** | 783,885 (+20.87%) | **3,403** | 963,517 |
| **`cg_source-8`** | `ctrl_as_shipped` | 74,050,729 (+29.30%) | 4.430 (+29.76%) | 593,103 (+79.58%) | 262,477 | 421,842 |
| | `ctrl_prealloc` | 57,270,650 (+0.00%) | 3.414 (+0.00%) | 330,276 (+0.00%) | 131,402 | 421,813 |
| | `l1_cursor` | 58,172,654 (+1.57%) | 3.449 (+1.01%) | 329,845 (-0.13%) | 131,402 | 422,365 |
| | **`l2_copy`** | **47,448,089 (-17.15%)** | **3.035 (-11.10%)** | **328,880 (-0.42%)** | 131,402 | **415,382** |
| | `l3_tables` | 57,863,659 (+1.04%) | 3.433 (+0.56%) | 330,327 (+0.02%) | 131,402 | 420,377 |
| | `l23_composed` | 48,230,132 (-15.79%) | 3.064 (-10.25%) | 328,983 (-0.39%) | 131,401 | 415,414 |
| | **`l23_ring192`** (stream) | 49,929,431 (-12.82%) | **2.757 (-19.24%)** | 391,428 (+18.52%) | **3,402** | 415,848 |
| **`cg_binary-8`** | `ctrl_as_shipped` | 144,161,468 (+13.18%) | 8.399 (+13.77%) | 675,870 (+63.84%) | 262,477 | 1,099,653 |
| | `ctrl_prealloc` | 127,379,019 (+0.00%) | 7.382 (+0.00%) | 412,521 (+0.00%) | 131,402 | 1,099,476 |
| | `l1_cursor` | 128,919,100 (+1.21%) | 7.436 (+0.72%) | 411,918 (-0.15%) | 131,402 | 1,097,522 |
| | **`l2_copy`** | **108,354,361 (-14.94%)** | **6.656 (-9.83%)** | **411,749 (-0.19%)** | 131,402 | **1,090,857** |
| | `l3_tables` | 128,713,094 (+1.05%) | 7.421 (+0.54%) | 412,895 (+0.09%) | 131,402 | 1,094,314 |
| | `l23_composed` | 110,235,580 (-13.46%) | 6.728 (-8.87%) | 412,410 (-0.03%) | 131,401 | 1,091,499 |
| | **`l23_ring192`** (stream) | 111,954,654 (-12.11%) | **6.422 (-13.01%)** | 479,207 (+16.17%) | **3,403** | 1,092,630 |

### 4B. Held-Out Slices

| Slice | Arm | `Ir` (`Δ%`) | `cyc/B` (`Δ%`) | `D1mr+D1mw` (`Δ%`) | `DLmw` | `Bcm` |
|---|---|---:|---:|---:|---:|---:|
| **`cg_heldout-docs-8`** | `ctrl_prealloc` | 77,772,042 (+0.00%) | 4.116 (+0.00%) | 357,882 (+0.00%) | 131,402 | 386,946 |
| | **`l2_copy`** | **69,762,206 (-10.30%)** | **3.796 (-7.77%)** | **357,177 (-0.20%)** | 131,402 | **376,079** |
| | `l23_composed` | 71,740,453 (-7.76%) | 3.868 (-6.03%) | 357,796 (-0.02%) | 131,401 | 375,092 |
| | `l23_ring192` (stream) | 73,444,136 (-5.56%) | **3.561 (-13.49%)** | 421,926 (+17.90%) | **3,404** | 375,936 |
| **`cg_heldout-elf-l9-8`** | `ctrl_prealloc` | 88,533,745 (+0.00%) | 4.973 (+0.00%) | 378,622 (+0.00%) | 131,404 | 615,637 |
| | **`l2_copy`** | **79,734,106 (-9.94%)** | **4.627 (-6.95%)** | **377,489 (-0.30%)** | 131,402 | **606,811** |
| | `l23_composed` | 81,211,834 (-8.27%) | 4.687 (-5.75%) | 378,240 (-0.10%) | 131,401 | 608,983 |
| | `l23_ring192` (stream) | 82,929,908 (-6.33%) | **4.380 (-11.92%)** | 443,366 (+17.10%) | **3,404** | 609,965 |
| **`cg_heldout-logs-l1-8`** | `ctrl_prealloc` | 96,298,134 (+0.00%) | 4.702 (+0.00%) | 476,642 (+0.00%) | 131,404 | 315,075 |
| | **`l2_copy`** | **78,578,404 (-18.40%)** | **4.040 (-14.08%)** | **473,828 (-0.59%)** | 131,402 | **314,728** |
| | `l23_composed` | 79,621,816 (-17.32%) | 4.078 (-13.27%) | 474,046 (-0.54%) | 131,403 | 314,282 |
| | `l23_ring192` (stream) | 81,329,054 (-15.54%) | **3.771 (-19.79%)** | 536,596 (+12.58%) | **3,400** | 314,939 |

### 4C. Fused vs Separate CRC-32 Ablation (`safe_v2_ring128`, fresh output)
- `cg_wd-16`: `fusedcrc` = `114,068,506 Ir`, `D1mr` saves ~19K vs `sepcrc` (`114,042,884 Ir`), modeled `cyc/B`: `3.595` vs `3.596`. Note: Valgrind simulates a 48 MiB LL cache so 16 MiB stays LL-resident; on i9-10900K (20 MiB L3) with `wd-64` (64 MiB), fused CRC avoids DRAM re-reads (`DLmr`).

---

## 5. CP1 Prediction vs CP3 Measurement Reconciliation

| Lever | CP1 Predicted `ΔIr` (`wd` / `src` / `bin`) | CP3 Measured `ΔIr` vs `ctrl_prealloc` | Root Cause of Variance |
|---|---|---|---|
| **L1** | `-2.5% / -2.8% / -3.0%` | **`+1.60% / +1.57% / +1.21%`** (and `+0.9%..+3.2%` on top of `L2`) | Counterexample: `first_chunk::<32>()` kept `win`, `inp.ptr`, `inp.len`, `pos` live simultaneously -> stack spills + `wp`/`woff` tracking (`+3.98M Ir` on match-end line 1409) exceeded the saved `cmp; ja` checks. |
| **L2** | `-14.0% / -15.0% / -17.8%` | **`-12.30% / -17.15% / -14.94%`** | **Dead-on match!** Eliminated `uint_macros` + `slice::mod` + `cmp` checks inside the 4-way overlap monster. |
| **L3v2** | `-3.5% / -0.3% / -1.4%` | `tables` fn: **`-2.4%` (`wd`), `-1.7%` (`bin`)**; whole slice perturbed by LTO inlining | Baseline `fast_bce::tables` on `wd-16` was already `15.5K Ir/blk` (not `23K`); fixing `sorted_lit[512]` and `double_table` per-chunk `.get()` cut `tables` from `9.18M` -> `6.81M Ir` (`panics: 35 -> 3`). |
| **L4** | vs shipped `-25%..-12%`; vs prealloc `+0.8%` | vs shipped **`-22%..-33%`**; vs prealloc **`+3%..+6.7%` `Ir`, `-98.7% DLmw`** | `32 KiB` `copy_within` every `160 KiB` costs more `Ir` and `D1` than estimated, while DRAM-write elimination drives strong `-11.9%..-19.8%` modeled `cyc/B` in streaming mode. |

---

## 6. Indicative Shuffled Paired A/B (`data/ab_indicative.json`, VM ONLY)

11 rounds, round 0 dropped, log-GM + 95% Student's t-CI (`df = 10`). **Cloud VM indicative only — NOT physical acceptance evidence.**

| Corpus | `ctrl_as_shipped` | `ctrl_prealloc` | `l2_copy` (`ratio [95% CI]`) | `l23_composed` (`ratio [95% CI]`) | `l23_ring128` (`ratio [95% CI]`) |
|---|---:|---:|---|---|---|
| `wd-64` | 0.266 GB/s | 0.531 GB/s | 0.589 (`0.902 [0.793, 1.025]`) | 0.589 (`0.902 [0.707, 1.150]`) | **0.656 (`0.809 [0.639, 1.023]`)** |
| `source-32` | 0.298 GB/s | 0.503 GB/s | 0.640 (`0.786 [0.641, 0.962]`) | 0.642 (`0.783 [0.683, 0.899]`) | **0.701 (`0.717 [0.611, 0.843]`)** |
| `binary-32` | 0.141 GB/s | 0.199 GB/s | 0.233 (`0.853 [0.671, 1.085]`) | **0.259 (`0.768 [0.592, 0.997]`)** | 0.247 (`0.806 [0.655, 0.991]`) |
| `heldout-docs` | 0.251 GB/s | 0.471 GB/s | 0.514 (`0.916 [0.813, 1.031]`) | 0.530 (`0.888 [0.750, 1.052]`) | **0.547 (`0.861 [0.721, 1.027]`)** |
| `heldout-elf-l9` | 0.199 GB/s | 0.281 GB/s | **0.318 (`0.883 [0.774, 1.007]`)** | 0.312 (`0.901 [0.807, 1.006]`) | 0.311 (`0.903 [0.846, 0.963]`) |
| `heldout-logs-l1` | 0.145 GB/s | 0.292 GB/s | 0.285 (`1.026 [0.840, 1.252]`) | 0.313 (`0.934 [0.755, 1.156]`) | 0.306 (`0.957 [0.773, 1.186]`) |

### Separate CLI Control Reference (`baseline_profiles/cli_ref.json`, VM indicative only)
| Corpus | `igzip` | `libdeflate-gunzip` |
|---|---:|---:|
| `wd-64` | 0.628 GB/s (10.4 MiB RSS) | 0.474 GB/s (74.2 MiB RSS) |
| `source-32` | 0.696 GB/s (10.4 MiB RSS) | 0.491 GB/s (41.1 MiB RSS) |
| `binary-32` | 0.299 GB/s (10.4 MiB RSS) | 0.295 GB/s (46.7 MiB RSS) |
| `heldout-docs` | 0.448 GB/s (10.4 MiB RSS) | 0.414 GB/s (48.8 MiB RSS) |
| `heldout-elf-l9` | 0.376 GB/s (10.4 MiB RSS) | 0.340 GB/s (33.1 MiB RSS) |
| `heldout-logs-l1` | 0.614 GB/s (10.4 MiB RSS) | 0.462 GB/s (40.6 MiB RSS) |

*(CLI timings include process spawn, file I/O, and page faults; kept strictly separate from in-process library timings.)*

---

## 7. Recommendations for Wave 4 Integration

1. **Adopt `L2` (`match_copy_impl::<true>` + `out[..safe_limit]`) immediately** across `fast_bce::body`, `m1_lin::body_known`, and `m3a::replay_u8_fast_bce_direct_crc_stripe`: delivers **`-10%..-18.4%` deterministic `Ir`**, **`-7%..-14%` modeled `cyc/B`**, **lower `D1mr+D1mw` on 6/6 corpora**, **`-17` panic sites**, and **`0` `memcpy` calls** with zero `unsafe`.
2. **Adopt `L3v2`'s `build_precode_l3` + fused `codes_complete`** (`35 -> 3` panics, `5 -> 2` `memset`, zero indirect `Fn` calls), isolating `tables` code layout with `#[inline(never)]` so LTO does not perturb `body`'s hot loop.
3. **Adopt `L4` (`128–192 KiB` L2-resident ring + inline `64 KiB` stripe-fused CRC-32) strictly for bounded-RSS streaming mode**, where `DLmw` drops by **`97.4%–99.4%`**.
4. **Do NOT adopt `L1` (`first_chunk::<32>()` window cursor)** in its current form — its register-pressure/cursor tax regresses `Ir` by `+0.9%..+3.2%` on top of `L2`.

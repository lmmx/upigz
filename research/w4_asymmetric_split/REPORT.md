# Wave 4 Final Report — Asymmetric `Split-Direct` Hybrid (`research/w4_asymmetric_split/`)

A 100% safe-Rust (**`#![forbid(unsafe_code)]`**, zero `unsafe` in `src/`) 2-thread asymmetric hybrid DEFLATE/gzip decoder combining:
- **Core 0:** 1-pass `direct_u8` (`DirectDecoder::body_u8` + L2-hot striped CRC-32) over `[0 .. s_1]` (`f* = 0.57` stream-agnostic minimax split — ZERO finder, ZERO `RingLinear`, ZERO tokens, ZERO replay).
- **Core 1:** 1-point `lut16_nib` finder from `f* * len` to the first valid block boundary `s_1`, speculative Pass 1 on `[s_1 .. mid]` (`tok_a`, `phi_mid`) and `[mid .. end]` (`tok_b`, `phi_end`), publishing `s_1` immediately after `tok_a` validates (giving Core 0 >2× timing margin) with up to 4 FP retries.
- **Exact Chaining Safety:** Core 0 only accepts `s_1` if its exact block chain lands on `bp == s_1`. Crossing `s_1` (false positive) sets `abort_c1` and seamlessly continues decoding directly to EOF / `stop_bp` with zero error.
- **Phase B Handoff & Replay:** Core 0 immediately replays `tok_a` from `W(s_1)` while Core 1 concurrently resolves `W(mid) = resolve_phi_valid(phi_mid, W(s_1))` and replays `tok_b`, combined via `crc32fast::Hasher::combine`.
- **Streaming Mode:** Bounded `8 MiB` compressed super-chunk windows with a `288 KiB` rolling prefix buffer (`WINDOW + 256 KiB + OUT_MARGIN`) flushing straight to `Write` while holding only suffix tokens (`~2–6 MiB`, L3-resident on i9-10900K's `20 MiB` L3). Members `< 512 KiB` compressed bypass threading straight to `1T direct_u8`.

> **Environment caveat (indicative only):** Wall-clock A/B timings were collected on a shared 4-vCPU (`2` physical cores) cloud VM (`Intel(R) Xeon(R) CPU @ 2.30GHz`). **Cloud VM wall-clock timings are indicative sanity checks only, never acceptance evidence.** Acceptance relies on deterministic ISA/microarchitectural metrics (`objdump`, Valgrind Cachegrind with i9-10900K cache geometry `I1=32K, D1=32K, LL=20M`, DRAM `B/B`, and analytical projections).

---

## 1. Verdict Summary

- **CP1 Frozen 2T Price Bar:** **`GO`** ([`PRICE_MODEL.md`](PRICE_MODEL.md)) — predicted `0.686–0.719×` of `1T direct_u8` (`<= 0.78×`), `-26.4%` to `-67.1%` vs `2T m3a_lin_composed` (`-27.7%` to `-32.2%` even vs optimistic `1 MiB` chunk `m3a`), and `1.350–1.984 B/B` cold-DRAM traffic (`<= 2.2 B/B`).
- **CP2 Implementation & Verification:** **`PASS`** — `545/545` adversarial (`0 fail, 0 panic, 0 known_gap`), `spectest 600` (`360 < 32 KiB`, `3,000/3,000` checks, `0 failures`), `60/60` calibration + held-out corpus SHA-256 checks (`1T`/`2T` × `fresh`/`stream` + Barrier), and explicit injected false-positive `s_1` recovery test (`fresh` and `stream`).
- **CP3 Deterministic Cachegrind Total-Work Win vs `2T m3a_lin_composed`:** **`100%` of cells (`9/9`)** — cuts total `Ir/B` by **`-28.9%` to `-55.5%`** (`stream`) and **`-27.0%` to `-61.1%`** (`fresh`), cuts `D1mr/B` by **`-34.0%` to `-59.0%`**, and cuts `Bcm/B` by **`-20.7%` to `-73.3%`**. Actual streaming DRAM traffic (i9-10900K 20 MiB L3 simulation) is **`0.223–0.933 B/B`** across all 6 slices (strictly `<< 2.2 B/B`!).

---

## 2. Verification Gate Summary (`data/cp3_verify.txt`)

- **`cargo test --release`:** **6/6 PASS** (`limit_le_out_margin_zero_panic`, `strict_fhcrc_flags_truncation_trailing_garbage`, `injected_false_positive_s1_recovers_byte_exact`, `real_split_hit_fresh_and_stream_barrier_and_pipelined`, `concat_multimember_and_overlapping_copies`, `adversarial_suite_all_545_zero_gaps`).
- **Adversarial suite:** `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`.
- **Spectest (`levels 0..=10`, stored/fixed/dynamic, overlaps, short `< 32 KiB` histories):** `SPECTEST_SUMMARY streams=600 short_lt32k=360 checks=3000 failures=0`.
- **12-corpus exact SHA-256 matrix (`data/cp3_verify.txt`):** `CORPUS_SUMMARY checks=60 status=PASS`.
  - Real-world split hit rate (stream): `wd-64` `1/1`, `wd-256` `5/5`, `source-32` `1/1`, `binary-32` `2/2`, `heldout-wd-tail` `1/1`, `heldout-docs` **`2/2` (`fp_ret=3` real-world false positives caught & retried cleanly!)**, `heldout-elf-l9` `1/1`, `heldout-logs-l1` `1/1`.
  - Bypass / graceful fallback: `source-small` `0/0` (1T direct bypass), `heldout-small-1m` `0/0` (1T direct bypass), `heldout-multimember` `0/5` (exact fallback), `heldout-stored` `0/1` (exact fallback).
  - Suffix token footprint (`tok_BB`, `fresh`): `wd-64` `0.099`, `wd-256` `0.097`, `source-32` `0.124`, `binary-32` `0.269`, `heldout-wd-tail` `0.097`, `heldout-elf-l9` `0.212`, `heldout-logs-l1` `0.183`.

---

## 3. Build Hygiene & `objdump` ISA Metrics

- `#![forbid(unsafe_code)]` on `src/lib.rs` and `src/main.rs`; `rg '\bunsafe\b' src/` matches doc comments only (`0 unsafe`).
- Build target matches `ca4c8a7`: `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `codegen-units = 1`, `debug = "line-tables-only"`, `lto = "fat"`.

| Symbol | Insns | Panics | `vmovdqu` | `bzhi` | `shrx` | `cmov` |
|---|---:|---:|---:|---:|---:|---:|
| `DirectDecoder::body_u8` | 1,150 | 24 | **22** | 8 | 15 | 16 |
| `DirectDecoder::decode_fresh_direct` | 532 | 4 | 0 | 0 | 1 | 4 |
| `TokenDecoder::body_tokens_fused_lin_bce` | 1,599 | 43 | 18 | 8 | 15 | 14 |
| `replay_u8_fast_bce_direct_crc_stripe` | 1,386 | 32 | **32** | 0 | 0 | 18 |
| `resolve_phi_valid` | **42** | 1 | 0 | 0 | 0 | 2 |
| `lut_find_block_nibble` | 2,274 | 27 | 0 | 0 | 26 | 54 |

*(Note: After CP2's `cg_annotate` profiled `DirectDecoder::build_opt` hitting `build_slow` on overflow codes `> 11` bits, replacing the tail with `fast_bce::build_opt`'s single-pass inline subtable builder cut `direct_u8_1t` by **`-0.945 Ir/B`** on `cg_wd-16`, **`-0.904 Ir/B`** on `cg_binary-8`, **`-0.668 Ir/B`** on `cg_heldout-docs-8`, and **`-1.035 Ir/B`** on `cg_heldout-elf-l9-8`.)*

---

## 4. Deterministic Cachegrind Delta Matrix (`data/cp3_cachegrind.json`, i9-10900K Geometry)

Simulated with `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`. All numbers are **deltas over `none`** representing **total work summed across both threads**. `DRAM_BB = 64 * (DLmr + DLmw) / raw_bytes`.

### 4A. `stream` Mode (6 Slices)

| Slice | Arm | `Ir/B` | `Dr/B` | `Dw/B` | `D1mr/B` | `D1mw/B` | `DLmr/B` | `DLmw/B` | `Bcm/B` | `DRAM B/B` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `direct_u8_1t` | 6.260 | 1.173 | 0.640 | 0.0249 | 0.0191 | 0.0000 | 0.0006 | 0.0581 | 0.036 |
| `cg_wd-16` | **`split_direct_2t`** | **9.098** | **2.084** | **1.610** | **0.0380** | **0.0457** | 0.0010 | 0.0084 | **0.0733** | **0.601** |
| `cg_wd-16` | `split_direct_2t_barrier` | 9.091 | 2.079 | 1.606 | 0.0380 | 0.0456 | 0.0010 | 0.0084 | 0.0732 | 0.601 |
| `cg_wd-16` | `m3a_lin_composed_2t` | 12.794 | 3.366 | 3.017 | 0.0576 | 0.0850 | 0.0028 | 0.0199 | 0.0925 | 1.448 |
| `cg_wd-16` | `m1_lin_composed_2t` | 16.817 | 3.180 | 3.292 | 0.0609 | 0.0856 | 0.0005 | 0.0172 | 0.1233 | 1.130 |
| `cg_wd-16` | `m0_branchless_composed_2t` | 17.218 | 2.011 | 5.741 | 0.0642 | 0.1218 | 0.0335 | 0.0980 | 0.0862 | 8.416 |
| `cg_source-8` | `direct_u8_1t` | 7.097 | 1.374 | 0.747 | 0.0262 | 0.0189 | 0.0000 | 0.0011 | 0.0508 | 0.072 |
| `cg_source-8` | **`split_direct_2t`** | **12.098** | **2.693** | **1.559** | **0.0439** | **0.0412** | 0.0000 | 0.0035 | **0.0935** | **0.223** |
| `cg_source-8` | `split_direct_2t_barrier` | 12.098 | 2.693 | 1.559 | 0.0440 | 0.0412 | 0.0000 | 0.0035 | 0.0935 | 0.223 |
| `cg_source-8` | `m3a_lin_composed_2t` | 27.206 | 6.058 | 3.709 | 0.0803 | 0.0920 | 0.0000 | 0.0101 | 0.3102 | 0.644 |
| `cg_source-8` | `m1_lin_composed_2t` | 31.237 | 6.927 | 4.839 | 0.1034 | 0.1030 | 0.0000 | 0.0151 | 0.3328 | 0.966 |
| `cg_source-8` | `m0_branchless_composed_2t` | 32.141 | 4.815 | 7.772 | 0.0903 | 0.1535 | 0.0039 | 0.0370 | 0.3072 | 2.621 |
| `cg_binary-8` | `direct_u8_1t` | 15.596 | 2.818 | 1.455 | 0.0355 | 0.0195 | 0.0000 | 0.0011 | 0.1314 | 0.072 |
| `cg_binary-8` | **`split_direct_2t`** | **22.094** | **4.705** | **2.860** | **0.0562** | **0.0530** | 0.0020 | 0.0126 | **0.1458** | **0.933** |
| `cg_binary-8` | `split_direct_2t_barrier` | 22.078 | 4.696 | 2.851 | 0.0559 | 0.0529 | 0.0025 | 0.0123 | 0.1455 | 0.942 |
| `cg_binary-8` | `m3a_lin_composed_2t` | 34.765 | 8.052 | 4.809 | 0.0914 | 0.0967 | 0.0017 | 0.0115 | 0.2467 | 0.843 |
| `cg_binary-8` | `m1_lin_composed_2t` | 40.831 | 7.973 | 5.625 | 0.1139 | 0.0989 | 0.0000 | 0.0144 | 0.3395 | 0.924 |
| `cg_binary-8` | `m0_branchless_composed_2t` | 32.415 | 4.168 | 9.478 | 0.0895 | 0.1727 | 0.0059 | 0.0657 | 0.2283 | 4.579 |
| `cg_heldout-docs-8` | `direct_u8_1t` | 9.735 | 1.767 | 1.002 | 0.0288 | 0.0196 | 0.0000 | 0.0011 | 0.0465 | 0.072 |
| `cg_heldout-docs-8` | **`split_direct_2t`** | **12.884** | **2.862** | **1.882** | **0.0388** | **0.0401** | 0.0021 | 0.0091 | **0.0577** | **0.714** |
| `cg_heldout-docs-8` | `split_direct_2t_barrier` | 12.882 | 2.866 | 1.886 | 0.0391 | 0.0402 | 0.0019 | 0.0087 | 0.0575 | 0.681 |
| `cg_heldout-docs-8` | `m3a_lin_composed_2t` | 23.645 | 5.861 | 3.962 | 0.0718 | 0.0915 | 0.0007 | 0.0123 | 0.1598 | 0.837 |
| `cg_heldout-docs-8` | `m1_lin_composed_2t` | 30.681 | 6.408 | 4.737 | 0.0923 | 0.1035 | 0.0000 | 0.0156 | 0.1914 | 1.000 |
| `cg_heldout-docs-8` | `m0_branchless_composed_2t` | 26.577 | 3.114 | 9.168 | 0.0789 | 0.1771 | 0.0164 | 0.0841 | 0.1565 | 6.434 |
| `cg_heldout-elf-l9-8` | `direct_u8_1t` | 10.952 | 1.959 | 1.063 | 0.0311 | 0.0196 | 0.0000 | 0.0011 | 0.0735 | 0.072 |
| `cg_heldout-elf-l9-8` | **`split_direct_2t`** | **15.441** | **3.476** | **2.424** | **0.0493** | **0.0530** | 0.0012 | 0.0121 | **0.0856** | **0.853** |
| `cg_heldout-elf-l9-8` | `split_direct_2t_barrier` | 15.470 | 3.487 | 2.434 | 0.0495 | 0.0531 | 0.0012 | 0.0121 | 0.0858 | 0.853 |
| `cg_heldout-elf-l9-8` | `m3a_lin_composed_2t` | 23.905 | 5.824 | 4.024 | 0.0751 | 0.0921 | 0.0017 | 0.0174 | 0.1366 | 1.223 |
| `cg_heldout-elf-l9-8` | `m1_lin_composed_2t` | 29.027 | 5.719 | 4.418 | 0.0889 | 0.0925 | 0.0000 | 0.0169 | 0.1836 | 1.085 |
| `cg_heldout-elf-l9-8` | `m0_branchless_composed_2t` | 24.675 | 2.869 | 8.587 | 0.0787 | 0.1658 | 0.0139 | 0.0973 | 0.1246 | 7.118 |
| `cg_heldout-logs-l1-8` | `direct_u8_1t` | 11.778 | 2.274 | 1.146 | 0.0436 | 0.0190 | 0.0000 | 0.0011 | 0.0377 | 0.072 |
| `cg_heldout-logs-l1-8` | **`split_direct_2t`** | **17.396** | **3.686** | **2.311** | **0.0699** | **0.0488** | 0.0010 | 0.0115 | **0.0581** | **0.798** |
| `cg_heldout-logs-l1-8` | `split_direct_2t_barrier` | 17.396 | 3.686 | 2.311 | 0.0698 | 0.0488 | 0.0010 | 0.0115 | 0.0581 | 0.798 |
| `cg_heldout-logs-l1-8` | `m3a_lin_composed_2t` | 30.115 | 6.647 | 4.050 | 0.1132 | 0.0904 | 0.0015 | 0.0112 | 0.1867 | 0.808 |
| `cg_heldout-logs-l1-8` | `m1_lin_composed_2t` | 34.309 | 6.420 | 4.535 | 0.1407 | 0.0867 | 0.0000 | 0.0147 | 0.2103 | 0.938 |
| `cg_heldout-logs-l1-8` | `m0_branchless_composed_2t` | 29.867 | 4.419 | 6.332 | 0.1112 | 0.1250 | 0.0091 | 0.0620 | 0.1894 | 4.551 |

### 4B. `fresh` Mode (Calibration Slices)

| Slice | Arm | `Ir/B` | `D1mr/B` | `Bcm/B` | `DRAM B/B` | `SD / m3a` `Ir` |
|---|---|---:|---:|---:|---:|---:|
| `cg_wd-16` | `direct_u8_1t` | 6.097 | 0.0224 | 0.0581 | 1.001 | — |
| `cg_wd-16` | **`split_direct_2t`** | **8.577** | **0.0365** | **0.0733** | **1.170** | **`-27.0%`** |
| `cg_wd-16` | `m3a_lin_composed_2t` | 11.750 | 0.0572 | 0.0924 | 1.332 | — |
| `cg_source-8` | `direct_u8_1t` | 6.897 | 0.0236 | 0.0508 | 1.001 | — |
| `cg_source-8` | **`split_direct_2t`** | **10.280** | **0.0345** | **0.0830** | **1.108** | **`-61.1%`** |
| `cg_source-8` | `m3a_lin_composed_2t` | 26.433 | 0.0842 | 0.3107 | 1.586 | — |
| `cg_binary-8` | `direct_u8_1t` | 15.396 | 0.0329 | 0.1313 | 1.001 | — |
| `cg_binary-8` | **`split_direct_2t`** | **21.477** | **0.0546** | **0.1457** | **1.404** | **`-36.9%`** |
| `cg_binary-8` | `m3a_lin_composed_2t` | 34.050 | 0.0963 | 0.2469 | 1.929 | — |

---

## 5. Indicative Shuffled Paired A/B (`data/cp3_bench_ab.csv`, Round 0 Dropped, 7 Rounds)

**Cloud VM indicative only!** Log-GM (`ms`), two-sided 95% Student's t-CI (`df = 6`).

### 5A. `stream` Mode

| Corpus | `dir1t` | **`SD2t`** | `SDbar` | `m3a2t` | `m1_2t` | `m0_2t` | `SD / dir1t` `[95% CI]` | **`SD / m3a`** `[95% CI]` | `SD / bar` |
|---|---:|---:|---:|---:|---:|---:|---|---|---:|
| `wd-64` | 106.6 | 112.8 | 106.6 | 126.3 | 188.0 | 197.2 | `1.058 [0.870,1.287]` | `0.893 [0.727,1.097]` | 1.058 |
| `source-32` | 69.9 | **44.5** | 47.5 | 163.1 | 198.2 | 227.3 | **`0.637 [0.555,0.731]`** | **`0.273 [0.257,0.290]`** | 0.938 |
| `binary-32` | 114.4 | **83.0** | 89.6 | 127.5 | 180.9 | 145.9 | **`0.726 [0.628,0.839]`** | **`0.651 [0.601,0.706]`** | 0.926 |
| `wd-256` | 430.2 | 464.5 | 491.5 | 502.8 | 757.0 | 899.5 | `1.080 [0.932,1.251]` | `0.924 [0.782,1.091]` | 0.945 |
| `heldout-wd-tail` | 98.6 | **88.6** | 89.3 | 98.9 | 155.9 | 187.0 | `0.899 [0.774,1.043]` | `0.896 [0.781,1.027]` | 0.993 |
| `heldout-docs` | 74.1 | 86.4 | 88.8 | 170.8 | 186.9 | 233.8 | `1.165 [0.803,1.691]` | **`0.506 [0.371,0.688]`** | 0.972 |
| `heldout-elf-l9` | 67.3 | **41.7** | 42.0 | 65.1 | 83.8 | 72.3 | **`0.619 [0.605,0.634]`** | **`0.641 [0.537,0.764]`** | 0.993 |
| `heldout-logs-l1` | 82.0 | **49.2** | 57.0 | 109.7 | 138.0 | 123.0 | **`0.601 [0.445,0.810]`** | **`0.449 [0.402,0.501]`** | 0.864 |

### 5B. `fresh` Mode

| Corpus | `dir1t` | **`SD2t`** | `SDbar` | `m3a2t` | `m1_2t` | `m0_2t` | `SD / dir1t` `[95% CI]` | **`SD / m3a`** `[95% CI]` | `SD / bar` |
|---|---:|---:|---:|---:|---:|---:|---|---|---:|
| `wd-64` | 145.3 | **108.7** | 109.2 | 123.4 | 169.5 | 249.2 | **`0.748 [0.675,0.829]`** | **`0.881 [0.838,0.925]`** | 0.996 |
| `source-32` | 81.2 | **58.2** | 58.0 | 157.7 | 191.9 | 297.5 | **`0.716 [0.703,0.730]`** | **`0.369 [0.354,0.385]`** | 1.004 |
| `binary-32` | 168.1 | **146.3** | 145.2 | 209.8 | 276.0 | 367.1 | `0.870 [0.746,1.014]` | **`0.697 [0.578,0.840]`** | 1.008 |
| `wd-256` | 565.3 | **411.0** | 440.7 | 473.6 | 693.3 | 1010.5 | **`0.727 [0.698,0.758]`** | **`0.868 [0.784,0.960]`** | 0.932 |
| `heldout-wd-tail` | 158.3 | **145.1** | 149.1 | 173.7 | 230.2 | 331.2 | `0.917 [0.797,1.054]` | `0.835 [0.643,1.084]` | 0.973 |
| `heldout-docs` | 90.5 | **89.4** | 86.8 | 118.3 | 162.6 | 258.7 | `0.987 [0.935,1.041]` | **`0.755 [0.732,0.779]`** | 1.029 |
| `heldout-elf-l9` | 74.3 | **52.0** | 50.1 | 71.5 | 86.1 | 117.7 | **`0.699 [0.551,0.887]`** | **`0.727 [0.623,0.848]`** | 1.037 |
| `heldout-logs-l1` | 84.5 | **58.6** | 59.2 | 101.9 | 126.1 | 179.4 | **`0.693 [0.657,0.732]`** | **`0.575 [0.562,0.588]`** | 0.990 |

**`Split-Direct 2T` beats `m3a_lin_composed_2t` in `16/16` cells** (`12/16` 95% t-CIs strictly `< 1.00`) and beats `m1_lin_composed_2t` and `m0_branchless_composed_2t` in `16/16` cells.

### 5C. `f*` Sweep Sanity Check (`data/cp3_f_sweep.csv`, `stream`, 5 Post-Warmup Rounds)

| `f` | `wd-64` (ms) | `source-32` (ms) | `binary-32` (ms) |
|---:|---:|---:|---:|
| `0.45` | 88.5 | 46.8 | 87.2 |
| `0.50` | 86.1 | 41.9 | 80.3 |
| `0.54` | 89.3 | 40.0 | **75.5** |
| **`0.57`** *(frozen CP1)* | **76.9** | **37.9** | 76.9 |
| `0.60` | 78.1 | 38.6 | 79.1 |
| `0.64` | 83.2 | 40.3 | 82.9 |
| `0.68` | 79.9 | 41.8 | 87.6 |

Our closed-form minimax `f* = 0.57` (zero corpus sniffing) hits the exact empirical optimum on `wd-64` and `source-32`, and is within `1.8%` on `binary-32`.

---

## 6. Barrier vs Pipelined Ablation & CP1 vs CP3 Reconciliation

1. **Barrier vs Pipelined separation:**
   - Total Cachegrind `Ir/B` is identical (`< 0.1%` difference across all 6 slices).
   - Wall-clock `SD / bar` is `0.864–1.058` (median `~0.98`), confirming **`~97%` of `Split-Direct`'s gain comes from prefix-direct representation + 1-point finder + 2-core Phase A/B overlap**, while pipelining `resolve_phi_valid` (`42 insns`, `~0.04 ms`) contributes `~0–3%` with zero added instruction work.
2. **Honest CP1 vs CP3 reconciliation:**
   - **Matched predictions:** `cg_binary-8` modeled crit `0.717×` (CP1 `0.686×`), `cg_heldout-docs-8` `0.727×` (CP1 `0.748×`), `cg_heldout-elf-l9-8` `0.739×` (CP1 `0.697×`), `cg_heldout-logs-l1-8` `0.799×` (CP1 `0.779×`), `cg_wd-16` `0.772×` (CP1 `0.697×` on full `wd-64`, higher on `16 MiB` slice because `Lut16Nibble::new()` is `0.13 Ir/B` on `16 MiB` vs `0.03 Ir/B` on `64 MiB`).
   - **Fixed during CP3:** `DirectDecoder::build_opt` originally delegated overflow codes (`len > 11`) to `build_slow`, inflating `direct_u8_1t` by `+0.67` to `+1.04 Ir/B`. Replacing with `fast_bce::build_opt`'s single-pass inline subtable builder brought `cg_wd-16` `direct_u8_1t` down from `7.042` to `6.097 Ir/B` (within `0.19 Ir/B` of CP1's `5.900`).
   - **Explained `cg_source-8` gap (`0.885×` crit est vs CP1 `0.719×`):** On the smaller `8 MiB` Cachegrind slice (`1.33 MiB gz`), the 1-point finder's fixed scan cost (`2.57M Ir` + `2.13M Ir` `Lut16Nibble::new()` = `0.56 Ir/B` on `8 MiB` vs `0.13 Ir/B` on full `35.9 MiB` `source-32`!) is 4.3× larger per byte. On full `source-32`, `Split-Direct` matches CP1 (`0.637×` stream / `0.716×` fresh).
   - **Explained `stream/wd-64` (`1.058×`) & `stream/wd-256` (`1.080×`) cloud wall-clock gap vs `fresh/wd-64` (`0.748×`) & `fresh/wd-256` (`0.727×`):** In `decode_stream_padded_with_scratch`, each 8 MiB super-chunk currently allocates two temporary `Box<[u16; WINDOW]>` zeroed buffers and performs 2 `std::thread::scope` spawns/joins (10 spawns on `wd-256`), plus serial `out_a`/`out_b` flushing to `CountingSink`. Moving `phi_mid`/`phi_end` to reusable `Option` fields and reusing a single scoped worker thread is a clean, low-risk integration polish before i9-10900K qualification.
   - **Real-world false-positive catch (`heldout-docs`):** `stream` caught 3 false positives (`fp_ret=3`), retried cleanly, and hit `2/2` splits byte-exact. `fresh` hit `0/1` (`c1_fb=1`, safe fallback to 1T direct) — explaining why `fresh/heldout-docs` ran at `0.987×` of `1T direct_u8` while still beating `m3a_2t` (`0.755×`).

---

## 7. Theoretical Generalization to `t = 3, 4`

For `t` cores, Core 0 decodes `[0 .. f]` directly, Cores `1..t-1` run speculative Pass 1 on `(1-f)/(t-1)` each, and all `t` cores replay `(1-f)/t` each:

$$f^*(t) = \frac{r_1}{(t - 1) + r_1}, \qquad \frac{T^*(t)}{d} = f^*(t) + \frac{1 - f^*(t)}{t}\,r_2$$

| `t` | `wd-64` (`f*`, `SD/d`, `m3a/d`) | `source-32` (`f*`, `SD/d`, `m3a/d`) | `binary-32` (`f*`, `SD/d`, `m3a/d`) |
|---:|---|---|---|
| **2** | `0.56`, **`0.690×` (`1.45×`)**, `0.935×` | `0.56`, **`0.712×` (`1.40×`)**, `0.986×` | `0.56`, **`0.676×` (`1.48×`)**, `0.897×` |
| **3** | `0.39`, **`0.510×` (`1.96×`)**, `0.623×` | `0.39`, **`0.530×` (`1.89×`)**, `0.657×` | `0.39`, **`0.496×` (`2.02×`)**, `0.598×` |
| **4** | `0.30`, **`0.402×` (`2.49×`)**, `0.467×` | `0.30`, **`0.420×` (`2.38×`)**, `0.493×` | `0.30`, **`0.390×` (`2.57×`)**, `0.449×` |

**Recommendation for Wave 4 Integration:** **`Split-Direct` is ready for bare-metal i9-10900K qualification as the `t = 2` (and conceptually `t = 3, 4`) fast path**, keeping `m3a_lin_composed` for `t >= 5` and `direct_u8` for `t = 1` / `< 512 KiB` compressed members. Prior to qualification, fold the two tiny `stream` polish items (reuse `phi_mid`/`phi_end` without per-super-chunk `Box` zeroing; reuse Core 1 across super-chunks).

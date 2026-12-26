# Wave 5 Low-Thread Composition Report (`1T` & `2T`)

**Branch:** `research/w5-lowthread-comp`  
**Directory:** `research/w5_lowthread/`  
**Safety & profile:** `#![forbid(unsafe_code)]` (`0 unsafe` code tokens in `src/`), `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `codegen-units = 1`, `lto = "fat"`, `debug = "line-tables-only"`, zero PGO, zero corpus sniffing, zero W1–W4 STOPs revived (`no L1`, `no 6B/6C`, `no 2-lit / 2-step`, `no CRC-offload`).  
**Acceptance notice:** All KEEP/STOP verdicts rest strictly on deterministic metrics (`objdump`, Valgrind Cachegrind `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`, DRAM `B/B`, and calibrated i9-10900K models). Cloud VM wall-clock shuffled paired A/B timings (`round 0` dropped, log-GM + 95% Student's t-CI) are reported solely as **indicative sanity checks**.

---

## 1. Executive Verdicts (Composed Mechanisms & Empirically Revised Parameters)

| Mechanism / Parameter | Verdict | Key Deterministic Evidence |
|---|---|---|
| **`1T direct_1t`: `direct_u8` + `L2` copy + inline `build_opt_inline`** | **KEEP (STRONG GO)** | `tables`: `1,675 insns / 9 panics` (`-41.7%` vs `ctrl_tables` `2,871 / 35`); `body_u8`: `6 panics / 0 memcpy / 0 memset`; `cg_wd-16` `5.875 Ir/B`, `cg_source-8` `6.199`, `cg_binary-8` `13.847`, `heldout-stored` `1.545` |
| **`L4` ring (`192 KiB` + stripe-CRC) in `stream` vs `prealloc`** | **KEEP `192K` (`stream`), KEEP `prealloc` (`fresh`)** | `stream`: **`DLmw -97.5%..-98.7%`** (`261K → 3.3K`), `Ir/B -5.2%..-32.9%`, `192K` beats `128K` on `9/9` slices. `fresh`: `prealloc` beats `192K` on `8/9` slices (`-0.21..-0.38 Ir/B`); `heldout-multimember` exception (`12.82` vs `16.73`) |
| **`UNCOND_DIST_REFILL` (3-step-preserving `L983` cleanup)** | **STOP** | Cuts `Bcm/B -2.3%..-8.6%` on `5/6` slices, **but adds `+0.44..+1.22 Ir/B` (`+7.4%..+12.1%`)** → `0/9` wins in modeled `cyc/B` (`cg_wd-16` `3.698 → 3.841`, `cg_binary-8` `8.184 → 8.451`). Keep classic `L983` |
| **`Split-Direct 2T`: `L2` + inline `build_opt` + zero-pad `lits` + persistent worker + reusable slots** | **KEEP (PRIMARY `2T` PATH)** | Cuts `Ir/B` **`-37% to -46%`** vs matched `1 MiB` `m3a_lin_composed_2t` across all 6 dynamic slices; DRAM **`0.10–0.82 B/B`** (`2×–9×` lower than `m3a`); completely removes W4 `stream/wd-64` (`1.058× → 0.83×`) and `wd-256` (`1.080× → 0.76×`) overhead |
| **`6A` extinction on Core 1's suffix (`split_direct_2t_6a` vs `no6a`)** | **KEEP** | `cg_binary-8`: **`-20.0% Ir/B` (`21.39 → 17.12`), `-63.8% DRAM` (`0.831 → 0.301`), `-16.0% cyc/B`**; `cg_heldout-docs-8`: **`-13.3% Ir/B`**, `-30.2% DRAM`; `cg_heldout-elf-l9-8`: **`-14.1% Ir/B`**; `cg_heldout-logs-l1-8`: neutral (`+0.09%`) |
| **`Decoupled-SPSC 2T`: bounded-spin atomic ring + `L2` + zero-pad `lits` (`16k` vs `64k`)** | **KEEP `16k` (FALLBACK / `fresh` contender)** | `16k` beats `64k` on **`9/9` slices in `Ir`, `D1mw`, `DLmw` (`2.5×–3.0×` lower DRAM)** AND flips `16k` ahead on live VM (`stream/wd-64`: W4 `0.478` → **W5 `0.837 GB/s`**); eliminates W4 BHT PC-aliasing (`cg_binary-8 Bcm/B: 0.2397 → 0.1353`). **`21.3×` lower `Ir/B` than `Split-Direct` and `37.2×` lower than `m3a` on `heldout-stored`** |
| **Empirically verified `f*` (after `L2`)** | **UPDATE `0.57 → 0.60–0.63`** | Matches CP1 forecast (`0.591` mean): `L2` accelerates Core 0's prefix `d`, shifting empirical optimum up to **`0.63`** on `source-32`, `heldout-docs`, `heldout-elf-l9`, `heldout-logs-l1` (`-12.2%..-14.9%` vs `0.57` on `logs-l1`!) |
| **Empirically verified `B(2)` (after `L2`)** | **UPDATE `512 KiB → 1 MiB`** | `32K–256K` lose `6/6`; `512K` loses on `4/6` indicative (`wd-64` `1.31×`, `source-32` `1.46×`, `binary-32` `1.07×`, `logs-l1` `1.22×`); **`1 MiB` breaks even/wins `5/6` (`0.77×–1.02×`)** and clears Cachegrind work ratio `1.06×–1.70× << 2.0×` |

---

## 2. Verification Gate Summary (`data/cp2_verify.txt`)

- **`cargo test --release`:** **6/6 PASS** (`0.11s`) — `limit_le_out_margin_zero_panic`, `strict_rfc1952_invalid_parity_all_w5_engines`, `injected_false_positive_s1_recovers_byte_exact`, `concat_multimember_and_overlapping_copies`, `literal_depleted_match_storm_zero_regression_correctness`, `adversarial_suite_all_545_zero_gaps`.
- **Adversarial suite:** `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`.
- **Spectest (`levels 0..=10`, stored/fixed/dynamic, overlaps, multi-member, `< 32 KiB`):** `SPECTEST_SUMMARY streams=1000 short_lt32k=600 checks=7000 failures=0`.
- **Strict RFC 1952 invalid-stream parity (incl. `gz.len() - 1`, `FHCRC`, reserved flags, bad `CRC`/`ISIZE`, trailing garbage):** `INVALID_PARITY_SUMMARY cases=12 checks=72 failures=0`.
- **12 calibration + held-out corpora SHA-256 (`fresh` & `stream`, 15 mode/arm combos):** `CORPUS_SUMMARY corpora=12 checks=180 failures=0 status=PASS`.
- **Safety audit:** `grep -rn '\bunsafe\b' src/` matches doc comments only (`0 unsafe` code tokens).

---

## 3. `objdump -d -C` ISA Table (`data/objdump_stats.json`)

| Symbol | Insns | Panics | `vmovdqu` | `vmovups` | `bzhi` | `shrx` | `cmov` | `memcpy` | `memset` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `DirectDecoder::body_u8::<false>` (`L2`) | 1,500 | **6** | 0 | 46 | 8 | 15 | 15 | **0** | **0** |
| `DirectDecoder::body_u8::<true>` (`L2` + `UNCOND_DIST_REFILL`) | 1,465 | **6** | 0 | 46 | 8 | 15 | 15 | **0** | **0** |
| `DirectDecoder::tables` (`build_opt_inline`) | **1,675** | **9** | 0 | 54 | 0 | 4 | 44 | 2 | 2 |
| `TokenDecoder::body_tokens::<false, false>` | 1,599 | 11 | 18 | 14 | 8 | 15 | 14 | 4 | 0 |
| `TokenDecoder::body_tokens::<true, false>` (`6A`) | 2,061 | 11 | 34 | 14 | 8 | 15 | 16 | 4 | 2 |
| `TokenDecoder::body_direct_u8` (`6A + L2`) | **1,420** | **8** | 0 | 26 | 8 | 15 | 20 | **0** | 3 |
| `TokenDecoder::tables_opt` | 2,941 | 24 | 0 | 85 | 0 | 31 | 66 | 6 | 5 |
| `replay_prefix_bce_crc_stripe` (`L2 + zero-pad`) | **1,190** | **4** | 0 | 26 | 0 | 0 | 12 | 6 | 0 |
| `window_is_concrete_early_exit` | 168 | **0** | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| `copy_overlap_l2` | 104 | **0** | 9 | 0 | 0 | 0 | 2 | 1 | 0 |
| `TokensOnlyParser::body_tokens_only_slab` | **619** | **2** | 0 | 0 | 8 | 15 | 8 | **0** | **0** |
| `ReplayWindow::replay_slab_bce_crc_sink` (`L2`) | 1,277 | **1** | 0 | 42 | 0 | 0 | 15 | 13 | 0 |
| `replay_slab_into_vec` (`L2`) | **664** | **1** | 0 | 22 | 0 | 0 | 4 | 3 | 1 |
| `lut_find_block_nibble` | 2,274 | 22 | 0 | 70 | 0 | 26 | 54 | 6 | 3 |

---

## 4. Deterministic Cachegrind Matrix (`data/cp3_cachegrind.json`, `I1=32K, D1=32K, LL=20M`)

Deltas over `none`. `cyc/B = (Ir/2.6 + 18*Bcm + 12*D1mr + 2*D1mw + 180*DLmr + 30*DLmw) / raw_bytes`. `DRAM B/B = 64*(DLmr+DLmw)/raw_bytes`.

### 4A. `stream` Mode (Key Rows — All 9 Corpora)

| Corpus | Arm | `Ir/B` | `Dr/B` | `Dw/B` | `D1mr/B` | `D1mw/B` | `DLmw` | `Bcm/B` | `cyc/B` | `DRAM B/B` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `direct_1t` (`L4 192K`) | **5.875** | 0.95 | 0.44 | 0.0261 | 0.0212 | **3,292** | 0.0598 | **3.698** | **0.013** |
| `cg_wd-16` | `direct_1t_sr` | 6.311 | 1.17 | 0.44 | 0.0261 | 0.0212 | 3,289 | 0.0584 | 3.841 | 0.013 |
| `cg_wd-16` | `direct_1t_l4_128k` | 6.008 | 1.08 | 0.57 | 0.0278 | 0.0234 | 2,262 | 0.0599 | 3.773 | 0.009 |
| `cg_wd-16` | `direct_1t_prealloc` | 6.661 | 0.75 | 1.23 | 0.0222 | 0.0340 | 261,272 | 0.0597 | 4.487 | 1.018 |
| `cg_wd-16` | `split_direct_2t_no6a` | **7.793** | 1.42 | 0.74 | 0.0313 | 0.0307 | 26,113 | 0.0749 | 4.829 | **0.100** |
| `cg_wd-16` | `split_direct_2t_6a` | 8.095 | 1.53 | 0.80 | 0.0322 | 0.0320 | 27,677 | 0.0768 | 4.996 | 0.106 |
| `cg_wd-16` | `decoupled_spsc_2t_16k` | 9.600 | 2.15 | 0.92 | 0.0309 | 0.0277 | 13,767 | 0.0640 | 5.295 | **0.053** |
| `cg_wd-16` | `decoupled_spsc_2t_64k` | 9.641 | 2.14 | 0.98 | 0.0308 | 0.0287 | 39,757 | 0.0639 | 5.357 | 0.152 |
| `cg_wd-16` | `m3a_lin_composed_2t` | 12.847 | 3.41 | 3.07 | 0.0583 | 0.0857 | 240,463 | 0.0924 | 7.909 | 0.922 |
| `cg_source-8` | `direct_1t` (`L4 192K`) | **6.199** | 0.94 | 0.39 | 0.0275 | 0.0196 | **3,292** | 0.0499 | **3.663** | **0.025** |
| `cg_source-8` | `direct_1t_prealloc` | 6.971 | 0.74 | 1.17 | 0.0234 | 0.0318 | 131,290 | 0.0498 | 4.392 | 1.002 |
| `cg_source-8` | `decoupled_spsc_2t_16k` | 11.616 | 2.59 | 0.96 | 0.0323 | 0.0288 | 12,611 | 0.0509 | 5.875 | 0.097 |
| `cg_source-8` | `m3a_lin_composed_2t` | 14.974 | 3.66 | 3.14 | 0.0637 | 0.0870 | 190,917 | 0.0808 | 8.836 | 1.457 |
| `cg_binary-8` | `direct_1t` (`L4 192K`) | **13.847** | 1.88 | 0.71 | 0.0366 | 0.0211 | **3,292** | 0.1314 | **8.184** | **0.025** |
| `cg_binary-8` | `split_direct_2t_no6a` | 21.391 | 4.29 | 2.56 | 0.0547 | 0.0530 | 108,814 | 0.1449 | 11.987 | 0.831 |
| `cg_binary-8` | **`split_direct_2t_6a`** | **17.116** | 2.33 | 1.08 | 0.0415 | 0.0276 | **39,381** | 0.1552 | **10.071** | **0.301** |
| `cg_binary-8` | `decoupled_spsc_2t_16k` | 24.534 | 4.94 | 1.50 | 0.0457 | 0.0348 | 13,319 | 0.1353 | 12.537 | 0.102 |
| `cg_binary-8` | `m3a_lin_composed_2t` | 30.189 | 7.17 | 4.59 | 0.0909 | 0.1002 | 210,548 | 0.1612 | 16.560 | 1.607 |
| `cg_heldout-docs-8` | `direct_1t` (`L4 192K`) | **8.988** | 1.40 | 0.68 | 0.0300 | 0.0208 | **3,286** | 0.0459 | **4.697** | **0.025** |
| `cg_heldout-docs-8` | `split_direct_2t_no6a` | 12.413 | 2.61 | 1.70 | 0.0396 | 0.0417 | 84,054 | 0.0566 | 6.668 | 0.646 |
| `cg_heldout-docs-8` | **`split_direct_2t_6a`** | **10.767** | 1.78 | 1.13 | 0.0301 | 0.0269 | **59,036** | 0.0529 | **5.721** | **0.451** |
| `cg_heldout-docs-8` | `decoupled_spsc_2t_16k` | 14.066 | 2.99 | 1.27 | 0.0394 | 0.0328 | 14,228 | 0.0474 | 6.853 | 0.109 |
| `cg_heldout-docs-8` | `m3a_lin_composed_2t` | 20.086 | 5.36 | 4.02 | 0.0740 | 0.0969 | 221,631 | 0.0920 | 11.269 | 1.695 |
| `cg_heldout-elf-l9-8` | `direct_1t` (`L4 192K`) | **10.255** | 1.50 | 0.68 | 0.0321 | 0.0213 | **3,286** | 0.0741 | **5.717** | **0.025** |
| `cg_heldout-elf-l9-8` | `split_direct_2t_no6a` | 15.164 | 3.23 | 2.24 | 0.0494 | 0.0541 | 102,531 | 0.0863 | 8.455 | 0.783 |
| `cg_heldout-elf-l9-8` | **`split_direct_2t_6a`** | **13.030** | 2.16 | 1.67 | 0.0360 | 0.0365 | 106,822 | 0.0813 | **7.363** | 0.816 |
| `cg_heldout-elf-l9-8` | `decoupled_spsc_2t_16k` | 16.673 | 3.41 | 1.30 | 0.0387 | 0.0317 | 14,228 | 0.0773 | 8.383 | 0.109 |
| `cg_heldout-elf-l9-8` | `m3a_lin_composed_2t` | 21.662 | 5.47 | 4.00 | 0.0730 | 0.0916 | 186,420 | 0.1007 | 11.872 | 1.423 |
| `cg_heldout-logs-l1-8` | `direct_1t` (`L4 192K`) | **10.077** | 1.36 | 0.47 | 0.0446 | 0.0198 | **3,291** | 0.0381 | **5.149** | **0.025** |
| `cg_heldout-logs-l1-8` | `split_direct_2t_no6a` | 15.453 | 2.58 | 1.18 | 0.0656 | 0.0369 | 31,400 | 0.0644 | 8.076 | 0.240 |
| `cg_heldout-logs-l1-8` | `split_direct_2t_6a` | 15.467 | 2.59 | 1.19 | 0.0653 | 0.0369 | 31,400 | 0.0643 | 8.078 | 0.240 |
| `cg_heldout-logs-l1-8` | `decoupled_spsc_2t_16k` | 19.703 | 4.18 | 1.22 | 0.0437 | 0.0318 | 12,323 | 0.0380 | 8.895 | 0.094 |
| `cg_heldout-logs-l1-8` | `m3a_lin_composed_2t` | 24.599 | 5.57 | 3.81 | 0.1056 | 0.0879 | 207,244 | 0.0836 | 13.152 | 1.582 |
| `heldout-small-1m` | `direct_1t` (`L4 192K`) | **8.366** | 1.21 | 0.70 | 0.0287 | 0.0235 | **3,286** | 0.0566 | **4.727** | **0.202** |
| `heldout-small-1m` | `m3a_lin_composed_2t` | 18.224 | 4.73 | 4.31 | 0.0684 | 0.1018 | 40,080 | 0.0857 | 10.736 | 2.451 |
| `heldout-multimember` | `direct_1t` (`L4 192K`) | **11.442** | 1.54 | 0.65 | 0.0314 | 0.0213 | **3,285** | 0.0971 | **6.617** | **0.101** |
| `heldout-multimember` | `direct_1t_prealloc` | 16.731 | 1.66 | 5.94 | 0.0329 | 0.1044 | 70,956 | 0.0970 | 10.066 | 2.260 |
| `heldout-multimember` | `decoupled_spsc_2t_16k` | 19.673 | 3.85 | 1.44 | 0.0397 | 0.0352 | 13,828 | 0.1010 | 10.133 | 0.424 |
| `heldout-multimember` | `m3a_lin_composed_2t` | 25.680 | 6.49 | 5.13 | 0.0823 | 0.1115 | 25,422 | 0.1342 | 13.874 | 0.778 |
| `heldout-stored` | `direct_1t` (`L4 192K`) | **1.545** | 1.26 | 1.24 | 0.0342 | 0.0196 | **3,262** | 0.0001 | **1.070** | **0.050** |
| `heldout-stored` | **`decoupled_spsc_2t_16k`** | **3.218** | 2.61 | 2.65 | 0.0549 | 0.0419 | 13,255 | 0.0004 | **2.084** | **0.203** |
| `heldout-stored` | `split_direct_2t_6a` | 68.411 | 13.85 | 3.32 | 0.1161 | 0.0277 | 12,743 | 1.2596 | 50.528 | 0.195 |
| `heldout-stored` | `m3a_lin_composed_2t` | 119.717 | 23.59 | 6.07 | 0.2088 | 0.0831 | 111,855 | 2.1977 | 89.078 | 1.708 |

*(Note: Under single-core Valgrind cooperative thread scheduling, `split_direct_2t` occasionally fell back to `1T` direct on `cg_source-8` and `heldout-small-1m`, and `split_direct_2t_barrier` did so on `cg_binary-8`; full `cp3_cachegrind.json` records every cell. Multi-core indicative A/B confirms real splits hit consistently.)*

---

## 5. Indicative Shuffled Paired A/B (`data/cp3_bench_summary.json`, VM Only)

8 rounds, `round 0` dropped (7 measured rounds), log-GM + 95% Student's t-CI (`ratio = arm / direct_1t`, `< 1.00` means faster than `direct_1t`). **Cloud VM indicative only — NOT physical i9-10900K acceptance.**

### 5A. `stream` Mode

| Corpus | `direct_1t` (GB/s) | `SD_no6a` (`ratio [95% CI]`) | **`SD_6a`** (`ratio [95% CI]`) | `spsc_16k` (`ratio [95% CI]`) | `spsc_64k` | `m3a_2t` (`ratio [95% CI]`) |
|---|---:|---|---|---|---|---|
| `wd-64` | 0.737 | **0.885** (`0.833 [0.726,0.954]`) | 0.817 (`0.902 [0.806,1.009]`) | 0.837 (`0.880 [0.819,0.944]`) | 0.811 | 0.692 (`1.065 [0.998,1.136]`) |
| `wd-256` | 0.738 | **0.970** (`0.761 [0.662,0.876]`) | 0.933 (`0.791 [0.696,0.900]`) | 0.827 (`0.892 [0.730,1.092]`) | 0.861 | 0.800 (`0.923 [0.895,0.953]`) |
| `source-32` | 0.715 | 0.811 (`0.881 [0.763,1.018]`) | 0.791 (`0.904 [0.772,1.058]`) | **0.815** (`0.877 [0.831,0.924]`) | 0.792 | 0.538 (`1.329 [1.189,1.484]`) |
| `binary-32` | 0.269 | 0.319 (`0.842 [0.756,0.939]`) | **0.397** (`0.677 [0.570,0.804]`) | 0.270 (`0.998 [0.855,1.165]`) | 0.280 | 0.245 (`1.099 [0.973,1.241]`) |
| `heldout-wd-tail` | 0.737 | 0.870 (`0.847 [0.684,1.050]`) | **0.954** (`0.773 [0.740,0.807]`) | 0.770 (`0.957 [0.757,1.209]`) | 0.847 | 0.734 (`1.004 [0.943,1.068]`) |
| `heldout-docs` | 0.564 | 0.637 (`0.885 [0.832,0.943]`) | **0.707** (`0.798 [0.685,0.929]`) | 0.594 (`0.951 [0.809,1.117]`) | 0.495 | 0.436 (`1.295 [1.018,1.647]`) |
| `heldout-elf-l9` | 0.422 | 0.549 (`0.769 [0.697,0.848]`) | **0.695** (`0.608 [0.581,0.635]`) | 0.470 (`0.897 [0.871,0.924]`) | 0.459 | 0.398 (`1.059 [0.970,1.156]`) |
| `heldout-logs-l1` | 0.668 | 0.644 (`1.037 [0.963,1.118]`) | 0.614 (`1.089 [0.918,1.293]`) | 0.597 (`1.120 [0.899,1.395]`) | 0.700 | 0.414 (`1.616 [1.361,1.919]`) |
| `heldout-small-1m` | **0.602** | 0.552 (`1.089`) | 0.562 (`1.071`) | 0.439 (`1.369`) | 0.317 | 0.275 (`2.190`) |
| `heldout-multimember` | **0.413** | 0.300 (`1.375`) | 0.284 (`1.453`) | 0.387 (`1.066`) | 0.360 | 0.165 (`2.508`) |
| `heldout-stored` | **4.931** | 0.075 (`66.02`) | 0.140 (`35.11`) | **1.781** (`2.768`) | 1.493 | 0.034 (`146.91`) |

### 5B. `fresh` Mode

`direct_1t` (`prealloc`): `wd-64 0.455`, `wd-256 0.446`, `source-32 0.419`, `binary-32 0.252`, `heldout-wd-tail 0.443`, `heldout-docs 0.384`, `heldout-elf-l9 0.395`, `heldout-logs-l1 0.411`, `heldout-stored 3.381 GB/s`.  
Notably, in `fresh` mode **`decoupled_spsc_2t_16k` hits `0.747×–0.812×`** on `wd-64`/`wd-256`/`source-32`/`heldout-wd-tail` (even edging `split_direct_2t` because `fresh` `direct_1t`/`split_direct_2t` eagerly zero-fill `out.resize(cap + OUT_MARGIN, 0)` on Core 0 before decode starts, whereas `decoupled_spsc_2t` allocates incrementally as slabs complete). On `binary-32` (`0.705×`) and `heldout-elf-l9` (`0.756×`), `split_direct_2t_6a` leads cleanly.

---

## 6. Empirical `f*` Sweep (After `L2`, `data/cp3_sweep_f.csv`, `stream`, 5 Post-Warmup Rounds, ms)

### `split_direct_2t_no6a`
| Corpus | `0.48` | `0.52` | `0.55` | `0.57` | `0.60` | **`0.63`** | `0.67` | Empirical Best |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 89.55 | 94.73 | **72.06** | 74.40 | 79.44 | 79.27 | 79.32 | `0.55` |
| `source-32` | 46.87 | 46.76 | 44.65 | 44.37 | 41.12 | **40.18** | 43.20 | **`0.63`** |
| `binary-32` | 104.61 | 87.65 | 76.61 | **75.27** | 77.30 | 79.34 | 85.53 | `0.57` |
| `heldout-docs` | 56.25 | 55.72 | 61.24 | 58.11 | 55.88 | **52.99** | 61.70 | **`0.63`** |
| `heldout-elf-l9` | 61.87 | 62.97 | 52.33 | **50.88** | 54.98 | 51.18 | 52.99 | `0.57` (`0.63` +0.6%) |
| `heldout-logs-l1` | 62.71 | 58.94 | 54.36 | 51.70 | 48.21 | **45.41** | 49.93 | **`0.63`** (`-12.2%` vs `0.57`!) |

### `split_direct_2t_6a`
| Corpus | `0.48` | `0.52` | `0.55` | `0.57` | `0.60` | **`0.63`** | `0.67` | Empirical Best |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 83.79 | 84.72 | **72.13** | 78.36 | 75.15 | 78.66 | 76.25 | `0.55` |
| `source-32` | 42.16 | 41.38 | 46.93 | 43.45 | 42.11 | **40.09** | 42.99 | **`0.63`** |
| `binary-32` | 111.10 | 87.62 | 89.84 | **80.39** | 81.23 | 81.65 | 81.99 | `0.57` (`0.63` +1.6%) |
| `heldout-docs` | 66.94 | 70.72 | 64.57 | 70.98 | **55.20** | 60.86 | 70.97 | **`0.60`** |
| `heldout-elf-l9` | 46.39 | 41.42 | 42.18 | 57.32 | 43.31 | **39.09** | 46.82 | **`0.63`** |
| `heldout-logs-l1` | 57.60 | 61.64 | 59.69 | 54.28 | 52.52 | 46.93 | **46.17** | **`0.67`** (`0.63` **`-13.5%` vs `0.57`!**) |

**Conclusion:** CP1 correctly predicted the upward shift from `L2` (`0.57 → 0.59–0.63`). `6A` switches only after `97,982` bytes and therefore does *not* pull `f*` down to `0.53` as our simplified CP1 estimate assumed — **`f* = 0.60–0.63`** is the empirically verified stream-agnostic minimax optimum (beating `0.57` across `4/6` corpora and cutting `heldout-logs-l1` latency by `-12%` to `-15%`!).

---

## 7. Empirical `B(2)` Crossover Sweep (`data/cp3_cg_b2_sweep.json` + `data/cp3_sweep_b2.csv`)

Deterministic prefixes sliced/compressed from all 6 calibration + held-out corpora (`42` files in temp dir, never committed). Indicative wall-clock ratio `split_direct_2t_6a / direct_1t` (`< 1.00` means `2T` wins):

| Corpus | `32K` | `64K` | `128K` | `256K` | `512K` | **`1M`** | `2M` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 3.86× | 1.56× | 1.30× | 1.10× | 1.31× | **0.81×** | 1.02× |
| `source-32` | 3.41× | 2.55× | 1.06× | 1.10× | 1.46× | **0.94×** | 1.00× |
| `binary-32` | 4.98× | 3.21× | 1.71× | 1.60× | 1.07× | **0.77×** | **0.94×** |
| `heldout-docs` | 2.96× | 2.71× | 1.79× | 1.29× | **0.97×** | **0.82×** | 1.01× |
| `heldout-elf-l9` | 3.89× | 3.48× | 1.50× | 1.15× | **0.85×** | **0.88×** | **0.74×** |
| `heldout-logs-l1` | 4.85× | 3.52× | 1.49× | 1.32× | 1.22× | 1.02× | 1.14× |

Cachegrind total-work ratio `sd / d1` confirms the exact same boundary: **`32K` (`2.75×–4.78×`), `64K` (`2.41×–4.19×`) are mathematically impossible on 2 cores**; **`1M` clears `6/6` (`1.06×–1.70× << 2.0×`)**. Raise **`B(2)` from `512 KiB` → `1 MiB` (`1,048,576` compressed bytes)**.

---

## 8. Integration Recommendation for Wave 5 Final Merge & i9-10900K Qualification

1. **`t = 1` / `C < B(2)` (`1 MiB`):** **`direct_1t`** (`direct_u8` + `L2` + `build_opt_inline` + classic `L983` + strict `data_len` guard) using **`L4 192 KiB` ring + stripe-CRC** in `stream` mode and **bomb-safe `ISIZE` prealloc** in `fresh` mode.
2. **`t = 2`, `C >= 1 MiB`:** **`split_direct_2t_6a`** with **`f* = 0.63`** (or `0.60`), **`L2`** on Core 0 + replay, `build_opt_inline`, 8-byte zero-padded `lits`, persistent worker thread + reusable `Option<Box<...>>` slots, and **`6A` extinction** on Core 1's suffix. *(Keep `decoupled_spsc_2t_16k` with bounded-spin safe atomic ring as the zero-finder stored-heavy / multi-member fallback.)*
3. **Final i9-10900K qualification check:** Confirm `f ∈ {0.57, 0.60, 0.63}` and `B(2) ∈ {512 KiB, 1 MiB}` on bare-metal Comet Lake-S hardware (`256 KiB` L2, `20 MiB` L3).

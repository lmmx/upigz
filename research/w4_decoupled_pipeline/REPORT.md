# Wave 4 Final Report — Non-Speculative Decoupled 2T Functional Pipeline

**Branch:** `research/w4-decoupled-pipeline`  
**Base commit:** `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`  
**Target:** `x86-64-v3` (Intel i9-10900K, Comet Lake-S, 256 KiB L2/core, 20 MiB inclusive L3)  
**Safety:** `#![forbid(unsafe_code)]` (`0 unsafe`), `0` warnings in `upigz_w4_decoupled_pipeline`  
**Checkpoints:**
- CP1 (Price-first audit): `d23f5674e7fffced80ad6cfb1fbf2bfc12da06a9`
- CP2 (Safe 2T pipeline + controls + full verification): `4b9e1e7ba362909aec604f7a994499c70dddd4cc`
- CP3 (This report, full Cachegrind matrix, paired A/B, reconciliation)

---

## 1. Executive Verdict & Key Findings

1. **Frozen 2T Price Bar Verdict (CP1, strict all-3 central model):** **`CONDITIONAL GO` (16K-cmd / 128 KiB L2-resident slab).**
   - Beats the frozen bar decisively on `cg_wd-16` (`0.663×` vs `1T direct_u8_crc`, `-32.4%` vs `1 MiB 2T m3a_lin_composed`, `DRAM_2x = 1.614 B/B`) and `cg_source-8` (`0.696×` vs `1T direct_u8_crc`, `-35.4%` vs `1 MiB 2T m3a_lin_composed`, `DRAM_2x = 1.766 B/B`).
   - Passes all 3 calibration slices in the pessimistic Comet Lake-S sensitivity band (`cg_binary-8 = 0.770×`).
   - Misses the central bar on `cg_binary-8` by `+0.007×` (`0.787×` vs `<= 0.780×`) because `binary-32` has `0.411` Huffman symbols/B (`T_parse = 6.87` vs `T_replay = 4.99 cyc/B`, 38% producer-heavy imbalance) and `tokB/B = 0.6281` pushes round-trip coherence `DRAM_2x` to `2.692 B/B` (`DRAM_1x = 2.064 B/B <= 2.2`).
2. **Real Implementation & Held-Out Discovery (CP2/CP3):**
   - Completely bypassing `lut_finder`, `RingLinear`, `u16` markers, and speculation yields dramatic wins on **stored-heavy and multi-member streams**:
     - `heldout-stored` (`4 MiB`, 66 stored blocks): **`89×` faster** than `2T m3a_lin_composed` (`1.964` vs `0.022 GB/s` stream; `0.978` vs `0.016 GB/s` fresh).
     - `heldout-multimember` (10 members): **`3.25×` faster** stream (`0.260` vs `0.080 GB/s`).
     - `heldout-docs` (161 stored blocks): **`+15%–30%` faster** stream (`0.300` / `d64k=0.340` vs `0.261 GB/s`), **`+33%` faster** fresh (95% CI `[0.586, 0.968]`).
     - `heldout-logs-l1` (`gzip -1`): **`+13%–26%` faster** stream (`0.289` / `d64k=0.323` vs `0.256 GB/s`).
   - **`2T CRC-Offload` control is decisively refuted:** only `2.3%–5.0%` faster in the analytical model (`0.950×–0.977×`) and **net-slower** (`0.272` vs `0.297 GB/s` on `wd-64`; `0.076` vs `0.082 GB/s` on `binary-32`) in live cloud VM execution due to 1.0 B/B raw-slab copy + synchronization exceeding CRC-32 cost (`0.30 Ir/B`).
3. **Critical Engineering Lesson (CP1 vs CP3 Reconciliation):**
   - Our CP1 model charged `180 cyc/slab` for synchronization and therefore ranked `16k` slabs (`128 KiB/slot`) strictly ahead of `64k` slabs (`512 KiB/slot`).
   - On live Linux execution with safe `Mutex + Condvar`, **`64k` slabs consistently beat `16k` slabs** (`wd-64`: `0.600` vs `0.478 GB/s`, `binary-32`: `0.143` vs `0.123 GB/s`, `heldout-docs`: `0.340` vs `0.300 GB/s`, `heldout-logs-l1`: `0.323` vs `0.289 GB/s`) even though `64k` generates `2.4×–2.7×` more `DLmw/B` (`0.0019–0.0043` vs `0.0008–0.0016`). **Why:** `Mutex + Condvar` futex wakeups cost microseconds (`~5,000–12,000 cyc/slab`), not `180 cyc/slab`. A production `2T` decoupled decoder on i9-10900K should pair `16k` L2-resident slabs with a **bounded-spin atomic SPSC ring** (spin briefly with `spin_loop()` before parking) to capture both low `DLmw/B` and near-zero wakeup latency.
4. **Recommendation:** Do **not** replace data-parallel `m3a_lin_composed` at `>= 4T` or on high-`tokB/B` non-stored streams (`binary-32`). At **`2T`**, adopt the **non-speculative decoupled pipeline** with a bounded-spin ring (or `64k` slabs under `Condvar`) for **low-`tokB/B` (`<= 0.45`), stored-block-heavy, multi-member, and `gzip -1` streams**, where it eliminates speculation/finder failure modes and beats `2T m3a_lin_composed` by `13%–8,900%`.

---

## 2. Two Methodological Findings Identified During Profiling

1. **`baseline_profiles/ca4c8a7_cachegrind.json` chunk-size mismatch:**
   - `cg_wd-16` used `chunk_bytes = 1,048,576` (`12.72 Ir/B`, `0.0923 Bcm/B`), whereas `cg_source-8` used `65,536` (`27.10 Ir/B`, `0.3094 Bcm/B`) and `cg_binary-8` used `262,144` (`34.58 Ir/B`, `0.2459 Bcm/B`).
   - Re-running `baseline-ref` at matched `chunk_bytes = 1,048,576` gave the true apples-to-apples `m3a_lin_composed` baselines: `cg_source-8 = 14.91 Ir/B, 0.0807 Bcm/B` and `cg_binary-8 = 29.96 Ir/B, 0.1611 Bcm/B`. All comparisons in this report use the matched `1 MiB` baseline.
2. **Valgrind Cachegrind `BHT` aliasing artifact in CP2/CP3 `ReplayWindow`:**
   - After extracting `copy_match_bce` and adding `DO_SINK` in CP2, `consumer_16k` instruction counts stayed flat/improved (`cg_binary-8`: `11.04 → 10.60 Ir/B`), yet simulated `Bcm/B` jumped from `0.0225` (CP1) to `0.1254` (CP3).
   - `cg_annotate` + `objdump -d -l` pinpointed two branches sharing identical low 7 PC bits (`0x5e`):
     - `0xdab5e`: `split_at_mut_checked` bounds guard (`jb`, **0.0% taken**), charged **202,230 mispredicts** (`22.5%`).
     - `0xdabde`: `if len > 32` (`jb`, **99.0% taken** — `len <= 32`), charged **671,146 mispredicts** (`87.9%`).
   - A `1.0%`-taken branch cannot genuinely mispredict `87.9%` of the time; this is a classic Valgrind Cachegrind untagged branch-predictor aliasing artifact. Both raw CP3 `Bcm` and de-aliased CP1 `replay_16k` `Bcm` are reported below for complete transparency.

---

## 3. Verification Gate Summary (`data/verify.txt`)

- **`cargo test --release`:** **`5/5 PASS`** (`limit_le_322_zero_panic`, `invalid_incomplete_and_oversubscribed_huffman`, `strict_rfc1952_invalid_stream_parity`, `multimember_and_stored_and_overlaps`, `adversarial_suite_545_zero_gaps`).
- **Adversarial suite:** **`545/545 PASS`, `0 fail`, `0 panic`, `0 known_gap`**.
- **`spectest 1000`:** **`streams=1000 short_lt32k=600 multi_member=100 checks=5000 failures=0`**.
- **Calibration + held-out exactness (all 12 corpora × 8 checks = `96` checks, SHA-256 vs `MANIFEST.json`):** **`STATUS=PASS`**, covering `wd-64`, `wd-256`, `source-small`, `source-32`, `binary-32`, `heldout-wd-tail`, `heldout-docs` (`161` stored blocks), `heldout-elf-l9`, `heldout-logs-l1`, `heldout-small-1m`, `heldout-multimember` (`10` members), and `heldout-stored` (`66` stored blocks, `4 MiB`).
- **Bug caught and fixed during CP2 verification:**
  1. `saturating_sub(8)` underflow when `lits_len < 8` in `ReplayWindow` and `replay_slab_into_vec` (replaced `lp <= lits_len.saturating_sub(8)` with `lp + 8 <= lits_len`).
  2. Subtable literal write overwriting `ls[0]` after 1–2 fast literals inside `body_tokens_only_slab` (fixed with explicit `li` offset inside the 4-byte `ls` window).

---

## 4. `objdump` Instruction Stream Audit

| Function | `insns` | `panics` | `vmovdqu` | `bzhi` | `shrx` | `cmov` | `jcc` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `TokensOnlyParser::tables` | 2,582 | 35 | 0 | 0 | 31 | 66 | 347 |
| `lut_finder::lut_find_block_nibble` | 1,976 | 27 | 0 | 0 | 26 | 54 | 248 |
| `m3a::TokenDecoder::body_tokens_fused_lin_bce` | 1,520 | 43 | 18 | 8 | 15 | 14 | 161 |
| `m3a::tokens::replay_u8_fast_bce_direct_crc_stripe` | 1,310 | 32 | 32 | 0 | 0 | 18 | 151 |
| `ReplayWindow::replay_slab_bce_crc_sink::<CountingSink>` | 1,193 | 39 | 30 | 0 | 0 | 16 | 132 |
| `ReplayWindow::replay_slab_bce_crc` | 1,165 | 39 | 30 | 0 | 0 | 16 | 132 |
| `fast_bce::Decoder::body::<u8>` | 1,040 | 23 | 20 | 8 | 15 | 16 | 105 |
| `TokensOnlyParser::body_tokens_only_vec` | 658 | 6 | 0 | 8 | 15 | 4 | 54 |
| **`TokensOnlyParser::body_tokens_only_slab` (CP2 BCE)** | **599** | **3** | **0** | **8** | **15** | **8** | **57** |

Merging the 4-byte `ls` / 4-word `cs` `get_mut` headroom check cut panic sites in `body_tokens_only_slab` from `12 → 3` and shrank the hot kernel to **599 instructions** (`-42.4%` vs `fast_bce::Decoder::body::<u8>`, `-60.6%` vs `body_tokens_fused_lin_bce`).

---

## 5. Deterministic Cachegrind Delta Matrix (`data/cp3_cachegrind.json`, delta over `none`)

All runs at `chunk_bytes = 1,048,576` (`1 MiB`), `stream` mode.

### 5A. Calibration Slices (`cg_wd-16`, `cg_source-8`, `cg_binary-8`)

| Slice | Arm | `Ir/B` | `Dr/B` | `Dw/B` | `D1mr/B` | `DLmw/B` | `Bcm/B` |
|---|---|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `direct_u8_1t` (`dec.run` + Vec) | 8.04 | 0.92 | 2.48 | 0.0245 | 0.0336 | 0.0577 |
| `cg_wd-16` | `barrier_1t` | 9.59 | 2.15 | 1.01 | 0.0312 | **0.0002** | 0.0835* |
| `cg_wd-16` | **`decoupled_2t` (`16k`)** | **9.62** | 2.15 | **1.04** | 0.0312 | **0.0008** | 0.0836* |
| `cg_wd-16` | `decoupled_2t_64k` (`64k`) | 9.66 | 2.15 | 1.08 | 0.0309 | 0.0019 | 0.0836* |
| `cg_wd-16` | `crc_offload_2t` | 9.07 | 1.93 | 3.49 | 0.0404 | 0.0338 | 0.0578 |
| `cg_wd-16` | `m3a_lin_composed_2t` | 12.84 | 3.41 | 3.07 | 0.0579 | 0.0212 | 0.0922 |
| `cg_wd-16` | `m1_lin_composed_2t` | 16.82 | 3.17 | 3.30 | 0.0605 | 0.0173 | 0.1234 |
| `cg_wd-16` | `m0_branchless_composed_2t` | 17.24 | 2.01 | 5.74 | 0.0699 | 0.0700 | 0.0865 |
| `cg_wd-16` | **`[T0] producer_16k`** | **5.28** | **0.71** | **0.17** | **0.0023** | **0.0001** | **0.0417** |
| `cg_wd-16` | **`[T1] consumer_16k`** | **4.16** | **1.24** | **0.80** | 0.0284 | **0.0001** | 0.0416* (`0.0220` CP1) |
| `cg_source-8` | `direct_u8_1t` (`dec.run` + Vec) | 8.87 | 1.08 | 2.57 | 0.0258 | 0.0336 | 0.0503 |
| `cg_source-8` | `barrier_1t` | 11.74 | 2.60 | 1.12 | 0.0329 | **0.0004** | 0.0932* |
| `cg_source-8` | **`decoupled_2t` (`16k`)** | **11.80** | 2.60 | **1.17** | 0.0324 | **0.0015** | 0.0933* |
| `cg_source-8` | `decoupled_2t_64k` (`64k`) | 11.87 | 2.60 | 1.25 | 0.0322 | 0.0034 | 0.0932* |
| `cg_source-8` | `crc_offload_2t` | 9.91 | 2.08 | 3.60 | 0.0417 | 0.0358 | 0.0505 |
| `cg_source-8` | `m3a_lin_composed_2t` | 15.09 | 3.77 | 3.26 | 0.0654 | 0.0249 | 0.0808 |
| `cg_source-8` | `m1_lin_composed_2t` | 18.44 | 3.44 | 3.60 | 0.0672 | 0.0188 | 0.1072 |
| `cg_source-8` | `m0_branchless_composed_2t` | 18.30 | 2.17 | 5.61 | 0.0677 | 0.0658 | 0.0731 |
| `cg_source-8` | **`[T0] producer_16k`** | **5.64** | **0.70** | **0.11** | **0.0025** | **0.0003** | **0.0345** |
| `cg_source-8` | **`[T1] consumer_16k`** | **5.85** | **1.58** | **0.95** | 0.0294 | **0.0002** | 0.0583* (`0.0167` CP1) |
| `cg_binary-8` | `direct_u8_1t` (`dec.run` + Vec) | 17.24 | 2.33 | 3.26 | 0.0370 | 0.0356 | 0.1310 |
| `cg_binary-8` | `barrier_1t` | 24.96 | 4.93 | 1.86 | 0.0467 | **0.0004** | 0.2396* |
| `cg_binary-8` | **`decoupled_2t` (`16k`)** | **25.02** | 4.93 | **1.91** | 0.0465 | **0.0015** | 0.2397* |
| `cg_binary-8` | `decoupled_2t_64k` (`64k`) | 25.09 | 4.93 | 1.99 | 0.0455 | 0.0036 | 0.2395* |
| `cg_binary-8` | `crc_offload_2t` | 18.28 | 3.34 | 4.28 | 0.0529 | 0.0361 | 0.1311 |
| `cg_binary-8` | `m3a_lin_composed_2t` | 30.20 | 7.18 | 4.61 | 0.0907 | 0.0254 | 0.1610 |
| `cg_binary-8` | `m1_lin_composed_2t` | 36.07 | 6.25 | 5.07 | 0.0931 | 0.0197 | 0.2581 |
| `cg_binary-8` | `m0_branchless_composed_2t` | 24.66 | 3.06 | 6.42 | 0.0949 | 0.0720 | 0.1385 |
| `cg_binary-8` | **`[T0] producer_16k`** | **13.84** | **1.78** | **0.37** | **0.0067** | **0.0003** | **0.1137** |
| `cg_binary-8` | **`[T1] consumer_16k`** | **10.60** | **2.52** | **1.38** | 0.0382 | **0.0002** | 0.1254* (`0.0225` CP1) |

*\*Includes Cachegrind `0xdab5e`/`0xdabde` BHT aliasing artifact (Section 2.2). Note also that `direct_u8_1t` in `cp3_cachegrind` uses `dec.run::<u8>` with a growing `Vec<u8>` (`DLmw/B = 0.0336–0.0356`) rather than CP1's single-alloc `direct_u8_crc` (`6.00 / 6.79 / 15.14 Ir/B`, `DLmw/B = 0.0156`).*

### 5B. Held-Out Slices (`cg_heldout-docs-8`, `cg_heldout-elf-l9-8`, `cg_heldout-logs-l1-8`)

| Slice | Arm | `Ir/B` | `Dr/B` | `Dw/B` | `D1mr/B` | `DLmw/B` | `Bcm/B` |
|---|---|---:|---:|---:|---:|---:|---:|
| `cg_heldout-docs-8` | `decoupled_2t` (`16k`) | **14.20** | 3.00 | **1.42** | **0.0394** | **0.0016** | 0.0782* |
| `cg_heldout-docs-8` | `m3a_lin_composed_2t` | 20.37 | 5.45 | 4.08 | 0.0718 | 0.0286 | 0.0920 |
| `cg_heldout-docs-8` | `[T0] producer_16k` / `[T1] consumer_16k` | `9.21 / 4.68` | `1.28 / 1.40` | `0.34 / 0.92` | `0.0055 / 0.0321` | `0.0003 / 0.0000` | `0.0337 / 0.0435*` |
| `cg_heldout-elf-l9-8` | `decoupled_2t` (`16k`) | **16.75** | 3.39 | **1.48** | **0.0391** | **0.0016** | 0.1252* |
| `cg_heldout-elf-l9-8` | `m3a_lin_composed_2t` | 21.62 | 5.42 | 3.95 | 0.0717 | 0.0226 | 0.1005 |
| `cg_heldout-elf-l9-8` | `[T0] producer_16k` / `[T1] consumer_16k` | `9.82 / 6.57` | `1.30 / 1.72` | `0.33 / 1.03` | `0.0049 / 0.0333` | `0.0003 / 0.0002` | `0.0591 / 0.0658*` |
| `cg_heldout-logs-l1-8` | `decoupled_2t` (`16k`) | **20.20** | 4.19 | **1.62** | **0.0447** | **0.0015** | 0.1308* |
| `cg_heldout-logs-l1-8` | `m3a_lin_composed_2t` | 24.62 | 5.58 | 3.83 | 0.1053 | 0.0251 | 0.0836 |
| `cg_heldout-logs-l1-8` | `[T0] producer_16k` / `[T1] consumer_16k` | `9.74 / 9.91` | `1.19 / 2.40` | `0.15 / 1.32` | `0.0040 / 0.0390` | `0.0003 / 0.0002` | `0.0331 / 0.0974*` |

Across all 6 slices (calibration + held-out), `decoupled_2t` reduces **total `Ir/B` by `-17% to -30%`**, **`D1mr/B` by `-45% to -58%`**, and **`DLmw/B` by `14×–26×`** relative to `m3a_lin_composed_2t`.

---

## 6. Indicative Cloud VM Paired Shuffled A/B (`data/cp3_bench_ab.csv`, Round 0 Dropped, 10 Rounds)

**Cloud VM indicative only — NOT physical i9-10900K acceptance.** Log-scale GM throughput (GB/s), paired time ratios `< 1.00` favor `decoupled_2t` (`16k`).

### 6A. `stream` Mode (8 Arms, Bounded Memory)

| Corpus | `tokB/B` | `dir1T` | `crc2T` | `bar1T` | **`dec16k`** | **`dec64k`** | `m3a2T` | `m1_2T` | `m0_2T` | `dec/bar [95% CI]` | `dec/m3a [95% CI]` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `wd-64` | 0.231 | 0.297 | 0.272 | 0.455 | 0.478 | **0.600** | 0.531 | 0.358 | 0.290 | `0.951 [0.811, 1.116]` | `1.109 [0.898, 1.369]` |
| `wd-256` | — | 0.228 | 0.216 | 0.407 | 0.438 | **0.457** | 0.448 | 0.311 | 0.272 | `0.928 [0.799, 1.078]` | `1.022 [0.904, 1.157]` |
| `source-32` | 0.291 | 0.297 | 0.274 | **0.451** | 0.431 | 0.445 | 0.401 | 0.320 | 0.329 | `1.046 [0.931, 1.174]` | `0.930 [0.796, 1.086]` |
| `binary-32` | 0.628 | 0.082 | 0.076 | 0.093 | 0.123 | **0.143** | 0.140 | 0.098 | 0.134 | **`0.755 [0.695, 0.821]`** | `1.130 [1.053, 1.214]` |
| `heldout-wd-tail` | 0.228 | 0.282 | 0.281 | 0.452 | **0.514** | 0.506 | 0.494 | 0.328 | 0.333 | **`0.880 [0.778, 0.996]`** | `0.961 [0.870, 1.062]` |
| `heldout-docs` | 0.407 | 0.170 | 0.179 | 0.312 | 0.300 | **0.340** | 0.261 | 0.172 | 0.203 | `1.040 [0.795, 1.359]` | `0.868 [0.711, 1.059]` |
| `heldout-elf-l9` | 0.483 | 0.188 | 0.194 | 0.226 | 0.246 | 0.261 | **0.265** | 0.176 | 0.244 | `0.918 [0.748, 1.127]` | `1.076 [0.896, 1.292]` |
| `heldout-logs-l1` | 0.430 | 0.180 | 0.192 | 0.222 | 0.290 | **0.323** | 0.256 | 0.212 | 0.210 | **`0.768 [0.645, 0.915]`** | `0.883 [0.776, 1.006]` |
| `heldout-small-1m` | 0.346 | **0.478** | 0.409 | 0.443 | 0.324 | 0.366 | 0.321 | 0.259 | 0.305 | `1.366 [1.013, 1.843]` | `0.989 [0.709, 1.379]` |
| `heldout-multimember` | — | **0.320** | 0.287 | 0.289 | 0.260 | 0.250 | 0.080 | 0.148 | 0.176 | `1.111 [0.939, 1.315]` | **`0.308 [0.236, 0.401]`** |
| `heldout-stored` | 0.000 | 1.012 | 0.677 | **4.577** | 1.964 | 1.629 | 0.022 | 0.021 | 0.021 | `2.331 [1.528, 3.557]` | **`0.011 [0.008, 0.016]`** |

### 6B. `fresh` Mode (6 Arms, Whole-Member Output)

| Corpus | `dir1T` | `bar1T` | **`dec16k`** | `m3a2T` | `m1_2T` | `m0_2T` | `dec/dir [95% CI]` | `dec/m3a [95% CI]` |
|---|---:|---:|---:|---:|---:|---:|---|---|
| `wd-64` | 0.237 | 0.362 | **0.450** | 0.421 | 0.321 | 0.212 | **`0.526 [0.467, 0.592]`** | `0.936 [0.754, 1.161]` |
| `wd-256` | 0.196 | 0.318 | 0.400 | **0.416** | 0.281 | 0.179 | **`0.490 [0.427, 0.562]`** | `1.040 [0.948, 1.142]` |
| `source-32` | 0.144 | 0.206 | **0.247** | 0.230 | 0.168 | 0.148 | **`0.584 [0.490, 0.697]`** | `0.933 [0.822, 1.060]` |
| `binary-32` | 0.084 | 0.135 | 0.136 | **0.141** | 0.106 | 0.109 | **`0.614 [0.467, 0.807]`** | `1.035 [0.866, 1.236]` |
| `heldout-wd-tail` | 0.224 | 0.349 | 0.402 | **0.408** | 0.296 | 0.235 | **`0.558 [0.514, 0.605]`** | `1.015 [0.911, 1.131]` |
| `heldout-docs` | 0.169 | 0.244 | **0.273** | 0.206 | 0.168 | 0.122 | **`0.619 [0.535, 0.717]`** | **`0.753 [0.586, 0.968]`** |
| `heldout-elf-l9` | 0.233 | **0.297** | 0.293 | 0.283 | 0.223 | 0.240 | **`0.794 [0.756, 0.834]`** | `0.966 [0.857, 1.089]` |
| `heldout-logs-l1` | 0.197 | **0.316** | 0.300 | 0.277 | 0.228 | 0.172 | **`0.654 [0.584, 0.732]`** | `0.921 [0.827, 1.026]` |
| `heldout-small-1m` | **0.507** | 0.473 | 0.430 | 0.359 | 0.261 | 0.339 | `1.180 [1.156, 1.204]` | **`0.835 [0.816, 0.854]`** |
| `heldout-multimember` | **0.335** | 0.302 | 0.268 | 0.229 | 0.157 | 0.202 | `1.249 [1.137, 1.373]` | **`0.852 [0.763, 0.951]`** |
| `heldout-stored` | 0.822 | **3.153** | 0.978 | 0.016 | 0.017 | 0.018 | `0.840 [0.503, 1.403]` | **`0.016 [0.009, 0.029]`** |

*Note on `heldout-small-1m` and `heldout-multimember`: thread-spawn + `Condvar` setup dominates sub-2 MiB files; at `stream` mode, single-thread `barrier_1t` / `direct_u8_1t` avoid spawning overhead cleanly.*

---

## 7. CP1 vs CP3 Reconciliation & Next Steps

| Dimension | CP1 Prediction (`16k` slab) | CP3 Measured | Explanation |
|---|---|---|---|
| Producer `Ir/B` & `Bcm/B` | `5.26 / 5.53 / 13.66 Ir/B`, `0.0413 / 0.0343 / 0.1133 Bcm/B` | `5.28 / 5.64 / 13.84 Ir/B`, `0.0417 / 0.0345 / 0.1137 Bcm/B` | **Exact match (`< 2%`)**. BCE `get_mut` cut panic sites `12 → 3`. |
| Consumer `Ir/B` | `4.30 / 6.06 / 11.04 Ir/B` | `4.16 / 5.85 / 10.60 Ir/B` | Slightly **better (`-3% to -4%`)** than CP1. |
| Consumer `Bcm/B` | `0.0220 / 0.0167 / 0.0225` | `0.0416* / 0.0583* / 0.1254*` | Cachegrind BHT PC-aliasing artifact (`0xdab5e`/`0xdabde`, Section 2.2). |
| `16k` vs `64k` slab | `16k` wins (`128 KiB` fits in 256 KiB L2) | `DLmw/B`: `16k` is **`2.4×–2.7×` lower**, but **`64k` is faster on cloud VM** | CP1 assumed `180 cyc/slab` sync; safe `Mutex+Condvar` triggers µs-scale futex wakeups 4× more often on `16k`. |
| `2T CRC-offload` | Only `-2% to -5%` vs `1T direct_u8_crc` | **Slower** than `1T direct_u8` (`-3% to -8%`) | 1.0 B/B raw copy + Condvar > `0.30 Ir/B` CRC-32 cost. |
| `decoupled_2t` vs `m3a_lin_composed_2t` | Wins cleanly on `wd-64`, `source-32`, `binary-32` (`-18% to -35%`) | Wins strongly on `stored` (`89×`), `multimember` (`3.25×`), `heldout-docs` (`+15–33%`), `heldout-logs-l1` (`+13–26%`); parity on `wd-64`/`wd-256`/`source-32`/`elf-l9`; `16k` slightly trails on `binary-32` (`64k` at parity) | Cloud VM futex overhead + `m3a_lin_composed` false-positive recovery on stored/multi-member streams explain the exact gap. |

**Next step for physical i9-10900K evaluation:** Replace `Mutex<RingInner> + Condvar` with a bounded-spin lock-free atomic SPSC ring (keeping `16k` L2-resident slabs to retain `0.0008–0.0016 DLmw/B` while eliminating futex wakeups), and evaluate stream-agnostic `2T` crossover routing (`<= 0.45 tokB/B` or stored-block presence → decoupled `2T`; `>= 4T` or high-`tokB/B` dynamic-only → `m3a_lin_composed`).

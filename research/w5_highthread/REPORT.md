# Wave 5 Report: High-Thread Composition (`M3a-lin R192K + 6A + L2 + strict pipelined_t`)

**Branch:** `research/w5-highthread-comp`  
**Build target:** `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, `#![forbid(unsafe_code)]` (`0 unsafe` across all modules)  
**Dependency:** read-only on `upigz_integration_candidate` (`ca4c8a7`), `crc32fast = "1"`, `miniz_oxide = "0"`  
**Acceptance notice:** Physical decisions rest on deterministic `objdump`, Valgrind Cachegrind (`I1=32K,8,64`, `D1=32K,8,64`, **`LL=16 MiB,16,64`** closest power-of-2 to i9-10900K's 20 MiB L3), DRAM B/B, and the calibrated i9-10900K analytical cycle model (`ooo = Ir/3.5`, `bcm = 17*Bcm`, `mem = 10*D1mr + 90*(DLmr+DLmw)`). Cloud VM wall-clock shuffled paired A/B (`round 0` dropped, 7 measured rounds, log-GM + 95% Student's t-CI) is **indicative sanity-check only**.

---

## 1. Executive Verdicts

| Mechanism / Configuration | Verdict | Key Deterministic Evidence (`stream 1 MiB`, `LL=16 MiB`) |
|---|---|---|
| **`M3a-lin + L2 + 6A + PAD_LITS + inline build_opt + strict data_len + pipelined_t`** (`L983_FIX=false`, `stream`) | **STRONG KEEP** | **`-18.10%` to `-35.52%` `Ir/B`** vs W3 `m3a_w3_matched` across `6/6` slices; `1.39–2.36 B/B` DRAM; **`17/18`** indicative `stream` A/B cells faster (up to `0.764×`, `1.083 GB/s` `wd-64 t=4`) |
| **`L2` two-tier copy** (`body_direct_u8`, `body_tokens u16`, `replay_prefix`) | **KEEP** | `-2.94%` to `-7.67%` `Ir` alone; `-247` to `-355` insns & `-12` to `-19` panics per kernel; `6→0` `memcpy` in `body_direct_u8`, `4→0` in `body_tokens` |
| **`6A Direct-After-Death`** (`stream` mode) | **KEEP (`stream` only)** | `-15.44%` to `-32.60%` `Ir` alone; `2.1×–12.0×` smaller `tok_bytes`; `DLmr` drops `-28%` to `-41%` on `source`/`binary`/`docs`/`elf-l9` |
| **`6A Direct-After-Death`** (`fresh` mode) | **STOP (gate to `stream`)** | Under i9-class `LL=16 MiB`, `tail_buf` evicts and is re-read into `out`: `DLmr` **`1.54×–1.97×`**, `DLmw` **`1.31×–1.58×`**, DRAM **`3.00–4.64 B/B`**, `cyc/B` **`+2.7%` to `+8.8%` worse** on `5/6` slices; loses `5/6` in indicative `fresh t=4` A/B |
| **`L983_FIX`** (2 unconditional refills in 3-step loop) | **STOP** | Cuts `Bcm` `0.0%–7.5%`, **but adds `+1.06%` to `+5.21%` `Ir`** on `5/6` slices (`+0.21%..+2.69% cyc/B` worse on `4/6`). Keep baseline conditional refill inside 3-step loop |
| **`+direct_c0` inside shared `Condvar`** (`stream` mode) | **CONDITIONAL KEEP** | Eliminates W4 Peer 1's mini-barrier (`0.98–1.19×`). Strictly beats `m3a_l2_6a` on **`6/6`** slices at `1 MiB` (`-0.46%..-1.39% cyc/B`) and `256 KiB` (`-0.40%..-4.14% cyc/B`), `+5` insns, zero extra DRAM; indicative `stream` median `0.988×` (best `0.850 [0.753, 0.960]` `elf-l9 t=4`) |
| **`strict pipelined_t` vs `barrier`** (`m3a_l2_6a`, `t=4`) | **KEEP (`pipelined_t`)** | **`0.737–0.878×`** (`+14%` to `+36%` indicative speedup across `6/6` corpora, all 6 95% t-CIs strictly `< 1.00`) with zero hidden `(t+1)`-th writer thread |

**Preserved W1–W4 STOPs (not revived):** `6B`, `6C`, `2T CRC-offload`, `L1`, `5A`/`5B`-2-step/`5C`, `M2a/M2b/M2c`, `M3a-Ring64k`, `M3c`, `M4`.

---

## 2. Verification Summary (`data/cp2_verify.txt`)

- **`#![forbid(unsafe_code)]`**: enforced on `src/lib.rs` and `src/main.rs` (`0 unsafe`).
- **`cargo test --release --lib`**: **`5/5 passed`** (`0.38s`): `stored_block_extinction_boundaries_32767_32768_32769`, `fp_after_extinction_chaining_exact`, `literal_depleted_matches_and_pad_lits_exact`, `strict_rfc1952_trailer_and_truncation_parity`, `multimember_empty_short_main_exact`.
- **Adversarial suite:** **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**.
- **Strict RFC 1952 invalid-stream parity** (incl. `gz.len() - 1`, `empty`, `FHCRC`, reserved flags, bad `CRC`/`ISIZE`, spoofed `ISIZE = 4 GiB`, trailing garbage, `hlit > 286`, `hdist > 30`, stored length mismatch, truncated stored block into `IN_PAD`): **`INVALID_PARITY_SUMMARY cases=21 checks=315 failures=0`**.
- **`spectest 1000`** (levels `0..=10`, stored/fixed/dynamic, overlaps, `< 32 KiB`, multi-member, across all 5 composed arms × `fresh`/`stream` × `pipe`/`bar`): **`SPECTEST_SUMMARY streams=1000 short_lt32k=749 checks=10000 failures=0`**.
- **All 12 calibration + held-out corpora** (`MANIFEST.json`, exact SHA-256 + CRC-32 + ISIZE mod 2^32, `1T/2T/4T`, `fresh` & `stream`, 5 arms): **`CORPORA_SUMMARY corpora=12 checks=360 failures=0`**.

### Real Bugs Caught & Fixed During CP2 Verification
1. **`MAX_LIT_RUN` collision with `LIT_ONLY_TAG` (`tokens.rs`):** Initially set `MAX_LIT_RUN = 0x1FF` (`511`), which collided with `LIT_ONLY_TAG = 511 << 23` on `heldout-docs` matches preceded by exactly 511 literals. Fixed to `MAX_LIT_RUN = 510`.
2. **Speculative false-positive errors in `fresh` & `barrier` (`pipeline.rs`, `controls.rs`):** `lut16_nib` false positives (`heldout-docs`, `heldout-stored`, `spectest`) return `Err` during parallel speculative `run_start`. Deferring `Result<(), Err>` per chunk until the chunk is reached on the active chain discards FP errors cleanly (matching `pipelined_t`).
3. **Zero-capacity `out_buf` leak in `WriteJob` (`pipeline.rs`):** Returning `out_buf` to `free_out_pool` only when `capacity() > 0` leaked `Vec::new()` on `prefix_len == 0` chunks (`empty`/stored/`direct_c0`), deadlocking `pipe_all_done`. Fixed with explicit `has_out_buf: bool` plus `cv.notify_all()` on `drain_commits`/`ctrl_drain` progress.
4. **RFC 1951 §3.2.7 all-zero distance lengths (`tokens.rs`):** Literal-only dynamic blocks (`spectest` `idx=572`) are valid when all distance code lengths are 0; removed overly strict rejection so `build_slow` fills `dist` with `INVALID`.

---

## 3. Compiled `objdump` ISA Audit (`data/objdump_stats.json`)

| Kernel | `insns` | `panics` | `memcpy` | `memset` | `vmov` (`dqu`/`ups`) | `bzhi` | `shrx` | `cmov` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| **`body_direct_u8_L2_on`** | **1,379** | **24** | **0** | 3 | 26 | 8 | 15 | 20 |
| `body_direct_u8_L2_off` | 1,652 | 36 | 6 | 3 | 36 | 8 | 15 | 26 |
| `body_direct_u8_L2_off_w3` | 1,679 | 37 | 6 | 3 | 36 | 8 | 15 | 26 |
| **`body_direct_u8_c0_L2_on`** | **1,384** | **24** | **0** | 3 | 26 | 8 | 15 | 20 |
| **`body_tokens_6A_L2_on`** | **1,979** | **40** | **0** | 1 | 28 | 8 | 15 | 8 |
| `body_tokens_6A_L2_off` | 2,226 | 57 | 4 | 1 | 48 | 8 | 15 | 12 |
| **`body_tokens_no6A_L2_on`** | **1,516** | **41** | **0** | 0 | 10 | 8 | 15 | 6 |
| `body_tokens_w3_base` | 1,820 | 59 | 4 | 0 | 28 | 8 | 15 | 10 |
| **`replay_L2_on_pad`** | **1,219** | **21** | **6** | 0 | 26 | 0 | 0 | 12 |
| `replay_L2_off_pad` | 1,574 | 40 | 12 | 0 | 35 | 0 | 0 | 18 |
| `replay_w3_base` | 1,566 | 38 | 12 | 0 | 35 | 0 | 0 | 18 |
| `tables_opt` | 3,318 | 35 | 6 | 6 | 56 | 0 | 28 | 74 |
| `window_or_scan` | **37** | **0** | **0** | 0 | 2 | 0 | 0 | 0 |
| `resolve_phi_valid` | **81** | **0** | **0** | 0 | 0 | 0 | 0 | 2 |
| `copy_overlap_u8_l2` | 104 | **0** | 1 | 0 | 9 | 0 | 0 | 2 |
| `copy_overlap_u16_l2` | 92 | **0** | 1 | 0 | 3 | 0 | 0 | 2 |

*(Note: LLVM emitted unrolled 32-byte `vmovups %ymm0` + `16-byte vmovups %xmm0` for `L2`'s `[u8; 32]` / `[u8; 16]` copies; `C0_GUARD` adds only **+5 instructions**.)*

---

## 4. Pure Factorial Interaction Analysis (`data/cg_nol983_and_ll_sens.json` & `data/cg_matrix.json`)

### 4A. Confound-Free `L2 × 6A` Factorial (`stream 1024 KiB`, `L983_FIX = false`, `LL = 16 MiB`)

Isolating `L983_FIX = false` eliminates the double-counted hygiene penalty and exposes the **exact** `L2 × 6A` interaction residual $\epsilon = \Delta_{\text{both}} - (\Delta_{L2} + \Delta_{6A})$:

| Slice | `ΔL2` `Ir%` | `Δ6A` `Ir%` | **`actual` `L2+6A` `Ir%`** | **Residual $\epsilon$** | `base` → **`best` `Ir/B`** | `best` `cyc/B` | `L983_FIX` `ΔIr%` (`Bcm%`, `cyc%`) |
|---|---:|---:|---:|---:|---:|---:|---|
| **`cg_wd-16`** | `-4.57%` | `-15.44%` | **`-18.10%`** | **`+1.90%`** | `13.37` → **`10.95`** | **6.91** | `+1.06%` (`-1.4%`, `+0.21%`) |
| **`cg_source-8`** | `-7.05%` | `-28.78%` | **`-32.43%`** | **`+3.40%`** | `15.50` → **`10.47`** | **6.88** | `+5.16%` (`-3.0%`, `+1.78%`) |
| **`cg_binary-8`** | `-5.56%` | `-32.60%` | **`-35.52%`** | **`+2.65%`** | `31.10` → **`20.05`** | **10.95** | `+3.88%` (`-7.5%`, `+0.34%`) |
| **`cg_heldout-docs-8`** | `-2.94%` | `-29.66%` | **`-29.60%`** | **`+3.00%`** | `20.68` → **`14.56`** | **8.68** | `-0.31%` (`-2.3%`, `-0.47%`) |
| **`cg_heldout-elf-l9-8`** | `-3.14%` | `-31.56%` | **`-32.30%`** | **`+2.39%`** | `22.14` → **`14.99`** | **8.14** | `+1.87%` (`-6.1%`, `-0.14%`) |
| **`cg_heldout-logs-l1-8`** | `-7.67%` | `-17.04%` | **`-21.80%`** | **`+2.91%`** | `25.41` → **`19.87`** | **10.95** | `+5.21%` (`-0.0%`, `+2.69%`) |

**Reconciliation with CP1:** CP1 predicted positive (sub-additive) residuals (`+0.5%` to `+3.0%`) because `L2` replaces the same 4-way overlap monster across 100% of bytes regardless of whether tail bytes decode in Pass 2 (`no6A`) or Pass 1 (`6A`). Measured residuals land at **`+1.90%` to `+3.40%`** across all 6 slices!

**Why the bundled 168-cell matrix (`data/cg_matrix.json`, with `L983_FIX = true` in `plus_l2`/`plus_6a`/`l2_6a`) showed negative residuals (`-1.29%..-5.31%`):** Because `L983_FIX = true` executed **two** unconditional refills on every match inside the 3-step loop (instead of baseline's conditional `bc < 39` refill), costing `+1.06%` to `+5.21%` `Ir`. Subtracting `m3a_w3_matched` (`L983_FIX = false`) double-counted that penalty in `dL2 + d6A`, shifting residuals by `≈ -d_L983`. Thus **`L983_FIX` is cleanly STOPPED**.

### 4B. Full 168-Cell Matrix Highlights: `+direct_c0` & `256 KiB` Chunk Sensitivity (`data/cg_matrix.json`, `LL = 16 MiB`)

| Slice | `mode` | `chk` | `dL2%` | `d6A%` | `actual%` | `c0` vs `L26A` `Ir%` | `c0` vs `L26A` **`cyc/B%`** | `DRAM` (`L26A` / `c0`) |
|---|---|---:|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | `stream` | 1024K | `-3.06%` | `-10.98%` | `-17.23%` | `-0.18%` | **`-0.46%`** | `1.44` / `1.43` |
| `cg_wd-16` | `stream` | 256K | `-2.87%` | `+1.24%` | `-5.50%` | `-0.39%` | **`-0.55%`** | `0.79` / `0.78` |
| `cg_source-8` | `stream` | 1024K | `-3.62%` | `-22.22%` | `-28.94%` | `-0.36%` | **`-0.82%`** | `1.78` / `1.76` |
| `cg_source-8` | `stream` | 256K | `-3.12%` | `+0.47%` | `-7.27%` | `-0.79%` | **`-4.14%`** | `1.24` / `1.01` |
| `cg_binary-8` | `stream` | 1024K | `-3.37%` | `-26.54%` | `-33.02%` | `-0.66%` | **`-0.89%`** | `1.61` / `1.58` |
| `cg_binary-8` | `stream` | 256K | `-2.87%` | `-6.81%` | `-13.55%` | `-0.57%` | **`-0.40%`** | `1.26` / `1.25` |
| `cg_heldout-docs-8` | `stream` | 1024K | `-3.17%` | `-25.36%` | `-29.82%` | `-1.14%` | **`-1.07%`** | `2.05` / `2.03` |
| `cg_heldout-docs-8` | `stream` | 256K | `-2.60%` | `-13.41%` | `-18.02%` | `-0.92%` | **`-0.60%`** | `1.40` / `1.41` |
| `cg_heldout-elf-l9-8` | `stream` | 1024K | `-2.10%` | `-26.68%` | `-31.04%` | `-1.10%` | **`-1.39%`** | `1.39` / `1.36` |
| `cg_heldout-elf-l9-8` | `stream` | 256K | `-1.90%` | `-8.44%` | `-13.47%` | `-1.17%` | **`-2.38%`** | `1.48` / `1.36` |
| `cg_heldout-logs-l1-8` | `stream` | 1024K | `-3.23%` | `-9.42%` | `-17.72%` | `-0.30%` | **`-0.66%`** | `2.36` / `2.34` |
| `cg_heldout-logs-l1-8` | `stream` | 256K | `-2.60%` | `+3.40%` | `-4.51%` | `-0.59%` | **`-1.93%`** | `1.22` / `1.08` |

*(Controls `m1_lin_matched` and `m0_branchless_matched` at `stream 1024K`: `m3a_l2_6a` beats `m1_lin_matched` by **`-20%` to `-44%` `Ir/B`** and **`-13%` to `-39%` `cyc/B`** across all 6 slices; beats `m0_branchless_matched` by **`-18%` to `-44%` `cyc/B`** and **`1.4×–4.8×` less DRAM** across all 6 slices.)*

### 4C. Critical `fresh`-Mode `6A` Decision (`LL = 16 MiB` vs `LL = 64 MiB`)

W4 Peer 6 measured `fresh` mode under Valgrind's default **48 MiB LL**, which kept `tail_buf` + `out` LL-resident and hid read-back misses. Re-running at **`LL = 16 MiB`** (closest power-of-2 to i9-10900K's 20 MiB L3) reveals the true hardware cost:

| Slice | `LL` | `no6A` (`DLmr`, `DLmw`, `DRAM`, `cyc/B`) | `6A` (`DLmr`, `DLmw`, `DRAM`, `cyc/B`) | **`6A` vs `no6A` `cyc/B`** |
|---|---:|---|---|---:|
| **`cg_wd-16`** | `64 MiB` | `76,560 / 366,473 / 1.70 B/B / 8.12` | `54,034 / 487,962 / 2.08 B/B / 8.03` | `-1.09%` *(hides eviction!)* |
| **`cg_wd-16`** | **`16 MiB`** | **`97,560 / 562,214 / 2.53 B/B / 9.28`** | `192,653 / 734,227 / 3.55 B/B / 10.10` | **`+8.80%` (WORSE)** |
| **`cg_binary-8`** | `64 MiB` | `105,989 / 270,157 / 2.87 B/B / 15.99` | `56,848 / 411,134 / 3.57 B/B / 14.38` | `-10.09%` |
| **`cg_binary-8`** | **`16 MiB`** | `109,576 / 270,187 / 2.90 B/B / 16.03` | **`168,987 / 412,279 / 4.43 B/B / 15.59`** | `-2.72%` (`+1.53 B/B` DRAM) |
| **`cg_heldout-docs-8`** | `64 MiB` | `92,355 / 269,043 / 2.76 B/B / 11.92` | `120,314 / 422,827 / 4.14 B/B / 12.31` | `+3.32%` |
| **`cg_heldout-docs-8`** | **`16 MiB`** | **`99,004 / 269,072 / 2.81 B/B / 11.99`** | `183,525 / 424,130 / 4.64 B/B / 13.00` | **`+8.48%` (WORSE)** |

Across all 6 slices in `fresh 1024K` at `LL=16 MiB`, `m3a_plus_l2` beats `m3a_l2_6a` on **5/6** slices (`+2.7%` to `+8.8%` `cyc/B` penalty from `6A`, `+1.02` to `+1.83 B/B` DRAM on **6/6** slices). **Decision: Gate `6A` strictly to `stream` mode.**

---

## 5. Indicative Shuffled Paired A/B (`data/bench_ab_summary.json`, VM ONLY)

8 rounds (`round 0` dropped → 7 measured rounds), `1 MiB` chunks, log-GM + 95% Student's t-CI (`df = 6`). **Cloud VM indicative only — NOT physical acceptance evidence.** Ratio `< 1.00` means numerator is faster.

### 5A. `stream` Mode (`GB/s` & Paired Ratios)

| Corpus | `t` | `base` | `+L2` | `+6A` | **`L26A`** | **`+c0`** | `bar` | `m1` | `m0` | `L26A/base [95% CI]` | `c0/L26A [95% CI]` | `pipe/bar [95% CI]` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|---|
| `wd-64` | 1 | 0.342 | 0.371 | 0.328 | **0.372** | 0.368 | 0.357 | 0.281 | 0.251 | `0.918 [0.885,0.953]` | `1.010 [0.965,1.057]` | `0.959 [0.941,0.978]` |
| `wd-64` | 2 | 0.621 | 0.632 | 0.600 | 0.643 | **0.692** | 0.560 | 0.486 | 0.415 | `0.966 [0.838,1.113]` | `0.929 [0.830,1.040]` | `0.871 [0.791,0.959]` |
| `wd-64` | 4 | 0.983 | 1.041 | 0.974 | **1.083** | **1.087** | 0.861 | 0.908 | 0.564 | `0.908 [0.797,1.034]` | `0.996 [0.952,1.043]` | **`0.796 [0.761,0.832]`** |
| `source-32` | 4 | 0.709 | 0.806 | 0.778 | 0.794 | **0.813** | 0.586 | 0.664 | 0.475 | `0.892 [0.782,1.018]` | `0.977 [0.842,1.133]` | **`0.737 [0.625,0.871]`** |
| `binary-32` | 4 | 0.499 | 0.506 | 0.530 | **0.570** | 0.518 | 0.425 | 0.374 | 0.451 | **`0.876 [0.812,0.946]`** | `1.101 [0.999,1.213]` | **`0.746 [0.692,0.805]`** |
| `heldout-docs` | 4 | 0.594 | 0.635 | 0.636 | **0.646** | 0.625 | 0.522 | 0.455 | 0.388 | **`0.919 [0.853,0.990]`** | `1.034 [0.904,1.183]` | **`0.808 [0.737,0.885]`** |
| `heldout-elf-l9` | 2 | 0.361 | 0.374 | 0.439 | 0.472 | **0.489** | 0.418 | 0.291 | 0.324 | **`0.764 [0.738,0.790]`** | `0.965 [0.922,1.011]` | `0.886 [0.839,0.936]` |
| `heldout-elf-l9` | 4 | 0.547 | 0.529 | 0.610 | 0.620 | **0.730** | 0.545 | 0.445 | 0.420 | **`0.881 [0.801,0.970]`** | **`0.850 [0.753,0.960]`** | `0.878 [0.782,0.985]` |
| `heldout-logs-l1` | 4 | 0.632 | **0.638** | 0.562 | 0.606 | 0.617 | 0.494 | 0.560 | 0.413 | `1.044 [0.980,1.111]` | `0.982 [0.906,1.064]` | **`0.816 [0.761,0.876]`** |

### 5B. `fresh` Mode (`t = 4`, `GB/s`)

| Corpus | `base` | **`+L2` (no `6A`)** | `+6A` | `L26A` | `+c0` | `L26A/base [95% CI]` |
|---|---:|---:|---:|---:|---:|---|
| `wd-64` | 0.524 | **0.539** | 0.509 | 0.530 | 0.537 | `0.987 [0.942,1.034]` |
| `source-32` | **0.481** | 0.467 | 0.423 | 0.445 | 0.465 | **`1.081 [1.015,1.152]`** *(regression)* |
| `binary-32` | 0.329 | 0.334 | 0.328 | **0.343** | 0.336 | `0.958 [0.936,0.981]` |
| `heldout-docs` | **0.338** | **0.338** | 0.312 | 0.323 | 0.311 | **`1.049 [1.025,1.074]`** *(regression)* |
| `heldout-elf-l9` | 0.397 | **0.413** | 0.395 | 0.403 | 0.402 | `0.985 [0.901,1.078]` |
| `heldout-logs-l1` | 0.433 | **0.445** | 0.410 | 0.417 | 0.428 | `1.038 [0.978,1.102]` |

*(All 36 `stream` + `fresh` cells preserved in `data/bench_ab.csv` and `data/bench_ab_summary.json`.)*

---

## 6. Final High-Thread Integration Recommendation (For Bare-Metal i9-10900K Qualification)

- **`t >= 4`, `stream` mode (`C >= 2 * chunk_bytes`, `1 MiB` chunks):**
  Enable `M3a-lin (R192K)` + **`L2`** (all 3 sites: `body_direct_u8`, `body_tokens u16`, `replay_prefix`) + **`6A Direct-After-Death`** + **`PAD_LITS`** (8-byte zero pad on `TokenStream.lits`) + **inline `build_opt`** + **strict `data_len` trailer guard** + **strict `t`-thread `pipelined_t`** (`cap = t + 2`, zero hidden writer thread) + **`+direct_c0` inside shared `Condvar`** (conditional keep). Keep **`L983_FIX = false`**.
- **`t >= 4`, `fresh` mode (contiguous `Vec<u8>` output):**
  Same stack, **EXCEPT gate `6A` OFF** (and `direct_c0` OFF unless writing Chunk 0 directly into `out[0..]`) to avoid `tail_buf` L3 eviction and `+1.0–1.8 B/B` DRAM penalty.
- **Note:** Stored-block fast path in `lut16_nib` (separate Wave 5 peer scope) remains essential for level-0 streams (`heldout-stored`).

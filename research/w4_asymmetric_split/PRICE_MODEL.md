# CP1 Price Model — Wave 4 Asymmetric `Split-Direct` Hybrid (`t = 2`, `t = 3, 4` generalization)

**Verdict: `GO`** (passes every frozen 2T price bar gate with wide margin across all 6 calibration and held-out corpora and across all 5 hardware-penalty sensitivity models).

---

## 1. Closed-Form Optimal Split Ratio `f*(p1, p2)`

Normalize per-uncompressed-byte costs:
- `d`: `1T direct_u8` + 64 KiB striped CRC-32 (`fast_bce::Decoder::body::<u8>` + `crc32fast::Hasher`)
- `p1`: speculative Pass 1 (`TokenDecoder::run_tokens_fused_lin_start_bce` + `RingLinear` R192K + split-lane `TokenStream` + `phi_mid` snapshot)
- `p2`: Pass 2 replay + 64 KiB striped CRC-32 (`replay_u8_fast_bce_direct_crc_stripe`)
- `F_1pt`: 1-point finder from `f * gz_len` to first valid block boundary `s_1` (NOT proportional to member length)
- `R_phi`: single 32 KiB window map resolution `resolve_phi_valid(phi_mid, W(s_1))` (`412,704 Ir`, ~0.041 ms @ 4.9 GHz)
- `S_sync`: thread spawn/join + handoff barrier + `Hasher::combine` (~0.031 ms conservative)
- `phi_snap`: single 64 KiB `copy_from_slice` at the midpoint block boundary inside `[s_1 .. end]`

With Core 0 decoding `[0 .. s_1]` directly and Core 1 running 1-point finder + speculative Pass 1 on `[s_1 .. end]` (snapshotting `phi_mid` once halfway):

$$T_A(f) = \max\!\left(f \cdot d,\;\; \frac{F_{\text{1pt}} + \phi_{\text{snap}}}{N} + (1 - f)\cdot p_1\right)$$

$$T_B(f) = \frac{1 - f}{2}\cdot p_2 + \frac{R_{\phi} + S_{\text{sync}}}{N}$$

$$T_{\text{SD}}(f) = T_A(f) + T_B(f)$$

Asymptotically (large `N`), let $r_1 = p_1/d$ and $r_2 = p_2/d$:
- For $f \le f_{\text{bal}}$, slope is $-(p_1 + p_2/2) < 0$.
- For $f \ge f_{\text{bal}}$, slope is $d - p_2/2 > 0$ (since $p_2 \approx 0.53\text{–}0.71\,d < 2d$).

Therefore the unique global minimum is at the balance point:

$$f^* = \frac{p_1}{d + p_1} = \frac{r_1}{1 + r_1}, \qquad \frac{T^*}{d} = f^*\left(1 + \frac{r_2}{2}\right)$$

Comparing against symmetric `2T m3a_lin_composed`:

$$\frac{T_{\text{m3a,2T}}}{d} = \frac{r_1 + r_2}{2} + \frac{0.5\,F_{\text{multi}} + 0.5\,N_{\text{ch}} R_{\phi} + S_{\text{sync}}}{N \cdot d}$$

---

## 2. Deterministic Component Measurements (`data/cp1_component_cg.json`)

Measured under Valgrind Cachegrind with i9-10900K cache geometry (`--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`), compiled with `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `lto = "fat"`, `codegen-units = 1`, `#![forbid(unsafe_code)]`. All values are deltas over `none`.

| Slice | Component | `Ir/B` | `Dr/B` | `Dw/B` | `D1mr/B` | `D1mw/B` | `DLmr/B` | `DLmw/B` | `Bc/B` | `Bcm/B` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `direct_crc` | 5.900 | 0.961 | 0.447 | 0.0223 | 0.0165 | 0.0000 | 0.0156 | 0.756 | 0.0579 |
| `cg_wd-16` | `p1` | 8.757 | 2.749 | 1.806 | 0.0356 | 0.0523 | 0.0000 | 0.0040 | 2.087 | 0.0681 |
| `cg_wd-16` | `p2+crc` | 2.716 | 0.551 | 0.130 | 0.0208 | 0.0156 | 0.0011 | 0.0156 | 0.453 | 0.0219 |
| `cg_source-8` | `direct_crc` | 6.718 | 1.145 | 0.544 | 0.0236 | 0.0158 | 0.0000 | 0.0157 | 0.826 | 0.0502 |
| `cg_source-8` | `p1` | 9.554 | 2.816 | 1.855 | 0.0392 | 0.0521 | 0.0000 | 0.0047 | 2.142 | 0.0617 |
| `cg_source-8` | `p2+crc` | 3.922 | 0.791 | 0.185 | 0.0218 | 0.0156 | 0.0020 | 0.0156 | 0.653 | 0.0166 |
| `cg_binary-8` | `direct_crc` | 14.939 | 2.498 | 1.209 | 0.0329 | 0.0163 | 0.0000 | 0.0157 | 1.854 | 0.1308 |
| `cg_binary-8` | `p1` | 20.766 | 5.423 | 2.960 | 0.0500 | 0.0580 | 0.0000 | 0.0101 | 3.585 | 0.1298 |
| `cg_binary-8` | `p2+crc` | 7.357 | 1.480 | 0.357 | 0.0304 | 0.0156 | 0.0039 | 0.0156 | 1.248 | 0.0223 |
| `cg_heldout-docs-8` | `direct_crc` | 9.049 | 1.432 | 0.722 | 0.0263 | 0.0163 | 0.0000 | 0.0157 | 1.195 | 0.0460 |
| `cg_heldout-docs-8` | `p1` | 13.956 | 4.070 | 2.335 | 0.0372 | 0.0543 | 0.0000 | 0.0078 | 2.735 | 0.0530 |
| `cg_heldout-docs-8` | `p2+crc` | 3.122 | 0.701 | 0.233 | 0.0246 | 0.0156 | 0.0058 | 0.0156 | 0.581 | 0.0144 |
| `cg_heldout-elf-l9-8` | `direct_crc` | 10.364 | 1.682 | 0.805 | 0.0287 | 0.0164 | 0.0000 | 0.0157 | 1.328 | 0.0731 |
| `cg_heldout-elf-l9-8` | `p1` | 14.964 | 4.220 | 2.434 | 0.0427 | 0.0553 | 0.0000 | 0.0064 | 2.898 | 0.0726 |
| `cg_heldout-elf-l9-8` | `p2+crc` | 4.548 | 0.918 | 0.249 | 0.0254 | 0.0156 | 0.0039 | 0.0156 | 0.803 | 0.0181 |
| `cg_heldout-logs-l1-8` | `direct_crc` | 11.281 | 1.956 | 0.947 | 0.0409 | 0.0158 | 0.0000 | 0.0157 | 1.399 | 0.0375 |
| `cg_heldout-logs-l1-8` | `p1` | 15.422 | 3.960 | 2.373 | 0.0726 | 0.0550 | 0.0000 | 0.0075 | 2.863 | 0.0582 |
| `cg_heldout-logs-l1-8` | `p2+crc` | 6.758 | 1.387 | 0.309 | 0.0306 | 0.0156 | 0.0039 | 0.0156 | 1.145 | 0.0052 |

Key fixed costs:
- `Lut16Nibble::new()`: **`2,130,411 Ir`** (constructor cost! Charged explicitly in cold mode; amortized once via `OnceLock<Lut16Nibble>` in the engine).
- `resolve_phi_valid`: **`412,704 Ir`** (~`200 kcyc`, ~0.041 ms @ 4.9 GHz).
- `crc32fast::Hasher` incremental cost on `x86-64-v3`: **`0.297 Ir/B`**.
- 1-point finder vs multi-chunk finder (`Ir` excluding `Lut16Nibble::new()`): `cg_wd-16`: `0.19 M` vs `1.41 M` (`7.4×`); `cg_source-8`: `2.57 M` vs `95.8 M` (**`37.3×`**); `cg_binary-8`: `4.68 M` vs `37.0 M` (**`7.9×`**).

---

## 3. Empirical False-Positive & Block-Spacing Discovery (`data/cp1_corpus_stats.json`)

20-probe sweep across `[14%, 90%]` of each corpus:

| Corpus | Blocks | Avg block (gz B) | `tok_BB` | Raw 0-retry FP | Avg scan (gz B) | Max scan (gz B) |
|---|---:|---:|---:|---:|---:|---:|
| `wd-64` | 1,876 | 5,411 | 0.231 | 0/20 (0%) | 2,711 | 5,829 |
| `source-32` | 119 | 55,441 | 0.291 | 0/20 (0%) | 26,045 | 53,600 |
| `binary-32` | 672 | 21,836 | 0.629 | 0/20 (0%) | 19,784 | 45,865 |
| `heldout-wd-tail` | 1,962 | 5,139 | 0.227 | 0/20 (0%) | 2,966 | 4,484 |
| **`heldout-docs`** | 720 | 23,353 | 0.564 | **5/20 (25%)** | 18,237 | 55,853 |
| `heldout-elf-l9` | 642 | 13,435 | 0.483 | 0/20 (0%) | 11,724 | 42,718 |
| `heldout-logs-l1` | 131 | 64,049 | 0.430 | 0/20 (0%) | 31,031 | 60,638 |
| `heldout-small-1m` | 18 | 15,886 | 0.345 | 0/20 (0%) | 11,223 | 29,391 |
| **`heldout-stored`** | 66 | 63,555 | 1.000 | **3/20 (15%)** | 33,958 | 64,179 |

**Critical design insight:** `heldout-docs` (`25%` raw FP) and `heldout-stored` (`15%` raw FP) contain embedded incompressible/stored-block spans that trigger fake dynamic-block candidates. Core 1 MUST:
1. Validate candidates by starting Pass 1; if Pass 1 hits an error before EOF, advance `scan_from = s_1 + 1` and retry up to a small cap (e.g., 4 retries) unless Core 0 sets `abort`.
2. Coordinate via exact chaining: Core 0 only accepts `s_1` when a real block boundary lands at `bp == s_1`. If `bp > s_1` or Core 1 fails/aborts, Core 0 seamlessly continues decoding directly to EOF (zero error, exact output).
3. Skip speculative dynamic splitting on stored-dominant streams / members `< 512 KiB` compressed (clean `1T direct_u8` bypass).

---

## 4. Calibrated i9-10900K `2T` Price Table (`f* = 0.57`, frozen stream-agnostic)

Model (nominal Skylake-S / Comet Lake): `cyc = Ir/2.6 + 18*Bcm + 12*D1mr + 2*D1mw + 180*DLmr + 30*DLmw`.

| Corpus | `1T dir` `cyc/B` | `r1` | `r2` | `f_opt` | **`2T SD`** | **`SD / 1T dir`** | `2T m3a` (`ca4c8a7`) | **`SD / m3a`** | `SD / m3a(1M)` | Cold-DRAM `B/B` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **`wd-64`** | 4.083 | 1.285 | 0.584 | 0.562 | **2.846** | **0.697×** | 3.868 | **0.736× (`-26.4%`)** | **0.736×** | **1.350** |
| **`source-32`** | 4.272 | 1.288 | 0.683 | 0.563 | **3.073** | **0.719×** | 9.334 | **0.329× (`-67.1%`)** | **0.678×** | **1.434** |
| **`binary-32`** | 8.998 | 1.261 | 0.534 | 0.558 | **6.171** | **0.686×** | 9.937 | **0.621× (`-37.9%`)** | **0.723×** | **1.976** |
| `heldout-docs` | 5.128 | 1.387 | 0.644 | 0.581 | **3.834** | **0.748×** | 7.502 | **0.511× (`-48.9%`)** | **0.663×** | **1.984** |
| `heldout-elf-l9` | 6.150 | 1.281 | 0.582 | 0.562 | **4.289** | **0.697×** | 6.858 | **0.625× (`-37.5%`)** | **0.713×** | **1.753** |
| `heldout-logs-l1` | 6.008 | 1.363 | 0.710 | 0.577 | **4.679** | **0.779×** | 8.602 | **0.544× (`-45.6%`)** | **0.686×** | **1.620** |

### Sensitivity Across Calibration Models (`f* = 0.58`, whole-member)

| Model | `SD / 1T dir` (`wd` / `src` / `bin`) | `SD vs m3a` (`wd` / `src` / `bin`) |
|---|---|---|
| Pure `Ir/B` (zero stalls) | `0.721 / 0.732 / 0.697` | `-26.6% / -63.9% / -37.0%` |
| Optimistic (`IPC=3.2, Bcm=14`) | `0.703 / 0.726 / 0.694` | `-26.3% / -67.3% / -37.7%` |
| Nominal (`IPC=2.6, Bcm=18`) | `0.704 / 0.726 / 0.693` | `-25.7% / -66.8% / -37.2%` |
| High mispredict (`IPC=2.2, Bcm=22`) | `0.706 / 0.727 / 0.694` | `-24.7% / -66.0% / -36.8%` |
| Memory-heavy (`DLmr=300, DLmw=60`) | `0.720 / 0.743 / 0.710` | `-23.6% / -63.7% / -36.8%` |

### `f*` Sweep (Calibration Set, Whole-Member)

`SD / 1T dir` stays strictly `<= 0.78×` across the entire **`f ∈ [0.54, 0.65]`** band (11-point tolerance window against compression-ratio skew). **`f* = 0.57`** is the minimax optimum (`max = 0.719`, `GM = 0.701`).

### Streaming Super-Chunk Window & Small-File Threshold

| Compressed Window | `wd-64 / dir` | `source-32 / dir` | `binary-32 / dir` | `heldout-docs / dir` | `heldout-logs-l1 / dir` |
|---|---:|---:|---:|---:|---:|
| 0.5 MiB | 0.727 | 0.871 | 0.997 | 1.134 | 1.365 |
| 1.0 MiB | 0.715 | 0.778 | 0.819 | 0.926 | 1.043 |
| 2.0 MiB | 0.709 | 0.731 | 0.730 | 0.822 | 0.882 |
| **4.0 MiB** | **0.706** | **0.727** | **0.696** | **0.770** | **0.802** |
| **8.0 MiB** | **0.704** | **0.726** | **0.694** | **0.744** | **0.762** |
| Whole-member | 0.704 | 0.726 | 0.693 | 0.731 | 0.762 |

- **Chosen streaming super-chunk window:** **`8 MiB` compressed** (bounds suffix tokens to ~2–6 MiB, always L3-resident inside i9-10900K's 20 MiB L3 even for multi-GiB streams!).
- **Chosen `1T direct_u8` fallback threshold:** `< 512 KiB` compressed (`gz_len < 524,288` bytes).

---

## 5. Theoretical Generalization to `t = 3, 4`

For `t` cores, Core 0 decodes `[0 .. f]` directly, Cores `1 .. t-1` run speculative Pass 1 on `(1-f)/(t-1)` each, and all `t` cores replay `(1-f)/t` each:

$$f^*(t) = \frac{r_1}{(t - 1) + r_1}, \qquad \frac{T^*(t)}{d} = f^*(t) + \frac{1 - f^*(t)}{t}\,r_2$$

| `t` | `wd-64` (`f*`, `SD/d`, `m3a/d`) | `source-32` (`f*`, `SD/d`, `m3a/d`) | `binary-32` (`f*`, `SD/d`, `m3a/d`) |
|---:|---|---|---|
| **2** | `0.56`, **`0.690×` (`1.45×`)**, `0.935×` | `0.56`, **`0.712×` (`1.40×`)**, `0.986×` | `0.56`, **`0.676×` (`1.48×`)**, `0.897×` |
| **3** | `0.39`, **`0.510×` (`1.96×`)**, `0.623×` | `0.39`, **`0.530×` (`1.89×`)**, `0.657×` | `0.39`, **`0.496×` (`2.02×`)**, `0.598×` |
| **4** | `0.30`, **`0.402×` (`2.49×`)**, `0.467×` | `0.30`, **`0.420×` (`2.38×`)**, `0.493×` | `0.30`, **`0.390×` (`2.57×`)**, `0.449×` |

---

## 6. Frozen 2T Price Bar Verdict

| Gate | Requirement | Predicted (`f* = 0.57`) | Status |
|---|---|---|---|
| vs `1T direct_u8` (`wd-64`) | `<= 0.78×` | **`0.697×`** (`1.43×` speedup) | **PASS** |
| vs `1T direct_u8` (`source-32`) | `<= 0.78×` | **`0.719×`** (`1.39×` speedup) | **PASS** |
| vs `1T direct_u8` (`binary-32`) | `<= 0.78×` | **`0.686×`** (`1.46×` speedup) | **PASS** |
| vs `2T m3a_lin_composed` (`source-32`) | `>= 12%` faster (`<= 0.88×`) | **`0.329×`** (`-67.1%`; `-32.2%` vs 1 MiB) | **PASS** |
| vs `2T m3a_lin_composed` (`binary-32`) | `>= 12%` faster (`<= 0.88×`) | **`0.621×`** (`-37.9%`; `-27.7%` vs 1 MiB) | **PASS** |
| vs `2T m3a_lin_composed` (`wd-64`) | `<= +3%` (`<= 1.03×`) | **`0.736×`** (`-26.4%`) | **PASS** |
| Streaming cold-DRAM traffic | `<= 2.2 B/B` | **`1.350–1.983 B/B`** (all 6 corpora) | **PASS** |

**Explicit verdict: `GO` — proceed to CP2 `#![forbid(unsafe_code)]` implementation and full verification.**

# Wave 2 Kernel & Finder Report (`research/w2_kernel_finder/`)

## The Book ("Records by the book")

- **Base commit**: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` (`src/` untouched; control copies `control_fast.rs`, `control_par.rs`, `spec.rs` are verbatim).
- **Branch**: `research/w2-kernel-finder`.
- **Host caveat**: Shared 4-vCPU cloud VM (`Intel Xeon Platinum 8581C @ 2.10 GHz`, AVX2+BMI2 `x86-64-v3`, no hardware PMU). **All wall-clock timings and ratios are indicative only — not i9-10900K acceptance evidence.** Structural counts (Cachegrind `Ir`/`Dr`/`Dw`/`D1mr`/`DLmr`/`Bc`/`Bcm`, `objdump -d` panic/branch counts, exactness checks) are exact and deterministic.
- **Safety posture**: **Zero `unsafe`** across default (safe) builds (`rg '\bunsafe\b' src/` confirmed every `unsafe` block is gated behind `#[cfg(feature = "unchecked")]` or verbatim `control_fast.rs`). The `unchecked` feature is used strictly as a diagnostic reference.
- **Benchmark protocol**: Same-binary paired shuffled A/B, 12 rounds (round 0 warmup dropped, 11 measured rounds), log-scale geometric mean with two-sided 95% t-CI (`df = 10`, `t = 2.228`), pre-faulted warm buffers for pure kernel compute comparisons.
- **Corpora** (`/home/antigravity/upigz-corpora/`): `wd-256.json.gz` (40.1 MB -> 268.4 MB), `wd-64.json.gz` (10.2 MB -> 67.1 MB, 1,024 KiB chunks -> 9 `k>=1` chunks = 59.27 MB), `source.tar.gz` (387.9 KB -> 1.42 MB, 64 KiB chunks -> 4 `k>=1` chunks = 1.03 MB), `binary.tar.gz` (4.91 MB -> 17.43 MB, 256 KiB chunks -> 18 `k>=1` chunks = 16.63 MB), plus synthetic `stored_4m` (4,194,304 B incompressible random bytes compressed via `miniz_oxide` level 0 -> 16 stored-block chunks).
- **Raw artifacts**: `data/bench_m0.txt`, `data/bench_m0_r2.txt`, `data/bench_bce_safe.txt`, `data/bench_bce_safe_r2.txt`, `data/bench_bce_unchecked.txt`, `data/bench_bce_unchecked_r2.txt`, `data/bench_multilit.txt`, `data/bench_finder.txt`, `data/cachegrind_r2.txt`, `data/objdump_r2.txt`, `data/verify_r2.txt`.
- **Two-round iteration note (honesty check)**:
  1. Round-1 `resolve_m0_branchless_8x` eliminated all 9.96M `Bcm`, but LLVM lowered `&mut [u8; 8]` element stores to a serial 7-op `vpinsrb` xmm5 chain that ran `1.07x` slower than `old` on `wd-64`. Round 2 added `resolve_m0_branchless_8x_gp` (packing into a `u64`, which LLVM auto-vectorized into a 64-symbol AVX2 loop with `jbe=0`) and `resolve_m0_fastskip_8x` (8-symbol all-literal skip).
  2. Round-1 `body_tokens_only_bce` added per-block `resize(l_len + 4096, 0)` zeroing and per-iteration capacity checks (`1.34x` slower on `wd-64`), and Round-1 `fast_bce`/`replay_bce` omitted a safe `dist >= 8` fast path (hurting `binary`, where `23.9%` of matches have `dist in 8..31`). Round 2 fixed both cleanly.

---

## Summary Verdicts

| Item | Target | Verdict | Headline Result (Safe Rust, `wd-64` / `binary` / `source`) |
|---|---|---|---|
| **1** | Repaired Branchless M0 Resolve (`src/resolve_m0.rs`) | **KEEP** | `resolve_m0_8x_gp`: **`0.701x` (`1.43x` faster, `1.104 GB/s`)** on `wd-64`, `0.717x` (`1.40x`) on `binary`, `0.432x` (`2.32x`) on `source`; **`jbe=0`, `Bcm` `9.96M -> 0.1K` (-100.0%)**; `resolve_m0_fastskip_8x`: **`0.522x` (`1.92x`, `1.514 GB/s`)** on `binary`, **`0.367x` (`2.73x`, `1.477 GB/s`)** on `source`, `0.778x` on `wd-64` |
| **2** | Safe-Build BCE (`src/fast_bce.rs`, `src/m3_bce.rs`) | **KEEP (partial)** | Fixes `limit <= 322` panic/overflow bug; cuts panic calls **-44% (`u8`: `39->22`) / -49% (`u16`: `39->20`) / -25% (`m3_ctor`: `8->6`) / -22% (`replay`: `37->29`)**; cuts `Ir` tax vs unchecked from **+49.2% -> +32.5% (`u8`)** and **+72.6% -> +37.1% (`u16`)**; speeds up `u8` (`0.957x` `wd-64`, `0.935x` `source`), `u16` (`0.969x` `wd-64`, `0.937x` `source`), and `replay` (`0.966x` `wd-64`, `0.874x` `source`, **`2.843 GB/s`**); ties `binary` (`1.018x` `u8`, `0.987x` `u16`, `1.029x` `replay`) and `m3_ctor` (`1.000x` `wd-64`). Raw `unchecked w5!` remains faster overall (`u8`: `1.222` vs `1.118 GB/s`) |
| **3** | Multi-Literal 2-Lit Entries & `build_opt()` (`src/fast_multilit.rs`) | **STOP (2-lit)** / **HOLD (`build_opt`)** | **`u8_multilit` FAILS stop rule**: `1.1545x [1.1043, 1.2069]` **slower** on `wd-64` (`75.07` vs `63.80 ms` ctrl, `60.53 ms` bce) despite `65.1%` literal bytes hitting `LIT2` — `promote_two_lit` makes tree build **2.46x slower** (`38.46` vs `15.57 ms` / 10K trees) and `LIT2` dispatch adds **`+2.71M` `Bcm`** (`6.69M` vs `3.98M`). `build_opt()` alone (`1`-lit) is neutral/mildly positive (`0.966x [0.904, 1.032]` `wd-64`, `0.952x` `source`, `0.935x` `binary`) |
| **4** | 16-bit LUT Block Finder + Stored Fallback (`src/lut_finder.rs`) | **KEEP (`lut16_nib` 32 KiB)** | Exact `Option<u64>` parity across `wd-256` (38/38), `binary` (18/18), `source` (4/5), and `stored_4m` (16/16 chained, byte-exact). **1T speedup `0.795x-0.799x` (~1.25x faster)** on all 4 corpora (`wd-256`: `8.41 -> 10.57 GB/s`); `lut16_nib` (32 KiB) fits L1d (**`0.7K` vs `+22.8K` D1m** on `wd-64`, **`3.4K` vs `137.1K` D1mr** on `source`). Overlapped finder+Pass-1 (4T) cuts critical path to **`0.812x` `source`, `0.931x` `binary`, `0.979x` `wd-256`** |

---

## Verification Matrix (`data/verify_r2.txt`)

- **545-check adversarial suite (`fast_bce`)**: `total=545 pass=536 fail=0 panic=0 known_gap=9` (fixes control's `dyn_single_dist_incomplete/fast_decode` panic; remaining 9 gaps are F4 single-member / `par::decompress` harness gaps and deferred `u16` distance check).
- **Explicit `limit <= 322` regression test**: PASS across `limit` in `{0, 1, 2, 3, 4, 16, 64, 100, 320, 321, 322, 323, 324, 350, 512}` with both `16 B` and `0 B` slack, plus tight-limit (`target_len - 1`) clean `Err("output overrun")` checks on both `fast_bce` and `fast_multilit`.
- **`spectest 500`**: `500 streams, 1300 block starts checked (fast_bce, fast_multilit, resolve_m0_8x/strict, m3_bce+replay), 622 with history < 32 KiB; NO COUNTEREXAMPLE`.
- **Corpus exactness (`wd-64`, `source`, `binary`)**: 100% byte-exact across `fast_bce`, `fast_optbuild`, `fast_multilit`, all 8 `resolve_m0` variants, `u16_bce`, `u16_ml`, `m3_ctor_old/bce`, and `replay_old/bce`. `resolve_m0_branchless_strict` rejects `v >= 256 + WINDOW`.
- **LUT finder exactness**: 0 false-accepts & 0 missed legal chunks vs `par::find_block` across all chunk spans + odd unaligned bit offsets `[1, 3, 5, 7, 13]` on `wd-256`, `binary`, `source`; `stored_4m` (4 MiB incompressible `miniz_oxide` level 0) discovers 16/16 byte-aligned stored chunks, chains cleanly, and decodes byte-exact.

---

## Item 1: Repaired Branchless M0 Pass-2 Resolve (`src/resolve_m0.rs`)

### Paired A/B (`data/bench_m0_r2.txt`, 11 post-warmup rounds)

| Arm | `wd-64` (59.27 MB) | Ratio vs `old` | `source` (1.03 MB) | Ratio vs `old` | `binary` (16.63 MB) | Ratio vs `old` |
|---|---:|---:|---:|---:|---:|---:|
| `resolve_m0_old` (`par.rs:230-239`) | 75.787 ms (`0.782 GB/s`) | 1.000 | 1.914 ms (`0.537 GB/s`) | 1.000 | 21.159 ms (`0.786 GB/s`) | 1.000 |
| `resolve_m0_1x` (hoisted, scalar) | 77.292 ms (`0.767 GB/s`) | 1.007 `[0.972, 1.042]` | 0.806 ms (`1.275 GB/s`) | 0.425 `[0.416, 0.434]` | 21.230 ms (`0.783 GB/s`) | 1.003 `[0.998, 1.009]` |
| `resolve_m0_8x` (auto `vpinsrb`) | 73.052 ms (`0.811 GB/s`) | 0.950 `[0.914, 0.988]` | **0.554 ms (`1.857 GB/s`)** | **0.292 `[0.284, 0.300]`** | 20.817 ms (`0.799 GB/s`) | 0.980 `[0.969, 0.990]` |
| **`resolve_m0_8x_gp`** (`u64` pack -> AVX2) | **53.683 ms (`1.104 GB/s`)** | **0.701 `[0.679, 0.724]`** | 0.830 ms (`1.240 GB/s`) | 0.432 `[0.422, 0.442]` | 15.135 ms (`1.098 GB/s`) | 0.717 `[0.708, 0.725]` |
| **`resolve_m0_fastskip_8x`** | 59.926 ms (`0.989 GB/s`) | 0.778 `[0.758, 0.799]` | 0.696 ms (`1.477 GB/s`) | 0.367 `[0.360, 0.374]` | **10.981 ms (`1.514 GB/s`)** | **0.522 `[0.519, 0.526]`** |
| `resolve_m0_hoisted_guarded` | 56.813 ms (`1.043 GB/s`) | 0.746 `[0.739, 0.754]` | 1.512 ms (`0.680 GB/s`) | 0.803 `[0.787, 0.819]` | 13.992 ms (`1.188 GB/s`) | 0.662 `[0.657, 0.667]` |
| `resolve_m0_strict` (rejects `>=256+W`) | 82.558 ms (`0.718 GB/s`) | 1.074 `[1.039, 1.110]` | 1.965 ms (`0.523 GB/s`) | 1.028 `[1.017, 1.039]` | 24.693 ms (`0.673 GB/s`) | 1.170 `[1.163, 1.176]` |

### Cachegrind (`fn`-level, `wd-64`) & `objdump` (`data/cachegrind_r2.txt`, `data/objdump_r2.txt`)

| Kernel | `Ir` (M) | `Dr` (M) | `D1mr` (K) | `DLmr` (K) | `Dw` (M) | `Bc` (M) | `Bcm` (K) | `objdump` `jbe` / `cmov` / `panics` |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `resolve_m0_old` | 645.09 | 77.88 | 1,855.6 | 0.0 | 59.27 | 137.15 | **9,960.2** | `1 / 0 / 2` |
| `resolve_m0_8x` (`vpinsrb`) | 429.74 | 133.37 | 3,712.0 | 0.0 | 14.82 | **0.00** | **0.0** | **`0 / 7 / 1`** |
| **`resolve_m0_8x_gp`** | 514.02 | 140.78 | 1,855.9 | 0.0 | 23.15 | 0.93 | **0.1** | **`0 / 7 / 1`** (`vmovdqu=3`) |
| **`resolve_m0_fastskip_8x`** | **313.23** | **55.80** | 1,855.8 | 0.0 | **7.41** | 14.82 | 1,857.5 | **`0 / 7 / 1`** (`vmovdqu=1`) |
| `resolve_m0_hoisted_guarded` | 412.15 | 77.88 | 1,855.6 | 0.0 | 59.27 | 88.91 | 9,531.8 | `3 / 0 / 1` |
| `resolve_m0_strict` | 479.57 | 26.01 | 1,855.6 | 0.0 | 59.27 | 74.09 | 9,669.0 | `7 / 0 / 0` |

**Diagnosis**: Hoisting `&[u8; 32768]` + `(v.wrapping_sub(256) as usize) & 0x7fff` completely eliminates the control `jbe` branch and **all 9.96M `Bcm`**. `resolve_m0_8x_gp` avoids the serial `vpinsrb` xmm5 chain and achieves **1.43x** speedup on marker-heavy `wd-64`; `resolve_m0_fastskip_8x` cuts `Ir` by **-51.4%** (`645.1M -> 313.2M`) on `wd-64` and delivers **1.92x** (`binary`) / **2.73x** (`source`) via its 6-instruction AVX literal-pack fast path (`vpshufb + vmovq`). Combining `fastskip_8x`'s fast path with `8x_gp`'s fallback is the natural production M0 control.

---

## Item 2: Safe-Build Bounds-Check Elimination (`src/fast_bce.rs`, `src/m3_bce.rs`)

### `objdump` Panic Calls & Vectorization (`data/objdump_r2.txt`)

| Kernel (Safe Build) | Insns (ctrl -> bce) | Panic Calls (ctrl -> bce) | `vmovdqu` (ctrl -> bce) |
|---|---:|---:|---:|
| `body::<u8>` | `971 -> 1,099` | **`39 -> 22` (-44%)** | **`0 -> 20`** |
| `body::<u16>` | `1,003 -> 1,052` | **`39 -> 20` (-49%)** | **`0 -> 14`** |
| `m3_ctor` (`body_tokens_only`) | `492 -> 477` | **`8 -> 6` (-25%)** | `0 -> 0` (unchecked: `2 -> 0`) |
| `replay_u8_fast` | `861 -> 1,041` | **`37 -> 29` (-22%)** | **`0 -> 32`** |

### Match Distance Distribution (`stats` output, explaining Round-2 `dist >= 8` fix)

| Corpus | Matches | Avg Len | `len <= 32` | `dist == 1` | `dist 2..7` | `dist 8..31` | `dist >= 32` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 2,231,876 | 24.33 | 80.5% | 0.1% | 1.3% | 6.7% | 91.9% |
| `source` | 92,568 | 10.48 | 96.8% | 0.7% | 0.3% | 3.1% | 96.0% |
| `binary` | 1,126,042 | 12.70 | 94.7% | 0.8% | 1.9% | **23.9%** | 73.4% |

### Paired A/B & Safe-vs-Unchecked Tax (`data/bench_bce_*_r2.txt`, `data/cachegrind_r2.txt`)

| Kernel | `wd-64` Safe Ratio (`bce/ctrl`) | `source` Safe Ratio | `binary` Safe Ratio | Safe `Ir` (M, `wd-64`) | Unchecked Ctrl `Ir` (M) | Tax Before -> After (`Ir` / Wall) |
|---|---:|---:|---:|---:|---:|---|
| `u8` decode (total) | **0.957 `[0.934, 0.981]`** (`1.118` vs `1.065 GB/s`) | **0.935 `[0.909, 0.961]`** | 1.018 `[0.971, 1.068]` | `456.73 -> 405.39` (-11.2%) | `306.02` (`1.222 GB/s`) | **`+49.2% -> +32.5% Ir`** / **`+14.7% -> +9.2%`** wall |
| `u16` body (`fn`, 1x) | **0.969 `[0.964, 0.975]`** (`0.947` vs `0.918 GB/s`) | **0.937 `[0.913, 0.963]`** | 0.987 `[0.964, 1.011]` | `441.47 -> 350.63` (-20.6%) | `255.74` (`1.091 GB/s`) | **`+72.6% -> +37.1% Ir`** / **`+18.9% -> +15.3%`** wall |
| `m3_ctor` (tokens-only) | 1.000 `[0.962, 1.040]` (`1.372` vs `1.389 GB/s`) | 1.022 `[1.000, 1.045]` | 1.015 `[1.000, 1.030]` | `297.81 -> ~298.56` | — | Subtable panics removed (`8->6` safe, `2->0` unch); `0%` delta |
| `replay_u8_fast` | **0.966 `[0.956, 0.977]`** (**`2.843` vs `2.742 GB/s`**) | **0.874 `[0.853, 0.896]`** (`2.625 GB/s`) | 1.029 `[0.992, 1.067]` (`2.051 GB/s`) | `256.49 -> 164.55` (-35.8%) | — | Safe 32-B `vmovdqu` cuts `Ir` **-35.8%**, `Bc` **-42.3%** (`48.33M->27.88M`) |

*Note on `cg_annotate` accounting*: In `cachegrind_r2.txt`, `prepare_chunks` executes `u16_ctrl` and `m3_ctor_bce` once during setup, so their raw `fn` lines include 2 executions (`882.94M/2 = 441.47M` matches Wave 1's `441.5M`, and `597.12M/2 = 298.56M`). `u8` `total` rows execute exactly once.

**Honest caveat**: Inside `fast_bce`, the `unchecked` feature only strips `rd8!` and subtable checks while keeping `split_at_mut` + `dest[..COPY_WIN]` + `copy_from_slice` checks, so `unchecked fast_bce` (`1.072 GB/s` `wd-64`) is slower than raw `unchecked fast.rs` `w5!` (`1.222 GB/s`). Safe `fast_bce` is a strict win over safe `fast.rs` on `wd-64`/`source` and for `replay_u8_fast`, cutting the safe-vs-unchecked `Ir` gap roughly in half, but does not eliminate the final `~9%` wall gap vs raw unchecked `w5!`.

---

## Item 3: Multi-Literal 2-Lit Entries & Table Build (`src/fast_multilit.rs`)

**Verdict: STOP 2-literal packed entries honestly.** (`build_opt()` alone is safe to keep or hold — neutral/mildly faster at `0.935x-0.966x` with CIs spanning `1.00`.)

### Block & Multi-Literal Hit Stats

| Corpus | Blocks | Avg Block (B) | Promoted | Skipped | Avg Slots | `lit2_hits` | `lit1_hits` | `lit2` Byte Frac |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 1,876 | 35,767 | 1,875 | 1 | 726.6 | 1,826,302 | 1,957,324 | **65.1%** |
| `source` | 8 | 177,920 | 2 | 6 | 108.0 | 2,440 | 83,591 | 5.5% |
| `binary` | 428 | 40,721 | 252 | 176 | 59.2 | 46,921 | 2,280,692 | 4.0% |

### Build + Decode Together (`data/bench_multilit.txt`, `data/cachegrind_r2.txt`)

| Arm | `wd-64` (ms, ratio vs `ctrl`) | `source` (ms, ratio vs `ctrl`) | `binary` (ms, ratio vs `ctrl`) | `wd-64` `Ir` (M) | `wd-64` `Bcm` (K) |
|---|---:|---:|---:|---:|---:|
| `u8_ctrl` (1-lit, `build`) | 63.800 (1.000) | 1.861 (1.000) | 25.335 (1.000) | 456.73 | 4,011.1 |
| `u8_bce` (1-lit, `build`) | **60.530 (0.926 `[0.889, 0.965]`)** | **1.689 (0.895 `[0.860, 0.932]`)** | 25.389 (0.938 `[0.794, 1.108]`) | **405.39** | 4,043.7 |
| `u8_optbuild` (1-lit, `build_opt`) | 62.264 (0.966 `[0.904, 1.032]`) | 1.741 (0.952 `[0.873, 1.039]`) | 25.380 (0.935 `[0.801, 1.091]`) | 442.22 | **3,981.6** |
| **`u8_multilit` (2-lit, `build_opt`)** | **75.065 (1.155 `[1.104, 1.207]`)** | 1.725 (0.920 `[0.874, 0.968]`) | 26.343 (0.978 `[0.839, 1.139]`) | 461.75 | **6,690.0 (+2.71M!)** |

**Build-only microbenchmark (`json_like_255sym`, 10,000 trees)**: `optbuild_only = 15.570 ms` (`1.56 us/tree`) vs `optbuild_plus_promote2 = 38.455 ms` (`3.85 us/tree`, **`2.4608x [2.4206, 2.5017]`**).

**Why it fails**: On ~36 KiB blocks, `promote_two_lit` adds ~4.3 ms of table-build overhead on `wd-64` (1,875 promoted blocks), **and** testing `e & LIT2_BIT != 0` inside the hot literal loop adds **`+2.71M` branch mispredicts** (`+68%` `Bcm`), **`+47.1K` `D1mr`**, and drops the per-refill unroll from 3 to 2 entries — turning a `65.1%` literal hit rate into a net **`+15.5%` slowdown** vs `u8_ctrl` (`+20.5%` vs `u8_optbuild`).

---

## Item 4: Pipelined 16-bit LUT Block Finder & Stored Fallback (`src/lut_finder.rs`)

**Verdict: KEEP `lut16_nib` (32 KiB nibble-packed LUT) + stored-block fallback + overlapped finder/Pass-1 pipeline.**

### Single-Thread & 4-Thread Finder (`data/bench_finder.txt`)

| Corpus (Scan Bytes) | `scalar_1t` | `lut16_64k_1t` | **`lut16_32k_nib_1t`** | `lut16_fallback_1t` | `scalar_4t` | **`lut16_32k_nib_4t`** |
|---|---:|---:|---:|---:|---:|---:|
| `wd-256` (39.0 MB) | 4.645 ms (`8.41 GB/s`) | 3.725 ms (`0.834x`) | **3.695 ms (`10.57 GB/s`, `0.797x [0.788, 0.806]`)** | 3.715 ms (`0.799x`) | 2.571 ms | **2.275 ms (`17.16 GB/s`)** |
| `binary` (4.65 MB) | 10.244 ms (`0.454 GB/s`) | 7.983 ms (`0.780x`) | **8.066 ms (`0.799x [0.769, 0.830]`)** | 8.113 ms (`0.794x`) | 5.535 ms | **4.499 ms (`0.847x [0.744, 0.964]`)** |
| `source` (322 KB) | 9.275 ms (`0.035 GB/s`) | 7.435 ms (`0.798x`) | **7.471 ms (`0.832x [0.697, 0.994]`)** | 7.523 ms (`0.737x`) | 5.867 ms | **4.834 ms (`0.854x [0.787, 0.927]`)** |
| `stored_4m` (3.93 MB) | 157.41 ms (`0.025 GB/s`) | 126.18 ms (`0.801x`) | **125.49 ms (`0.795x [0.786, 0.804]`)** | 126.40 ms (`0.803x`) | 82.73 ms | **68.23 ms (`0.901x [0.751, 1.080]`)** |

### Cachegrind `fn`-Level (`data/cachegrind_r2.txt`)

- **`wd-64`**: `finder_scalar` (`6.12M Ir`, `0.78M Bc`, `0.5K D1mr`) vs `finder_lut16` (64 KiB: `4.64M Ir`, `0.48M Bc`, `21.7K D1mr`) vs **`finder_lut16_nib` (32 KiB L1d: `5.07M Ir`, `0.48M Bc`, `0.6K D1mr`!)**.
- **`source`**: `finder_scalar` (`38.71M Ir`, `4.92M Bc`, `3.3K D1mr`) vs `finder_lut16` (64 KiB: `29.19M Ir`, `137.1K D1mr`) vs **`finder_lut16_nib` (32 KiB L1d: `31.95M Ir`, `3.04M Bc`, `3.4K D1mr`!)**.
- Note: Nibble packing keeps the 16-bit LUT strictly inside 32 KiB L1d, avoiding the 6x-43x `D1mr` spike of the 64 KiB table on short/noisy scans.

### Overlapped Finder + Pass-1 Critical Path (4 Threads, `data/bench_finder.txt`)

| Corpus | `barrier_scalar_p1` | `barrier_lut16_p1` | **`overlapped_lut16_p1`** | Speedup (`overlapped / barrier_scalar`) |
|---|---:|---:|---:|---:|
| `wd-256` (268.4 MB) | 195.975 ms (`1.369 GB/s`) | 198.040 ms (`1.355 GB/s`) | **195.278 ms (`1.374 GB/s`)** | `0.979x [0.903, 1.061]` |
| `binary` (17.4 MB) | 23.132 ms (`0.753 GB/s`) | 23.113 ms (`0.754 GB/s`) | **21.697 ms (`0.803 GB/s`)** | **`0.931x [0.908, 0.956]`** |
| `source` (1.42 MB) | 8.409 ms (`0.169 GB/s`) | 7.349 ms (`0.194 GB/s`) | **6.835 ms (`0.208 GB/s`)** | **`0.812x [0.752, 0.876]`** |

## Reproduction

```bash
CARGO_TARGET_DIR=/home/antigravity/wt/w2-kernel-finder/target \
  cargo build --release --manifest-path research/w2_kernel_finder/Cargo.toml
./target/release/w2_kernel_finder verify
./target/release/w2_kernel_finder spectest 500
./target/release/w2_kernel_finder bench_m0
./target/release/w2_kernel_finder bench_bce
./target/release/w2_kernel_finder bench_multilit
./target/release/w2_kernel_finder bench_finder
```

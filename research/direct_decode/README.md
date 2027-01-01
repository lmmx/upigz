# Single-Worker Direct Decoder Investigation (`research/direct-decode`)

Baseline: published `upigz 0.1.5` (`master` at `36319fb`, crate sources byte-identical to tag `v0.1.5`).
Scope: single-worker direct byte decoder ([`src/decode/direct.rs`](../../src/decode/direct.rs)) only. Zero `unsafe` (`#![forbid(unsafe_code)]`), zero changes to `Cargo.toml`/`Cargo.lock`, parallel decoders (`stream.rs`, `fresh.rs`, `tokens.rs`, `replay.rs`, `tables.rs`), scheduler, allocator, or the running i9 competitor campaign (`bench/i9-compete-0.1.5.frozen`, `bench/workstation-queue.txt`).

---

## 1. Headline Result

Selected design (**Candidate B / `B_compound11_v7`**: contiguous 11-bit direct-length + compound `lit+lit` / `lit+direct_len` table, zero-branch sorted-pair builder, advancing slice cursors with `FastRegs` zero-spill register allocation, refill-free match fast path, and `split_at_mut` `copy16` with `dm16 <= WINDOW - 16` range proof):

### Exact Machine-Independent Counters (Cachegrind, `fresh` contract, `D` build)

| Corpus | Decoder | `Ir` (M) | `Dr` (M) | `Dw` (M) | `D1m` (M) | `LLd` (M) | `Bc` (M) | `Bcm` (M) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` | `upigz 0.1.5` | 1,741.6 | 293.1 | 147.2 | 12.1 | 4.82 | 234.1 | 16.92 |
| `wd-256` | **`direct-decode`** | **1,375.0 (-21.1%)** | **147.5 (-49.7%)** | **97.5 (-33.8%)** | **11.9** | **4.82** | **150.9 (-35.5%)** | **14.28 (-15.6%)** |
| `wd-256` | `libdeflate 1.25` (C/AVX2) | 1,172.1 | 129.7 | 78.9 | 12.7 | 9.02 | 112.1 | 13.06 |
| `silesia` | `upigz 0.1.5` | 2,612.3 | 459.4 | 237.9 | 13.6 | 4.38 | 337.8 | 17.50 |
| `silesia` | **`direct-decode`** | **1,994.8 (-23.6%)** | **182.8 (-60.2%)** | **120.2 (-49.5%)** | **12.6** | **4.38** | **196.9 (-41.7%)** | **13.36 (-23.7%)** |
| `silesia` | `libdeflate 1.25` (C/AVX2) | 1,758.2 | 163.7 | 103.3 | 12.5 | 7.69 | 170.3 | 12.57 |

Hot loop `body_fast` on `wd-256` now incurs **11.00M `Bcm`** (fewer branch mispredicts than `libdeflate 1.25`'s `deflate_decompress_avx2` at `11.23M Bcm`) and **zero stack spills** inside the steady-state loop (`objdump` confirms `%r9` spilled once in prologue, zero `%rsp` references on the hot path, and a single `cmp $0x7ff1` bounds/distance guard before 3x `vmovups` 16-byte copies).

### Indicative VM Wall-Time Gains (Mirrored ABBA, 6 Pairs, Pinned CPU 0)

All measurements on a 4-vCPU Intel Xeon @ 2.00 GHz (Cascade Lake, Family 6 Model 85 Stepping 3). Both `D` (`-C target-cpu=x86-64-v3`) and `J` (`+ -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp`) layouts were screened to control for JCC erratum sensitivity. Final throughput qualification remains for a physical i9-10900K registered run.

| Corpus | Contract | Layout | `upigz 0.1.5` (ms) | `direct-decode` (ms) | Time Ratio [95% CI] | Throughput Gain | Peak RSS Ratio |
|---|---|---|---:|---:|---|---:|---:|
| `wd-256` | `stream` | `D` | 391.42 | 312.52 | 0.7893 [0.7697, 0.8094] | **+26.7%** | 1.0020 |
| `wd-256` | `stream` | `J` | 349.44 | 282.04 | 0.8083 [0.8053, 0.8113] | **+23.7%** | 1.0020 |
| `wd-256` | `fresh` | `D` | 589.58 | 509.76 | 0.8767 [0.8401, 0.9149] | **+14.1%** | 1.0000 |
| `wd-256` | `fresh` | `J` | 550.80 | 481.39 | 0.8711 [0.8594, 0.8829] | **+14.8%** | 1.0000 |
| `wd-256` | `cli` | `D` | 428.45 | 332.36 | 0.7756 [0.7740, 0.7771] | **+28.9%** | 1.0000 |
| `wd-256` | `cli` | `J` | 412.15 | 343.21 | 0.8331 [0.8194, 0.8470] | **+20.0%** | 1.0000 |
| `silesia` | `stream` | `D` | 488.16 | 369.38 | 0.7560 [0.7545, 0.7576] | **+32.3%** | 1.0019 |
| `silesia` | `stream` | `J` | 433.42 | 341.21 | 0.7869 [0.7654, 0.8090] | **+27.1%** | 1.0019 |
| `silesia` | `fresh` | `D` | 651.29 | 532.88 | 0.8255 [0.8018, 0.8498] | **+21.1%** | 1.0003 |
| `silesia` | `fresh` | `J` | 591.50 | 497.98 | 0.8374 [0.8343, 0.8405] | **+19.4%** | 1.0003 |
| `silesia` | `cli` | `D` | 560.77 | 422.48 | 0.7531 [0.7504, 0.7558] | **+32.8%** | 1.0000 |
| `silesia` | `cli` | `J` | 497.77 | 401.59 | 0.8054 [0.7933, 0.8177] | **+24.2%** | 1.0000 |

### 1T VM Leaderboard vs Prebuilt Rivals (Pinned CPU 0, 5-Run Median)

| Decoder | `wd-256` Stream (ms / GB/s) | `wd-256` Fresh (ms / GB/s) | `silesia` Stream (ms / GB/s) | `silesia` Fresh (ms / GB/s) |
|---|---:|---:|---:|---:|
| **`upigz` `direct-decode` (J)** | **281.86 / 0.952** | **469.45 / 0.572** | **332.63 / 0.637** | **492.77 / 0.430** |
| **`upigz` `direct-decode` (D)** | **312.00 / 0.860** | 497.31 / 0.540 | **418.30 / 0.507** | 528.33 / 0.401 |
| `libdeflate 1.25` (C/AVX2) | — | 483.28 / 0.555 | — | 507.66 / 0.418 |
| `ISA-L` (asm) | 383.90 / 0.699 | 624.39 / 0.430 | 426.90 / 0.497 | 598.72 / 0.354 |
| `gzippy` | 402.42 / 0.667 | 656.80 / 0.409 | 440.87 / 0.481 | 626.31 / 0.338 |
| `upigz 0.1.5` (J) | 347.17 / 0.773 | 535.99 / 0.501 | 479.39 / 0.442 | 659.94 / 0.321 |
| `upigz 0.1.5` (D) | 389.31 / 0.689 | 573.25 / 0.468 | 537.79 / 0.394 | 717.04 / 0.296 |
| `zlib-ng` | 428.95 / 0.626 | 675.88 / 0.397 | 480.64 / 0.441 | 672.08 / 0.315 |
| `zlib-rs` | 442.23 / 0.607 | 689.39 / 0.389 | 500.37 / 0.424 | 669.82 / 0.316 |
| `zune-inflate` | — | 948.98 / 0.283 | — | 879.53 / 0.241 |

*(Note: on `fresh`, Linux first-touch page faults over 268 MB / 212 MB add ~170 ms of kernel overhead on this VM, compressing `fresh` wall-time ratios relative to `stream` and physical hardware. On `stream` and `cli` where the L2-hot 160 KiB buffer avoids page faults, full decode gains appear directly.)*

---

## 2. Executable Cost Account of `upigz 0.1.5`

Reproducible via [`direct_census.rs`](direct_census.rs) and [`stage_probe.rs`](stage_probe.rs):

1. **Isolated stage timing (`stage_probe.rs`)**:
   - `wd-256` (`stream` 373.9 ms): L2-hot 128 KiB `crc32fast` = 15.6 ms (4.2%; vs 37.9 ms cold full-buffer CRC), 32 KiB rewind = 2.9 ms (0.8%), **Huffman decode + table build = 355.4 ms (95.0%)**.
   - `silesia` (`stream` 470.5 ms): L2-hot 128 KiB `crc32fast` = 12.3 ms (2.6%; vs 31.1 ms cold), rewind = 2.3 ms (0.5%), **Huffman decode + table build = 455.8 ms (96.9%)**.
   - `crc32fast` is already at instruction parity with `libdeflate` (`79.8M` vs `81.8M Ir` on `wd-256`) while cutting `LLd` misses nearly in half (`4.82M` vs `9.02M`) via L2-hot striping.

2. **Exact symbol/Huffman/match census (`direct_census.rs`)**:
   - `wd-256`: 7,632 dynamic blocks, 32.01M symbols (22.33M literals 69.8%, 9.67M matches 30.2%, mean match length 25.44). Subtable rates: `LB=11` 0.285%, `LB=12` 0.004%, `DB=8` 0.354%, `DB=9` 0.085%. Match `code+extra <= 11`: **94.9%** (`<= 12`: 97.7%). Match `dst >= 16`: **96.14%**, `len <= 48`: **86.3%**, overlapping `dst < len`: 0.20%.
   - `silesia`: 3,296 dynamic blocks + 1 stored, 46.02M symbols (28.04M literals 60.9%, 17.97M matches 39.1%, mean match length 10.23). Subtable rates: `LB=11` 0.260%, `LB=12` 0.053%, `DB=8` 0.376%, `DB=9` 0.123%. Match `code+extra <= 11`: **99.0%** (`<= 12`: 99.4%). Match `dst >= 16`: **97.17%**, `len <= 48`: **97.3%**, `lit_run == 1`: **5.17M** (28.8% of matches).
   - Compound packing yield (litlen lookups eliminated):
     - `LB=11` 2-lit only: `-22.4%` (`wd-256`), **only `-1.1%` (`silesia`)** — pure literal pairing misses Silesia almost completely.
     - `LB=11` 2-lit + `lit+direct_len`: **`-29.2%` (-9.36M)** (`wd-256`), **`-9.3%` (-4.28M)** (`silesia`).
     - `LB=12` 2-lit + `lit+direct_len`: `-33.7%` (-10.80M) (`wd-256`), `-14.1%` (-6.48M) (`silesia`).
     - `LB=12` 3-lit: `-33.9%` (`wd-256`, only +0.2% over 2-lit).

3. **Dominant avoidable costs identified in `upigz 0.1.5`**:
   - **Register-pressure spill storm in `DirectScratch::body`**: the inline 4-way match-copy tree forced ~20 stack spills/reloads per match (~77M `Dw` / 116M `Dr` on `wd-256`, ~144M `Dw` / 216M `Dr` on `silesia`).
   - **Redundant per-iteration bounds checks**: ~10 checks per iteration because loop-carried indices (`pos`, `o`, `member_base`, `safe_limit`) prevented LLVM from proving fixed-window bounds.
   - **Single-symbol Huffman chain + `lit -> match` branch mispredicts**: `lit_run == 1` alone accounts for 5.17M match transitions on Silesia.
   - **Redundant match length extraction + mid-match refill check**: 94.9–99.0% of match lengths fit pre-expanded directly in `LB = 11`, and with direct matches the worst-case bit consumption (`11 + 11 + 21 + 11 = 54 <= 56`) eliminates the mid-match `if bc < 39 { refill!() }` check entirely.

---

## 3. Candidates, Frozen Forecasts, and Observed Mismatches

Pre-implementation forecasts were frozen in [`evidence/frozen_forecast.json`](evidence/frozen_forecast.json) before editing `src/decode/direct.rs`. Full screening history is in [`evidence/screen_summary.json`](evidence/screen_summary.json).

| Candidate | Description | `wd-256` Forecast (Ir / Stream Time) | `wd-256` Actual (Ir / D / J) | `silesia` Forecast (Ir / Stream Time) | `silesia` Actual (Ir / D / J) | Outcome |
|---|---|---|---|---|---|---|
| `A_clean_core` (v1) | Single-symbol `LB=11/DB=8`, steady-state split, `win.copy_within` | 0.78–0.84 / 0.86–0.91 | 1.24 / 1.057 / 1.086 | 0.75–0.81 / 0.83–0.88 | 1.26 / 1.119 / 1.167 | **Rejected (negative)** |
| `A_clean_core_v2` | Fix `copy_within` with non-aliasing `[u8; 16]` + isolated `body_fast` | 0.78–0.84 / 0.86–0.91 | 0.904 / 0.959 / 0.872 | 0.75–0.81 / 0.83–0.88 | 0.905 / 0.963 / 0.864 | Baseline ablation (+15% J) |
| `B_compound11` (v1–v3) | Unified table + `LB=11` direct-len + `lit+lit`/`lit+len` + sorted-pair builder | 0.64–0.70 / 0.75–0.81 | 0.811 / 0.788 / 0.813 | 0.65–0.71 / 0.74–0.80 | 0.799 / 0.727 / 0.792 | Strong win, had dead stack stores |
| `B_compound11_v4` | `u128` stores + refill before table lookup | — | 0.822 / 0.830 / 0.841 | — | 0.801 / 0.815 / 0.830 | **Rejected (negative)** |
| `B_compound11_v5` | `split_at_mut` `copy16` (eliminates 27M/52M dead `Dw`) | 0.64–0.70 / 0.75–0.81 | 0.825 / 0.787 / 0.819 | 0.65–0.71 / 0.74–0.80 | 0.796 / 0.742 / 0.788 | Extra `cmp 0x7ff0` clamp |
| `B_compound11_v6` | `FastRegs` exit struct + `dm1 = (dst-1) & 0x7fff` | — | — / 0.791 / 0.828 | — | — / 0.760 / 0.819 | `xor $0x7fff` lost range proof |
| **`B_compound11_v7`** | **`refill_inp!` (drops `ip` reg) + `dm16 <= WINDOW-16` range proof** | **0.64–0.70 / 0.75–0.81** | **0.789 / 0.793 / 0.812** | **0.65–0.71 / 0.74–0.80** | **0.764 / 0.757 / 0.779** | **Selected (+23–32%)** |
| `C_compound12` | Widen `B_v7` to `LB=12` (16 KiB) + `DB=9` (2 KiB) | 0.63–0.71 / 0.75–0.83 | 0.848 / 0.832 / 0.850 | 0.61–0.67 / 0.71–0.77 | 0.778 / 0.758 / 0.797 | **Rejected (L1D miss wall)** |

### Key Forecast Mismatches and Negative Results Recorded

1. **`A_clean_core` v1 (`copy_within` regression)**: Replacing byte/word match copy with `win.copy_within(src..src+16, dst)` caused LLVM to emit 27.9M `memmove@plt` calls (+425M `Ir` on `wd-256`, -5.7% to -16.7% wall speed). Fixed with non-aliasing `split_at_mut` `copy16`, which compiles to pure `vmovups`.
2. **`B_compound11_v3` dead stack stores & `B_compound11_v4` (`u128` + early refill regression)**: `[u8; 16]` temporaries in `v3` emitted 3 dead `vmovaps [rsp+0x50], xmm0` stores per match (+27M `Dw` `wd-256`, +52M `Dw` `silesia`). Attempting `u128::from_ne_bytes` split into two 64-bit stores, and moving `refill` before `tables[bb & LM]` serialized the table load behind the shift/or refill, regressing wall time by 5–7%. Fixed via `win.split_at_mut(d)` (`v5`) while keeping `e = tables[bb & LM]` ahead of `refill`.
3. **`B_compound11_v6` (`0x7fff - dm1` -> `xor`)**: LLVM lowered `0x7fff - dm1` to `xor $0x7fff` and lost the range proof that `dm1 >= 15 => s + 16 <= dst_off`, re-emitting a bounds check. Fixed in `v7` via `let dm16 = dst.wrapping_sub(16); if dm16 <= WINDOW - 16 { let s = (WINDOW - 16 - dm16) + adv; ... }`, which emits a single `cmp $0x7ff1` and zero panicking bounds checks.
4. **Why `Ir` reduction (`0.789` / `0.764`) trailed the frozen `Ir` forecast (`0.64–0.70`), while wall-time hit the forecast (`0.78–0.81` / `0.76–0.78`)**: `slice::copy_from_slice` 3x16B copies plus table building keep total `Ir` ~10% higher than predicted, but eliminating 50–60% of `Dr` and 34–50% of `Dw` (zero loop spills) plus cutting `Bcm` by 16–24% raised IPC enough that wall-time gains met or beat the pre-implementation forecast.
5. **`C_compound12` (`LB=12, DB=9`) negative vs `B_compound11_v7`**: Forecast to beat `B` on Silesia (`0.71–0.77` vs `0.74–0.80`) because `LB=12` adds +51% more compound fusions (`-1.08M Bcm`). In practice, widening the table from 11.0 KiB to 19.5 KiB pushed `table + sliding window` past the 32 KiB L1D cache, jumping `D1m` by **+30% on `wd-256` (`11.9M -> 15.5M`)** and **+46% on `silesia` (`12.6M -> 18.4M`)**, plus adding +102M `Ir` table-build work across Wikidata's 7,632 blocks. `C_compound12` lost 3.0–5.5% wall speed vs `B_compound11_v7` on both corpora.

---

## 4. Verification Summary

All verification receipts are saved in [`evidence/`](evidence/):

- **Quality & Safety**: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `#![forbid(unsafe_code)]`, zero changes outside `src/decode/direct.rs`.
- **Unit, CLI, Parity & Checked Tests**: 32 unit tests (including exhaustive `copy_match_short`, `copy_match_far_and_long`, and `build_direct_lit` boundary tests), 7 CLI tests, 22 parity tests, 2 doc-tests, plus all 22 `cargo test --profile checked --test parity` tests pass.
- **Malformed-Input Exact Error Parity** ([`evidence/errors_parity.json`](evidence/errors_parity.json)): `research/decode_budget/errors.py` (`UPIGZ_SEED=8129`, 3,000 generated cases, 1,043 valid, 1,908 refused, **22,896 invalid calls** across all APIs and worker counts): **0 differences** vs published `upigz 0.1.5` (`transcript_sha256: 0b5b6f279ac0d78da2bc14f2afe43959ee4b1ca3490886439da74a2af59c38a2`).
- **Exactness Matrix**: Byte-exact SHA-256 verified across both corpora (`wd-256`, `silesia`) x all 3 contracts (`stream`, `fresh`, `cli`) x all 5 worker counts (`1, 4, 10, 16, 20`) x both build layouts (`D`, `J`).
- **Writer Contract & Recovery**: 60 scenarios (`writers.rs` expanded to `t in [1, 4, 10, 16, 20]` x 2 corpora x 6 offsets with short writes, `Interrupted`, `BrokenPipe`, `WriteZero`, exact prefix verification, and post-error reuse recovery) all pass.
- **Memory & OOM Guards** ([`evidence/rss_and_rivals.json`](evidence/rss_and_rivals.json)): Peak RSS across `t = 1, 4, 10, 16, 20` on both `stream` and `fresh` stays within **`0.998x–1.005x`** of `upigz 0.1.5` (`+80 KiB` on `wd-256` 1T stream, `+132 KiB` on `silesia` 1T stream). Under `RLIMIT_AS = 128 MiB`, `fresh` fails cleanly with `OutOfMemory` without aborting (`signaled=false`), while `stream` completes cleanly at `40,428 KiB` RSS.
- **Parallel Neutrality** ([`evidence/full_verify.json`](evidence/full_verify.json)): Across `t = 4, 10, 16, 20` on both corpora and all contracts, performance is neutral to slightly positive (`0.95–1.03x`, within 4-vCPU VM noise; `t = 20` shows +1.2% to +5.6% from faster chunk-0 direct stretch).

---

## 5. Workstation Handoff (Physical i9-10900K Qualification)

Do **not** interrupt the currently running `i9-compete-0.1.5` campaign. Once that campaign completes:

1. Check out `research/direct-decode` and verify commit hygiene:
   ```bash
   git fetch origin research/direct-decode
   git checkout research/direct-decode
   git diff --stat v0.1.5..HEAD -- src/ Cargo.toml Cargo.lock tests/ bench/
   # Expect only src/decode/direct.rs modified.
   ```
2. Run a paired physical i9-10900K verification comparing `v0.1.5` vs `research/direct-decode` on both `wd-256` and `silesia` across all three contracts (`fresh`, `stream`, `cli`), worker counts `1/4/10/16/20`, and mirrored `D`/`J` build layouts.
3. Expected physical i9-10900K 1T landing zone (extrapolated from `0.1.5` physical anchors and Cachegrind/VM ratios, to be confirmed on hardware):
   - `wd-256` 1T `stream`: ~1.88–1.95 GB/s (up from 1.541 GB/s; ahead of `gzippy` 1.726 and `ISA-L` 1.641).
   - `wd-256` 1T `fresh`: ~1.38–1.48 GB/s (up from 1.199 GB/s; competitive with `libdeflate 1.25` 1.395–1.451).
   - `silesia` 1T `stream`: ~1.20–1.30 GB/s (competitive with or ahead of `ISA-L` 1.144 and `gzippy` 1.138).
   - `silesia` 1T `fresh`: ~1.00–1.08 GB/s (competitive with `libdeflate 1.25` 1.035).
4. **Further single-thread headroom** if physical i9 still trails `libdeflate` on `fresh`:
   - `body_fast` on `wd-256` already matches/beats `libdeflate` in `Bcm` and has zero spills; the remaining ~200M `Ir` gap vs `libdeflate` splits between `copy16` (`3x16B` unconditional vs `libdeflate`'s 32B AVX2 word copy) and safe slice bounds/length bookkeeping (`150M` vs `112M Bc`).
   - If `research/group-successor` is later unheld for parallel workers, `research/direct-decode` is completely orthogonal (touches only `src/decode/direct.rs`) and merges cleanly with zero conflict.

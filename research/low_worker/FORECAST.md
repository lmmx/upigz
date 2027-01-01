# Frozen Forecast: Post-`8010a06` Low-Worker (`t = 1..4`) Decoder Study

Baseline: `research/direct-decode` at commit `8010a06f316e0f77e3f6c04eae04d3ae2899ada1`.
Time budget: start `2027-01-01T10:44Z`, reassess at `11:44Z` (60 min), hard stop by `12:14Z` (90 min).
Constraints: `#![forbid(unsafe_code)]`, zero new dependencies, system allocator, no changes to `master`, `research/direct-decode`, PR #98, `research/015-parallel-front`, or `bench/workstation-queue.txt`. No i9 submission.

## 1. Measured Cost Account on `8010a06`

### A. Single-Worker (`t = 1`) Cachegrind vs Rivals (`D` build)

| Corpus / Contract | Decoder | `Ir` (M) | `Dr` (M) | `Dw` (M) | `D1m` (M) | `LLd` (M) | `Bc` (M) | `Bcm` (M) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` `fresh` | `8010a06` | 1,375.0 | 147.5 | 97.5 | 11.90 | 4.82 | 150.8 | 14.28 |
| `wd-256` `fresh` | `libdeflate 1.25` | 1,172.1 | 129.7 | 78.9 | 13.76 | 9.02 | 112.0 | 13.06 |
| `wd-256` `stream` | `8010a06` | 1,556.4 | 227.3 | 164.6 | 14.54 | 0.63 | 224.2 | 14.30 |
| `wd-256` `stream` | `ISA-L` | 2,012.9 | 297.3 | 145.8 | 16.90 | 0.63 | 335.8 | 18.11 |
| `wd-256` `stream` | `gzippy` | 1,985.0 | 257.8 | 170.7 | 19.11 | 0.71 | 361.1 | 14.88 |
| `silesia` `fresh` | `8010a06` | 1,994.8 | 182.8 | 120.2 | 12.58 | 4.38 | 196.8 | 13.36 |
| `silesia` `fresh` | `libdeflate 1.25` | 1,758.2 | 163.6 | 103.3 | 17.13 | 7.69 | 170.2 | 12.57 |
| `silesia` `stream` | `8010a06` | 2,054.2 | 236.5 | 173.2 | 14.17 | 1.07 | 250.1 | 13.38 |
| `silesia` `stream` | `ISA-L` | 2,509.7 | 293.3 | 131.6 | 18.06 | 1.07 | 378.0 | 14.70 |
| `silesia` `stream` | `gzippy` | 2,610.5 | 340.4 | 149.3 | 20.44 | 1.26 | 403.1 | 13.07 |

Where the remaining 203M (`wd-256`) / 237M (`silesia`) `Ir` gap vs `libdeflate` lives:
- `build_direct_lit` + `tables_opt` (`164.1M Ir` vs `libdeflate` `162.7M` on `wd-256`) and `crc32fast` (`~80M` vs `81.8M Ir`) are already at parity.
- `body_fast` + `copy_match_long` (`len > 48`: 13.72% of `wd-256` matches, spilling 5 registers per call for `21.2M Ir` / `0.82M Bcm`) uses unconditional `3x16B` (`vmovups`, 6 vector ops), while the extended census shows `dst >= 32` is **91.79%** (`wd-256`) / **92.27%** (`silesia`) and `dst >= 32 && len <= 64` is **82.48%** / **91.29%**.

### B. Low-Worker Transition (`t = 1 -> 2 -> 3 -> 4`) on `8010a06`

`8010a06` abandons `direct.rs` completely at `t >= 2` (`s.len() > 2`), forcing 100% of bytes through the two-pass speculative pipeline:

| Corpus | `stream` `t = 1 -> t = 2` (`D` Cachegrind) | `W_spec / W_direct` CPU (`t = 2..4`) | `finder` barrier (`t = 2..4`) | `t = 1 -> t = 2` VM wall (`D`) |
|---|---|---|---|---|
| `wd-256` | `1,556M -> 2,943M Ir` (**1.89x**), `3.79x Dr`, `3.38x Dw`, `2.57x D1m` | **1.56x–1.58x** (`p1 = 377 ms` > `dir = 334 ms`) | `1.8–3.1 ms` | `334.5 -> 289.8 ms` (1.15x for 2.17c) |
| `silesia` | `2,054M -> 4,445M Ir` (**2.16x**), `4.70x Dr`, `3.64x Dw`, `3.13x D1m` | **1.86x–2.28x** (`p1 = 547–671 ms` >> `dir = 428 ms`) | **`17.8–36.2 ms` (9.3% wall!)** | `386.5 -> 392.4 ms` (**0.98x for 2.23c!**) |

On `silesia`, `8010a06` at `t = 2` is slower than `t = 1` across **all three** `D` contracts (`stream` 392.4 vs 386.5 ms, `fresh` 598.7 vs 526.1 ms, `cli` 465.8 vs 432.7 ms).

## 2. Ranked Candidates & Pre-Implementation Forecasts

1. **A1 — Direct-Front Wave Hybrid (`src/decode/{stream,fresh,direct}.rs`)**:
   Reuse existing `decode_direct_stretch_to` / `decode_direct_stretch` on the calling thread for the leading `m` chunks of each bounded wave while `threads - 1` helper workers run speculative Pass 1 on the remaining `tok_cap` chunks (unchanged memory bound; eliminates `2.23c` oversubscription at `t = 2`). Gate multi-wave hybrid at `threads in 2..=6` so `t = 10, 16, 20` stay neutral.
   - `wd-256` `stream` wall ratio: `t=2` `0.80–0.88`, `t=3` `0.86–0.94`, `t=4` `0.89–0.96`, `t=10/20` `0.98–1.02`.
   - `silesia` `stream` wall ratio: `t=2` `0.68–0.78`, `t=3` `0.78–0.88`, `t=4` `0.82–0.92`, `t=10/20` `0.98–1.02`.
   - `fresh` wall ratio: `t=2` `0.66–0.88`, `t=3` `0.76–0.92`, `t=4` `0.82–0.94` (no writer-order wait between waves).
   - `t=2` Cachegrind `Ir`: `0.70–0.80x` (`wd-256`), `0.66–0.76x` (`silesia`).
   - Peak RSS ratio: `<= 1.01x`.

2. **A2 — Overlapped / Faster Chunk Finder (`src/decode/{finder,lut,stream,fresh}.rs`)**:
   Remove the `17.8–36.2 ms` Silesia upfront finder barrier by overlapping boundary discovery with Direct-Front decoding (or tightening the precode/LUT pre-filter).
   - `silesia` `t=2..4` extra wall delta: `-3%` to `-9%`; `wd-256` neutral (`-2%` to `+0.5%`).

3. **B1 — AVX2 `copy32` + Inline 64B Match Copy (`src/decode/direct.rs`)**:
   Fast path `dst >= 32` using `split_at_mut` 32-byte copies (inline up to `64B`, eliminating 32% of `wd-256` and 60% of `silesia` `copy_match_long` spilled calls). Fallback to `copy16` for `16 <= dst < 32` and cold `copy_match_short` for `dst < 16`.
   - `t=1` `Ir` ratio: `0.96–0.99x`; `t=1` wall ratio: `0.95–0.99x`. Multiplies Direct-Front speed at `t=2..4`.

4. **B2 — `body_fast` Cleanup / Unroll Ablation (`src/decode/direct.rs`)**:
   Test redundant-add cleanup and deeper compound lookup per refill; keep only with zero hot-loop spills and wins in both `D` and `J`.

## 3. Falsification & Stopping Rules

- Keep only changes that improve exact Cachegrind counters and matched paired VM wall times across both `D` and `J` layouts without increasing `t = 10, 16, 20` beyond `1.03x` or Peak RSS beyond `1.03x`.
- Verify zero error differences (`errors.py`, seed 8129), 100% writer-recovery scenarios (`writers.rs`), `RLIMIT_AS = 128 MiB` OOM safety, and full `cargo fmt/clippy/doc/test/checked` parity before pushing.

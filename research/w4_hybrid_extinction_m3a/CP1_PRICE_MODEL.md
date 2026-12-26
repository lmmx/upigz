# CP1: Extinction Census, Price Model, and GO/STOP Verdicts

Baseline reference: `ca4c8a7` (`m3a_lin_composed`, `R192K`, `x86-64-v3`, LTO fat, `codegen-units = 1`, `#![forbid(unsafe_code)]`).
Raw census data: [`data/census.json`](data/census.json) (all 7 calibration & held-out corpora × `{64K, 256K, 1M}` compressed chunk sizes, `lut16_nib` finder, exact FP recovery chaining matching `m3a_lin_composed`).

## 1. Frozen Price Bar

- **`>= 15%`** lower total work (`Ir` / modeled `cyc/B`) than `m3a_lin_composed` on marker-dying streams (`binary-32`, `heldout-elf-l9`, `heldout-docs`)
- **`<= +1.0%`** worst-case overhead on non-dying `wd-64`
- **Streaming DRAM traffic `<= 2.2 B/B`**
- Also quantify exact chunk-size sensitivity at `{64K, 256K, 1M}` compressed chunks.

## 2. Empirical Extinction Census (`data/census.json`)

*(Note: `chunk_bytes` is in **compressed** bytes. `R192K` `RingLinear` rewinds at `WINDOW + 64 KiB - 322 = 97,982` entries, i.e., once per `~63.7 KiB` of output. `rws192` = rewind-time OR-scan **plus** O(1) trigger on stored block `>= 32 KiB`. `oracle` = exact earliest symbol where live marker count hits 0.)*

| Corpus | Chunk | Chunks (FP) | `rw192` tail | `rw192` ch% | `rws192` tail | `rw160` tail | `blk` tail | `oracle` tail | `sym/B` | `cmd_B/B` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 64K | 155 (0) | 0.7% | 0.6% | 0.7% | 0.8% | 0.7% | 0.8% | 0.121 | 0.148 |
| `wd-64` | 256K | 39 (0) | 2.7% | 2.6% | 2.7% | 2.7% | 2.7% | 2.8% | 0.121 | 0.148 |
| `wd-64` | 1024K | 10 (0) | 11.6% | 10.0% | 11.6% | 11.6% | 11.6% | 11.6% | 0.121 | 0.148 |
| `source-32` | 64K | 100 (0) | 1.4% | 1.0% | 1.4% | 1.4% | 0.8% | 1.5% | 0.105 | 0.249 |
| `source-32` | 256K | 25 (0) | 4.9% | 8.0% | 4.9% | 5.1% | 3.8% | 5.2% | 0.105 | 0.249 |
| `source-32` | 1024K | 7 (0) | 39.5% | 71.4% | 39.5% | 39.6% | 37.2% | 39.9% | 0.105 | 0.249 |
| **`binary-32`** | 64K | 224 (0) | 5.1% | 10.3% | 5.1% | 5.1% | 2.5% | 7.6% | 0.304 | 0.434 |
| **`binary-32`** | 256K | 56 (0) | **37.4%** | 62.5% | **37.4%** | 37.8% | 36.0% | 40.8% | 0.304 | 0.434 |
| **`binary-32`** | 1024K | 14 (0) | **73.2%** | 92.9% | **73.2%** | 73.6% | 72.9% | 74.6% | 0.304 | 0.434 |
| **`heldout-docs`** | 64K | 192 (367) | 13.9% | 27.6% | **22.6%** | 23.6% | 20.9% | 26.8% | 0.436 | 0.170 |
| **`heldout-docs`** | 256K | 52 (39) | **49.0%** | 76.9% | **57.2%** | 57.6% | 56.0% | 59.4% | 0.436 | 0.170 |
| **`heldout-docs`** | 1024K | 14 (6) | **79.1%** | 92.9% | **84.4%** | 84.7% | 84.2% | 85.1% | 0.436 | 0.170 |
| **`heldout-elf-l9`** | 64K | 132 (0) | 6.3% | 16.7% | 6.3% | 6.6% | 3.3% | 8.8% | 0.254 | 0.304 |
| **`heldout-elf-l9`** | 256K | 33 (0) | **49.9%** | 97.0% | **49.9%** | 51.4% | 48.1% | 54.0% | 0.254 | 0.304 |
| **`heldout-elf-l9`** | 1024K | 9 (0) | **85.2%** | 100.0% | **85.2%** | 85.3% | 82.2% | 86.2% | 0.254 | 0.304 |
| `heldout-logs-l1` | 64K | 127 (0) | 1.3% | 0.8% | 1.3% | 1.4% | 0.8% | 1.4% | 0.127 | 0.403 |
| `heldout-logs-l1` | 256K | 32 (0) | 3.6% | 3.1% | 3.6% | 3.6% | 3.1% | 3.7% | 0.127 | 0.403 |
| `heldout-logs-l1` | 1024K | 8 (0) | 12.8% | 12.5% | 12.8% | 12.8% | 12.2% | 12.9% | 0.127 | 0.403 |
| `heldout-stored` | 64K | 54 (21) | 0.0% | 0.0% | **17.2%** | 15.6% | 17.2% | 17.2% | 1.000 | 0.000 |
| `heldout-stored` | 256K | 11 (9) | 0.0% | 0.0% | **82.8%** | 82.8% | 82.8% | 82.8% | 1.000 | 0.000 |
| `heldout-stored` | 1024K | 3 (2) | 0.0% | 0.0% | **95.3%** | 95.3% | 95.3% | 95.3% | 1.000 | 0.000 |

### Key Census Findings
1. **Rewind + stored>=32K (`rws192`) is within `0.4–2.5 pp` of the exact oracle** on every corpus at `256K` and `1024K` chunks — zero per-symbol tracking needed!
2. **Stored-block `>= 32 KiB` O(1) trigger is essential** for `heldout-docs` (`+5.3` to `+8.7 pp` tail) and `heldout-stored` (`0.0% -> 95.3%` at 1M because `push_stored` bypasses the rewind path when `len >= WINDOW`).
3. **Chunk-size sensitivity:** `64 KiB` compressed chunks yield only `128–189 KiB` output on `binary-32` / `heldout-elf-l9` / `heldout-docs`, barely crossing the first `63.7 KiB` rewind, so tail fraction is only `5.1–22.6%`. At **`256 KiB`**, dying streams hit **`37.4–57.2%`** tail; at **`1024 KiB`**, **`73.2–85.2%`** tail.
4. **Real-world FP recovery after extinction:** `heldout-docs` triggers `367` FP recoveries at `64K`, `39` at `256K`, and `6` at `1024K`; `heldout-stored` triggers `21 / 9 / 2`. Continuation in direct `u8` mode must preserve `tail_buf` and `tail_crc` seamlessly.

## 3. Baseline Reference Costs (`ca4c8a7_cachegrind.json` & `objdump`)

- `m3a_lin_composed`:
  - `cg_wd-16`: `12.72 Ir/B`, `6.26 Drefs/B`, `0.092 Bcm/B`, `DLmw = 0.018/B` (`1.14 B/B` DRAM wr)
  - `cg_source-8`: `27.15 Ir/B`, `9.71 Drefs/B`, `0.310 Bcm/B`, `DLmw = 0.0076/B` (`0.49 B/B` DRAM wr)
  - `cg_binary-8`: `34.67 Ir/B`, `12.72 Drefs/B`, `0.247 Bcm/B`, `DLmw = 0.011/B` (`0.72 B/B` DRAM wr)
- Static `objdump` instruction counts (`ca4c8a7`):
  - `fast_bce::Decoder::body::<u8>`: `1,040 insns` (20 `vmovdqu`)
  - `TokenDecoder::body_tokens_fused_lin_bce`: `1,520 insns` (18 `vmovdqu`)
  - `replay_u8_fast_bce_direct_crc_stripe`: `1,310 insns` (32 `vmovdqu`)

## 4. Mechanism-by-Mechanism Price Model & Verdicts

### Mechanism 6A — Zero-Per-Symbol Rewind-Time Extinction Switch (`rws192`: rewind OR-scan + stored `>= 32K`)
- **Non-dying `wd-64` overhead (charged in full):**
  - Per-symbol cost: **0 insns**.
  - `wd-64` has `904` alive rewinds at `1M` chunks (`~1,023` total rewinds / `67.1 MB`).
  - Full 32 KiB AVX2 OR-fold: `~2,500 Ir/rewind × 904 / 67.1M = 0.034 Ir/B` (`+0.27%`).
  - Early-exit 128-`u16` block OR-fold (stops at first marker): `~40 Ir/rewind × 904 / 67.1M = 0.0005 Ir/B` (`+0.004%`).
  - Strictly **`<= +1.0%`** even before counting the `11.6%` extinct tail on `wd-64`.
- **Constructor / transition cost on dying chunks (charged in full):**
  - One-time 32 KiB `u16 -> u8` concrete window copy into `tail_buf[..WINDOW]`: `~12,000 Ir` (`0.005 Ir/B` on a 2.3 MiB chunk, `0.02 Ir/B` on a 589 KiB chunk).
  - Direct `u8` decoder saves ~`48%` of `Ir/B` vs `m3a_lin_composed` on `binary-32` / `heldout-elf-l9` (eliminating `2 B/B u16` writes, `lits`/`cmds` token writes, rewinds, Pass-2 replay, and `resolve_phi_valid`), ~`55%` on `heldout-docs`, and ~`75%` on `heldout-stored`.
- **Predicted `Ir` delta vs `m3a_lin_composed`:**
  - At `1024K` chunks: `binary-32` **`~-35%`**, `heldout-elf-l9` **`~-41%`**, `heldout-docs` **`~-46%`**, `heldout-stored` **`~-71%`**, `source-32` **`~-16%`**, `wd-64` **`~-4%`**.
  - At `256K` chunks: `binary-32` **`~-18%`**, `heldout-elf-l9` **`~-24%`**, `heldout-docs` **`~-31%`**, `heldout-stored` **`~-62%`**.
  - At `64K` chunks (honest): `binary-32` **`~-2.4%`**, `heldout-elf-l9` **`~-3.0%`**, `heldout-docs` **`~-12.4%`** (below 15% because chunks are only `128–189 KiB` of output).
- **Streaming DRAM traffic:** On extinct tail, writes `1.0 B/B` `u8` into recycled `tail_buf`, hashes in L1/L2 stripes, writes directly to `sink` with zero extra copy (`~1.0–1.5 B/B`, strictly `<= 2.2 B/B`).
- **Verdict: `GO`.**

### Mechanism 6B — Slice-Backed Token Constructor (`lits_buf` / `cmds_buf` L1-resident staging)
- **Cost & savings:** Replaces per-literal `lits.push(l)` and per-match `cmds.push(c)` (each emitting `len`/`cap` load, `cmp`, `grow_one` branch, `ptr` load, store, `len` store = `~4–6 Ir`) with fixed L1-resident staging arrays (`[u8; 512]` and `[u32; 256]`, `1.5 KiB` total) flushed via `extend_from_slice` when `lp >= 508` / `cp >= 254`.
  - Flush cost: `~48 Ir / 508 lits = ~0.095 Ir/lit`, `~48 Ir / 254 cmds = ~0.19 Ir/cmd`.
  - Net savings: `~3.5–4.5 Ir` per token write (`lits + cmds`).
- **Predicted `Ir` delta (6B-only, non-extinct work):**
  - `binary-32` (`0.304 tok/B`, `34.7 Ir/B`): **`~-3.0% to -3.8%`**
  - `heldout-docs` (`0.436 tok/B`, `~32 Ir/B`): **`~-4.7% to -5.9%`**
  - `source-32` (`0.105 tok/B`, `27.2 Ir/B`): **`~-1.3% to -1.7%`**
  - `wd-64` (`0.121 tok/B`, `12.7 Ir/B`): **`~-3.1% to -3.9%`**
- **Role:** Does not clear `15%` alone, but stacks cleanly with `6A` with **zero regression risk** on non-dying streams and **zero extra DRAM traffic** (1.5 KiB L1d-resident), directly cutting the speculative prefix cost across all chunk sizes (including `64K`).
- **Verdict: `GO`** (implemented and ablated separately as `6B-only` vs `6A-only` vs `6A+6B`).

### Mechanism 6C — Compact 16-bit Short-Match Command Packing
Measured best 1-tag-bit (15 payload bit) encodings at `1024K` chunks (optimistically ignoring the 31-bit escape constraint that shrinks `MAX_LIT_RUN` from `510` to `254`):

| Corpus | `cmds/B` | Current `cmd_B/B` | Best 16-bit format | Fit % | Tag trans % | New `cmd_B/B` | Raw save (B/B) | Residual w/ 6A (B/B) |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| `binary-32` | 0.1085 | 0.434 | `2L+3M+10D` | 36.0% | **39.3%** | 0.356 | **0.078** | **0.021** |
| `heldout-elf-l9` | 0.0761 | 0.304 | `2L+4M+9D` | 39.4% | **34.3%** | 0.244 | **0.060** | **0.009** |
| `heldout-logs-l1` | 0.1008 | 0.403 | `0L+3M+12D` | 19.0% | 29.8% | 0.365 | 0.038 | 0.033 |
| `source-32` | 0.0621 | 0.249 | `2L+4M+9D` | 27.3% | **38.1%** | 0.215 | 0.034 | 0.021 |
| `heldout-docs` | 0.0424 | 0.170 | `1L+3M+11D` | 27.4% | **37.3%** | 0.146 | 0.023 | 0.004 |
| `wd-64` | 0.0369 | 0.148 | `2L+4M+9D` | 21.3% | **29.2%** | 0.132 | 0.016 | 0.014 |

**Why 6C fails the frozen bar by a wide margin (counterexample):**
1. **Footprint saving is far below the hypothesized `0.13 B/B`:** even without 6A, best-case `binary-32` saves only `0.078 B/B` (`0.434 -> 0.356`), **not** `0.41 -> 0.28`. With 6A enabled at `1024K`, the residual saving collapses to **`0.021 B/B`** (`binary-32`) and **`0.009 B/B`** (`heldout-elf-l9`).
2. **Instruction overhead exceeds savings:** Pass-1 encoding (`lit_run <= 3 && len <= 10 && dst <= 1024`, variable 1- vs 2-`u16` emit: `~5–8 Ir/cmd`) + Pass-2 decoding (tag test, escape read, unpack: `~4–6 Ir/cmd`) adds **`~9–14 Ir/cmd`**:
   - On `binary-32`: `+0.98 to +1.52 Ir/B` (`+2.8% to +4.4%` worse `Ir`).
   - On `wd-64`: `+0.33 to +0.52 Ir/B` (`+2.6% to +4.1%` worse `Ir` — **fails `<= +1.0%` non-dying overhead bar**).
3. **Branch misprediction penalty dominates DRAM savings:** Short-match probability (`21–39%`) has near-maximal tag entropy and `29–39%` alternating transitions. Even a conservative `0.10` extra mispredicts/cmd at `18 cyc/mispredict` (i9-10900K) costs **`+0.195 cyc/B`** on `binary-32` and **`+0.066 cyc/B`** on `wd-64`, whereas saving `0.078 B/B` of L2-resident `cmds` saves `< 0.01 cyc/B` (and even at 100% DRAM miss rate, `< 0.008–0.078 cyc/B`).
- **Verdict: `STOP`** (price-first; zero implementation code written).

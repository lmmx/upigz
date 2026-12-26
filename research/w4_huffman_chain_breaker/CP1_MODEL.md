# Checkpoint 1: Huffman Block-Tree Census & Honest 1T Price Model

**Branch:** `research/w4-huffman-chain-breaker`
**Base:** `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`fast_bce + crc32fast` 1T baseline, `#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`)

## 1. Frozen 1T Price Bar

- Modeled reduction `>= 8%` in deterministic `Ir` OR `>= 10%` in calibrated i9-10900K single-core `cyc/B` (incl. `Bcm * 16.5 cyc` mispredict penalty + Huffman dependency chain + 100% of table-build cost + CRC-32) vs safe `fast_bce + stripe_crc` on **`>= 2` of `{wd-64, source-32, binary-32}`**.
- Worst-case regression `<= +2%` modeled `cyc/B` on ANY calibration or held-out corpus.
- Memory touch `<= +5%` in `D1mr + D1mw` and `DLmr + DLmw`.

## 2. Exact Baseline Anatomy (`fast_bce + crc32fast` 1T, `cg_*` slices)

Measured with Valgrind Cachegrind 3.22 (`--cache-sim=yes --branch-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=16777216,16,64`) and `objdump -d -M intel` on `ca4c8a7`'s `fast_bce::Decoder::body::<u8>`:

| Slice | `Ir/B` | `D1m/B` | `DLm/B` | `Bc/B` | `Bcm/B` | `body` `Ir%` | `body` `Bcm%` | `crc32` `Ir/B` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 5.97 | 0.0439 | 0.0326 | 0.759 | 0.0592 | 86.3% | 90.7% | 0.30 |
| `cg_source-8` | 6.83 | 0.0447 | 0.0209 | 0.833 | 0.0520 | 93.9% | 97.2% | 0.30 |
| `cg_binary-8` | 15.10 | 0.0629 | 0.0289 | 1.861 | 0.1321 | 93.2% | 96.7% | 0.30 |
| `cg_heldout-docs-8` | 9.15 | 0.0562 | 0.0289 | 1.203 | 0.0475 | 90.2% | 92.1% | 0.30 |
| `cg_heldout-elf-l9-8` | 10.46 | 0.0552 | 0.0253 | 1.330 | 0.0751 | 88.7% | 93.9% | 0.30 |
| `cg_heldout-logs-l1-8` | 11.45 | 0.0652 | 0.0237 | 1.407 | 0.0383 | 96.2% | 96.2% | 0.30 |

### Key `objdump` & `Bcm` Findings on Baseline `fast_bce::Decoder::body::<u8>`
1. **Sign-bit dispatch already emitted:** `if e & LIT != 0` (`LIT = 1 << 31`) already compiles to `test r15d, r15d; js ...`.
2. **`bzhi`/`shrx` already emitted:** `extra_fast` already compiles to `bzhi` + `shrx` (zero masks/shifts wasted).
3. **Top `Bcm` lines:**
   - The three `if e & LIT != 0` checks (`L910`, `L915`, `L920`) produce **`56.8%` (`cg_wd-16`), `61.7%` (`cg_source-8`), and `74.5%` (`cg_binary-8`)** of ALL branch mispredicts!
   - Match-path conditional refill `L983: else if (bc & 0xff) < 28 + 11` produces `2.0%` (`cg_wd-16`), `3.0%` (`cg_source-8`), and **`7.8%` (`cg_binary-8`)** of ALL branch mispredicts, AND the fast loop emits redundant `cmp rsi, r12; ja` bounds checks on both refills (`0x64a04`, `0x64af2`) plus a `cmp rsi, 0x120; jb` fallback (`0x64b30`).
   - LZ77 copy checks (`L1003 dst >= 32` + `L1006 len > 32`) produce `17.7%` (`cg_wd-16`), `17.5%` (`cg_source-8`), and `9.5%` (`cg_binary-8`) of ALL mispredicts (orthogonal to Huffman lookup).

## 3. Exact Huffman Block-Tree Census (All 12 Corpora, `data/census.json`)

| Corpus | Split | Blocks | Avg B/blk | `lits%` | `c15` | `2l11%` | `w11/b` | `2l12%` | `w12/b` | `lm11%` | `5A-11` sym sav% | `5C-11` sym sav% |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | cal | 1,876 | 35,767 | 8.4% | 17.50 | **48.3%** | 726.2 | 58.5% | 1,680.1 | 22.4% | **22.58%** | 6.87% |
| `wd-256` | cal | 7,632 | 35,166 | 8.3% | 17.73 | **49.0%** | 707.9 | 58.9% | 1,657.8 | 20.9% | **22.96%** | 6.33% |
| `source-small` | cal | 5 | 169,984 | 6.0% | 9.40 | 0.4% | 20.8 | 3.0% | 108.8 | 15.3% | 0.15% | 9.45% |
| `source-32` | cal | 119 | 301,607 | 4.2% | 11.39 | **0.1%** | 2.3 | 3.2% | 60.1 | 11.2% | **0.03%** | 6.67% |
| `binary-32` | cal | 672 | 50,194 | 19.4% | 6.03 | **0.7%** | 10.9 | 2.1% | 65.2 | 10.5% | **0.46%** | 3.77% |
| `heldout-wd-tail` | hold | 1,962 | 34,194 | 8.5% | 17.72 | **50.4%** | 702.2 | 59.4% | 1,647.9 | 19.8% | **23.55%** | 5.90% |
| `heldout-docs` | hold | 720 | 46,834 | 23.7% | 2.79 | 0.1% | 6.8 | 0.7% | 49.0 | 9.5% | 0.12% | 1.44% |
| `heldout-elf-l9` | hold | 642 | 39,780 | 17.8% | 5.64 | 0.9% | 13.6 | 1.7% | 67.9 | 13.0% | 0.63% | 3.89% |
| `heldout-logs-l1` | hold | 131 | 256,141 | 2.7% | 8.85 | 0.0% | 0.0 | 24.7% | 215.0 | 16.0% | 0.00% | 12.69% |
| `heldout-small-1m` | hold | 18 | 58,254 | 15.3% | 5.83 | 1.3% | 40.9 | 2.6% | 167.7 | 7.5% | 1.00% | 1.80% |
| `heldout-multimember` | hold | 40 | 52,429 | 19.6% | 5.22 | 0.9% | 26.1 | 2.9% | 131.7 | 10.4% | 0.66% | 2.92% |
| `heldout-stored` | hold | 66 | 63,550 | 0.0% | 0.00 | 0.0% | 0.0 | 0.0% | 0.0 | 0.0% | 0.00% | 0.00% |

**Structural discovery:** Wikidata JSON is an extreme outlier (`l1 + l2 <= 11` covers **48.3%–50.4%** of literal lookups and saves **22.6%–23.6%** of all symbols). On every non-JSON corpus (`source-32`, `binary-32`, `heldout-docs`, `heldout-elf-l9`, `heldout-logs-l1`), almost all frequent literals have code lengths 6–8 bits (`6 + 6 = 12 > 11`), so `2-lit` coverage collapses to **`0.0%–0.9%`** at `LB=11` (and only `0.7%–3.2%` at `LB=12`, except `heldout-logs-l1` at `24.7%` where literals are only `2.7%` of output bytes).

## 4. Honest CP1 Price-Model Verdicts (`scripts/cp1_price_model.py`, `data/cp1_price_model.json`)

| Variant | `wd-64` `dIr / dCyc` | `source-32` `dIr / dCyc` | `binary-32` `dIr / dCyc` | Worst `dCyc` | Max `dD1m` | Primary 3 Wins | Verdict |
|---|---:|---:|---:|---:|---:|---:|---|
| **5A (`LB=11`, ungated)** | `-1.74% / -0.76%` | `+0.93% / +0.50%` | `+1.82% / +1.05%` | `+2.20%` (`docs`) | `+0.21%` | **0/3** | **STOP** |
| **5A (`LB=11`, gated `c15>=8`)** | `-1.84% / -0.80%` | `+0.93% / +0.50%` | `+1.86% / +1.07%` | `+2.20%` (`docs`) | `+0.21%` | **0/3** | **STOP** |
| **5A (`LB=12`, ungated, 16 KiB)** | `+1.48% / +1.87%` | `+0.83% / +1.70%` | `+1.89% / +1.90%` | `+3.44%` (`docs`) | `+9.89%` | **0/3** | **STOP** |
| **5B (sign-bit + single-refill match)** | `-2.02% / -1.36%` | `-2.94% / -2.24%` | `-3.26% / -3.77%` | **`+0.00%`** | `+0.00%` | **0/3** | **STOP** |
| **5C (`LB=11`, `lit+len` primary)** | `+0.60% / +1.37%` | `+0.63% / +2.23%` | `+0.60% / +1.94%` | `+3.21%` (`src-s`) | `+0.50%` | **0/3** | **STOP** |
| **5A + 5B (`LB=11`)** | `-3.77% / -2.12%` | `-2.02% / -1.74%` | `-1.43% / -2.72%` | `+0.94%` (`docs`) | `+0.21%` | **0/3** | **STOP** |
| **5A + 5C (`LB=12`, 16 KiB)** | `+2.82% / +3.51%` | `+1.08% / +3.66%` | `+2.04% / +3.55%` | `+4.80%` (`src-s`) | `+9.89%` | **0/3** | **STOP** |

### Zero-Overhead Optimistic Ceiling Check (0 build cost, 0 decode overhead)
Even if table-build cost AND entry-unpack overhead were **literally zero**:
- **5A-11** saves `22.58%` (`wd-64`), **`0.03%` (`source-32`)**, **`0.46%` (`binary-32`)** of Huffman lookups — impossible to clear `>= 2/3`.
- **5A-12** saves `25.61%` (`wd-64`), **`1.24%` (`source-32`)**, **`1.30%` (`binary-32`)** — impossible to clear `>= 2/3`.
- **5B** caps at `-2.02% / -2.94% / -3.26%` `Ir` (`-1.36% / -2.24% / -3.77%` `cyc/B`) because `ca4c8a7` already emits `test/js` and `bzhi/shrx`.
- **5C-11** caps at `-6.87% / -6.67% / -3.77%` of symbol lookups before adding its extra `LIT_LEN` dispatch branch right onto the hottest mispredicted site.

## 5. Checkpoint 2 Plan (Diagnostic Micro-Proofs)

All three variants **STOP** against the frozen 1T price bar. Per Deliverable 2 and the strict honesty mandate, CP2 will build **targeted, `#![forbid(unsafe_code)]`, fully verified diagnostic micro-probes** (5A branchless wild-store `LB=11`, 5B single-refill fused match, and 5C `lit+len` build/dispatch counterexample) to measure exact real `Ir/block`, `Bcm/B`, `D1mr/B`, and `objdump` counts — reconciling modeled vs actual numbers with zero hand-waving.

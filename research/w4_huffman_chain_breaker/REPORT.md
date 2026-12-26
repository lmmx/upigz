# Wave 4 Peer 5 Report: Safe-Rust Huffman Dependency-Chain Breaker (`research/w4_huffman_chain_breaker/`)

**Branch:** `research/w4-huffman-chain-breaker`  
**Base commit:** `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`fast_bce + crc32fast` 1T baseline)  
**Build & safety:** `#![forbid(unsafe_code)]` (zero `unsafe` anywhere in `src/`), `rustflags = ["-C", "target-cpu=x86-64-v3"]`, `codegen-units = 1`, `lto = "fat"`, `debug = "line-tables-only"`.

> **Final Verdict: STOP ALL THREE VARIANTS (5A, 5B, 5C) against the frozen 1T price bar.**  
> Both the CP1 analytical model and CP2/CP3 deterministic Valgrind Cachegrind + `objdump` measurements agree cleanly: none of 5A, 5B, or 5C clears `-8% Ir` or `-10% cyc/B` on `>= 2` of `{wd-64, source-32, binary-32}` while holding worst-case regression `<= +2%`. One orthogonal sub-finding from **Variant 5B** — eliminating `fast_bce.rs:983` (`else if (bc & 0xff) < 28 + 11`) — genuinely cuts branch mispredicts by **`-2.4%` to `-8.6%`** on 5/6 slices (`-92,623 Bcm` on `cg_binary-8`) and is recommended for a 3-step-preserving BCE pass rather than a 2-step Huffman redesign.

> **Environment caveat (indicative only):** All wall-clock timings in Section 6 were captured on a shared cloud VM (`Intel(R) Xeon(R) CPU @ 2.30GHz`, 4 vCPU, no hardware PMU) and are **indicative sanity checks only**, never physical acceptance evidence. Acceptance decisions use deterministic `objdump`, Valgrind Cachegrind 3.22 (`--cache-sim=yes --branch-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=16777216,16,64`), and calibrated i9-10900K modeled `cyc/B` (`Bcm * 16.5 cyc` + Huffman chain + table build + CRC-32).

---

## 1. Frozen 1T Price Bar & Baseline Anatomy

**Frozen bar vs safe `fast_bce + crc32fast` 1T:**
1. Modeled reduction `>= 8%` in deterministic `Ir` OR `>= 10%` in calibrated i9-10900K single-core `cyc/B` on **`>= 2` of `{wd-64, source-32, binary-32}`**.
2. Worst-case regression `<= +2%` modeled `cyc/B` on ANY calibration or held-out corpus.
3. Memory touch `<= +5%` in `D1mr + D1mw` and `DLmr + DLmw`.

**Baseline `ca4c8a7` `fast_bce::Decoder::body::<u8>` findings (`objdump` + Cachegrind):**
- `e & LIT != 0` (`LIT = 1 << 31`) **already** compiles to `test r15d, r15d; js ...`.
- `extra_fast` **already** compiles to clean `bzhi` + `shrx`.
- The three `if e & LIT != 0` checks (`L910`, `L915`, `L920`) produce **`56.8%` (`cg_wd-16`), `61.7%` (`cg_source-8`), and `74.5%` (`cg_binary-8`)** of all branch mispredicts.
- Match-path conditional refill `L983: else if (bc & 0xff) < 28 + 11` produces **`2.0%` (`cg_wd-16`), `3.0%` (`cg_source-8`), and `7.8%` (`cg_binary-8`)** of all branch mispredicts, alongside redundant refill bounds checks (`0x64a04`, `0x64af2`) and a `cmp rsi, 0x120; jb` fallback (`0x64b30`).
- `crc32fast::specialized::pclmulqdq::calculate` is a constant **`0.30 Ir/B`**, **`0.0000 Bcm/B`** across all 6 slices.

---

## 2. Huffman Block-Tree Census (`data/census.json`, All 12 Corpora)

| Corpus | Split | Blocks | Avg B/blk | `lits%` | `c15` | `2l11%` | `w11/b` | `2l12%` | `lm11%` | `5A-11` sym sav% | `5C-11` sym sav% |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | cal | 1,876 | 35,767 | 8.4% | 17.50 | **48.3%** | 726.2 | 58.5% | 22.4% | **22.58%** | 6.87% |
| `wd-256` | cal | 7,632 | 35,166 | 8.3% | 17.73 | **49.0%** | 707.9 | 58.9% | 20.9% | **22.96%** | 6.33% |
| `source-small` | cal | 5 | 169,984 | 6.0% | 9.40 | 0.4% | 20.8 | 3.0% | 15.3% | 0.15% | 9.45% |
| `source-32` | cal | 119 | 301,607 | 4.2% | 11.39 | **0.1%** | 2.3 | 3.2% | 11.2% | **0.03%** | 6.67% |
| `binary-32` | cal | 672 | 50,194 | 19.4% | 6.03 | **0.7%** | 10.9 | 2.1% | 10.5% | **0.46%** | 3.77% |
| `heldout-wd-tail` | hold | 1,962 | 34,194 | 8.5% | 17.72 | **50.4%** | 702.2 | 59.4% | 19.8% | **23.55%** | 5.90% |
| `heldout-docs` | hold | 720 | 46,834 | 23.7% | 2.79 | 0.1% | 6.8 | 0.7% | 9.5% | 0.12% | 1.44% |
| `heldout-elf-l9` | hold | 642 | 39,780 | 17.8% | 5.64 | 0.9% | 13.6 | 1.7% | 13.0% | 0.63% | 3.89% |
| `heldout-logs-l1` | hold | 131 | 256,141 | 2.7% | 8.85 | 0.0% | 0.0 | 24.7% | 16.0% | 0.00% | 12.69% |
| `heldout-small-1m` | hold | 18 | 58,254 | 15.3% | 5.83 | 1.3% | 40.9 | 2.6% | 7.5% | 1.00% | 1.80% |
| `heldout-multimember` | hold | 40 | 52,429 | 19.6% | 5.22 | 0.9% | 26.1 | 2.9% | 10.4% | 0.66% | 2.92% |
| `heldout-stored` | hold | 66 | 63,550 | 0.0% | 0.00 | 0.0% | 0.0 | 0.0% | 0.0% | 0.00% | 0.00% |

**Why 5A cannot clear `>= 2/3` of `{wd-64, source-32, binary-32}` even with zero overhead:**  
Wikidata JSON has extreme symbol skew (`48.3%–50.4%` of literal lookups satisfy `l1 + l2 <= 11`). On `source-32`, `binary-32`, `heldout-docs`, `heldout-elf-l9`, and `heldout-logs-l1`, most literals have code lengths 6–8 bits (`6 + 6 = 12 > 11`), collapsing `2-lit` coverage to **`0.0%–0.9%`** at `LB=11` (and only `0.7%–3.2%` at `LB=12`, doubling the lit table to 16 KiB = half of 32 KiB L1d).

---

## 3. Verification Gate (`data/verify.txt`, All 5 Arms, `#![forbid(unsafe_code)]`)

All diagnostic implementations (`v5a_ungated`, `v5a_k8`, `v5b`, `v5c`) plus the `fast_bce_crc_1t` baseline passed 100%:
- **Adversarial suite:** `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`
- **Spectest (levels `0..=10`, `< 32 KiB`, stored/fixed/dynamic, overlaps `dist=1..=12 len=258`):** `SPECTEST_SUMMARY streams=612 checks=3060 failures=0`
- **RFC 1952 invalid-stream & boundary parity** (empty input, `FHCRC`, `FEXTRA`/`FNAME`/`FCOMMENT`, trailing garbage, bad CRC/ISIZE, truncations incl. `gz.len()-1`, `limit <= OUT_MARGIN (322)`, `hlit > 286`, `hdist > 30`): `RFC1952_INVALID_SUMMARY checks=70 failures=0`
- **All 12 calibration + held-out corpora (byte-exact + CRC-32 + ISIZE mod 2³²):** `CORPUS_SUMMARY corpora=12 checks=60 status=PASS`
- **Safety:** `grep -rn '\bunsafe\b' src/` matches doc comment line 4 of `src/lib.rs` only (`0` unsafe blocks/fns).

---

## 4. `objdump` Summary (`data/objdump_stats.json`, `-C target-cpu=x86-64-v3`)

| Function | `insns` | `panics` | `vmovdqu` | `bzhi` | `shrx` | `cmov` | `test/js` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `fast_bce::Decoder::body::<u8>` | 1,099 | 23 | 20 | 8 | 15 | 16 | 12 |
| `v5a::DecoderV5a<true>::body` *(merged w/ `<false>`)* | 1,122 | 27 | 20 | 8 | 15 | 16 | 10 |
| `v5b::DecoderV5b::body` | **1,043** | 23 | 20 | 8 | **14** | 16 | **9** |
| `v5c::DecoderV5c::body` | 1,125 | 25 | 20 | 8 | 15 | 16 | 10 |

---

## 5. Deterministic Cachegrind Matrix & CP1→CP3 Reconciliation (`data/cachegrind_matrix.json`, `data/reconciliation.json`)

Exact i9-10900K L1 geometry (`I1=32768,8,64`, `D1=32768,8,64`, `LL=16777216,16,64`, `--cache-sim=yes --branch-sim=yes`).

| Slice | Arm | Pred `dIr%` | Actual `dIr%` | Actual `dBcm%` | Actual `dD1m%` | Actual `dDLm%` | Pred `dCyc%` | Actual `dCyc%` |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | `v5a_ungated` | `-1.74%` | `+4.79%` | `+5.72%` | `+1.90%` | `-0.00%` | `-0.76%` | `+3.56%` |
| `cg_wd-16` | `v5a_k8` | `-1.84%` | `+4.79%` | `+6.07%` | `+1.90%` | `+0.00%` | `-0.80%` | `+3.63%` |
| `cg_wd-16` | `v5b` | `-2.02%` | `+1.78%` | **`-2.39%`** | `+0.07%` | `-0.02%` | `-1.36%` | `+0.31%` |
| `cg_wd-16` | `v5c` | `+0.60%` | `+7.49%` | `+17.20%` | `+1.46%` | `-0.00%` | `+1.37%` | `+7.09%` |
| `cg_source-8` | `v5a_ungated` | `+0.93%` | `+4.24%` | `+0.60%` | `+0.34%` | `+0.00%` | `+0.50%` | `+2.44%` |
| `cg_source-8` | `v5a_k8` | `+0.93%` | `+4.24%` | `+0.58%` | `+0.34%` | `+0.00%` | `+0.50%` | `+2.43%` |
| `cg_source-8` | `v5b` | `-2.94%` | **`-3.67%`** | **`-3.25%`** | `-0.11%` | `+0.00%` | `-2.24%` | **`-2.60%`** |
| `cg_source-8` | `v5c` | `+0.63%` | `+7.03%` | `+2.79%` | `+0.20%` | `+0.00%` | `+2.23%` | `+4.34%` |
| `cg_binary-8` | `v5a_ungated` | `+1.82%` | `+8.64%` | `+0.49%` | `+0.94%` | `+0.00%` | `+1.05%` | `+5.20%` |
| `cg_binary-8` | `v5a_k8` | `+1.86%` | `+8.47%` | `+0.39%` | `+0.94%` | `+0.00%` | `+1.07%` | `+5.08%` |
| `cg_binary-8` | `v5b` | `-3.26%` | **`-0.62%`** | **`-8.56%`** | `-0.00%` | `+0.00%` | `-3.77%` | **`-2.37%`** |
| `cg_binary-8` | `v5c` | `+0.60%` | `+7.28%` | `+8.78%` | `+0.73%` | `+0.00%` | `+1.94%` | `+6.35%` |
| `cg_heldout-docs-8` | `v5a_ungated` | `+3.85%` | `+17.35%` | `+0.82%` | `+0.77%` | `-0.00%` | `+2.20%` | `+10.23%` |
| `cg_heldout-docs-8` | `v5a_k8` | `+3.86%` | `+17.24%` | `+0.46%` | `+0.77%` | `+0.00%` | `+2.20%` | `+10.11%` |
| `cg_heldout-docs-8` | `v5b` | `-1.58%` | `+7.92%` | **`-3.40%`** | `+0.09%` | `+0.00%` | `-1.26%` | `+4.13%` |
| `cg_heldout-docs-8` | `v5c` | `+0.41%` | `+6.72%` | `+3.27%` | `+0.68%` | `-0.00%` | `+1.29%` | `+4.41%` |
| `cg_heldout-elf-l9-8` | `v5a_ungated` | `+2.38%` | `+11.66%` | `+0.83%` | `+1.01%` | `-0.00%` | `+1.36%` | `+7.00%` |
| `cg_heldout-elf-l9-8` | `v5a_k8` | `+2.48%` | `+11.25%` | `+0.54%` | `+1.00%` | `-0.00%` | `+1.42%` | `+6.71%` |
| `cg_heldout-elf-l9-8` | `v5b` | `-3.33%` | `+2.08%` | **`-7.81%`** | `+0.12%` | `-0.00%` | `-3.81%` | **`-0.26%`** |
| `cg_heldout-elf-l9-8` | `v5c` | `+0.53%` | `+6.61%` | `+9.01%` | `+0.99%` | `-0.00%` | `+1.92%` | `+5.63%` |
| `cg_heldout-logs-l1-8` | `v5a_ungated` | `+0.35%` | `+2.33%` | `+0.31%` | `+0.58%` | `+0.00%` | `+0.23%` | `+1.61%` |
| `cg_heldout-logs-l1-8` | `v5a_k8` | `+0.35%` | `+2.33%` | `+0.34%` | `+0.43%` | `-0.00%` | `+0.23%` | `+1.60%` |
| `cg_heldout-logs-l1-8` | `v5b` | `-2.65%` | **`-5.28%`** | `+1.07%` | `-0.05%` | `-0.00%` | `-2.49%` | **`-3.32%`** |
| `cg_heldout-logs-l1-8` | `v5c` | `+0.25%` | `+6.61%` | **`-14.05%`** | `+0.85%` | `-0.00%` | `+2.37%` | `+2.97%` |

### Exact Counterexamples & Reconciliation (Why CP1 Was Right — and Even Slightly Optimistic for 5A/5C)

1. **5A (`v5a_ungated` & `v5a_k8`) — Build cost + serialized `o += adv`:**  
   Branchless wild-store *did* eliminate W2's `+68%` `LIT2_BIT` mispredict (`body Bcm` only `+1.2%` on `cg_wd-16` vs W2's `+68%`). However, exact function-level attribution on `cg_wd-16` proves:
   - `body Ir`: `86.29M` vs `87.15M` baseline (**only `-1.0%`** despite `48.3%` 2-lit hit rate, because extracting `(e >> 15) as u16` + `(e >> 8) & 3` and serializing `o += adv` across `e0, e1, e2` ate nearly the entire lookup saving).
   - **Direct short-code table build (`decode`):** `13.19M Ir` vs `6.98M Ir` baseline (**`1.89×`**, `+6.22M Ir`), `120.4k Bcm` vs `68.2k Bcm` (**`1.76×`**, `+52.2k` strided-loop mispredicts), and `15.8k D1mw` vs `9.5k` (**`1.66×`**). CP1 modeled `+4.3k Ir/blk` without the `+116 Bcm/blk` strided-fill loop mispredicts; actual was `+13.8k Ir/blk`!
   - On `cg_heldout-docs-8` (`23.7%` literals, `0.1%` 2-lit), `wild_store2` overhead penalized every single literal: **`+17.35% Ir/B`, `+10.23% cyc/B`**.
2. **5C (`v5c`) — Dispatch `Bcm` explosion:**  
   Testing `e & LIT_LEN != 0` on the hottest non-`LIT` branch site added **`+17.20% Bcm` on `cg_wd-16`**, **`+8.78%` on `cg_binary-8`**, and **`+9.01%` on `cg_heldout-elf-l9-8`**, plus `1.43×` table-build `Ir` on `cg_wd-16`. *(Only `heldout-logs-l1-8` cut `Bcm` by `-14.05%`, where `lit_run == 0` is `82.6%` and `lit_run == 1` is `11.7%`, yet still regressed `+6.61% Ir/B`.)*
3. **5B (`v5b`) — Genuine `Bcm` win, penalized by 2-step literal loop on `docs`:**  
   Exact table-build cost was **`1.00×–1.01×`** (zero delta). Eliminating `fast_bce.rs:983` cut `Bcm` by **`-8.56%` (`cg_binary-8`, `-92.6k` body mispredicts)** and **`-7.81%` (`cg_heldout-elf-l9-8`)**, improving modeled `cyc/B` on 4/6 slices (`-2.60%` `source-8`, `-2.37%` `binary-8`, `-0.26%` `elf-l9-8`, `-3.32%` `logs-l1-8`). CP1 didn't charge the 2-step literal refill penalty on `docs` (`63.5%` 3-step fulls!), which turned `docs-8` from predicted `-1.58% Ir` to actual **`+7.92% Ir` (`+4.13% cyc/B`)**.

---

## 6. Indicative Cloud VM Shuffled Paired A/B (`data/bench_ab.csv`, `data/bench_summary.json`)

11 rounds, `round 0` dropped, log-scale GM, two-sided 95% Student's t-CI (`df = 9`). Ratio `< 1.00` means faster than `fast_bce_crc_1t`. **Indicative only.**

| Corpus | `base` ms | `v5a_ungated` `[95% CI]` | `v5a_k8` `[95% CI]` | `v5b` `[95% CI]` | `v5c` `[95% CI]` |
|---|---:|---|---|---|---|
| `wd-64` | 98.87 | `1.0451 [1.0004, 1.0918]` | `1.0325 [0.9760, 1.0923]` | `1.0946 [1.0564, 1.1342]` | `1.1213 [1.0426, 1.2061]` |
| `source-32` | 56.09 | `1.0840 [1.0473, 1.1220]` | `1.1015 [1.0192, 1.1904]` | `1.0907 [1.0519, 1.1310]` | `1.1059 [1.0327, 1.1844]` |
| `binary-32` | 126.88 | `1.0681 [1.0077, 1.1321]` | `1.0944 [1.0047, 1.1920]` | `1.0800 [0.9821, 1.1878]` | `1.1648 [1.0089, 1.3448]` |
| `heldout-docs` | 64.09 | `1.0017 [0.9674, 1.0373]` | `1.0340 [0.9837, 1.0869]` | `1.0365 [1.0041, 1.0699]` | `1.0654 [0.9897, 1.1470]` |
| `heldout-elf-l9` | 67.93 | `1.0195 [0.9471, 1.0974]` | `1.0051 [0.9527, 1.0603]` | `1.0128 [0.9638, 1.0643]` | `1.0209 [0.9726, 1.0716]` |
| `heldout-logs-l1` | 66.87 | `1.0395 [0.8985, 1.2027]` | `1.1558 [1.0541, 1.2674]` | `1.1610 [0.9467, 1.4239]` | `1.1530 [0.9860, 1.3483]` |

Indicative wall-clock timings agree with the deterministic STOP verdict (`0/24` cells `< 1.00`).

---

## 7. Recommendation for Integration with Peer 4 (BCE Lane)

Do **not** integrate 5A, 5B (2-step), or 5C into the safe-Rust decode pipeline:
- **5A** (`2-lit` wild-store) only helps heavily skewed JSON-like streams in theory and still loses net `Ir`/`Bcm` once direct table-build cost (`1.89×` on `wd-16`) and serialized `o += adv` are charged.
- **5C** (`lit+len`) destroys branch prediction (`+8.8%..+17.2%` `Bcm`) on the hottest dispatch site.
- **Actionable takeaway for Peer 4's BCE work:** Keep `fast_bce`'s **3-step** literal loop, and apply **only** the surgical match-path cleanups our `objdump` and Cachegrind attribution isolated:
  1. Eliminate `fast_bce.rs:983` (`else if (bc & 0xff) < 28 + 11`, **`-92.6k Bcm` / `-8.6%` on `cg_binary-8`**, **`-7.8%` on `cg_heldout-elf-l9-8`**) when combined with a 3-step-safe refill invariant (e.g., refill after `len_extra` only when entering match, OR hoist `bc < 44` check out of the `dist` critical path).
  2. Eliminate the two redundant `cmp rsi, r12; ja` refill bounds checks (`0x64a04`, `0x64af2`) and the cold `cmp rsi, 0x120; jb` fallback (`0x64b30`) inside the fast loop.
  3. Focus future `Bcm` reduction on the real dominant sites in `fast_bce`: `L910/L915/L920` (`57%–75%` of all `Bcm`) and `L1003/L1006` (`dst >= 32` / `len > 32`, `10%–18%` of all `Bcm`).

---

## 8. Reproduction

```bash
CARGO_TARGET_DIR=/tmp/w4-targets/huffman-chain-breaker UPIGZ_CORPORA=/path/to/upigz-w4-corpora \
  cargo run --release -- census data/census.json
CARGO_TARGET_DIR=/tmp/w4-targets/huffman-chain-breaker UPIGZ_CORPORA=/path/to/upigz-w4-corpora \
  cargo run --release -- verify
UPIGZ_CORPORA=/path/to/upigz-w4-corpora python3 scripts/run_cg_and_objdump.py
UPIGZ_CORPORA=/path/to/upigz-w4-corpora \
  /tmp/w4-targets/huffman-chain-breaker/release/w4_huffman_chain_breaker bench 11 data/bench_ab.csv
```

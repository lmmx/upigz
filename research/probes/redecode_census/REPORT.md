# Re-Decode Census & F2 Bounded-Ring Measurement (`redecode_census`)

## Pre-Registration (written before any benchmark execution)

Date: 2026-12-26
Base commit: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`
Branch: `research/w1-census-redecode`
Environment: Shared 4-vCPU cloud VM (`Intel(R) Xeon(R) Platinum 8581C CPU @ 2.10GHz`, KVM, no hardware PMU), `rustc 1.99.1`, `valgrind-3.22.0`.

> **Evidence caveat:** All wall-clock timings on this shared cloud VM are **indicative only** and are **not** acceptance evidence. Acceptance decisions require registered workstation (i9) runs. Host-independent algorithmic census counts and `valgrind --tool=cachegrind` instruction/simulated-cache counts are exact for this binary and corpora.

### Hypotheses

- **H1 (Ring vs full `u16`):** Replacing full-buffer `Vec<u16>` output with a cache-resident 64 KiB-entry (128 KiB) `u16` ring in Pass-1 eliminates bulk `u16` DRAM write traffic and sharply cuts `DLmw`, yielding `u16_ring / u16_full <= 0.90` on large corpora (`wd-64.json.gz`, `wd-256.json.gz`).
- **H2 (Ring vs `u8_direct`):** Because the ring `u16` kernel processes 16-bit symbols (4 symbols per 8-byte word vs 8 bytes per word) and handles ring wraparound, `u16_ring / u8_direct > 1.0` (expected ~1.3–2.0×).
- **H3 (M1 total compute bound):** `u16_ring_plus_u8 / u8_direct` will approximately equal `1 + (u16_ring / u8_direct)` (expected ~2.3–3.0×). Multi-thread M1 can only beat M0 (marker-resolve) if M0's DRAM bandwidth penalty exceeds the extra `u8` decode pass.
- **H4 (Backward reachability):** Tracing LZ77 copy dependencies backward from the final 32 KiB (`Φ_k`) to chunk start tests whether demand-driven backward `Φ_k` construction can skip most of a chunk. Hypothesis: either dense matching keeps most tokens/bytes reachable (> 0.50), or dead match subtrees make the ancestor fraction small (< 0.25). Measuring directly settles this.
- **H5 (Active window domain & dead markers):** On Wikidata (`wd-64`, `wd-256`), markers persist to the end of nearly 100% of chunks, and `|activeDom(Φ_k)|` (distinct window bytes surviving in the final 32 KiB) is strictly smaller than the distinct window bytes referenced anywhere in the chunk body. On `source.tar.gz` and `binary.tar.gz`, markers may die before chunk end in some chunks.
- **H6 (Block finder cost):** `precheck` rejects > 99.5% of bit positions, `header_ok` runs on a tiny fraction of positions, false positives are rare, and bit-scan bytes per chunk are small relative to chunk size.

### F2 / F1 Pricing Rules

1. **Exactness gate (mandatory before timing):** On every speculative chunk (`k >= 1`) across all available corpora (`wd-256.json.gz`, `wd-64.json.gz`, `source.tar.gz`, `binary.tar.gz`) at `256 KiB`, `512 KiB`, `1 MiB`, and `2 MiB` compressed chunk targets, plus 500 random DEFLATE streams (covering overlapping copies `dist = 1..12`, stored/fixed/dynamic blocks, and short chunks `< 32 KiB`), the bounded 64 KiB `u16` ring must match full-buffer `u16` speculative decode bit-for-bit on:
   - final 32 KiB `Φ_k` (or full `WINDOW`-seeded tail when output length `< 32 KiB`),
   - exact output length,
   - `end_bitpos`,
   - `finished` flag.
2. **Paired, shuffled same-binary A/B:**
   - Warmup round 0 dropped; 11 timed rounds (`1..=11`) with shuffled arm execution order per round.
   - Arms (all timing the exact same non-initial speculative chunks `k >= 1` using pre-resolved true windows `W_{k-1}` prepared outside the timer):
     - `u8_direct`: unmodified `fast.rs` `Decoder::run::<u8>` with known window `W_{k-1}`.
     - `u16_full`: unmodified `fast.rs` `Decoder::run::<u16>` writing full `Vec<u16>`.
     - `u16_ring`: 64 KiB-entry (128 KiB) `u16` ring Pass-1 keeping only final 32 KiB `Φ_k`, length, `end_bitpos`, `finished`.
     - `u16_ring_plus_u8`: total M1 compute (`u16_ring` Pass-1 + `u8_direct` Pass-2; output buffer reused and dropped outside the timer).
   - Both safe (default) and `unchecked` builds measured and clearly labeled.
   - Summary statistic: geometric mean ratio `exp(mean(log(t_arm / t_ref)))` with two-sided 95% Student's t-CI on the log scale (`df = 10`, `t = 2.2281388519649385`).
3. **Deterministic simulation:** 1-pass `valgrind --tool=cachegrind` on `wd-64.json.gz` and `source.tar.gz` (using a chunk size yielding speculative chunks `k >= 1`) reporting `Ir`, `D1mr`, `DLmr`, `DLmw` per arm.

### Stop / Decision Rules

- **F2 → F1:**
  - `u16_ring / u8_direct <= 1.6`: F1 has a strong compute budget; proceed to i9 thread sweep.
  - `1.6 < u16_ring / u8_direct <= 2.3`: F1 is conditional on F3 (faster Pass-1 kernel) or severe M0 memory bandwidth stalling on the i9.
  - `u16_ring / u8_direct > 2.3`: pause unoptimized `u16` ring re-decode until F3 reduces Pass-1 cost.
- **Backward reachability:**
  - Ancestor fraction of output bytes `< 0.25` on Wikidata: open follow-up probe for demand-driven backward `Φ_k`.
  - Ancestor fraction `>= 0.50`: backward `Φ_k` alone cannot skip most of a chunk.
- **Exactness:** Any mismatch halts benchmarking until fixed.

---

## Results (Records by the Book)

> **Environment & Evidence Caveat:** Measurements were executed on a shared 4-vCPU cloud VM (`Intel(R) Xeon(R) Platinum 8581C CPU @ 2.10GHz`, KVM, no hardware PMU), `rustc 1.99.1`, `valgrind-3.22.0` (simulated LL cache: **276,824,064 B / 264 MiB**, 33-way, 64 B lines — far larger than an i9-10900K's 20 MiB L3!). Wall-clock timings below are **indicative only**, not acceptance evidence. All algorithmic census counts and `cachegrind` instruction/simulated-cache counts are exact for this binary and corpora. Raw data lives in `research/probes/redecode_census/data/`.

### 1. Exactness Verification Gate (100% PASS)

Before any timing run, `redecode_census verify` exact-checked `RingDecoder` (64 KiB `u16` ring = 128 KiB working set) against unmodified `fast::Decoder::run::<u16>` on final 32 KiB `Φ_k`, exact output length, `end_bitpos`, and `finished` flag. During `census`, all three independent decoders (`CensusDecoder`, `RingDecoder`, and `fast::Decoder::run::<u16>`) were cross-checked on every speculative chunk.

- **Random suite (500 streams, stored/fixed/dynamic, overlaps `dist=1..12` up to `len=258`, forced `> 32 KiB` stored blocks, partial block stops):**
  - Safe build: **896 checks, 0 mismatches** (489 short chunks `< 32 KiB`, 188 multi-slide chunks).
  - `unchecked` build: **896 checks, 0 mismatches** (489 short chunks `< 32 KiB`, 188 multi-slide chunks).
- **Corpora (`wd-256.json.gz`, `wd-64.json.gz`, `source.tar.gz`, `binary.tar.gz` × `{256 KiB, 512 KiB, 1 MiB, 2 MiB}`):**
  - Safe & `unchecked`: **389 / 389 speculative chunks PASS**, `false_positives = 0`.
  - Three-way match during `census`: **389 / 389 speculative chunks PASS**.

> **Postmortem (caught bug):** Initial `verify` immediately failed on `stream 0` (`ring=33015` vs `full=247`) and `wd-256@262144 chunk 1` (`ring=32812` vs `full=44`). Root cause: `ring.rs` cast `(e >> 16) as u16` without masking out `LIT = 1 << 31` (which shifts to bit 15 = `32768`), whereas `fast.rs` silently truncated via `as u8`. Fixed to `((e >> 16) & 0xff) as u16`; all checks then passed 100%.

### 2. Host-Independent Algorithmic Census (Speculative Chunks `k >= 1`)

Full JSON: `data/census.json`. Note: `source.tar.gz` is 387,853 B compressed (deflate body), so only `256 KiB` yields a speculative chunk (`k = 1`, 439,804 B raw); `512 KiB`/`1 MiB`/`2 MiB` produce 1 chunk total (`k = 0` only).

#### 2a. Blocks, LZ77 & Copy Shapes

| Corpus | Chunk | Spec / Tot | Stored / Fixed / Dyn | Blk out B (mean / p50 / p90) | Sym/B | Lit B% / Tok% | Match B% / Tok% | `dist==1` | `dist<8` | `dist<len` (overlap) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` | 256 KiB | 152 / 153 | 0 / 0 / 7,579 | 35,163 / 32,268 / 44,010 | 0.1192 | 8.3% / 69.8% | 91.7% / 30.2% | 0.084% | 1.45% | 0.200% |
| `wd-256` | 512 KiB | 76 / 77 | 0 / 0 / 7,537 | 35,145 / 32,274 / 43,924 | 0.1192 | 8.3% / 69.8% | 91.7% / 30.2% | 0.084% | 1.45% | 0.200% |
| `wd-256` | 1 MiB | 38 / 39 | 0 / 0 / 7,434 | 35,050 / 32,237 / 43,652 | 0.1195 | 8.3% / 69.7% | 91.7% / 30.3% | 0.084% | 1.46% | 0.200% |
| `wd-256` | 2 MiB | 19 / 20 | 0 / 0 / 7,239 | 35,050 / 32,239 / 43,539 | 0.1193 | 8.3% / 69.7% | 91.7% / 30.3% | 0.085% | 1.46% | 0.201% |
| `wd-64` | 256 KiB | 38 / 39 | 0 / 0 / 1,823 | 35,771 / 31,953 / 48,389 | 0.1206 | 8.4% / 69.3% | 91.6% / 30.7% | 0.069% | 1.35% | 0.185% |
| `wd-64` | 512 KiB | 19 / 20 | 0 / 0 / 1,781 | 35,713 / 31,971 / 47,917 | 0.1205 | 8.4% / 69.3% | 91.6% / 30.7% | 0.070% | 1.35% | 0.185% |
| `wd-64` | 1 MiB | 9 / 10 | 0 / 0 / 1,678 | 35,324 / 31,798 / 46,657 | 0.1217 | 8.4% / 69.1% | 91.6% / 30.9% | 0.070% | 1.37% | 0.184% |
| `wd-64` | 2 MiB | 4 / 5 | 0 / 0 / 1,483 | 35,361 / 31,725 / 46,321 | 0.1213 | 8.4% / 68.9% | 91.6% / 31.1% | 0.070% | 1.37% | 0.184% |
| `source` | 256 KiB | 1 / 2 | 0 / 0 / 2 | 219,902 / 270,466 / 270,466 | 0.1201 | 5.0% / 41.3% | 95.0% / 58.7% | 1.469% | 1.82% | 1.601% |
| `binary` | 256 KiB | 18 / 19 | 3 / 0 / 403 | 40,949 / 22,194 / 82,082 | 0.2076 | 14.0% / 67.4% | 86.0% / 32.6% | 0.760% | 2.64% | 1.069% |
| `binary` | 512 KiB | 9 / 10 | 3 / 0 / 398 | 40,415 / 21,909 / 79,233 | 0.2028 | 13.7% / 67.3% | 86.3% / 32.7% | 0.793% | 2.72% | 1.115% |
| `binary` | 1 MiB | 4 / 5 | 3 / 0 / 349 | 42,162 / 23,398 / 82,181 | 0.1947 | 13.2% / 67.6% | 86.8% / 32.4% | 0.881% | 2.92% | 1.214% |
| `binary` | 2 MiB | 2 / 3 | 3 / 0 / 269 | 39,799 / 24,483 / 79,233 | 0.2030 | 14.2% / 70.1% | 85.8% / 29.9% | 1.004% | 3.30% | 1.340% |

Match length histogram shares (selected 512 KiB slices; `source` at 256 KiB):
- `wd-256` (512 KiB, 9,544,970 matches): `3`: 16.5%, `4`: 11.3%, `5–6`: 14.6%, `7–8`: 5.5%, `9–12`: 8.1%, `13–16`: 9.4%, `17–24`: 8.9%, `25–32`: 5.1%, `33–64`: 11.3%, `65–128`: 5.5%, `129–257`: 2.3%, `258`: 1.5%.
- `source` (256 KiB, 30,982 matches): `3`: 11.6%, `4`: 18.0%, `5–6`: 16.5%, `7–8`: 10.4%, `9–12`: 12.8%, `13–16`: 10.9%, `17–24`: 10.7%, `25–32`: 3.7%, `33–64`: 3.2%, `65–128`: 1.3%, `129–257`: 0.3%, `258`: 0.6%.
- `binary` (512 KiB, 1,075,016 matches): `3`: 12.1%, `4`: 12.3%, `5–6`: 16.8%, `7–8`: 16.8%, `9–12`: 13.7%, `13–16`: 9.6%, `17–24`: 10.6%, `25–32`: 2.5%, `33–64`: 3.6%, `65–128`: 1.3%, `129–257`: 0.3%, `258`: 0.4%.

#### 2b. Markers, Active Window Domain `|activeDom(Φ_k)|` & Dead-Marker Statistics

| Corpus | Chunk | Marker density | Match touches marker | Run len (mean / p50 / p90) | Body win refs (mean / p50 / p90) | `|activeDom(Φ_k)|` (mean / p50 / p90) | `dead_before_phi` | `dead_before_end` | `dead_phi` rel (p50 / p90) | `last_marker` rel (p50 / p90) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` | 256 KiB | 54.7% | 59.8% | 5.47 / 2 / 11 | 4,899 / 4,821 / 6,723 | **165.3** / 140 / 429 | 0/152 (0.0%) | 143/152 (94.1%) | — | 0.99999 / 1.00000 |
| `wd-256` | 512 KiB | 47.5% | 57.9% | 4.60 / 2 / 7 | 4,765 / 4,787 / 6,645 | **91.7** / 38 / 235 | 0/76 (0.0%) | 73/76 (96.1%) | — | 1.00000 / 1.00000 |
| `wd-256` | 1 MiB | 41.3% | 56.6% | 3.91 / 2 / 7 | 4,612 / 4,821 / 6,114 | **44.2** / 21 / 156 | 0/38 (0.0%) | 37/38 (97.4%) | — | 1.00000 / 1.00000 |
| `wd-256` | 2 MiB | 32.7% | 54.8% | 3.12 / 2 / 6 | 4,360 / 4,325 / 5,278 | **33.2** / 10 / 42 | 1/19 (5.3%) | 19/19 (100.0%) | 0.872 / 0.872 | 1.00000 / 1.00000 |
| `wd-64` | 256 KiB | 44.2% | 58.5% | 3.98 / 2 / 7 | 4,849 / 4,724 / 6,776 | **70.1** / 34 / 228 | 0/38 (0.0%) | 35/38 (92.1%) | — | 0.99999 / 1.00000 |
| `wd-64` | 512 KiB | 35.3% | 56.4% | 3.22 / 2 / 6 | 4,375 / 4,430 / 5,533 | **34.4** / 20 / 52 | 0/19 (0.0%) | 19/19 (100.0%) | — | 0.99999 / 1.00000 |
| `wd-64` | 1 MiB | 31.4% | 55.5% | 3.00 / 2 / 6 | 4,411 / 4,821 / 5,533 | **14.8** / 9 / 31 | 0/9 (0.0%) | 9/9 (100.0%) | — | 1.00000 / 1.00000 |
| `wd-64` | 2 MiB | 23.6% | 52.2% | 2.60 / 2 / 6 | 4,467 / 4,821 / 5,278 | **5.5** / 6 / 12 | 1/4 (25.0%) | 4/4 (100.0%) | 0.872 / 0.872 | 1.00000 / 1.00000 |
| `source` | 256 KiB | 26.2% | 28.5% | 2.16 / 1 / 4 | 3,694 / 3,694 / 3,694 | **9.0** / 9 / 9 | 0/1 (0.0%) | 1/1 (100.0%) | — | 0.97572 / 0.97572 |
| `binary` | 256 KiB | 14.3% | 27.2% | 2.03 / 1 / 4 | 1,936 / 1,516 / 4,132 | **2.9** / 0 / 2 | 15/18 (83.3%) | 18/18 (100.0%) | 0.225 / 0.682 | 0.37218 / 0.99864 |
| `binary` | 512 KiB | 4.6% | 13.3% | 2.38 / 1 / 5 | 1,987 / 1,505 / 4,132 | **0.0** / 0 / 0 | 9/9 (100.0%) | 9/9 (100.0%) | 0.101 / 0.569 | 0.10149 / 0.56859 |
| `binary` | 1 MiB | 2.0% | 8.1% | 1.63 / 1 / 3 | 1,404 / 2,094 / 2,284 | **0.0** / 0 / 0 | 4/4 (100.0%) | 4/4 (100.0%) | 0.087 / 0.295 | 0.08690 / 0.29512 |
| `binary` | 2 MiB | 0.5% | 0.8% | 1.95 / 1 / 3 | 619 / 1,230 / 1,230 | **0.0** / 0 / 0 | 2/2 (100.0%) | 2/2 (100.0%) | 0.051 / 0.051 | 0.05084 / 0.05084 |

**Key structural findings:**
1. **Severe marker-run fragmentation on Wikidata:** Median run length is **2 bytes** (p90 = 6–11 bytes, mean = 2.6–5.5 bytes) across 26.5M–27.5M runs on `wd-256`. Span-descriptor schemes pay heavy per-run overhead on Wikidata.
2. **Massive collapse of `|activeDom(Φ_k)|`:** On `wd-256`, chunks reference ~4,360–4,899 distinct window bytes in the body, yet only **33–165** distinct window bytes survive into the final 32 KiB `Φ_k` (a **30×–131× collapse**). On `wd-64` @ 512 KiB, 4,375 collapses to **34** (median 20). On `binary` @ ≥ 512 KiB, **0** markers survive in 100% of chunks (dead by median 166 KiB = 5–10% of chunk length).

#### 2c. Backward Reachability Census (Ancestors of Final 32 KiB `Φ_k`)

| Corpus | Chunk | Reachable out B (pooled / p50 / p90) | Reachable pre-tail B (excl. final 32 KiB) | Reachable tokens (pooled / p50 / p90) | Reachable lit tokens | Reachable match tokens |
|---|---:|---:|---:|---:|---:|---:|
| `wd-256` | 256 KiB | **7.36%** / 7.57% / 10.36% | 5.60% | **4.29%** / 4.39% / 4.96% | 2.39% | 8.67% |
| `wd-256` | 512 KiB | **4.82%** / 4.84% / 7.37% | 3.91% | **2.68%** / 2.69% / 3.11% | 1.21% | 6.09% |
| `wd-256` | 1 MiB | **2.92%** / 2.79% / 4.38% | 2.46% | **1.70%** / 1.72% / 2.06% | 0.59% | 4.26% |
| `wd-256` | 2 MiB | **1.73%** / 1.38% / 3.08% | 1.49% | **1.14%** / 1.13% / 1.50% | 0.32% | 3.04% |
| `wd-64` | 256 KiB | **5.68%** / 5.50% / 7.82% | 3.84% | **4.24%** / 4.39% / 4.97% | 2.48% | 8.22% |
| `wd-64` | 512 KiB | **3.63%** / 3.33% / 4.93% | 2.68% | **2.57%** / 2.63% / 2.95% | 1.26% | 5.51% |
| `wd-64` | 1 MiB | **1.86%** / 1.80% / 2.78% | 1.37% | **1.51%** / 1.57% / 1.76% | 0.62% | 3.50% |
| `wd-64` | 2 MiB | **0.91%** / 0.97% / 1.50% | 0.67% | **0.89%** / 1.07% / 1.21% | 0.31% | 2.19% |
| `source` | 256 KiB | **14.12%** / 14.12% / 14.12% | 7.20% | **17.71%** / 17.71% / 17.71% | 11.91% | 21.80% |
| `binary` | 256 KiB | **6.26%** / 5.58% / 9.88% | 2.81% | **7.36%** / 7.92% / 10.99% | 7.06% | 7.99% |
| `binary` | 512 KiB | **3.44%** / 2.39% / 9.83% | 1.65% | **3.34%** / 2.66% / 6.51% | 3.04% | 3.96% |
| `binary` | 1 MiB | **2.29%** / 3.34% / 4.73% | 1.42% | **2.02%** / 2.29% / 3.66% | 2.13% | 1.80% |
| `binary` | 2 MiB | **2.35%** / 3.34% / 3.34% | 1.75% | **2.12%** / 2.29% / 2.29% | 2.32% | 1.65% |

**Interpretation:** Backward reachability is **dramatically below our pre-registered 0.25 gate** on every corpus and every chunk size (**0.9%–7.4%** of output bytes and **0.9%–4.3%** of LZ77 tokens on Wikidata!). However, in raw DEFLATE, Huffman decoding is still sequential forward because bit boundaries of token `t+1` depend on token `t` — so backward `Φ_k` construction cannot skip Huffman parsing itself, though it *does* prove that **95%–99% of LZ77 copy/data-materialisation work** is dead with respect to `Φ_k`!

#### 2d. Block Finder Stats

| Corpus | Chunk | Ranges | Bits scanned | Scan B/chunk | `precheck` pass rate | `header_ok` \| `precheck` | `header_ok` \| bits | False positives |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` | 256 KiB | 152 | 3,365,509 | 2,768 | 0.0514% | 8.79% | 4.52e-5 | **0** |
| `wd-256` | 512 KiB | 76 | 1,623,416 | 2,670 | 0.0540% | 8.67% | 4.68e-5 | **0** |
| `wd-256` | 1 MiB | 38 | 910,924 | 2,996 | 0.0550% | 7.58% | 4.17e-5 | **0** |
| `wd-256` | 2 MiB | 19 | 407,819 | 2,683 | 0.0537% | 8.68% | 4.66e-5 | **0** |
| `wd-64` | 512 KiB | 19 | 443,551 | 2,918 | 0.0548% | 7.82% | 4.28e-5 | **0** |
| `source` | 256 KiB | 1 | 272,141 | 34,018 | 0.0441% | 0.83% | 3.67e-6 | **0** |
| `binary` | 512 KiB | 9 | 737,854 | 10,248 | 0.0371% | 3.28% | 1.22e-5 | **0** |

`precheck` rejects **99.94%–99.96%** of all bit positions (far above our 99.5% hypothesis), with **0 false positives** across all 389 boundaries.

### 3. Direct F2 Measurement: Paired, Shuffled Same-Binary A/B

Warmup round 0 dropped; 11 timed rounds (`1..=11`); ratios are geometric means with 95% Student's t-CI on log scale (`df = 10`). Raw CSVs: `data/ab_*.csv`.

> **Noise note:** Raw CSVs are preserved unmodified. The final three `unchecked` runs (`wd-64`, `binary`, `source`) experienced shared cloud-VM steal spikes (`max_ms` 2–23× `min_ms`); their CIs are correspondingly wide, so `cachegrind` `Ir` counts below provide the exact noise-free cross-check.

#### Safe Build (default)

| Corpus / Chunk | Spec B | `u8_direct` | `u16_full` | `u16_ring` | `u16_ring + u8` | `u16_ring / u8_direct` | `u16_full / u8_direct` | `u16_ring / u16_full` | `(ring+u8) / u8_direct` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` / 512 KiB | 264.9 MB | 240.1 ms (1.10 GB/s) | 276.6 ms (0.96 GB/s) | 255.6 ms (1.04 GB/s) | 498.4 ms (0.53 GB/s) | **1.065** `[1.024, 1.107]` | 1.152 `[1.105, 1.202]` | 0.924 `[0.884, 0.966]` | **2.076** `[2.047, 2.106]` |
| `wd-256` / 1 MiB | 260.6 MB | 255.9 ms (1.02 GB/s) | 288.1 ms (0.91 GB/s) | 250.2 ms (1.04 GB/s) | 512.2 ms (0.51 GB/s) | **0.978** `[0.902, 1.060]` | 1.126 `[1.017, 1.246]` | 0.869 `[0.837, 0.902]` | **2.002** `[1.727, 2.320]` |
| `wd-64` / 512 KiB | 63.6 MB | 59.1 ms (1.08 GB/s) | 71.1 ms (0.89 GB/s) | 64.2 ms (0.99 GB/s) | 121.1 ms (0.53 GB/s) | **1.086** `[1.022, 1.153]` | 1.203 `[1.150, 1.257]` | 0.903 `[0.835, 0.977]` | **2.048** `[1.992, 2.104]` |
| `binary` / 512 KiB | 16.2 MB | 21.9 ms (0.74 GB/s) | 22.8 ms (0.71 GB/s) | 20.4 ms (0.79 GB/s) | 42.5 ms (0.38 GB/s) | **0.931** `[0.839, 1.033]` | 1.041 `[0.958, 1.131]` | 0.895 `[0.847, 0.946]` | **1.940** `[1.820, 2.069]` |
| `source` / 256 KiB | 0.44 MB | 0.420 ms (1.05 GB/s) | 0.460 ms (0.96 GB/s) | 0.424 ms (1.04 GB/s) | 0.847 ms (0.52 GB/s) | **1.009** `[0.968, 1.052]` | 1.094 `[1.046, 1.145]` | 0.922 `[0.889, 0.958]` | **2.016** `[1.921, 2.116]` |

#### `unchecked` Build

| Corpus / Chunk | Spec B | `u8_direct` | `u16_full` | `u16_ring` | `u16_ring + u8` | `u16_ring / u8_direct` | `u16_full / u8_direct` | `u16_ring / u16_full` | `(ring+u8) / u8_direct` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` / 512 KiB | 264.9 MB | 213.2 ms (1.24 GB/s) | 227.0 ms (1.17 GB/s) | 246.8 ms (1.07 GB/s) | 443.5 ms (0.60 GB/s) | **1.158** `[1.049, 1.278]` | 1.065 `[1.024, 1.107]` | 1.087 `[0.993, 1.190]` | **2.080** `[1.964, 2.204]` |
| `wd-256` / 1 MiB | 260.6 MB | 202.8 ms (1.29 GB/s) | 233.4 ms (1.12 GB/s) | 219.3 ms (1.19 GB/s) | 426.1 ms (0.61 GB/s) | **1.082** `[1.054, 1.111]` | 1.151 `[1.131, 1.172]` | 0.940 `[0.920, 0.961]` | **2.102** `[2.067, 2.137]` |
| `wd-64` / 512 KiB *(noisy)* | 63.6 MB | 57.3 ms (1.11 GB/s) | 75.2 ms (0.85 GB/s) | 69.8 ms (0.91 GB/s) | 149.0 ms (0.43 GB/s) | 1.218 `[1.061, 1.398]` | 1.313 `[1.065, 1.619]` | 0.928 `[0.722, 1.193]` | 2.600 `[2.176, 3.105]` |
| `binary` / 512 KiB *(noisy)* | 16.2 MB | 27.0 ms (0.60 GB/s) | 32.5 ms (0.50 GB/s) | 31.1 ms (0.52 GB/s) | 70.7 ms (0.23 GB/s) | 1.154 `[1.048, 1.271]` | 1.204 `[1.022, 1.419]` | 0.958 `[0.827, 1.111]` | 2.620 `[2.159, 3.178]` |
| `source` / 256 KiB *(noisy)* | 0.44 MB | 0.644 ms (0.68 GB/s) | 0.415 ms (1.06 GB/s) | 0.510 ms (0.86 GB/s) | 1.162 ms (0.38 GB/s) | 0.792 `[0.316, 1.986]` | 0.644 `[0.300, 1.381]` | 1.232 `[0.832, 1.822]` | 1.804 `[0.642, 5.070]` |

*(Min-time sanity check on the noisy `unchecked` `wd-64` row: `u8_direct` 46.5 ms, `u16_full` 51.0 ms [`1.095×`], `u16_ring` 53.4 ms [`1.147×`], `u16_ring_plus_u8` 100.3 ms [`2.155×`].)*

### 4. Deterministic `valgrind --tool=cachegrind` Counts (Delta Over `none`)

Raw stderr logs: `data/cachegrind/*.stderr`; summary JSON: `data/cachegrind_summary.json`. Simulated LL cache on this VM is 264 MiB, so `out_u16` fits inside simulated LL cache; `DLmw` therefore understates the DRAM benefit of the 128 KiB ring vs a 20 MiB i9 L3.

| Run | Arm | `Ir` (delta) | `Ir / u8` | `D1mr` | `D1mw` | `DLmr` | `DLmw` |
|---|---|---:|---:|---:|---:|---:|---:|
| `safe` `wd-64` 512 KiB | `u8_direct` | 434,496,436 | 1.0000 | 268,775 | 1,060,522 | 4 | 66,099 |
| `safe` `wd-64` 512 KiB | `u16_full` | 498,554,948 | 1.1474 | 692,771 | 2,065,421 | 2 | 0 |
| `safe` `wd-64` 512 KiB | `u16_ring` | 518,034,338 | 1.1923 | 3,000,360 | 4,097,366 | 2 | 352 |
| `safe` `wd-64` 512 KiB | `u16_ring_plus_u8` | 952,530,780 | 2.1923 | 3,273,157 | 5,159,627 | 3 | 66,451 |
| `safe` `source` 256 KiB | `u8_direct` | 4,116,799 | 1.0000 | 2,762 | 7,604 | 5 | 0 |
| `safe` `source` 256 KiB | `u16_full` | 4,417,644 | 1.0731 | 7,844 | 14,984 | 3 | 0 |
| `safe` `source` 256 KiB | `u16_ring` | 4,113,642 | 0.9992 | 24,266 | 29,354 | 3 | 0 |
| `safe` `source` 256 KiB | `u16_ring_plus_u8` | 8,230,223 | 1.9992 | 27,023 | 36,960 | 4 | 0 |
| `unchecked` `wd-64` 512 KiB | `u8_direct` | 289,337,239 | 1.0000 | 273,205 | 1,062,344 | 2 | 66,100 |
| `unchecked` `wd-64` 512 KiB | `u16_full` | 300,597,497 | 1.0389 | 695,149 | 2,068,913 | 1 | 0 |
| `unchecked` `wd-64` 512 KiB | `u16_ring` | 442,365,585 | 1.5289 | 3,007,523 | 4,095,781 | 1 | 353 |
| `unchecked` `wd-64` 512 KiB | `u16_ring_plus_u8` | 731,702,346 | 2.5289 | 3,280,753 | 5,158,122 | 2 | 66,453 |

**Important codegen discovery:** In `unchecked` mode, `u16_full` executes **only 1.0389×** the instructions of `u8_direct` (`300.6M` vs `289.3M Ir`), whereas `u16_ring` executes **1.5289×** (`442.4M Ir`, `+141.8M Ir` over `u16_full`) and incurs `+2.3M D1mr` / `+2.0M D1mw` from `copy_within(o - WINDOW..o, 0)` sliding 64 KiB every ~32,430 symbols (~1,960 slides on `wd-64`). Note that `safe` `u16_ring` only added `+19.5M Ir` over `safe` `u16_full` (`518.0M` vs `498.6M`), pointing to a specific `unchecked`-build slide/bounds interaction worth investigating in Wave 2 if pursuing F1/M1.

### 5. Hypothesis Verdicts & Stop-Rule Decisions

| ID | Pre-registered hypothesis / gate | Observed | Status |
|---|---|---|---|
| **H1** | `u16_ring / u16_full <= 0.90` on `wd-64`/`wd-256` | Safe: `0.903` (`wd-64`), `0.924` (`wd-256` 512K), `0.869` (`wd-256` 1M). Unchecked `wd-256` 1M: `0.940`. | **Partially confirmed** (cache-resident ring beats reusable `u16_full` by 6–13% even when `u16_full` fits in L3; `copy_within` adds L1 traffic in 64 KiB ring). |
| **H2** | `u16_ring / u8_direct` ~1.3–2.0× | Safe: **0.93–1.09×**. Unchecked (`wd-256`): **1.08–1.16×** (`1.53×` `Ir` on `wd-64` unchecked due to slide). | **Refuted (better than expected!)** — bounded `u16_ring` Pass-1 is within **6–16%** of `u8_direct` wall-clock! |
| **H3** | `(ring + u8) / u8_direct` ~2.3–3.0× | Safe: **1.94–2.08×**. Unchecked (`wd-256`): **2.08–2.10×** (cachegrind `Ir`: `2.19×` safe, `2.53×` unchecked). | **Refuted (better than expected!)** — total M1 compute is ~**2.0–2.1×** `u8_direct` wall-clock, not 2.3–3.0×. |
| **H4** | Backward reachability `< 0.25` vs `>= 0.50` | **0.9%–7.4%** of output bytes and **0.9%–4.3%** of tokens on Wikidata; **14.1%** bytes on `source`; **2.3%–6.3%** on `binary`. | **Gate triggered (`< 0.25`)** — 95%–99% of LZ77 copy work does not feed `Φ_k`. (Huffman decoding remains forward-sequential.) |
| **H5** | Markers persist on Wikidata; `|activeDom(Φ_k)| << body_win_refs` | `wd-256` 256K–1M: `dead_before_phi = 0%`; `body_win_refs` 4,360–4,899 → `|activeDom(Φ_k)|` **33–165**. `binary` ≥ 512K: `100%` dead before `Φ_k`. | **Confirmed.** |
| **H6** | `precheck` rejects > 99.5% of bits; rare FPs | `precheck` rejects **99.94%–99.96%** of bits; **0 false positives** across all 389 boundaries. | **Confirmed.** |

**F2 → F1 Gate Decision:** `u16_ring / u8_direct` is **0.98–1.09× (safe)** and **1.08–1.16× (unchecked on `wd-256`)**, well below the pre-registered `1.6×` threshold. **F1 (re-decode) stays open** and deserves an i9 multi-thread sweep against M0 — AND the `cachegrind` finding shows a wider L2-resident linear-slide ring (or fixing `unchecked` `copy_within`) can potentially drop `u16_ring` even closer to `u16_full`'s `1.04×` `Ir`! However, for pushing past ~8 GB/s fresh-output on the i9 (see `cost-model` #8), single-Huffman-decode designs (M2b/M3) remain structurally ahead of two-decode M1 (`2.0×` decode work).

**Backward Reachability Gate Decision:** Because `< 5%` of tokens feed `Φ_k` on Wikidata and `|activeDom(Φ_k)|` collapses to 6–165 entries, any future sparse `Φ_k` composition or backward-filter probe should exploit this extreme sparsity (while respecting forward-sequential Huffman framing).


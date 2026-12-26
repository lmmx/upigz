# CP1: Automated Defect Reproducer & Baseline Measurements

**Base commit:** `e614b32f90aecf32a26f4a88488a9517c088a9a6` (`research/w4-lowthread-handoff`)  
**Cachegrind geometry:** `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --cache-sim=yes --branch-sim=yes`  
**Build profile:** `#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`  
**Raw data:** `data/cp1_baseline.json`

*Note:* Huge held-out deltas on `heldout-stored`, `heldout-multimember`, and literal-depleted micro-probes represent **defect elimination only** and must not be extrapolated to normal dynamic corpora.

---

## Defect 1: Literal-Tail Cliff (`m3a/tokens.rs:1599–1602`)

Baseline `replay_u8_fast_bce_direct_crc_stripe` checks `lits_len >= 8` and `lp <= lits_safe` (`lits_len - 8`), dropping literal-depleted chunks out of the Phase 2 AVX2 replay loop into the Phase 3 scalar tail loop even when every remaining command has `lit_run == 0`.

| Micro-probe | `matches` | `lits` | `direct_u8` (`Ir/match`) | `m3a` P1 (`Ir/match`) | `m3a` P2 (`Ir/match`) | `m3a` P2 `Bcm/match` |
|---|---:|---:|---:|---:|---:|---:|
| `match_d1_len16` | 40,000 | 1 | 115.26 | 149.48 | **335.41** | **1.0025** |
| `match_d1_len258` | 10,000 | 1 | 224.04 | 466.86 | **4,266.68** | **1.0164** |
| `match_d4_len64` | 40,000 | 4 | 257.11 | 325.13 | **1,123.77** | **1.0039** |
| `match_d16_len64` | 40,000 | 16 | 292.18 | 284.23 | **1,123.84** | **1.0039** |
| `match_d1000_len16` | 40,000 | 1,000 | 113.35 | 153.81 | **81.59** | 0.0027 |
| `match_d1000_len258` | 10,000 | 1,000 | 237.86 | 479.55 | **190.67** | 0.0177 |

`match_d16_len64` proves the `lp <= lits_safe` cliff directly: the first command consumes all 16 literals (`lp = 16 > lits_safe = 8`), ejecting the remaining 39,999 match-only commands into the scalar tail (`1,123.84 Ir/match`, `1.0039 Bcm/match`).

---

## Defect 2: Stored-Block & Multi-Member Finder Blowup (`lut_finder.rs`)

Baseline `find_block_nibble_with_stored_fallback` scans the full chunk window (up to `1 MiB`) using `lut_find_block_nibble` before ever trying `find_stored_block`. Meanwhile `m3a/pipeline.rs` passes `body_end = data_len - 8`, causing concatenated archives to scan across member boundaries and emit dozens of spurious cross-member chunks.

| Corpus | `chunk_bytes` | `raw_bytes` | `members` | `chunks_found` | `fp_ret` | `Ir` | `Ir/B` | `Bcm` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `heldout-stored.gz` | 1,048,576 | 4,194,304 | 1 | 4 | 2 | **436,436,999** | **104.055** | **9,131,537** |
| `heldout-multimember.gz` | 8,192 | 2,097,154 | 10 | **188** | 1 | **964,457,777** | **459.889** | **13,617,375** |
| `heldout-multimember.gz` | 65,536 | 2,097,154 | 10 | **76** | 0 | **400,287,303** | **190.872** | **4,977,708** |
| `heldout-multimember.gz` | 1,048,576 | 2,097,154 | 10 | 10 | 0 | 56,641,797 | 27.009 | 279,312 |

---

## Defect 3: Huffman `build_opt` Overflow & `L983` Match-Path Refill

Table census across all 6 dynamic `cg_*` slices:

| Slice | `dyn_blocks` | `lit_max > 11` | `lit_min > 11` | `lit_inc` | `dist_max > 8` | `dist_min > 8` | `dist_inc` | `dist_empty` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16.json.gz` | 451 | 450 (99.8%) | 0 | 0 | 412 (91.4%) | 0 | 0 | 0 |
| `cg_source-8.tar.gz` | 23 | 23 (100%) | 0 | 0 | 23 (100%) | 0 | 0 | 0 |
| `cg_binary-8.tar.gz` | 181 | 179 (98.9%) | 0 | 0 | 137 (75.7%) | 0 | 0 | 0 |
| `cg_heldout-docs-8.tar.gz` | 138 | 135 (97.8%) | 0 | 0 | 90 (65.2%) | 0 | 0 | 0 |
| `cg_heldout-elf-l9-8.tar.gz` | 207 | 205 (99.0%) | 0 | 0 | 152 (73.4%) | 0 | 0 | 0 |
| `cg_heldout-logs-l1-8.tar.gz` | 33 | 33 (100%) | 0 | 0 | 33 (100%) | 0 | 0 | 0 |

**Observations:**
- Nearly 100% of real dynamic blocks have `max_len > 11` (lit/len) and `65–100%` have `max_len > 8` (dist), making single-pass inline subtable construction mandatory (no `build_slow` delegation for any valid complete tree).
- `fast_bce.rs:973` and `fast_bce.rs:983` duplicate `(bc & 0xff) < 28 + 11` inside the match path while keeping the 3-step literal unroll; CP2/CP3 evaluates hoisted single-check vs unconditional post-`len` refill strictly preserving the 3-step literal unroll.

---

## Defect 4: Strict `data_len` Guard Across Header, Body EOF, and Trailer

Baseline `m3a/gzip.rs::parse_header` and `verify_trailer` rely on callers pre-slicing `&padded[..data_len]`, use unchecked `end + 8 > f.len()`, and `m3a/pipeline.rs` computes `end_byte = (member_end_bitpos / 8)` without explicitly verifying aligned EOF `<= data_len - 8`. CP2 supplies `src/repaired_gzip.rs` taking explicit `data_len` everywhere with checked arithmetic and strict deflate-body EOF bounds so `IN_PAD` trailing zero bytes can never satisfy any header, deflate, or trailer read.

---

## Normal Dynamic `cg_*` Baseline (`chunk = 1 MiB`, `fresh`, `1T`)

| Slice | `raw_bytes` | `chunks` | `fp_ret` | `Ir` | `Ir/B` | `Bcm` | `DRAM B/B` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16.json.gz` | 16,706,190 | 3 | 0 | 196,274,217 | 11.749 | 1,539,276 | 1.3042 |
| `cg_source-8.tar.gz` | 8,388,608 | 2 | 0 | 116,594,826 | 13.899 | 675,968 | 1.3951 |
| `cg_binary-8.tar.gz` | 8,388,608 | 4 | 0 | 243,720,740 | 29.054 | 1,349,823 | 1.8191 |
| `cg_heldout-docs-8.tar.gz` | 8,388,608 | 4 | 2 | 158,662,842 | 18.914 | 767,963 | 1.7173 |
| `cg_heldout-elf-l9-8.tar.gz` | 8,388,608 | 3 | 0 | 171,588,805 | 20.455 | 841,418 | 1.6024 |
| `cg_heldout-logs-l1-8.tar.gz` | 8,388,608 | 2 | 0 | 196,449,427 | 23.419 | 697,363 | 1.5008 |

*(Exact `DRAM B/B` and full event vectors are in `data/cp1_baseline.json`; CP1_DEFECTS summary updated from JSON after CP3 comparisons.)*

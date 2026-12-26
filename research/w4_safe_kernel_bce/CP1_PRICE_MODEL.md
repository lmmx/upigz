# CP1: Forensic Audit & Per-Lever Price Model (`w4_safe_kernel_bce`)

Base commit: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`research/integration_candidate`).
Build target: `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, `#![forbid(unsafe_code)]`.

## 1. Exact `objdump -d -C -l` Audit of `ca4c8a7`

| Function | Insns | Panics | `vmovdqu` | `bzhi` | `shrx` | `cmov` | Key findings |
|---|---:|---:|---:|---:|---:|---:|---|
| `<fast_bce::Decoder>::body::<u8>` | 1,099 | **23** | 20 | 8 | 15 | 16 | 6 `rd8!` refill panics + 13 match-copy monster panics + 4 single-byte `out[o]`/`out[t]` panics |
| `<fast_bce::Decoder>::tables` | 2,871 | **35** | 0 | 0 | 31 | 66 | 26× `panic_bounds_check`, 8× `slice_index_fail`, 5× `memset@GLIBC`, 5× `memcpy@GLIBC`, 2× `lit_entry`, 2× `dist_entry`, indirect `Fn` calls |
| `<m1_lin::Pass2Decoder>::body_known` | 1,506 | **49** | 22 | 8 | 15 | 15 | Same 4-way match-copy & refill pattern plus window checks |
| `replay_u8_fast_bce_direct_crc_stripe` | 1,386 | **32** | 32 | 0 | 0 | 18 | Same 4-way match-copy monster |

### Complete 23 Panic Sites in `<fast_bce::Decoder>::body::<u8>`

1. **Category A — `rd8!(inp, pos)` refills (6 panic sites, `fast_bce.rs:18`):**
   - `0x912f1` (prologue line 901)
   - `0x917fc` (3-literal fast path line 923)
   - `0x9184b` (dist subtable refill line 974)
   - `0x918ed` (match-end refill line 993)
   - `0x91d20` (lit subtable refill line 955)
   - `0x91f37` (dist refill line 984)
2. **Category B — 4-way `while filled < len` match-copy monster (13 panic sites, `fast_bce.rs:998-1068`):**
   - `0x91902` (`split_at_mut(o)` line 998, `mod.rs:2202`)
   - `0x919a1`, `0x91a71`, `0x91ad8`, `0x91b34`, `0x91eea`, `0x91efe` (`dst >= 32` branch: `hist[s..s+32]`, overlap loop `filled+32<=dst`/`filled>=dst`/`split_at_mut(filled+h_n)`, `chunks_exact(32)`)
   - `0x91b67`, `0x91c2f`, `0x91c96`, `0x91cf7` (`dst >= 8` branch: `hist[s..s+8]`, overlap loop `filled+8<=dst`/`filled>=dst`/`split_at_mut(filled+h_n)`)
   - `0x91d91` (`copy_match_dist1` line 393)
   - `0x91e6e` (`copy_overlap_small` line 350)
3. **Category C — Single-byte `out` writes (4 panic sites):**
   - `0x91d29` (fast-loop subtable literal `out[o]`, line 956)
   - `0x915a1` (checked-loop literal `out[o]`, line 1114 — checked against `limit`, not `out.len()`)
   - `0x91637`, `0x91640` (checked-loop match `out[t] = out[t - dst]`, line 1152)

## 2. Exact DEFLATE Corpus Telemetry (`cg_*` slices via `$UPIGZ_CORPORA`)

| Slice | Raw B | Dyn blk | Avg blk B | Lits | Matches | Avg len | `dist=1` | `dist 2..7` | `dist 8..15` | `dist 16..31` | `dist>=32` | `dist>=len` | `len<=8` | `len>32` | Sub lit/dist |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | 16,706,190 | 451 | 37,043 | 1,403,364 | 568,167 | 26.93 | 0.07% | 1.22% | 2.51% | 3.89% | 92.31% | **99.81%** | 50.41% | 20.75% | 0.29%/0.46% |
| `cg_source-8` | 8,388,608 | 23 | 364,722 | 289,522 | 452,705 | 17.89 | 0.48% | 0.22% | 1.16% | 3.55% | 94.60% | **99.47%** | 48.68% | 10.99% | 0.19%/0.36% |
| `cg_binary-8` | 8,388,608 | 181 | 46,346 | 1,542,875 | 888,236 | 7.71 | 0.40% | 1.11% | 4.72% | 7.83% | 85.94% | **99.32%** | 77.34% | 1.12% | 0.15%/0.27% |
| `cg_heldout-docs-8` | 8,388,608 | 138 | 53,431 | 2,015,193 | 333,038 | 17.27 | 0.48% | 0.63% | 1.51% | 2.78% | 94.61% | **99.29%** | 55.91% | 13.33% | 0.13%/0.50% |
| `cg_heldout-elf-l9-8` | 8,388,608 | 207 | 40,525 | 1,509,497 | 498,388 | 13.80 | 1.69% | **10.83%** | 4.00% | 6.79% | 76.70% | **97.88%** | 74.75% | 4.72% | 0.28%/0.32% |
| `cg_heldout-logs-l1-8` | 8,388,608 | 33 | 254,200 | 223,660 | 848,429 | 9.62 | 0.01% | 0.07% | 0.22% | 0.10% | 99.59% | **99.99%** | 58.57% | 4.04% | 0.23%/0.43% |

**Critical design constraints from telemetry:**
- **Do NOT branch on `len <= 8`** on the hot path: `wd-16` (`50.4%`) and `source-8` (`48.7%`) sit right at 50/50, which would add ~280K extra `Bcm` (~4.6M cyc = `+0.28 cyc/B`)!
- **Do NOT make `dist 2..7` pathologically slow:** `cg_heldout-elf-l9-8` has **10.83%** `dist 2..7` and **10.79%** `dist 8..31` (23.3% `< 32`).
- **`dist >= len` holds 97.9%–99.99%** across all 6 corpora (ideal low-mispredict fast-path guard!).

## 3. Deterministic Cachegrind Baseline (`fast_bce_ctrl`, 1T, delta over `none`)

| Slice | Total `Ir` | `body::<u8>` `Ir` | `__memset` `Ir` (`out.resize`!) | `main`+`tables` `Ir` | `crc32fast` `Ir` | `D1mr` | `D1mw` | `DLmw` | `Bc` | `Bcm` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 133,702,310 | 86,860,429 (64.7%) | 33,622,727 (25.0%) | 7,093,271 (5.3%) | 4,968,839 (3.7%) | 375,853 | 801,996 | 524,525 | 46,204,889 | 980,737 |
| `cg_source-8` | 73,347,732 | 53,526,033 (72.5%) | 16,781,039 (22.7%) | 414,035 (0.6%) | 2,494,976 (3.4%) | 199,397 | 394,526 | 262,377 | 23,713,035 | 431,424 |
| `cg_binary-8` | 143,187,237 | 118,259,739 (82.2%) | 16,804,739 (11.7%) | 4,649,007 (3.2%) | 2,494,976 (1.7%) | 277,405 | 399,959 | 262,377 | 32,347,506 | 1,107,048 |

Per-file attribution inside `fast_bce::body::<u8>` on `cg_binary-8` (`118.26M Ir` total):
- `fast_bce.rs`: 79.66M Ir (55.4%)
- `core::num::uint_macros.rs` (overflow/range checks): **15.19M Ir (10.6%)**
- `core::slice::mod.rs` (`split_at_mut` / `copy_from_slice` checks): **15.14M Ir (10.5%)**
- `core::cmp.rs` (`min` checks): **2.85M Ir (2.0%)**
- `core::slice::index.rs` (`rd8!` bounds checks): **2.71M Ir (1.9%)**
- `core::ptr/mod.rs`: **2.00M Ir (1.4%)**

**Baseline hygiene note:** Because `fast_bce_ctrl` (`run::<u8>`) incurs `16.8–33.6M Ir` of `__memset` from `Vec::resize` doubling, our CP1 price model evaluates levers strictly against **`fast_bce_ctrl_prealloc`** (pure kernel + tables + CRC, zero `memset`):
- `cg_wd-16` prealloc floor: **~100.1M Ir**, ~981K `Bcm`
- `cg_source-8` prealloc floor: **~56.6M Ir**, ~431K `Bcm`
- `cg_binary-8` prealloc floor: **~126.4M Ir**, ~1.107M `Bcm`

## 4. Calibrated i9-10900K 1T Single-Core Model & Per-Lever Pricing

Model: `cyc_total = max(Ir / 3.2, total_syms * 6.0) + Bcm * 16.5 + (D1mr - DLmr) * 2.5 + DLmr * 180 + DLmw * 25`.

Prealloc baseline modeled `cyc/B`:
- `cg_wd-16`: `31.3M + 16.2M + 7.5M = 55.0M cyc` -> **`3.29 cyc/B`**
- `cg_source-8`: `17.7M + 7.1M + 3.8M = 28.6M cyc` -> **`3.41 cyc/B`**
- `cg_binary-8`: `39.5M + 18.3M + 4.0M = 61.8M cyc` -> **`7.36 cyc/B`**

| Lever | Mechanism & Constructor Cost | Est. `ΔIr` (`wd-16` / `src-8` / `bin-8`) | Est. `Δcyc/B` vs prealloc | Verdict |
|---|---|---|---|---|
| **L1: Input-window cursor** | Single outer `first_chunk::<32>()` window (`wp = 0..=7` masked via `& 7`, covers max 2 refills/iter <= 22 B). Zero extra constructor cost. | `-2.5M / -1.6M / -3.8M` (`-2.5% / -2.8% / -3.0%`) | `-1.5% / -1.7% / -1.9%` | **GO** (0 refill panics, zero risk) |
| **L2: Unified frame + 2-tier match copy** | Single `out` frame proof + `dst >= 32` (`vmovdqu` 32B) / `dst >= 8 && dst >= len` (`movq` 8B non-overlap) + lean `#[cold]` overlap & `dist 2..7` helpers (zero `while filled < len` monster, zero `len <= 8` 50/50 branch). | `-14.0M / -8.5M / -22.5M` (`-14.0% / -15.0% / -17.8%`) | **`-8.0% / -9.0% / -11.5%`** | **STRONG GO** (eliminates `uint_macros`+`slice::mod` tax) |
| **L3: Compressed dynamic header & tables** | Specialized `build_precode` (no `sorted[288]`, no `INVALID` fill, no subtables), fused `codes_complete` (`STRICT` const generic), inline `lit_entry`/`dist_entry`, inline AVX2 doubling (no PLT `memcpy`), zero indirect `Fn` calls. | `-3.5M / -0.2M / -1.8M` (`-3.5% / -0.3% / -1.4%`) | `-2.1% / -0.2% / -1.0%` | **GO** (cuts `tables` ~50%, negligible cost on `source`) |
| **L4: L2-resident ring + inline stripe-fused CRC** | `64–192 KiB` fixed ring + inline `64 KiB` stripe-fused CRC-32 (comparing fused vs separate CRC). Constructor: 1-time `vec![0u8; cap]`. Overhead: `32 KiB` `copy_within` per `flush_at`. | vs as-shipped: `-33.6M / -16.8M / -16.8M`; vs prealloc: `+0.8M / +0.4M / +0.4M` | **stream:** `-3% to -6%` (L2 CRC hit, `-99% DLmw`); **vs as-shipped:** `-20% to -32%` | **GO** (measure `64K`/`128K`/`192K` & fused vs sep CRC) |
| **Composed `L1+L2+L3`** (pure kernel) | | **`-20.0M / -10.3M / -28.1M` (`-20.0% / -18.2% / -22.2%`)** | **`-11.6% / -10.9% / -14.4%`** | **GO — passes frozen 1T bar on 3/3 corpora** |

*(Frozen bar: `>= 8%` Ir OR `>= 10%` modeled `cyc/B` on `>= 2` of `{wd, source, binary}`, worst-case `<= +2%` modeled `cyc/B`, memory touch `<= +5%`.)*

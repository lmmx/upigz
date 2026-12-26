# Control Diagnosis: F3 (`par -t1` vs `u8_direct`) and CI `zcat -P1` Anomaly

## The Book ("Records by the book")

- **Control commit**: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` (unmodified `src/fast.rs`, `src/par.rs`, `src/main.rs`).
- **Host caveat**: Shared 4-vCPU cloud VM (`Intel Xeon Platinum 8581C @ 2.10 GHz`, AVX2+BMI2 `x86-64-v3`, no hardware PMU). **Wall timings are indicative only — not acceptance evidence.** Structural counts (Cachegrind `Ir`/cache/branch counts, `minflt`, peak RSS, `objdump -d` instruction counts) are exact and deterministic.
- **Baselines installed**: `igzip 2.31.0`, `libdeflate-gunzip 1.19`, `rapidgzip 0.16.2`, `valgrind` (Cachegrind + Memcheck).
- **Corpora**: `/home/antigravity/upigz-corpora/wd-256.json.gz` (40,095,641 B → 268,385,295 B), `wd-64.json.gz` (10,152,896 B → 67,098,931 B), `source.tar.gz` (387,871 B → 1,423,360 B).
- **Purpose**: Isolate defects in the control harness (`src/main.rs`, `src/par.rs`, `src/fast.rs`) so **no future candidate claims credit for fixing a control bug**.

---

## (i) F3: Why `par -t1` runs at ~0.47 GB/s vs ~1.03 GB/s (`u8_direct`)

### Verdict

**Refuted folk explanation:** The gap is **NOT** primarily because `body::<u16>` is slow.
In `unchecked` mode, `u16_full` executes only **+4.1% more instructions** than `u8_direct` on `wd-64.json.gz` (`318.4M` vs `306.0M Ir`) — and **1.0% fewer** on `source.tar.gz` (`11.72M` vs `11.84M`). Even in `safe` mode, `u16_full` is only **+15.5% `Ir`** (`527.3M` vs `456.7M`).

**Actual measured causes (cold 1st call `par_t1` on `wd-64.json.gz`, 10 chunks, 27.73% markers):**

1. **Pass 2 marker resolution (`src/par.rs:236-238`) — 47.2% of `Ir` (`682.3M`), 66.8% of ALL branch mispredicts (`9.96M Bcm`), and `6.72×` `DLmr`!**
   The source comment claims *"branch-free"*, but safe slice indexing `w[(v - 256) as usize]` emits a **hard conditional branch + bounds check + `w.len()`/`w.as_ptr()` reload on every marker**!
2. **Zeroing via `Vec::resize(..., 0)` (`__memset_avx2_unaligned_erms`) — 16.1% of `Ir` (`232.1M`), 50.2% of ALL branches (`231.8M` ERMS byte iterations), `12.6×` `Dw` (`323.2M` vs `25.6M`).**
   First-call buffer growth doubles `c.sym` from `32K` up through `8M u16` elements and zeros every byte. (On warm `par_mode` pool reuse, this drops out — leaving Pass 2 resolution at **~60% of warm `Ir` and ~69% of warm `Bcm`**!)
3. **`body::<u16>` `PW = 4` copy width + safe bounds-check amplification — +15.5% `Ir` (`+70.6M`), +21.8% `Bcm` (`+0.87M`), `2.05×` `D1mr`, `1.87×` `DLmw`.**
   Because `Sym` fixes word width at 8 bytes (`u64`), `u16` moves **4 symbols per `movq`** instead of 8. Every match with `21 <= len <= 40` triggers an extra `w5!` loop iteration. In `safe` mode, LLVM retains **all 15/11 bounds & overflow branches inside `w5!`**, inflating `safe u16` by **+65.6% `Ir`** over `unchecked u16` (`527.3M` vs `318.4M`) vs **+49.2%** on `u8` (`456.7M` vs `306.0M`).
4. **Block finder (`par::find_block`) is negligible**: only `6.2M Ir` (**0.4%** of `par_t1`, `8.4M` / 0.6% incl. orchestration).

### Cachegrind Matrix (exact counts from `cachegrind_summary.txt`)

`--cache-sim=yes --branch-sim=yes`, `chunk = 1024 KiB`, `wd-64.json.gz` (67.1 MB out):

| Build / Arm | `Ir` (M) | `Dr` (M) | `D1mr` (K) | `DLmr` (K) | `Dw` (M) | `D1mw` (K) | `DLmw` (K) | `Bc` (M) | `Bcm` (M) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| safe `u8_direct` | 456.7 | 61.2 | 435.5 | 160.4 | 25.6 | 1,264.5 | 1,208.0 | 80.2 | 3.98 |
| safe `u16_full` | 527.3 (+15.5%) | 66.1 | 890.8 (2.05×) | 160.4 | 31.9 | 2,319.9 (1.83×) | 2,257.4 (1.87×) | 91.9 (+14.7%) | 4.85 (+21.8%) |
| safe `par_t1` | 1,444.2 (3.16×) | 182.5 | 2,729.6 (6.27×) | 1,078.1 (6.72×) | 323.2 (12.6×) | 6,767.3 (5.35×) | 2,875.9 (2.38×) | 461.9 (5.76×) | 14.91 (3.74×) |
| unchecked `u8_direct` | 306.0 | 54.5 | 436.5 | 160.4 | 25.6 | 1,264.5 | 1,208.0 | 37.9 | 3.52 |
| unchecked `u16_full` | 318.4 (+4.1%) | 56.8 | 890.2 (2.04×) | 160.4 | 31.8 | 2,319.8 (1.83×) | 2,257.4 (1.87×) | 38.9 (+2.7%) | 4.23 (+20.1%) |
| unchecked `par_t1` | 1,242.1 (4.06×) | 173.5 | 2,728.2 (6.25×) | 1,078.1 (6.72×) | 323.2 (12.6×) | 6,767.3 (5.35×) | 2,875.9 (2.38×) | 410.2 (10.8×) | 14.29 (4.06×) |

`source.tar.gz` (1.42 MB out, 1 chunk, `marker_frac = 0.0000`):

| Build / Arm | `Ir` (M) | `D1mr` (K) | `DLmr` (K) | `Dw` (M) | `D1mw` (K) | `DLmw` (K) | `Bc` (M) | `Bcm` (K) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| safe `u8_direct` | 17.70 | 18.1 | 7.8 | 1.23 | 29.6 | 29.2 | 3.42 | 108.3 |
| safe `u16_full` | 18.60 (+5.1%) | 45.9 (2.53×) | 7.8 | 1.29 | 53.0 (1.79×) | 52.5 (1.80×) | 3.44 | 127.3 (+17.5%) |
| safe `par_t1` | 21.97 (+24.1%) | 19.9 | 8.2 | 5.47 | 95.9 | 86.7 | 7.66 | 109.5 |
| unchecked `u8_direct` | 11.84 | 18.1 | 7.8 | 1.22 | 29.6 | 29.2 | 1.81 | 105.9 |
| unchecked `u16_full` | 11.72 (-1.0%) | 45.9 (2.54×) | 7.8 | 1.29 | 53.0 (1.79×) | 52.5 (1.80×) | 1.83 | 116.5 (+10.0%) |
| unchecked `par_t1` | 16.11 (+36.1%) | 19.8 | 8.2 | 5.47 | 95.9 | 86.7 | 6.05 | 107.1 |

### Function-Level Attribution (`safe par_t1`, `wd-64.json.gz`, `cg_annotate`)

| Component | `Ir` (M) | % of `par_t1` | `Bc` (M) | `Bcm` (M) | % of `Bcm` |
|---|---:|---:|---:|---:|---:|
| Pass 2 resolution (`par.rs:231-238` + `zip.rs:300`) | 682.3 | **47.2%** | 137.2 | **9.96** | **66.8%** |
| Pass 1 `u16` decode (`body::<u16>`, chunks 1..9) | 441.5 | 30.6% | 76.5 | 4.10 | 27.5% |
| Zeroing (`__memset_avx2_unaligned_erms`) | 232.1 | **16.1%** | 231.8 | 0.002 | 0.0% |
| Pass 1 `u8` decode (`body::<u8>`, chunk 0) | 45.0 | 3.1% | 7.9 | 0.40 | 2.7% |
| Finder + orchestration (`find_block` = 6.2M) | 8.4 | 0.6% | 1.3 | 0.12 | 0.8% |

### Generated x86-64 Assembly Evidence (`objdump -d -C` on control binaries)

1. **`<upigz::fast::Decoder>::body::<u8>` vs `<upigz::fast::Decoder>::body::<u16>`:**

| Binary / Kernel | Size (B) | Insns | Panic calls (`slice_index_fail` / `panic_bounds_check`) | `w5!` head (insns / cmp / jcc / mov) | `w5!` loop (insns / cmp / jcc / mov) | Symbols / `w5!` |
|---|---:|---:|---:|---|---|---:|
| safe `u8` | 3,863 | 962 | **39** (25 / 14) | 50 / 15 / 15 / 10 | 52 / 11 / 11 / 12 | **40** |
| safe `u16` | 4,046 | 1,001 | **39** (25 / 14) | 50 / 15 / 15 / 10 | 54 / 11 / 11 / 13 | **20** |
| unchecked `u8` | 2,684 | 677 | 5 (0 / 5 tail) | 13 / 1 / 1 / 10 | 17 / 1 / 1 / 11 | **40** |
| unchecked `u16` | 2,887 | 721 | 5 (0 / 5 tail) | 13 / 1 / 1 / 10 | 19 / 1 / 1 / 12 | **20** |

   LLVM eliminates **zero** of the slice bounds checks in `w5!` in the safe build — emitting **3.8×** more instructions per `w5!` head (`50` vs `13`). Because `u16` has `PW = 4`, each `w5!` handles half as many symbols (20 vs 40), doubling loop trips on matches of length 21..40 (`104` insns + `26` checks in safe `u16` vs `50` insns + `15` checks in safe `u8`).

2. **Pass 2 resolution (`par::decompress::{closure#5}`, `0x9bcd0`–`0x9bd14`):**

```asm
9bcdc: movzwl 0x10000(%rdi,%r8,2),%eax   ; load u16 symbol
9bce5: cmp    $0x100,%eax                ; test 1 (marker count)
9bcea: sbb    $0xffffffffffffffff,%rcx   ; m += (v >= 256)
9bcee: cmp    $0xff,%eax                 ; redundant test 2!
9bcf3: jbe    9bcd0                      ; HARD BRANCH (not branch-free!)
9bcf5: add    $0xffffff00,%eax           ; v - 256
9bcfa: movzwl %ax,%r12d
9bcfe: mov    0x10(%r15),%rax            ; reload w.len() EVERY marker
9bd02: cmp    %r12,%rax                  ; bounds check w[v-256]
9bd05: jbe    9be71                      ; panic branch prevents cmov!
9bd0b: mov    0x8(%r15),%rax             ; reload w.as_ptr() EVERY marker
9bd0f: movzbl (%rax,%r12,1),%eax         ; gather window byte
9bd14: jmp    9bcd0
```

   On Wikidata's fragmented 2-symbol marker runs, this loop alone costs **9.96M branch mispredicts**.

---

## (ii) CI `zcat -P1` Anomaly: 515.4 MB/s (553.3 MB RSS) vs `igzip` 1052.0 MB/s (24.7 MB RSS)

### Root Cause (Exact Control Bug Confirmed)

In CI run `45063025782` (`7e092a6`), `upigz zcat -P1` hit **515.4 MB/s and 553.3 MB RSS** (vs `igzip` 1052.0 MB/s / 24.7 MB RSS and `libdeflate` 813.6 MB/s / 295.7 MB RSS).

**Inspection of `objdump` on `upigz::zcat_mode` (`0xbd81f`) + `src/main.rs:531` + `src/fast.rs:601` reveals a subtle, exact bug:**

1. **`vec![0; want_len + (1 << 17)]` is NOT eagerly zeroed in `calloc`**: `objdump` confirms it lowers to `calloc(want_len + 0x20000, 1)`, which takes **0.0 ms and 2 page faults** (Linux demand-zero mapping).
2. **HOWEVER, a margin mismatch triggers a catastrophic `2×` buffer doubling at 99.65% completion!**
   - `src/main.rs:531` allocates `want_len + (1 << 17)` = `want_len + 128 KiB` (`256.08 MiB`).
   - `src/fast.rs:601` grows whenever `o + (1 << 20) + SLACK > out.len()` (`1 MiB + 16 B`).
   - As soon as `o` reaches **`896 KiB` before the end of `wd-256.json.gz`**, `run::<u8>` calls `out.resize(out.len() * 2, 0)` — allocating a **512.2 MiB buffer**, faulting in **`65,557` EXTRA minor page faults**, copying/zeroing ~256 MiB, and jumping RSS from **295.5 MB → 551.6 MB** (matching CI's `553.3 MB`!).
3. **Whole-member fresh allocation** accounts for the remaining gap vs `igzip`: even after fixing the doubling bug, decoding into a single fresh 256 MiB anonymous buffer still incurs **`65,523` page faults** (~100 ms `sys` time), matching `libdeflate-gunzip` (`294.8 MB RSS`, `66,297 minflt`, `119.0 ms sys`), whereas `igzip` streams in a bounded reusable buffer (`9.5 MB RSS`, `718 minflt`, `11.9 ms sys`).

### Controlled Cloud VM Benchmarks on `wd-256.json.gz` (Indicative Only!)

#### A. Prebuilt Control Binaries & System Baselines (`wait4`, median of 3 after 1 warmup)

| Arm | Wall (ms) | User (ms) | Sys (ms) | MB/s | Peak RSS (MB) | `minflt` |
|---|---:|---:|---:|---:|---:|---:|
| `upigz-safe-P1` (`7e092a6`) | 576.9 | **248.2** | **298.1** | 465.2 | **551.9** | **141,112** |
| `upigz-unchecked-P1` (`7e092a6`) | 509.4 | 223.5 | 283.5 | 526.8 | 552.0 | 141,114 |
| `upigz-safe-P2` | 427.3 | 673.6 | 114.1 | 628.1 | 178.9 | 45,684 |
| `upigz-safe-P4` | 250.4 | 668.4 | 161.6 | 1,071.7 | 258.5 | 66,016 |
| `igzip` 2.31.0 | 266.2 | 251.0 | 11.9 | 1,008.1 | 9.5 | 718 |
| `libdeflate-gunzip` 1.19 | 365.1 | 242.8 | 119.0 | 735.0 | 294.8 | 66,297 |
| `rapidgzip` 0.16.2 `-P1` | 367.8 | 325.3 | 40.0 | 729.8 | 77.9 | 19,465 |

Note: `upigz-safe-P1` already beats `igzip` on **user CPU time** (`248.2` vs `251.0 ms`). **51.7% of its wall time (`298.1 ms`) is kernel `sys` time** from page faults!

#### B. Controlled `zcat-probe` Phase Breakdown (Safe Build, `wd-256.json.gz`, median of 3 after 1 warmup)

| Variant | Total (ms) | MB/s | `read` | `alloc` | `dec` | `crc` | `wr` | Cap (MB) | RSS (MB) | Total `minflt` | `dec_flt` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `unmod` (`want_len + 128K`, `run::<u8>`) | 507.6 | 528.8 | 23.8 | 0.0 | **459.5** | 24.1 | 0.0 | **512.2** | **551.6** | **140,880** | **131,080** |
| `no_double_calloc` (`want_len + 1M + SLACK`) | 396.9 | 676.2 | 24.2 | 0.0 | **345.4** | 27.0 | 0.0 | 257.0 | 295.5 | 75,322 | 65,523 |
| `decode_exact_calloc` (`fast::decode`, no grow) | 378.7 | 711.4 | 22.8 | 0.0 | **331.8** | 23.8 | 0.0 | 256.0 | 295.4 | 75,322 | 65,523 |
| `decode_chunked_1m` (1 MiB CRC+write chunks) | 415.8 | 645.5 | 30.8 | 0.0 | 357.2 | 27.5 (c+w) | — | 256.0 | 295.4 | 75,322 | 65,523 |

*(Unchecked single-shot comparison: `unmod` = 631.6 ms / 551.6 MB RSS / 140,879 minflt vs `decode_exact_calloc` = **371.0 ms (723.5 MB/s) / 295.5 MB RSS / 75,322 minflt**.)*

### Time & Page-Fault Budget of the `zcat -P1` Anomaly (Safe Build)

| Defect | Cost (ms) | Extra `minflt` | RSS impact |
|---|---:|---:|---:|
| **`1 << 17` vs `1 << 20` margin mismatch → `2×` buffer doubling** (`main.rs:531` + `fast.rs:601`) | **~114–128 ms** | **+65,557** | **+256.1 MB** (295.5 → 551.6 MB) |
| Fresh 256 MiB whole-member buffer vs bounded streaming window | ~100–110 ms | +65,523 | +256 MB (vs ~9.5 MB `igzip`) |
| `std::fs::read` whole-file 40 MB input allocation | ~23 ms | +9,793 | +38 MB |
| Separate post-decode CRC-32 pass over 256 MiB | ~24 ms | +1 | 0 |
| Safe-build bounds checks (`user` 248.2 vs 223.5 ms) | ~25 ms | 0 | 0 |

### Takeaway for Wave 2

1. **Do NOT credit any candidate for fixing `main.rs:531`'s `want_len + (1 << 17)` doubling bug** — fixing the control baseline alone moves safe `zcat -P1` from **~529 MB/s (552 MB RSS)** to **~711 MB/s (295 MB RSS)**, matching `libdeflate-gunzip` (735 MB/s, 295 MB RSS).
2. **Do NOT credit any candidate for removing `par.rs:236-238`'s accidental hard branch or cold `resize(..., 0)` zeroing as an "algorithmic win" over `u16`** — measure candidates against a fair baseline (both `u8_direct` and fixed `u16`).
3. **Also note the separate memory-safety bug** in `fast::decode` when `limit <= OUT_MARGIN (322)` (see `ADVERSARIAL-SUITE.md`): panics in safe mode, overflows heap by 8-byte writes in `unchecked` mode.

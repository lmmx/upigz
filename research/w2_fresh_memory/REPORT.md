# Fresh-Output vs Streaming Memory Ceiling (`w2-fresh-memory`)

Branch: `research/w2-fresh-memory` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`)  
Standalone crate: [Cargo.toml](Cargo.toml), [src/main.rs](src/main.rs), [src/sys.rs](src/sys.rs), [src/fast.rs](src/fast.rs), [src/finder.rs](src/finder.rs), [analyze.py](analyze.py)  
Raw data: [data/raw_rounds.csv](data/raw_rounds.csv), [data/deflate_s4_t24.csv](data/deflate_s4_t24.csv), [data/isolated_rss.csv](data/isolated_rss.csv), [data/zcat_clean_rss.csv](data/zcat_clean_rss.csv), [data/summary.json](data/summary.json), [data/vm_env.txt](data/vm_env.txt)

---

## The Book ("Records by the book")

- **Methodological scope**: Applies `lmmx/mibz2`'s fresh-output methodology directly to DEFLATE and tests Wave 1 `COST-MODEL.md`'s 8–10 GB/s fresh-output page-fault hypothesis. Separates **call-only**, **drop/`munmap`-included**, **THP (`MADV_HUGEPAGE`)**, and **streaming bounded-buffer** ceilings strictly.
- **Provenance rule**: Every cloud VM timing below is **indicative only — NOT i9-10900K acceptance evidence**. Structural counts (`minflt`, `AnonHugePages`, `thp_fault_alloc`, `compact_stall`, `maxrss`), `rustc` unit tests, and byte-exact CRC-32/ISIZE checks are exact on this host. The i9-10900K section explicitly labels what is **proved/measured** vs **extrapolated** from `mibz2`'s published i9 anchor (`3,049 kernel + 892 user cyc / 4 KiB`).
- **Corpora (read-only)**: `/home/antigravity/upigz-corpora/wd-256.json.gz` (`40,095,641 B` compressed → `268,385,295 B` uncompressed, 39 verified dynamic-block chunks, `CRC-32 = 0xd84ad08f`), plus `4x wd-256` (`1,073,541,180 B` ≈ `1023.81 MiB` output, matching `i9-race` scale).
- **Baselines installed**: `igzip 2.31.0`, `libdeflate-gunzip 1.19`, `rapidgzip 0.16.2`, `upigz` safe release (`7e092a6`).
- **Byte-exact verification**: All 7 `memcpy` arms (`0x0fdfadb673ac0cd8` / streaming `0xc2bb927371c87bf5`), all 8 `deflate` arms (`0x0fdfadb673ac0cd8` / slab `0x42de21c3e51e4c45` / streaming `0x000000000fff3c0f`), and both `zcat-mode alloc` and `zcat-mode stream` (`CRC=0xd84ad08f`, `len=268385295`) passed full byte-for-byte / CRC-32 verification before timing.
- **Unit tests & Miri note**: `cargo test` passed `5/5` (`mmap_thp_alignment_and_rw`, `rusage_delta_monotonic`, `uninit_direct_initializes_exact_bytes`, `empty_uninit_direct`, `gm_ci_basic`). `miri` is **not installed** in this VM's `rustup` toolchain (`rustup component list --installed`), so `fresh_uninit_direct` is backed by a written B5-style safety argument below.
- **Collection notes / artifacts caught**:
  1. `suite` hit the 600 s shell timeout while entering `deflate` `scale=4x` `1T` (after saving 1,231 complete rows in `data/raw_rounds.csv`). `deflate` `scale=4x` `2T` and `4T` were then run cleanly (11 post-warmup paired shuffled rounds each) into `data/deflate_s4_t24.csv` and merged by `analyze.py`.
  2. During `rss-zcat`, the Rust parent held `wd-256.json` (268 MiB) in RAM before `fork()`, causing Linux to initialize forked children's `ru_maxrss` high-water mark to `295.8 MiB` (`data/zcat_rounds.csv`). We caught this and re-ran `zcat` from a tiny Python parent (`data/zcat_clean_rss.csv`, 1 warmup + 11 paired shuffled rounds) to obtain **uncontaminated `maxrss`** for every binary.

---

## 1. VM Memory & CPU Environment (verbatim from [data/vm_env.txt](data/vm_env.txt))

```text
Linux devbox 6.18.65 #1-DevBox SMP PREEMPT_DYNAMIC @1795419406 x86_64 x86_64 x86_64 GNU/Linux
Model name:              INTEL(R) XEON(R) PLATINUM 8581C CPU @ 2.10GHz
CPU(s):                  4 (1 socket, 4 cores, 1 thread/core, KVM full virtualization)
Caches:                  L1d 96 KiB (2 inst), L1i 64 KiB (2 inst), L2 4 MiB (2 inst), L3 260 MiB (1 inst)
NUMA node(s):            1 (CPUs 0-3)

/sys/kernel/mm/transparent_hugepage/enabled:       always [madvise] never
/sys/kernel/mm/transparent_hugepage/defrag:        always defer defer+madvise [madvise] never
/sys/kernel/mm/transparent_hugepage/shmem_enabled: always within_size advise [never] deny force
/sys/kernel/mm/transparent_hugepage/hpage_pmd_size: 2097152

MemTotal:       16393864 kB
MemFree:        11194616 kB
MemAvailable:   15684408 kB
HugePages_Total:       0
HugePages_Free:        0
Hugepagesize:       2048 kB
Hugetlb:               0 kB
DirectMap4k:       20480 kB
DirectMap2M:     3135488 kB
DirectMap1G:    28311552 kB
overcommit_memory:     0
overcommit_ratio:     50

rustc 1.99.1 (58cf8f9c3 2026-10-13)
cargo 1.99.1 (5f94df478 2026-08-27)
```

Because `enabled = always [madvise] never`, `MmapRegion::alloc(len, true, false)` over-allocates by `2 MiB`, aligns `data_ptr` strictly to a `2 MiB` boundary, and calls `madvise(data_ptr, adv_len, MADV_HUGEPAGE)` covering the entire `2 MiB`-aligned span (`madvise_rc = 0`, `thp_aligned = true`).

---

## 2. Controlled Results: `4T` at `1.07 GB` (`4x wd-256`, `1,073,541,180 B`)

All timed rows are **11 paired, Fisher-Yates-shuffled rounds after dropping warmup round 0**, reporting log-scale geometric mean + 95% t-CI (`t_{0.975,10} = 2.228`). `drop`/`munmap` is timed **separately outside the call timer** via `Instant` + `getrusage` delta. Peak RSS comes from isolated single-arm subprocesses (`data/isolated_rss.csv`).

### 2A. Pure Delivery Ceiling (`memcpy`, pre-decoded chunk sources, `4T`, `1.07 GB`)

| Arm | Call GM (ms) [95% CI] | Call GB/s | Drop med (ms) | Total GM (ms) | Total GB/s | `usr` med (ms) | `sys` med (ms) | `minflt` mean | `AnonHugePages` | Isolated `maxrss` (MiB) | Call vs `calloc` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `control_vec_zero_bug` | 263.14 [193.24, 358.34] | 4.08 | 35.62 | 302.37 | 3.55 | 110.3 | 598.1 | 262,096 | 0 KiB | 1,373.3 | 1.182 [0.923, 1.515] |
| `fresh_calloc_direct` | **222.56 [196.29, 252.34]** | **4.82** | 35.88 | 260.34 | 4.12 | 107.4 | 568.0 | 262,096 | 0 KiB | 1,373.0 | 1.000 |
| `fresh_uninit_direct` | 238.61 [203.34, 280.01] | 4.50 | 35.13 | 275.52 | 3.90 | 112.0 | 578.0 | 262,096 | 0 KiB | 1,373.3 | 1.072 [0.937, 1.226] |
| `fresh_thp_madvise` | 361.57 [171.45, 762.51] | 2.97 | **3.07** | 366.62 | 2.93 | 150.1 | **855.5** | **527** | **1,048,576 KiB** | 1,373.6 | 1.625 [0.845, 3.125] |
| `fresh_prefault_seq` | 502.45 [463.99, 544.11] | 2.14 | 35.57 | 538.44 | 1.99 | 226.2 | 354.7 | 262,096 | 0 KiB | 1,373.4 | 2.258 [1.953, 2.610] |
| `fresh_parallel_touch` | 259.22 [209.43, 320.84] | 4.14 | 36.18 | 296.50 | 3.62 | 235.4 | 428.1 | 262,096 | 0 KiB | 1,373.3 | 1.165 [0.955, 1.421] |
| `streaming_recycled` | **61.21 [51.01, 73.45]** | **17.54** | **0.00** | **61.21** | **17.54** | 142.2 | **1.9** | **0** | 0 KiB | **349.5** | **0.275 [0.231, 0.327]** |

Key takeaways (`memcpy` `4T` `1.07 GB`):
- **Fresh 4 KiB pages are 3.64× slower than streaming (`4.82` vs `17.54 GB/s`)** and **4.26× slower drop-included (`4.12` vs `17.54 GB/s`)**. On `wd-256` (`1x`, `268 MB`, `4T`), the gap is even sharper: `fresh_calloc_direct` **`5.64 GB/s`** (`drop = 9.85 ms`, `4.63 GB/s` tot) vs `streaming_recycled` **`23.60 GB/s`** (`drop = 0.00 ms`, `minflt = 0`).
- **`fresh_uninit_direct` buys ZERO speed over `fresh_calloc_direct` (`1.072 [0.937, 1.226]`):** On Linux, both `calloc(exact_len, 1)` and `Vec::with_capacity(exact_len)` above glibc's `M_MMAP_THRESHOLD` (128 KiB) lower to `mmap(MAP_ANONYMOUS)` demand-zero pages, skipping eager `memset`. Keep `vec![0u8; exact_len]` (100% safe Rust).
- **`control_vec_zero_bug` note in `memcpy`:** Because `Vec::resize` doubles capacity via `realloc` (`mremap`), Linux only faults pages that are *written* (here at the trigger point, `buf.resize(2x, 0)` eagerly zeroes/triggers `mremap` + write). In `deflate` `1T` (`wd-256`, below), `run::<u8>` doubles at 99.65% completion and explicitly copies + zeroes **268 MiB**, causing `+65,557` extra `minflt` and `+256.5 MiB` RSS.

### 2B. Real Safe `fast.rs` DEFLATE Decode Slabs (`4T`, `1.07 GB` output + `1T` `wd-256` bug control)

Each slab is a single contiguous allocation carved into disjoint `[WINDOW + chunk_out_len + SLACK]` slots decoded in parallel via `fast::Decoder::decode_chunk_with_window` (safe default build).

| Workload / Arm | Call GM (ms) [95% CI] | Call GB/s | Drop med (ms) | Total GM (ms) | Total GB/s | `usr` med (ms) | `sys` med (ms) | `minflt` mean | `AnonHugePages` | Isolated `maxrss` (MiB) | Call vs `calloc` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **`deflate` `4x` `4T` (`1.07 GB`)** | | | | | | | | | | | |
| `fresh_calloc_slab` | **531.73 [501.85, 563.39]** | **2.02** | 53.54 | 585.15 | 1.83 | 1,051.4 | 445.6 | 263,316 | 0 KiB | 1,378.2 | 1.000 |
| `fresh_mmap_4k_slab` | 559.55 [529.27, 591.57] | 1.92 | 51.74 | 610.63 | 1.76 | 1,028.5 | 438.6 | 263,316 | 0 KiB | 1,378.0 | 1.052 [0.977, 1.133] |
| `fresh_thp_madvise_slab` | 1,506.73 [1,115.75, 2,034.70] | 0.71 | **3.12** | 1,510.39 | 0.71 | 981.3 | **4,742.0** | **535** | **1,054,720 KiB** | 1,379.7 | **2.834 [2.134, 3.763]** |
| `fresh_prefault_seq_slab` | 837.37 [798.67, 877.94] | 1.28 | 50.68 | 888.81 | 1.21 | 1,042.5 | 394.3 | 263,344 | 0 KiB | — | 1.575 [1.468, 1.690] |
| `fresh_parallel_touch_slab` | 601.91 [566.73, 639.27] | 1.78 | 50.26 | 656.25 | 1.64 | 1,045.2 | 447.5 | 263,344 | 0 KiB | — | 1.132 [1.067, 1.201] |
| `streaming_recycled` | **389.15 [363.27, 416.87]** | **2.76** | **0.00** | **389.15** | **2.76** | 993.0 | **2.2** | **0** | 0 KiB | **349.5** | **0.732 [0.683, 0.784]** |
| **`deflate` `1x` `1T` (`268 MB`)** | | | | | | | | | | | |
| `control_1t_doubling_bug` | 506.87 [484.80, 529.95] | 0.53 | 19.87 | 529.14 | 0.51 | 274.0 | **223.3** | **131,081** | 0 KiB | **834.1** | **1.292 [1.187, 1.406]** |
| `repaired_1t_exact_calloc` | 400.46 [338.88, 473.23] | 0.67 | 10.75 | 412.40 | 0.65 | 256.5 | 97.5 | 65,524 | 0 KiB | 577.9 | 1.021 [0.903, 1.153] |
| `fresh_calloc_slab` | 392.30 [352.64, 436.42] | 0.68 | 15.61 | 408.34 | 0.66 | 250.6 | 111.1 | 65,829 | 0 KiB | — | 1.000 |
| `streaming_recycled` | **265.15 [242.10, 290.40]** | **1.01** | **0.00** | **265.15** | **1.01** | 248.4 | **0.3** | **0** | 0 KiB | — | **0.676 [0.651, 0.702]** |

On `deflate` `4x` `2T`, the same pattern holds: `streaming_recycled` `619.09 ms` (`1.73 GB/s`, `sys = 1.3 ms`) vs `fresh_calloc_slab` `848.22 ms` (`1.27 GB/s`, `drop = 45.62 ms`, `sys = 430.0 ms`) vs `fresh_thp_madvise_slab` `2,630.27 ms` (`0.41 GB/s`, `sys = 4,680.4 ms`, `drop = 3.09 ms`).

---

## 3. Diagnostic: `mmap_lock` Scaling (`1 → 2 → 4T`) & THP `MADV_HUGEPAGE` Paradox

### 3A. Pure Page-Touch Scaling (`4x wd-256` = `1.07 GB`, `262,096` 4 KiB pages)

| Arm (`stride`) | `t` | Touch GM (ms) | Touch GB/s | `ns / 4 KiB` | `usr` (ms) | `sys` (ms) | `minflt` | `drop` (ms) | `drop` `ns/4KiB` | `AnonHugePages` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `touch_4k_par` (`4 KiB`, `MADV_NOHUGEPAGE`) | 1 | 435.54 | 2.46 | 1,661.7 | 40.0 | 344.9 | 262,096 | 35.63 | 135.9 | 0 MiB |
| `touch_4k_par` (`4 KiB`, `MADV_NOHUGEPAGE`) | 2 | 258.09 | 4.16 | 984.7 | 46.2 | 409.4 | 262,096 | 38.87 | 148.3 | 0 MiB |
| `touch_4k_par` (`4 KiB`, `MADV_NOHUGEPAGE`) | 4 | **191.25** | **5.61** | **729.7** | 31.6 | **457.2** | 262,096 | 39.18 | **149.5** | 0 MiB |
| `touch_thp_par` (`4 KiB`, `MADV_HUGEPAGE`) | 1 | 429.55 | 2.50 | 1,638.9 | 4.0 | 155.3 | 512 | 2.85 | 10.9 | 1,024 MiB |
| `touch_thp_par` (`4 KiB`, `MADV_HUGEPAGE`) | 2 | 172.46 | 6.22 | 658.0 | 5.7 | 165.3 | 512 | 3.32 | 12.7 | 1,024 MiB |
| `touch_thp_par` (`4 KiB`, `MADV_HUGEPAGE`) | 4 | **135.66** | **7.91** | **517.6** | 3.5 | **182.9** | **512** | **3.35** | **12.8** | **1,024 MiB** |
| `touch_thp_2m_par` (`2 MiB`, `MADV_HUGEPAGE`) | 1 | 231.95 | 4.63 | 885.0 | 0.0 | 152.3 | 512 | 2.84 | 10.8 | 1,024 MiB |
| `touch_thp_2m_par` (`2 MiB`, `MADV_HUGEPAGE`) | 2 | 211.80 | 5.07 | 808.1 | 0.2 | 170.8 | 512 | 3.34 | 12.8 | 1,024 MiB |
| `touch_thp_2m_par` (`2 MiB`, `MADV_HUGEPAGE`) | 4 | 198.51 | 5.41 | 757.4 | 0.4 | 203.2 | 512 | 3.24 | 12.4 | 1,024 MiB |

Measured facts on this Linux `6.18.65` VM:
1. **`4 KiB` parallel fault scaling is sublinear even at 4 threads:** `1 → 2 → 4T` achieves `1.00× → 1.69× → 2.28×` (**57% parallel efficiency at 4T**), while total `sys` CPU climbs `+32.5%` (`344.9 → 409.4 → 457.2 ms`). Sequential pre-faulting (`fresh_prefault_seq`) is strictly worse than parallel first-touch (`502.45` vs `222.56 ms` on `memcpy` `4T`; `837.37` vs `531.73 ms` on `deflate` `4T`).
2. **THP `MADV_HUGEPAGE` delivers 100% promotion, 512× fewer faults, and 12.1× faster `munmap`:** `minflt` drops `262,096 → 512`, `AnonHugePages` rises `+1,048,576 KiB` (`1,024 MiB`), and median `drop`/`munmap` drops **`142.7 ns/4 KiB` (`35–54 ms`) → `11.8 ns/4 KiB` (`2.8–3.3 ms`)**.
3. **THP `MADV_HUGEPAGE` verdict — bimodal kernel `sys` cliff (NOT guest compaction!):** Under real workloads (`memcpy` & `deflate`), `fresh_thp_madvise` swung bimodally from `256.3 ms` (`sys = 261.9 ms`, faster than `4 KiB`!) to **`1,711.0 ms` (`sys = 5,318.4 ms`, 6.7× slower!)** even in a fresh isolated process. Direct `/proc/vmstat` delta measurement on a `1,711.0 ms` `memcpy 4T` spike proved:
   - `thp_fault_alloc: +512` (100% promoted!)
   - `compact_stall: 0` (NOT guest direct compaction!)
   - `pgfault: +92,411` (from `prepare_corpus` setup, not the timed 1 GiB THP region)
   - `call_sys_ms = 5,318.4 ms` over `1,711.0 ms` wall (`3.1` cores spinning inside `alloc_pages_vma(order=9)` / `clear_huge_page()` / KVM host-side 2 MiB backing or lock contention).
   - **Action**: Do NOT assume `MADV_HUGEPAGE` is free or reliably fast; benchmark `4 KiB`, `MADV_HUGEPAGE`, **and pre-reserved `MAP_HUGETLB`** directly on bare-metal i9-10900K before adopting THP.

---

## 4. Repaired 1T `zcat` vs Controls (`wd-256.json.gz`, `stdout -> /dev/null`)

Measured from a **tiny Python parent** (`data/zcat_clean_rss.csv`, 1 warmup + 11 paired shuffled rounds, `os.wait4`) so `maxrss` is **100% uncontaminated by parent allocations**:

| Binary / Arm | Wall GM (ms) [95% CI] | MB/s | `usr` med (ms) | `sys` med (ms) | `minflt` mean | Peak RSS (MiB) |
|---|---:|---:|---:|---:|---:|---:|
| `igzip` 2.31.0 (`-dc`) | **277.52 [265.44, 290.15]** | **967.1** | 259.4 | 8.0 | 718 | **10.1** |
| **`upigz-repaired-stream-P1`** (safe, 1.03 MiB sink) | **302.56 [289.75, 315.94]** | **887.0** | 266.6 | **27.8** | **10,301** | **40.6** |
| `libdeflate-gunzip` 1.19 (`-dc`) | 355.21 [347.14, 363.46] | 755.6 | 246.1 | 102.3 | 66,299 | 294.7 |
| `rapidgzip` 0.16.2 (`-dc -P1`) | 368.40 [361.09, 375.86] | 728.5 | 320.3 | 40.0 | 19,465 | 77.8 |
| `upigz-repaired-alloc-P1` (`want_len + 1M + SLACK`) | 412.79 [401.21, 424.70] | 650.2 | 274.0 | 135.7 | 75,560 | 295.5 |
| `rapidgzip` 0.16.2 (`-dc -P4`) | 417.38 [404.18, 431.02] | 643.0 | 901.1 | 185.3 | 88,417 | 321.8 |
| `upigz-unmod-P1` (`7e092a6`, `want_len + 128K`) | 546.54 [534.24, 559.12] | 491.1 | 289.5 | 251.2 | 141,113 | **552.0** |

**Clean causal breakdown (100% safe Rust, zero algorithmic change to `fast.rs`):**
1. Fixing `src/main.rs:531`'s `want_len + (1 << 17)` → `want_len + (1 << 20) + SLACK` eliminates the `2×` buffer-doubling bug at `99.65%` completion: **`491.1 → 650.2 MB/s` (`+32.4%`)**, `-65,553 minflt`, **`-256.5 MiB` RSS** (`552.0 → 295.5 MiB`).
2. Replacing the whole-member buffer with a **bounded `1.03 MiB` sliding-window streaming sink** (`Decoder::decode_stream_sink`, fused streaming CRC-32 + `stdout.write_all`): **`650.2 → 887.0 MB/s` (`1.81×` faster than `unmod`!)**, `-65,259 minflt`, **`-254.9 MiB` RSS** (`295.5 → 40.6 MiB`) — **beating `libdeflate-gunzip` (`+17.4%`), `rapidgzip -P1` (`+21.8%`), and `rapidgzip -P4` (`+37.9%`)**, and trailing `igzip` by just **`8.3%`** (`~30.5 MiB` of the remaining `40.6 MiB` RSS and `~9,600` of `10,301` `minflt` come solely from `std::fs::read` loading the 40 MB `.gz` into RAM).
3. *Attribution rule*: Do **not** credit any Wave 2 algorithmic candidate for fixing `main.rs:531`'s doubling bug or switching whole-member `zcat` to a streaming sink.

---

## 5. B5-Style Safety Argument for `fresh_uninit_direct`

`fresh_uninit_direct` uses exactly two `unsafe` lines in [src/main.rs](src/main.rs):

1. `write_all_uninit(dst: &mut [MaybeUninit<u8>], src: &[u8])`: `ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr().cast::<u8>(), src.len())`.
   - **Disjointness / non-overlap**: `dst` (`&mut`) and `src` (`&`) cannot alias under Rust's borrowing rules.
   - **Bounds & alignment**: `assert_eq!(dst.len(), src.len())` immediately precedes the copy; `u8` and `MaybeUninit<u8>` both have alignment `1`, and `src` is a live initialized slice of length `src.len()`.
   - **Postcondition**: Every byte of `dst` is initialized on return.
2. `buf.set_len(exact_len)` after `thread::scope`:
   - `buf.spare_capacity_mut()[..exact_len]` is partitioned by safe `split_at_mut` (`split_disjoint_mut`) into disjoint slices whose lengths sum to `exact_len`.
   - Worker threads return exact byte counts written into their disjoint slices; `thread::scope` joins all threads before returning; `assert_eq!(written, exact_len)` confirms every byte in `0..exact_len` was initialized (and a panic inside any worker unwinds before `set_len` executes, so `Vec::drop` drops `len == 0` initialized elements).
- **Empirical verdict**: **Reject `unsafe` `MaybeUninit` for fresh output on Linux.** It provides **0%** speedup (`1.072 [0.937, 1.226]` vs `fresh_calloc_direct`) because `MAP_ANONYMOUS` is already demand-zero.

---

## 6. Updated Fresh-Output Memory Floor on i9-10900K (3–5 vs 8–10 GB/s)

### Explicitly separating **proved/measured** vs **extrapolated**

- **External anchor (`EXTERNAL_ANCHOR_MIBZ2`, from `COST-MODEL.md`):** i9-10900K (`10C/20T`, `4.9 GHz` all-core turbo, `eff_cores = 8.88`, `35.0 GB/s` dual-channel DDR4 mixed R+W): `3,049 kernel + 892 user = 3,941 cyc / 4 KiB` = **`0.804 us / 4 KiB`** = **`0.962 cyc/B`** CPU = **`5.09 GB/s` per core** pure fault+zero ceiling.
- **Measured on this cloud VM (`MEASURED_VM`, indicative ratios/mechanisms only):**
  - `4 KiB` `munmap`/`drop` median: **`142.7 ns / 4 KiB`** (`0.035 ns/B`; compares closely to `COST-MODEL.md`'s inferred `0.045 ns/B` = `184 ns/4 KiB`).
  - `THP 2 MiB` `munmap`/`drop` median: **`11.8 ns / 4 KiB`** (**`12.1×` lower**!).
  - `4 KiB` parallel fault scaling `1 → 4T`: **`2.28×`** (`eff_4t = 0.57`, `sys` climbs `+32.5%`).
  - `MADV_HUGEPAGE` under `defrag=madvise` achieved 100% promotion (`thp_fault_alloc = +512`, `compact_stall = 0`) but exhibited bimodal `sys` spikes (`262 → 5,318 ms`).
- **Extrapolated i9-10900K 10T budget table (`EXTRAPOLATED_I9`, awaiting bare-metal i9 measurement):**

| Target (GB/s) | Wall ns/B | 10T CPU budget (cyc/B) | `4 KiB` pf CPU (cyc/B) | `%` of 10T CPU | Cores burned on pf | `4 KiB` faults/s | Wall ns/fault budget | DDR4 budget (`35 GB/s`) | Aux DRAM left (`-1.50 out -0.15 in`) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **3.0** | 0.333 | 14.50 | 0.96 | 6.6% | 0.59 | 0.73M/s | 1,365 ns | 11.67 B/B | 10.02 B/B |
| **4.0** | 0.250 | 10.88 | 0.96 | 8.8% | 0.79 | 0.98M/s | 1,024 ns | 8.75 B/B | 7.10 B/B |
| **5.0** | 0.200 | 8.70 | 0.96 | 11.1% | 0.98 | 1.22M/s | 819 ns | 7.00 B/B | 5.35 B/B |
| **8.0** | 0.125 | 5.44 | 0.96 | **17.7%** | **1.57** | **1.95M/s** | **512 ns** | 4.38 B/B | **2.73 B/B** |
| **9.0** | 0.111 | 4.83 | 0.96 | **19.9%** | **1.77** | **2.20M/s** | **455 ns** | 3.89 B/B | **2.24 B/B** |
| **10.0** | 0.100 | 4.35 | 0.96 | **22.1%** | **1.96** | **2.44M/s** | **410 ns** | 3.50 B/B | **1.85 B/B** |

### Verdict

1. **3–5 GB/s fresh-output (i9-10900K):** **Comfortable even with 4 KiB pages** (`<= 11.1%` CPU / `< 1` core on faults, `>= 819 ns/fault`, `5.35–10.02 B/B` aux DRAM headroom). Safe `vec![0u8; exact_len]` is optimal — zero need for `MaybeUninit`.
2. **8–10 GB/s fresh-output (i9-10900K):** **Strongly constrained by BOTH 4 KiB page faults AND `munmap`:**
   - Pure 4 KiB fault+zero burns **`1.57–1.96` full cores** (`17.7–22.1%` of 10T budget), leaving only **`2.8–3.9 cyc/B`** for ALL decode + repr + Pass-2 + CRC + `munmap` combined.
   - Our measured `4 KiB` parallel scaling (`eff_4t = 0.57` at just 4 threads) reinforces `COST-MODEL.md`'s warning: `mmap_lock`/zone-lock contention threatens a **~6.8–8.5 GB/s hard wall** on fresh 4 KiB pages at `1.95–2.44M faults/s` (`<= 410–512 ns/fault`).
   - Serialized `munmap`/TLB shootdown (`142.7 ns/4 KiB` measured on VM; `184 ns/4 KiB` estimated on i9) adds **`0.035–0.045 ns/B`** — eating **`28–45%` of the wall time budget at 8–10 GB/s** (`0.125–0.100 ns/B`) unless `drop` is excluded or reduced **12×** with 2 MiB hugepages (`11.8 ns/4 KiB`).
   - **Recommended architecture:**
     - **Primary target (streaming CLI / `zcat`)**: **Bounded recycled chunk buffers** (`0` per-call faults, `0` `munmap`, `~40 MiB` RSS or less with streaming input). Proven here to turn 1T `zcat` into `887.0 MB/s` (`1.81×` unmod) and lift `4T 1.07 GB` `memcpy` from `4.82` → **`17.54 GB/s`** (`3.64×`) and real `deflate` from `2.02` → **`2.76 GB/s`** (`1.37×`).
     - **If whole-member fresh output is required at 8–10 GB/s on i9**: Use **safe `vec![0u8; exact_len]`** for the 4 KiB baseline, and test **pre-reserved `MAP_HUGETLB` (2 MiB)** alongside `MADV_HUGEPAGE` on bare-metal i9 (do not trust VM `MADV_HUGEPAGE` latency verbatim due to the observed bimodal `sys` spike with `compact_stall = 0`).

---

## Reproduce

```bash
export CARGO_TARGET_DIR=/home/antigravity/wt/w2-fresh-memory/target
cargo test --manifest-path research/w2_fresh_memory/Cargo.toml
cargo build --release --manifest-path research/w2_fresh_memory/Cargo.toml
"$CARGO_TARGET_DIR/release/w2_fresh_memory" suite /home/antigravity/upigz-corpora/wd-256.json.gz research/w2_fresh_memory/data 11
"$CARGO_TARGET_DIR/release/w2_fresh_memory" deflate-s4 /home/antigravity/upigz-corpora/wd-256.json.gz research/w2_fresh_memory/data/deflate_s4_t24.csv 11 2,4
"$CARGO_TARGET_DIR/release/w2_fresh_memory" rss-zcat /home/antigravity/upigz-corpora/wd-256.json.gz research/w2_fresh_memory/data 11
python3 research/w2_fresh_memory/analyze.py
```

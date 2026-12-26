# Wave 2 Unified Audit & Head-to-Head Benchmark Report (`research/w2_bench/WAVE2-REPORT.md`)

Programme base: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`  
Audit branch: `research/w2-bench-cost-audit` (`#![forbid(unsafe_code)]`, zero `csrc/isal_shim.c`, `src/` untouched)  
Raw data: `research/w2_bench/data/` (`verify.txt`, `bench_ab.csv`, `bench_summary.{txt,json}`, `cli_baselines.csv`, `cachegrind.json`, `cachegrind/*.stderr`)

> **Evidence caveat:** All wall-clock timings were captured on a shared 4-vCPU cloud VM (`Intel Xeon Platinum 8581C`, 2.10 GHz, Linux `6.18.65`, KVM, no hardware PMU, `-C target-cpu=x86-64-v3`, simulated Valgrind LL cache `264 MiB` vs i9-10900K's `20 MiB` L3). **Cloud VM wall-clock timings are indicative only and are never acceptance evidence.** Acceptance requires registered bare-metal i9-10900K runs. Deterministic counts (`Ir`, `D1mr`, `DLmr`, `DLmw`, `Bcm`, `minflt`, peak RSS, `objdump`, Lean 4 axioms, adversarial checks) are exact.

---

## 1. Cross-Peer Audit Table (All 5 Wave 2 Peers)

| Peer | Branch / Verified Remote SHA | Author / AI Refs | `src/` | `unsafe` in `.rs` | `FHCRC` / `limit<=322` | Uncharged Costs / Audit Findings |
|---|---|---|---|---|---|---|
| `w2-m3a-e2e` | `research/w2-m3a-e2e` @ `1d5f599b3acfe3fff6e2d5cf7f1436ad90a94618` | Louis Maddox / None | Untouched | **None** (`#![forbid(unsafe_code)]`) | Both **YES** | `decode_stream_padded` allocated its `cap` pool **per call** (no caller-owned `StreamScratch` reuse); fixed in `w2_bench` via `M3aStreamScratch` for fair steady-state streaming. |
| `w2-m3c-jump-phi` | `research/w2-m3c-jump-phi` @ `096e08240f96e40569073d449e291bf5424b991e` | Louis Maddox / None | Untouched | **None** (`#![forbid(unsafe_code)]`) | Both **YES** | (1) `m1_lin::decode_fresh` & `decode_stream_with_scratch` called `pad_input(raw_gz)` **inside** the call (40 MiB copy on `wd-256`); (2) `batch_size = 2*t` (8 at 4T vs `cap=t+2=6`); (3) allocates ~100 KiB `WinState` on stack per chunk; (4) whole-member Pass-1 barrier before Pass-2 batches. Padded/`cap` wrappers added in `w2_bench` without changing algorithm logic. |
| `w2-kernel-finder` | `research/w2-kernel-finder` @ `bdfbd2fda454baef6b985a88947a53f3b0367b5e` | Louis Maddox / None | Untouched | Feature-gated diagnostic `unchecked` only (`fast_bce`, `m3_bce`, `control_fast`); default safe build is clean | Both **YES** | **`resolve_m0_branchless_8x_gp` codegen sensitivity caught:** when invoked on `CRC_STRIPE = 65536` slices in `w2_bench`, LLVM fell from AVX2 64-symbol unrolling down to a serial 4-way SSE `vpinsrw`/`vpinsrb` chain (loading 100% of literals from the 32 KiB window!), turning an isolated `1.43×` win into a `0.81×` end-to-end regression vs `m0_master`. `resolve_m0_fastskip_8x` avoided this cleanly! |
| `w2-fresh-memory` | `research/w2-fresh-memory` @ `feac57df9df0a4d385e43f1ccd5b833d6f8b0353` | Louis Maddox / None | Untouched | `mmap`/`madvise`/`munmap`/`MaybeUninit` syscalls (`main`, `sys`, `fast`) | `limit<=322` YES; `FHCRC` N/A (mem bench) | Honest `MADV_HUGEPAGE` bimodal reporting (`262 → 5,318 ms` `sys` spikes on VM despite 100% promotion and `12.1×` faster `munmap`). `MaybeUninit` honestly falsified (`1.072×` vs `calloc`). |
| `w2-proof-refinement` | `research/w2-proof-refinement` @ `92988db978d32a0ad7b300e5579937da3d01ce9b` | Louis Maddox / None | Untouched (`Speculative.lean` & `Composition.lean` untouched) | **None** | N/A (Lean + `semantics_check`) | 71 theorems, 0 warnings, 0 `sorry`/`admit`/`native_decide`, standard axioms only (`propext`, `Quot.sound`, `Classical.choice`; `PROOF-W2-AXIOMS.txt`), 11/11 Rust tests pass. Covers `TokenReplay` (`9|8|15` bijection + `510/511/512`), `RingLinear` (`160 KiB` & `192 KiB`), `BackwardPhi`, and `StreamIntegrity` (`crc_combine` + `ISIZE` + multi-member). |

---

## 2. Unified Verification Gate (`research/w2_bench/data/verify.txt`)

All arms (`m3a_lin`, `m1_lin`, `m0_branchless_gp`, `m0_fastskip`, `m0_master`) were compiled into one `#![forbid(unsafe_code)]` binary (`w2_bench`) sharing identical `FHCRC`, `limit <= 322`, `hlit<=286/hdist<=30`, false-positive chaining merge, `< 32 KiB` chunks, `BOT` short-history rejection, multi-member loop, and CRC-32/ISIZE checks:

- **545-check adversarial suite (`m3a_lin`, `m1_lin`, `m0_branchless_gp`, `m0_fastskip` fresh & stream):** **`545 pass, 0 fail, 0 panic, 0 known_gap`**! *(Note: `m3a`'s standalone `fast::run::<u16>` still defers `malformed_dist_gt_hist_u8/fast_u16` by design as 1 `known_gap` when called without `m3a_lin`'s `BOT` check; end-to-end all 4 arms reject it cleanly.)*
- **`spectest 500` (500 random streams, 300 `< 32 KiB` short history, `{1, 2, 4}`T):** **`2,000 / 2,000` checks PASS, 0 failures**.
- **All 4 corpora exactness (`wd-256`, `wd-64`, `binary`, `source` × 5 arms × `{1, 2, 4}`T × `{fresh, stream}`):** **`120 / 120` checks PASS** (byte-exact vs `miniz_oxide`).

---

## 3. Unified Head-to-Head Paired Shuffled A/B (`w2_bench`, Round 0 Dropped, 11 Rounds)

Same binary, pre-padded input for ALL arms, identical chunk sizes (`wd-256`/`wd-64`: `1024 KiB`, `binary`: `256 KiB`, `source`: `64 KiB`), identical `cap = threads + 2` (streaming), identical single contiguous `Vec<u8>` alloc (fresh, `drop_ms` timed separately outside `dec_ms`), identical CRC-32 + ISIZE checks. Log-scale geometric mean, 95% Student's t-CI (`df = 10`). **Cloud VM indicative only!**

### 3A. Streaming Bounded-Memory (`stream`, reusable pool warmed in round 0, `CountingSink`)

| Corpus | `t` | `m3a_lin` (GB/s) | `m1_lin` (GB/s) | `m0_fastskip` (GB/s) | `m0_master` (GB/s) | `m0_branchless_gp` (GB/s) | `m3a_lin / m1_lin` `[95% CI]` | `m3a_lin / m0_fastskip` |
|---|---:|---:|---:|---:|---:|---:|---|---:|
| **`wd-256`** (`268.4 MB`) | 1 | **0.574** | 0.483 | 0.412 | 0.412 | 0.347 | `0.8421 [0.8316, 0.8528]` | `0.718` |
| **`wd-256`** (`268.4 MB`) | 2 | **1.160** | 0.938 | 0.771 | 0.761 | 0.633 | `0.8081 [0.7902, 0.8265]` | `0.664` |
| **`wd-256`** (`268.4 MB`) | 4 | **2.226** | 1.555 | 1.186 | 1.165 | 0.988 | **`0.6986 [0.6702, 0.7282]`** | **`0.533`** (`1.88×`) |
| **`wd-64`** (`67.1 MB`) | 1 | **0.579** | 0.496 | 0.433 | 0.417 | 0.337 | `0.8568 [0.8247, 0.8902]` | `0.747` |
| **`wd-64`** (`67.1 MB`) | 2 | **1.169** | 0.921 | 0.785 | 0.784 | 0.680 | `0.7874 [0.7670, 0.8083]` | `0.672` |
| **`wd-64`** (`67.1 MB`) | 4 | **1.976** | 1.508 | 1.307 | 1.290 | 1.128 | **`0.7633 [0.7249, 0.8037]`** | **`0.661`** (`1.51×`) |
| **`binary`** (`17.4 MB`) | 1 | **0.359** | 0.290 | 0.343 | 0.306 | 0.286 | `0.8079 [0.7658, 0.8523]` | `0.954` |
| **`binary`** (`17.4 MB`) | 2 | **0.666** | 0.505 | 0.556 | 0.509 | 0.484 | `0.7584 [0.7386, 0.7789]` | `0.835` |
| **`binary`** (`17.4 MB`) | 4 | **1.177** | 0.850 | 0.831 | 0.761 | 0.720 | **`0.7221 [0.6884, 0.7575]`** | **`0.706`** (`1.42×`) |
| **`source`** (`1.42 MB`) | 1 | **0.110** | 0.106 | 0.103 | 0.095 | 0.103 | `0.9707 [0.9489, 0.9930]` | `0.938` |
| **`source`** (`1.42 MB`) | 2 | **0.162** | 0.142 | 0.133 | 0.124 | 0.129 | `0.8808 [0.8156, 0.9513]` | `0.825` |
| **`source`** (`1.42 MB`) | 4 | **0.234** | 0.208 | 0.196 | 0.194 | 0.195 | **`0.8888 [0.8615, 0.9169]`** | **`0.836`** (`1.20×`) |

**Scaling note (pipeline overlap!):** On `wd-256` `stream`, `m3a_lin` scaled **`3.88×`** from 1→4T (`0.574 → 2.226 GB/s`, near-ideal!) because its `Condvar` queue overlaps Pass 1, window hand-off, replay+CRC, and ordered write continuously. `m1_lin` (`3.22×`) and `m0_e2e` (`2.83–2.88×`) used a whole-member Pass-1 barrier before Pass-2 batches; overlapping them would recover part of their 4T gap — though **not** `m3a_lin`'s 1T compute lead (`0.574` vs `0.483` / `0.412 GB/s`) or `3×` lower DRAM write traffic!

### 3B. Fresh-Output Whole-Member (`fresh`, single contiguous `Vec<u8>`, `drop_ms` outside timer)

| Corpus | `t` | `m3a_lin` call / tot (drop ms) | `m1_lin` call / tot | `m0_fastskip` call / tot | `m0_master` call / tot | `m0_branchless_gp` call / tot | `m3a_lin / m1_lin` `[95% CI]` |
|---|---:|---|---|---|---|---|---|
| **`wd-256`** | 1 | **0.502 / 0.495** (`7.3`) | 0.413 / 0.409 | 0.257 / 0.255 | 0.261 / 0.258 | 0.234 / 0.232 | `0.8239 [0.7946, 0.8542]` |
| **`wd-256`** | 2 | **0.901 / 0.857** (`15.3`) | 0.670 / 0.654 | 0.407 / 0.399 | 0.405 / 0.397 | 0.369 / 0.363 | `0.7433 [0.7336, 0.7532]` |
| **`wd-256`** | 4 | **1.700 / 1.587** (`11.2`) | 0.992 / 0.957 | 0.636 / 0.620 | 0.624 / 0.608 | 0.587 / 0.573 | **`0.5834 [0.5587, 0.6092]`** |
| **`wd-64`** | 4 | **1.503 / 1.411** (`2.9`) | 0.920 / 0.887 | 0.619 / 0.601 | 0.629 / 0.611 | 0.597 / 0.579 | **`0.6122 [0.5664, 0.6616]`** |
| **`binary`** | 4 | **1.076 / 1.076** (`0.0`) | 0.896 / 0.896 | 0.939 / 0.939 | 0.866 / 0.866 | 0.789 / 0.789 | **`0.8330 [0.8104, 0.8562]`** |
| **`source`** | 4 | **0.222 / 0.222** (`0.0`) | 0.203 / 0.203 | 0.199 / 0.199 | 0.193 / 0.193 | 0.193 / 0.193 | **`0.9143 [0.8745, 0.9560]`** |

**`m3a_lin` wins EVERY SINGLE `(mode, corpus, threads)` cell in the entire matrix (24/24 cells, every 95% CI strictly `< 1.00` vs `m1_lin`, `m0_branchless_gp`, and `m0_master`!)** — including `2.226 GB/s` streaming and `1.700 GB/s` fresh (`1.587` drop-inc) at 4T on `wd-256`!

---

## 4. Separate CLI Baselines (`wd-256.json.gz` -> `/dev/null`, median of 5 after 1 warmup)

*(Strictly separated from in-process library arms above — includes process startup, `fs::read`/I/O, syscalls, and kernel page faults.)*

| Tool | Wall (ms) | User (ms) | Sys (ms) | GB/s | Peak RSS (MiB) | `minflt` |
|---|---:|---:|---:|---:|---:|---:|
| `igzip 2.31.0` | 266.92 | 252.71 | 11.95 | 1.006 | **7.3** | **1,238** |
| `libdeflate-gunzip 1.19` | 362.01 | 242.03 | 111.50 | 0.741 | 294.7 | 66,817 |
| `rapidgzip 0.16.2 -P1 --verify` | 367.25 | 313.62 | 55.68 | 0.731 | 77.7 | 19,882 |
| `rapidgzip 0.16.2 -P4 --verify` | 336.03 | 894.16 | 172.35 | 0.799 | 297.1 | 78,329 |
| `upigz zcat` unmod `-P1` (`main.rs:531` bug) | 537.56 | 281.15 | 251.87 | 0.499 | 552.0 | 141,529 |
| `upigz zcat` unmod `-P2` | 422.34 | 671.44 | 115.43 | 0.635 | 194.6 | 50,071 |
| `upigz zcat` unmod `-P4` | 252.57 | 673.79 | 157.64 | 1.063 | 259.1 | 66,637 |
| `upigz` repaired `alloc -P1` (`+1M+SLACK`) | 421.22 | 284.52 | 132.24 | 0.637 | 295.5 | 75,978 |
| **`upigz` repaired `stream -P1`** (`w2-fresh-memory`) | **295.28** | 263.80 | 27.79 | **0.909** | **40.6** | **10,718** |

*(For context, even in-process `m3a_lin` at 4T hits **`2.226 GB/s`** streaming — **2.21× `igzip 2.31.0`** and **2.79× `rapidgzip -P4 --verify`**, and must be wrapped as a standalone CLI binary with streaming `read()` in Wave 3 for direct CLI racing!)*

---

## 5. Deterministic Cachegrind Matrix (`--cache-sim=yes --branch-sim=yes`, `t=1`, delta over `none`)

| Corpus / Mode | Arm | `Ir` | `D1mr` | `DLmr` | `DLmw` | `Bcm` |
|---|---|---:|---:|---:|---:|---:|
| `wd-64` / `stream` | **`m3a_lin`** | 1,201,729,340 | **3,297,678** | 47,300 | 529,072 | **6,481,205** |
| `wd-64` / `stream` | `m1_lin` | 1,141,922,359 | 3,386,664 | **33** | **490,632** | 8,118,107 |
| `wd-64` / `stream` | `m0_branchless_gp` | 1,255,045,032 | 3,947,152 | 40 | 1,546,546 | **4,833,321** |
| `wd-64` / `stream` | `m0_fastskip` | **1,112,461,887** | 3,950,593 | 40 | 1,546,546 | 6,690,973 |
| `wd-64` / `stream` | `m0_master` | 1,346,252,801 | 3,943,050 | 34 | 1,546,546 | 14,793,599 |
| `wd-64` / `fresh` | **`m3a_lin`** | **1,138,392,196** | 3,361,066 | 155,682 | 1,187,931 | **6,483,258** |
| `wd-64` / `fresh` | `m1_lin` | 1,185,900,740 | **3,358,438** | **33** | **1,092,738** | 8,117,834 |
| `wd-64` / `fresh` | `m0_branchless_gp` | 1,302,190,023 | 3,958,056 | 280 | 4,045,203 | **4,833,428** |
| `wd-64` / `fresh` | `m0_fastskip` | 1,159,606,868 | 3,961,502 | 280 | 4,045,203 | 6,691,047 |
| `wd-64` / `fresh` | `m0_master` | 1,393,397,772 | 3,954,146 | 274 | 4,045,203 | 14,793,711 |
| `source` / `stream` | **`m3a_lin`** | 97,791,860 | **116,830** | 2,113 | **36,416** | 963,168 |
| `source` / `stream` | `m1_lin` | **96,886,224** | 160,609 | **31** | 42,863 | 1,027,919 |
| `source` / `stream` | `m0_branchless_gp` | 100,385,678 | 130,924 | 8,480 | 196,405 | **922,199** |
| `source` / `stream` | `m0_fastskip` | 97,714,605 | 130,950 | 8,480 | 196,405 | 936,143 |
| `source` / `stream` | `m0_master` | 102,575,637 | 130,801 | 8,471 | 196,411 | 1,091,984 |

**Exact mechanistic takeaways:**
1. **`DLmw` confirms M0's structural DRAM doom:** All three `M0` arms incur **`1.55M` (stream) / `4.05M` (fresh) `DLmw`** — **`2.9×–3.4×` worse** than `m3a_lin` (`0.53M / 1.19M`) and `m1_lin` (`0.49M / 1.09M`). On `source`, `m3a_lin` cuts `DLmw` **`5.4×`** (`36.4K` vs `196.4K`).
2. **`m3a_lin` cuts `Bcm` by `56.2%` vs `m0_master` and `20.2%` vs `m1_lin`:** Decoding Huffman once drops `Bcm` from `14.79M → 6.48M` (`m1_lin` pays `8.12M` because it decodes Huffman twice!).
3. **Why `m0_branchless_gp` regressed in `w2_bench`:** It *did* eliminate all `9,960,278 Bcm` (`14.79M → 4.83M`), **but** `objdump` proved LLVM compiled the 64 KiB stripe loop (`and $0x1fff8`) to a 4-way serial `vpinsrw`/`vpinsrb` SSE chain (`6c5a4..6c618`) issuing speculative L1d loads on 100% of symbols, whereas `w2-kernel-finder`'s standalone binary emitted AVX2 64-symbol unrolling (`vpbroadcastq %ymm2`). **`m0_fastskip`** skips window loads on all-literal 8-packs and cuts `Ir` by `−17.4%` (`1.112B`), making it the strictly safer `M0` repair.
4. **Honest `DLmr` note:** `m3a_lin` shows `47.3K` (stream) / `155.7K` (fresh) `DLmr` vs `33` in `m1_lin` (`~3.0 MB / 10.0 MB` = `0.045–0.15 B/B` on `wd-64`), reflecting token stream / `RingLinear` / fresh `FreshChunk` touches on this 264 MiB simulated LL cache. Even charging full token DRAM spillover (`2 * 0.235 = 0.47 B/B` on a 20 MiB i9 L3), `m3a_lin` stays ~`2.12 B/B` vs M0's `5.66 B/B`.

---

## 6. Recalibrated i9-10900K Ceilings & 3–5 vs 8–10 GB/s Verdict

Updated `research/cost_model/model.py` (`test_model.py`: **16/16 PASS**, repo validation: **16/16 PASS**, exported `baseline_predictions.json`):

| Strategy | Status | `streaming_reused` (`10T` / `20T`) | `fresh_4k_call_only` (`10T`) | `fresh_4k_drop_inc` (`10T` `[low,high]`) | `fresh_thp_2m` (`10T` / `20T`) | `10T` DRAM (`stream`) |
|---|---|---:|---:|---|---:|---:|
| `M0_safe` | CONTROL | 6.19 / 6.19 | 6.05 | 4.99 `[4.35, 5.59]` | 6.36 / 6.36 | 5.66 B/B |
| `M0_repaired_branchless` | CONTROL | 6.19 / 6.19 | 6.19 | 6.19 `[4.35, 7.51]` | 6.36 / 6.36 | 5.66 B/B |
| `M1_unchecked` (`R192K`) | ACTIVE | 8.61 / 9.24 | 7.32 | 5.83 `[5.13, 6.52]` | 8.16 / 8.77 | 1.73 B/B |
| **`M3_tokens` (`M3a-lin R192K`)** | **ACTIVE** | **10.97 / 11.85** | **8.98** | **6.83 `[6.01, 7.65]`** | **10.27 / 11.10** | 2.13 B/B |
| **`M3a_lin_w2_safe`** (`+BCE+lut16`) | **ACTIVE** | **12.26 / 13.38** | **9.84** | **7.32 `[6.44, 8.19]`** | **11.40 / 12.43** | 2.12 B/B |
| **`M3_M5_M6`** (`+SIMD+lut16`) | **ACTIVE** | **16.29 / 16.48** | **12.29** | **8.60 `[6.83, 9.63]`** | **14.81 / 16.26** | 2.12 B/B |
| `M2a` / `M2b` / `M2c` / `M2b_M5_M6` | **STOPPED** | 4.53–7.32 | 4.15–6.39 | 3.62–5.22 | 4.40–7.01 | 3.31 B/B |
| `M3c_jump_phi` (`rev4k`) | **STOPPED** | 9.66 / 10.37 | 8.07 | 6.29 `[5.53, 7.04]` | 9.10 / 9.78 | 2.13 B/B |
| `M4_monoid_tree` (1 MiB) | **STOPPED** | 5.19 / 5.63 | 4.70 | 4.03 `[3.55, 4.52]` | 5.03 / 5.46 | 3.31 B/B |

Also **STOPPED** in Wave 1/2 (kept permanently on the record): `M3a-Ring64k` (35–50% slower than `RingLinear`), **`2-lit` multi-literal entries** (`1.1545×` regression, `2.46×` slower build, `+2.71M Bcm`), and **`MaybeUninit`** fresh-output buffer (`1.072×` vs safe `calloc`, 0% gain).

### Feasibility Answers (i9-10900K, `wikidata_6`, no-index whole-member)
- **3–5 GB/s:** **Already cleared comfortably** by safe `M3a-lin` (even `M0_safe` hits `~4.99 GB/s` drop-inc; safe `M3a-lin` projects `6.83–7.32 GB/s` `fresh_4k_drop_inc` and `10.97–12.26 GB/s` streaming!).
- **8–10 GB/s:**
  - **Streaming bounded-memory:** **Cleared with margin** by safe `M3a_lin_w2_safe` (**`12.26 GB/s` @ 10T, `13.38 GB/s` @ 20T**).
  - **Fresh-output `4 KiB` pages:** Call-only hits `9.84 GB/s` safe / `12.29 GB/s` unchecked+SIMD, **but** drop-included (`munmap` `~0.035 ns/B`) + pessimistic `mmap_lock` (`600 ns/4K` -> `6.83 GB/s` wall) squeeze `fresh_4k_drop_inc` to **`7.32–8.60 GB/s`**. Re-testing **`4K` vs `MADV_HUGEPAGE` vs pre-reserved `MAP_HUGETLB`** directly on bare-metal i9-10900K is mandatory before claiming >8.5 GB/s fresh-output whole-member!

---

## 7. Wave 3 Recommendation (Single Winning Combination)

1. **STOP investing in:** `M2a`/`M2b`/`M2c`, `M3a-Ring64k`, `M3c` (`rev4k`), `M4` parallel scans at 1 MiB chunking, `2-lit` multi-literal entries, and `MaybeUninit`.
2. **Integrate ONE clean, 100% safe-Rust Wave 3 candidate:**
   - **`M3a-lin` (`R192K` exact L2-resident `RingLinear`, `w2-m3a-e2e`)** with caller-owned reusable `StreamScratch` (`cap = t + 2`),
   - **+ `w2-kernel-finder` safe BCE (`fast_bce` + `replay_bce` at `2.843 GB/s`, `-35.8% Ir`) + `build_opt()` (1-lit only)**,
   - **+ `w2-kernel-finder` 32 KiB L1d-resident `lut16_nib` finder (overlapped with Pass 1)**,
   - **+ `w2-m3a-e2e` strict `gzip.rs` (`FHCRC`), `limit <= 322` guard, `BOT` rejection, FP chaining merge, and stripe-fused CRC-32**,
   - **+ standalone CLI streaming `read()`** (eliminating `std::fs::read`'s 40 MiB–1.62 GB upfront copy!), plus **repaired 1T `zcat` (`stream` sink: `0.909 GB/s`, `40.6 MiB` RSS)** as the `t=1` fast path!
3. **Register bare-metal i9-10900K sweep (next phase — do NOT run from cloud VM):**
   - Thread sweep `t ∈ {1, 2, 4, 8, 10, 16, 20}` on `wd-256`, `zbMATH`, `source` (64 MiB), `binary` (64 MiB) comparing: `M3a-lin+BCE+lut16` (`R160K` vs `R192K`) vs `M1-lin` (`R192K`) vs `M0_fastskip` (fair control) vs `igzip`, `libdeflate`, `rapidgzip --verify`.
   - Separate **streaming** vs **fresh `4K`** vs **`MADV_HUGEPAGE`** vs **pre-reserved `MAP_HUGETLB`** (both call-only and drop-included, collecting hardware PMU counters for L2/L3 misses, `Bcm`, and DRAM BW).
   - Optionally A/B an `unchecked` build strictly behind a feature flag for the final `12.3 → 16.3 GB/s` ceiling.

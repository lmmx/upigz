# Wave 3 Integration Candidate Report (`research/integration_candidate/REPORT.md`)

Standalone, 100% safe-Rust (**`#![forbid(unsafe_code)]`**, zero `unsafe` anywhere in `src/`, zero `csrc/isal_shim.c` dependency) integration candidate crate combining every verified Wave 2 safe algorithmic & kernel win under one matched harness.

> **Environment caveat (indicative only):** All wall-clock timings were captured on a shared 4-vCPU cloud VM (`Intel Xeon Platinum 8581C`, 2.10 GHz, AVX2+BMI2 `x86-64-v3`, Linux KVM, no hardware PMU, simulated Valgrind LL cache `264 MiB` vs i9-10900K's `20 MiB` L3). **Cloud VM wall-clock timings are indicative only and are never acceptance evidence.** Acceptance requires registered bare-metal i9-10900K qualification. Deterministic counts (`Ir`, `D1mr`, `DLmr`, `DLmw`, `Bcm`, `minflt`, peak RSS, adversarial/spectest/corpus exactness) are exact.

---

## 1. Deliverables & Safety/Build Hygiene

- **Crate:** `research/integration_candidate/` (`upigz_integration_candidate`, `#![forbid(unsafe_code)]` on `src/lib.rs` and `src/main.rs`, `rg '\bunsafe\b' src/` matches doc comments only).
- **Root repo untouched:** `src/`, `Cargo.toml`, `build.rs`, `bench/workstation-queue.txt` are clean and unmodified at base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`.
- **Optional ISA-L patch (non-applied):** [`build-rs-optional-isal.patch`](build-rs-optional-isal.patch) gates `csrc/isal_shim.c` and `Arm::Isal` behind an off-by-default `isal = []` Cargo feature (leaving `cc` non-optional for Cargo compatibility and keeping the `igzip` CLI arm available) so qualification builds never fail with `i9-race/20261122T160855Z`. Verified with `git apply --check`.
- **Reproducible driver:** [`bench_repro.py`](bench_repro.py) — supports `--smoke` (fast build + unit tests + 1-round A/B) and full run (`verify` + 11-round A/B + CLI baselines via `os.wait4` + Cachegrind matrix).
- **Raw artifacts:** `data/` (`verify.txt`, `bench_ab.csv`, `bench_summary.{txt,json}`, `cli_baselines.csv`, `cachegrind.json`, `cachegrind/*.stderr`).

### Correctness & Symmetry Fixes Integrated
1. **`limit <= OUT_MARGIN (322)` fast-loop guard** in `fast_bce.rs` and `m1_lin.rs` (zero panic/overflow on small buffers).
2. **Strict RFC 1952 header/trailer verification:** `FEXTRA`, `FNAME`, `FCOMMENT`, `FHCRC` CRC-16, CRC-32 + `ISIZE` mod 2³², empty-input rejection, truncation handling, and trailing-garbage rejection.
3. **Kraft-completeness fix in `fast_bce::header_ok` (caught during Wave 3 integration):** an initial run showed `t=2,4` regressions in all `lut16_nib` arms because `fast_bce::header_ok` delegated to `dynamic_header` (which allows incomplete codes via `build_slow`) instead of `dynamic_header_strict`. Adding `codes_complete` checks for precode, literal/length, and distance tables inside `dynamic_header_strict` eliminated 100% of false-positive incomplete chunk starts and immediately flipped `m3a_lin_composed` to **24/24 faster vs `m3a_lin_base`**.
4. **Repaired `zcat` CLI (`main.rs`):** replaces unmodified `src/main.rs:531`'s `want_len + (1 << 17)` vs `1 << 20` 2×-doubling bug with bounded-memory streaming `m3a_lin_composed` (`cap = threads + 2`) by default (for all `t >= 1`, including `t=1`) and exact-size single-allocation `--fresh` mode.
5. **Input/scratch symmetry across all 5 arms:** identical pre-padded input outside timer, identical reusable caller-owned `StreamScratch` (`cap = threads + 2`, warmed in round 0), identical chunk sizes (`1024 KiB` wd-256/wd-64, `256 KiB` binary, `64 KiB` source), identical CRC-32 + `ISIZE` checks.

---

## 2. Composed Arms (Same Binary, Identical Contract)

| Arm | Composition |
|---|---|
| **`m3a_lin_composed`** | `R192K` exact L2-resident `RingLinear` + `fast_bce` (Pass 1) + `build_opt` (1-lit only, 4-sym/refill header) + `replay_u8_fast_bce_direct_crc_stripe` (Pass 2, safe 32 B AVX2 `vmovdqu`, zero window prefix copy) + `lut16_nib` (32 KiB L1d + stored-block fallback) + stripe-CRC + reusable `M3aStreamScratch` |
| **`m1_lin_composed`** | `R192K` `RingLinear` + `fast_bce` + `build_opt` + `lut16_nib` + safe 32 B AVX2 `body_known` + stripe-CRC + reusable `StreamScratch` |
| **`m0_branchless_composed`** | `u16` speculative decode via `fast_bce` + `build_opt` + `lut16_nib` + `resolve_m0_fastskip_8x` (branchless safe M0 resolve avoiding the W2 64 KiB stripe `vpinsrw` regression) + stripe-CRC + reusable `M0StreamScratch` |
| **`m3a_lin_base`** | Uncomposed Wave 2 `M3a-lin` ablation arm (scalar finder, original `build`, original `body_tokens_fused_lin`, original `replay_u8_fast_direct_crc_stripe`, `R192K`, reusable `M3aStreamScratch`) |
| **`m0_master`** | Unmodified control semantics reference (scalar finder, `fast_base`, exact `src/par.rs:236-238` hard-branch `resolve_m0_old`, reusable `M0StreamScratch`) |

---

## 3. Verification Gate (`data/verify.txt`)

- **`cargo test --release`:** **6/6 PASS** (`limit_le_out_margin_zero_panic`, `strict_fhcrc_and_flags_and_truncation`, `concat_multimember_all_five_arms` incl. empty + 2-byte `"[\n"` + payload, `stored_4m_lut16_nib_fallback_exact`, `overlapping_copies_dist_1_to_12_len_258`, `adversarial_suite_all_545_zero_gaps`).
- **Adversarial suite (all 5 arms × `fresh` & `stream` + `fast_bce` + `lut16_nib`):**
  **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**
- **`spectest 2000` (levels `0..=10` stored/fixed/dynamic, `1,200` `< 32 KiB` short-history streams, all 5 arms):**
  **`SPECTEST_SUMMARY streams=2000 short_lt32k=1200 checks=10000 failures=0`**
- **4-corpus exactness (`wd-256`, `wd-64`, `binary`, `source` × 5 arms × `{1, 2, 4}`T × `{fresh, stream}`):**
  **`CORPUS_SUMMARY checks=120 status=PASS`** (byte-exact vs `miniz_oxide`).

---

## 4. Matched Paired Shuffled A/B (`data/bench_ab.csv`, Round 0 Dropped, 11 Rounds)

Log-scale geometric mean, two-sided 95% Student's t-CI (`df = 10`). Ratio `< 1.00` means `m3a_lin_composed` is faster than `m3a_lin_base`. **Cloud VM indicative only!**

### 4A. Track B — Streaming Bounded-Memory (`stream`, reusable pool, `cap = t + 2`)

| Corpus | `t` | **`m3a_lin_composed`** | `m3a_lin_base` | `m1_lin_composed` | `m0_branchless_composed` | `m0_master` | Ablation `composed/base` `[95% CI]` |
|---|---:|---:|---:|---:|---:|---:|---|
| **`wd-256`** | 1 | **0.657** | 0.594 | 0.501 | 0.425 | 0.395 | **`0.9041 [0.8635, 0.9465]`** |
| **`wd-256`** | 2 | **1.265** | 1.084 | 0.913 | 0.732 | 0.680 | **`0.8569 [0.8195, 0.8960]`** |
| **`wd-256`** | 4 | **2.279** | 2.091 | 1.544 | 1.123 | 1.035 | **`0.9175 [0.8592, 0.9797]`** (`+9.0%`) |
| **`wd-64`** | 1 | **0.594** | 0.534 | 0.475 | 0.401 | 0.367 | **`0.8996 [0.8556, 0.9458]`** |
| **`wd-64`** | 2 | **1.139** | 1.011 | 0.867 | 0.732 | 0.689 | **`0.8875 [0.8328, 0.9458]`** |
| **`wd-64`** | 4 | **2.157** | 1.898 | 1.426 | 1.179 | 1.131 | **`0.8799 [0.8647, 0.8954]`** (`+13.6%`) |
| **`binary`** | 1 | **0.350** | 0.334 | 0.293 | 0.315 | 0.279 | `0.9531 [0.8770, 1.0357]` |
| **`binary`** | 2 | **0.638** | 0.618 | 0.501 | 0.515 | 0.456 | `0.9695 [0.8927, 1.0528]` |
| **`binary`** | 4 | **1.146** | 1.078 | 0.786 | 0.754 | 0.659 | **`0.9409 [0.8938, 0.9904]`** (`+6.3%`) |
| **`source`** | 1 | **0.121** | 0.104 | 0.114 | 0.107 | 0.089 | **`0.8589 [0.8343, 0.8843]`** |
| **`source`** | 2 | **0.181** | 0.158 | 0.155 | 0.144 | 0.126 | **`0.8722 [0.8307, 0.9158]`** |
| **`source`** | 4 | **0.252** | 0.217 | 0.212 | 0.206 | 0.180 | **`0.8642 [0.8372, 0.8920]`** (`+16.1%`) |

### 4B. Track A — Fresh-Output Whole-Member (`fresh`, call-only / drop-included, `drop_ms` outside call timer)

| Corpus | `t` | **`m3a_lin_composed`** (drop) | `m3a_lin_base` | `m1_lin_composed` | `m0_branchless_composed` | `m0_master` | Ablation `composed/base` `[95% CI]` |
|---|---:|---|---|---|---|---|---|
| **`wd-256`** | 1 | **0.548 / 0.540** (`6.9 ms`) | 0.495 / 0.488 | 0.421 / 0.416 | 0.259 / 0.256 | 0.245 / 0.243 | **`0.9023 [0.8677, 0.9383]`** |
| **`wd-256`** | 2 | **0.953 / 0.908** (`14.3 ms`) | 0.860 / 0.822 | 0.663 / 0.649 | 0.403 / 0.395 | 0.386 / 0.379 | **`0.9019 [0.8563, 0.9499]`** |
| **`wd-256`** | 4 | **1.828 / 1.685** (`12.9 ms`) | 1.627 / 1.505 | 0.956 / 0.920 | 0.615 / 0.600 | 0.597 / 0.582 | **`0.8901 [0.8447, 0.9379]`** (`+12.4%`) |
| **`wd-64`** | 1 | **0.537 / 0.523** (`3.2 ms`) | 0.486 / 0.475 | 0.388 / 0.381 | 0.219 / 0.216 | 0.211 / 0.208 | **`0.9050 [0.8928, 0.9173]`** |
| **`wd-64`** | 2 | **0.942 / 0.872** (`5.4 ms`) | 0.848 / 0.789 | 0.596 / 0.578 | 0.366 / 0.357 | 0.345 / 0.337 | **`0.9000 [0.8674, 0.9338]`** |
| **`wd-64`** | 4 | **1.576 / 1.456** (`3.4 ms`) | 1.395 / 1.293 | 0.858 / 0.826 | 0.581 / 0.565 | 0.545 / 0.528 | **`0.8856 [0.8578, 0.9143]`** (`+13.0%`) |
| **`binary`** | 1 | **0.355 / 0.355** (`0.0 ms`) | 0.326 / 0.326 | 0.282 / 0.282 | 0.185 / 0.178 | 0.170 / 0.164 | **`0.9172 [0.9050, 0.9296]`** |
| **`binary`** | 2 | **0.590 / 0.590** (`0.0 ms`) | 0.537 / 0.537 | 0.487 / 0.487 | 0.288 / 0.288 | 0.271 / 0.271 | **`0.9114 [0.8414, 0.9872]`** |
| **`binary`** | 4 | **1.019 / 1.019** (`0.0 ms`) | 0.964 / 0.964 | 0.828 / 0.827 | 0.822 / 0.822 | 0.735 / 0.735 | **`0.9466 [0.9314, 0.9620]`** |
| **`source`** | 1 | **0.126 / 0.126** (`0.0 ms`) | 0.109 / 0.109 | 0.116 / 0.116 | 0.102 / 0.102 | 0.089 / 0.089 | **`0.8687 [0.8400, 0.8983]`** |
| **`source`** | 2 | **0.169 / 0.169** (`0.0 ms`) | 0.150 / 0.150 | 0.153 / 0.153 | 0.143 / 0.143 | 0.126 / 0.126 | **`0.8881 [0.8338, 0.9459]`** |
| **`source`** | 4 | **0.229 / 0.229** (`0.0 ms`) | 0.200 / 0.200 | 0.207 / 0.207 | 0.201 / 0.201 | 0.177 / 0.176 | **`0.8714 [0.8411, 0.9029]`** (`+14.5%`) |

**Headline:** **`m3a_lin_composed` wins 24/24 cells across ALL 5 arms**, beating uncomposed `m3a_lin_base` in **24/24 cells** with **22/24 95% t-CIs strictly `< 1.00`**.

---

## 5. Separate CLI Control Table (`data/cli_baselines.csv`, `wd-256.json.gz -> /dev/null`)

Median of 5 post-warmup runs via `os.wait4` (strictly separated from in-process library timings above — includes process startup, file read, stdout write, and kernel page faults).

| Tool | Wall (ms) | User (ms) | Sys (ms) | GB/s | Peak RSS (MiB) | `minflt` |
|---|---:|---:|---:|---:|---:|---:|
| `igzip 2.31.0` | 267.02 | 259.90 | 7.94 | 1.005 | **14.0** | **718** |
| `libdeflate-gunzip 1.19` | 366.92 | 253.17 | 112.25 | 0.731 | 294.7 | 66,298 |
| `rapidgzip 0.16.2 -P1 --verify` | 372.04 | 328.22 | 35.87 | 0.721 | 77.8 | 19,465 |
| `rapidgzip 0.16.2 -P4 --verify` | 358.51 | 907.34 | 166.87 | 0.749 | 320.2 | 83,101 |
| `upigz unmod zcat 1T` (`main.rs:531` bug) | 532.76 | 271.47 | 261.81 | 0.504 | 552.0 | 141,113 |
| `upigz unmod zcat 4T` | 246.52 | 685.65 | 143.49 | 1.089 | 258.5 | 66,057 |
| **`candidate zcat stream 1T`** | 483.84 | 415.54 | 68.31 | 0.555 | **88.2** | **22,484** |
| **`candidate zcat stream 4T`** | **180.78** | 419.81 | 98.75 | **1.485** | **124.2** | **31,797** |
| `candidate zcat fresh 1T` | 566.23 | 393.81 | 165.03 | 0.474 | 396.1 | 102,012 |
| `candidate zcat fresh 4T` | 225.44 | 409.82 | 237.98 | 1.190 | 396.5 | 102,103 |

*(`candidate zcat stream 4T` is **`1.48×` faster than `igzip 2.31.0`**, **`1.98×` faster than `rapidgzip 0.16.2 -P4 --verify`**, and **`1.36×` faster than unmodified `upigz zcat 4T` at less than half the RSS**, even before replacing `std::fs::read` with streaming `read()` in the CLI wrapper!)*

---

## 6. Deterministic Cachegrind Matrix (`data/cachegrind.json`, `t = 1`, delta over `none`)

| Corpus / Mode | Arm | `Ir` | `D1mr` | `DLmr` | `DLmw` | `Bcm` |
|---|---|---:|---:|---:|---:|---:|
| `wd-64` / `stream` | **`m3a_lin_composed`** | **885,694,200** | **3,203,919** | 47,617 | 529,240 | 6,492,938 |
| `wd-64` / `stream` | `m3a_lin_base` | 1,201,431,845 | 3,294,991 | 47,296 | 529,040 | **6,335,591** |
| `wd-64` / `stream` | `m1_lin_composed` | 1,109,092,874 | 3,346,021 | 38 | **488,979** | 8,664,387 |
| `wd-64` / `stream` | `m0_branchless_composed` | 1,019,638,070 | 3,866,530 | 40 | 1,547,038 | 6,815,916 |
| `wd-64` / `stream` | `m0_master` | 1,349,911,798 | 3,935,081 | **27** | 1,546,526 | 14,863,361 |
| `wd-64` / `fresh` | **`m3a_lin_composed`** | **822,028,681** | **3,261,894** | 149,670 | 1,197,248 | 6,494,873 |
| `wd-64` / `fresh` | `m3a_lin_base` | 1,138,094,867 | 3,362,220 | 155,681 | 1,187,949 | **6,337,173** |
| `wd-64` / `fresh` | `m1_lin_composed` | 1,153,169,430 | 3,339,357 | **37** | **1,092,767** | 8,664,105 |
| `wd-64` / `fresh` | `m0_branchless_composed` | 1,066,410,605 | 3,882,905 | 289 | 4,045,729 | 6,817,982 |
| `wd-64` / `fresh` | `m0_master` | 1,396,671,167 | 3,948,538 | 400 | 4,045,218 | 14,863,333 |
| `source` / `stream` | **`m3a_lin_composed`** | **73,555,500** | **111,708** | 382 | 39,543 | 861,367 |
| `source` / `stream` | `m3a_lin_base` | 95,585,016 | 116,774 | 2,110 | **36,385** | 996,004 |
| `source` / `stream` | `m1_lin_composed` | 81,931,427 | 154,144 | **37** | 41,892 | 923,570 |
| `source` / `stream` | `m0_branchless_composed` | 82,680,778 | 125,645 | 8,414 | 196,897 | **831,260** |
| `source` / `stream` | `m0_master` | 100,582,450 | 130,626 | 8,468 | 196,385 | 1,126,480 |

**Mechanistic proof:**
1. **`m3a_lin_composed` vs `m3a_lin_base` (exact ablation):** cuts `Ir` by **`-26.3%` (`wd-64/stream`)**, **`-27.8%` (`wd-64/fresh`)**, and **`-23.0%` (`source/stream`)**, and wins **`D1mr` across all 3 scenarios** (`-2.8% / -3.0% / -4.3%`).
2. **`m3a_lin_composed` vs `m0_master`:** cuts `Ir` by **`-34.4% / -41.1% / -26.9%`**, `D1mr` by **`-18.6% / -17.4% / -14.5%`**, `DLmw` by **`2.9× / 3.4× / 5.0×`**, and `Bcm` by **`-56.3% / -56.3% / -23.5%`**.
3. **`m0_branchless_composed` vs `m0_master`:** cuts `Ir` by **`-24.5% / -23.6% / -17.8%`** and `Bcm` by **`-54.1% / -54.1% / -26.2%`**.

---

## 7. Reproduction

```bash
# Fast smoke run (build + 6 unit tests incl. 545/545 adversarial + 1-round A/B)
CARGO_TARGET_DIR=/home/antigravity/wt/w3-integration-candidate/target \
  python3 research/integration_candidate/bench_repro.py --smoke

# Full verification + 11-round A/B + CLI baselines + Cachegrind
CARGO_TARGET_DIR=/home/antigravity/wt/w3-integration-candidate/target \
  python3 research/integration_candidate/bench_repro.py
```

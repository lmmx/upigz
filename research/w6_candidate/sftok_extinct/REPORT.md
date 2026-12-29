# SF-TOK Dynamic Extinction Recovery — Final Report (`research/w6-sftok-extinct`)

**Branch:** `research/w6-sftok-extinct` (branched from preserved `research/w6-sftok-graft@32339d6`)
**CP2-Freeze:** [`e3b13fee075682ce87f54b06a7a1110b8e6be089`](FROZEN_FORECAST_V2.md) (binary SHA-256 `54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f`)
**Prior verdict preserved untouched:** `origin/research/w6-sftok-graft@32339d6` (`CONDITIONAL`, `sftok_graft/*` unmodified)
**Scope:** Portable graft evaluation vs `w6_stream_ht@08209bd` (and `w5_highthread@cc8d2643`). No W6 stack promotion, no `fresh`-output competition (`pay_once_fresh` separate), no production merge, no i9 dispatch, no `ready/*` tags.

---

## 1. Executive Verdicts (Zero Refit)

### 1.1 Verbatim Pre-Registered Frozen Verdicts ([`FROZEN_FORECAST_V2.md`](FROZEN_FORECAST_V2.md))

| Arm | Role | Verbatim Verdict | Hard (`528/528`) | R1 (Dynamic) | R2 (Bin/Mixed) | R3 (Non-Dyn) | R4 (`fresh`) | R5 (VM Wall) |
|---|---|---|---:|---:|---:|---:|---:|---:|
| **`w6_stream_ht_probe384k_sel`** | Primary | **`STOP`** | PASS | PASS (`-4.542%` med, `5/6` Ir, `6/6` DLmw256, `6/6` vs `w5`) | PASS (worst `-0.002%` vs `sftok +0.212%`) | **FAIL** (`dv2-stored-8 t=4 +5.365%`) | PASS (`±0.12%`) | PASS (med `+1.44%`, mw `+1.44%`) |
| **`w6_stream_ht_probe384k_last`** | Zero-stall control | **`CONDITIONAL`** | PASS | **FAIL** (`dv2-big-dyn-multiwave +2.54%` vs `w5`) | PASS (worst `+0.210%` vs `sftok +0.212%`) | PASS (`dv2-stored-8 +0.024%`) | PASS (`±0.08%`) | PASS (med `+0.29%`, mw `-0.18%`) |

### 1.2 Forensic Root Cause of `STOP` Trigger (No Silent Refit)
The sole trigger flipping `w6_stream_ht_probe384k_sel` to **`STOP`** is **`dv2-stored-8 t=4` (`+5.3646% Ir/B`, `-15.8621% DLmw_256K`)**. Direct inspection of the saved Cachegrind `.cg` files (verified independently in [`AUDIT_REPORT.md`](AUDIT_REPORT.md)) proves this delta is **non-causal**:
- Both `w6_stream_ht` and `probe384k_sel` had **identical execution telemetry**: `rf_chunks == 0`, `extinct == 8`, `extinct_stored == 7`, `direct_c0 == 1` — `ProbeBridgeToRf` never executed a single time on `dv2-stored-8`.
- Every `t=4` `__memset_avx2_unaligned_erms` count is quantized in exact steps of **`2,097,152` B (`2 MiB`)**:
  - `t4 LL20M`: `sel - w6 = +2,097,312` (`all - w6 = -2,097,120`, `s1i - w6 = -2,097,216`).
  - `t4 LL256K`: `sel - w6 = -4,194,336` (`-2 × 2 MiB`), explaining the spurious `-15.86%` `DLmw_256K` "win"; even baseline `w6_stream_ht` itself jumps **`+2,097,216`** between `LL20M` and `LL256K`.
  - Non-`__memset` `t4 LL20M` `sel - w6` is only **`+21,800` Ir (`+0.0552%`)**; at `t=10` (all arms identical `__memset`), `dv2-stored-8` is **`-0.0060%`** (`-0.01%`).
- Under strict zero-refit governance, the **verbatim frozen verdict remains `STOP` (`probe384k_sel`) / `CONDITIONAL` (`probe384k_last`)**.

### 1.3 Substantive Engineering Assessment (`CONDITIONAL` — Not Promoted)
Even setting aside the non-causal `2 MiB __memset` pool artifact, **two real algorithmic limitations** prevent unconditional promotion:
1. **Late dynamic extinction past `~445.8 KiB` on real code (`dv2-perl-10 t=4`):** `w6_stream_ht` extinguished `2/2` speculative chunks (`ext=2, rf=0`), whereas `probe384k_sel`/`last` dropped `RingLinear` at the 7th `R192K` rewind (`ext=1, rf=1`), paying both probe cost (`+5.38M` Ir in `body_tokens_probe`) and Pass-2 replay (`+2.945% Ir/B` vs `+1.75%` for plain `sftok_direct`, `+9.3%` cloud-VM net wall).
2. **Selection fraction vs Pass-2 `waiting_rf_window` serialization:** `probe384k_all` unlocks `-12.7%..-14.9% Ir/B` and `-14%..-21% DLmw_256K`, **but** serializes Pass-2 replay (`cv_waits: 8 → 33` on `dv2-big-dyn-multiwave`, `+12.6%..+21.1%` cloud-VM net wall on `vim`/`man`/`llvm-elf`). `probe384k_sel` avoids multi-wave serialization (`dv2-big-dyn-multiwave t=4`: `rf=4, cv_waits=7 vs 8, +1.4%` net wall; `t=10`: `-9.7%`), yielding modest e2e `Ir/B` (`-4.54%` med) and mixed cloud-VM wall times (`-4.1%` to `+9.3%`, indicative only).

---

## 2. Mechanisms Explored, Exactness & Constructor vs Replay Pricing

Full proofs, storage bounds, and break-even inequalities live in [`EXACTNESS_AND_BOUNDS.md`](EXACTNESS_AND_BOUNDS.md) and [`CALIBRATION_PRICING.md`](CALIBRATION_PRICING.md).

| Mechanism | Extra Alg. Heap / Slot | `mat_b` | `cg_wd-16` (`Ir/B / DLmw256`) | `cg_binary-8` (`Ir/B / DLmw256`, `ext`) | Outcome |
|---|---:|---:|---:|---:|---|
| `RF-None` (`32339d6`) | `0 B` | `0 B` | `-26.28% / -13.0%` | `+18.81% / -5.5%` (`0/3`) | Baseline SF-TOK |
| `S2a` (`Taint64`, 1 KiB) | `0 B` | `tail_buf` | — | `0/3` (`1M`), `0/8` (`262K`) | Rejected (self-poisoning) |
| `S2b` (`Taint128`, 512 B) | `0 B` | `tail_buf` | — | `0/3` (`1M`), `0/8` (`262K`) | Rejected (self-poisoning) |
| `S3-cut(512K)` (`ExactBitset`) | `4,096 B` | `690 KiB` | `-22.93% / -13.0%` | `+13.56% / -7.0%` (`2/3`) | Rejected (full-prefix mat) |
| `S1` (post-block scalar) | `0 B` | `316 KiB` | `-10.66% / -13.1%` | `+27.36% / -7.7%` | Superseded by `S1-inline` |
| `S1-inline` (zero-ring alt) | `0 B` (`40 B` hot) | `96 KiB` | `-16.61% / -13.0%` | `+15.54% / -9.1%` | Ablation (strong `DLmw256`) |
| **`ProbeBridgeToRf(384K)`** | **`0 B`** (reuses `R192K`+`phi` to 7th rewind ≈ `445.8 KiB`) | **`0 B`** | **`-23.50% / -7.8%`** | **`-0.11% / +0.0%` (`3/3`)** | **Primary graft tested** |

*Note:* In `research/w6_candidate`, `TokenSlot::new` eagerly allocates `12 KiB` (`RfSlabs::default()`), unused by `ProbeBridgeToRf` and `S1-inline`; a standalone portable graft omits `RfSlabs` completely (`0 B` extra heap).

**Key positive result on fast-dying extinction:** `ProbeBridgeToRf(384K)` eliminated `32339d6`'s binary/mixed penalty completely across calibration, dev, and `disjoint-v2`:
- `cg_binary-8` (isolated): `+18.81% → -0.11%` (`ext=3/3`, `mat=0K`)
- `dev_bin_like_l6` / `l9` (isolated): `+7.43%/+7.47% → -0.38%/-0.36%` (`ext=6/6`)
- `dv2-llvm-elf-16` (e2e `t=4`): `sftok +0.21% → sel -1.79% / -1.7% DLmw256`; (`t=10`): `sftok +1.98% → last -0.07%, sel +0.05%`

---

## 3. Brand-New `disjoint-v2` Overlap Audit ([`disjoint_v2_overlap_audit.json`](disjoint_v2_overlap_audit.json))

Audited against **all 31 prior corpora** (`5` cal + `8` dev + `13` v2 + `4` val1 + `1` disjoint1) **and pairwise within `disjoint-v2`**:
- **`11/12` `CLEAN`:** `tar_overlap_pct = 0.000%`, **`cdc_overlap_pct = 0.000%`** (`dv2-vim-10`, `dv2-man-10`, `dv2-perl-10`, `dv2-cmake-10`, `dv2-nmap-10`, `dv2-llvm-elf-16`, `dv2-fonts-12`, `dv2-mixed-sd-10`, `dv2-stored-8`, `dv2-multimember-10`, `dv2-big-dyn-multiwave`).
- **`1/12` `EXCLUDED_OVERLAP`:** `dv2-llvm-elf-l9-12` (`cdc_ov = 4.158%`, shared static LLVM linkage with `dv2-llvm-elf-16`).

---

## 4. Frozen Zero-Refit `disjoint-v2` Results ([`disjoint_v2_eval_results.json`](disjoint_v2_eval_results.json))

- **Parity:** **`528/528` PASS** (`11 × 4 × 2 × 6`, `0` failures). `notify_all == 1`, `direct_c0 == 1` on all 10 single-member corpora (`6` on 6-member `dv2-multimember-10`).
- **`fresh` noninterference (`t=4, LL20M`):** `dv2-vim-10` `-0.0191%` (`sel`), `dv2-llvm-elf-16` `+0.1152%`, `dv2-mixed-sd-10` `-0.0002%` (all arms inside `±0.2%`).

### 4.1 Dual-LL Cachegrind `t=4` (`cb = 1M`, `none`-subtracted, vs `w6_stream_ht`: `Ir/B / DLmw_256K`)

| Corpus | Class | `w6` (`w5`) `Ir/B` | `sftok` (`32339d6`) | `probe384k_last` | **`probe384k_sel`** | `probe384k_all` (abl) | `s1i_all` (abl) |
|---|---|---:|---:|---:|---:|---:|---:|
| `dv2-vim-10` | dyn | 18.63 (19.77) | -6.95% / -10.5% | -5.74% / -6.6% | **-5.74% / -8.7%** | -12.71% / -14.2% | -6.90% / -19.7% |
| `dv2-man-10` | dyn | 16.06 (16.98) | -7.14% / -9.2% | -6.11% / -7.4% | **-6.14% / -6.4%** | -3.62% / -11.6% | +2.95% / -17.2% |
| `dv2-perl-10` | dyn | 16.40 (17.21) | +1.75% / -4.6% | +2.94% / -2.6% | **+2.94% / -3.0%** | -7.02% / -9.4% | -0.57% / -14.9% |
| `dv2-cmake-10` | dyn | 10.47 (12.00) | -12.47% / -11.9% | -10.41% / -7.7% | **-10.41% / -7.7%** | -10.41% / -7.7% | -7.10% / -11.9% |
| `dv2-nmap-10` | dyn | 14.23 (15.36) | -5.07% / -7.5% | -3.31% / -6.1% | **-3.34% / -3.2%** | -6.76% / -11.3% | -1.21% / -17.5% |
| `dv2-big-dyn-multiwave` | dyn (19 ch) | 32.29 (31.44) | -3.47% / -5.5% | -0.16% / -0.3% | **-2.80% / -3.9%** | -14.89% / -21.0% | -7.26% / -27.6% |
| `dv2-llvm-elf-16` | bin | 20.36 (20.19) | +0.21% / -4.7% | +0.21% / +0.2% | **-1.79% / -1.7%** | -7.65% / -13.0% | +0.92% / -20.5% |
| `dv2-fonts-12` | bin | 34.76 (34.55) | -0.57% / -2.9% | -0.06% / -0.8% | **-0.01% / +0.8%** | -12.49% / -19.5% | -9.14% / -35.3% |
| `dv2-mixed-sd-10` | mixed | 10.65 (12.15) | -0.07% / -0.5% | -0.06% / -0.1% | **-0.00% / +0.3%** | -0.51% / +0.0% | -1.34% / -4.4% |
| `dv2-stored-8` | stored | 4.71 (6.69) | -0.12% / -8.5% | +0.02% / +0.3% | **+5.36% / -15.9%*** | -5.29% / -15.4%* | -5.50% / -9.9%* |
| `dv2-multimember-10` | mm (6) | 11.79 (14.78) | -0.02% / -0.3% | -0.01% / -0.4% | **-0.02% / -0.1%** | -0.07% / -0.4% | +4.12% / +3.5% |

*\*Exact `±2 MiB` `__memset_avx2_unaligned_erms` pool zero-fill timing shift (`rf_chunks == 0`); non-`__memset` `sel - w6` is `+0.0552%` (`t=4`) and `-0.0060%` (`t=10`).*

### 4.2 Dual-LL Cachegrind `t=10` (Representative Subset)

| Corpus | `w6` `Ir/B` | `sftok` | `probe384k_last` | **`probe384k_sel`** | `probe384k_all` | `s1i_all` |
|---|---:|---:|---:|---:|---:|---:|
| `dv2-vim-10` | 18.68 | -6.91% / -8.7% | -5.65% / -6.5% | **-5.65% / -6.6%** | -12.65% / -14.0% | -6.82% / -18.8% |
| `dv2-llvm-elf-16` | 20.47 | +1.98% / -0.7% | -0.07% / +1.5% | **+0.05% / +0.9%** | -7.95% / -14.0% | +0.55% / -22.0% |
| `dv2-mixed-sd-10` | 10.71 | +0.04% / +0.1% | +0.04% / +0.5% | **+0.01% / +0.2%** | -0.44% / +0.2% | -1.26% / -3.5% |
| `dv2-stored-8` | 5.09 | -0.31% / -0.2% | -0.03% / +0.5% | **-0.01% / +1.1%** | -0.12% / +1.1% | -0.34% / -1.5% |
| `dv2-big-dyn-multiwave` | 32.35 | -0.34% / +0.1% | -0.16% / +0.1% | **-0.19% / +0.2%** | -14.91% / -20.7% | -7.36% / -28.2% |

### 4.3 Indicative Cold-Subprocess Wall-Time A/B (`1w + 9r`, 4-vCPU Xeon 8581C Cloud VM)

*Indicative only — not a substitute for physical i9 timing. Note `5/12` runs started at `load1 >= 0.60` after `max_wait_s=90` (`dv2-vim-10 t=4` `0.71`, `man/perl/cmake t=4` and `big-dyn-multiwave t=10` `0.60`); `dv2-nmap-10` was omitted from `WALL_T4_SUBSET`.*

| `t` | Corpus | `load1` | `none_ms` | `w6` net (IQR) | `sftok` net | `last` net | **`sel` net (IQR)** | `all` net | `s1i` net |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | `dv2-vim-10` | 0.71 | 7.98 | 14.99 (3.07) | -0.8% | -0.3% | **-4.1%** (2.88) | +12.6% | +20.2% |
| 4 | `dv2-man-10` | 0.60 | 7.48 | 15.49 (1.50) | +7.9% | +1.9% | **+5.8%** (1.14) | +13.6% | +16.2% |
| 4 | `dv2-perl-10` | 0.60 | 7.15 | 15.36 (2.37) | +1.3% | +7.8% | **+9.3%** (1.77) | +9.6% | +12.7% |
| 4 | `dv2-cmake-10` | 0.60 | 5.01 | 10.84 (1.62) | -2.2% | +0.3% | **-2.3%** (1.45) | -1.5% | -2.0% |
| 4 | `dv2-llvm-elf-16` | 0.55 | 22.57 | 33.87 (2.69) | +2.1% | +6.3% | **+7.0%** (6.06) | +13.3% | +1.8% |
| 4 | `dv2-fonts-12` | 0.55 | 18.87 | 20.20 (1.58) | +0.8% | +4.0% | **-1.7%** (2.98) | +8.9% | +9.5% |
| 4 | `dv2-mixed-sd-10` | 0.57 | 6.76 | 11.62 (1.76) | -3.6% | +1.3% | **-1.1%** (1.06) | +5.3% | +10.5% |
| 4 | `dv2-stored-8` | 0.57 | 18.53 | 8.32 (1.59) | -2.3% | +1.9% | **+1.1%** (2.12) | -14.5% | +4.0% |
| 4 | `dv2-big-dyn-multiwave` | 0.57 | 38.87 | 52.76 (7.20) | +1.2% | -0.2% | **+1.4%** (3.04) | +1.9% | +5.0% |
| 10 | `dv2-vim-10` | 0.57 | 7.76 | 15.35 (1.41) | +1.9% | -1.4% | **-4.1%** (2.43) | +14.9% | +16.2% |
| 10 | `dv2-llvm-elf-16` | 0.57 | 21.88 | 39.56 (4.42) | +7.8% | +7.4% | **+10.2%** (6.27) | +21.1% | +13.6% |
| 10 | `dv2-big-dyn-multiwave` | 0.60 | 39.95 | 70.36 (14.10) | -0.7% | -8.4% | **-9.7%** (14.37) | +0.8% | +9.4% |

---

## 5. Independent Reviews & Safety Summary
- **Pre-Freeze Review #1 ([`PEER_REVIEW_PREFREEZE.md`](PEER_REVIEW_PREFREEZE.md)):** Caught 1 real malformed-input underflow bug (`B1` `tmp_b.bc < c` in `body_tokens_ringfree_s1` & `body_tokens_ringfree`) and 4 doc/bound inaccuracies (`B2`–`B5`). All 5 fixed + regression test added before `CP2-Freeze`.
- **Post-Eval Audit #2 ([`AUDIT_REPORT.md`](AUDIT_REPORT.md)):** Independently verified freeze SHA, `0`-byte post-freeze `src/` diff, binary SHA-256, `0` preserved-file touches, `0` `unsafe`, `31`-corpus overlap audit (`11/12` `0.000%`), `528/528` parity, exact rule recomputation, `__memset` `2 MiB` forensic proof, `dv2-perl-10` late-extinction breakdown, and attribution cleanliness.
- **Safety suite at `CP2-Freeze`:** `10/10` unit tests, `545/545` W3 adversarial, `1975/1975` W6 adversarial, `7600/7600` spectest, `#![forbid(unsafe_code)]`, `0` `unsafe` hits.

## 6. Recommended Next Steps (Research Only — No Promotion)
1. **Do NOT promote** the W6 stack or silently refit Rule 3. Preserve `e3b13fe` + verbatim `STOP` / `CONDITIONAL` receipts as the closed record for this round.
2. **If pursuing a future round:** (a) use a `__memset`/pool-zeroing-invariant measurement protocol (or pre-warmed fixed pool) to eliminate `2 MiB` noise on stored-only streams; (b) unlock `probe384k_all`'s `-12%..-15% Ir/B` and `-14%..-21% DLmw_256K` only by replacing `waiting_rf_window` serialization with parallel Pass-2 window handoff; (c) validate `probe384k_sel` vs `w6_stream_ht` and `w5_highthread` on physical i9 hardware (keeping `pay_once_fresh` completely separate).

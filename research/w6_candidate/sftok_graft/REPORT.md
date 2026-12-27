# SF-TOK Graft onto Retained W6 Stream (`research/w6-sftok-graft`) — Final Report

## Verdict: `CONDITIONAL` (Stop Honestly — No Holdout Tuning)

Under the pre-frozen [FROZEN_FORECAST.md](FROZEN_FORECAST.md) rules scored verbatim on **16 truly disjoint holdout corpora** (`0.000%` tar-member and `0.000%` Gear CDC overlap), **both** grafted arms score **`CONDITIONAL`**:

| Rule | Criterion | `w6_stream_ht_sftok_direct` (`SelectiveDirect`) | `w6_stream_ht_sftok_last_direct` (`LastOnlyDirect`) |
|---|---|---|---|
| **Exactness** | `384/384` SHA-256 parity, `0` hangs, `notify_all == 1`/member | **PASS** (`384/384`) | **PASS** (`384/384`) |
| **R1 (Dynamic win)** | Median `Ir/B <= -3.0%` & wins `>= 4/5` on `Ir/B` and `DLmw_256K` | **PASS** (`-3.87%` med, `5/5 Ir`, `5/5 DLmw256`) | **PASS** (`-3.86%` med, `5/5 Ir`, `5/5 DLmw256`) |
| **R2 (Non-dynamic safety)** | Stored/multimember `Ir <= +1.5%`, `DLmw_256K <= +5.0%` | **PASS** (max `+0.00% Ir`, `+0.0% DLmw256`) | **PASS** (max `+0.00% Ir`, `+0.0% DLmw256`) |
| **R3 (Binary/mixed guard)** | Every corpus `Ir <= +3.5%`, `DLmw_256K <= +5.0%` | **FAIL** (max **`+16.46% Ir`**, `+4.9% DLmw256`) | **FAIL** (max **`+16.48% Ir`**, `+0.0% DLmw256`) |
| **R4 (`fresh` noninterference)** | Tested `fresh` within `±0.2% Ir/B` | **PASS** (`-0.0003%..+0.0002%`) | **PASS** (`+0.0002%`) |
| **R5 (Indicative VM wall)** | Median dynamic net wall `<= +5.0%` (4-vCPU Xeon 8581C) | **PASS** (`-1.9%` net, `-1.4%` tot) | **PASS** (`-4.6%` net, `-3.4%` tot) |
| **Final Verdict** | Verbatim pre-frozen scoring | **`CONDITIONAL`** | **`CONDITIONAL`** |

**Decision:** Do **not** unconditionally replace `w6_stream_ht` (`origin/research/w6-discovery@08209bd`). Stop here without tuning against opened holdouts. Keep `Palette-Direct` conditional (excluded from this graft) and keep `pay_once_fresh` (`3eeefa0`) separate on the `fresh` boundary.

---

## 1. Frozen Provenance & Exactness Receipts

- **Branch:** `research/w6-sftok-graft` (branched from `origin/research/w6-discovery@08209bd`).
- **Pre-holdout freeze commit (`CP1-Freeze`):** `b3c16cefac0eab5410f9d32456f3053a8ffa6aed` (pushed prior to building/reading any holdout corpus).
- **Binary SHA-256:** `a9727b7c1c4332f119f2242983f706c206c3a8fd0ac8a3df8d4a0c5fcbeaea0a`.
- **Post-freeze source diff:** `git diff b3c16ce -- research/w6_candidate/src` is **empty**.
- **Protected W6 files untouched (`git diff 08209bd` empty):** `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, `fast_tables.rs`.
- **Memory safety:** `#![forbid(unsafe_code)]` on crate roots, `0` `unsafe` hits in `research/w6_candidate/src/`.
- **Verification suites:**
  - `cargo test --release`: `6/6` passed (`0` warnings in `upigz_w6_candidate`).
  - `adversarial`: `545/545` W3 adversarial (`0 fail, 0 panic, 0 known_gap`), `1411/1411` W6 adversarial (`PASS`).
  - `spectest 200`: `5200/5200` checks (`0` failures).
  - Calibration parity: `280/280` checks (`5` calibration corpora × `7` arms × `t ∈ {1,2,4,10}` × `{stream, fresh}`, `0` failures).
  - Disjoint holdout parity: **`384/384` checks** (`16` disjoint corpora × `3` arms × `t ∈ {1,2,4,10}` × `{stream, fresh}`, `0` failures).
  - Noninterference (`LL20M`): `w6_stream_ht` (`SfTokPolicy::Off`) vs `ref-w6disc@08209bd`: `+0.0117%` (`cg_wd-16`), `-0.0181%` (`cg_binary-8`). `fresh` across SF-TOK arms: `-0.0005%..-0.0001%` (calibration), `-0.0003%..+0.0002%` (holdout).
  - Scheduler invariants: `direct_c0 == 1`, `notify_all == 1` on every single-member run (`notify_all == 10` on 10-member `val2-multimember-large`), `spawned_max` capped.

---

## 2. Calibration-Only Constructor vs Replay Pricing Recap

Full data in [CALIBRATION_PRICING.md](CALIBRATION_PRICING.md) and [calibration_pricing.json](calibration_pricing.json) (Valgrind 3.22.0 Cachegrind, `--fair-sched=yes --cache-sim=yes --branch-sim=yes`, `none`-subtracted):

- **`DirectPush` beat `SlotSlab4K` on 6/6 isolated cells** (`-3.6%..-12.1%` lower Pass-1 constructor `Ir/B`, identical replay).
- **Non-extinct dynamic chunks** (`cg_wd-16`, `cg_source-8`): `DirectPush` cut Pass-1 constructor `Ir/B` by **`-38.0%..-40.5%`**, `D1mr` by **`-91.8%..-93.1%`**, `D1mw` by **`-89.7%..-92.9%`**, and `DLmw_256K` by **`-49.0%..-50.6%`**, while Pass-2 replay+handoff (`advance_window`) was **`-0.5%..-2.6%`** cheaper than `resolve_phi_valid`. Net per-chunk cost: **`-25.2%..-28.2% Ir/B`**.
- **Dynamic-extinct binary chunks** (`cg_binary-8 cb=1048576`, `ext_bridge=3/3`, `ext_rf=0/3`): `DirectPush` still saved `-2.65 Ir/B` (`-21.1%`) in constructor and `-67.8%` `DLmw_256K`, but paid **`+5.22 Ir/B` more in Pass-2 replay** (`6.32` vs `1.10 Ir/B`), flipping net chunk cost to **`+18.81% Ir/B`**.
- **`AllSpecDirect` rejected on calibration:** regressed `cg_binary-8 cb=1048576` by **`+11.41% Ir/B`** and **`+561.8% DLmr_20M`**.

---

## 3. Disjoint Holdout Corpus Overlap Audit

Full audit in [disjoint_overlap_audit.json](disjoint_overlap_audit.json) (script: [build_and_audit_disjoint.py](build_and_audit_disjoint.py)) auditing all 18 candidates against all 5 calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`, `source-small`, `cal_wd-2`) via exact SHA-256, truncation-tolerant sequential tar-member SHA-256, and ~4 KiB Gear CDC:

- **`16/16` disjoint holdouts `CLEAN`**: **`0.000%` tar-member overlap** and **`0.000%` Gear CDC overlap**.
- Includes newly built **`disjoint-py312-10.tar.gz`**: `514` pure `/usr/lib/python3.12/**/*.py` files (`10,557,440 B` raw, `2,336,339 B` gz, excluding `/usr/include`, `site-packages`, `dist-packages`, `__pycache__`, `test`/`tests`), **`0/511 (0.000%)` tar, `0.000%` CDC**.
- **Excluded overlaps (never executed in holdout):**
  - `val2-pylib-10`: `EXCLUDED_OVERLAP` (`390/616 = 59.373%` tar-member, `54.835%` CDC).
  - `w3_source`: `EXCLUDED_OVERLAP` (`73/222 = 61.836%` tar-member, `30.916%` CDC).

---

## 4. Frozen Disjoint Holdout Results (`b3c16ce`, zero refit)

Raw data: [disjoint_eval_results.json](disjoint_eval_results.json), summary: [disjoint_eval_summary.txt](disjoint_eval_summary.txt), runner: [eval_disjoint_holdout.py](eval_disjoint_holdout.py).

### 4.1 Cachegrind `t = 4`, `stream`, `cb = 1048576` (`--cache-sim=yes --branch-sim=yes`)

| Corpus | Class | Chunks | Base `Ir/B` | `ext` (base/dir/last) | `direct` `Ir/B` | `direct` `D1mw` | `direct` `DLmw256` | `last` `Ir/B` | `last` `DLmw256` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `val2-docs-12` | dynamic | 3 | 12.32 | `1/1/1` | **`-2.58%`** | `-7.9%` | **`-3.3%`** | **`-2.58%`** | **`-3.9%`** |
| `val2-jsonl-16` | dynamic | 3 | 13.69 | `1/1/1` | **`-9.66%`** | `-24.5%` | **`-11.8%`** | **`-9.66%`** | **`-12.9%`** |
| `val2-dense-l9-10` | dynamic | 3 | 12.10 | `1/1/1` | **`-5.73%`** | `-14.7%` | **`-6.1%`** | **`-5.73%`** | **`-7.7%`** |
| `val2-fast-l1-10` | dynamic | 4 | 17.88 | `3/3/3` | **`-3.87%`** | `-18.2%` | **`-6.2%`** | **`-3.86%`** | **`-6.1%`** |
| `disjoint-py312-10` | dynamic | 3 | 15.32 | `1/1/1` | **`-2.70%`** | `-8.1%` | **`-4.1%`** | **`-2.70%`** | **`-3.7%`** |
| `w3_binary` | binary | 5 | 14.55 | `5/4/4` | `+3.25%` | `-0.9%` | `+0.0%` | `+3.22%` | `-0.8%` |
| `heldout-elf-l9` | binary | 9 | 16.96 | `9/7/8` | `+2.61%` | `-2.0%` | `+4.9%` | **`+0.53%`** | **`-0.8%`** |
| `val2-mixed-stored-dyn-6` | mixed | 4 | 7.54 | `4/3/3` (`st=2`) | **`+16.46%`** | `-2.4%` | `-2.5%` | **`+16.48%`** | `-2.1%` |
| `val2-stored-6` | stored | 6 | 5.09 | `6/6/6` (`st=5`) | `-0.06%` | `-0.4%` | `-1.1%` | `-0.06%` | `-0.3%` |
| `val2-multimember-large` | multimember | 10 | 7.40 | `10/10/10` | `+0.00%` | `+0.1%` | `+0.0%` | `+0.00%` | `+0.0%` |
| `val2-short-bypass-1500k` | bypass | 2 | 13.67 | `1/1/1` | **`-20.45%`** | `-47.4%` | **`-10.8%`** | **`-20.45%`** | **`-10.8%`** |
| `val2-tiny-48k` | tiny | 1 | 31.95 | `1/1/1` | `-0.00%` | `+0.1%` | `+0.0%` | `+0.00%` | `+0.0%` |

*(Note: `rf_chunks == 1` on all `chunks >= 2` single-member runs except `heldout-elf-l9` where `direct` has `rf=2` and `last` has `rf=1`; `rf_chunks == 0` on `val2-multimember-large` and `val2-tiny-48k`.)*

### 4.2 Cachegrind `t = 10`, `stream`, `cb = 1048576`

| Corpus | Base `Ir/B` | `direct` `Ir/B` | `direct` `DLmw256` | `last` `Ir/B` | `notify_all` |
|---|---:|---:|---:|---:|---:|
| `val2-docs-12` | 12.36 | `-2.53%` | `-4.2%` | `-2.53%` | 1 |
| `val2-jsonl-16` | 13.72 | `-9.53%` | `-11.3%` | `-9.53%` | 1 |
| `disjoint-py312-10` | 15.38 | `-2.68%` | `-5.0%` | `-2.68%` | 1 |
| `w3_binary` | 14.58 | `+3.31%` | `-0.8%` | `+3.22%` | 1 |
| `val2-stored-6` | 5.21 | `+0.09%` | `-0.8%` | `+0.19%` | 1 |
| `val2-multimember-large` | 7.48 | `+0.00%` | `+0.0%` | `+0.00%` | 10 |

### 4.3 `fresh` Noninterference (`t = 4`, `LL20M`)

| Corpus | `direct` vs `w6_stream_ht` | `last` vs `w6_stream_ht` |
|---|---:|---:|
| `val2-docs-12` | `+0.0002%` | `+0.0002%` |
| `val2-stored-6` | `-0.0002%` | `+0.0002%` |
| `w3_binary` | `-0.0003%` | `+0.0002%` |

### 4.4 Indicative Idle-VM Wall-Time A/B (4-vCPU Xeon 8581C cloud VM, `load1 <= 0.60`, 1w+9r)

**Indicative only** — not a physical workstation timing. Cold subprocesses, alternating round order, median values reported with `none_ms`, `total_ms`, and `net_ms = total_ms - none_ms`.

| `t` | Corpus | `none` | `w6_stream_ht` tot (net) | `direct` tot (net) | `direct` Δtot / Δnet | `last` tot (net) |
|---:|---|---:|---:|---:|---:|---:|
| 4 | `val2-docs-12` | 4.63 ms | 19.36 (14.73) | 19.50 (14.87) | `+0.7%` / `+0.9%` | 19.30 (14.67) |
| 4 | `val2-jsonl-16` | 5.82 ms | 22.29 (16.47) | 21.98 (16.16) | `-1.4%` / `-1.9%` | 21.53 (15.71) |
| 4 | `val2-dense-l9-10` | 5.07 ms | 20.63 (15.56) | 20.99 (15.92) | `+1.7%` / `+2.3%` | 20.43 (15.36) |
| 4 | `val2-fast-l1-10` | 6.10 ms | 21.00 (14.89) | 20.04 (13.94) | `-4.5%` / `-6.4%` | 19.72 (13.61) |
| 4 | `disjoint-py312-10` | 5.11 ms | 18.96 (13.85) | 17.52 (12.41) | `-7.6%` / `-10.4%` | 16.56 (11.45) |
| 4 | `w3_binary` | 6.12 ms | 22.78 (16.66) | 23.10 (16.98) | `+1.4%` / `+1.9%` | 23.73 (17.61) |
| 4 | `heldout-elf-l9` | 11.68 ms | 37.08 (25.40) | 36.29 (24.61) | `-2.1%` / `-3.1%` | 36.29 (24.62) |
| 4 | `val2-mixed-stored-dyn-6` | 7.09 ms | 15.69 (8.60) | 16.40 (9.31) | `+4.5%` / `+8.3%` | 16.13 (9.04) |
| 4 | `val2-stored-6` | 10.75 ms | 16.44 (5.68) | 16.57 (5.81) | `+0.8%` / `+2.3%` | 16.57 (5.81) |
| 4 | `val2-multimember-large` | 4.00 ms | 13.00 (9.00) | 12.97 (8.96) | `-0.3%` / `-0.4%` | 13.10 (9.10) |
| 10 | `val2-docs-12` | 4.89 ms | 24.17 (19.28) | 23.94 (19.05) | `-0.9%` / `-1.2%` | 23.62 (18.73) |
| 10 | `val2-jsonl-16` | 6.48 ms | 22.97 (16.49) | 22.81 (16.34) | `-0.7%` / `-0.9%` | 22.89 (16.42) |
| 10 | `disjoint-py312-10` | 4.85 ms | 19.48 (14.63) | 19.20 (14.35) | `-1.4%` / `-1.9%` | 19.66 (14.81) |
| 10 | `w3_binary` | 7.23 ms | 23.63 (16.40) | 26.55 (19.32) | **`+12.4%` / `+17.8%`** | 26.67 (19.44) |

---

## 5. Root Cause Analysis of Rule 3 Failure

1. **Exact failure mechanism — lost dynamic `Direct-After-Death` extinction (NOT stored extinction, NOT scheduler overhead):**
   - On `val2-stored-6`, `extinct` stayed `6/6 (st=5)` → **`-0.06% Ir/B`, `-1.1% DLmw_256K`**. `W6-M4(b0)` O(1) stored extinction works cleanly inside `RingFreeTok`.
   - On `val2-mixed-stored-dyn-6` (`4` chunks), `base` extinguished `4/4` (`2` stored, `2` dynamic); `RingFreeTok` lost **1 dynamic extinction** (`ext 3/4, st=2`) on the final dynamic chunk, forcing full Pass-2 replay + `advance_window` on a chunk that `BridgePhi` finished in 1 pass → **`+16.46% Ir/B`** (and `+4.5% tot / +8.3% net` wall).
   - On `w3_binary` (`5` chunks), `base` extinguished `5/5` dynamically; both grafted arms lost the final chunk's dynamic extinction (`ext 4/5`) → **`+3.25% Ir/B`**, and at `t=10` (tail-latency sensitive), **`+12.4% tot / +17.8% net`** wall.
   - On `heldout-elf-l9` (`9` chunks), `SelectiveDirect` ran `rf=2` chunks and lost `2` dynamic extinctions (`ext 7/9` → `+2.61% Ir/B`, `+4.9% DLmw_256K`), whereas `LastOnlyDirect` ran `rf=1` and lost only `1` (`ext 8/9` → **`+0.53% Ir/B`, `-0.8% DLmw_256K`**).
2. **`LastOnlyDirect` vs `SelectiveDirect`:** `LastOnlyDirect` matched `SelectiveDirect` on all 5/5 dynamic corpora (`-2.58%..-9.66% Ir/B`), avoided `waiting_rf_window` completely, achieved lower `heldout-elf-l9` regression (`+0.53%` vs `+2.61%`), and showed better median indicative dynamic wall time (`-4.6% net / -3.4% tot` vs `-1.9% net / -1.4% tot`).

---

## 6. Boundary Separation & Next Research Step

- **`w6_stream_ht` (`08209bd`):** Remains the unregressed `stream` baseline.
- **`Palette-Direct`:** Remains conditional and excluded from this graft.
- **`pay_once_fresh` (`3eeefa0`):** Remains a separate `fresh`-boundary architecture.
- **Recommended follow-up (separate research campaign, not implemented here):** Add a **1-scalar conservative extinction tracker** (`last_sym_pos` / literal-only distance watermark, zero `RingLinear` writes) inside `RingFreeTok` so a chunk transitions directly to `body_direct_u8` once `out_pos - last_sym_pos >= 32768`, recovering `Direct-After-Death` on binary/mixed chunks while preserving `SF-TOK`'s `-38%..-41%` constructor savings.
- **Constraints honored:** No `bench/workstation-queue.txt` edits, no `ready/*` tags, no root `src/` or `Cargo.toml` edits, no merge to `master`.

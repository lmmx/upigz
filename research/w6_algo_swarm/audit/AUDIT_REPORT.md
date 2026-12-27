# Independent Post-Freeze Evaluation Audit — Wave 6 Dual-IR (`c90c559`)

**Audited commit (frozen source):** `c90c559761ae90a319c90d8e42732aa94c77a5c6` (CP4)  
**Branch / receipt commit:** `research/w6-algo-swarm@eb2292e` (CP5a)  
**Reference baselines audited:**
- W3 `upigz_integration_candidate`: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` (`6b336aee2a50f8301c3bc62563a00c3591fce9ff1372213da276196d5f97e437`)
- W5 `upigz_w5_candidate`: `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`a8c0b8b10e16103aebfbc53d3ff6aa66226a8890a31cb223a5bf2b587a4108f9`)
- `w6-discovery` `upigz_w6_candidate`: `08209bd1478342d597150a85cb1ff57b4b100088` (`0eb92ae989797e0cc414fafcb4a0d8d0f972ff5aeb319c478cd0cb2ed4c97e21`)
- `pay_once_fresh` `upigz_fresh_pay_once`: `3eeefa07072ec2613aacb803f56a82b57c83ab63` (`8ac00e27134ec672d61ef90c7d2a422ed41cbd2fbce89d3290e82ab90fdd8635`)
**Toolchain:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)`, `valgrind-3.22.0`  
**Host caveat:** All wall-time measurements are from a **4-vCPU Xeon 8581C cloud VM** and are **indicative only**.

---

## 1. Claim-by-Claim Verdict Table

| Claim / Area | Verdict | Evidence / Exact Finding |
|---|---|---|
| **A. Binary identity & frozen source (`c90c559`)** | **PASS** | `git diff c90c559 -- research/w6_algo_swarm/w6_candidate` empty; `corpus_split_v2.json` unchanged vs `6b02c4e`; `#![forbid(unsafe_code)]` in `lib.rs` and `main.rs` with `0` `unsafe` keyword hits; all 4 reference worktrees clean at pinned SHAs. In-place `cargo build --release` recompiled once (16.90s, env/mtime) yet produced the exact same SHA-256 `884ce676...e941`. Fresh worktree rebuild had `293/293` identical symbol names, `0` symbol size diffs, and `17/17` identical `verify` SHA-256 outputs (non-byte-identical binary SHA `10767a6b...ccf0` due to embedded worktree path). Receipt: [`identity.json`](identity.json). |
| **B1. Historical inline "170/170" parity claim** | **UNVERIFIABLE** | No script or stdout log was saved for the inline pre-timing run, and the full `17 x 4 x 3 x 2` product is `408`, not `170`. **Superseded** by the committed `408/408` receipt below. |
| **B2. Full unseen exactness matrix (`408` checks)** | **PASS** | `17` corpora × `4` W6 arms (`w6_candidate`, `w6_palette`, `w6_sftok`, `direct_1t`) × `t ∈ {1, 2, 4}` × `{stream, fresh}` = **`408/408` PASS** (exact byte length + SHA-256 vs `gzip -dc`, `stream == fresh`). Receipt: [`parity.json`](parity.json). |
| **B3. Adv 3 torture stress suite (`47` `.gz` files)** | **PASS** | **`470/470` PASS** across all `47` `.gz` files on disk (`w6_candidate` at `t ∈ {1, 4}` plus `w6_palette`, `w6_sftok`, `direct_1t` at `t = 4`, both `stream` and `fresh`; `manifest.json` lists `15`, `ATTACK_REPORT.md` lists `29`, all `47` verified). **Disclosure:** generated in CP3 prior to freeze — stress tests, **NOT** holdout data. |
| **B4. Crate adversarial & red-team tests** | **PASS** | `upigz_w6_candidate adv`: `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`. `cargo test --release`: `7 passed; 0 failed` (`0.11s`). |
| **C1. Cachegrind raw-file arithmetic** | **PASS** | All `255` raw `.cg` files in `/tmp/w6_unseen_cg/` parsed and subtracted against matching `none`. `204/204` JSON rows in `UNSEEN_EVAL_RESULTS.json` match with **`0` max abs diff**. `204/204` rows in `UNSEEN_EVAL_SUMMARY.txt` match within rounding. **Minor unit defect found:** column header `Bcm/KB` prints `(Bcm + Bim) / (raw_b / 1024.0)` (KiB, including indirect branch misses). Receipt: [`cachegrind_audit.json`](cachegrind_audit.json). |
| **C2. Cachegrind determinism (4-cell rerun)** | **PASS** | `Ir` drift across 4 re-runs: `+0.0001%` (`val2-pylib-10 stream w6_cand`), `-0.0013%` (`val2-jsonl-16 fresh w6_sftok`), `-0.3181%` (`w3_binary stream w5_cand`), `0.0000%` (`val2-docs-12 fresh w3_m3a`). Note `w3_binary stream w5_cand` showed `-29.79%` `DLmr` / `-5.80%` `DLmw` sensitivity to Valgrind thread interleaving even under `--fair-sched=yes`. |
| **C3. Claimed unseen `Ir/B` win counts (`10/12` fresh, `9/12` stream)** | **PASS (raw 12); QUALIFIED (disjoint 10)** | Verified exact on all 12 CG corpora (`9-3` stream, `10-2` fresh vs W5). After disqualifying the 2 overlapping corpora (`val2-pylib-10`, `w3_source`), **Strictly Disjoint 10** counts are **`7-3` stream** and **`9-1` fresh** vs W5 (`10-0` both vs W3), and **`6-4` stream vs `w6_stream_ht`** (`08209bd`) and **`3-7` fresh vs `pay_once_fresh`** (`3eeefa0`). |
| **D. Timing statistics & idle-VM reproduction** | **PARTIAL** | Original `eval_unseen.py` saved medians only (no raw per-round samples or IQR). Idle-VM cold-subprocess reproduction (`load1 = 0.58`, 7 alternating rounds, 7 corpora × 2 modes = 14 pairs) reproduced the sign of `w6_cand` vs `w5_cand` on **`12/14` (`85.7%`)**; the 2 flips (`w3_binary stream` `-2.7% -> +0.5%`, `val2-pylib-10 stream` `-3.1% -> +0.1%`) both had overlapping IQRs. **Critical `none`-subtraction distortion observed:** `w6_stream_ht` carries a higher `none` baseline (`3.6–9.4 ms`) on short decodes (`val2-fast-l1-10 stream`: `total` `19.444` vs `19.414 ms` — virtually tied — yet `net` shows `15.81` vs `14.66 ms`). Receipt: [`timing_audit.json`](timing_audit.json). |
| **E. Calibration/holdout non-overlap** | **FAIL (`15/17` clean, `2/17` overlapping)** | Exact compressed and decompressed SHA-256 hits: `0/17`. However, sequential truncation-tolerant tar-member parsing + ~4 KiB Gear CDC uncovered **severe contamination on 2 corpora**: (1) **`val2-pylib-10`** shares **`390/616` files (`6,225,663 / 10,485,742 B = 59.37%`, `53.300%` CDC)** with calibration `cg_source-8`; (2) **`w3_source`** shares **`73/222` files (`773,244 / 1,250,482 B = 61.84%`, `28.526%` CDC)** with calibration `source-small`. The other **15/17** unseen corpora (`10/12` CG corpora) are clean (`0.00%` tar-member, `0.000%–0.091%` CDC). Receipt: [`overlap.json`](overlap.json). |

---

## 2. Root Cause of Calibration/Holdout Contamination

1. **`val2-pylib-10.tar.gz` (labeled "disjoint C headers & Python 3.12 stdlib"):**
   - In [`research/perf_interface/scripts/build_v2_validation_corpora.py`](../../../perf_interface/scripts/build_v2_validation_corpora.py#L143-L144), `collect_files([Path("/usr/include"), Path("/opt/pyenv/versions/3.12.16/lib/python3.12")], ..., 10 * 1024 * 1024)` fills the 10 MiB budget completely inside `/usr/include/` before ever reaching Python 3.12 stdlib. Sample tar entries are `usr/include/aio.h`, `usr/include/aliases.h`, `usr/include/argp.h`.
   - Those are the same Ubuntu 24.04 headers already present in `cg_source-8.tar.gz` (`390/616` identical files, `59.37%` of file bytes, `53.300%` CDC chunk overlap). Note also host `/usr/include` drift: `corpus_split_v2.json` records `10,946,560` raw bytes whereas the materialized file is `10,967,040` bytes.
   - **Impact on conclusions:** `val2-pylib-10` had been the #1 headline "unseen" `Palette-Direct` win (`29.2%` palette coverage, `-12.3%` Ir/B vs W5 stream). It **must be disqualified** from strictly-disjoint unseen claims. After disqualification, `Palette-Direct` fired `> 5%` on only **one** strictly disjoint corpus (`val2-fast-l1-10`, `20.2%` palette, `0.021%` CDC overlap).
2. **`w3_source.tar.gz`:**
   - Shares `73/222` files (`61.84%` of file bytes, `28.526%` CDC overlap) with calibration `source-small.tar.gz`. It is also a tiny `1.4 MiB` single-chunk bypassed file (`direct_1t`), so disqualifying it affects no parallel algorithmic claim.
3. **Why initial `tarfile.open()` missed the overlap:**
   - Calibration archives `cg_source-8.tar.gz` and `cg_binary-8.tar.gz` are truncated at `8 MiB`, causing Python's `tarfile.open()` to raise `TarError`. [`audit_overlap.py`](audit_overlap.py) was updated with a truncation-tolerant sequential tar header parser so the exact file-level overlap is recorded verbatim in [`overlap.json`](overlap.json).

---

## 3. Idle-VM Cold-Subprocess Timing Reproduction (`timing_audit.json`)

**4-vCPU Xeon 8581C cloud VM, indicative only.** Run after all Cachegrind/parity/build work completed, with `/proc/loadavg` 1-minute load at `0.58` (`< 0.6` gate). Each corpus/mode ran 1 warmup + 5 `none` baselines and 1 warmup + 7 alternating rounds across all 6 arms in matched `cg` subprocess mode.

| Corpus | Mode | `W3` net [IQR] | `W5` net [IQR] | `w6_ht` / `PO` net [IQR] | `w6_cand` net [IQR] | `w6_sftok` net [IQR] | `w6_pal` net [IQR] | `vsW5` (orig) | Sign / IQR ov |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `val2-fast-l1-10` | `stream` | 13.83 [2.34] | 15.46 [1.88] | 14.66 [1.68] | 15.81 [1.75] | 15.55 [1.03] | 15.60 [1.32] | +2.3% (+7.9%) | Y / Y |
| `val2-fast-l1-10` | `fresh` | 14.04 [1.51] | 14.86 [1.74] | **11.09** [1.52] | 15.23 [1.39] | 15.45 [5.99] | 15.26 [2.29] | +2.5% (+8.8%) | Y / Y |
| `val2-docs-12` | `stream` | 10.41 [0.50] | 11.74 [1.57] | 11.58 [1.83] | 12.46 [1.03] | **11.43** [1.58] | 13.04 [0.86] | +6.1% (+4.2%) | Y / Y |
| `val2-docs-12` | `fresh` | 12.68 [1.56] | 12.46 [1.25] | **9.86** [1.47] | 13.43 [1.99] | 12.90 [1.89] | 13.85 [2.01] | +7.8% (+13.8%) | Y / Y |
| `val2-jsonl-16` | `stream` | 11.81 [2.81] | 14.17 [1.67] | **11.79** [1.87] | 13.31 [2.41] | 13.74 [1.22] | 13.62 [1.23] | -6.0% (-0.6%) | Y / Y |
| `val2-jsonl-16` | `fresh` | 13.37 [0.28] | 13.61 [1.75] | **11.78** [0.82] | 15.15 [0.81] | 16.29 [0.91] | 15.13 [0.69] | +11.3% (+11.4%) | Y / N |
| `heldout-docs` | `stream` | **31.65** [11.35] | 37.32 [4.95] | 33.29 [12.93] | 34.49 [5.46] | 34.11 [24.45] | 35.05 [4.68] | -7.6% (-7.7%) | Y / Y |
| `heldout-docs` | `fresh` | 42.62 [6.78] | 46.36 [5.37] | **36.14** [7.88] | 40.33 [9.44] | 44.27 [6.96] | 41.18 [9.84] | -13.0% (-11.3%) | Y / Y |
| `w3_binary` | `stream` | **15.58** [3.02] | 19.48 [3.84] | 19.21 [6.99] | 19.57 [7.38] | 17.76 [11.45] | 19.54 [9.75] | +0.5% (-2.7%) | N / Y |
| `w3_binary` | `fresh` | 21.73 [4.00] | 22.02 [1.02] | **18.21** [2.24] | 20.88 [3.55] | 23.72 [4.67] | 21.50 [4.41] | -5.2% (-3.9%) | Y / Y |
| `val2-stored-6` | `stream` | 54.86 [3.16] | 9.31 [2.18] | **4.78** [1.04] | 12.21 [1.46] | 11.42 [1.32] | 11.26 [1.64] | +31.2% (+28.0%) | Y / N |
| `val2-stored-6` | `fresh` | 64.81 [5.12] | 60.08 [13.43] | **2.79** [2.24] | 10.29 [2.24] | 16.26 [6.03] | 13.89 [4.62] | -82.9% (-80.9%) | Y / N |
| `val2-pylib-10` `[*]` | `stream` | 10.69 [2.08] | 11.86 [1.83] | **9.96** [1.53] | 11.87 [1.69] | 13.03 [1.74] | 12.03 [1.01] | +0.1% (-3.1%) | N / Y |
| `val2-pylib-10` `[*]` | `fresh` | 10.57 [2.42] | 10.97 [2.04] | **8.60** [1.85] | 14.45 [2.27] | 14.13 [1.67] | 14.52 [3.78] | +31.7% (+20.6%) | Y / N |

*`w6_ht` = `w6_stream_ht` (`08209bd`, `stream` rows); `PO` = `pay_once_fresh` (`3eeefa0`, `fresh` rows). `[*]` = overlapping calibration (`59.37%` tar / `53.30%` CDC vs `cg_source-8`).*

**`none`-subtraction distortion examples (raw `total` vs `none` medians):**
- `val2-fast-l1-10 stream`: `w6_cand` `total=19.444`, `none=3.635` (`net=15.81`); `w6_stream_ht` `total=19.414`, `none=4.758` (`net=14.66`). Raw wall time is within `0.03 ms` (`0.15%`).
- `val2-stored-6 stream`: `w6_cand` `total=18.503`, `none=6.295` (`net=12.21`); `w6_stream_ht` `total=14.152`, `none=9.372` (`net=4.78`). True total gap is `+30.7%`, not `+155%`.

---

## 4. Non-Reproducible / Qualified Claims Ledger

1. Inline "170/170 unseen parity" receipt: missing script/log and unreconstructable matrix (superseded by committed `408/408` receipt).
2. `val2-pylib-10` as "disjoint unseen Python stdlib": **FALSE** (59.37% tar-member overlap with `cg_source-8`; `/usr/include` headers only).
3. `w3_source` as "disjoint unseen source": **FALSE** (61.84% tar-member overlap with `source-small`).
4. Adv 3 synthetic workloads as "unseen holdout": **FALSE** (created in CP3 pre-freeze; stress suite only).
5. `UNSEEN_EVAL_SUMMARY.txt` `Bcm/KB` label: actually `(Bcm + Bim) / (raw_b / 1024.0)` (KiB, incl. indirect misses).
6. Original `eval_unseen.py` paired wall times: saved medians only without raw samples, IQRs, or `none`-ratio disclosure.

## 5. Reproduction Scripts & Receipts

- [`audit_identity.py`](audit_identity.py) -> [`identity.json`](identity.json)
- [`audit_parity.py`](audit_parity.py) -> [`parity.json`](parity.json)
- [`audit_cachegrind.py`](audit_cachegrind.py) -> [`cachegrind_audit.json`](cachegrind_audit.json)
- [`audit_overlap.py`](audit_overlap.py) -> [`overlap.json`](overlap.json)
- [`audit_timing.py`](audit_timing.py) -> [`timing_audit.json`](timing_audit.json)

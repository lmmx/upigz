# Wave 5 Cross-Cutting Defect Repairs (`research/w5_repairs/`)

**Base commit:** `e614b32f90aecf32a26f4a88488a9517c088a9a6` (`research/w4-lowthread-handoff`)  
**Branch:** `research/w5-crosscutting-repairs`  
**Build & safety:** `#![forbid(unsafe_code)]` (`0 unsafe`), `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, zero PGO, zero corpus sniffing.  
**Acceptance basis:** Deterministic `objdump` + Valgrind Cachegrind (`--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`) + analytical i9-10900K `cyc/B` delta (`0.25 cyc/Ir + 17 cyc/Bcm`). Cloud VM shuffled paired A/B (`round 0` dropped, log-GM + 95% Student's t-CI) is reported strictly as an *indicative sanity check*.

> **CRITICAL REPORTING BOUNDARY:** Large improvements on `heldout-stored.gz`, `heldout-multimember.gz` (`8K`/`64K`), and literal-depleted synthetic micro-probes are **DEFECT ELIMINATION ONLY** and must **never** be extrapolated as general-corpus speedups. Normal dynamic `cg_*` deltas are reported separately in Section 4.

---

## 1. Checkpoints & Verdicts

| Checkpoint | SHA | Scope |
|---|---|---|
| **CP1** | `4e3cd6c57cb64cef79e92663f9663ad58f8053ae` | Automated defect reproducer suite, table census, baseline Cachegrind (`data/cp1_baseline.json`, `CP1_DEFECTS.md`) |
| **CP2** | `7e26364b6e0aceee31f229819bc71a77a0a0356a` | 4 standalone `#![forbid(unsafe_code)]` repaired modules + full verification gate (`data/cp2_verify.txt`) |
| **CP3** | *(HEAD of branch)* | `chunks_exact::zip` & `out.truncate` cleanups, 32 B/iter SWAR scan, final `verify 1000`, full before/after Cachegrind (`data/cp3_cachegrind.json`), `objdump` (`data/cp3_objdump.txt`), indicative A/B (`data/cp3_ab.json`), `REPORT.md` |

| Defect | Standalone Module | Verdict | Recommendation for Phase 2 Integration |
|---|---|---|---|
| **1. Literal-tail cliff (`lp > lits_safe`)** | `src/repaired_replay.rs` | **KEEP (defect fix)** | Integrate `LITS_PAD = 8` + separate logical `lits_len` + explicit `while` loops (no `ChunksExact::zip`). Prefer `SKIP_ZERO_LIT = true` (`skip0`) to avoid dead 8-byte wild copy on match-only commands (wins 6/6 micro-probes, 4/6 normal `cg_*` slices). |
| **2. Stored-block & multi-member finder blowup** | `src/repaired_finder.rs` | **KEEP (defect fix)** | Integrate interleaved stored-block probe (`dyn_budget_bytes = 16 KiB` avoids stored probe on 4/6 normal dynamic slices while cutting `heldout-stored` `-94.3%`; `0` cuts `-96.0%`) + `member_aware` 32 B/iter SWAR candidate bounding with exact fake-`1f8b08` chaining recovery. |
| **3. `build_opt` overflow + `L983` refill cleanup** | `src/repaired_tables.rs` | **KEEP `build_opt_inline` + `REFILL_HOISTED`** (`REFILL_UNCOND` conditional) | `build_opt_inline` handles all valid complete trees (incl. `min_len > bits`) with `0` `build_slow` hits on all 12 corpora. **`REFILL_HOISTED` wins BOTH `Ir/B` AND modeled `cyc/B` on 6/6 dynamic `cg_*` slices** while preserving the 3-step literal unroll. Keep `REFILL_UNCOND` as optional bare-metal i9 test arm (`-8.03% Bcm` on `binary-8`, `-6.75%` on `elf-l9-8`). |
| **4. Truncated-trailer `data_len` guard** | `src/repaired_gzip.rs` | **KEEP (correctness fix)** | Always pass explicit `data_len` into `parse_header_bounded`, `verify_deflate_end_bounded` (aligned-up `end_byte <= data_len - 8`), and `verify_trailer_bounded`. Eliminates any chance of reading `IN_PAD` trailing zero bytes. |

---

## 2. Verification Gate Summary (`data/cp3_verify.txt`, `data/cp2_verify.txt`)

- **`build_opt_inline` valid complete `min_len > bits` test:** `BUILD_OPT_INLINE_SUMMARY min_len_gt_bits=PASS slow_hits=0`
- **Adversarial suite:** `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`
- **RFC 1952 invalid-stream & boundary parity:** `RFC1952_INVALID_SUMMARY checks=73 failures=0`
  - All 10 truncation offsets: `0, 1, 5, 10, hdr_end-1, hdr_end+1, gz.len()-9, gz.len()-8, gz.len()-4, gz.len()-1` (tested explicitly with final ISIZE byte `0x00` inside a 16-byte zero-padded buffer!)
  - Partial trailer-byte `end_bitpos` rejection, bad CRC-32, bad ISIZE, spoofed 4 GiB ISIZE, bad `FHCRC`, reserved flags, trailing garbage, `hlit > 286`, `hdist > 30`, `limit <= 322`, corrupt logical `lits_len`.
- **Fake `1f 8b 08` valid-looking gzip headers (with valid `FHCRC` and valid stored block start) inside payload:** `FAKE_1F8B08_SUMMARY stored_skips=4 concat_skips=1 concat_members=2 status=PASS`
- **Spectest (`levels 0..=10`, stored/fixed/dynamic, overlaps, `< 32 KiB` histories, embedded `1f 8b 08`):** `SPECTEST_SUMMARY streams=1000 short_lt32k=600 checks=5000 failures=0`
- **12 calibration + held-out corpora:**
  - `CORPUS_SUMMARY corpora=12 checks=84 status=PASS` (**`slow_hits=0` on all 12/12 corpora**)
  - `SHA256_MANIFEST_SUMMARY corpora=12 checks=24 status=PASS` (CP2 streaming Python `hashlib.sha256` vs `MANIFEST.json` across `direct_uncond` and `m3a_rep`)
- **Safety:** `grep '\bunsafe\b' src/` matches `#![forbid(unsafe_code)]` declarations only (`0 unsafe`).

---

## 3. Defect Elimination Tables (NOT General-Corpus Gains)

### 3A. Defect 1: Literal-Tail Cliff Micro-Probes (`repaired_replay.rs`, Pass 2 isolated)

| Micro-probe | `matches` | `lits` | Baseline P2 `Ir/m` (`Bcm/m`) | Repaired `pad` `Ir/m` (`Bcm/m`) | Repaired `skip0` `Ir/m` (`Bcm/m`) | `skip0` Recovery |
|---|---:|---:|---:|---:|---:|---:|
| `match_d1_len16` | 40,000 | 1 | 335.41 (1.0025) | 91.21 (0.0027) | **76.83 (0.0030)** | **4.37×** (`-99.7% Bcm`) |
| `match_d1_len258` | 10,000 | 1 | 4,266.68 (1.0164) | 214.46 (0.0159) | **199.60 (0.0169)** | **21.38×** (`-98.3% Bcm`) |
| `match_d4_len64` | 40,000 | 4 | 1,123.77 (1.0039) | 253.26 (0.0177) | **233.47 (0.0179)** | **4.81×** (`-98.2% Bcm`) |
| `match_d16_len64` | 40,000 | 16 | 1,123.84 (1.0039) | 259.38 (1.0044) | **257.36 (1.0044)** | **4.37×** |
| `match_d1000_len16` | 40,000 | 1,000 | 81.59 (0.0027) | 97.02 (0.0034) | **82.62 (0.0035)** | 0.99× (parity) |
| `match_d1000_len258` | 10,000 | 1,000 | 190.67 (0.0177) | 244.83 (0.0303) | **229.97 (0.0316)** | 0.83× |

*(Note: `match_d16_len64` stays at `1.0044 Bcm/m` because the `dist >= 8` copy loop alternates `filled < dist` and `filled >= dist` inside a 64-byte match; its `Ir/m` recovered `4.37×`. `skip0` beats `pad` on 6/6 micro-probes by `2.0–19.8 Ir/m`.)*

### 3B. Defect 2: Stored-Block & Multi-Member Finder Blowup (`repaired_finder.rs`)

| Case | Config | `chunks` (base → rep) | Baseline `Ir` | Repaired `Ir` | `ΔIr%` (`×`) | Baseline `Bcm` | Repaired `Bcm` | `ΔBcm%` | `DRAM B/B` (base → rep) |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|
| `heldout-stored.gz` (`1M`) | `b0, ma=1` | 4 → 5 (`kept=4`) | 436,436,999 | **17,588,226** | **-96.0% (24.81×)** | 9,131,537 | **51,586** | **-99.4%** | 2.38 → **2.13** |
| `heldout-stored.gz` (`1M`) | `b16k, ma=1` | 4 → 5 (`kept=4`) | 436,436,999 | **24,929,850** | **-94.3% (17.51×)** | 9,131,537 | 197,544 | **-97.8%** | 2.38 → **2.13** |
| `heldout-stored.gz` (`1M`) | `b32k, ma=1` | 4 → 5 (`kept=4`) | 436,436,999 | 32,171,380 | -92.6% (13.57×) | 9,131,537 | 341,937 | -96.3% | 2.38 → 2.13 |
| `heldout-multimember.gz` (`8K`) | `b0, ma=1` | **188 → 30** (`kept=29`) | 964,457,777 | **181,015,104** | **-81.2% (5.33×)** | 13,617,375 | 2,263,600 | **-83.4%** | 2.98 → **1.70** |
| `heldout-multimember.gz` (`8K`) | `b16k, ma=1` | **188 → 30** (`kept=29`) | 964,457,777 | **179,239,904** | **-81.4% (5.38×)** | 13,617,375 | 2,287,021 | **-83.2%** | 2.98 → **1.70** |
| `heldout-multimember.gz` (`64K`) | `b0, ma=1` | **76 → 14** (`kept=14`) | 400,287,303 | **92,466,338** | **-76.9% (4.33×)** | 4,977,708 | 771,425 | **-84.5%** | 2.13 → **1.63** |
| `heldout-multimember.gz` (`64K`) | `b16k, ma=1` | **76 → 14** (`kept=14`) | 400,287,303 | **91,066,423** | **-77.2% (4.40×)** | 4,977,708 | 771,392 | **-84.5%** | 2.13 → **1.63** |
| `heldout-multimember.gz` (`1M`) | `b0, ma=1` | 10 → 10 | 56,641,797 | 61,631,229 | +8.8% (0.92×) | 279,312 | 307,313 | +10.0% | 1.47 → 1.68 |

*(At `chunk = 1 MiB`, `heldout-multimember.gz` is `782 KiB < 1 MiB`, so baseline ran zero finder scan; the `+8.8%` reflects SWAR scanning + standalone glue across 10 small members.)*

---

## 4. Normal Dynamic `cg_*` Corpora Deltas (Zero Defect Extrapolation)

### 4A. Defect 3: `DirectDecoderRepaired` (`build_opt_inline` + 3-Step-Preserving `L983` Refill Cleanup)

Baseline is `REFILL_BASE` (original duplicate `(bc & 0xff) < 28 + 11` checks, identical `build_opt_inline`, identical `decode_vec_bounded`). Analytical i9-10900K `Δcyc/B = 0.25 × ΔIr/B + 17 × ΔBcm/B`.

| Slice | `base` `Ir/B` (`Bcm`) | `hoisted` `ΔIr/B` (`%`) | `hoisted` `ΔBcm%` | `hoisted` `Δcyc/B` | `uncond` `ΔIr/B` (`%`) | `uncond` `ΔBcm%` | `uncond` `Δcyc/B` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16.json.gz` | 7.276 (965,999) | **-0.033 (-0.45%)** | +0.51% | **-0.0033** | +0.318 (+4.37%) | -1.68% | +0.0630 |
| `cg_source-8.tar.gz` | 8.617 (421,304) | **-0.053 (-0.62%)** | +0.55% | **-0.0086** | +0.389 (+4.51%) | -3.24% | +0.0696 |
| `cg_binary-8.tar.gz` | 17.333 (1,099,844) | **-0.092 (-0.53%)** | +0.25% | **-0.0174** | +0.751 (+4.33%) | **-8.03%** | +0.0089 |
| `cg_heldout-docs-8.tar.gz` | 10.884 (385,744) | **-0.037 (-0.34%)** | +0.54% | **-0.0050** | +0.561 (+5.15%) | -3.45% | +0.1133 |
| `cg_heldout-elf-l9-8.tar.gz` | 12.353 (615,572) | **-0.053 (-0.43%)** | +0.37% | **-0.0087** | +0.519 (+4.20%) | **-6.75%** | +0.0455 |
| `cg_heldout-logs-l1-8.tar.gz` | 13.645 (315,257) | **-0.101 (-0.74%)** | +0.12% | **-0.0245** | +0.721 (+5.28%) | -0.28% | +0.1785 |

**Clear engineering winner:** `REFILL_HOISTED` beats `REFILL_BASE` on **6/6** dynamic slices in both `Ir/B` and modeled `cyc/B`. `REFILL_UNCOND` cuts `Bcm` sharply on match-heavy streams (`-8.03%` `binary-8`, `-6.75%` `elf-l9-8`) but loses modeled `cyc/B` at `17 cyc/Bcm` because of the `+4.2–5.3%` unconditional refill `Ir`.

### 4B. Standalone `pipeline_repaired` (`m3a_rep` vs `m3a_base`, `chunk = 1 MiB`, `1T`, `fresh`)

| Slice | `base` `Ir/B` | `b0_ma0` `Ir/B` (`vs base`) | Pure `ma1` Cost (`b0_ma1 / b0_ma0`) | `b16k_ma1 - b0_ma1` (`Ir/B`) | `skip0 - pad` (`Ir/B`) |
|---|---:|---:|---:|---:|---:|
| `cg_wd-16.json.gz` | 11.749 | 12.299 (+4.68%) | +1.21% | **-0.150** | **-0.031** |
| `cg_source-8.tar.gz` | 13.899 | 14.396 (+3.58%) | +1.15% | +0.070 | **-0.183** |
| `cg_binary-8.tar.gz` | 29.054 | 30.554 (+5.16%) | +1.46% | **-0.446** | +0.140 |
| `cg_heldout-docs-8.tar.gz` | 18.914 | **17.972 (-4.98%)** | +2.41% | +0.548 | **-0.108** |
| `cg_heldout-elf-l9-8.tar.gz` | 20.455 | 21.401 (+4.62%) | +1.48% | **-0.149** | +0.111 |
| `cg_heldout-logs-l1-8.tar.gz` | 23.419 | 24.643 (+5.23%) | +1.05% | **0.000** | **-0.480** |

*Honest note on standalone glue overhead:* `pipeline_repaired.rs` is a standalone integration harness that invokes `upigz_integration_candidate`'s `TokenDecoder` externally, allocates a fresh `member_out`, and pads/truncates `TokenStream.lits` per chunk; that glue accounts for the `+3.6–5.2%` vs `m3a_base` (confirmed by `cg_annotate`: `body_tokens_fused_lin_bce` is identical at `120,683,353 Ir`, and `cg_heldout-docs-8` still wins `-4.98%` overall because `find_stored_block_bounded` catches embedded stored blocks). Dropping the 4 repairs **directly into** the Phase 2 integration crate eliminates the `resize/truncate` and glue delta while preserving:
- `skip0` vs `pad`: `-0.031` to `-0.480 Ir/B` on 4/6 slices (`+0.11–0.14 Ir/B` on 2/6, `<= +0.5%`),
- `b16k` stored probe: `0.000` to `-0.446 Ir/B` on 4/6 slices vs `b0` (`+0.070` `source-8`, `+0.548` `docs-8`),
- `ma1` 32 B/iter SWAR scan: `+1.05%` to `+1.48%` on 5/6 slices (`+2.41%` on `docs-8`).

*Optimization discovered via `cg_annotate` during CP3:*
1. Removing per-block `out.truncate(o)` inside `repaired_tables.rs::decode_vec_bounded` eliminated `1.925B Ir` of repeated `memset` on `cg_wd-16` (`121.45 → 7.24 Ir/B`).
2. Replacing `out.resize(base + total, 0)` with `vec![0u8; total]` (`alloc_zeroed`) in `pipeline_repaired.rs` eliminated `17.07M Ir` of `memset` on `cg_wd-16`.
3. Replacing `.chunks_exact(32).zip(...)` with explicit `while` loops + `#[inline(never)]` on cold Phase 1/3 helpers in `repaired_replay.rs` eliminated `4.90M Ir` of `ChunksExact::zip` call overhead and `10.49M Ir` inside `replay_u8_token_stream_repaired`.
4. Unrolling `scan_next_member_header` SWAR scan to `32 B/iter` cut `ma1` overhead roughly in half (`+2.0–4.1%` → `+1.05–2.41%`).

---

## 5. `objdump` ISA Summary (`data/cp3_objdump.txt`)

| Symbol | Insns | Panics | `vmovdqu` | `bzhi` | `shrx` | `cmov` | `jcc` | `memcpy` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `integration_candidate::replay_u8_fast_bce_direct_crc_stripe` (base) | 1,329 | 6 | 32 | 0 | 0 | 18 | 151 | 12 |
| `repaired_replay::replay_u8_repaired_direct_crc_stripe` (`pad`) | 1,180 | **2** | 28 | 0 | 0 | **9** | 141 | 12 |
| `repaired_replay::replay_u8_repaired_direct_crc_stripe_skip0` (`skip0`) | **1,150** | **2** | 28 | 0 | 0 | **9** | 144 | 12 |
| `repaired_replay::replay_u8_token_stream_repaired` | 1,190 | **2** | 28 | 0 | 0 | **8** | 133 | 12 |
| `repaired_replay::replay_u8_token_stream_repaired_skip0` | 1,159 | **2** | 28 | 0 | 0 | **8** | 138 | 12 |
| `repaired_finder::find_block_repaired` | **115** | **0** | 0 | 0 | 0 | 4 | 10 | **0** |
| `repaired_finder::scan_next_member_header` (`32 B/iter` SWAR) | 662 | 6 | 4 | 3 | 15 | 5 | 93 | **0** |
| `DirectDecoderRepaired<REFILL_BASE>::body_u8_inner` | 1,998 | 9 | 28 | 8 | 11 | 54 | 199 | 6 |
| `DirectDecoderRepaired<REFILL_HOISTED>::body_u8_inner` | **1,972** | 9 | 28 | 8 | 11 | 54 | **198** | 6 |
| `DirectDecoderRepaired<REFILL_UNCOND>::body_u8_inner` | 1,979 | 10 | 28 | 8 | 11 | 54 | 199 | 6 |

---

## 6. Indicative Cloud VM Shuffled Paired A/B (`data/cp3_ab.json`)

11 rounds, `round 0` dropped (`n = 10`), log-GM + 95% Student's t-CI (`ratio < 1.0` means repaired faster). **Indicative sanity check ONLY.**

| Case | Category | Base Median (ms) | Repaired Median (ms) | Ratio GM `[95% CI]` |
|---|---|---:|---:|---|
| `heldout-stored_c1M` | Defect 2 fix | 186.57 | **24.83** | **0.1486** `[0.1246, 0.1771]` |
| `heldout-multimember_c64K` | Defect 2 fix | 117.79 | **31.41** | **0.2746** `[0.2313, 0.3260]` |
| `probe_d1_len258` | Defect 1 fix | 22.89 | 22.86 | **0.8542** `[0.7384, 0.9881]` |
| `cg_wd-16_c1M` | Normal dynamic | 63.63 | 66.14 | 1.0349 `[0.9978, 1.0734]` |
| `cg_source-8_c1M` | Normal dynamic | 34.75 | 35.41 | 1.0228 `[1.0046, 1.0414]` |
| `cg_binary-8_c1M` | Normal dynamic | 63.58 | 67.20 | 1.0683 `[1.0409, 1.0964]` |
| `cg_heldout-docs-8_c1M` | Normal dynamic | 46.70 | **44.58** | **0.9559** `[0.9486, 0.9632]` |
| `cg_heldout-elf-l9-8_c1M` | Normal dynamic | 46.65 | 49.23 | 1.0287 `[0.9806, 1.0791]` |
| `cg_heldout-logs-l1-8_c1M` | Normal dynamic | 46.75 | 49.40 | 1.0614 `[1.0466, 1.0765]` |

---

## 7. Reproduction

```bash
export UPIGZ_CORPORA=/tmp/w5-corpus
export CARGO_TARGET_DIR=/tmp/w5-targets/crosscutting-repairs
cargo build --release
$CARGO_TARGET_DIR/release/upigz_w5_repairs verify 1000
python3 bench_cg.py cp1 data/cp1_baseline.json
python3 bench_cg.py cp3 data/cp3_cachegrind.json
python3 bench_ab.py data/cp3_ab.json 11
```

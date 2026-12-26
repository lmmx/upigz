# Wave 5 Unified Integration Candidate Report (`upigz_w5_candidate`)

- **Branch:** `research/w5-integration-candidate`
- **Measured Code Checkpoint (CP2):** `c67c19fc33b8054b1e1f41716a71ce210171cbab` (CP1: `d663ffbc0752a5bd0ddba37898b628707b6fa091`)
- **Base Handoff:** `research/w4-lowthread-handoff` @ `e614b32f90aecf32a26f4a88488a9517c088a9a6`
- **W3 Qualification Reference (untouched):** `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`
- **Safety & Build:** `#![forbid(unsafe_code)]` across every Wave 5 crate (`0 unsafe`); `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`; zero PGO; zero special-corpus dispatch.
- **Acceptance Standard:** All verdicts rest on deterministic ISA/microarchitectural evidence (`objdump`, Valgrind Cachegrind `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --cache-sim=yes --branch-sim=yes`, DRAM `B/B`, and Peer 4's calibrated Comet Lake-S i9-10900K analytical model). Cloud VM wall-clock paired A/B timings and CLI measurements are reported strictly as **indicative sanity checks only**; bare-metal i9-10900K decides final defaults.

---

## 1. Executive Summary

Wave 5 composed the surviving Wave 4 mechanisms into one safe-Rust successor crate (`research/w5_candidate/`) without modifying `master`, PR `#24`, `ready/bench-i9-race`, or any W3/W4 branch.

- **Streaming `t = 1` (`direct_1t`: `L2` + inline `build_opt` + `L4 192 KiB` ring + stripe CRC-32):** **STRONG KEEP.** Cuts `Ir/B` by **`-48.1%` to `-55.2%`** (`0.448×–0.519×`) vs W3 `m3a_lin_composed` across all 6 steady-state `cg_*` slices, with DRAM traffic down to **`0.069–0.137 B/B`** (vs `1.287–1.650 B/B` in W3).
- **Streaming `t = 2` (`Split-Direct 2T`, empirically shifted `f* = 0.61`, `B(2) = 1 MiB`, `6A` suffix):** **KEEP.** After removing the duplicate `SHARED_LUT` `OnceLock` in CP2, the `t=2` constructor delta dropped by `~2.13M Ir` (now `+1.08M..+1.66M Ir`, `+3,158 DLmw` fixed). Under real multi-core scheduling (indicative VM A/B), `Split-Direct 2T` delivers **`1.37×–1.54×` over `1T`** on `wd-64`/`wd-256`/`heldout-wd-tail`/`binary-32` (`0.724×–0.867×` vs W3 `m3a_lin_composed`). See §3 for the Valgrind single-CPU scheduling note.
- **Streaming `t >= 3` (`M3a-lin R192K + L2 + 6A + PAD_LITS + strict data_len + strict pipelined_t`, `DIRECT_C0 = false`, `L983_FIX = false`, `dyn_budget = 16 KiB`):** **KEEP.** Cuts `Ir/B` by **`-13.1%` to `-28.4%`** (`0.716×–0.869×`) vs W3 `m3a_lin_composed` on every slice `>= 2 MiB` (`cg_source-8` at `1.33 MiB` cleanly bypasses to `direct_1t` at `6.819 Ir/B`, `-54.5%`). CP2's `DIRECT_C0 = false` + `dyn_budget = 16 KiB` reversed Peer 4's `source-32` regression (`1.145× → 0.934×`) and shrank `wd-256` (`1.093× → 1.025×` indicative A/B).
- **Fresh-output `t = 1` (`direct_1t` + bomb-safe `ISIZE` `prealloc`):** **STRONG KEEP.** Cuts `Ir/B` by **`-43.3%` to `-53.8%`** (`0.462×–0.567×`) vs W3 `m3a_lin_composed` across all 6 `cg_*` slices at **`1.002–1.022 B/B` DRAM**.
- **Fresh-output `t >= 3` (`M3a-lin R192K + L2`, `6A` gated OFF):** **CONDITIONAL KEEP.** Gating `6A` off prevents the `LL = 16–20 MiB` eviction cliff (`DLmr 1.54×–2.80×`, `DLmw 1.31×–1.90×`). CP2's F9 fix (`vec![0u8; total_member_len]` when `base == 0`) cut `cg_wd-16` `fresh t=4` from `13.06 → 12.181 Ir/B` (`-6.7%`), `DLmr -41.9%`, `DLmw -26.0%`; remaining `+0.5%..+6.3% Ir/B` vs W3 stems primarily from `PAD_LITS`/`copy_long_ge32` bounds checks (see §8).
- **Defect Eliminations (not extrapolated to normal corpora):** On `heldout-stored` (`1 MiB` chunks), `w5_candidate` cuts `Ir/B` from `115.5 → 1.765` (`t=1`, `65.4×`) and `6.220` (`t=4`, `18.6×`). On `heldout-multimember` (`64 KiB` chunks), `Ir/B` drops from `121.5 → 12.851` (`t=1`, `9.46×`) and `39.055` (`t=4`, `3.13×`). On literal-depleted micro-probes (`lp > lits_safe`), Peer 3's `SKIP_ZERO_LIT + LITS_PAD=8` removes the `4.37×–21.38×` scalar-tail cliff.

---

## 2. Sub-Wave Summary (Peers 1–5 + Candidate CP1/CP2)

| Component | Branch & Verified Head SHA | Key Outcome |
|---|---|---|
| Durable Corpora | `research/w5-bench-data` (`e4875289d69f1dace3f9d8d820a028c2993c0756`) | Orphan branch preserving 4 OS-derived archives + `MANIFEST.json`; `w5_corpus.py` `4/4` unit tests, `18/18` cold fetch+check PASS. W3's original `source.tar.gz`/`binary.tar.gz` confirmed absent everywhere (honestly disclosed, never fabricated). |
| Peer 1 — Low-Thread Composition | `research/w5-lowthread-comp` (`1d046b20c9268c5d99257cadf7d6f81fdd10c17d`) | KEEP `direct_1t` (`L2 + build_opt_inline + L4 192K`), KEEP `split_direct_2t_6a` (empirically shifted `f* = 0.60–0.63`, `B(2) = 1 MiB` after `L2`), KEEP safe bounded-spin `decoupled_spsc_2t_16k` as fallback/diagnostic; STOP `UNCOND_DIST_REFILL` (`+7.4%..+12.1% Ir/B`). |
| Peer 2 — High-Thread Composition | `research/w5-highthread-comp` (`2f635393508fd44d7cfdbb72147711e3213bddf8`) | STRONG KEEP `M3a-lin R192K + L2 + 6A + PAD_LITS + inline build_opt + strict data_len + pipelined_t` in `stream` (`-18.1%..-35.5% Ir/B` vs matched W3; `L2 × 6A` sub-additive residual `+1.9%..+3.4%`). STOP `6A` in `fresh` (`LL=16 MiB` cliff). STOP `L983_FIX` (`+1.1%..+5.2% Ir`). Fixed `MAX_LIT_RUN=510` / `LIT_ONLY_TAG` & RFC 1951 §3.2.7 zero-distance literal-only block. |
| Peer 3 — Cross-Cutting Repairs | `research/w5-crosscutting-repairs` (`8e23c7c7458ad7835157212a9022a34611287677`) | All 4 defect repairs KEEP: `SKIP_ZERO_LIT + LITS_PAD=8`, `repaired_finder.rs` (`heldout-stored -96.0% Ir`, `multimember -77.2% Ir`), `build_opt_inline + REFILL_HOISTED` (`0` `build_slow` hits across 12 corpora), `repaired_gzip.rs` strict `data_len` bounds (`73/73` checks). |
| Peer 4 — Independent Pricing | `research/w5-independent-pricing` (`449f26f8e65a3fdd079a31722210dc8a2baae579`) | Strict zero-refit OOS `Ir` MAPE: `w5_direct_1t` `3.94%` (`n=10`), `w5_decoupled_spsc_2t` `4.71%` (`n=5`), `ht_w5_full_stream` `2.23%` (`n=5`), `ht_w5_full_fresh` `1.60%` (`n=4`), `w5_split_direct_2t` non-extinct `>=1M` `3.78%` (`n=2`; raw `n=5` `24.71%`). Flagged 4 `ADJUST` items (duplicate `SHARED_LUT`, `dyn_budget=0`, `DIRECT_C0`/`tail_buf` regression, `copy_long_ge32` + `build_slow` instantiations). |
| Peer 5 — Adversarial & Lean Review | `research/w5-adversarial-review` (`e78d546dbb69473de0b9a7f69339b8881aa0a288`) | `9/9` release tests, `39,884` Lean semantic-twin checks, `1,031` malformed/parity checks (`0` release panics), `lean/Wave5Composition.lean` drafted (`0` `sorry`/`admit`/`native_decide`/custom `axiom`; `lean`/`lake` unavailable on VM). Found F1–F9. |

### CP2 Fixes Applied (`d663ffbc → c67c19fc`)

- **F1 (CRITICAL):** Added `if pos > in_end { break false/None; }` before the second `refill!()` in `highthread/tokens.rs`, `lowthread/tokens_6a.rs`, and `lowthread/tokens_only.rs`.
- **F2 (HIGH):** Added `if body_end <= body0 { return Err("truncated gzip body"); }` in `lowthread/split_direct_2t.rs` (eliminates debug underflow panic on valid `FNAME` header with truncated body).
- **F4 (MEDIUM):** Added `raw[cand] == 0x1f` re-check after SWAR borrow and tightened `valid_stored_chain` to `chained >= 2` in `repairs/repaired_finder.rs`.
- **F5 (partial):** Redirected `shared_lut()` to `global_lut16_nib()`, removed duplicate `OnceLock<Lut16Nibble>` (`~2.13M Ir` constructor waste).
- **F8 (MEDIUM):** Tightened RFC 1951 §3.2.7 incomplete-tree check (`left > 0 && !(nz == 0 || (nz == 1 && count[1] == 1))`) across `highthread/fast_tables.rs`, `lowthread/fast_tables.rs`, `repairs/repaired_tables.rs`, and `lowthread/direct_1t.rs`.
- **F9 (MEDIUM):** Replaced `out.resize(base + total_member_len, 0)` with `vec![0u8; total_member_len]` when `base == 0` in `highthread/pipeline.rs`.
- **Peer 4 ADJUST-1/2:** Set `FinderConfig::default().dyn_budget_bytes = 16 * 1024` and `DIRECT_C0 = false` in `src/lib.rs`.

**CP2 Verification Gate (`data/cp2_verify.txt`):** `cargo test --release` **4/4 PASS**, `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`, `SPECTEST_SUMMARY streams=2000 short_lt32k=1200 checks=20000 failures=0`, `CORPUS_SUMMARY corpora=12 checks=360 failures=0 status=PASS`.

---

## 3. Identical-Condition W5 vs W3 Reproduction (`data/cp3_cachegrind.json`)

Measured inside a single binary (`upigz_w5_candidate`, CP2 `c67c19fc`) with matched chunk sizes (`1 MiB` steady-state, `256 KiB` `heldout-small-1m`, `64 KiB` `heldout-multimember`), identical input padding/CRC/ISIZE, subtracting `cg none` baseline. Geometry: `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`.

### A. Streaming Mode (`Ir/B`, `Bcm/B`, `DRAM B/B`)

#### Normal Steady-State Corpora (`1 MiB` chunks)

| Slice | `w5 t=1` (`Ir/B`) | `w5 t=2`* (`Ir/B`) | `w5 t=4` (`Ir/B`) | `w3_m3a t=4` (`Ir/B`) | `w3_m1 t=4` (`Ir/B`) | `w3_m0b t=4` (`Ir/B`) | `w3_m0m t=4` (`Ir/B`) | `w5 t=1 / m3a` | `w5 t=4 / m3a` | `w5 t=4` DRAM | `m3a t=4` DRAM |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | **6.362** | 6.427 | **11.116** | 12.786 | 16.899 | 17.275 | 20.712 | **0.498×** | **0.869×** | 1.253 | 1.267 |
| `cg_source-8` | **6.819** | 7.017 | **6.819**† | 15.017 | 18.566 | 18.417 | 20.303 | **0.454×** | **0.454×**† | 0.137 | 1.461 |
| `cg_binary-8` | **15.242** | 15.437 | **21.524** | 30.079 | 36.266 | 24.705 | 29.507 | **0.507×** | **0.716×** | 1.806 | 1.537 |
| `cg_heldout-docs-8` | **9.698** | 9.896 | **15.295** | 19.843 | 30.286 | 20.182 | 25.392 | **0.489×** | **0.771×** | 1.353 | 1.803 |
| `cg_heldout-elf-l9-8` | **11.184** | 11.379 | **16.277** | 21.543 | 26.898 | 20.929 | 25.646 | **0.519×** | **0.756×** | 1.655 | 1.561 |
| `cg_heldout-logs-l1-8` | **11.015** | 11.211 | **20.438** | 24.627 | 29.046 | 25.128 | 28.841 | **0.447×** | **0.830×** | 2.005 | 1.463 |
| `heldout-small-1m` (256K) | **9.835** | 9.835 | **9.835**† | 21.609 | 28.494 | 30.500 | 30.563 | **0.455×** | **0.455×**† | 1.093 | 3.277 |

*\*Valgrind scheduling note:* Under Valgrind's default serialized scheduler (`--fair-sched=no`), `Split-Direct 2T` Core 0 decodes to `stop_bp` and aborts Core 1 before Core 1 executes, yielding `dI = +1.08M..+1.66M Ir`, `dDLmw = +3,158`, and near-identical `Bcm/B` vs `t=1`. Peer 4's active-split Cachegrind runs (`cg_wd-16` `9.37 Ir/B`, `cg_binary-8` `17.59 Ir/B`, `cg_heldout-logs-l1-8` `16.96 Ir/B`) capture both halves running, and live A/B (§5) confirms parallel `2T` speedup (`0.983` vs `0.716 GB/s` on `wd-64`).  
*†Clean small-input bypass:* `cg_source-8` (`1.33 MiB gz`) and `heldout-small-1m` (`0.29 MiB gz`) are `< 2 * chunk_bytes`, so `select_path` cleanly dispatches `t=4` to `direct_1t`.

#### Defect-Elimination Controls (Reported Separately — Do NOT Extrapolate)

| Slice | `w5 t=1` (`Ir/B`) | `w5 t=2` (`Ir/B`) | `w5 t=4` (`Ir/B`) | `w3_m3a t=4` (`Ir/B`) | `w3_m1 t=4` (`Ir/B`) | `w3_m0b t=4` (`Ir/B`) | `w3_m0m t=4` (`Ir/B`) | Defect Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `heldout-multimember` (64K) | **12.851** | 12.851 | **39.055** | 122.053 | 210.881 | 249.775 | 296.809 | Member-aware finder (`9.5×` at `1T`, `3.1×` at `4T`) |
| `heldout-stored` (1M) | **1.765** | 2.241 | **6.220** | 115.534 | 116.167 | 121.069 | 175.736 | Stored-block chain fast path (`65.4×` at `1T`, `18.6×` at `4T`) |

### B. Fresh-Output Mode (`1 MiB` chunks)

| Slice | `w5 t=1` (`Ir/B`) | `w3_m3a t=1` (`Ir/B`) | `w5 t=1 / m3a` | `w5 t=4` (`Ir/B`) | `w3_m3a t=4` (`Ir/B`) | `w5 t=4 / m3a` | `w5 t=4` DRAM | `m3a t=4` DRAM |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | **6.661** | 11.757 | **0.567×** | 12.181 | 11.767 | 1.035× | 1.412 | 1.346 |
| `cg_source-8` | **6.971** | 13.908 | **0.501×** | **6.971**† | 13.898 | **0.502×**† | 1.002 | 1.384 |
| `cg_binary-8` | **14.614** | 29.092 | **0.502×** | 29.479 | 29.070 | 1.014× | 2.062 | 1.883 |
| `cg_heldout-docs-8` | **9.760** | 19.030 | **0.513×** | 20.248 | 19.056 | 1.063× | 1.911 | 1.787 |
| `cg_heldout-elf-l9-8` | **11.023** | 20.492 | **0.538×** | 21.223 | 20.506 | 1.035× | 1.797 | 1.644 |
| `cg_heldout-logs-l1-8` | **10.846** | 23.494 | **0.462×** | 23.646 | 23.517 | 1.005× | 1.751 | 1.684 |

*Note on `fresh t=4`:* `6A` is intentionally gated OFF in `fresh` mode to avoid the `LL=16–20 MiB` eviction cliff (`DLmr 1.54×–2.80×`). After CP2's F9 fix (`vec![0u8; total_member_len]`), `cg_wd-16` dropped `13.06 → 12.181 Ir/B` (`-6.7%`, `DLmr -41.9%`, `DLmw -26.0%`); the small remaining `+0.5%..+6.3%` gap vs W3 `m3a_lin_composed` aligns with Peer 4's finding on `PAD_LITS`/`copy_long_ge32` per-iteration bounds checks (`+1.6%..+2.3% Ir`) and `build_slow` delegation inside `highthread`.

### C. Original W3 Qualification Archives (`data/cp3_w3_qual_cachegrind.json`)

Both W3 qualification archives appeared externally on `origin/bench-data` @ `9a76bfdeeed84de68fa05a8dd64de30a084acd74` (`2026-12-26T21:22:25Z`), matching `W3_OPTIONAL` bit-for-bit via `w5_corpus.py fetch-w3` and passing `zcat` SHA-256 verification across `t = 1, 2, 4` (`source.tar.gz`: `387,871 B` gz / `1,423,360 B` raw `273ac5ea…`, `256 KiB` chunks; `binary.tar.gz`: `4,914,340 B` gz / `17,428,480 B` raw `bc871f1b…`, `1 MiB` chunks). Same CP2 binary (`c67c19fc`) and Cachegrind geometry:

| Archive | Mode | `w5 t=1` (`Ir/B`) | `w5 t=2` (`Ir/B`) | `w5 t=4` (`Ir/B`) | `w3_m3a t=4` (`Ir/B`) | `w3_m1 t=4` | `w3_m0b t=4` | `w3_m0m t=4` | `w5 t=1 / m3a` | `w5 t=4 / m3a` | `w5 t=4` DRAM | `m3a t=4` DRAM |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `source.tar.gz` (256K) | `stream` | **11.681** | **11.681**† | **11.681**† | 29.297 | 34.862 | 31.948 | 34.743 | **0.401×** | **0.399×**† | 0.806 | 2.784 |
| `source.tar.gz` (256K) | `fresh` | **10.841** | — | **10.841**† | 27.619 | — | — | — | **0.394×** | **0.393×**† | 1.012 | 2.032 |
| `binary.tar.gz` (1M) | `stream` | **10.965** | **16.432**‡ | **14.666** | 21.784 | 26.688 | 19.230 | 24.523 | **0.503×** | **0.673×** | 0.542 | 1.362 |
| `binary.tar.gz` (1M) | `fresh` | **10.793** | — | 20.951 | 20.776 | — | — | — | **0.519×** | 1.008× | 1.761 | 1.651 |

*†`source.tar.gz` (`387,871 B` gz) cleanly bypasses `t=2` and `t=4` to `direct_1t`. ‡On `binary.tar.gz` `stream t=2`, both `Split-Direct 2T` halves ran inside Cachegrind (`Bcm/B = 0.11855` vs `t=1` `0.08438`), delivering **`0.755×`** (`-24.5% Ir/B`, `-49.7% DRAM`) vs W3 `m3a_lin_composed`.*

---

## 4. Calibrated i9-10900K Model Projections (Peer 4, Pre-CP2)

Source: `research/w5-independent-pricing` @ `449f26f8e65a3fdd079a31722210dc8a2baae579` (`Comet Lake-S i9-10900K`, `10C/20T`, `4.9 GHz`, `35.0 GB/s` DDR4-3200 ceiling).

- **Streaming (`wd-64` / `heldout-wd-tail`):** `t=1` **`1.43`**, `t=2` **`1.35`**, `t=4` **`2.29 / 2.30`**, `t=8` **`4.55 / 4.56`**, `t=10` **`5.66 / 5.67`**, `t=20` **`5.59 / 5.60 GB/s`** (all core/chain/coherence bound; DRAM ceiling `22.35–30.43 GB/s`).
- **Fresh-output (`wd-64`, `call_only / drop_included` GB/s):**
  - `t=1`: `calloc_4k mid (300 ns)` `1.40 / 1.33`, `map_hugetlb` `1.54 / 1.46`.
  - `t=4`: `calloc_4k mid` `2.61 / 2.39`, `map_hugetlb` `3.15 / 2.84`.
  - `t=10 / 20` (10-chunk cap on `wd-64`): `calloc_4k opt` `6.75 / 5.46`, `mid` `5.08 / 4.31`, `pess` `3.70 / 3.28`, `madv_hugepage` (bimodal compaction caveat) `7.20 / 5.75`, `map_hugetlb` `7.59 / 6.00`.
- **Zero-refit OOS `Ir` MAPE (CP1 params frozen before held-out):** `w5_direct_1t` `3.94%` (`n=10`), `w5_decoupled_spsc_2t` `4.71%` (`n=5`), `ht_w5_full_stream` `2.23%` (`n=5`), `ht_w5_full_fresh` `1.60%` (`n=4`), `w5_split_direct_2t` non-extinct `>=1M` `3.78%` (`n=2`; raw `n=5` `24.71%` from `<1M` bypass and `6A` extinguishing both halves).

---

## 5. Indicative Cloud VM Shuffled Paired A/B (`data/cp3_ab_summary.json`)

**INDICATIVE SANITY CHECK ONLY** (6 rounds, round 0 dropped → 5 measured rounds; log-GM ratio + 95% Student's t-CI; `< 1.00` means `w5_candidate` faster). Bare-metal i9-10900K decides final defaults.

| Corpus | `stream t=1` (`w5` GB/s, vs `m3a`) | `stream t=2` (`w5` GB/s, vs `m3a`) | `stream t=4` (`w5` GB/s, vs `m3a`) | `fresh t=1` (`w5` GB/s, vs `m3a`) | `fresh t=4` (`w5` GB/s, vs `m3a`) |
|---|---|---|---|---|---|
| `wd-256` | `0.694`, **0.592** `[0.559, 0.626]` | `0.973`, **0.826** `[0.792, 0.862]` | `1.483`, `1.025` `[1.005, 1.045]` | `0.470`, **0.687** `[0.651, 0.724]` | `0.943`, `1.238` `[0.907, 1.689]` |
| `wd-64` | `0.716`, **0.614** `[0.521, 0.723]` | `0.983`, **0.798** `[0.751, 0.847]` | `1.331`, `1.016` `[0.950, 1.087]` | `0.471`, **0.675** `[0.649, 0.701]` | `0.960`, `1.080` `[1.069, 1.092]` |
| `heldout-wd-tail` | `0.711`, **0.581** `[0.559, 0.603]` | `0.984`, `0.867` `[0.722, 1.041]` | `1.354`, `1.070` `[1.032, 1.109]` | `0.464`, **0.714** `[0.677, 0.753]` | `0.957`, `1.074` `[1.008, 1.145]` |
| `source-32` | `0.708`, **0.484** `[0.466, 0.502]` | `0.797`, `0.832` `[0.648, 1.069]` | `1.190`, **0.934** `[0.838, 1.043]` | `0.454`, **0.584** `[0.563, 0.605]` | `0.809`, `1.082` `[1.022, 1.146]` |
| `binary-32` | `0.307`, **0.583** `[0.573, 0.594]` | `0.472`, **0.724** `[0.699, 0.750]` | `0.671`, **0.928** `[0.786, 1.096]` | `0.259`, **0.593** `[0.574, 0.612]` | `0.482`, `1.146` `[1.103, 1.191]` |
| `heldout-docs` | `0.551`, **0.549** `[0.541, 0.557]` | `0.474`, **0.647** `[0.471, 0.889]` | `0.784`, `0.933` `[0.835, 1.041]` | `0.407`, **0.541** `[0.517, 0.566]` | `0.538`, `1.050` `[0.936, 1.177]` |
| `heldout-elf-l9` | `0.398`, **0.613** `[0.571, 0.658]` | `0.611`, **0.735** `[0.683, 0.791]` | `0.871`, **0.816** `[0.800, 0.833]` | `0.311`, **0.666** `[0.625, 0.710]` | `0.620`, `1.076` `[0.917, 1.264]` |
| `heldout-logs-l1` | `0.653`, **0.401** `[0.371, 0.433]` | `0.816`, **0.598** `[0.580, 0.616]` | `0.768`, `1.030` `[0.940, 1.130]` | `0.419`, **0.516** `[0.488, 0.546]` | `0.723`, `1.160` `[0.988, 1.362]` |
| `heldout-small-1m` | `0.565`, **0.505** `[0.466, 0.546]` | `0.573`, **0.503** `[0.435, 0.582]` | `0.552`, **0.429** `[0.390, 0.473]` | `0.626`, **0.544** `[0.526, 0.563]` | `0.609`, **0.451** `[0.385, 0.528]` |
| `source-small` | `0.472`, **0.139** `[0.114, 0.170]` | `0.470`, **0.231** `[0.203, 0.264]` | `0.146`, `0.950` `[0.843, 1.070]` | `0.503`, **0.145** `[0.136, 0.153]` | `0.144`, `0.959` `[0.884, 1.040]` |
| `heldout-multimember`† | `0.393`, **0.068** | `0.389`, **0.106** | `0.103`, **0.501** | `0.350`, **0.060** | `0.117`, **0.369** |
| `heldout-stored`† | `5.578`, **0.005** | `2.945`, **0.013** | `1.200`, **0.062** | `3.488`, **0.008** | `0.884`, **0.081** |

*†Defect-elimination controls; not general-corpus speedups.* Note that `stream|source-32|t4` improved from `1.145×` (pre-CP2) to `0.934×` (CP2), and `stream|wd-256|t4` improved from `1.093×` to `1.025×`. Against `w3_m1_lin_composed`, `w3_m0_branchless_composed`, and `w3_m0_master`, `w5_candidate` wins across **every** `stream` cell (`0.45×–0.90×` normal, `0.004×–0.39×` defect).

---

## 6. Separate CLI Reference (`data/cp3_cli.json`, Indicative VM Only)

Parent process via `os.wait4`, `stdout → /dev/null`, 4 runs (median wall ms & GB/s). *Harness RSS note:* `ru_maxrss` of `78.3 MiB` is the Python parent's fork peak (after loading earlier Cachegrind/CSV data in the same process), **not** true child RSS; only values above `78.3 MiB` reflect child memory (`libdeflate-gunzip` on `wd-256`: `294.8 MiB`; `w5_zcat` on `wd-256`: `80.3 / 107.2 / 137.1 MiB` for `1t/2t/4t`).

| Corpus | `igzip 2.31.0` (`GB/s`) | `libdeflate-gunzip 1.19` (`GB/s`) | `w5_zcat 1t` (`GB/s`) | `w5_zcat 2t` (`GB/s`) | `w5_zcat 4t` (`GB/s`) |
|---|---:|---:|---:|---:|---:|
| `wd-256` | `0.652` | `0.501` | `0.569` | `0.706` | **`0.867`** |
| `wd-64` | `0.615` | `0.465` | `0.527` | `0.473` | **`0.657`** |
| `source-32` | **`0.646`** | `0.476` | `0.416` | `0.471` | `0.495` |
| `binary-32` | `0.315` | `0.267` | `0.229` | **`0.317`** | `0.306` |
| `heldout-docs` | **`0.415`** | `0.381` | `0.315` | `0.369` | `0.309` |
| `heldout-elf-l9` | `0.350` | `0.338` | `0.282` | **`0.370`** | `0.357` |
| `heldout-logs-l1` | **`0.622`** | `0.444` | `0.431` | `0.411` | `0.432` |

*(Wave 5 intentionally did not duplicate the separate CLI I/O repair investigation; `w5_zcat` uses a plain `1 MiB` `BufWriter<Stdout>` and synchronous file read.)*

---

## 7. `objdump` ISA Summary (`data/cp3_objdump_summary.txt`)

Hot-loop inspection (`upigz_w5_candidate` CP2 release binary, top 60 symbols in `data/cp3_objdump.json`):
- `direct_1t::DirectDecoder::body_u8::<false>`: `1,477 insns`, `12 panics`, `8 bzhi`, `15 shrx`, `15 cmov`, `0 memcpy`.
- `highthread::tokens::TokenDecoder::body_direct_u8::<true, false, true>`: `1,406 insns`, `25 panics`, `8 bzhi`, `15 shrx`, `20 cmov`, `0 memcpy`.
- `lowthread::tokens_6a::TokenDecoder::body_direct_u8`: `1,384 insns`, `22 panics`, `8 bzhi`, `15 shrx`, `20 cmov`, `0 memcpy`.
- `highthread::tokens::TokenDecoder::body_tokens::<true, true, false>`: `1,942 insns`, `41 panics`, `8 bzhi`, `15 shrx`, `8 cmov`, `0 memcpy`.
- `lowthread::tokens_6a::TokenDecoder::body_tokens::<true, false>`: `1,945 insns`, `41 panics`, `8 bzhi`, `15 shrx`, `16 cmov`, `4 memcpy`.
- Zero `unsafe` anywhere (`#![forbid(unsafe_code)]`).

---

## 8. Honest Open Follow-Ups (Not Modified After CP2)

To keep the CP3 measurement binary strictly matched to `c67c19fc`, the following non-blocking items remain open for Wave 6 / post-i9 cleanup:

1. **F3 (`highthread/pipeline.rs`):** All three entry points use only `ChunkPlan.starts`, discarding `provisional_body_end` / `bounded_by_candidate` / `next_header_candidate`. Byte-exactness holds, but parallelism past an embedded fake `1f 8b 08` header in a `> 2 MiB` single member is lost.
2. **F5 (remaining hygiene in `lowthread/split_direct_2t.rs`):** `ExecMode::Barrier` matches `ExecMode::Pipelined`, unused `SafeReq::ResolveMid` arm, trailing-member recursive call forwards `force_split_bp` and skips stat updates, minor dead-code warnings.
3. **F6 (`lowthread/` gzip import):** `direct_1t.rs`, `split_direct_2t.rs`, and `decoupled_spsc_2t.rs` still import `m3a::gzip` (protected today by `lib.rs::check_bounds` + `&padded[..data_len]`); consolidate onto `repairs::repaired_gzip`.
4. **F7 (fresh prealloc hints):** `decode_fresh_w5` reserves `data_len * 3` upfront; `decode_fresh_prealloc` uses the last member's `ISIZE` trailer for member 1 (both bomb-safe).
5. **`PAD_LITS` / `copy_long_ge32` & `build_slow` cleanup (Peer 4):** Removing per-iteration bounds checks in `match_copy_u8_l2::copy_long_ge32_u8_l2` (`+1.6%..+2.3% Ir` on calibration slices) and replacing remaining `build_opt → build_slow` calls in `highthread`, `tokens_6a`, and `tokens_only` is the clearest remaining gain for both `stream` and `fresh`.
6. **Stale module doc comment:** `src/lib.rs:16` and `src/lib.rs:272` still mention `direct_c0` in comments even though the live const generic is `false`.
7. **Formal Lean 4.35.0-rc2 check:** `lean/Wave5Composition.lean` on `research/w5-adversarial-review` has zero `sorry`/`admit`/`native_decide`/custom `axiom` and `39,884` passing Rust twin checks, but `lean`/`lake` was not installed on this VM; compile and run `#print axioms` on a Lean host.
8. **W3 original `source.tar.gz` / `binary.tar.gz` (resolved in CP3b):** Absent at Phase 0, then added externally to `origin/bench-data` @ `9a76bfdeeed84de68fa05a8dd64de30a084acd74` (`2026-12-26T21:22:25Z`). Fetched via `w5_corpus.py fetch-w3`, verified bit-for-bit against `W3_OPTIONAL`, `zcat` SHA-256 verified across `t = 1, 2, 4`, and measured in §3C (`data/cp3_w3_qual_cachegrind.json`).
9. **Bare-metal i9-10900K qualification:** All Wave 5 verdicts remain provisional until re-measured on bare-metal i9-10900K without touching the currently frozen W3 qualification run or PR `#24`.

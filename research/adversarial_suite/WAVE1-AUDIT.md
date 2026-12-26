# Wave 1 Cross-Peer Audit (`research/adversarial_suite/WAVE1-AUDIT.md`)

Independent read-only refutation and "Records by the book" + constructor-first audit of all five Wave 1 peers against base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`, cross-referenced with our own control diagnosis (`CONTROL-DIAGNOSIS.md`) and adversarial suite (`ADVERSARIAL-SUITE.md`).

## Git & Isolation Hygiene (All 5 Peers)

| Peer | Branch / Verified Head | Author | `src/` | AI attribution |
|---|---|---|---|---|
| `charter-proof` | `research/w1-charter-semantics` @ `7e5e949fe532cc818f4c655f1496fec560e7420a` | Louis Maddox | Untouched | None |
| `cost-model` | `research/w1-cost-model` @ `464344829532c8e30defff78e9a93930e3ab6ef3` | Louis Maddox | Untouched | None |
| `census-redecode` | `research/w1-census-redecode` @ `7a77e458fc24cb21bac213dba9e67987d84cc883` | Louis Maddox | Untouched | None |
| `token-summary` | `research/w1-token-summary` @ `d41332c3b67e5ad2f67494ae3ae2cb23a29a23e6` | Louis Maddox | Untouched | None |
| `sparse-direct` | `research/w1-sparse-direct` @ `1359ebaaa6dd0b89c6fd893c9aa99e6cd79abf77` | Louis Maddox | Untouched | None |

---

## Peer 1: `charter-proof` (`research/w1-charter-semantics`)

### Verdict: **CONFIRMED (Clean, zero `sorry`, honest scoping)**

- **Verified:**
  - `lean/Upigz/Composition.lean` (1,518 lines): zero `sorry`, zero `admit`, zero `native_decide`, zero custom axioms.
  - `research/CHARTER-AXIONS.txt` confirms every theorem uses only standard axioms (`none`, `propext`, `Quot.sound`, `Classical.choice`).
  - `research/CHARTER.md` correctly separates `proved` (Lean definitions) vs `verified` (Rust agreement), fresh-output vs streaming, safe vs `unchecked`, and records `i9-race/20261122T160855Z` as `INVALID` (`build.rs` unconditionally compiling `csrc/isal_shim.c`).
- **Caveats / Minor findings:**
  1. **Dead-slot `bot` nuance for M4 implementations:** `WindowMap.apply_comp` holds when `φ` is total/valid on `H` (`apply_comp_of_valid` / `apply_comp_of_total`). If a chunk's `φ` carries `bot` in a *dead* slot overwritten by `ψ`, `(ψ.comp φ).apply H` can succeed while `φ.apply H = none`. Wave 2 tree-scan implementations must preserve malformed/absent-history detection explicitly.
  2. **Rust-to-Lean gap confirmed live:** Our adversarial suite discovered a real `fast::decode` bug when `limit <= OUT_MARGIN (322)` (panic in safe mode, heap buffer overflow in `unchecked` mode) and silent `FHCRC` acceptance in `src/main.rs::gz_body` — underscoring `CHARTER.md`'s rule never to label Rust code `proved`.
  3. **Filename typo (cosmetic):** `research/CHARTER-AXIONS.txt` (matches brief).

---

## Peer 2: `cost-model` (`research/w1-cost-model`)

### Verdict: **MIXED — Strong framework & correct `main.rs:531` diagnosis; 3 CONCRETE REFUTATIONS from Wave 1 probes**

- **Confirmed:**
  - Correctly diagnosed `src/main.rs:531` (`want_len + 128K`) + `src/fast.rs:601` (`resize(2x)`) doubling bug explaining CI `7e092a6`'s `553.3 MiB` RSS and `0.515 GB/s` anomaly.
  - Properly separated `fresh_4k_call_only`, `fresh_4k_drop_inc`, `fresh_thp_2m`, and `streaming_reused`, and tagged every input's provenance (`MEASURED_REPO`, `ARCH_SPEC`, `EXTERNAL_ANCHOR_MIBZ2`, `INFERRED`).
  - Correctly predicted `M0` cannot break `~6.2 GB/s` on DDR4 (`5.66 B/B`), and correctly predicted `M1` loses to `M0` on `binary`.
- **Concrete refutations / errors found:**
  1. **REFUTED M2/M2b constructor price (`model.py:881-896`):** Assumed `M2_bitmap_sparse` has `p1_ratio_vs_byte = 1.25` and `repr_cyc = 0.22 + 0.85 * m = 0.43 cyc/B`, projecting **10.42 GB/s** (`1.39×` M0) and **`M2b_M5_M6` = 14.12 GB/s**. Peer `sparse-direct` (#11) built and measured M2a directly: constructor alone is **`3.477× u8_direct`** (`206.9 ms` vs `59.5 ms`), **`1.638×` slower than M0 total**, and M2b fired on **0.00%** of chunks (+13.9% overhead). `M2`'s current projections in `COST-MODEL.md` are **overoptimistic by ~2.5×** unless a radically cheaper packed-word/SIMD constructor is invented.
  2. **Over-conservative M3 token size vs under-priced M3a constructor (`model.py:922-943`):**
     - `tok_b_per_b = 3.0 * sym/B = 0.363 B/B` overestimates `token-summary`'s actual split-lane footprint (`0.2347 B/B` on `wd-64`, `0.4169` on `source`, `0.4108` on `binary`!).
     - However, `model.py:926,943` under-charges the fused `WindowMap` ring: it allocates `64 KiB` instead of `128 KiB` (or `RingLinear`'s `320 KiB`), and `repr_cyc = 0.35 + 2.2 * sym/B = 0.62 cyc/B` does **not** explicitly charge the `u16` match-copy work of maintaining the fused ring! (Fortunately, `token-summary` #12 measured that fused `RingLinear + tokens` is only `+7.7%` over `RingLinear` alone, validating M3's viability!)
  3. **Misattribution of F3 / `u16` slowness (`COST-MODEL.md:59-60`):**
     - Blames `u16`'s `PW = 4` for *"~2× the word copy instructions"* in Pass 1. Our exact Cachegrind matrix (`CONTROL-DIAGNOSIS.md`) **refutes** this: `unchecked u16_full` is only **+4.1% `Ir`** over `u8_direct` on `wd-64` (`318.4M` vs `306.0M`) and **-1.0%** on `source`.
     - Cites `src/par.rs:421-428` (`stream` Resolve) as the bounds-checked scalar loop, missing that `src/par.rs:236-238` (`decompress` Resolve, claimed *"branch-free"*) accounts for **47.2% of `par_t1` `Ir` (`682.3M`) and 66.8% of ALL `Bcm` (`9.96M`)**.
  4. **Stale placeholder ratios for `source_6` and `binary_6`:** `model.py:305,326` uses `4.5×` and `3.0×`, whereas `/home/antigravity/upigz-corpora/` has `source.tar.gz` = **3.670×** (`1423360 / 387871`, `sym/B = 0.1201` per `census-redecode`) and `binary.tar.gz` = **3.546×** (`17428480 / 4914340`, `sym/B = 0.203`). Re-run `model.py breakeven --census` with Wave 1's actual JSON!
  5. **Uncharged cold `Vec::resize(..., 0)` zeroing:** On first-touch unrecycled buffers, `par.rs` pays `232.1M Ir` in `__memset_avx2_unaligned_erms` (16.1% of cold `par_t1`).

---

## Peer 3: `census-redecode` (`research/w1-census-redecode`)

### Verdict: **CONFIRMED (Highest-quality pre-registration & structural census; 2 caveats noted)**

- **Confirmed:**
  - Pre-registration genuinely committed *first* (`b5b785b8`) before data commit (`7a77e458`).
  - Exact 3-way verification passed on 896 random checks + 389/389 corpus chunks across all 4 corpora (caught & fixed real `LIT = 1 << 31` bitmask bug in `ring.rs`).
  - Unchecked `u16_full / u8_direct` Cachegrind `Ir` (`1.0389×` on `wd-64`) independently matches our `CONTROL-DIAGNOSIS.md` (`1.0407×`).
  - `|activeDom(Φ_k)| = 14.8` on `wd-64` @ 1 MiB matches `sparse-direct` (`14.8`) to the decimal place.
  - Backward reachability finding (**0.9%–7.4%** bytes, **0.9%–4.3%** tokens on Wikidata) is a genuine Wave 1 discovery (and `REPORT.md` honestly notes Huffman parsing remains forward-sequential).
- **Caveats / Audit notes:**
  1. **Unchecked `u16_ring` Cachegrind `Ir` spike (`1.529×`, `+141.8M Ir`):** Likely a **Valgrind ERMS artifact** on `copy_within(o - WINDOW..o, 0)` (`1,960 slides × 65,536 B = 128.5 MB`, and Valgrind counts `rep movsb` as 1 `Ir` per byte!). Confirm with `cg_annotate` / `objdump` before treating `+141.8M Ir` as real CPU instructions — and note `token-summary`'s `RingLinear` already avoids sliding every 32K symbols.
  2. **Uncharged end-to-end F1 costs (correctly scoped as F2 only):** `u16_ring_plus_u8` times Pass-1 + Pass-2 on pre-resolved `W_{k-1}` outside the timer — it does **not** charge the block finder, serial 32 KiB window handoff, CRC-32 + combine, or fresh-output page faults.
  3. **Tiny `source` sample & corpus mismatch:** `source.tar.gz` yields only **1 speculative chunk** (`0.44 MB` out at 256 KiB) with `sym/B = 0.1201`, vs the older session-1 journal's 64 MiB source corpus (`sym/B = 0.237`). Do not plug `0.1201` into `cost-model` expecting it to match session-1's `source` timings!
  4. **VM steal spikes noted honestly:** Kept noisy raw CSVs for `unchecked` `wd-64`/`binary`/`source` unmodified (good "by the book" discipline).

---

## Peer 4: `sparse-direct` (`research/w1-sparse-direct`)

### Verdict: **CONFIRMED — Clean falsification of M2a/M2b/M2c and parallel M4 scans**

- **Confirmed:**
  - Pre-registered bars enforced honestly: **STOP** M2a (`3.477× u8_direct` constructor, `1.638×` M0 total), **STOP** M2b (0% switches, `+13.9%` overhead), **STOP** M2c (mean run `2.995 < 4.0`, worse B/B, `+6.2M` indirect branches), **STOP** M4 `sparse_extract` and 4T parallel scans (`0.45–0.83×` vs `serial_dense`).
  - Independently confirmed our exact `9.96M` branch mispredict bomb in `resolve_m0` (`par.rs:236-238`).
  - Exactness verified on 41 edge cases + 294 fuzz blocks + 215 corpus chunks before timing.
- **Caveats / Audit notes:**
  1. **Terminology collision in `REPORT.md` table header:** Column `"tail active dom %"` reports **`19.77%`** (fraction of **output** `Φ_k` slots that are markers, ~6,478 / 32,768), NOT `|activeDom(Φ_k)|` (fraction of **input** window bytes referenced, which is `14.8 / 32,768 = 0.045%`, correctly listed in the adjacent `"tail distinct refs"` column!). Wave 2 readers must not confuse these.
  2. **Safe-only build:** Did not measure `unchecked` `m2a`. However, a `3.48×` constructor penalty (`~1.79B Ir`, `+696M D refs`) is structural and far exceeds safe bounds-check tax (~15–50% `Ir`).
  3. **`source` corpus too small for dead-marker test:** Total `source.tar.gz` is `1.42 MiB` (< `1.6 MiB` median death), so `0/7` blocks dying on `source` does not contradict session-1's 64 MiB source census.
  4. **M4 benchmark used block-level maps (`mean_active = 66.11%`, `mean_distinct = 1,022.6`), not chunk-level maps (`19.77%`, `14.8` refs):** On real 1 MiB chunks (`n = 9`), `serial_dense` is only `0.37 ms` (0.25% of decode), making parallel prefix scans even less relevant at 1 MiB chunking.

---

## Peer 5: `token-summary` (`research/w1-token-summary`)

### Verdict: **ADVANCE WITH 3 MANDATORY WAVE 2 AUDIT FIXES — Strongest Wave 1 algorithmic result**

- **Confirmed:**
  - `m3a_lin_fast` (100% safe Rust!) clears every pre-registered gate on all 3 corpora:
    - `wd-64` 1024 KiB: `94.2 ms` (`0.629 GB/s`) = **`0.7217 [0.6969, 0.7475]` vs M0**, **`0.7803 [0.7584, 0.8028]` vs fair M1 (`RingLinear`)**, with **`0.2347 B/B`** tokens (`lits 0.0841 + cmds 0.1506`)!
    - `source` 64 KiB: **`0.6821` vs M0**, **`0.7457` vs fair M1**.
    - `binary` 256 KiB: **`0.9453` vs M0**, **`0.7481` vs fair M1**.
  - Honest "Records by the book": preserved v1 cold-buffer CSVs (`bench_wd64.csv`) alongside warm (`bench_warm_*`) and v2 (`bench_v2_*`) runs; upgraded **both** M3 (`replay_u8_fast`) and M1 (`RingLinear`) in v2 for an apples-to-apples comparison.
  - Stage timings are self-consistent (`s_m3a_lin_ctor` 68.8 ms + `s_m3_replay_fast` 22.2 ms = 91.0 ms vs 94.2 ms total; 3.2 ms residual).
  - Stripe-fused CRC-32 hides 55–79% of standalone CRC cost (`+1.3–2.9 ms` vs `+6.4 ms`).
- **3 Critical Audit Findings for Wave 2 (do NOT skip!):**
  1. **`RingLinear` SPILLS the i9-10900K's 256 KiB L2 cache!** In `src/tokens.rs:1541,1553`:
     ```rust
     const LIN_REWIND_AT: usize = WINDOW + (1 << 17); // 160K u16 = 320 KiB!
     buf: vec![0u16; LIN_REWIND_AT + LIN_OUT_MARGIN], // 320.6 KiB!
     ```
     This fits on the cloud VM's **2 MiB L2**, but **exceeds the target i9-10900K's 256 KiB L2 per core by +64.6 KiB (+25%)** (before counting Huffman tables & stack)! Wave 2 must shrink `LIN_REWIND_AT` to `WINDOW + (1 << 16)` (`192.6 KiB`) or `WINDOW + 48K` (`160 KiB`) and re-verify rewind overhead.
  2. **Unoptimized `m0_u16_full` baseline in `token-summary`:** `m0_u16_full` (`130.5 ms`) still includes `par.rs`'s accidental hard-branch `if v < 256` resolve (`~76.5 ms`, `9.96M Bcm`). With a fixed branchless/hoisted Pass-2 resolve, M0's 1T compute on `wd-64` could drop toward `~85–95 ms`, **roughly tying `m3a_lin_fast` (`94.2 ms`) in 1T compute**! `m3a_lin_fast`'s decisive advantage is therefore **DRAM traffic (`0.235 B/B` tokens ≈ `1.62–2.12 B/B` DRAM vs M0's `~5.0–5.7 B/B`)**, which matters most at `t = 4..20` on the i9 — AND it already beats fair `RingLinear` M1 by **22–25%** in 1T compute!
  3. **Omitted fresh-output RFO in `est. DRAM 1.6229 B/B` & `unchecked` untested:** `comp (0.1535) + 2*tok (0.4694) + out (1.0) = 1.6229 B/B` assumes streaming zero-RFO output write; under Linux 4 KiB fresh-output pages, add `+0.5 B/B` (`~2.12 B/B` central, still well under M0's `5.66 B/B`). Also verify `replay_u8_fast`'s `lits_safe` / `out_safe` bounds guards against our adversarial suite (especially if reused without a 32 KiB `WINDOW` prefix where `out.len() <= LIN_OUT_MARGIN`).

---

## Cross-Peer Synthesis for Wave 2

1. **Close now:** `M2a` (current constructor), `M2b` (dead-marker switch), `M2c` (span log), `M3a-Ring64k` (mod ring), `M4` parallel prefix scans (at 1 MiB chunking), and `cost-model`'s `M2` projections until a cheaper constructor exists.
2. **Advance to Wave 2:** **`M3a-lin` + stripe-fused CRC-32** (shrunk to `<= 192 KiB` L2-resident `RingLinear` for i9!), tested head-to-head in an end-to-end streaming parallel prototype against **BOTH** fixed M0 (branchless/hoisted Pass-2 resolve, no `main.rs:531` doubling bug) AND `RingLinear` M1 (`F1`).
3. **Fix before any release/comparison (F4 + safety):** Guard `fast::decode` against `limit <= OUT_MARGIN (322)` (confirmed heap overflow in `unchecked`!), verify `FHCRC` in `gz_body`, fix `main.rs:531` `1 << 17` vs `1 << 20` margin mismatch, handle chunks `< 32 KiB`, multi-member streams (incl. 2-byte leading `"[\n"`), and planted finder false-positive merge fallback.
4. **Update `cost-model` inputs:** Plug Wave 1's real `source.tar.gz` / `binary.tar.gz` ratios and `token-summary`'s `0.235 / 0.417 / 0.411 B/B` token sizes + `sparse-direct`'s refuted M2a price into `model.py breakeven`.

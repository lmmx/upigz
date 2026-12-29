# Frozen Pre-Validation Forecast & STOP Rules — SF-TOK Parallel Replay (`CP2-Freeze`)

Written strictly **before** building, auditing, or reading any `disjoint-v3` validation corpus. **Zero edits to `research/w6_candidate/src/` are permitted after this checkpoint.**

Preserves `origin/research/w6-sftok-extinct@bbe924e` (`STOP` / `CONDITIONAL` verdicts & `sftok_extinct/*` receipts), `origin/research/w6-sftok-graft@32339d6` (`CONDITIONAL` verdict & `sftok_graft/*` receipts), prior journals, and all protected W6/root files completely untouched.

---

## 1. Frozen Scope & Arm Roles

- **Baselines:**
  - `w6_stream_ht` (`origin/research/w6-discovery@08209bd`, preserving `R192K`, worker cap, `notify_all == 1`, SWAR stored finder `dyn_budget_bytes = 0`, `DirectC0`) evaluated under matched pool (`--matched-pool` vs `none-matched`).
  - `w5_highthread` (`cc8d2643`, external reference evaluated vs `none`).
- **Primary Candidate Arm:** `w6_stream_ht_probe384k_ehalf_late` (`ProbeBridgeToRf(384K)` + `EvenHalf` wave-0 `BridgePhi` lead + `HandoffPriority` + standalone `L2-lit` `LATE_MODE == 3`).
- **Conservative Control Arm:** `w6_stream_ht_probe384k_sel_late` (`ProbeBridgeToRf(384K)` + `SelectiveDirect` + `HandoffPriority` + standalone `L2-lit` `LATE_MODE == 3`). Note: `SelectiveDirect` disables interior RF when `threads > 10`, collapsing to `LastOnly` at `t = 16`.
- **Ablations (NOT Primary):**
  - `w6_stream_ht_probe384k_ehalf` (`EvenHalf` + `HandoffPriority`, `LATE_MODE == 0`): isolates `L2-lit` contribution on late-extinction and barely-compressible streams.
  - `w6_stream_ht_probe384k_if1_late` (dynamic `InFlightCap1`, `idx >= 2`, `HandoffPriority` + `L2-lit`): tests dynamic in-flight capping against fixed alternating `EvenHalf`.
  - `w6_stream_ht_probe384k_sel` (exact `bbe924e` primary without `HandoffPriority` or `L2-lit`): re-measured under matched pool to confirm non-causal origin of `dv2-stored-8`'s prior `±2 MiB` memset swing.
- **Excluded Negative Results (Preserved in Phase 1/2 Receipts):** `M1` (`probe384k_bt`), `M2` (`probe384k_bt_budget`), `M3` (`probe384k_fwdphi`), `L1` (`probe384k_bt_late`), `probe384k_s1late` (512K periodic), `probe384k_twothirds`, `probe384k_half` (superseded by `ehalf`).
- **Out of Scope / Separate:** `Palette-Direct` remains conditional; `pay_once_fresh` (`3eeefa0`) remains a separate `fresh`-boundary architecture; no W6 stack promotion, no production merge, no physical i9-10900K dispatch, no `ready/*` tags.

---

## 2. Matched Pool Accounting & Pre-Freeze Review Caveats

- **Matched Pool (`--matched-pool` vs `none-matched`):** Pre-allocates `cap = (threads.max(1) + 2).max(2)` `TokenSlot`s, `2 MiB` `tail_buf`s in slots & `free_tail_pool`, and `2 * chunk_bytes` `out_buf` capacities (`len = 0`). `RfSlabs.{lits,cmds}` and `RfExtTracker.bitset` allocate lazily (`Vec::new()`).
  - Verified in [matched_pool_verification.json](matched_pool_verification.json): `dev_stored_6m` `__memset_avx2_unaligned_erms` spread dropped from `±2,097,312` Ir to **`71` Ir (`t = 4`) / `96` Ir (`t = 10`)**, bit-exact between `LL20M` and `LL256K`, while still charging real `32 KiB` handoff buffer memsets.
- **Pre-Freeze Review Notes ([PEER_REVIEW_PREFREEZE.md](PEER_REVIEW_PREFREEZE.md), `APPROVE WITH NOTES`):**
  - `MAJOR #1`: Test an unseen barely-compressible literal-rich dynamic stream (`dv3-barely-comp-12.gz`) to measure `L2-lit` false-trigger overhead (`bt_calls > 0 && late_ext == 0`), and include **`t = 16`** in the frozen evaluation.
  - `MAJOR #2`: On small/stored corpora (`dv3-stored-8.gz`), `none-matched` dominates net wall time (`~3:1`), compressing SNR; report `Ir/B` and `DLmw` alongside wall time and note warm-pool/repeat caveats for physical i9-10900K validation.
  - `MINOR #3–#6` / `NOTE #7–#8`: Non-blocking post-freeze hygiene items preserved without touching frozen `src/`.

---

## 3. Pre-Validation Predictions (Brand-New `disjoint-v3`, `cb = 1048576`)

1. **Dynamic text / code / structured logs (non-extinct, `>= 2` chunks):**
   - `ehalf_late`: **`-3.0%` to `-12%` `Ir/B`** and **`-3%` to `-11%` `DLmw_256K`** vs `w6_stream_ht` at both **`t = 4` and `t = 10`**, beating `w5_highthread` on `Ir/B`; `notify_all == 1`, `direct_c0 == 1`.
   - `sel_late`: **`-2.5%` to `-7%` `Ir/B`** at `t = 4`, shrinking on multi-wave `t = 10` and collapsing to `LastOnly` at `t = 16`.
   - `if1_late`: intermediate between `sel_late` and `ehalf_late` at `t = 4`, shrinking at `t = 10`.
2. **Binary / compressed archives / mixed stored+dynamic / late-extinction / barely-compressible dynamic (`t = 4`):**
   - Binary/high-entropy/mixed: `ehalf_late` and `sel_late` extinguish within `<= 7` `R192K` rewinds (`~445.8 KiB`), holding `Ir/B` within **`-1.0%` to `+1.5%`** (`DLmw_256K <= +5.0%`).
   - Late-extinction (`dv3-late-extinct-12`): `ehalf_late` strictly improves `Ir/B` and `rf_waits` over `ehalf` (`late_ext >= 1`), staying within **`<= +1.5%` `Ir/B`**.
   - Barely-compressible dynamic (`dv3-barely-comp-12`): tests `L2-lit` false-trigger guard (`Ir/B <= +1.5%`, `DLmw_256K <= +5.0%` vs `w6_stream_ht`).
3. **Stored-only & multi-member (`t = 4` and `t = 10`):**
   - Within **`±0.5%` `Ir/B`** (`rf_chunks == 0` on stored-only) and **`±3%` `DLmw_256K`** under `--matched-pool`.
4. **`fresh` noninterference (`t = 4`, `LL20M`):**
   - Within **`±0.2%` `Ir/B`** vs `w6_stream_ht`.
5. **Indicative 4-vCPU Xeon 8581C cloud-VM wall time (`1w + 9r`, `load1 < 0.6`):**
   - Wave-0 `BridgePhi` lead + `HandoffPriority` keeps `ehalf_late` `t = 4` dynamic median net wall and `dv3-big-dyn-multiwave` net wall `<= +5.0%` vs `w6_stream_ht`. Physical i9-10900K validation remains mandatory before any production adoption.

---

## 4. Frozen Quantitative SURVIVE / CONDITIONAL / STOP Rules (Zero Refit)

Evaluate strictly against `w6_stream_ht` (`--matched-pool`) on all **CLEAN** `disjoint-v3` corpora (`cb = 1048576`) after exact SHA-256, truncation-tolerant tar-member SHA-256 (`0.000%`), and ~4 KiB Gear CDC (`< 0.50%`) overlap audits against all **45** prior corpora (`cal` 5 + `dev` 10 + `v2` 13 + `val1` 4 + `disjoint1` 1 + `disjoint2` 12) and pairwise within `disjoint-v3`.

- **Hard Exactness Gate (Mandatory):**
  - `100%` SHA-256 parity vs `gzip -dc` across all CLEAN `disjoint-v3` corpora × `t ∈ {1, 2, 4, 10, 16}` × `{stream, fresh}` × `{w6_stream_ht, w6_stream_ht_probe384k_ehalf_late, w6_stream_ht_probe384k_sel_late, w6_stream_ht_probe384k_ehalf, w6_stream_ht_probe384k_if1_late, w6_stream_ht_probe384k_sel}` (`0` failures, `0` hangs, `notify_all == num_members`, `direct_c0 == num_members`).
- **Rule 1 (Dynamic-class win, `--matched-pool`):**
  - `t = 4`: Median `Ir/B` delta `<= -3.0%` on non-extinct dynamic CLEAN `disjoint-v3` corpora AND wins `>= 80%` on both `Ir/B` (`LL20M`) and `DLmw` (`LL256K`) vs `w6_stream_ht`, AND beats `w5_highthread` on `Ir/B` (`LL20M`) on all non-extinct dynamic corpora.
  - `t = 10`: Median `Ir/B` delta `<= -3.0%` vs `w6_stream_ht` on multi-chunk (`>= 4` chunks) non-extinct dynamic CLEAN corpora.
- **Rule 2 (Binary, high-entropy, mixed stored/dynamic, late-extinction, and barely-compressible dynamic guards, `--matched-pool`, `t = 4`):**
  - On EVERY such CLEAN corpus: `Ir/B` regression `<= +1.5%` AND `DLmw_256K` regression `<= +5.0%` vs `w6_stream_ht`.
  - On late-extinction corpus (`dv3-late-extinct-12`): `ehalf_late` strictly improves `Ir/B` and `rf_waits` over `ehalf` with `late_ext >= 1`.
- **Rule 3 (Stored-only & multi-member non-dynamic safety, `--matched-pool`, `t = 4` and `t = 10`):**
  - `Ir/B` regression `<= +1.5%` AND `DLmw_256K` regression `<= +5.0%` vs `w6_stream_ht` (`rf_chunks == 0` on stored-only).
- **Rule 4 (`fresh` noninterference, `t = 4`, `LL20M`):**
  - All tested `fresh` checks within `±0.2%` `Ir/B` vs `w6_stream_ht`.
- **Rule 5 (Indicative 4-vCPU Xeon 8581C cloud-VM wall-time & multi-wave guard, `load1 < 0.6`, `1w + 9r`, `--matched-pool`):**
  - On `t = 4` non-extinct dynamic CLEAN corpora: median net wall delta `<= +5.0%` vs `w6_stream_ht`, AND on `dv3-big-dyn-multiwave` at `t = 4`, net wall `<= +5.0%` vs `w6_stream_ht`. Also report `t = 10` and `t = 16` CG/stats (and `t = 10` indicative wall time).

### Verdict Mapping
- **SURVIVE:** Passes Hard Gate + Rules 1–5.
- **CONDITIONAL:** Passes Hard Gate + Rules 2–4, failing Rule 1 or Rule 5.
- **STOP:** Fails Hard Gate, OR any binary/mixed/late-extinction/barely-compressible `Ir/B > +3.5%`, OR any stored/multi-member `Ir/B > +3.0%`, OR `t = 4` dynamic median `Ir/B > -1.0%`.

---

## 5. Frozen Binary Identity & Pre-Freeze Verification

- **Source Commit:** `dac2005c4143dc1af27e2473d61a00f87602e6d5` (`research/w6-sftok-parplay`)
- **Binary:** `research/w6_candidate/target/release/upigz_w6_candidate`
- **SHA-256:** `8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e`
- **Verification Gates:**
  - `cargo test --lib`: **`15/15` PASS**
  - `W3_ADV_SUMMARY`: **`total=545 pass=545 fail=0 panic=0 known_gap=0`**
  - `W6_ADV_SUMMARY`: **`checks=1975 failures=0 status=PASS`**
  - `SPECTEST_SUMMARY`: **`streams=200 checks=7600 failures=0`**
  - `unsafe` audit: `#![forbid(unsafe_code)]`, **`0` `unsafe` blocks/fns** in `research/w6_candidate/src/`
  - `cal + dev` parity: `840/840` (Phase 1) + `600/600` (Phase 2) + `240/240` (Phase 3) = **`1,680/1,680` PASS**
  - `fresh` NI (`cg_wd-16` / `cg_binary-8`, `t = 4`, `LL20M`): **`-0.0001%` to `-0.0000%`**
  - Pre-Freeze Review: [PEER_REVIEW_PREFREEZE.md](PEER_REVIEW_PREFREEZE.md) — **`APPROVE WITH NOTES`** (0 blockers)

# Frozen Pre-Validation Forecast & STOP Rules — SF-TOK Extinction Recovery (`CP2-Freeze`)

Written strictly **before** building, auditing, or reading any `disjoint-v2` validation corpus. **Zero edits to `research/w6_candidate/src/` are permitted after this checkpoint.**

Preserves `origin/research/w6-sftok-graft@32339d6` (`CONDITIONAL` verdict & `sftok_graft/*` receipts) completely untouched.

---

## 1. Frozen Scope & Arm Roles

- **Baselines:**
  - `w6_stream_ht` (`origin/research/w6-discovery@08209bd`, preserving `R192K`, worker cap, `notify_all == 1`, SWAR stored finder `dyn_budget_bytes = 0`, `DirectC0`).
  - `w5_highthread` (`cc8d2643`, comparison reference).
  - `w6_stream_ht_sftok_direct` (`32339d6` graft without dynamic extinction recovery).
- **Primary Candidate Arm:** `w6_stream_ht_probe384k_sel` (`ProbeBridgeToRf(384K)` + `SelectiveDirect`).
- **Zero-Stall Control Arm:** `w6_stream_ht_probe384k_last` (`ProbeBridgeToRf(384K)` + `LastOnlyDirect`).
- **Ablations (NOT Primary):**
  - `w6_stream_ht_probe384k_all` (`ProbeBridgeToRf(384K)` + `AllSpecDirect`): instruction upper bound; **predicted to regress net wall time on multi-wave dynamic streams** due to Pass-2 `waiting_rf_window` serialization (already observed at `+24.5%` / `+19.4%` net wall on `dev_dyn_big_60m`).
  - `w6_stream_ht_s1i_all` (`ScalarCleanInline` + `AllSpecDirect`): zero-ring alternative (`0 B` `R192K`/`phi` in standalone port); predicted to regress binary `Ir/B` when scalar resets delay extinction past `BridgePhi` and regress multi-wave wall time from Pass-2 serialization, with stronger `DLmw_256K`.
- **Rejected in Phase 1/2 (Excluded):** `S2a` (`Taint64`, `0/3` & `0/8` capture on `cg_binary-8`), `S2b` (`Taint128`, `0/3` & `0/8` capture), `S3` / `S3-cut` (`ExactBitset`, `+13.56% Ir/B` on `cg_binary-8` due to full prefix materialization), post-block `S1` (superseded by `S1-inline`), `probe_256k` (`ext=2/3` on `cg_binary-8`).
- **Out of Scope / Separate:** `Palette-Direct` remains conditional; `pay_once_fresh` (`3eeefa0`) remains a separate `fresh`-boundary architecture; no production merge, no i9 dispatch, no `ready/*` tags.

---

## 2. Pre-Validation Predictions (Brand-New `disjoint-v2`, `cb = 1048576`)

1. **Dynamic text / code / scripts / structured logs (non-extinct, `>= 2` chunks, `t = 4`):**
   - `probe384k_sel`: **`-2.5%` to `-12%` `Ir/B`**, **`-3%` to `-12%` `DLmw_256K`** vs `w6_stream_ht`, and beats `w5_highthread`; `notify_all == 1`, `direct_c0 == 1`.
   - `probe384k_last`: identical when `n_chunks <= t + 2`, smaller `Ir/B` saving when `n_chunks > t + 2`.
   - `probe384k_all` (ablation): largest `Ir/B` saving (`-6%` to `-23%`), **but** expected multi-wave wall regression from Pass-2 serialization.
2. **Binary / ELF / fonts / high-entropy / mixed stored+dynamic (fast-dying dynamic extinction, `t = 4`):**
   - `probe384k_sel` & `probe384k_last`: extinguish within `<= 7` `R192K` rewinds (`~445.8 KiB`) with **`0 B` materialization**, holding `Ir/B` within **`-1.0%` to `+1.5%`** (or winning on mixed stored/dynamic where later dynamic chunks survive) and strictly improving worst-case binary/mixed `Ir/B` over `w6_stream_ht_sftok_direct` (`32339d6`).
3. **Stored-only / multi-member (`t = 4`):**
   - Within **`±0.5%` `Ir/B`** and **`±2%` `DLmw_256K`** (`notify_all == num_members`, `direct_c0 == num_members`).
4. **`fresh` noninterference (`t = 4`, `LL20M`):**
   - Within **`±0.2%` `Ir/B`** vs `w6_stream_ht` across all tested arms.
5. **Pre-Freeze Risk Flag (Reviewer #1):**
   - On `dev_dyn_big_60m` (10 chunks, `t=4`), `probe384k_sel` triggered only `1` interior `waiting_rf_window` stall (`rf=2`, `-8.2%` net wall). On larger multi-wave `disjoint-v2` files (e.g. `dv2-big-dyn-multiwave`, `~22–26` chunks at `cb=1M`), `sel` (`idx % threads == 0`) will trigger **multiple interior `waiting_rf_window` stalls** at `t=4`. Rule 5 explicitly tests whether `probe384k_sel` stays `<= +5.0%` net wall vs `w6_stream_ht` under multi-wave load; `probe384k_last` is scored side by side without refitting.

---

## 3. Frozen Quantitative SURVIVE / CONDITIONAL / STOP Rules (Zero Refit)

Evaluate strictly against `w6_stream_ht` on all **CLEAN** `disjoint-v2` corpora (`t = 4`, `cb = 1048576`) after exact SHA-256, truncation-tolerant tar-member SHA-256 (`0.000%`), and ~4 KiB Gear CDC (`< 0.50%`) overlap audits against all 31 prior corpora (`cal` + `dev` + `v2` + `val1` + `disjoint1`) and pairwise within `disjoint-v2`.

- **Hard Exactness Gate (Mandatory):**
  - `100%` SHA-256 parity vs `gzip -dc` across all CLEAN `disjoint-v2` corpora × `t ∈ {1, 2, 4, 10}` × `{stream, fresh}` × `{w6_stream_ht, w6_stream_ht_sftok_direct, w6_stream_ht_probe384k_sel, w6_stream_ht_probe384k_last, w6_stream_ht_probe384k_all, w6_stream_ht_s1i_all}` (`0` failures, `0` hangs, `notify_all == 1` and `direct_c0 == 1` on single-member runs).
- **Rule 1 (Dynamic-class win):**
  - Median `Ir/B` delta `<= -3.0%` on non-extinct dynamic `disjoint-v2` corpora AND wins `>= 80%` of those corpora on both `Ir/B` and `DLmw_256K` (and beats `w5_highthread` on `Ir/B`).
- **Rule 2 (Extinction / binary / mixed recovery — tightened vs `32339d6`):**
  - On EVERY binary, high-entropy, and mixed stored/dynamic `disjoint-v2` corpus (`t = 4`, `cb = 1M`), `Ir/B` regression `<= +1.5%` AND `DLmw_256K` regression `<= +5.0%`, strictly improving worst-case binary/mixed `Ir/B` over `w6_stream_ht_sftok_direct` (`32339d6`).
- **Rule 3 (Non-dynamic safety):**
  - On stored-only and multi-member `disjoint-v2` corpora (`t = 4`, `cb = 1M`), `Ir/B` regression `<= +1.5%` AND `DLmw_256K` regression `<= +5.0%`.
- **Rule 4 (`fresh` noninterference):**
  - All tested `fresh` checks within `±0.2%` `Ir/B` vs `w6_stream_ht`.
- **Rule 5 (Indicative 4-vCPU cloud-VM wall-time & multi-wave guard, `load1 < 0.6`, `1w + 9r`):**
  - No systematic `> +5.0%` median net wall-time regression across dynamic `disjoint-v2` corpora, AND on `dv2-big-dyn-multiwave` at `t = 4`, `probe384k_sel` net wall stays `<= +5.0%` vs `w6_stream_ht`. (Physical i9 validation still required before any production adoption.)

### Verdict Mapping
- **SURVIVE:** Passes Hard Gate + Rules 1–5.
- **CONDITIONAL:** Passes Hard Gate + Rules 2–4, failing Rule 1 (conservative selection fraction) or Rule 5 (interior `waiting_rf_window` stalls on multi-wave).
- **STOP:** Fails Hard Gate, OR any binary/mixed corpus `Ir/B > +3.5%`, OR any stored/multi-member corpus `Ir/B > +3.0%`, OR dynamic median `Ir/B > -1.0%`.

---

## 4. Frozen Binary Identity & Pre-Freeze Verification

- **Binary:** `research/w6_candidate/target/release/upigz_w6_candidate`
- **SHA-256:** `54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f`
- **Post-B1 Safety Checks:**
  - `cargo test --lib`: **`10 passed; 0 failed`** (includes B1 regression test `truncated_unpadded_sub_dist_returns_err_no_panic`, `continue_split_boundaries_probe_and_s1_inline`, and 10-mode fuzz test).
  - `W3_ADV_SUMMARY`: **`total=545 pass=545 fail=0 panic=0 known_gap=0`**
  - `W6_ADV_SUMMARY`: **`checks=1975 failures=0 status=PASS`**
  - `SPECTEST_SUMMARY`: **`streams=200 checks=7600 failures=0`**
  - `unsafe` audit: `#![forbid(unsafe_code)]`, `0` `unsafe` blocks/fns in `research/w6_candidate/src/`.
- **Post-B1 `fresh` Noninterference (`cg_wd-16`, `t=4`, `LL20M`, `none`-subtracted):**
  - `w6_stream_ht`: `199,840,995` Ir (`none = 823,204`)
  - `w6_stream_ht_probe384k_sel`: `199,840,872` (`-0.0001%`)
  - `w6_stream_ht_probe384k_last`: `199,840,923` (`-0.0000%`)
  - `w6_stream_ht_probe384k_all`: `199,840,894` (`-0.0001%`)
  - `w6_stream_ht_s1i_all`: `199,840,897` (`-0.0000%`)
- **Preserved Files:** `git diff --stat 32339d6` confirms `0` changes to `sftok_graft/*`, `docs/journal/2026-12-27-w6-sftok-graft.md`, `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, and `fast_tables.rs`.
- **Pre-Freeze Review:** [PEER_REVIEW_PREFREEZE.md](PEER_REVIEW_PREFREEZE.md) — blockers B1–B5 resolved prior to this commit.

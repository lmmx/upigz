# 2026-12-29 — W6 SF-TOK Parallel Replay (`research/w6-sftok-parplay`)

Resumed from `origin/research/w6-sftok-extinct@bbe924e`, preserving its frozen `STOP` / `CONDITIONAL` verdicts, `sftok_extinct/*`, `32339d6` (`CONDITIONAL`, `sftok_graft/*`), prior journals, and all protected W6/root files untouched.

## Summary of Checkpoints

- **`CP1-Diag` (`4c7059c`):**
  - Added `--matched-pool` / `none-matched` (`W6Pools::preinit_matched`) and made `RfSlabs.{lits,cmds}` and `RfExtTracker.bitset` lazy (`Vec::new()`). `dev_stored_6m` `__memset` spread dropped from `±2,097,312` Ir to **`71` Ir (`t=4`) / `96` Ir (`t=10`)**, bit-exact across `LL20M`/`LL256K` ([matched_pool_verification.json](../../research/w6_candidate/sftok_parplay/matched_pool_verification.json)).
  - Built `dev_late_extinct.gz` and `dev_dyn_20ch.gz` and safe-Rust [`sftok_parplay.rs`](../../research/w6_candidate/src/sftok_parplay.rs) (`#![forbid(unsafe_code)]`).
  - Phase 1 ([PHASE1_DIAG_SUMMARY.md](../../research/w6_candidate/sftok_parplay/PHASE1_DIAG_SUMMARY.md)): decisively rejected Pass-1 `phi` reconstruction (`M1` `bt`: `+10%..+47% Ir/B`, `M3` `fwdphi`: `+11%..+43%`, `M2` `bt_budget`, `L1` `bt_late`: `+20%..+30%`). Identified alternating `RF`/`BridgePhi` (`half`) as the zero-extra-heap leader, though wave-0 `RF` at `idx=1` hurt wall time.
- **`CP1b-Iter2` (`8f88be3`):**
  - Implemented `HandoffPriority` (`replay_queue.push_front` gated by `seq < next_write_seq + cap`), `EvenHalf` (wave-0 `BridgePhi` lead at `idx=1`), dynamic `InFlightCap1` (leak-free `in_flight_rf` ownership), `SelPrio`, and standalone `L2-lit` (`LATE_MODE == 3`).
  - Fixed a real sub-32 KiB block-flush blind spot in `L2-lit` caught by unit testing (`late_lit_acc >= WINDOW`, `+64 KiB` cooldown). `15/15` unit tests PASS; `600/600` `cal + dev` parity PASS ([PHASE2_ITER_SUMMARY.md](../../research/w6_candidate/sftok_parplay/PHASE2_ITER_SUMMARY.md)).
  - `ehalf` flipped `dev_dyn_big_60m` wall time vs `half` from `+7.6% -> -3.6%` (`t=4`) and `+11.8% -> -0.7%` (`t=10`) at `-11.5% Ir/B`; `if1_late` flipped `dev_late_extinct t=4` from `+2.12%` (`rw=1`) to `-0.22%` (`rw=0, le=1`).
- **`CP1c-Iter3` (`dac2005`):**
  - Composed `w6_stream_ht_probe384k_ehalf_late` and `w6_stream_ht_probe384k_sel_late`. Verified `15/15` unit tests, `W3 545/545`, `W6 1975/1975`, `spectest 200` `7600/7600`, `240/240` parity, `fresh` NI `-0.0001%`.
  - `ehalf_late` cured `dev_late_extinct` (`t=4`: `+4.91% -> -0.34% Ir/B`, wall `+12.1% -> -7.1%`; `t=10`: `+4.92% -> -0.35%`, wall `+16.4% -> +0.3%`) while retaining full dynamic wins at `t=4` and `t=10` ([PHASE3_ITER_SUMMARY.md](../../research/w6_candidate/sftok_parplay/PHASE3_ITER_SUMMARY.md)).
- **`CP2-Freeze` (`cdc03ed`):**
  - Pre-Freeze Review (`adversarial_reviewer`, [PEER_REVIEW_PREFREEZE.md](../../research/w6_candidate/sftok_parplay/PEER_REVIEW_PREFREEZE.md)): **`APPROVE WITH NOTES`** (0 blockers; flagged `MAJOR #1` `L2-lit` false-trigger risk & `t=16` coverage, `MAJOR #2` stored-corpus `none-matched` wall SNR).
  - Locked [FROZEN_FORECAST_V3.md](../../research/w6_candidate/sftok_parplay/FROZEN_FORECAST_V3.md) and binary SHA-256 `8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e` strictly before creating `disjoint-v3`.
- **`CP3-Final` (Frozen `disjoint-v3` Evaluation + Audit):**
  - Built 12 unseen corpora and audited against all `45` prior corpora (`cal + dev + v2 + val1 + disjoint1 + disjoint2`) + pairwise: **`11/12` `CLEAN`** at `0.000%` tar-member, `0.000%` CDC, `0.000%` pairwise CDC; `dv3-pydist-12.tar.gz` excluded (`24.9645%` tar / `12.1805%` CDC overlap with `v2/val2-fast-l1-10.tar.gz`) ([disjoint_v3_overlap_audit.json](../../research/w6_candidate/sftok_parplay/disjoint_v3_overlap_audit.json)).
  - Exactness: `660/660` parity PASS, `162/162` invariants PASS (`notify_all == num_members`, `direct_c0 == num_members`), `fresh` NI `+0.0000%..+0.0421%`.
  - **Verbatim frozen verdicts (zero refit):** **`STOP`** for all 5 arms strictly on `dyn_t4_med > -1.0%` (`-0.037%` for `ehalf_late`, because 2 of 3 labeled dynamic corpora had `rf=0`).
  - Post-hoc forensic highlights: `dv3-big-dyn-multiwave` won **`-8.96% / -8.93% / -8.91% Ir/B`** (`t=4/10/16`, `t=4` wall `-3.8%`, `-5.80%` vs `w5`); `dv3-gradle-bin-14` won **`-7.39% / -7.59% / -7.53% Ir/B`** (`-12.2%..-12.5% DLmw`) while confirming `MAJOR #1` (`bt=48, le=0`, `+0.41 pp Ir/B`, `t=4` wall `+11.2%` vs `ehalf +1.1%`); `dv3-late-extinct-12` flipped `+2.71% / +36.3%` wall (`ehalf`) to **`-1.72% / -2.0%` wall** (`ehalf_late`, `le=1`); `dv3-stored-8` stayed flat (`+0.15% / +0.17% / +0.01%`, `rf=0`, raw `memset` `+64 Ir`), closing the `bbe924e` `±2 MiB` mystery.
  - Independent Post-Eval Audit (`frozen_auditor`, [AUDIT_REPORT.md](../../research/w6_candidate/sftok_parplay/AUDIT_REPORT.md)): **`PASS WITH NOTES`** (zero discrepancies across raw `.cg`, SHA-256, rules, preservation, `0` `unsafe`, attribution).
  - Full deliverables: [REPORT.md](../../research/w6_candidate/sftok_parplay/REPORT.md), [PLAIN_LANGUAGE_SUMMARY.md](../../research/w6_candidate/sftok_parplay/PLAIN_LANGUAGE_SUMMARY.md), [disjoint_v3_eval.json](../../research/w6_candidate/sftok_parplay/disjoint_v3_eval.json).

## Boundaries Preserved
- Zero W6 stack promotion, zero `fresh`-output competition (`pay_once_fresh` separate), `Palette-Direct` remains conditional, zero production edits, zero physical i9 dispatch, zero `ready/*` tags.

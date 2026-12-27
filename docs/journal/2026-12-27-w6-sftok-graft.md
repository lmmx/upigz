# 2026-12-27 — W6 SF-TOK Graft onto Retained `w6_stream_ht` (`research/w6-sftok-graft`)

## Goal
Graft only `SF-TOK` (`RingFreeTok`) from the CP5b verdict (`bc5352fc`) onto a clean branch of the repaired retained W6 streaming path (`origin/research/w6-discovery@08209bd`, `w6_stream_ht`), preserving `W6-M1` (`R192K`), `W6-M2` (worker cap + split-CV `notify_all == 1`), `W6-M4(b0)` (SWAR stored finder), and `W6-M5` (`DirectC0`). Price constructor and replay separately on calibration, freeze predictions and STOP rules before opening holdouts, build a truly disjoint Python 3.12 stdlib tarball, audit overlap strictly, evaluate honestly with zero holdout tuning, and stop if savings vanish or guards fail.

## Timeline & Key Commits
1. **Implementation & Local Verification** (in `research/w6_candidate/src/{tokens,pipeline,lib,main}.rs` only; zero edits to `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, `fast_tables.rs`):
   - Added `TokenStream.ringfree`, `RfSlabs`, `advance_window`, `run_start_ringfree`/`run_continue_ringfree`, `SfTokPolicy` (`LastOnly`/`Selective`/`AllSpec` × `DirectPush`/`SlotSlab4K`), `waiting_rf_window` handoff (guarding `signal_state_change` to preserve `notify_all == 1`), `price-sftok`, and `sha`.
   - Passed `cargo test --release` (`6/6`), `545/545` W3 adversarial, `1411/1411` W6 adversarial, `5200/5200` spectest, `0` `unsafe` hits (`#![forbid(unsafe_code)]`), noninterference (`stream Off` within `0.02%` of `ref-w6disc@08209bd`, `fresh` within `0.0005%`).
2. **Calibration-Only Pricing (`--cache-sim=yes --branch-sim=yes`, `LL20M` + `LL256K`)**:
   - Caught and fixed missing `--cache-sim=yes` on Valgrind 3.22.0; added event-presence assertions in both Python scripts.
   - `DirectPush` beat `SlotSlab4K` on 6/6 isolated cells (`-38.0%..-40.5%` ctor `Ir/B`, `-89.7%..-93.1%` `D1mr/D1mw`, `-49.0%..-50.6%` `DLmw_256K` on non-extinct chunks).
   - Exposed exact trade-off on `cg_binary-8 cb=1048576`: `SF-TOK` lacks dynamic `Direct-After-Death` extinction, paying `+5.22 Ir/B` more in Pass-2 replay (`+18.81%` net chunk cost). Rejected `AllSpecDirect` (`+11.41% Ir/B`, `+561.8% DLmr_20M`).
   - Selected `w6_stream_ht_sftok_direct` (`SelectiveDirect`) as primary and `w6_stream_ht_sftok_last_direct` (`LastOnlyDirect`) as zero-stall control.
3. **`CP1-Freeze` (`b3c16ce`, pushed to `origin/research/w6-sftok-graft`)**:
   - Binary SHA-256 `a9727b7c1c4332f119f2242983f706c206c3a8fd0ac8a3df8d4a0c5fcbeaea0a`, `280/280` calibration parity, `clean: no AI attribution`.
   - Zero edits to `research/w6_candidate/src/` after this commit.
4. **Disjoint Holdout Build & Overlap Audit**:
   - Built `/home/antigravity/upigz-perf-corpora-disjoint/disjoint-py312-10.tar.gz` (`514` pure `/usr/lib/python3.12/**/*.py` files, excluding `/usr/include`, `site-packages`, `dist-packages`, `__pycache__`, `test`/`tests`).
   - Verified `16/16` disjoint holdout corpora `CLEAN` (`0.000%` tar-member, `0.000%` Gear CDC); excluded `val2-pylib-10` (`59.373%` tar / `54.835%` CDC) and `w3_source` (`61.836%` tar / `30.916%` CDC).
5. **Frozen Disjoint Holdout Evaluation & Honest Verdict (`CONDITIONAL`)**:
   - `384/384` SHA-256 parity pass, `fresh` noninterference `-0.0003%..+0.0002%`, `notify_all == 1` per member.
   - Passed **R1** (`5/5` dynamic wins: `-2.58%..-9.66% Ir/B`, med `-3.87%`, `5/5 DLmw_256K`; `-20.45%` on `val2-short-bypass-1500k`), **R2** (stored `-0.06%`, multimember `+0.00%`), **R4**, and **R5** (indicative 4-vCPU cloud VM med dyn wall `-1.9%` net `direct`, `-4.6%` net `last`).
   - Failed **R3** due to lost dynamic `Direct-After-Death` extinction: `val2-mixed-stored-dyn-6` `+16.46% Ir/B` (`ext 3/4` vs `4/4`), `w3_binary` `+3.25% Ir/B` (`t=10` indicative wall `+12.4% tot / +17.8% net`), `heldout-elf-l9` `+2.61% Ir/B` (`direct`) vs `+0.53%` (`last`).
   - Verdict: **`CONDITIONAL`** — do not replace `w6_stream_ht@08209bd`; keep `Palette-Direct` conditional and `pay_once_fresh` (`3eeefa0`) separate. Future separate idea: 1-scalar conservative extinction tracker inside `RingFreeTok` without `RingLinear`.

## Artifacts
- [CALIBRATION_PRICING.md](../../research/w6_candidate/sftok_graft/CALIBRATION_PRICING.md)
- [calibration_pricing.json](../../research/w6_candidate/sftok_graft/calibration_pricing.json)
- [FROZEN_FORECAST.md](../../research/w6_candidate/sftok_graft/FROZEN_FORECAST.md)
- [disjoint_overlap_audit.json](../../research/w6_candidate/sftok_graft/disjoint_overlap_audit.json)
- [disjoint_eval_results.json](../../research/w6_candidate/sftok_graft/disjoint_eval_results.json)
- [REPORT.md](../../research/w6_candidate/sftok_graft/REPORT.md)

## Guardrails Confirmed
No production edits, no `bench/workstation-queue.txt` changes, no `ready/*` tags, no merges to `master`, no tuning on holdout.

# 2026-12-29 — SF-TOK Dynamic Extinction Recovery (`research/w6-sftok-extinct`)

**Base:** `research/w6-sftok-graft@32339d6` (preserved untouched, `CONDITIONAL` verdict unchanged).
**Checkpoints:** `CP1-Proto b47e159`, `CP1b-Iter dedfa29`, `CP2-Freeze e3b13fe` (binary SHA-256 `54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f`), `CP3-Final`.
**Full report:** [`research/w6_candidate/sftok_extinct/REPORT.md`](../../research/w6_candidate/sftok_extinct/REPORT.md) | **Audits:** [`PEER_REVIEW_PREFREEZE.md`](../../research/w6_candidate/sftok_extinct/PEER_REVIEW_PREFREEZE.md), [`AUDIT_REPORT.md`](../../research/w6_candidate/sftok_extinct/AUDIT_REPORT.md).

## Question
Can `RingFreeTok` (`SF-TOK`) recover `Direct-After-Death` dynamic extinction via a cheap scalar ancestry watermark or equivalent summary **without restoring full `RingLinear` writes**, evaluated as a portable graft against `w6_stream_ht@08209bd` (and `w5_highthread@cc8d2643`)?

## What We Built & Ruled Out
- **Rejected in Phase 1/2:**
  - `S2a` (1 KiB bucket taint) and `S2b` (512 B bucket taint): `0/3` (`cb=1M`) and `0/8` (`cb=262K`) extinction capture on `cg_binary-8` due to intra-bucket self-poisoning.
  - `S3` / `S3-cut` (4 KiB exact circular bitset): `+13.56% Ir/B` on `cg_binary-8` because full prefix materialization (`690 KiB`) costs as much as `BridgePhi`.
  - Post-block `S1`: `+1.10..+1.46 Ir/B` wasted second pass over `tok.cmds`.
  - `S1-inline` (`0 B` ring, `40 B` hot state): viable zero-ring alternative with strong `DLmw_256K` (`-13%..-35%`), but regresses `cg_binary-8` (`+15.54%` isolated / `+8.99%` e2e) when scalar resets delay extinction past `BridgePhi`.
  - `probe_256k`: exits too early (`ext=2/3` on `cg_binary-8`).
- **Best surviving mechanism — `ProbeBridgeToRf(384K)`:** Reuses `R192K` + `phi` up to the 7th rewind (`~445.8 KiB`), checks exact `window_is_concrete_early_exit` on each rewind (`0 B` materialization), and drops permanently to `DirectPush` `RingFreeTok` if still alive. Eliminated `32339d6`'s binary extinction penalty (`cg_binary-8`: `+18.81% → -0.11%`, `dev_bin_like_l6/l9`: `+7.4% → -0.37%`) while capturing `76–90%` of `RF-None`'s dynamic savings.
- **Pre-freeze review (`adversarial_reviewer`):** Found and fixed 1 real malformed-input `u32` underflow bug (`B1` `tmp_b.bc < c` in `body_tokens_ringfree_s1` and `body_tokens_ringfree`) plus 4 doc/storage bound inaccuracies (`B2`–`B5`). Added regression test; `10/10` unit, `545/545` W3 adv, `1975/1975` W6 adv, `7600/7600` spectest, `0` `unsafe`.

## Frozen `disjoint-v2` Evaluation (Zero Refit)
Built 12 new corpora and overlap-audited against all 31 prior corpora (`cal` + `dev` + `v2` + `val1` + `disjoint1`) and pairwise: **`11/12` `CLEAN`** (`0.000%` tar-member, `0.000%` Gear CDC); `dv2-llvm-elf-l9-12` excluded (`4.158%` CDC from shared static LLVM linkage). Parity: **`528/528` PASS**. `fresh` noninterference: `-0.0802%..+0.1152%`.

- **Verbatim frozen verdicts (NO refit):**
  - `w6_stream_ht_probe384k_sel` (primary): **`STOP`** — passed Hard Gate, R1 (`-4.542%` med, `5/6` Ir, `6/6` DLmw256, `6/6` vs `w5`), R2 (worst `-0.002%` vs `sftok +0.212%`), R4, R5 (dyn med `+1.44%`, multi-wave `19`-chunk `+1.44%`, `t=10 -9.7%`); tripped R3 on `dv2-stored-8 t=4` (`+5.365% Ir/B`).
  - `w6_stream_ht_probe384k_last` (control): **`CONDITIONAL`** — passed Hard Gate, R2, R3 (`+0.024%`), R4, R5; missed R1 only on `dv2-big-dyn-multiwave` vs `w5` (`+2.54%`).
- **Forensic finding on `dv2-stored-8 t=4`:** Raw `.cg` `fn=` diffs confirm **100%** of the `+5.365%` is a non-causal `±2 MiB` `__memset_avx2_unaligned_erms` pool zero-fill timing swing (`sel - w6 = +2,097,312`, `all - w6 = -2,097,120`, `rf_chunks == 0`, baseline `w6` itself shifts `+2,097,216` between `LL20M` and `LL256K`); non-`__memset` diff is `+0.0552%` (`t=4`) and `-0.0060%` (`t=10`).
- **Real algorithmic limitations:**
  1. Late dynamic extinction past `~445.8 KiB` occurs on real code (`dv2-perl-10 t=4`: `w6 ext=2`, `probe384k ext=1, rf=1`, **`+2.945% Ir/B`** vs `+1.75%` `sftok`, `+9.3%` VM net wall).
  2. `probe384k_all` (`-12.7%..-14.9% Ir/B`) serializes Pass-2 via `waiting_rf_window` (`cv_waits: 8 → 33`, `+12.6%..+21.1%` VM net wall on `vim`/`man`/`llvm-elf`). `probe384k_sel` avoids serialization but leaves most dynamic chunks un-grafted.

## Decision
Keep verbatim frozen verdicts (`STOP` / `CONDITIONAL`) intact; **do not promote** W6 or this graft, and do not silently refit Rule 3. Any future round should fix `2 MiB` pool zero-fill measurement noise, design parallel Pass-2 window handoff if targeting `AllSpecDirect`'s `-12%..-15% Ir/B`, and validate on physical i9 hardware.

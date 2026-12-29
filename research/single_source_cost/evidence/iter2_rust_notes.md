# Iteration 2: Safe Rust Shared Operation Vocabulary, Interpreters & Cross-Check

## 1. Crate Architecture (`research/single_source_cost`, `#![forbid(unsafe_code)]`)

- **`src/l2_copy.rs`**: Verbatim copy of W6's `#![forbid(unsafe_code)]` L2 two-tier match copy (`origin/research/w6-sftok-graft:research/w6_candidate/src/l2_copy.rs`).
- **`src/baseline_w6.rs`**: Verbatim W6 safe token replay (`replay_prefix_bce_crc_stripe::<true, true>`) kept untouched as ground-truth fast-path control (`replay_baseline_w6_l2_pad`).
- **`src/vocab.rs`**:
  - `ReplayCost`: exact 8-field struct matching `Upigz.SingleSourceCost.ReplayCost` field-for-field (`lit_bytes`, `match_copies`, `match_bytes`, `long_match_copies`, `overlap_match_copies`, `token_cmds`, `sentinel_cmds`, `output_bytes`).
  - `ReplayOps`: small shared tagless-final operation vocabulary (10 methods covering command ticks, exact/8-byte-padded literal copies, window/hot/tail match copies, and CRC stripes).
  - `replay_tokens_generic<O: ReplayOps, const PAD_LITS: bool>`: single-source 3-zone kernel written once.
  - Four interpreters over the shared vocabulary / specification:
    1. `FastInterp` (`replay_fast_single_source`): uninstrumented fast path (empty `#[inline(always)]` tick hooks, zero cost fields, W6 L2 two-tier copy + 8-byte padded literal copy).
    2. `RefByteInterp` (`replay_ref_bytes`): simple scalar byte-by-byte interpreter mirroring Lean's `replayTokens` / `instReplayAlgRef`.
    3. `CountingInterp<Inner: ReplayOps>` (`replay_counted_fast`, `replay_counted_ref`): tagless-final product combinator wrapping any `Inner: ReplayOps` to emit exact `ReplayCost` ticks in the same step as execution (no second hand-written distillate decoder).
    4. `CostOnlyInterp`: real `ReplayOps` interpreter running through `replay_tokens_generic` with zero literal/output byte copies and zero CRC work, alongside `replay_cost_only_abstract` (zero-output-allocation mirror of Lean's `instReplayAlgAbstract`).
- **`src/rejected.rs`**: Three rejected abstractions compiled into the exact same binary for Iteration 3's codegen, Cachegrind, and wall-clock audit:
  - **Rejected R1 (`replay_rejected_dyn`)**: `&mut dyn ReplayOps` dynamic dispatch over the same 3-zone control flow.
  - **Rejected R2 (`replay_rejected_unzoned`)**: monomorphized `<O: ReplayOps>` single-loop kernel without 3-zone BCE margin hoisting, 8-byte literal copy, or L2 hot tier.
  - **Rejected R3 (`replay_rejected_runtime_toggle`)**: runtime `Option<&mut ReplayCost>` flag inside the 3-zone hot loop.

## 2. Exact Verification Receipts (Iteration 2)

- **Safety**: `#![forbid(unsafe_code)]` enforced on both `lib.rs` and `main.rs`; `cargo clippy --all-targets -- -D warnings` passes with 0 warnings on `rustc 1.99.1`.
- **Baseline parity**: `l2_copy.rs` is byte-for-byte identical to `origin/research/w6-sftok-graft`, and `baseline_w6.rs` restores W6's exact `copy_match_with_window` attribute (resolving Review 2 W4).
- **Release unit & differential tests**: `cargo test --release` — 3/3 passed (`all_interpreters_agree_on_standard_workloads` including `CostOnlyInterp`, `edge_cases_short_empty_sentinels_and_all_l2_tiers`, `failure_paths_and_prefix_cost_agreement`).
- **2 MiB 9-arm verification (`evidence/iter2_verify.tsv`)**:
  - 5 workloads (`wikidata_like`, `source_like`, `high_match`, `mixed_stored`, `windowed_straddle`) × 9 arms = 45/45 exact matches (bytes, CRC-32, and all 8 `ReplayCost` fields equal to `static_token_distillate`).
- **Automated Rust ↔ Lean Differential Cross-Check (`evidence/iter2_lean_rust_crosscheck.lean`)**:
  - **17 concrete vectors** exported from Rust and checked directly in Lean `v4.35.0-rc2` (`lake env lean ../research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean` → exit 0, 0 errors):
    - 8 full replay vectors (`v1`–`v8`: sentinel literals, `dist=1` RLE, `dist=3` doubling overlap, window-straddling wrap-around, `len >= 32` long match, invalid-distance prefix cost, trailing-literal rejection, short-lits prefix cost),
    - 8 direct `match_copy_u8_l2` ↔ `l2MatchCopy` tier vectors covering every L2 branch, and
    - 1 `zone2Loop` vector exercising `PAD_LITS` fast8, `l2MatchCopy`, and `k > 8` break-out to Zone 3 (resolving Review 2 W2).
  - Note (Review 2 W3): On malformed streams with short `lits` inside Zone 2 (`PAD_LITS = true`), `replay_counted_fast` defers the `lp > lits_len` rejection until the end of Zone 2 (mirroring W6's fast path), whereas `replay_counted_ref`, `CostOnlyInterp`, `replay_cost_only_abstract`, and Lean fail immediately at the offending command. All valid streams agree identically across every arm.

# Iteration 1: Lean Single-Source Cost Semantics & Baseline Comparison

## 1. Comparison: Existing Lean Model vs Rust Distillate vs Safe Rust Token Replay

| Dimension | Existing Lean (`CostSemantics.lean` on `cfar-v5-cp72` / `lean-proof-distillation`) | Hand-Written Rust Distillate (`distillate/src/decoder.rs` on `cfar-v5-cp72`) | Safe Rust Token Replay (`w6_candidate/src/tokens.rs` + `l2_copy.rs` on `w6-sftok-graft`) | New Lean (`Upigz.SingleSourceCost`) |
|---|---|---|---|---|
| **Behavioral semantics** | `resolveLZ77` (separate from `lz77Cost`); `replayTokens` (no coupled cost interpreter) | Re-implemented decoder loop (~2,200 LOC) running byte-by-byte with `miniz_oxide` post-check | `#![forbid(unsafe_code)]`, sequential 3-loop BCE/L2/8B-pad-lits/stripe-CRC (`replay_prefix_bce_crc_stripe`) | Single generic `runLZ77` / `runReplay` over tagless-final `Lz77Alg` / `ReplayAlg M St` |
| **Cost coupling** | Decoupled pair `(resolveLZ77 syms acc, lz77Cost syms)`; noninterference is `rfl` | Imperative `ops.* += ...` inline in a *second* decoder copy | None (uninstrumented fast path) | Decalf `CostRes ReplayCost` monad: each primitive step transforms bytes and ticks in one transition |
| **Failure-path cost** | Unsound: `lz77Cost` counts symbols after an invalid back-reference (`decoupled_vs_decalf_failure_separation`) | Returns `Err(...)` mid-stream, discarding partial counts | Returns `Err(...)` immediately | Exact executed prefix cost preserved in `.fail cost` |
| **Token replay distillate** | Static formulas on `cmds` (`tokenStreamBytes`, `countMatchCmds`, `countSentinelCmds`), never linked to running `replayTokens` | Hand-maintained counters (`token_cmds`, `token_lit_bytes`, `sentinel_cmds`, `replay_match_copies`, `replay_long_copies`, `crc_bytes`, `output_bytes`) | Not counted | `runReplay_cost_eq_distillate_of_ok` + byte-free `ReplayAlg` instance `instReplayAlgAbstract` (`runReplay_abstract_exact`, agrees on both success & failure) |
| **3-zone fast path** | Not modeled for token replay | Not modeled (single byte-by-byte loop) | Sequential Zone 1 (`o < 32768`, `copy_match_with_window`), Zone 2 (`o <= out_safe && lp <= lits_safe`, `lits[lp..lp+8]`, `match_copy_u8_l2`), Zone 3 tail + exact final `lp == lits_len && o == out_len` | `runReplayZonedPacked_refines_replayCounted` & `runReplayZonedPackedExact_refines`: packed `List UInt32` (`unpackCmd_valid`), sequential 3-loop topology, load-bearing `readExact8` padding, unchecked `dist` in Zone 2, sequential `wrapCopyLoop`, and real exponential-doubling `l2MatchCopy` |
| **What it establishes** | Arithmetic conservation on static lists | Empirical differential check (34 rows in `lean_rust_crosscheck.tsv`) | Executable safe Rust fast path | Checked semantic refinement in Lean; **not** compiler correctness or hardware wall time |

## 2. Rejected Lean Design Approaches (Iteration 1)

1. **Rejected L1 — Decoupled pair `Option (List UInt8) × CostOps` (existing `CostSemantics.resolveLZ77WithCost`):**
   - Noninterference holds by `rfl` and provides zero proof that the counted operations correspond to executed steps.
   - Counterexample proved in `decoupled_vs_decalf_failure_separation`: on `[.literal 65, .reference 5 10, .literal 66]` from `[]`, `resolveLZ77` returns `none`, yet `lz77Distillate` reports `outputBytes = 7`, whereas `runLZ77 (M := CostRes ReplayCost)` returns `.fail ReplayCost.tickLiteral` (`outputBytes = 1`).
2. **Rejected L2 — `Option (α × C)` writer-inside-option monad:**
   - Couples ticks to execution on succeeding paths, but collapses failing paths to `none`, losing the exact prefix cost of steps executed prior to failure.
   - Replaced by `CostRes C α := ok val cost | fail cost`, where `CostRes.erase` is a proved monad morphism (`CostRes.erase_bind`), while `.fail cost` preserves exact prefix ticks.
3. **Rejected L3 — Unchecked `ZonedState.lp` in `stepSafe_refines`:**
   - Rejected by Lean's `omega`: if `st.lp > lits.length` and `k = 0`, `lits.length < st.lp + 0` is `true` while `(lits.drop st.lp).length < 0` is `false`.
   - Resolved by explicitly proving cursor invariant preservation (`stepSafe_invariants`, `zone3Loop_lp_le`).
4. **Rejected L4 — Importing `mathlib4` (as in `research/lean-proof-distillation`):**
   - Unnecessary for core LZ77 / token-replay / Decalf proofs; keeping `lean/lakefile.lean` on core Lean `v4.35.0-rc2` alone keeps builds at ~11 seconds with zero external dependencies.
5. **Rejected L5 — First draft of Section 6 (`runReplayZoned` caught by Independent Review 1, B1–B3):**
   - The first draft kept Zone-1's `dist` check and `copyMatchWithWindow` fallback inside `stepZone2`, used silently-truncating `List.take 8` (making `hpad : 8 ≤ pad.length` vacuous), used `lzCopy` directly in the overlap branch of `l2MatchCopy`, omitted 32-bit `unpackCmd`, and omitted final exactness checks (`lp == lits.length ∧ out.length == expectedOutLen`).
   - Replaced by `runReplayZonedPacked` / `runReplayZonedPackedExact`:
     - `stepZone2Hot` genuinely omits `dist == 0 || dist > o` and `copyMatchWithWindowSeq`, requiring `unpackCmd_valid` + Zone-1 exit (`maxDist ≤ st.out.length`).
     - `readExact8` explicitly fails (`none`) when `lp + 8 > buf.length` (`readExact8_requires_pad_witness`), making `8 ≤ pad.length` load-bearing.
     - `l2MatchCopy` implements genuine exponential doubling (`doubleFill` / `copyOverlapDouble`), 32B-head+tail split, 8B/16B overlapping head+tail writes, and `dist == 1` RLE.
     - `copyMatchWithWindowSeq` models Rust's sequential wrap-around loop (`wrapCopyLoop`) rather than closed-form modulo.
     - `ReplayAlg M St` now unifies all three interpreters (`Ref`, `Cost`, `Abstract`) under the exact same `runReplay` function.

## 3. Exact Verification Receipts (Iteration 1 — Post-Review Revision)

- Toolchain: `leanprover/lean4:v4.35.0-rc2` (`lean/lean-toolchain`)
- Command: `lake build Zip Upigz` in `lean/` — exit 0, 0 errors, 0 warnings, 7 jobs (`Upigz.SingleSourceCost` built in 11s).
- Exhaustive axioms audit: `research/single_source_cost/evidence/lean_axioms_iter1.txt` — all **37/37** public theorems in `Upigz.SingleSourceCost` depend solely on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`, or none). Zero `sorry`, zero `admit`, zero `native_decide`, zero `bv_decide`, zero custom axioms.

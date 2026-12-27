# Lean proof distillation results: specification, library leverage and reduction

26 December 2026. Readback of Passes A–E from [Lean proof distillation: specification, library leverage and reduction](2026-12-26-lean-proof-distillation.md), executed on the isolated branch `research/lean-proof-distillation` starting from `research/upigz-programme-synthesis@5cd0cf1772a5794a69d43cb030642de354328683`.

The independent Pass E review returned **`PASS`**: all `290/290` baseline public elaborated entries (`142` theorems, `148` def/inductive declarations) are preserved with zero missing entries, zero disallowed axioms, zero compiler warnings, zero `set_option maxHeartbeats` overrides under the global `200,000` budget, and `11/11` passing `research/semantics_check` tests. First-party `Upigz` source shrank from `4,084` to `3,530` total lines (`-554`, `-13.6%`) and `3,275` to `2,749` code lines (`-526`, `-16.1%`), including the newly extracted shared `Upigz/BitPack.lean` module.

No production code (`src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`), heavy CI, frozen W3 qualification (`research/qualification/`), `research/cost_model/`, `research/semantics_check/`, W5 candidate branches, or hardware dispatch was modified. Vendored `lean/Zip/Spec/LZ77.lean` is byte-identical.

## 1. Pins and toolchain

| Item | Ref / Pin |
| --- | --- |
| Prospective journal (`master`) | `b4202a5ff0ce67c2e6f5c066e4f7a8d144442721` |
| Frozen baseline | `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683` |
| Passes A–D implementation | `research/lean-proof-distillation` @ `409442bc749bc39cf455f0a6dff0c1cc6d4bfd5a` |
| Reviewed final research commit | `research/lean-proof-distillation` @ `0515b150318fd335c187ddcbea673982b4195679` |
| Lean toolchain | `leanprover/lean4:v4.35.0-rc2` (`commit 11acb17ec6b07a8f9e9173e6845197929540936b`, Lake `5.0.0-src+11acb17`) |
| Mathlib pin | `leanprover-community/mathlib4` @ `v4.35.0-rc2` (`rev 065356127b1dc0016f66b7283ce0ce2c4055aa55`, `8,915` prebuilt `.olean` files fetched via `lake exe cache get`) |
| Vendored `lean-zip` | `kim-em/lean-zip` @ `2f7a63f38195bc667a926881b55d10c9f8a88eeb` (`lean/Zip/Spec/LZ77.lean`, SHA-256 `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196`, unchanged) |
| Audited Wave 5 candidate (external) | `e78d546dbb69473de0b9a7f69339b8881aa0a288:research/w5_review/lean/Wave5Composition.lean` (`526` lines, SHA-256 `67998bfae7e76736fae1cf8d52113e79da4bb752f6902ed96e2a145aa4169b10`) |

Detailed pass reports pinned on the research branch:
- [PASS-A-SPEC-REVIEW.md](https://github.com/lmmx/upigz/blob/0515b150318fd335c187ddcbea673982b4195679/research/lean_distillation/PASS-A-SPEC-REVIEW.md)
- [PASS-B-LIBRARY-MAP.md](https://github.com/lmmx/upigz/blob/0515b150318fd335c187ddcbea673982b4195679/research/lean_distillation/PASS-B-LIBRARY-MAP.md)
- [PASS-E-INDEPENDENT-REVIEW.md](https://github.com/lmmx/upigz/blob/0515b150318fd335c187ddcbea673982b4195679/research/lean_distillation/PASS-E-INDEPENDENT-REVIEW.md)

Local receipts committed alongside this entry in [`2026-12-26-lean-proof-distillation-results/`](2026-12-26-lean-proof-distillation-results/): `audit.py`, `AuditEnv.lean`, `baseline_census.json`, `after_census.json`, `signature_diff.txt`, `after_axioms.txt`, and `after_timings.txt`.

## 2. Source census (first-party, vendored, and imported counted separately)

Counts are produced by [`audit.py`](2026-12-26-lean-proof-distillation-results/audit.py) and match [`baseline_census.json`](2026-12-26-lean-proof-distillation-results/baseline_census.json) and [`after_census.json`](2026-12-26-lean-proof-distillation-results/after_census.json). Code lines exclude blank lines and comment-only lines. Theorem/lemma counts are source-level declarations (`public / private`); definition-like counts include `def`, `abbrev`, `structure`, `inductive`, `class`, and `instance`.

| Scope / Module | Total lines (before → after) | Δ lines | Code lines (before → after) | Theorems pub/priv (before → after) | Def-like (before → after) | Direct Mathlib imports |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `lean/Upigz/BackwardPhi.lean` | 520 → 425 | −95 | 407 → 332 | 15/4 → 16/4 | 13 → 13 | 0 → 1 |
| `lean/Upigz/BitPack.lean` *(new shared)* | — → 60 | +60 | — → 42 | — → 8/0 | — → 0 | — → 0 |
| `lean/Upigz/Composition.lean` | 1,518 → 1,301 | −217 | 1,260 → 1,047 | 48/13 → 53/10 | 32 → 34 | 0 → 2 |
| `lean/Upigz/RingLinear.lean` | 441 → 317 | −124 | 343 → 241 | 14/5 → 14/3 | 9 → 9 | 0 → 0 |
| `lean/Upigz/Speculative.lean` | 179 → 249 | +70 | 99 → 151 | 6/0 → 15/0 | 9 → 9 | 0 → 0 |
| `lean/Upigz/StreamIntegrity.lean` | 550 → 487 | −63 | 413 → 361 | 36/1 → 38/2 | 19 → 22 | 0 → 3 |
| `lean/Upigz/TokenReplay.lean` | 876 → 691 | −185 | 753 → 575 | 17/13 → 17/17 | 20 → 21 | 0 → 0 |
| **First-party `Upigz` total (6 → 7 modules)** | **4,084 → 3,530** | **−554 (−13.6%)** | **3,275 → 2,749** | **136/36 → 161/36 (172 → 197)** | **102 → 108** | **0 → 5 distinct** |
| Vendored `lean/Zip/Spec/LZ77.lean` *(separate)* | 642 → 642 | 0 | 503 → 503 | 25/7 → 25/7 (32) | 6 → 6 | 0 → 0 |

External Mathlib dependencies (`5` distinct direct imports from pinned `mathlib4` `v4.35.0-rc2`, fetched via cache) are counted separately and never blended into first-party line counts. `Upigz/BitPack.lean` is counted inside the first-party `Upigz` total. Both baseline and distilled trees have zero occurrences of `sorry`, `admit`, `native_decide`, `bv_decide`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, or `opaque`.

## 3. Public theorem signatures and axiom inventory

The elaborated environment audit ([`AuditEnv.lean`](2026-12-26-lean-proof-distillation-results/AuditEnv.lean); outputs in [`signature_diff.txt`](2026-12-26-lean-proof-distillation-results/signature_diff.txt) and [`after_axioms.txt`](2026-12-26-lean-proof-distillation-results/after_axioms.txt)) confirms:

- **Baseline public entries:** `290` (`142` elaborated theorems, `148` `def`/`inductive` constants).
- **Distilled public entries:** `329` (`169` elaborated theorems, `160` `def`/`inductive` constants).
- **Missing baseline entries:** `0`. **Kind mismatches:** `0`. **Newly added public entries:** `39`.
- **Signature comparison across all 290 baseline entries:**
  - `96` exact string matches.
  - `193` normalized matches (`ℕ` ↔ `Nat` pretty-printing after Mathlib import).
  - `1` other string difference: `Upigz.RingLinear.pushStoredRing_tailN`, where `max` pretty-prints as `⊔`; verified definitionally equal live in Lean during Pass E.
- **Disallowed axioms (`sorryAx`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom axioms):** `0`.

| Axiom set | Baseline theorems (142) | Distilled theorems (169) |
| --- | ---: | ---: |
| `[]` (axiom-free) | 10 | 13 |
| `[propext]` | 13 | 16 |
| `[Quot.sound]` | 6 | 7 |
| `[Quot.sound, propext]` | 68 | 86 |
| `[Classical.choice, Quot.sound, propext]` | 45 | 47 |

**Axiom deltas on retained baseline theorems:**
- Four `Upigz.Composition` theorems **dropped `Classical.choice`** (`[Classical.choice, Quot.sound, propext]` → `[Quot.sound, propext]`):
  - `continuation_depends_only_on_windowMap`
  - `resolve_suffix_window`
  - `resolveLZ77_suffix_window`
  - `resolveLZ77_suffix_window_deflate`
- One theorem shifted `[]` → `[propext]`: `Upigz.StreamIntegrity.isize_wraparound_example`. Checked directly in Lean with Mathlib imported: both `rfl` and `by decide` report `[propext]` for this statement (benign standard Lean axiom).

## 4. Library leverage and representation boundaries (Pass B)

All five direct Mathlib imports are genuinely load-bearing:

| Mathlib module | Actual declarations reused | Where used | Representation boundary |
| --- | --- | --- | --- |
| `Mathlib.Algebra.Group.Action.Defs` | `Monoid (WindowMap n)`, `MulAction (WindowMap n) (Fin n → Option UInt8)` | `Composition.lean` | `WindowMap n` wraps `Fin n → WindowSym n` so instances do not pollute global function-space search; `WindowMap.apply` remains separate because it short-circuits to `none` on any `.bot`/`none` slot. |
| `Mathlib.Algebra.BigOperators.Group.List.Basic` | `List.prod`, `List.prod_cons` | `Composition.lean` (`applyFn_list_prod`), `StreamIntegrity.lean` (`crcChunkOf_list_prod`, `crc32_combine_fold`) | Chains chunk window maps and CRC chunks directly via standard monoid product rather than bespoke fold lemmas. |
| `Mathlib.Algebra.Group.Defs` | `Monoid CrcChunk`, `mul_assoc`, `one_mul` | `StreamIntegrity.lean` | `CrcChunk` wraps `(crc : BitVec 32, len : Nat)` so the semidirect-product monoid instance does not conflict with the default product monoid. |
| `Mathlib.Data.List.Induction` | `List.reverseRecOn` | `BackwardPhi.lean` | Replaces the bespoke 13-line `list_rev_ind`. |
| `Mathlib.Logic.Function.Iterate` | `f^[k]`, `Function.iterate_succ_apply`, `Function.iterate_succ_apply'`, `Function.iterate_add_apply` | `StreamIntegrity.lean` | Unifies `crcBitSteps` and `crcZero` and collapses `crcZero_add` to `Function.iterate_add_apply`. |

Additional reuse of vendored and core libraries:
- **Vendored `Zip.Spec.LZ77`:** `TokenReplay.resolveLZ77_append_literals` now delegates directly to `resolveLZ77_append_eobFree`, `resolveLZ77_eobFree_eob`, and `resolveLZ77_literals` (3-line proof instead of bespoke induction).
- **Lean 4 core (`Init`):** `Nat.or_lt_two_pow` (collapsing `BitPack.pack2_lt` to 4 lines), `List.take_append_drop`, `List.mapM_map`, `List.drop_append`, `List.drop_left'`, `List.take_left'`, and `BitVec` core lemmas.

**Imports deliberately omitted:**
- `Mathlib.Logic.Relation`: evaluated for `Composition.isTrueBoundary`, but `bfinal = false` steps carry `BlockType × List LZ77Symbol` witnesses and direct `isTrueBoundary_iff_boundaryAt` parity; adding `ReflTransGen` would add bridge overhead without shortening proofs.
- `Mathlib.Data.BitVec` and `Mathlib.Tactic.Ring`: unnecessary because Lean core `BitVec`/`Nat` lemmas and `omega` suffice.

## 5. Material mathematical rewrites and rationale (Passes C & D)

- **`Upigz.Speculative` (`179 → 249` lines, `+9` public theorems):** Added small shared lemmas (`Sym.map_comp`, `Sym.map_id`, `copied_suffix_window`, `getElem!_append_add`, `ref_invalid_iff`, `resolve_extends`, `resolve_length_ge`, `resolve_reference_none`, `resolve_reference_valid`) so downstream modules reuse one account of LZ77 history extension and copying instead of repeating inline index arithmetic.
- **`Upigz.Composition` (`1,518 → 1,301` lines, `−217`):**
  - Replaced the 91-line structural induction in `continuation_apply_depends_only_on_activeDom` (and dead helper `liftSyms_no_ref`) with a short algebraic proof via `resolve_compose_windowMap`, `WindowSym.apply_subst`, and `applyFn_depends_only_on_activeDom`.
  - Added `WindowMap.apply_eq_mapM_applyFn`, unifying `apply_comp_of_valid` and `apply_depends_only_on_activeDom`.
  - Replaced the 55-line structural induction in `dead_marker_invariant` with an algebraic proof via `resolve_suffix_window`, `resolve_map WindowSym.byte`, and `resolve_extends` (removing `Classical.choice` from `resolve_suffix_window`, `resolveLZ77_suffix_window`, `resolveLZ77_suffix_window_deflate`, and `continuation_depends_only_on_windowMap`).
  - Factored `short_history_exactness_from_markers` through `maskMap` and `resolve_compose_windowMap`.
  - Extracted well-founded induction principle `decodeUntilStop_ind` to discharge `decodeUntilStop_mono`, `decodeUntilStop_boundary_spec`, `false_positive_rejected` (deleting `false_positive_rejected_aux`), and `fallback_merge_exact`.
  - Added `windowMap_minimal_deflate` using RFC 1951 match length `len = 3` alongside the frozen `windowMap_minimal` (`len = 1`), with an explicit `isBotFree` hypothesis. The hypothesis is mathematically necessary: Pass E independently proved in Lean at `n = 2` that `phi = [byte 0, bot]` and `psi = [byte 1, bot]` are distinct yet indistinguishable under any `len ≥ 3` reference because fail-fast `mapM` collapses both to `none`.
- **`Upigz.BitPack` (`60` lines, new shared module) and `Upigz.TokenReplay` (`876 → 691` lines, `−185`):**
  - Factored duplicated `Nat.testBit` packing proofs out of `TokenReplay` and `StreamIntegrity` into `Upigz.BitPack` (`and_mask_lt`, `pack2_and_mask`, `pack2_lt`, `pack2_reconstruct`, `pack2_shiftRight`, `testBit_lt_pow2`, `testBit_mask`, `testBit_pack2`).
  - Added `flushLits_spec_full` to remove duplicate strong induction in `TokenReplay`.
  - Generalised `decodeCmds` via `decodeCmdsSym` (`replayTokens := replayTokensSym`), yielding a 3-line proof of `replayTokensSym_map` from `Speculative.resolve_map`.
- **`Upigz.RingLinear` (`441 → 317` lines, `−124`):**
  - Factored `copied_eq_of_tailN` through `List.take_append_drop` and `Speculative.copied_suffix_window`.
  - Unified `runRing_extractWindow_eq` and `runRing_byte_eq_resolveLZ77` through `runRing_suffix_tailN_eq_resolve`.
- **`Upigz.BackwardPhi` (`520 → 425` lines, `−95`):**
  - Unified `traceBack_eq_resolve` and `traceBack_short_history` via `traceBack_eq_resolve_init`.
  - Extracted prefix-truncation core `traceBack_take`, making both checkpoint jump theorems one-line corollaries.
  - Replaced `validCmds_snoc` with `validCmds_split` and replaced `list_rev_ind` with `List.reverseRecOn`.
- **`Upigz.StreamIntegrity` (`550 → 487` lines, `−63`):**
  - Unified `crcBitSteps` and `crcZero` via `Function.iterate`.
  - Packaged `(crc, len)` as `Monoid CrcChunk` with `crcChunkOf_list_prod` and `crc32_combine_fold`.
  - Added the concrete RFC 1952 check vector theorem `crc32_check_vector` (`"123456789"` → `0xCBF43926#32`), proved by `decide +kernel` (pure kernel reduction, axioms `[Quot.sound, propext]`, avoiding `native_decide` and deep `Function.iterate` recursion limits in plain `decide`).

## 6. Build timings, heartbeat ceilings, and differential checks

`lean/lakefile.lean` enforces `maxHeartbeats = 200000` globally on `package upigzSpec` and sets `autoImplicit = false`, `relaxedAutoImplicit = false` on `lean_lib Upigz`. No source file contains `set_option maxHeartbeats`.

- **Baseline clean build** (`lake --dir lean build Zip Upigz`): `21,323 ms`, `10 jobs`, `0 errors`, `0 warnings`.
- **Distilled clean first-party build** (`lake --dir lean build Zip Upigz`, Mathlib cache warm; [`after_timings.txt`](2026-12-26-lean-proof-distillation-results/after_timings.txt)): **`18,993 ms`**, `543 jobs`, `0 errors`, `0 warnings`.

| Module | Build time | Empirical per-declaration heartbeat ceiling (`-DmaxHeartbeats`) |
| --- | ---: | ---: |
| `Upigz.BitPack` | 1.0s | ≤ 5,000 |
| `Upigz.Speculative` | 1.1s | ≤ 5,000 |
| `Upigz.TokenReplay` | 2.5s | ≤ 5,000 |
| `Upigz.StreamIntegrity` | 3.7s | ≤ 5,000 |
| `Zip.Spec.LZ77` *(vendored)* | 3.9s | — |
| `Upigz.BackwardPhi` | 4.4s | ≤ 5,000 |
| `Upigz.RingLinear` | 5.3s | ≤ 5,000 |
| `Upigz.Composition` | 6.6s | ≤ 10,000 |

Every `Upigz` module compiles within at most `5%` of the global `200,000` heartbeat budget.

**Differential executable check (`research/semantics_check`):**
- Baseline: `cargo test --release` → `11 passed; 0 failed` (`0.43s`); `cargo run --release` → `ALL CHECKS PASSED`.
- Pass E: `cargo test --release --manifest-path research/semantics_check/Cargo.toml` → `11 passed; 0 failed` (`0.48s`).

## 7. Pass A specification findings and Wave 5 audit

Frozen baseline public signatures were preserved verbatim; genuine statement bugs and scope limits are recorded honestly rather than hidden:

1. **`RingLinear.rewindIfFull_length` precedence bug:** `A ∧ B ∨ C` parses as `(A ∧ B) ∨ C`, leaving the first disjunct dead and making the theorem strictly weaker than `rewindIfFull_bounds`. Preserved with an inline note alongside `rewindIfFull_bounds`.
2. **`BackwardPhi.traceBack_checkpoint_jump` unused hypotheses:** `_hcp`, `_hj_ge`, and `_hj_lt` are unused; the true statement is prefix-truncation invariance, factored out as `traceBack_take`.
3. **`Composition.windowMap_minimal` witness length:** Uses `len = 1` (outside RFC 1951's `3 ≤ len ≤ 258`). Companion `windowMap_minimal_deflate` uses `len = 3` and requires `isBotFree` (proved necessary at `n = 2`).
4. **`Composition.BlockDecoder` abstraction:** Assumes history-independent block steps `(a)1` and strict bit progress rather than proving them from `lean-zip`'s `Deflate.Spec.decode.go`; does not exclude internal `.endOfBlock`; `pipeline_soundness_by_induction` covers `fin = false` only.
5. **`StreamIntegrity` coverage:** Missing concrete RFC 1952 check vector is now closed by `crc32_check_vector`; `MemberDecoder` remains abstracted without binding to `verifyTrailer`/`resolveLZ77` and assumes prefix-invariance `hstep`; `decodeU32LE_encodeU32LE` is one-directional.
6. **`TokenReplay.decodeCmds` and `TokenCmd.valid`:** `decodeCmds` silently ignores excess trailing `lits` (matching 8-byte zero-padding); `TokenCmd.valid` permits `.litOnly 0`.
7. **`BackwardPhi.traceBack` error-channel conflation:** `.bot` conflates short-history absent slots with invalid/out-of-range lookups (no `Option` error channel).
8. **`RingLinear.pushStoredRing` standalone:** `pushStoredRing_tailN` is not wired into `runRing`.
9. **`Wave5Composition.lean` audit (`e78d546dbb69473de0b9a7f69339b8881aa0a288`, `526` lines):** Fails to compile under `v4.35.0-rc2`. Raw file fails at line 24 (`invalid 'import' command` after module docstring); relocating `import` lines above the docstring still fails with `simp made no progress` (line 121), unknown identifier `k` (lines 238–245), missing `List.getD_append_right` / `List.getD_append_left` / `List.getD_eq_getElem` / `List.getD_take` constants, and deprecated `if_pos` warning (line 331). Kept outside `lean/Upigz/`.

## 8. Pass E independent review

A separate read-only reviewer audited `5cd0cf1772a5794a69d43cb030642de354328683..409442bc749bc39cf455f0a6dff0c1cc6d4bfd5a` and returned **`VERDICT: PASS`**:
- Clean scope and forbidden-token hygiene (zero AI attribution, zero local paths, zero production/W3/W5 edits, vendored `Zip.Spec.LZ77` unchanged).
- Clean first-party rebuild (`543 jobs`, `0 errors`, `0 warnings`).
- Byte-for-byte reproduction of `after_census.json`, `after_axioms.txt`, and `after_signatures.json`, plus live Lean definitional-equality verification of `Upigz.RingLinear.pushStoredRing_tailN` (`max` vs `⊔`).
- Independent Lean proof verifying `isBotFree` is strictly necessary for `windowMap_minimal_deflate` at `n = 2`.
- Passing `11/11` `research/semantics_check` test suite.
- Two non-blocking docstring references in `StreamIntegrity.lean` (lines 14 and 295) were aligned in `0515b150318fd335c187ddcbea673982b4195679` with clean rebuild of `Upigz.StreamIntegrity` and unchanged census.

## 9. Reproducible verification

```bash
git fetch origin research/lean-proof-distillation
git checkout 0515b150318fd335c187ddcbea673982b4195679

# Fetch prebuilt Mathlib cache matching lean-toolchain (v4.35.0-rc2)
lake --dir lean exe cache get

# Clean first-party rebuild (global maxHeartbeats = 200000)
rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*
lake --dir lean build Zip Upigz

# Source census and hygiene scan
python3 research/lean_distillation/audit.py --repo-root .

# Elaborated public signature, axiom, and dependency-spine audit
UPIGZ_AUDIT_OUT=/tmp/upigz_audit UPIGZ_AUDIT_PREFIX=check \
  lake --dir lean env lean research/lean_distillation/AuditEnv.lean

# Executable differential semantics check
cargo test --release --manifest-path research/semantics_check/Cargo.toml
cargo run --release --manifest-path research/semantics_check/Cargo.toml
```

## 10. Follow-on obligations

- **Bit-level DEFLATE correspondence (Layer 1 extension):** Prove history-independent block decoding `(a)1` from `lean-zip`'s `Deflate.Spec.decode.go`, exclude internal `.endOfBlock`, and cover `bfinal = true` stream termination.
- **Single-member trailer linkage:** Connect `StreamIntegrity.MemberDecoder` to `verifyTrailer` and `resolveLZ77`, and add the converse round-trip `encodeU32LE_decodeU32LE`.
- **Wave 5 Lean verification:** Repair, compile under `v4.35.0-rc2`, and independently audit `Wave5Composition.lean` before admitting it into `lean/Upigz/`.
- **Optional versioned contract cleanup:** Resolve the frozen-signature carryovers (`rewindIfFull_length` precedence, unused hypotheses on `traceBack_checkpoint_jump`, `Option`-valued error channel for `traceBack`, and wiring `pushStoredRing` into `runRing` if stored-block fast paths enter the model).
- **Layer ordering for cost semantics:** Keep Layer 3 abstract cost semantics gated on Layer 4 empirical performance projectors rather than fitting quantitative cost models prematurely.

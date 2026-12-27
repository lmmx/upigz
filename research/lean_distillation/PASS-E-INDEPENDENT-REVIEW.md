# Pass E Independent Proof Review Report — `lmmx/upigz`

**VERDICT: PASS**

Reviewed branch `research/lean-proof-distillation` (`5cd0cf1772a5794a69d43cb030642de354328683..409442bc749bc39cf455f0a6dff0c1cc6d4bfd5a`) strictly read-only. No repository files were modified during the review (`git status --short` empty before and after), `lean/.lake/packages` was left intact, and temporary scratch files under `/tmp` were removed afterward.

## 1. Scope & Hygiene — PASS

- **Diff scope:** `26 files changed, 4251 insertions(+), 2021 deletions(-)`. Only `lean/Upigz/` (7 modules including `Upigz/BitPack.lean`), `lean/lakefile.lean`, `lean/lake-manifest.json`, and `research/lean_distillation/` were touched. Neither `lean/Zip/Spec/LZ77.lean` nor `lean/Zip/LICENSE-lean-zip` was modified.
- **Vendored file hash:** `sha256sum lean/Zip/Spec/LZ77.lean` = `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` (exact match).
- **Commit metadata:** Commit `409442bc749bc39cf455f0a6dff0c1cc6d4bfd5a` — author and committer both `Louis Maddox <louismmx@gmail.com>`, subject `lean: distill Upigz mathematical foundation (Passes A-D)`.
- **Forbidden-token scan** (`lean/Upigz/`, `lean/lakefile.lean`, `research/lean_distillation/`): Zero code occurrences of `sorry`, `admit`, `native_decide`, `bv_decide`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, `opaque`, AI attribution, or local user paths.

## 2. Independent Clean Build — PASS

- Deleted only first-party build artifacts (`lean/.lake/build/lib/lean/Upigz*`, `lean/.lake/build/lib/lean/Zip*`) and ran `lake --dir lean build Zip Upigz`.
- Exit code `0`, `Build completed successfully (543 jobs)`, zero errors, zero warnings.
- Per-target timings: `Upigz.BitPack` (`1.1s`), `Zip.Spec.LZ77` (`3.9s`), `Upigz.StreamIntegrity` (`4.0s`), `Upigz.Speculative` (`1.3s`), `Upigz.TokenReplay` (`2.6s`), `Upigz.Composition` (`6.2s`), `Upigz.BackwardPhi` (`3.6s`), `Upigz.RingLinear` (`4.4s`).
- `lean/lakefile.lean` sets global `maxHeartbeats = 200000` (with `autoImplicit = false`, `relaxedAutoImplicit = false` on `Upigz`) and no file overrides `maxHeartbeats`.

## 3. Independent Census, Axiom Audit & Signature Preservation — PASS

- **Census:** `python3 research/lean_distillation/audit.py --repo-root .` matched `research/lean_distillation/after_census.json` byte-for-byte:
  - `Upigz`: `7` modules (honestly including `lean/Upigz/BitPack.lean`, `60` total / `42` code lines, `8` public theorems), `3,530` total lines (`-554` vs baseline `4,084`), `2,749` code lines (`-526` vs baseline `3,275`), `197` theorem declarations (`161` public, `36` private), `108` def-like, `5` distinct Mathlib imports, `flags: {}`.
  - Vendored `Zip`: `1` module, `642` total lines, `503` code lines, `0` Mathlib imports, `flags: {}`.
- **Full environment axiom & signature audit:** `AuditEnv.lean` reported `AUDIT[check] theorems=169 def_ind_like=160 bad_axioms=0`; both axioms and signatures matched `after_axioms.txt` and `after_signatures.json` byte-for-byte.
- **Mechanical baseline signature preservation:**
  - Baseline: `290` public entries (`142` theorems). Distilled: `329` public entries (`169` theorems).
  - Missing baseline entries: `0`. Kind mismatches: `0`. Newly added entries: `39`.
  - Exact string matches: `96`. Normalized (`ℕ` ↔ `Nat`) matches: `193`. Other string diffs: `1` (`Upigz.RingLinear.pushStoredRing_tailN`, where `max` pretty-prints as `⊔`).
  - **Live Lean defeq check:** Verified in a temporary Lean file importing `Upigz.RingLinear` that `@Upigz.RingLinear.pushStoredRing_tailN` directly inhabits the exact baseline type written with `max` and `Nat` (exit `0`, zero errors).
- **Axiom deltas on retained theorems:**
  - 4 theorems dropped `Classical.choice` (`[Classical.choice, Quot.sound, propext]` → `[Quot.sound, propext]`): `continuation_depends_only_on_windowMap`, `resolveLZ77_suffix_window`, `resolveLZ77_suffix_window_deflate`, `resolve_suffix_window`.
  - 1 theorem changed `[]` → `[propext]`: `Upigz.StreamIntegrity.isize_wraparound_example`. Checked in Lean that with Mathlib imported, both `rfl` and `by decide` report `[propext]` for this statement (benign standard Lean axiom).

## 4. Mathematical & Library Quality Scrutiny — PASS

- **Mathlib pin & genuine usage:** `lean-toolchain` is `leanprover/lean4:v4.35.0-rc2`; `lean/lake-manifest.json` pins `mathlib` to `v4.35.0-rc2` (`065356127b1dc0016f66b7283ce0ce2c4055aa55`). All 5 direct imports are genuinely used:
  1. `Mathlib.Algebra.BigOperators.Group.List.Basic` — `List.prod` / `List.prod_cons` in `Composition.lean` (`applyFn_list_prod`) and `StreamIntegrity.lean` (`crcChunkOf_list_prod`, `crc32_combine_fold`).
  2. `Mathlib.Algebra.Group.Action.Defs` — `MulAction (WindowMap n) (Fin n → Option UInt8)` in `Composition.lean`.
  3. `Mathlib.Algebra.Group.Defs` — `Monoid CrcChunk`, `mul_assoc`, `one_mul` in `StreamIntegrity.lean`.
  4. `Mathlib.Data.List.Induction` — `List.reverseRecOn` in `BackwardPhi.lean` (`traceBack_eq_forward`).
  5. `Mathlib.Logic.Function.Iterate` — `f^[k]`, `Function.iterate_succ_apply`, `Function.iterate_succ_apply'`, `Function.iterate_add_apply` in `StreamIntegrity.lean`.
- **`Upigz.Composition`:**
  - `continuation_apply_depends_only_on_activeDom` (`[Quot.sound, propext]`): factored through `resolve_compose_windowMap`, `WindowSym.apply_subst`, and `applyFn_depends_only_on_activeDom`.
  - `dead_marker_invariant` (`[Quot.sound, propext]`): algebraic proof via `resolve_suffix_window` + `resolve_map WindowSym.byte`.
  - `short_history_exactness_from_markers` (`[Classical.choice, Quot.sound, propext]`): factored through `maskMap` + `resolve_compose_windowMap` + `short_history_exactness`.
  - `decodeUntilStop_ind`: sound well-founded induction principle eliminating duplicated termination proofs across `mono`, `boundary_spec`, `false_positive_rejected`, and `fallback_merge_exact`.
  - **`windowMap_minimal_deflate` (`isBotFree` necessity check):** Confirmed mathematically **necessary**. Independently proved in a temporary Lean check (axioms `[propext, Quot.sound]`, zero `sorryAx`) that at `n = 2`, `phi = [byte 0, bot]` and `psi = [byte 1, bot]` satisfy `phi ≠ psi`, yet for *every* `syms : List LZ77Symbol` with `0 < d ∧ 3 ≤ l ∧ l ≤ 258` and *every* `H : Fin 2 → Option UInt8`, their concrete resolutions are equal (any reference reaching slot `0` with `len ≥ 3` also copies index `1 % d = 1`, i.e., `.bot`, collapsing both sides to `none`).
- **`Upigz.StreamIntegrity`:**
  - `crc32_check_vector`: `crc32 [49..57] = 0xCBF43926#32` proved by `decide +kernel`; verified axioms `[Quot.sound, propext]`.
  - `CrcChunk` `Monoid`, `crcChunkOf_list_prod`, `crc32_combine_fold`: sound semidirect-product monoid packaging `(crc, len)` and folding over `List.prod`.
  - `isize_wraparound_example`: exact `rfl` proof (`[propext]` with Mathlib imported).
- **`Upigz.BackwardPhi`:**
  - `traceBack_take` (`[Quot.sound, propext]`): isolates prefix-truncation invariance; both `traceBack_jump_before_checkpoint` and `traceBack_checkpoint_jump` are one-line corollaries.
  - `traceBack_eq_resolve_init`: unifies `traceBack_eq_resolve` and `traceBack_short_history`.
- **`Upigz.TokenReplay`:**
  - Reuses `Upigz.BitPack` (`and_mask_lt`, `pack2_lt`, `pack2_shiftRight`, `pack2_and_mask`, `pack2_reconstruct`).
  - Reuses vendored `Zip.Spec.LZ77` (`resolveLZ77_append_eobFree`, `resolveLZ77_eobFree_eob`, `resolveLZ77_literals`) in `resolveLZ77_append_literals`.
  - `replayTokensSym_map` (`[Quot.sound, propext]`): 3-line naturality proof via `replayTokensSym_eq_resolve`, `decodeCmdsSym_map`, and `Upigz.Speculative.resolve_map`.
- **`Upigz.RingLinear`:**
  - `runRing_suffix_tailN_eq_resolve` unifies `runRing_extractWindow_eq` and `runRing_byte_eq_resolveLZ77`.
  - `rewindIfFull_length` preserves its frozen baseline signature (with inline Pass A finding #1 note), alongside clean `rewindIfFull_bounds`.
- **Contract integrity & line-count honesty:** No external contract was weakened; `Upigz.BitPack` is honestly included in the `Upigz` census.

## 5. Differential / Executable Check — PASS

`cargo test --release --manifest-path research/semantics_check/Cargo.toml`: exit code `0`, `11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.48s`.

## Non-Blocking Notes (and Follow-Up Resolution)

1. **`StreamIntegrity.lean:14` docstring** (referenced `List.prod_map_hom` instead of `List.prod_cons`) — fixed in follow-up commit immediately after Pass E.
2. **`StreamIntegrity.lean:295` docstring** (referenced `pack2_reconstruct` instead of `and_mask_lt`, `testBit_mask`, `testBit_lt_pow2`) — fixed in follow-up commit immediately after Pass E.
3. **Frozen-signature carryover items (documented inline):** `rewindIfFull_length` precedence (`(A ∧ B) ∨ C`), `traceBack_checkpoint_jump` unused hypotheses (`_hcp`, `_hj_ge`, `_hj_lt`), `pushStoredRing` standalone (not wired into `runRing`), `traceBackRev` conflating `.bot` causes, `TokenCmd.valid` permitting `.litOnly 0`, and `decodeCmds` kept alongside generic `decodeCmdsSym` (bridged by `decodeCmdsSym_ofLZ77`).

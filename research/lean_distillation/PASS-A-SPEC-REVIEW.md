# Pass A — Specification, Dependency Spine, and Baseline Audit

- **Baseline branch / SHA:** `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683`
- **Isolated research branch:** `research/lean-proof-distillation`
- **Lean toolchain:** `leanprover/lean4:v4.35.0-rc2` (`commit 11acb17ec6b07a8f9e9173e6845197929540936b`)
- **Vendored reference:** `lean/Zip/Spec/LZ77.lean` from `kim-em/lean-zip` @ `2f7a63f38195bc667a926881b55d10c9f8a88eeb`
  - SHA-256: `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` (unmodified)
- **Mathlib imports at baseline:** `0`

## 1. Baseline Build and Elaborated Audit

Clean `lake --dir lean build Zip Upigz` succeeded in `21,323 ms` (`10 jobs`, `0 errors`, `0 warnings`):
- `Upigz.Speculative`: `1.3s`
- `Upigz.StreamIntegrity`: `3.3s`
- `Upigz.BackwardPhi`: `3.4s`
- `Upigz.RingLinear`: `5.1s`
- `Zip.Spec.LZ77`: `5.3s`
- `Upigz.TokenReplay`: `6.8s`
- `Upigz.Composition`: `8.2s`

Source census (`research/lean_distillation/audit.py`, saved in `baseline_census.json`):
- First-party `Upigz`: `6` modules, `4,084` total lines, `3,275` code lines (comments/blanks stripped), `172` theorem/lemma declarations (`136` public, `36` private), `102` definition-like declarations, `0` forbidden tokens (`sorry`, `admit`, `native_decide`, `bv_decide`, `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, `opaque`).
- Vendored `Zip.Spec.LZ77`: `1` module, `642` total lines, `503` code lines, `32` theorem/lemma declarations (`25` public, `7` private), `6` definition-like declarations.

Elaborated environment audit (`research/lean_distillation/AuditEnv.lean`, saved in `baseline_signatures.json`, `baseline_axioms.txt`, `baseline_spine.json`):
- `142` elaborated public theorem constants (`136` explicit source theorems plus `6` compiler-generated `ext`/helper theorems).
- `148` elaborated public `def`/`inductive` constants.
- `0` disallowed axioms (`sorryAx`, `Lean.ofReduceBool`, `Lean.trustCompiler`, or custom `axiom`).
- Exact axiom breakdown across all `142` theorems:
  - `10` axiom-free (`[]`)
  - `13` `[propext]`
  - `6` `[Quot.sound]`
  - `68` `[Quot.sound, propext]`
  - `45` `[Classical.choice, Quot.sound, propext]`

Baseline `research/semantics_check`:
- `cargo test --release`: `11 passed; 0 failed` (`0.43s`).
- `cargo run --release`: `ALL CHECKS PASSED` (saved in `baseline_semantics_check.txt`).

## 2. Independent Specification Review Findings

These findings separate genuine semantic limitations and statement bugs from semantics-preserving proof refactors. Frozen public theorem signatures are retained during this distillation pass; improvements are added as new companion theorems or recorded as explicit follow-on obligations rather than silently rewriting the contract.

1. **`RingLinear.rewindIfFull_length` (statement precedence bug):**
   - `A ∧ B ∨ C` parses as `(A ∧ B) ∨ C`. Both branches of its proof return `Or.inr (by omega)`, making the entire first disjunct dead and rendering the theorem strictly weaker than `RingLinear.rewindIfFull_bounds`.
   - *Action:* Preserve frozen signature as a 1-line corollary of `rewindIfFull_bounds`; note the precedence bug explicitly.

2. **`BackwardPhi.traceBack_checkpoint_jump` (unused hypotheses / over-stated docstring):**
   - Hypotheses `_hcp`, `_hj_ge`, and `_hj_lt` are unused. The theorem actually proves prefix-truncation invariance whenever `pos < outEnd init.length (cmds.take (j + 1))`, not that the forward-from-checkpoint search finds `j`.
   - *Action:* Factor the exact mathematical statement as `traceBack_take` and retain both checkpoint theorems as corollaries.

3. **`Composition.windowMap_minimal` (non-DEFLATE separating witness length):**
   - The witness `[.reference 1 d]` has `len = 1`, which satisfies `nonEmptyRefs` (`len ≥ 1`) but falls outside RFC 1951's match length range `3 ≤ len ≤ 258`.
   - *Action:* Retain `windowMap_minimal` verbatim and add companion `windowMap_minimal_deflate` using `[.reference 3 d]`.

4. **`Composition.BlockDecoder` and `pipeline_soundness_by_induction` (abstracted bit layer):**
   - `BlockDecoder` assumes history-independent block steps `(a)1` and strict bit progress rather than proving them from `lean-zip`'s `Deflate.Spec.decode.go`.
   - `BlockDecoder.step` does not forbid internal `.endOfBlock` symbols inside `syms`, so `fallback_merge_resolve_exact` requires explicit `heob`.
   - `pipeline_soundness_by_induction` proves only `fin = false` (non-final chunks), not `bfinal = true` stream termination.
   - *Action:* Record as open semantic obligations (do not claim bit-level RFC 1951 proof coverage).

5. **`StreamIntegrity` (missing concrete RFC 1952 CRC-32 vector and single-member bridge):**
   - `crc32` proves linearity, combine, and fold over `BitVec 32`, but the baseline has no concrete check vector verifying polynomial and bit ordering against IEEE 802.3 / RFC 1952.
   - `MemberDecoder` abstracts single-member framing without linking `decodeOne` to `verifyTrailer` or `resolveLZ77`, and assumes prefix-invariance `hstep`.
   - `decodeU32LE_encodeU32LE` proves only the encode-then-decode round-trip (not the converse).
   - *Action:* Add kernel-checked `crc32_check_vector` (`"123456789" → 0xCBF43926#32` via `decide`, zero custom axioms); record `MemberDecoder` linkage as an open obligation.

6. **`TokenReplay.decodeCmds` and `TokenCmd.valid`:**
   - `decodeCmds` silently ignores excess trailing bytes in `lits` (matching the implementation's 8-byte zero-padding convention).
   - `TokenCmd.valid` permits `.litOnly 0`, though `flushLits` / `flushAllLits` never emit zero-length sentinel commands.
   - *Action:* Preserve definitions; document both boundaries explicitly.

7. **`BackwardPhi.traceBack` (error-channel conflation):**
   - `.bot` represents both short-history absent slots and invalid-distance / out-of-range lookups (no `Option` error channel). Accordingly, `traceBack_eq_resolve` applies only when `resolve = some out`.
   - *Action:* Preserve contract; record `Option`-valued failure correspondence as an open obligation.

8. **`RingLinear.pushStoredRing` (standalone helper):**
   - `pushStoredRing_tailN` is proved standalone and not wired into `runRing`.
   - *Action:* Retain unchanged; record integration if stored-block ring fast paths enter the model.

9. **`lean-zip` correspondence scope:**
   - Only `Zip.Spec.LZ77` (`resolveLZ77`) is vendored and connected. None of the token-level theorems certify bit-level RFC 1951 Huffman/block parsing or Rust implementation refinement.

## 3. Separate Wave 5 Lean File Check (`Wave5Composition.lean`)

Checked `research/w5_review/lean/Wave5Composition.lean` at `e78d546dbb69473de0b9a7f69339b8881aa0a288` (`526` lines, SHA-256 `67998bfae7e76736fae1cf8d52113e79da4bb752f6902ed96e2a145aa4169b10`) in a scratch directory against the built baseline `Upigz` `.olean`s:
- **Raw file:** fails immediately at line 24 (`error: invalid 'import' command, it must be used in the beginning of the file` — module docstring precedes `import` statements).
- **With `import` lines moved above the docstring (diagnostic only):** still fails with Lean `v4.35.0-rc2` errors (`simp made no progress` at line 121; unknown identifier `k` at lines 238–245; unknown constants `List.getD_append_right`, `List.getD_append_left`, `List.getD_eq_getElem`, `List.getD_take`; deprecated `if_pos` warning at line 331).
- **Disposition:** Kept completely outside `lean/Upigz/` and the verified foundation. Repairing and auditing it is a separate follow-on obligation.

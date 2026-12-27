# Pass B — Library Search and Mathematical Design

- **Pinned Mathlib version:** `leanprover-community/mathlib4` @ `v4.35.0-rc2` (`065356127b1dc0016f66b7283ce0ce2c4055aa55`)
- **Prebuilt cache:** `lake exe cache get` downloaded/decompressed `8,915` `.olean` files (no source build of Mathlib).
- **Lean toolchain:** `leanprover/lean4:v4.35.0-rc2` (unchanged).
- **Vendored domain specification:** `lean/Zip/Spec/LZ77.lean` (`kim-em/lean-zip` @ `2f7a63f38195bc667a926881b55d10c9f8a88eeb`, unchanged).
- **Global compiler options:** `maxHeartbeats = 200000` on `package upigzSpec`; `autoImplicit = false`, `relaxedAutoImplicit = false` on `lean_lib Upigz`.

All candidate declarations below were checked with `#check` against the pinned environment (`lake --dir lean env lean`).

## Verified Reuse Map

| Local Code / Obligation | Verified Library Replacement | Module | Boundary / Rationale |
| --- | --- | --- | --- |
| `WindowMap.comp` / `id` / associativity / identity | `Monoid (WindowMap n)` (`one := WindowMap.id n`, `mul := WindowMap.comp`) | `Mathlib.Algebra.Group.Action.Defs` | Retains `WindowMap.id`/`comp` and all frozen theorems; registers standard monoid instance for `List.prod` composition. |
| `WindowMap.applyFn` composition / identity | `MulAction (WindowMap n) (Fin n → Option UInt8)` (`smul := WindowMap.applyFn`) | `Mathlib.Algebra.Group.Action.Defs` | Unconditional partial-history monoid action; `WindowMap.apply` stays separate because it short-circuits to `none` on any `bot`/`none` slot. |
| Multi-chunk `WindowMap` fold | `List.prod`, `List.prod_cons`, `List.prod_nil`, `List.prod_append` | `Mathlib.Algebra.BigOperators.Group.List.Basic` | Expresses chained chunk transfer directly as a monoid product acting on partial histories (`applyFn_list_prod`). |
| `Composition.mapM_map_option` (custom 5-line lemma) | `List.mapM_map` | Lean core (`Init`) | Direct standard lemma; eliminates private helper. |
| `Composition.mapM_eq_some_iff_forall` (65 lines) | Lean core `List.mapM_cons`, `List.mapM_pure` + compact helper | Lean core (`Init`) | `List.mapM_eq_some_iff` is absent in `v4.35.0-rc2`; a concise ~12-line `option_mapM_eq_some_iff` replaces the 65-line manual case split. |
| `Composition.isTrueBoundary` / `boundaryAt_mono` | Evaluated `Relation.ReflTransGen` (`Mathlib.Logic.Relation`) | `Mathlib.Logic.Relation` | Kept existing `inductive isTrueBoundary` because `bfinal = false` steps carry `BlockType × List LZ77Symbol` witnesses and exact `isTrueBoundary_iff_boundaryAt` parity; no gratuitous import added. |
| `BackwardPhi.list_rev_ind` (13 lines) | `List.reverseRecOn` | `Mathlib.Data.List.Induction` | Standard reverse list induction principle. |
| `RingLinear.drop_append_ge` / `drop_append_le` | `List.drop_append`, `List.drop_left'`, `List.take_left'` | Lean core (`Init`) | Eliminates private slice-splitting helpers. |
| `TokenReplay.resolveLZ77_append_literals` (9-line induction) | `Deflate.Spec.resolveLZ77_append_eobFree`, `resolveLZ77_eobFree_eob`, `resolveLZ77_literals` | `Zip.Spec.LZ77` | Directly reuses the vendored lean-zip algebra (3-line proof, zero bespoke induction). |
| `StreamIntegrity.crcBitSteps` / `crcZero` | `Function.iterate`, `Function.iterate_add_apply`, `Function.iterate_succ_apply`, `Function.iterate_zero_apply` | `Mathlib.Logic.Function.Iterate` | Unifies `crcBitSteps_zero`/`crcZero_zero` and `crcBitSteps_xor`/`crcZero_xor` via one 4-line `iterate_xor` helper; collapses `crcZero_add` to `Function.iterate_add_apply`. |
| `StreamIntegrity.crcZero_zero` / `crcBitSteps_zero` | `Function.IsFixedPt.iterate` | `Mathlib.Dynamics.FixedPoints.Basic` | Expresses zero preservation as an iterated fixed point (evaluated alongside 3-line induction; `Dynamics.FixedPoints.Basic` is imported only if build impact is negligible). |
| `StreamIntegrity.crcCombine` / `isize` folds | `Monoid CrcChunk`, `List.prod`, `List.prod_map_hom` | `Mathlib.Algebra.BigOperators.Group.List.Basic` | Packages `(crc32 bs, bs.length)` as a genuine semidirect-product monoid (`crcCombine_assoc`, empty left/right identities) and relates `crc32` to `List.prod` via a `MonoidHom`. |
| `StreamIntegrity.crc32_combine_eq_append` bit-flip | `BitVec.not_def`, `BitVec.xor_allOnes`, `BitVec.xor_assoc`, `BitVec.eq_of_getLsbD_eq` | Lean core (`Init`) | Avoids verbose manual `getLsbD` inversion proofs. |
| Duplicated `Nat.testBit` packing proofs (`TokenReplay` 268 lines + `StreamIntegrity` 63 lines) | New shared module `Upigz.BitPack` (pure `Nat.eq_of_testBit_eq` + `Nat.testBit_lt_two_pow`) | First-party `Upigz.BitPack` | Counted honestly in first-party `Upigz` census; eliminates ~210 lines of duplicated bitfield case-splitting with zero `Classical.choice` and zero `bv_decide`. |

## Imports Deliberately NOT Added

- `Mathlib.Logic.Relation`: evaluated for `isTrueBoundary`; importing it would add an extra bridge lemma without reducing the proof spine, since `isTrueBoundary` is a 4-line inductive predicate already tied to `boundaryAt`.
- No `Mathlib.Data.BitVec` or `Mathlib.Tactic.Ring` needed: Lean core `BitVec` and `Nat` lemmas plus `omega` suffice without pulling heavy tactic dependencies.
- `Mathlib.Data.List.Induction` is evaluated during `BackwardPhi` edit: `List.reverseRecOn` is small and direct.

## Representation Boundaries

- `WindowMap n` wraps `Fin n → WindowSym n` as a structure so `Monoid` and `MulAction` instances do not pollute the global function-space instance search.
- `CrcChunk` wraps `BitVec 32 × Nat` so the semidirect-product monoid instance does not conflict with the default product monoid on `BitVec 32 × Nat`.
- `Zip.Spec.LZ77` remains untouched and Mathlib-free (Apache-2.0 vendored reference).

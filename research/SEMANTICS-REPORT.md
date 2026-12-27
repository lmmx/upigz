# Semantics Verification Report (`Upigz.Composition` & `research/semantics_check`)

*Branch:* `research/w1-charter-semantics` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`).
*Scope:* Machine-checked Lean 4 proofs (`lean/Upigz/Composition.lean`) and standalone pure-Rust
semantic twin (`research/semantics_check/`). Zero edits to `src/` or `lean/Upigz/Speculative.lean`.
Zero dependency on `build.rs`, `csrc/isal_shim.c`, or `libisal-dev`.

## 1. The Book

- **Lean toolchain:** `leanprover/lean4:v4.35.0-rc2` (`lake build Upigz`, registered in `lean/lakefile.lean`).
- **Rust toolchain:** `rustc 1.99.1` / `cargo 1.99.1` (`--release`, `CARGO_TARGET_DIR=../../target`).
- **External crate dependencies for `semantics_check`:** none (pure `std`, deterministic xorshift64* PRNG with fixed seeds).
- **Pre-screen checks:**
  - `lean/Upigz/Speculative.lean` unchanged.
  - Zero `sorry` in `lean/Upigz/Composition.lean` (1,518 lines).
  - Exact `#print axioms` output saved verbatim in `research/CHARTER-AXIONS.txt`.
  - Zero compiler warnings in both Lean (`lake build Upigz`) and Rust (`cargo test --release`).

## 2. Lean 4 Theorem Summary (`proved`)

All theorems build cleanly under `lake build Upigz` and depend solely on Lean's standard axioms
(`propext`, `Quot.sound`, and `Classical.choice` where pulled in by core library lemmas — exact
per-theorem output in `research/CHARTER-AXIONS.txt`).

| Section | Theorems / Lemmas | Key Axioms |
|---|---|---|
| `Upigz.Speculative` (unchanged) | `resolve_byte`, `resolve_map`, `speculative_resolve_n`, `speculative_resolve` | `propext`, `Quot.sound` |
| 1. `WindowSym` / `WindowMap` monoid | `WindowSym.subst_id`, `WindowSym.subst_comp`, `WindowMap.comp_assoc`, `WindowMap.id_comp`, `WindowMap.comp_id`, `WindowMap.applyFn_id`, `WindowMap.applyFn_comp`, `WindowMap.apply_comp_of_valid`, `WindowMap.apply_comp_of_total`, `WindowMap.apply_comp` | none / `Quot.sound` (`Classical.choice` on `apply_comp*`) |
| 2. Suffix-window reduction | `resolve_suffix_window`, `resolveLZ77_suffix_window`, `resolveLZ77_suffix_window_deflate` | `propext`, `Classical.choice`, `Quot.sound` |
| 3. Boundary sufficiency, `activeDom`, minimality | `continuation_depends_only_on_windowMap`, `resolve_compose_windowMap`, `resolve_compose_extractWindow`, `applyFn_depends_only_on_activeDom`, `apply_depends_only_on_activeDom`, `continuation_apply_depends_only_on_activeDom`, `activeDom_necessary`, `windowMap_minimal` | none / `Quot.sound` / `propext` (`Classical.choice` on `continuation_depends_only_on_windowMap`) |
| 4. Zero-marker absorption | `dead_marker_step_literal`, `dead_marker_step_copy`, `dead_marker_invariant`, `dead_marker_activeDom_empty`, `dead_marker_comp` | `propext`, `Quot.sound` |
| 5. Short-history & malformed distance | `short_history_exactness`, `short_history_exactness_from_markers`, `short_history_len_zero_counterexample` | `propext`, `Classical.choice`, `Quot.sound` (`propext`, `Quot.sound` on counterexample) |
| 6. Chaining & fallback merge (obligation (b)) | `isTrueBoundary_iff_boundaryAt`, `boundaryAt_mono`, `trueBoundary_step_gap`, `decodeUntilStop_mono`, `decodeUntilStop_boundary_spec`, `chaining_certifies_boundary`, `false_positive_rejected`, `fallback_merge_exact`, `fallback_merge_resolve_exact`, `pipeline_soundness_by_induction` | `propext`, `Quot.sound` (`Classical.choice` on `fallback_merge_resolve_exact`) |

### Notable Formal Finding: `len = 0` Short-History Edge Case

Proving `short_history_exactness` surfaced a subtle precondition: `resolveLZ77` rejects any
reference with `dist > acc.length` **even if `len = 0`**. In speculative decode from a full
`n`-slot window (`k < dist ≤ n`), a zero-length reference copies zero symbols, so no `bot` enters
the output and `apply` succeeds with the old window. In DEFLATE (RFC 1951), every match has
`3 ≤ len ≤ 258`, satisfying `nonEmptyRefs` (`len ≥ 1`). Both the exact theorem under
`nonEmptyRefs` and the explicit counterexample (`short_history_len_zero_counterexample`) are
proved in Lean and reproduced in Rust.

### Notable Formal Finding: `bot` in `dead_marker_comp` and `apply_comp`

- `WindowMap.apply_comp` requires `φ.isBotFree` (or `φ.apply H = some W'` in
  `apply_comp_of_valid`), because `ψ` overwriting a `bot` slot in `φ` yields `some` on the
  composed map while `φ.apply H` already failed with `none`. The slot-wise `applyFn_comp` holds
  **unconditionally**.
- `dead_marker_comp` (`Φ.allBytes → Ψ.isBotFree → (Ψ.comp Φ).allBytes`) requires `Ψ.isBotFree`
  for the same reason; the Rust twin verifies both the positive theorem and the negative `Bot`
  injection check.

## 3. Rust Semantic Twin Correspondence (`verified`)

| Lean Definition / Theorem | Rust Twin (`research/semantics_check/src/`) |
|---|---|
| `LZ77Symbol`, `resolveLZ77` | `lib.rs`: `LZ77Symbol`, `resolve_lz77` |
| `WindowSym n`, `subst`, `apply`, `isByte` | `lib.rs`: `WindowSym`, `subst`, `apply`, `is_byte` |
| `WindowMap n`, `id`, `comp`, `applyFn`, `apply`, `applyList`, `isBotFree`, `allBytes`, `activeDomB` | `lib.rs`: `WindowMap` methods |
| `winFn`, `initWindow`, `shortInitWindow`, `shortHistFn`, `extractWindow` | `lib.rs`: matching free functions |
| `resolve` (`liftSyms`), `distsWithinLZ77`, `nonEmptyRefs`, `tailAllBytes` | `lib.rs`: `resolve_sym`, `dists_within_lz77`, `non_empty_refs`, `tail_all_bytes` |
| `windowMap_minimal` witness construction | `lib.rs`: `separate_window_maps` |
| `BlockType`, `BlockDecoder`, `boundaryAt`, `decodeUntilStop`, `runChunked` | `lib.rs`: matching types/functions; `deflate.rs`: `DeflateDecoder` (stored/fixed/dynamic) + RFC 1952 `decode_gzip_concat` |

## 4. Test Execution and Exact Case Counts (`verified`)

Commands run in `research/semantics_check/`:

```text
CARGO_TARGET_DIR=../../target cargo test --release
CARGO_TARGET_DIR=../../target cargo run --release
```

### `cargo test --release` result

- `7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s`
  - `tests::test_window_map_monoid` — ok
  - `tests::test_resolve_suffix_window` — ok
  - `tests::test_boundary_active_dom_and_minimality` — ok
  - `tests::test_dead_marker_absorption` — ok
  - `tests::test_short_history_and_malformed_distance` — ok
  - `tests::test_chaining_fallback_and_multi_member` — ok
  - `tests::test_short_chunk_under_32k_and_exact_short_history_32k` — ok

### `cargo run --release` exact case counts

```text
semantics_check: ALL CHECKS PASSED
monoid_cases=600
monoid_bot_cases=264
suffix_window_cases=1008
suffix_window_overlap_cases=84
suffix_window_invalid_dist_cases=4
boundary_sufficiency_cases=600
active_dom_cases=600
minimality_cases=900
dead_marker_cases=750
dead_marker_bot_rejected=750
short_history_cases=1075
short_history_malformed_cases=745
short_history_len0_counterexamples=4
chaining_cert_cases=298
chaining_fp_rejected=216
fallback_merge_cases=60
block_types_seen=stored:232,fixed:213,dynamic:234
multi_member_cases=20
```

Coverage notes:
- **Overlap copies:** `dist = 1..=12`, lengths up to `258` (both standalone sweep and inside
  randomized suffix-window, short-history, 32 KiB short-chunk, and DEFLATE block tests).
- **Short chunks (`< 32 KiB`):** tested both at small windows (`n ∈ {8, 32, 128}`) and at the full
  `DEFLATE_WINDOW = 32768` (`444` output bytes produced, `active_dom.len() > 31768`).
- **Short histories (`< 32 KiB`) & malformed distances:** `k ∈ 0..=n` with `dist = 0`,
  `k < dist ≤ n`, and `dist > n`, plus the `len = 0` counterexamples.
- **Mixed block types:** `stored: 232`, `fixed: 213`, `dynamic: 234` decoded from real RFC 1951
  bitstreams generated inside `deflate.rs`, with false-positive interior bit offsets injected and
  merged cleanly via `run_chunked` / `decode_until_stop`.
- **Multi-member concatenation:** 20 multi-member gzip streams including a 2-byte leading member
  (`"[\n"`, mirroring the Wikidata dump layout), an empty fixed-Huffman member, and truncation
  checks confirming `decode_gzip_concat` returns `None` on cut input.

## 5. Limitations (Open Obligations)

1. `BlockDecoder` abstracts bit-level block parsing; proving that lean-zip's
   `Deflate.Spec.decode.go` satisfies history-independence ((a)1–2) requires building the full
   `lean-zip` DEFLATE/Huffman spec.
2. Production decoders in `src/` (`src/fast.rs`, `src/par.rs`, `src/spec.rs`) remain connected to
   these definitions by differential testing (`spectest`), not formal verification.
3. No performance timing was collected here; `semantics_check` tests semantic equivalence only.

# Wave 2 Proof Refinement Report

This report documents the four new Lean 4.35.0-rc2 proof modules extending
`lean/Upigz/` (preserving Wave 1's `Speculative.lean` and `Composition.lean`
unchanged) and the corresponding adversarial executable checks in
`research/semantics_check/`.

## Build & Axiom Audit

- Lean toolchain: `4.35.0-rc2` (`lean/lean-toolchain`).
- Build command: `export PATH="$HOME/.elan/bin:$PATH" && lake build Upigz`
- Result: `Build completed successfully (9 jobs).` — zero errors, zero warnings.
- Forbidden keyword audit (`sorry`, `admit`, `native_decide`, `axiom`): none in proof code.
- Complete `#print axioms` output saved verbatim in [`research/PROOF-W2-AXIOMS.txt`](PROOF-W2-AXIOMS.txt):
  71 theorems audited across the 4 new modules; standard axioms only
  (`propext`, `Quot.sound`, `Classical.choice`; `isize_wraparound_example` uses no axioms).

## Lean 4 Modules & Main Theorems

### 1. `lean/Upigz/TokenReplay.lean`
Models the concrete Wave 1/2 split-lane token format (`lits : List UInt8`,
`cmds : List TokenCmd` with 32-bit layout `lit_run: 9b | len-3: 8b | dist-1: 15b`,
inline `0..=510`, sentinel `511` for `litOnly` up to `0x7FFFFF = 8388607`).

- `unpackCmd_packCmd_match`, `unpackCmd_packCmd_litOnly`, `unpackCmd_packCmd`:
  every valid `TokenCmd` packs and unpacks identically.
- `packCmd_unpackCmd`: converse bijection — every `UInt32` unpacks to a valid
  `TokenCmd` that packs back to the exact same `UInt32`.
- `flushLits_spec`, `flushAllLits_spec`: multi-sentinel flushing preserves total literal
  count, emits only valid commands, and leaves remainder `≤ 510`.
- `sentinel_510_inline`, `sentinel_511_single`, `sentinel_512_single`,
  `sentinel_1024_single`, `sentinel_multi_overflow`: exact sentinel boundaries.
- `replayTokens_eq_resolveLZ77`: unconditional equality between `replayTokens` and
  `resolveLZ77` on `decodeCmds` (covering overlapping copies `dist < len`, invalid
  `dist == 0` / `dist > acc.length`, and short `lits` truncation).
- `replayTokens_short_lits_none`: short `lits` truncation always returns `none`.
- `replayTokens_encodeSymbols`: encoding any `List LZ77Symbol` (stored blocks,
  multi-sentinel runs, overlapping matches, EOB, invalid distances) and replaying
  equals `resolveLZ77` from any history `W`.
- `encodeSymbols_valid_cmds`: valid DEFLATE references emit only 32-bit-packable commands.
- `replayTokensSym_map`: naturality of speculative token replay over any substitution.

### 2. `lean/Upigz/RingLinear.lean`
Models the bounded linear rewind ring (`RingLinear`: `buf`, cursor, `rewindAt ≥ n`,
rewind copying last `n` entries to `[0..n)`).

- `rewindIfFull_bounds`, `rewind_ref_in_bounds`, `rewindIfFull_tailN`:
  every valid reference `dist ≤ n` stays in bounds after rewind, and the last `n`
  entries are preserved.
- `copyWithin_matches_rewind`: exact equivalence between logical rewind and in-place
  `copy_within(cursor - n .. cursor, 0)` on a fixed-capacity buffer.
- `pushStoredRing_tailN`: stored-block writes (both `< n` across rewind and `≥ n`)
  preserve the exact last `n` entries.
- `runRing_tailN_eq_resolve`: inductive soundness over any symbol sequence (including
  multiple rewinds, overlapping copies, and `dist = 0` failure).
- `runRing_extractWindow_eq`: connects `RingLinear` directly to
  `Upigz.Composition.resolve_suffix_window`.
- `runRing_short_chunk_exact`: short chunks (`< n`) preserve surviving initial window markers.
- `runRing_byte_eq_resolveLZ77`: concrete byte-window corollary against `resolveLZ77`.
- `ringLinear_192k_sound`, `ringLinear_192k_byte_sound`: instantiated at
  `n = 32768`, `rewindAt = 32768 + 65536 = 98304` (`192 KiB` of `u16`).
- `ringLinear_160k_sound`, `ringLinear_160k_byte_sound`: instantiated at
  `n = 32768`, `rewindAt = 32768 + 49152 = 81920` (`160 KiB` of `u16`).

### 3. `lean/Upigz/BackwardPhi.lean`
Models demand-driven backward `Φ_k` resolution (M3b / M3c) over offset-indexed
commands and coarse checkpoints `(cmdIdx, outPos)`.

- `remap_match_lt`: exact modular overlap remap
  `matchStart - dist + (pos - matchStart) % dist` strictly decreases `pos`
  (in fact `< matchStart ≤ pos`) for all `0 < dist ≤ matchStart`.
- `traceBack_eq_forward`: exact equality of backward tracing (`WindowSym n`) to
  forward `execForward` at every index `pos < out.length`.
- `traceBack_phi_eq_extractWindow`: final `n` positions match `extractWindow` slot-for-slot.
- `traceBack_eq_resolve`, `traceBack_short_history`: exactness against
  `Upigz.Speculative.resolve` for both full (`initWindow n`) and short
  (`shortInitWindow n k`) histories.
- `traceBack_skip_after`, `traceBack_jump_before_checkpoint`, `traceBack_checkpoint_jump`:
  checkpoint jump soundness — skipping all commands with `outStart > pos` produces the
  exact same `WindowSym n`.

### 4. `lean/Upigz/StreamIntegrity.lean`
Formalizes IEEE 802.3 CRC-32 combine, `ISIZE` mod `2^32`, trailer round-trip, and
multi-member concatenation/rejection.

- `crcBitStep_xor`, `crcBitSteps_xor`, `crcZeroByte_xor`, `crcByteStep_xor_state`,
  `crcZero_xor`, `crcZero_add`, `crcRaw_append`, `crcRaw_xor_decomp`:
  exact `GF(2)` linearity of the reflected IEEE 802.3 polynomial (`0xEDB88320`).
- `crc32_combine_eq_append`: `crcCombine (crc32 A) (crc32 B) B.length = crc32 (A ++ B)`.
- `crcCombine_assoc`, `crcCombine_empty_left`, `crcCombine_empty_right`, `crc32_combine_fold`:
  associativity and multi-chunk fold exactness (justifying parallel tree combine).
- `isize_append`, `isize_add_assoc`, `isize_fold`, `isize_wraparound_example`:
  additivity, associativity, and wraparound past `2^32`.
- `decodeU32LE_encodeU32LE`, `parseTrailer_encodeTrailer`, `parseTrailer_short_none`,
  `verifyTrailer_eq_true_iff`, `verifyTrailer_rejects_bad_crc`, `verifyTrailer_rejects_bad_isize`:
  exact 8-byte trailer round-trip and rejection of short/corrupt trailers.
- `decodeAllMembers_cons`, `decodeAllMembers_append_exact`, `decodeAllMembers_list_exact`,
  `decodeAllMembers_rejects_trailing_garbage`, `decodeAllMembers_rejects_truncated`:
  multi-member concatenation exactness with strict EOF and rejection of trailing
  garbage or truncated streams.

## Scope Boundary (Not Claimed as Proved)

- These Lean proofs cover the mathematical algorithms and wire-level models.
- The Rust implementations in `src/` and Wave 2 prototype crates are linked by
  differential testing and adversarial suites, not formal verification of Rust/LLVM codegen.
- `crc_combine_fast` (`O(log n)` matrix squaring) is checked differentially against
  the direct Lean linear operator `crc_zero_direct` in `semantics_check`.

## Executable Semantic Verification (`research/semantics_check/`)

Command:
```sh
CARGO_TARGET_DIR=/home/antigravity/wt/w2-proof-refinement/target cargo test --release
CARGO_TARGET_DIR=/home/antigravity/wt/w2-proof-refinement/target cargo run --release
```

Unit tests: **11 passed, 0 failed** (7 Wave 1 tests + 4 new Wave 2 tests).

Exact Wave 2 case counts from release run (`semantics_check: ALL CHECKS PASSED`):

| Module | Counter | Count |
| --- | --- | ---: |
| `TokenReplay` | `w2_pack_roundtrip_cases` | 159 |
| `TokenReplay` | `w2_pack_reject_cases` | 6 |
| `TokenReplay` | `w2_pack_word_bijection_cases` | 50,012 |
| `TokenReplay` | `w2_sentinel_cases` | 12 |
| `TokenReplay` | `w2_replay_overlap_cases` | 72 |
| `TokenReplay` | `w2_replay_stored_cases` | 5 |
| `TokenReplay` | `w2_replay_invalid_dist_cases` | 5 |
| `TokenReplay` | `w2_replay_truncation_cases` | 6 |
| `TokenReplay` | `w2_replay_random_cases` | 500 |
| `TokenReplay` | `w2_replay_spec_nat_cases` | 491 |
| `RingLinear` | `w2_ring_160k_cases` | 8 |
| `RingLinear` | `w2_ring_192k_cases` | 8 |
| `RingLinear` | `w2_ring_rewind_events` | 1,447 |
| `RingLinear` | `w2_ring_short_chunk_cases` | 5 |
| `RingLinear` | `w2_ring_invalid_dist_cases` | 2 |
| `RingLinear` | `w2_ring_small_fuzz_cases` | 200 |
| `BackwardPhi` | `w2_phi_full_checkpoint_cases` | 4 |
| `BackwardPhi` | `w2_phi_overlap_cases` | 12 |
| `BackwardPhi` | `w2_phi_stored_cases` | 3 |
| `BackwardPhi` | `w2_phi_short_history_cases` | 5 |
| `BackwardPhi` | `w2_phi_remap_strict_checks` | 645,613 |
| `BackwardPhi` | `w2_phi_random_cases` | 300 |
| `StreamIntegrity` | `w2_crc_combine_cases` | 400 |
| `StreamIntegrity` | `w2_crc_assoc_cases` | 500 |
| `StreamIntegrity` | `w2_crc_fold_cases` | 33 |
| `StreamIntegrity` | `w2_isize_wrap_cases` | 6 |
| `StreamIntegrity` | `w2_trailer_cases` | 200 |
| `StreamIntegrity` | `w2_concat_valid_cases` | 3 |
| `StreamIntegrity` | `w2_concat_garbage_rejected` | 12 |
| `StreamIntegrity` | `w2_concat_trunc_rejected` | 510 |
| `StreamIntegrity` | `w2_concat_corrupt_rejected` | 24 |

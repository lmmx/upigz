# Lean proof strengthening and Wave 5 integration

27 December 2026. Follow-on readback from [Lean proof distillation results: specification, library leverage and reduction](2026-12-26-lean-proof-distillation-results.md), resuming `research/lean-proof-distillation@0515b150318fd335c187ddcbea673982b4195679` to strengthen the mathematical foundation, integrate the compiled Wave 5 composition proof from `research/w5-adversarial-review@9104fceae4ca4b6a89abc1483c50ba6c78941795`, resolve the recorded Pass A statement and scope obligations, and expand differential Rust verification.

The independent read-only audit returned **`VERDICT: PASS`** with zero blocking findings: all `329/329` public entries from `0515b150` are retained (`0` missing, `0` kind mismatches, `327` exact string matches, `2` intentionally tightened signatures), `222` new public entries were added (`551` total, `319` elaborated theorems), zero disallowed axioms appear, clean rebuild passed in `24,238 ms` (`545` jobs, `0` errors, `0` warnings) within `≤ 10,000` heartbeats per declaration under the global `200,000` budget, and `research/semantics_check` passed `16/16` release tests (`0` warnings) plus `strengthened: ALL CHECKS PASSED`.

No production decoder code (`src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`), frozen W3 qualification (`research/qualification/`), `research/cost_model/`, `ready/*` tags, or i9 dispatch was modified. Vendored `lean/Zip/Spec/LZ77.lean` is byte-identical.

## 1. Pins, checkpoints, and toolchain

| Item | Ref / Pin |
| --- | --- |
| Starting distilled commit | `research/lean-proof-distillation` @ `0515b150318fd335c187ddcbea673982b4195679` |
| Compiled Wave 5 source commit | `research/w5-adversarial-review` @ `9104fceae4ca4b6a89abc1483c50ba6c78941795` |
| Checkpoint 1 (W5 integration + L2→`resolveLZ77` bridge) | `f2d7f2fe18c855212bede1c77ed4d2c0cbea8558` |
| Checkpoint 2 (`RingLinear`, `BackwardPhi`, `TokenReplay`) | `1e2131f4f33b373c95abede8a73dfef215874499` |
| Checkpoint 3 (`Composition`, `StreamIntegrity`, `BitDecoder`) | `121115f3d0144259705e9d687e43286e3ace4e16` |
| Checkpoint 4 (`research/semantics_check` differential tests) | `49efce9a6ce5638ad6d4765efe7fa7590eded2dc` |
| Final reviewed commit (Checkpoint 5) | `research/lean-proof-distillation` @ `a703240559b90405a80c6962dffb4d073d589bff` |
| Lean toolchain | `leanprover/lean4:v4.35.0-rc2` (`commit 11acb17ec6b07a8f9e9173e6845197929540936b`, Lake `5.0.0-src+11acb17`) |
| Mathlib pin | `leanprover-community/mathlib4` @ `v4.35.0-rc2` (`rev 065356127b1dc0016f66b7283ce0ce2c4055aa55`) |
| Vendored `lean-zip` | `kim-em/lean-zip` @ `2f7a63f38195bc667a926881b55d10c9f8a88eeb` (`lean/Zip/Spec/LZ77.lean`, SHA-256 `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196`, unchanged) |

Pinned audit report: [STRENGTHENING-INDEPENDENT-REVIEW.md](https://github.com/lmmx/upigz/blob/a703240559b90405a80c6962dffb4d073d589bff/research/lean_distillation/STRENGTHENING-INDEPENDENT-REVIEW.md).

Local receipts in [`2026-12-27-lean-proof-strengthening/`](2026-12-27-lean-proof-strengthening/): `audit.py`, `AuditEnv.lean`, `after_census.json`, `strengthened_census.json`, `strengthened_signature_diff.txt`, `strengthened_axioms.txt`, and `strengthened_timings.txt`.

## 2. Source census (first-party, vendored, and imported counted separately)

Counts are produced by [`audit.py`](2026-12-27-lean-proof-strengthening/audit.py) and match [`after_census.json`](2026-12-27-lean-proof-strengthening/after_census.json) (`0515b150`) and [`strengthened_census.json`](2026-12-27-lean-proof-strengthening/strengthened_census.json) (`a7032405`). This pass intentionally expanded expressiveness and concrete RFC coverage rather than minimizing line counts.

| Scope / Module | Total lines (0515b150 → a7032405) | Code lines (0515b150 → a7032405) | Theorems pub/priv (0515b150 → a7032405) | Def-like (0515b150 → a7032405) | Direct Mathlib imports |
| --- | ---: | ---: | ---: | ---: | ---: |
| `lean/Upigz/BackwardPhi.lean` | 425 → 859 | 332 → 703 | 16/4 → 26/12 | 13 → 18 | 1 → 1 |
| `lean/Upigz/BitDecoder.lean` *(new)* | — → 1,687 | — → 1,492 | — → 59/11 | — → 31 | — → 0 |
| `lean/Upigz/BitPack.lean` | 60 → 60 | 42 → 42 | 8/0 → 8/0 | 0 → 0 | 0 → 0 |
| `lean/Upigz/Composition.lean` | 1,301 → 1,789 | 1,047 → 1,480 | 53/10 → 70/14 | 34 → 38 | 2 → 2 |
| `lean/Upigz/RingLinear.lean` | 317 → 599 | 241 → 481 | 14/3 → 24/4 | 9 → 17 | 0 → 0 |
| `lean/Upigz/Speculative.lean` | 249 → 249 | 151 → 151 | 15/0 → 15/0 | 9 → 9 | 0 → 0 |
| `lean/Upigz/StreamIntegrity.lean` | 487 → 652 | 361 → 505 | 38/2 → 43/2 | 22 → 24 | 3 → 3 |
| `lean/Upigz/TokenReplay.lean` | 691 → 976 | 575 → 816 | 17/17 → 33/20 | 21 → 25 | 0 → 0 |
| `lean/Upigz/Wave5Composition.lean` *(integrated)* | — → 625 | — → 484 | — → 28/6 | — → 12 | — → 0 |
| **First-party `Upigz` total (7 → 9 modules)** | **3,530 → 7,496** | **2,749 → 6,154** | **161/36 → 306/69 (197 → 375)** | **108 → 174** | **5 → 5 distinct** |
| Vendored `lean/Zip/Spec/LZ77.lean` *(separate)* | 642 → 642 | 503 → 503 | 25/7 → 25/7 (32) | 6 → 6 | 0 → 0 |

The five distinct direct Mathlib imports (`BigOperators.Group.List.Basic`, `Group.Action.Defs`, `Group.Defs`, `List.Induction`, `Logic.Function.Iterate`) are unchanged and counted separately from first-party LOC. Both trees have zero active `sorry`, `admit`, `native_decide`, `bv_decide`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, or `opaque`.

## 3. Obligations resolved

### Wave 5 integration (`lean/Upigz/Wave5Composition.lean`)
- Integrated the compiled `research/w5-adversarial-review@9104fceae4ca4b6a89abc1483c50ba6c78941795:research/w5_review/lean/Upigz/Wave5Composition.lean` (not the obsolete non-compiling draft at `e78d546dbb`), registered it in `lean/lakefile.lean` and `AuditEnv.lean`, and removed one redundant `exact ⟨1, by omega⟩` already discharged by `rw [heq]` with Mathlib loaded.
- Preserved all 23 original theorem statements covering `DirectAfterDeath` (6A), `SplitDirect` (2T), L2 copy tiers, and 8-byte zero-padding.
- Added direct bridges to vendored `Zip.Spec.LZ77.resolveLZ77` (`lzCopyRef_eq_resolveLZ77`, `l2_dist1_eq_resolveLZ77`, `l2_nonoverlap_eq_resolveLZ77`, `l2_overlap_eq_resolveLZ77`) and multi-command zero-padding invariance (`wave5_replayTokens_zero_pad` via `Upigz.TokenReplay.replayTokens_zero_pad_invariance`).

### `RingLinear` (`lean/Upigz/RingLinear.lean`)
- **Pass A #1 (precedence bug resolved):** Upgraded `rewindIfFull_length` from `(A ∧ B) ∨ C` to the tight conjunction `n ≤ (rewindIfFull n rewindAt r).length ∧ (rewindIfFull n rewindAt r).length < rewindAt + (if rewindAt = n then 1 else 0)`, deriving `rewindIfFull_bounds` directly from it.
- **Linear margin bound:** Added `runRing_length_bound`, `runRing_length_bound_deflate` (`maxStepLen = 258`), and `runRing_length_bound_deflate_le` proving `n ≤ r'.length ≤ max r.length (rewindAt + 258)`.
- **Pass A #8 (`pushStoredRing` integrated):** Added `RingItem` (`.sym` / `.stored`), `RingItem.toSyms`, `RingItem.distsWithin`, `RingItem.toLZ77`, and `runRingItems`, calling `pushStoredRing` on stored blocks and proving `runRingItems_map_sym`, `runRingItems_tailN_eq_resolve`, `runRingItems_suffix_tailN_eq_resolve`, `runRingItems_byte_eq_resolveLZ77`, and `160k`/`192k` corollaries.

### `BackwardPhi` (`lean/Upigz/BackwardPhi.lean`)
- **Pass A #2 (reachability hypotheses resolved):** Added `findCmdFromAux`, `findCmdFrom`, and `selectCheckpoint` with `findCmdFrom_sound`, `findCmdFrom_spec`, and `selectCheckpoint_valid`. Upgraded `traceBack_checkpoint_jump` so all four hypotheses (`hvalid`, `hcp`, `cp.outPos ≤ pos`, `findCmdFrom cmds cp.cmdIdx pos = some j`) are genuinely load-bearing, and added end-to-end `traceBack_via_checkpoint_search` (plus `traceBack_via_checkpoint_init` for `pos < init.length`). Retained `traceBack_take` and `traceBack_jump_before_checkpoint` verbatim.
- **Pass A #7 (`.bot` error-channel conflation resolved):** Added `traceBackCheckedRev` and `traceBackChecked : ... → Option (WindowSym n)` with exact projection `traceBackChecked_getD_eq_traceBack`, `traceBackChecked_eq_forward`, `traceBackChecked_out_of_range_none`, `traceBackChecked_invalid_dist_none`, and `traceBackChecked_short_history_bot` (proving `some .bot` for valid short-history absent slots, distinct from `none` errors).

### `TokenReplay` (`lean/Upigz/TokenReplay.lean`)
- **Pass A #6 (`.litOnly 0` and trailing `lits` resolved):** Kept `TokenCmd.valid` for the full `2^32` packing bijection and added `TokenCmd.canonical` excluding `.litOnly 0`, proving `TokenCmd.canonical_implies_valid`, `flushLits_canonical`, `flushAllLits_canonical`, `encodeSymbols_canonical_cmds`, and `replayTokens_litOnly_zero_noop`.
- Added `encodeSymbols_exact_litNeed`, `decodeCmdsSym_append_pad`, `replayTokensSym_append_pad`, `replayTokens_zero_pad_invariance`, `decodeCmdsSym_isSome_iff` (and `decodeCmdsSym_short_lits_none`), `takeBeforeEob`, `decodeCmdsExact`, `replayTokensExact`, `decodeCmds_encodeSymbols`, `decodeCmdsExact_encodeSymbols`, `replayTokensExact_encodeSymbols`, `decodeCmdsExact_rejects_extra_lits`, and `replayTokensExact_rejects_extra_lits`.

### `Composition` and `StreamIntegrity`
- **Pass A #4 (`Composition.lean`):** Added `isFinalBoundary`, `decodeUntilStop_final_spec`, `decodeUntilStop_final_stop_ge`, and `pipeline_soundness_full` covering both `fin = false` and `fin = true` (retaining `pipeline_soundness_by_induction` as a 1-line corollary). Added `WellFormedBlockDecoder` (enforcing `eobFree`, `nonEmpty`, and `distsValid`), `fallback_merge_resolve_wellFormed`, `pipeline_resolveLZ77_exact`, `runChunked_resolveLZ77_cons`, `chunkWindowMap`, `foldl_applyList_eq_prod`, and `pipeline_windowMap_sound` using `(chunks.map Prod.snd).reverse.prod` to match `ψ * φ = ψ.comp φ`.
- **Pass A #5 (`StreamIntegrity.lean`):** Completed both binary bijections (`encodeU32LE_decodeU32LE`, `encodeTrailer_parseTrailer`), added `SelfDelimitingMemberDecoder` (`decodeAllMembers_list_exact_sd`, `decodeAllMembers_rejects_trailing_garbage_sd`), and added `VerifiedMemberDecoder` + `trailer_matches`.

### Concrete RFC 1951 / 1952 `Upigz.BitDecoder` (`lean/Upigz/BitDecoder.lean`)
- Bit-reader primitives (`readBit`, `readBitsLSB`, `readBitsMSB`, `alignByte`, `readBytes`, `readU16LE`) with progress, bounds, and prefix-invariance theorems.
- RFC 1951 §3.2.4 stored block (`BTYPE = 00`): `decodeStoredBlock`, `encodeStoredBlock`, round-trip `decodeStoredBlock_encodeStoredBlock` (at byte-aligned 3-bit header `bitPos = 3`), progress, prefix-invariance, `eobFree`, `nonEmpty`, `distsValid`.
- RFC 1951 §3.2.5–§3.2.6 fixed Huffman block (`BTYPE = 01`): exact 7/8/9-bit MSB partition (`decodeFixedLitLen`, rejecting `286/287`), full 29-entry length table (`257..=285` → `3..=258`), full 30-entry distance table (`0..=29` → `1..=32768`, rejecting `30/31`), `decodeFixedBody` with strict progress, prefix-invariance, `eobFree`, `nonEmpty`, and `distsValid`.
- Concrete `rfc1951BlockDecoder : WellFormedBlockDecoder` (supporting `BTYPE = 00` and `01`; `BTYPE = 10` dynamic Huffman explicitly returns `none` and remains outside `BitDecoder`).
- Concrete RFC 1952 §2.3.1 gzip header (`parseGzipHeader` checking `0x1F 0x8B`, `CM = 8`, reserved flags `0xE0`, skipping `FEXTRA`/`FNAME`/`FCOMMENT`/`FHCRC`), `decodeDeflateStream`, `decodeGzipMemberOne`, and `rfc1952MemberDecoder : VerifiedMemberDecoder`, with rejection theorems for bad CRC, bad ISIZE, and truncated trailer.
- Kernel-checked concrete 2-member gzip vector (`vectorMember1`: 25 B stored `"Hi"`, `vectorMember2`: 23 B fixed Huffman `"ababa"` with overlapping match `(len=3, dist=2)`, `two_member_gzip_vector`) proved with `decide +kernel` (zero `Lean.ofReduceBool`) and cross-checked with Python `gzip.decompress`.

## 4. Signature upgrades and elaborated axiom inventory

From [`strengthened_signature_diff.txt`](2026-12-27-lean-proof-strengthening/strengthened_signature_diff.txt) and [`strengthened_axioms.txt`](2026-12-27-lean-proof-strengthening/strengthened_axioms.txt):

- `0515b150` public entries: `329` (`169` theorems). Strengthened public entries: `551` (`319` theorems).
- Missing entries: `0`. Kind mismatches: `0`. Exact string matches: `327`. Newly added public entries: `222`.
- Disallowed axioms (`sorryAx`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom axioms): `0`.

| Intentionally upgraded signature | Before (`0515b150`) | After (`a7032405`) |
| --- | --- | --- |
| `Upigz.RingLinear.rewindIfFull_length` | `(n ≤ len ∧ len < rewindAt + if rewindAt = n then 1 else 0) ∨ len ≤ rewindAt` | `n ≤ len ∧ len < rewindAt + if rewindAt = n then 1 else 0` |
| `Upigz.BackwardPhi.traceBack_checkpoint_jump` | Unused `_hcp`, `_hj_ge`, `_hj_lt` + explicit `hcover` | Load-bearing `hvalid`, `hcp`, `cp.outPos ≤ pos`, `findCmdFrom cmds cp.cmdIdx pos = some j` ⇒ `cp.cmdIdx ≤ j ∧ j < cmds.length ∧ traceBack ...` |

| Axiom set | Distilled (`0515b150`, 169 thms) | Strengthened (`a7032405`, 319 thms) |
| --- | ---: | ---: |
| `[]` (axiom-free) | 13 | 18 |
| `[propext]` | 16 | 25 |
| `[Quot.sound]` | 7 | 7 |
| `[Quot.sound, propext]` | 86 | 152 |
| `[Classical.choice, Quot.sound, propext]` | 47 | 117 |

Retained-theorem axiom delta: `Upigz.RingLinear.rewindIfFull_length` shifted `[Quot.sound, propext]` → `[Classical.choice, Quot.sound, propext]` (standard Lean axioms only). All other 328 retained entries are unchanged.

## 5. Build performance, heartbeat ceilings, and differential checks

Clean first-party rebuild (`lake --dir lean build Zip Upigz`, Mathlib cache warm; [`strengthened_timings.txt`](2026-12-27-lean-proof-strengthening/strengthened_timings.txt)): **`24,238 ms`**, `545` jobs, `0` errors, `0` warnings. Global `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false`, zero overrides.

| Module | Build time | Empirical per-declaration heartbeat ceiling (`-DmaxHeartbeats`) |
| --- | ---: | ---: |
| `Upigz.BitPack` | 859 ms | ≤ 5,000 |
| `Upigz.Speculative` | 1.1 s | ≤ 5,000 |
| `Upigz.TokenReplay` | 3.2 s | ≤ 5,000 |
| `Zip.Spec.LZ77` *(vendored)* | 3.8 s | — |
| `Upigz.StreamIntegrity` | 4.2 s | ≤ 5,000 |
| `Upigz.Composition` | 7.0 s | ≤ 10,000 |
| `Upigz.Wave5Composition` | 7.7 s | ≤ 5,000 |
| `Upigz.BackwardPhi` | 7.7 s | ≤ 5,000 |
| `Upigz.RingLinear` | 8.5 s | ≤ 5,000 |
| `Upigz.BitDecoder` | 10 s | ≤ 5,000 |

**Differential Rust verification (`research/semantics_check`):**
- `cargo test --release`: **`16 passed; 0 failed`**, `0` warnings (`11` existing + `5` new: `test_strengthened_wave5_composition`, `test_strengthened_ring_linear`, `test_strengthened_backward_phi`, `test_strengthened_token_replay`, `test_strengthened_composition_stream_and_bitdecoder`).
- `cargo run --release`: `semantics_check: ALL CHECKS PASSED` and `strengthened: ALL CHECKS PASSED` (`0` warnings), including `8,192` exhaustive L2 copy `(dist 1..=32 × len 3..=258)` checks, `1,904` zero-pad cases, `101,647` valid `trace_back_checked` lookups, `116` `Some(Bot)` short-history checks, `604` invalid/OOB `None` checks, `408` canonical/exact `TokenReplay` cases, `240` `WindowMap` product checks, exact byte-level verification of `vectorMember1`/`vectorMember2`/`m1 ++ m2`, all 16 optional RFC 1952 header flag combinations, and `44` malformed gzip rejection cases.

## 6. Independent review findings

The read-only audit of `0515b150..49efce9a` plus `strengthened_*` returned **`VERDICT: PASS`** with zero blocking findings. Five non-blocking observations were recorded:
1. `BitDecoder.skipGzipFHCRC` skips the optional 2-byte RFC 1952 `FHCRC` field without validating the CRC-16 against header bytes.
2. `BitDecoder.decodeStoredBlock_encodeStoredBlock` states its round-trip at `bitPos = 3` (though `decodeStoredBlock` supports arbitrary alignment via `(bitPos + 7) / 8`).
3. `Wave5Composition.splitDirect_fp_fallback_equiv` is a lightweight model-level contract parameterized by `h_hit`/`h_miss`.
4. `vectorMember1_valid`, `vectorMember2_valid`, and `two_member_gzip_vector` use `decide +kernel` (zero `Lean.ofReduceBool`/`native_decide`); `[Classical.choice, Quot.sound, propext]` comes from definitions rather than compiler trust.
5. `RingLinear.rewindIfFull_length` shifted `[Quot.sound, propext]` → `[Classical.choice, Quot.sound, propext]` when tightened.

## 7. Reproducible verification

```bash
git fetch origin research/lean-proof-distillation
git checkout a703240559b90405a80c6962dffb4d073d589bff

# Clean first-party Lean rebuild (Mathlib cache must match v4.35.0-rc2)
lake --dir lean exe cache get
rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*
lake --dir lean build Zip Upigz

# Census, elaborated signature/axiom audit, and Rust differential checks
python3 research/lean_distillation/audit.py --repo-root .
UPIGZ_AUDIT_OUT=/tmp/upigz_audit UPIGZ_AUDIT_PREFIX=strengthened \
  lake --dir lean env lean research/lean_distillation/AuditEnv.lean
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo test --release \
  --manifest-path research/semantics_check/Cargo.toml
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo run --release \
  --manifest-path research/semantics_check/Cargo.toml
```

## 8. Remaining obligations

- **RFC 1951 `BTYPE = 10` (dynamic Huffman) bit-level decoder:** `Upigz.BitDecoder` covers stored (`00`) and fixed Huffman (`01`) blocks; dynamic Huffman code-length decoding and canonical table construction remain open (as does optional `FHCRC` CRC-16 validation).
- **Layer 2 implementation refinement:** The Lean modules verify mathematical semantics and `BitDecoder` models, and `research/semantics_check` provides differential evidence; a formal refinement proof over the production Rust decoder remains a separate programme.
- **Layer 3 abstract cost semantics:** Remains gated on Layer 4 empirical performance projectors rather than premature quantitative model fitting.

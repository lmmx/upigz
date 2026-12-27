# Independent Strengthening Audit (`0515b150..49efce9a`)

**VERDICT: PASS**

Read-only audit of branch `research/lean-proof-distillation` across `0515b150318fd335c187ddcbea673982b4195679..49efce9a6ce5638ad6d4765efe7fa7590eded2dc` plus the generated receipts `research/lean_distillation/strengthened_*`.

## Blocking Findings

None.

## Non-Blocking Observations

- `lean/Upigz/BitDecoder.lean:1205-1208` (`skipGzipFHCRC`): skips the optional 2-byte RFC 1952 `FHCRC` field without validating the CRC-16 against header bytes (`MTIME`/`XFL`/`OS` bytes 4..9 are likewise skipped).
- `lean/Upigz/BitDecoder.lean:438-441` (`decodeStoredBlock_encodeStoredBlock`): round-trip is stated at `bitPos = 3` (byte-aligned 3-bit block header), though `decodeStoredBlock` itself handles arbitrary `bitPos` alignment via `(bitPos + 7) / 8`.
- `lean/Upigz/Wave5Composition.lean:224-238` (`splitDirect_fp_fallback_equiv`): lightweight model-level contract parameterized by `h_hit`/`h_miss`, honestly scoped rather than vacuous.
- `lean/Upigz/BitDecoder.lean:1668-1685` (`vectorMember1_valid`, `vectorMember2_valid`, `two_member_gzip_vector`): proved via `decide +kernel` (zero `Lean.ofReduceBool`/`native_decide`); axioms are `[Classical.choice, Quot.sound, propext]`, inherited from definitions rather than compiler trust.
- `lean/Upigz/RingLinear.lean:36-45` (`rewindIfFull_length`): tightened signature now depends on `[Classical.choice, Quot.sound, propext]` (up from `[Quot.sound, propext]` at `0515b150`). Standard Lean axioms only.

## Verification Summary

1. **Scope, pins, and hygiene — PASS**
   - `git diff --name-only 0515b150..49efce9a` touches only: `lean/Upigz/{BackwardPhi,BitDecoder,Composition,RingLinear,StreamIntegrity,TokenReplay,Wave5Composition}.lean`, `lean/lakefile.lean`, `research/lean_distillation/AuditEnv.lean`, and `research/semantics_check/src/{lib,main,strengthened}.rs`.
   - Zero edits to `src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`, `research/qualification/`, `research/cost_model/`, or `lean/Zip/Spec/LZ77.lean`.
   - `lean/Zip/Spec/LZ77.lean` SHA-256: `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` (unchanged).
   - `lean/lakefile.lean`: global `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false`.
   - Zero code occurrences of `sorry`, `admit`, `native_decide`, `bv_decide`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, `opaque`, AI attribution, or local user paths.
   - All 4 tranche commits (`f2d7f2fe`, `1e2131f4`, `121115f3`, `49efce9a`) authored and committed by `Louis Maddox <louismmx@gmail.com>`.

2. **Independent clean first-party Lean rebuild — PASS**
   - Cleared `lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*` and ran `lake --dir lean build Zip Upigz`.
   - Exit `0`, `Build completed successfully (545 jobs).`, `0` errors, `0` warnings.
   - Recorded wall-clock rebuild: `24,238 ms`. Empirical per-module heartbeat ceilings: `Upigz.Composition <= 10,000`; all other 8 modules `<= 5,000`.

3. **Independent census, axiom, and signature reproduction — PASS**
   - `python3 research/lean_distillation/audit.py --repo-root .` matched `research/lean_distillation/strengthened_census.json` byte-for-byte.
   - `AuditEnv.lean` reported `AUDIT[strengthened] theorems=319 def_ind_like=232 bad_axioms=0`, matching `strengthened_axioms.txt` and `strengthened_signatures.json` byte-for-byte.
   - Baseline (`0515b150`) comparison (`strengthened_signature_diff.txt`): `329` (`169` theorems) → `551` (`319` theorems); `0` missing, `0` kind mismatches, `327` exact string matches, `2` intentionally upgraded signatures (`Upigz.RingLinear.rewindIfFull_length`, `Upigz.BackwardPhi.traceBack_checkpoint_jump`), `222` newly added public entries.
   - Retained-theorem axiom deltas: `Upigz.RingLinear.rewindIfFull_length` (`[Quot.sound, propext]` → `[Classical.choice, Quot.sound, propext]`); all other retained theorems unchanged.

4. **Mathematical, specification, and RFC 1951/1952 fidelity — PASS**
   - `Wave5Composition.lean`: `lzCopyRef_eq_resolveLZ77`, `l2_dist1_eq_resolveLZ77`, `l2_nonoverlap_eq_resolveLZ77`, `l2_overlap_eq_resolveLZ77`, and `wave5_replayTokens_zero_pad` are non-vacuous and bridge directly to `Zip.Spec.LZ77.resolveLZ77` / `Upigz.TokenReplay`.
   - `RingLinear.lean`: `rewindIfFull_length` removes the dead disjunct and is tight for both `rewindAt = n` and `rewindAt > n`; `runRing_length_bound`/`_deflate`/`_deflate_le` establish linear margin bounds; `RingItem`/`runRingItems` genuinely integrate `pushStoredRing` with `resolveLZ77` bridges (`160k`/`192k`).
   - `BackwardPhi.lean`: all 4 hypotheses of `traceBack_checkpoint_jump` are load-bearing; `findCmdFrom`/`selectCheckpoint`/`traceBack_via_checkpoint_search` discharge reachability end-to-end; `traceBackChecked` separates `some .bot` (`traceBackChecked_short_history_bot`) from `none` (`traceBackChecked_out_of_range_none`, `traceBackChecked_invalid_dist_none`).
   - `TokenReplay.lean`: `TokenCmd.canonical` excludes `.litOnly 0`; `encodeSymbols_exact_litNeed`, `decodeCmdsSym_isSome_iff`, `replayTokens_zero_pad_invariance`, `decodeCmds_encodeSymbols`, and `decodeCmdsExact`/`replayTokensExact` round-trip and rejection theorems are exact.
   - `Composition.lean`: `isFinalBoundary` + `pipeline_soundness_full` cover both `fin = false` and `fin = true`; `WellFormedBlockDecoder`, `fallback_merge_resolve_wellFormed`, `pipeline_resolveLZ77_exact`, and `pipeline_windowMap_sound` (reversed `List.prod` order matching `ψ * φ = ψ.comp φ`) compose cleanly.
   - `StreamIntegrity.lean`: `encodeU32LE_decodeU32LE`, `encodeTrailer_parseTrailer`, `SelfDelimitingMemberDecoder` (`decodeAllMembers_list_exact_sd`, `decodeAllMembers_rejects_trailing_garbage_sd`), and `VerifiedMemberDecoder.trailer_matches` are sound and non-vacuous.
   - `BitDecoder.lean`: RFC 1951 §3.2.4 stored block (`len + nlen = 65535`, byte alignment, round-trip at `bitPos = 3`), §3.2.5 length (29 entries `257..=285` covering `3..=258`) and distance (30 entries `0..=29` covering `1..=32768`) tables verified programmatically, §3.2.6 fixed Huffman 7/8/9-bit MSB partition verified disjoint & complete (codes `286/287` and `30/31` rejected), `BTYPE = 10` dynamic Huffman honestly documented as outside scope, RFC 1952 §2.3.1 header checks & skips, non-vacuous `rfc1951BlockDecoder` and `rfc1952MemberDecoder` instances, rejection theorems, and `vectorMember1`/`vectorMember2`/`vectorMember1 ++ vectorMember2` cross-checked against Python `gzip.decompress` (`b"Hi"`, `b"ababa"`, `b"Hiababa"`).

5. **Differential Rust check — PASS**
   - `cargo test --release --manifest-path research/semantics_check/Cargo.toml`: `16 passed; 0 failed`, `0` warnings.
   - `cargo run --release --manifest-path research/semantics_check/Cargo.toml`: `semantics_check: ALL CHECKS PASSED` and `strengthened: ALL CHECKS PASSED`, `0` warnings.

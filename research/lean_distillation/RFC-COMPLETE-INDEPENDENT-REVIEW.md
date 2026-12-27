# Independent Full-Algorithm Audit (`a7032405..5a85fca8`)

**VERDICT: PASS**

Read-only audit of branch `research/lean-proof-distillation` across `a703240559b90405a80c6962dffb4d073d589bff..5a85fca83d94442e4934a4860457cce5b8db1b4e` plus receipts `research/lean_distillation/rfc_complete_*`.

## Blocking Findings

None.

## Non-Blocking Observations

1. **`EndToEnd.lean:776-789` (`replayChunkTokenRing`):** Executes `RingLinear.runRing` at `w3RewindAt` (`97982`) / `w5HTRewindAt` (`196286`) whenever `window ≤ acc.length && distsWithinB window c` and checks `runRing.isSome`, while forwarding `acc'` from `replayTokens` rather than feeding `runRing`'s trailing window directly; trailing-window byte equality is proved separately via `runRing_byte_eq_resolveLZ77` (`replayChunkTokenRing_eq_resolveLZ77` `:823` and `decodeMemberSpeculative_windowMap_and_backwardPhi` `:1361`).
2. **`EndToEnd.lean:1426-1452` (tiny-vector kernel checks):** `endToEnd_three_member_all_dispatches` rewrites through `decodeStreamSpeculative_eq_rfc1952` rather than kernel-evaluating all 6 modes directly; `kernel_eval_dynamic_fhcrc_dispatches` directly kernel-evaluates 3 modes (`w3M3aTokenRing`, `w5HighThread6A`, `w5SplitDirect2T`) on `vectorMember3` (5 decoded bytes, below the 32 KiB rewind threshold). Full-window (`≥ 32 KiB`) rewind execution is exercised in `research/semantics_check` (`dispatch_rewind_events=20`).
3. **`ALGORITHM-ASSUMPTIONS-AUDIT.md:47-53`:** Writes `repaired_tables.rs` / `repaired_gzip.rs` shorthand without the `repairs/` subdirectory (`research/w5_candidate/src/repairs/...`).
4. **Already-documented `EndToEnd` gaps:** `replayChunks6AAux` gates `directSuffixDecode` on `isAllBytesB φ`, `EndToEnd.lean:1338` uses total `traceBack` rather than `traceBackChecked`, and `EndToEnd.lean:785,1346` uses `runRing` rather than `runRingItems` (all accurately recorded in `ALGORITHM-ASSUMPTIONS-AUDIT.md` Category I #8–#9).

## Verification Summary

1. **Scope, pins, and hygiene — PASS**
   - `git diff --name-only a7032405..5a85fca8` touches only `lean/Upigz/{BitDecoder,CostSemantics,EndToEnd,Huffman}.lean`, `lean/lakefile.lean`, `research/lean_distillation/{ALGORITHM-ASSUMPTIONS-AUDIT.md,AuditEnv.lean,rfc_diff_vectors.json,rfc_diff_vectors.py}`, and `research/semantics_check/src/{dynamic_rfc,lib,main}.rs`.
   - Zero edits to `src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`, `research/qualification/`, `research/cost_model/`, or `lean/Zip/Spec/LZ77.lean` (SHA-256 `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196`, unchanged).
   - `lean/lakefile.lean`: global `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false`.
   - Zero code occurrences of `sorry`, `admit`, `native_decide`, `bv_decide`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, `opaque`, AI attribution, or local home paths.
   - All 4 commits (`c7815fb`, `9b7afc0`, `d63fbd1`, `5a85fca`) authored and committed by `Louis Maddox <louismmx@gmail.com>`.

2. **Independent clean first-party Lean rebuild — PASS**
   - Cleared `lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*` and ran `lake --dir lean build Zip Upigz`.
   - Exit `0`, `Build completed successfully (548 jobs).`, `0` errors, `0` warnings.
   - Recorded wall-clock rebuild: `48,021 ms`. Empirical per-module heartbeat ceilings: `Upigz.BitDecoder <= 50,000`, `Upigz.Composition <= 10,000`, all other 10 modules `<= 5,000`.

3. **Independent census, axiom, and signature reproduction — PASS**
   - `python3 research/lean_distillation/audit.py --repo-root .` matched `rfc_complete_census.json` byte-for-byte.
   - `AuditEnv.lean` reported `AUDIT[rfc_complete] theorems=428 def_ind_like=371 bad_axioms=0`, matching `rfc_complete_axioms.txt` and `rfc_complete_signatures.json` byte-for-byte.
   - `rfc_complete_signature_diff.txt`: `551` (`319` theorems) → `799` (`428` theorems); `0` missing, `0` kind mismatches, `551/551` exact string matches, `0` type-string diffs, `0` retained axiom changes, `248` newly added public entries.

4. **Deep mathematical & RFC 1951/1952 scrutiny — PASS**
   - `Upigz.Huffman`: Kraft step check, RFC 1951 §3.2.7 `validateLens`, canonical codeword construction, non-vacuous `buildHuffTable_prefix_free`, `decodeHuff_encodeCode`, and negative/boundary theorems verified sound.
   - `Upigz.BitDecoder`: exact `clOrder`, `decodeCodeLengthsLoop` repeat codes `16/17/18` across `hlit | hdist` boundary, rep-16-at-start & overflow rejections, `hlit ≤ 286` / `hdist ≤ 30`, `decodeDynamicBody` invariants, `decodeDeflateBlockStep` (`0,1,2` valid, `3` rejected), `verifyGzipFHCRC` CRC-16 check, `rfc1952MemberDecoder_exact_consumption`, Python-verified `vectorMember1..3` (`b"Hi"`, `b"ababa"`, `b"cdcdc"`, `FHCRC = 0xc990`), `three_member_gzip_vector`, and all 5 negative rejection vectors (`decide +kernel`, zero `Lean.ofReduceBool`).
   - `Upigz.EndToEnd`: `selectW5Dispatch` matches `cc8d2643:research/w5_candidate/src/lib.rs:174-190,371-383` verbatim; reconciled thresholds `w3RewindAt = 97982` and `w5HTRewindAt = 196286` match W3/W5 with `LIN_OUT_MARGIN = 322`; `decodeMemberChunks_eq_decodeDeflateStream` holds for arbitrary poisoned `cs`; `replayChunksWithMode` genuinely executes each dispatch path; `decodeMemberSpeculative_windowMap_and_backwardPhi` connects chunks to `BackwardPhi.traceBack`, `WindowMap` `List.prod`, and `runRing`.
   - `Upigz.CostSemantics`: checkpointed cleanly (18 original CFAR theorems + 9 bridge/stride theorems, standard axioms only).
   - `ALGORITHM-ASSUMPTIONS-AUDIT.md`: spot-checked Rust line citations in `src/fast.rs`, `src/inflate.rs`, `src/main.rs`, `src/par.rs`, W3 `ca4c8a7c`, W5 `9104fcea`/`cc8d2643` all match; clear Category I vs Category II separation without overclaiming.

5. **Differential Rust & Python verification — PASS**
   - `cargo test --release --manifest-path research/semantics_check/Cargo.toml`: `20 passed; 0 failed`, `0` warnings.
   - `cargo run --release --manifest-path research/semantics_check/Cargo.toml`: `semantics_check: ALL CHECKS PASSED`, `strengthened: ALL CHECKS PASSED`, `dynamic_rfc: ALL CHECKS PASSED`, `0` warnings.
   - `python3 research/lean_distillation/rfc_diff_vectors.py` (output redirected to `/tmp` for comparison): exit `0`, `56` total (`28/28` valid exact match, `28/28` adversarial rejected by Lean and all 6 dispatch modes, `336/336` dispatch parity, `5` documented Python `gzip`/`zlib` strictness differences); JSON matched `rfc_diff_vectors.json` identically excluding `lean_eval_seconds` (`16.54s` vs `16.43s`).

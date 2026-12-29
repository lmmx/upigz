# Lean gap closure: independent RFC specification, concrete scheduled pipeline, and Split-Direct 2T wiring

27 December 2026. Readback of the completed gap-closure pass on `research/lean-proof-distillation`, pinned to exact remote commit [`4dfd68a0dc10f4bbccb0b12c1a9bbd4ea0f7f360`](https://github.com/lmmx/upigz/commit/4dfd68a0dc10f4bbccb0b12c1a9bbd4ea0f7f360) (audited code and receipts commit [`290962c79fab11b4c411d28f6f4864229be08cf4`](https://github.com/lmmx/upigz/commit/290962c79fab11b4c411d28f6f4864229be08cf4); prior compositional baseline `4b6a97c`). No production Rust files, Cargo manifests, frozen qualification artifacts, cost models, CI workflows, or vendored `lean-zip` specification files were modified.

Companion receipts and audit reports live in [`docs/journal/2026-12-27-lean-gap-closure/`](2026-12-27-lean-gap-closure/).

## 1. Pins, toolchain, and tranche history

| Item | Value |
|---|---|
| Research branch tip (reviewed + dependency spine) | `research/lean-proof-distillation@4dfd68a0dc10f4bbccb0b12c1a9bbd4ea0f7f360` |
| Audited code & receipts commit | `290962c79fab11b4c411d28f6f4864229be08cf4` |
| Prior baseline | `4b6a97c` (17 modules, 1,042 elaborated declarations) |
| Earlier RFC-complete baseline | `rfc_complete_signatures.json` (799 elaborated declarations) |
| Lean toolchain | `leanprover/lean4:v4.35.0-rc2` |
| Global compiler settings (`lean/lakefile.lean`) | `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false` |
| Vendored `lean/Zip/Spec/LZ77.lean` SHA-256 | `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` (unchanged) |

Tranche chain on `research/lean-proof-distillation`:

1. `868129a8cf8d91be0a2bd915bfe82738744752d3` — Exposed 9 formerly-private `EndToEnd.lean` lemmas and registered `Upigz.IndependentSpec` and `Upigz.ScheduledDecode` in `lean/lakefile.lean` and `AuditEnv.lean`.
2. `9380c58fbd7c51b1dcd1e60d4197d24b34ebd5c4` — Wired concrete 4 KiB checkpoint extraction, `isAllBytesB`, `directSuffixDecode`, and `crcCombine` threading (with bounded-ring fallback) into `EndToEnd.replayTypedBlocksSplit2T` (signature preserved); added `ringSync_tailN_append_of_full`, `replayTypedBlocksSplit2T_matches_pipelined_and_barrier`, and `split2T_checkpoint_extinction_kernel`; corrected stale docstrings in `EndToEnd.lean` and `MultiMemberPlan.lean`.
3. `d8341df11ff72edc13713e13e3dee4c9446b1ea3` — Added `lean/Upigz/IndependentSpec.lean` (2,442 lines, 540 jobs, 0 errors, 0 warnings).
4. `9116d154cc4ea63f70650f819c776157fc79b095` — Added `lean/Upigz/ScheduledDecode.lean` (1,221 lines, 555 jobs, 0 errors, 0 warnings).
5. `23c1208af452c7d0fff4ce53e216a31714b640dc` — Extended `rfc_diff_vectors.py` / `rfc_diff_vectors.json` (schema v3), extended `research/semantics_check/src/compositional.rs` + `src/main.rs`, and updated `ALGORITHM-ASSUMPTIONS-AUDIT.md` to all 19 modules.
6. `290962c79fab11b4c411d28f6f4864229be08cf4` — Recorded clean rebuild, 19-module heartbeat sweep, `gapclosure_census.json`, `gapclosure_axioms.txt`, `gapclosure_signatures.json`, `gapclosure_timings.txt`, and `gapclosure_semantics_check.txt`.
7. `4dfd68a0dc10f4bbccb0b12c1a9bbd4ea0f7f360` — Recorded verbatim independent adversarial review (`GAP-CLOSURE-ADVERSARIAL-REVIEW.md`) and `gapclosure_spine.json`.

## 2. Before / after census and signature stability

Source counts are from [`audit.py`](2026-12-27-lean-gap-closure/audit.py) / [`gapclosure_census.json`](2026-12-27-lean-gap-closure/gapclosure_census.json); elaborated counts and axiom audits are from [`gapclosure_axioms.txt`](2026-12-27-lean-gap-closure/gapclosure_axioms.txt), [`gapclosure_signatures.json`](2026-12-27-lean-gap-closure/gapclosure_signatures.json), and [`gapclosure_spine.json`](2026-12-27-lean-gap-closure/gapclosure_spine.json).

| Metric | Baseline (`4b6a97c`) | Gap-closure (`290962c` / `4dfd68a`) |
|---|---:|---:|
| `lean/Upigz/` modules | 17 | 19 |
| Total lines | 19,468 | 23,430 |
| Code lines | — | 20,255 |
| Source theorems (public / private / total) | 517 / 236 / 753 | 584 / 252 / 836 |
| Definition-like declarations (source) | — | 368 |
| Distinct direct Mathlib imports | 5 | 5 |
| Elaborated declarations (`AuditEnv.lean`) | 1,042 | 1,151 |
| Elaborated theorems (`AuditEnv.lean`) | 556 | 626 |
| Elaborated def/inductive-like (`AuditEnv.lean`) | 486 | 525 |
| Forbidden / custom axioms (`bad_axioms`) | 0 | 0 |
| Forbidden Lean tokens on code lines | 0 | 0 |
| Clean rebuild (`Zip Upigz`, 555 jobs) | — | `90.800s` (0 errors, 0 warnings) |
| Max module heartbeat tier (budget `200000`) | — | `<= 50000` (all 19/19 modules) |

Signature and axiom preservation checks:

- Against `compositional_signatures.json` (`1,042` declarations) and `compositional_axioms.txt` (`556` theorems): `missing=0`, `kind_mismatch=0`, `type_changed=0`, `retained_axiom_deltas=0`.
- Against `rfc_complete_signatures.json` (`799` declarations) and `rfc_complete_axioms.txt` (`428` theorems): `missing=0`, `kind_mismatch=0`, `type_changed=0`, `retained_axiom_deltas=0`.
- Heartbeat sweep ([`gapclosure_timings.txt`](2026-12-27-lean-gap-closure/gapclosure_timings.txt)): `BitDecoder`, `BoundaryDiscovery`, and `IndependentSpec` pass at `<= 50000`; `Composition`, `RingReplay`, and `ScheduledDecode` pass at `<= 10000`; the remaining 13 modules (including `EndToEnd`) pass at `<= 5000`.
- Diff scope (`4b6a97c..4dfd68a`): zero touches under `src/`, `Cargo.*`, `build.rs`, `csrc/`, `bench/`, `research/qualification/`, `research/cost_model/`, `lean/Upigz/CostSemantics.lean`, or `lean/Zip/Spec/LZ77.lean`.

## 3. What this pass closed (Layer 1)

1. **Real `Split-Direct 2T` checkpoint, extinction, and `directSuffixDecode` wiring (`lean/Upigz/EndToEnd.lean`):**
   - `replayTypedBlocksSplit2T` (exact signature retained) now runs `extractChunkWindowMap4K?`, checks `isAllBytesB`, and calls `directSuffixDecode` on both middle `(btA, cA)` and suffix `rest`, threading `crcP/szP/crcA/szA` via `crcCombine` and `(sz + len) % isizeMod`, and falling back to bounded-ring replay when extinction/window preconditions do not hold.
   - Proved in `replayTypedBlocksSplit2T_eq_resolveLZ77` and `replayTypedBlocksSplit2T_matches_pipelined_and_barrier`, with small-window kernel witness `split2T_checkpoint_extinction_kernel`.
2. **Independent fuel-free relational RFC 1951/1952 specification (`lean/Upigz/IndependentSpec.lean`):**
   - Defines flat bit-slice semantics (`bytesToBits`, `TakesBits`, `lsbVal`, `msbVal`), direct Kraft sum (`kraftWeightedSum`, `kraftCheck_iff_kraftWeightedSum`), declarative Huffman prefix-match relation (`HuffCodeRel`, `decodeHuff_iff_HuffCodeRel`), closed-form canonical fixed tables (`fixedLitLenEntries`, `fixedDistEntries`), verbatim RFC 1951 §3.2.5 length/distance tables (`rfcLengthTable`, `rfcDistTable`), and fuel-free inductive grammar relations (`StoredBlockRel`, `HuffBodyRel`, `FixedBlockRel`, `ValidLensRel`, `CodeLengthsRel`, `DynamicHeaderRel`, `DynamicBlockRel`, `DeflateBlockRel`, `DeflateStreamRel`, `GzipHeaderRel`, `GzipMemberRel`, `GzipStreamRel`).
   - Proves bidirectional `↔` equivalences (`decodeGzipMemberOne_iff_GzipMemberRel`, `decodeAllMembers_iff_GzipStreamRel`), determinism (`GzipMemberRel_deterministic`), exact consumption (`GzipMemberRel_exact_consumption`), and multi-member concatenation (`GzipStreamRel_concat_members`).
3. **Concrete non-oracle scheduled pipeline & real trailer publication (`lean/Upigz/ScheduledDecode.lean`):**
   - Replaces abstract `PipeConfig.chunks` oracle assumptions with per-chunk segmentizers across all 6 dispatch paths (`replayBlocksToSegments`, `replayBlocks6AToSegments`, `replayBlocksSplit2TToSegments`, `replayTypedBlocksToSegments`, `replayTypedBlocksToSegments_flatten`, `replayBlocksSplit2TToSegments_len3`) and concrete `memberPipeChunks` / `memberPipeConfig`.
   - `finalizeScheduledMember` checks `st.failed == false`, `st.foldedCrc == wantCrc`, and `st.foldedIsize == wantSize` directly against the parsed gzip trailer and returns `st.published.flatten`.
   - Proves schedule independence (`scheduledMember_terminal_eq_rfc1952`, `scheduledMember_terminal_iff_independentSpec`), fair termination with `inFlightCount ≤ cap` (`scheduledMember_terminates_fair`), `Split-Direct 2T` alignment (`scheduledMember_split2T_matches_pipelined_and_barrier`), computable out-of-order execution (`schedStep`, `runPipeLoop`, `runPipeToTerminal`, `decodeMemberScheduled`, `decodeStreamScheduled`), W5 dispatch at `cap = threads + 2` (`selectW5Dispatch_scheduled_eq_rfc1952`), multi-member composition and CRC/ISIZE publication (`scheduled_multimember_composition_and_publication`), and the unified bundle `gap_closure_unified_theorem`.
   - Adds kernel witnesses `inWindowFakeHeaderMember_hits_scanner` (56-byte stored member whose embedded `vectorMember1` at byte offset `23 ≥ scanStart = 18` actively hits `findNextHeaderCandidate` and `probeHeaderCandidate`) and `scheduled_vectors_kernel`.

## 4. Differential validation (`rfc_diff_vectors.json` schema v3 & Rust `semantics_check`)

- **Lean `#eval` + Python stdlib ([`rfc_diff_vectors.json`](2026-12-27-lean-gap-closure/rfc_diff_vectors.json), `59.78s`):**
  - `77` total vectors (`59` base [`28` valid + `31` adversarial] + `18` large/compositional valid); `46` valid, `0` valid mismatches.
  - `31/31` adversarial vectors rejected by Lean reference and all 6 speculative dispatch paths; `9/9` heavily poisoned adversarial vectors (13 poisoned offsets: `[1, 3, 5, 13, 18, 19, 23, 31, 64, 127, 255, 999, 99999]`) rejected across all 6 speculative paths, all 4 compositional paths, and `decodePlannedStream`.
  - Speculative dispatch parity `456/456`; compositional dispatch parity `68/68`; `decodePlannedStream` `17/17`; fake-header wire probes `3/3` (offsets `15`, `140`, and in-window `23 ≥ 18`); bounded-ring replay `14/14` at `w3RewindAt = 97982` and `14/14` at `w5HTRewindAt = 196286`; 4 KiB checkpoint encoder `14/14` base checks (max gap `4128 ≤ 4354`); checkpoint window extraction `2/2`; tail traceback `1/1`; counterexamples `6/6`.
  - **`ScheduledDecode.decodeStreamScheduled`** across 4 core paths (`direct1T`, `w3M3aTokenRing`, `w5HighThread6A`, `w5SplitDirect2T`) × `cap ∈ {1, 2, 4}`: `7/7` streams (`84/84` path×cap checks, covering 4 valid multi-member/fake-header streams including `multimember_6_mixed_fhcrc_fakehdr` plus 3 corrupted/truncated member-2 streams).
  - **`EXT34K` (`large_3block_rle_34k_extinction`)**: `PASS` (`33,750` B uncompressed across 3 genuine dynamic blocks `[2, 2, 2]`, block 0 = `33,024` B `> 32 KiB`, block 1 uses `dist=32768` and overlap `dist=10`, block 2 uses `dist=413` and `dist=1000`); `9` checkpoints with max gap `4128 ≤ 4354`; `φP` all-bytes `true`, `directSuffixDecode cA` `true`, `decodeMemberScheduled 4 _ .w5SplitDirect2T` `true`.
  - `8` explicit `zlib`/`gzip` vs Lean strictness deltas remain documented (never hidden): `adv_bad_fhcrc`, `adv_reserved_flg_0x{20,40,80}`, `adv_trailing_garbage`, and `adv_mm_{truncated,bad_crc,bad_isize}_member2`.
- **Rust `semantics_check` ([`gapclosure_semantics_check.txt`](2026-12-27-lean-gap-closure/gapclosure_semantics_check.txt)):**
  - `6/6` library unit tests + `20/20` binary unit tests passed, 0 warnings, all 5 suites `ALL CHECKS PASSED`.
  - Validates a `67,126`-byte 3-block dynamic extinction stream (`phi_p` and `phi_a` both all-bytes, `direct_suffix_decode`, `Split-Direct 2T`, `6A`), in-window fake header at byte `23 ≥ 18`, and concrete non-oracle `ScheduledDecode` (`18` valid + `12` malformed runs across `cap ∈ {1, 2, 4}`).
- **Audit table consistency:** `19/19` module rows in [`ALGORITHM-ASSUMPTIONS-AUDIT.md`](2026-12-27-lean-gap-closure/ALGORITHM-ASSUMPTIONS-AUDIT.md) match `gapclosure_census.json`, and `21/21` differential metrics match `rfc_diff_vectors.json`.

## 5. Independent adversarial non-vacuity review

A fresh read-only auditor reviewed `290962c79fab11b4c411d28f6f4864229be08cf4` using independent signature/axiom comparisons and standalone Lean `#print axioms` / `#eval` / kernel probes (including forged-state `finalizeScheduledMember` tests and 33 KiB / 66 KiB dual-extinction `replayTypedBlocksSplit2T` probes). Full verbatim report: [`GAP-CLOSURE-ADVERSARIAL-REVIEW.md`](2026-12-27-lean-gap-closure/GAP-CLOSURE-ADVERSARIAL-REVIEW.md).

- **Verdict:** `PASS WITH NOTES`
- **Blocking / Major findings:** `0`
- **Minor findings (`6`, precision notes only):**
  1. `ScheduledDecode.lean:22-23` docstring overclaims zero `Classical.choice` across all 4 functions: `schedStep`, `runPipeLoop`, `runPipeToTerminal`, `schedStep_sound`, `replayTypedBlocksToSegments`, and `replayBlocksSplit2TToSegments` depend only on `[propext, Quot.sound]`, whereas `decodeMemberScheduled`, `decodeStreamScheduled`, `finalizeScheduledMember`, `memberPipeChunks`, `memberTrailerOf`, and `runPipeToTerminal_spec` pull in `Classical.choice` transitively via `BitDecoder.skipNullTerminated` / `BitDecoder.decodeDeflateStream`.
  2. `EndToEnd.split2T_checkpoint_extinction_kernel` operates at small window `n = 8`, calls `directSuffixDecode` directly rather than `replayTypedBlocksSplit2T`, and gates only `cP` on `extractChunkWindowMap4K? 8 cP`. Full `window = 32768` `replayTypedBlocksSplit2T` behavior is covered by `EXT34K` and the auditor's independent 33 KiB / 66 KiB probes.
  3. `ScheduledDecode.memberPipeChunks` materializes concrete decoded segments upfront before feeding `PipeConfig.chunks`; `PipeStep.completeReplay` transitions already-decoded byte segments from `replayQueue` to `writeMap` rather than interleaving LZ77 execution inside `PipeStep`.
  4. In `IndependentSpec.lean`, beyond `ReadPrecodeLensRel` (already documented), `GzipHeaderRel` reuses `BitDecoder.skipNullTerminated`, `BitDecoder.readU16LE`, and `StreamIntegrity.crc32`; `GzipMemberRel` reuses `Deflate.Spec.resolveLZ77` and `StreamIntegrity.parseTrailer`; and `fixedLitLenEntries`/`fixedDistEntries`/`DynamicHeaderRel` reuse `Huffman.buildCanonicalEntries` (all non-circular relative to the bit-decoder loop). Also `GzipHeaderRel` checks `flg &&& 0xE0/0x04/0x08/0x10` as `UInt8` and `flg.toNat &&& 2` as `Nat`.
  5. `EndToEnd.lean` header lines 36–45 do not mention the upgraded `replayTypedBlocksSplit2T` wiring (documented directly above the definition at lines 2453–2466 and in `ALGORITHM-ASSUMPTIONS-AUDIT.md`).
  6. `gapclosure_signatures.json` records `name`/`kind`/`module`/`type` without an `axioms` field; axiom stability (`retained_axiom_deltas=0`) is checked against the companion `*_axioms.txt` files. `gapclosure_spine.json` was untracked at `290962c` and committed in `4dfd68a`.

## 6. Honest remaining assumptions and layer boundaries

- **Four layers remain distinct:** Layer 1 checked Lean reference semantics (`lean/Upigz/`, `lean/Zip/Spec/LZ77.lean`) ≠ Layer 2 Rust implementation/concurrency refinement (`src/`, W3, W5) ≠ Layer 3 integer `CostOps` algebra (`CostSemantics.lean`) ≠ Layer 4 empirical CFAR projectors and i9-10900K measurements (`research/cost_model/`).
- **External unvendored `lean-zip` `Deflate.Spec.decode.go`:** Not present in `lean/Zip/Spec/LZ77.lean`; `IndependentSpec.lean` establishes equivalence to an *internal* fuel-free declarative/relational RFC 1951/1952 specification, not to an external unvendored bit decoder.
- **Fair scheduling:** `scheduledMember_terminates_fair` requires an explicit fair scheduler (`sched`) making progress on non-terminal states; no OS starvation guarantee is claimed.
- **Upfront segmentization & minor internal helpers:** See Minor findings #3 and #4 above; `replayChunkTokenRing` retains a legacy fallback for `¬ distsWithinB window c` (unreachable for valid RFC 1951 streams); `decodeMemberSpeculative_windowMap_and_backwardPhi` still references total `BackwardPhi.traceBack`.
- **RFC validity vs rejection policy:** `MTIME`/`XFL`/`OS` are ignored on decode; unused padding bits before `(endBit + 7) / 8` are unconstrained; shipped `src/main.rs` skips `FHCRC` and reserved-flag checks; shipped `src/fast.rs` / `src/inflate.rs` decode paths accept multi-symbol incomplete trees via `build_slow` while `dynamic_header_strict` rejects valid single-symbol len-1 / empty-dist trees; W3 fresh-HT member-`k ≥ 1` header checks rely on `m3a::gzip::parse_header`.
- **Heuristic completeness & FP-density bounds:** Explicitly unclaimed and disproved by the 3 `BoundaryDiscovery` counterexamples.

## 7. Reproducible verification commands

On `research/lean-proof-distillation@4dfd68a0dc10f4bbccb0b12c1a9bbd4ea0f7f360`:

```bash
rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*
lake --dir lean build Zip Upigz
UPIGZ_AUDIT_OUT=research/lean_distillation UPIGZ_AUDIT_PREFIX=gapclosure \
  lake --dir lean env lean research/lean_distillation/AuditEnv.lean
python3 research/lean_distillation/audit.py --repo-root . > /tmp/gapclosure_census.json
python3 research/lean_distillation/rfc_diff_vectors.py
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo test --release --manifest-path research/semantics_check/Cargo.toml
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo run --release --manifest-path research/semantics_check/Cargo.toml
sha256sum lean/Zip/Spec/LZ77.lean
```

# Adversarial Non-Vacuity Review — Gap-Closure Formalization (`290962c`)

**Verdict:** `PASS WITH NOTES`

Independent, strictly read-only adversarial audit of `lmmx/upigz` branch `research/lean-proof-distillation` at exact commit `290962c79fab11b4c411d28f6f4864229be08cf4` (compared against baseline `4b6a97c`). No files inside the repository were modified, created, deleted, staged, committed, or pushed.

- **Blocking / Major findings:** `0`
- **Minor findings:** `6` (exact docstring/scope precision notes; zero soundness, vacuity, circularity, oracle-smuggling, discarded-CRC, axiom, or signature-regression defects)
- **Notes:** `2`

---

## 1. Summary Verdict & Scope

Reviewed targets:
1. `lean/Upigz/IndependentSpec.lean` (flat bit-stream model, `kraftWeightedSum`, `HuffCodeRel`, canonical fixed tables, verbatim RFC length/distance tables, fuel-free inductive grammar relations, bidirectional `↔` theorems, determinism, exact consumption, multi-member concatenation).
2. `lean/Upigz/ScheduledDecode.lean` (concrete per-chunk segmentizers across all 6 dispatch paths, `memberPipeChunks`, `memberPipeConfig`, `memberTrailerOf`, `finalizeScheduledMember`, schedule independence, fair termination, `Split-Direct 2T` alignment, computable executor `schedStep` / `runPipeToTerminal` / `decodeMemberScheduled` / `decodeStreamScheduled`, W5 dispatch, multi-member composition, kernel witnesses `inWindowFakeHeaderMember_hits_scanner` and `scheduled_vectors_kernel`).
3. `lean/Upigz/EndToEnd.lean` (`replayTypedBlocksSplit2T`, `replayTypedBlocksSplit2T_eq_resolveLZ77`, `replayTypedBlocksSplit2T_matches_pipelined_and_barrier`, `split2T_checkpoint_extinction_kernel`, header & function docstrings) and `lean/Upigz/MultiMemberPlan.lean` (`embedded_fake_header_reconciled_vector` docstring).
4. Receipts & tooling (`gapclosure_signatures.json`, `compositional_signatures.json`, `rfc_complete_signatures.json`, `gapclosure_axioms.txt`, `compositional_axioms.txt`, `rfc_complete_axioms.txt`, `gapclosure_timings.txt`, `gapclosure_census.json`, `rfc_diff_vectors.json`, `rfc_diff_vectors.py`, `ALGORITHM-ASSUMPTIONS-AUDIT.md`, `research/semantics_check/src/compositional.rs`), `lean/Zip/Spec/LZ77.lean` hash, forbidden Lean tokens, and independent Lean `#print axioms` / `#eval` / kernel probes in `/tmp/upigz-adv-audit/`.

Every core soundness, anti-circularity, non-vacuity, signature-stability, axiom-footprint, and receipt-consistency claim holds. The `PASS WITH NOTES` verdict reflects six minor precision gaps (primarily a `Classical.choice` docstring overclaim in `ScheduledDecode.lean` and the small-window scope of `split2T_checkpoint_extinction_kernel`).

---

## 2. Findings by Severity

### `BLOCKING`
None.

### `MAJOR`
None.

### `MINOR`

1. **Docstring overclaim on `Classical.choice` in `lean/Upigz/ScheduledDecode.lean:22-23`.**
   - The module docstring states: *"Computable out-of-order bounded-queue executor (`schedStep`, `runPipeToTerminal`, `decodeMemberScheduled`, `decodeStreamScheduled`) with zero `Classical.choice`."*
   - Independent `#print axioms` verification shows:
     - `schedStep`, `runPipeLoop`, `runPipeToTerminal`, `schedStep_sound`, `replayTypedBlocksToSegments`, and `replayBlocksSplit2TToSegments` depend only on `[propext, Quot.sound]` (genuinely zero `Classical.choice`).
     - `decodeMemberScheduled`, `decodeStreamScheduled`, `finalizeScheduledMember`, `memberPipeChunks`, and `memberTrailerOf` depend on `[propext, Classical.choice, Quot.sound]` — pulled in transitively via `BitDecoder.skipNullTerminated` (inside `parseGzipHeader`) and `BitDecoder.decodeDeflateStream` (inside `planAndDecodeTypedMember`). `runPipeToTerminal_spec` also depends on `[propext, Classical.choice, Quot.sound]`.
   - All of these functions remain computable Lean definitions; only the "zero `Classical.choice`" claim is inaccurate when applied beyond `schedStep`/`runPipeLoop`/`runPipeToTerminal`.

2. **Scope of `EndToEnd.split2T_checkpoint_extinction_kernel` (`lean/Upigz/EndToEnd.lean`).**
   - This kernel witness runs at small window `n = 8` (not `window = 32768`), invokes `directSuffixDecode` directly rather than `EndToEnd.replayTypedBlocksSplit2T`, and gates only `cP` through `extractChunkWindowMap4K? 8 cP` (`phiP_allBytes = some true`); `directSuffixDecode cB ringA` runs without checking `φA` (indeed `cA` emits only 4 bytes `< 8`, so `extractChunkWindowMap4K? 8 cA` yields `isAllBytesB = some false`).
   - This is not a soundness defect — the docstring accurately describes it as a small-window (`n = 8`) witness, and the full `window = 32768` `replayTypedBlocksSplit2T` path is verified both by `EXT34K` in `rfc_diff_vectors.py` and by our independent scratch probe on single-extinction 33 KiB and dual-extinction 66 KiB RLE streams. Still, the witness itself does not directly exercise `replayTypedBlocksSplit2T` or `φA` extinction.

3. **Upfront segment materialization in `ScheduledDecode.memberPipeChunks` (`lean/Upigz/ScheduledDecode.lean:528-546`).**
   - `memberPipeChunks` is concrete (zero oracle assumptions), and `finalizeScheduledMember` genuinely checks `st.foldedCrc` and `st.foldedIsize` against the trailer and publishes `st.published.flatten` (verified adversarially with forged-state probes).
   - However, `memberPipeChunks` runs `parseGzipHeader`, `planAndDecodeTypedMember`, and `replayTypedBlocksToSegments` upfront to populate `cfg.chunks : List (Option (List UInt8))`. Consequently, `PipeStep.completeReplay` transitions already-decoded byte segments from `replayQueue` to `writeMap` rather than executing LZ77 replay inside the interleaving step relation. The model therefore verifies credit bounding, out-of-order completion, in-order commit/publication, failure propagation, and incremental `crcCombine`/`isize` folding over concrete decoded segments, not concurrent LZ77 execution itself.

4. **Helper reuse in `lean/Upigz/IndependentSpec.lean` beyond `ReadPrecodeLensRel`.**
   - `ReadPrecodeLensRel` directly wraps `BitDecoder.readPrecodeLens` (honestly documented in `ALGORITHM-ASSUMPTIONS-AUDIT.md` Sections 5 & 7).
   - For full precision: `GzipHeaderRel` also reuses `BitDecoder.skipNullTerminated`, `BitDecoder.readU16LE`, and `StreamIntegrity.crc32`; `GzipMemberRel` reuses `Deflate.Spec.resolveLZ77` and `StreamIntegrity.parseTrailer`; and `fixedLitLenEntries`, `fixedDistEntries`, and `DynamicHeaderRel` reuse `Huffman.buildCanonicalEntries` (all non-circular relative to the bit decoder loop, since `TakesBits`, `lsbVal`, `msbVal`, `kraftWeightedSum`, `HuffCodeRel`, `rfcLengthTable`, `rfcDistTable`, and all inductive grammar relations are defined independently).
   - Minor style inconsistency in `GzipHeaderRel` (`IndependentSpec.lean:1218-1224`): checks `flg &&& 0xE0`, `0x04`, `0x08`, `0x10` as `UInt8` and `flg.toNat &&& 2` as `Nat` (mathematically equivalent since `2 < 256`).

5. **Minor staleness in `EndToEnd.lean` header docstring (lines 36–45).**
   - The module header summarizes `replayChunksWithMode` (still present at line 1221) without noting the upgraded `replayTypedBlocksSplit2T` checkpointed `extractChunkWindowMap4K?` + `directSuffixDecode` wiring (which is accurately documented directly above `replayTypedBlocksSplit2T` at lines 2453–2466 and in `ALGORITHM-ASSUMPTIONS-AUDIT.md`).

6. **Untracked working-tree file & signature JSON schema note.**
   - `git status --short` shows one untracked file: `research/lean_distillation/gapclosure_spine.json` (1,153 lines, not part of commit `290962c`).
   - `gapclosure_signatures.json` contains keys `['name', 'kind', 'module', 'type']` with no per-declaration `axioms` field; `retained_axiom_deltas=0` must be verified against the companion `*_axioms.txt` files (verified independently below with `retained_axiom_deltas=0`).

### `NOTE`

1. **`replayBlocksSplit2TToSegments` intermediate `crcA`/`szA` usage (`ScheduledDecode.lean:256-280`).**
   - In `stepA`, `crcA` and `szA` are genuinely computed via `crcCombine` and `(szP + aOut.length) % isizeMod` and passed into the fallback `replayBlocksOnBoundedRingGo ... ringA crcA szA rest`. On the segmentizer path, the returned `(crc, sz)` from `replayBlocksOnBoundedRingGo` is projected away via `.map Prod.fst` because `ParallelSchedule` recomputes `st.foldedCrc` and `st.foldedIsize` incrementally over the published triple `[pOut, aOut, bOut]`. In `EndToEnd.replayTypedBlocksSplit2T` (lines 2486–2518), `crcA`/`szA` are threaded directly into `stepB` and returned in `(pOut ++ aOut ++ bOut, crcFinal, szFinal)`.
2. **`inWindowFakeHeaderMember` structure & `MultiMemberPlan.embedded_fake_header_reconciled_vector` docstring correction.**
   - `inWindowFakeHeaderMember` is confirmed 56 bytes, with `vectorMember1` (25 bytes) appearing verbatim at byte offset `23 ≥ scanStart = 18`, genuinely triggering both `findNextHeaderCandidate ... 18 ... = some 23` and `(probeHeaderCandidate ... 23).isSome = true`.
   - `MultiMemberPlan.embedded_fake_header_reconciled_vector` docstring is now accurate: explicitly notes that byte `15` is skipped under `scanStart = max (bodyByte + 8) skipCandUpto = 18 > 15` even though `probeHeaderCandidate` triggers at byte `15`.

---

## 3. Exact Checks Independently Executed & Observed Outputs

| Check | Command / Method | Observed Output |
|---|---|---|
| Commit & branch | `git rev-parse HEAD`, `git branch --show-current`, `git status --short` | `290962c79fab11b4c411d28f6f4864229be08cf4`, `research/lean-proof-distillation`, clean except untracked `research/lean_distillation/gapclosure_spine.json` |
| Diff scope (`4b6a97c..290962c`) | `git diff --name-only 4b6a97c..290962c` | 16 files: `lean/Upigz/{EndToEnd,IndependentSpec,MultiMemberPlan,ScheduledDecode}.lean`, `lean/lakefile.lean`, `research/lean_distillation/{ALGORITHM-ASSUMPTIONS-AUDIT.md,AuditEnv.lean,gapclosure_axioms.txt,gapclosure_census.json,gapclosure_semantics_check.txt,gapclosure_signatures.json,gapclosure_timings.txt,rfc_diff_vectors.json,rfc_diff_vectors.py}`, `research/semantics_check/src/{compositional.rs,main.rs}`. **Zero forbidden paths touched.** |
| Vendored LZ77 hash | `sha256sum lean/Zip/Spec/LZ77.lean` | `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196` (exact match) |
| Forbidden Lean tokens | Comment- and string-stripped regex scan over all 19 `lean/Upigz/*.lean` + `lean/Zip/Spec/LZ77.lean` for `sorry`, `admit`, `native_decide`, `bv_decide`, `unsafe`, `partial`, `opaque`, `set_option maxHeartbeats`, `ofReduceBool`, `trustCompiler`, `^axiom\b` | `0` hits in `lean/Upigz/*.lean`; `0` hits in `lean/Zip/Spec/LZ77.lean` |
| Signature regressions | Python comparison on `name`, `kind`, `type` | `gap=1151`, `comp=1042`, `rfc=799`. `comp->gap`: `missing=0, kind_mismatch=0, type_changed=0`. `rfc->gap`: `missing=0, kind_mismatch=0, type_changed=0`. |
| Axiom footprint & deltas | Parsed all lines of `gapclosure_axioms.txt` and compared against `compositional_axioms.txt` & `rfc_complete_axioms.txt` | `parsed=626, bad_axioms=0` (only `propext`, `Quot.sound`, `Classical.choice`). `comp (556) -> gap (626)`: `missing=0, retained_axiom_deltas=0`. `rfc (428) -> gap (626)`: `missing=0, retained_axiom_deltas=0`. |
| Heartbeat sweep | Verified `gapclosure_timings.txt` | 19/19 modules `<= 50000` (max `50000` on `BitDecoder`, `BoundaryDiscovery`, `IndependentSpec`; `0` modules over `50000`, well under `200000`). Clean rebuild recorded `wall_seconds=90.800`, `jobs=555`. |
| Audit MD vs `gapclosure_census.json` | Exact regex comparison across all 19 module rows | `0` mismatches across 19/19 rows. Summary totals verified: `modules=19`, `total_lines=23430`, `code_lines=20255`, `theorems_public=584`, `theorems_private=252`, `theorems_total=836`, `def_like=368`, `distinct_mathlib_import_count=5`. |
| Audit MD vs `rfc_diff_vectors.json` | Exact substring verification for 21 key metrics | `21/21` exact matches (77 total / 59 base / 18 large+comp, 46 valid / 0 mismatches, 31 adversarial, 456/456 dispatch, 68/68 compositional, 17/17 planned, 3/3 probes, 14/14 W3 ring, 14/14 W5HT ring, 14/14 4K checkpoints max gap `4128 ≤ 4354`, 2/2 window extract, 1/1 tail traceback, 7/7 scheduled = 84/84 path×cap, 6/6 counterexamples, EXT34K 9 checkpoints max gap `4128 ≤ 4354`, `59.78s` Lean eval, 8 strictness notes). |
| Rust `semantics_check` log | Read `gapclosure_semantics_check.txt` + diffed `research/semantics_check/src/compositional.rs` | `6/6` + `20/20` unit tests passed; `gc_extinction_67k_cases=1`, `gc_in_window_fake_hdr_cases=1`, `gc_scheduled_member_cases=18`, `gc_scheduled_malformed_cases=12`, `compositional: ALL CHECKS PASSED`. |
| Independent Lean probe (`AdvProbe.lean`) | `lake --dir lean env lean /tmp/upigz-adv-audit/AdvProbe.lean` | `real_st_failed=false published_eq=true crc_eq=true isize_eq=true good_ok=true`; `forged_bad_crc_rejected=true`; `forged_bad_isize_rejected=true`; `forged_pub_returned=true` (`some ([99, 100], [])`); `corrupt_trailer_rejected=true`; `failed_flag_rejected=true`; `bad_tr_stream_cfg_failed=false finalize_none=true`; `inWindowFakeHeaderMember_len=56`, `fake_slice_at_23_eq_vec1=true`, `findNextHeaderCandidate_23=(some 23)`, `embedded_fake_slice_at_15_eq_vec1=true`; kernel proofs `adv_gzipMemberRel_rejects_bad_crc`, `adv_gzipMemberRel_accepts_inwin`, `adv_gzipMemberRel_rejects_bad_fhcrc` all typechecked with `[propext, Classical.choice, Quot.sound]`. |
| Independent Lean probe (`AdvProbe4.lean`) | `lake --dir lean env lean /tmp/upigz-adv-audit/AdvProbe4.lean` | Pinpointed `Classical.choice` sources: `verifyGzipFHCRC` `[propext, Quot.sound]`, `readU16LE` `[propext]`, `crc32` `[propext, Quot.sound]`, `replayTypedBlocksToSegments` `[propext, Quot.sound]`, `replayBlocksSplit2TToSegments` `[propext, Quot.sound]`, `skipNullTerminated` `[propext, Classical.choice, Quot.sound]`, `decodeDeflateStream` `[propext, Classical.choice, Quot.sound]`, `planAndDecodeTypedMember` `[propext, Classical.choice, Quot.sound]`. Verified `reserved_flg_0x20_none=true`, `truncated_fextra_none=true`, `bad_flg_member_none=true`, `kraft_valid_pre=128 (2^7=128)`, `kraft_over_pre=160`. |
| Independent Lean probe (`AdvProbe5.lean`) | `lake --dir lean env lean /tmp/upigz-adv-audit/AdvProbe5.lean` | 33,024-byte (`> 32 KiB`) RLE block 0 + `dist=32768` block 1 + `dist=5` block 2: `dsA=(some [65, 65, 66, 66, 66, 66, 66, 66, 66, 66, 66])` matching `(p0.drop 256).take 10`, `phiP_allBytes=(some true)`, `res2T_eq_ref=true`, `seg2T_flatten_eq_ref=true`, `seg2T_lens=(some [33024, 11, 6])`. Dual-extinction 66 KiB stream (both block 0 and block 1 = 33,024 B): `both_ext_phiP=(some true) phiA=(some true) res2T_eq_ref=true`. |

---

## 4. Non-Vacuity & Anti-Circularity Assessment per Module

- **`lean/Upigz/IndependentSpec.lean` — PASS (with minor note on helper reuse):**
  - `bytesToBits`, `TakesBits`, `lsbVal`, and `msbVal` define flat bit-slice semantics structurally independent of byte-indexed bit-shifting in `readBit`/`readBitsLSB`/`readBitsMSB`.
  - `kraftWeightedSum` computes `∑_{l > 0} 2^(maxBits - l)` directly rather than wrapping `kraftCheckLoop`.
  - `HuffCodeRel` is a declarative prefix-match relation against table entries, proved equivalent to `decodeHuff` via `decodeHuff_iff_HuffCodeRel` (non-circular).
  - `fixedLitLenEntries` and `fixedDistEntries` are characterized in closed form (`mem_fixedLitLenEntries_iff`, `mem_fixedDistEntries_iff`) and proved equivalent to `BitDecoder`'s hardcoded 7/8/9-bit and 5-bit decoders.
  - `rfcLengthTable` and `rfcDistTable` are verbatim RFC 1951 §3.2.5 lookup tables checked against `lengthBaseExtra`/`distBaseExtra` via `decide +kernel`.
  - `StoredBlockRel`, `HuffBodyRel`, `FixedBlockRel`, `CodeLengthsRel`, `DynamicHeaderRel`, `DynamicBlockRel`, `DeflateBlockRel`, `DeflateStreamRel`, and `GzipStreamRel` are fuel-free declarative/inductive relations; no circular self-wrapping except the explicitly documented `ReadPrecodeLensRel` (plus standard helper reuse noted in Minor #4).
  - `decodeGzipMemberOne_iff_GzipMemberRel` and `decodeAllMembers_iff_GzipStreamRel` are genuine bidirectional `↔` theorems yielding determinism (`GzipMemberRel_deterministic`), exact consumption (`GzipMemberRel_exact_consumption`), and multi-member concatenation (`GzipStreamRel_concat_members`).
  - No false claim of equivalence to unvendored external `lean-zip` `Deflate.Spec.decode.go` (explicitly disclaimed at lines 27–31).

- **`lean/Upigz/ScheduledDecode.lean` — PASS (with minor notes on `Classical.choice` docstring & upfront materialization):**
  - `replayBlocksToSegments`, `replayBlocks6AToSegments`, `replayBlocksSplit2TToSegments`, and `replayTypedBlocksToSegments` genuinely compute per-block byte segments across all 6 dispatch paths, proved flat-equal to `resolveLZ77` (`replayTypedBlocksToSegments_flatten`).
  - `finalizeScheduledMember` genuinely checks `st.failed == false`, `st.foldedCrc == wantCrc`, and `st.foldedIsize == wantSize`, and returns `st.published.flatten` (confirmed adversarially: flipping `st.foldedCrc` or `st.foldedIsize` yields `none`, replacing `st.published` with `[[99, 100]]` returns `[99, 100]`, corrupting trailer byte yields `none`).
  - `scheduledMember_terminal_eq_rfc1952`, `scheduledMember_terminal_iff_independentSpec`, `scheduledMember_terminates_fair` (with explicit fair-scheduler hypothesis `sched`/`hsched`), `scheduledMember_split2T_matches_pipelined_and_barrier`, `selectW5Dispatch_scheduled_eq_rfc1952` (`cap = threads + 2`), `scheduled_multimember_composition_and_publication`, and `gap_closure_unified_theorem` are all non-vacuous and soundly composed.
  - `schedStep`, `runPipeLoop`, `runPipeToTerminal`, and `schedStep_sound` are genuinely computable with zero `Classical.choice` (Minor #1 covers `decodeMemberScheduled`/`decodeStreamScheduled`/`finalizeScheduledMember`).
  - `inWindowFakeHeaderMember_hits_scanner` and `scheduled_vectors_kernel` are genuine non-vacuous kernel witnesses (`23 ≥ 18` hits both scanner and probe).

- **`lean/Upigz/EndToEnd.lean` — PASS (with minor notes on `split2T_checkpoint_extinction_kernel` & header docstring):**
  - `replayTypedBlocksSplit2T` genuinely executes `extractChunkWindowMap4K?` + `isAllBytesB` + `directSuffixDecode` on both middle `(btA, cA)` and suffix `rest`, threads `crcP`/`szP`/`crcA`/`szA` via `crcCombine` and `(sz + len) % isizeMod` (never discards CRCs), and falls back cleanly to `replayChunkOnBoundedRing` / `replayBlocksOnBoundedRingGo`.
  - `replayTypedBlocksSplit2T_eq_resolveLZ77` and `replayTypedBlocksSplit2T_matches_pipelined_and_barrier` genuinely connect the real `Split-Direct 2T` path to `resolveLZ77`, `runSplit2TPipelined`, and `runSplit2TBarrier`.
  - Our independent 33 KiB and 66 KiB RLE probes (`AdvProbe5.lean`) confirm both single-extinction (`φP = true`) and dual-extinction (`φP = true, φA = true`) execution match `resolveLZ77` + `crc32` + `isize`.

- **`lean/Upigz/MultiMemberPlan.lean` — PASS:**
  - `embedded_fake_header_reconciled_vector` docstring accurately discloses `scanStart = 18 > 15`.

---

## 5. Confirmed Honest Remaining Assumptions

All of the following remain explicitly and honestly documented in `ALGORITHM-ASSUMPTIONS-AUDIT.md` and module headers:

1. **4-Layer Separation:**
   - **Layer 1** (`lean/Upigz/`, `lean/Zip/Spec/LZ77.lean`): checked pure Lean reference semantics over `List UInt8`, `Nat`, `BitVec 32`.
   - **Layer 2** (Rust `src/`, W3 `ca4c8a7c`, W5 `9104fcea`/`cc8d2643`): no extraction or translation validation binds Rust SIMD/SWAR/AVX2 loops, two-level Huffman tables (`LB=11`, `DB=8`), `u64` refills, `IN_PAD`, `crc32fast`, `Vec` allocation/`Write` sinks, or weak-memory `AtomicUsize`/`Mutex`/`Condvar`/`std::thread::scope` to Layer 1.
   - **Layer 3** (`CostSemantics.lean`): abstract integer `CostOps` monoid counters only, not wall-clock cycles or cache misses.
   - **Layer 4** (`research/cost_model/`, i9-10900K): empirical thresholds (`W5_SPLIT_F_STAR = 0.61`, `W5_BYPASS_B2_BYTES = 1 MiB`) and hardware measurements outside Lean proofs.
2. **Fair-scheduling assumption:** `scheduledMember_terminates_fair` requires an explicit fair scheduler (`sched`) making progress on non-terminal states; no OS starvation guarantee is claimed.
3. **`ReadPrecodeLensRel`:** Delegates to `BitDecoder.readPrecodeLens` rather than inductively re-specifying the 19-entry `CL_ORDER` loop (plus the minor helper reuse documented in Minor #4).
4. **Unvendored external `lean-zip` `Deflate.Spec.decode.go`:** Not present in `lean/Zip/Spec/LZ77.lean`; `IndependentSpec.lean` proves equivalence to an *internal* declarative/relational specification only.
5. **RFC 1951/1952 validity vs rejection policy:** `MTIME`/`XFL`/`OS` ignored on decode, unused final partial-byte padding bits unconstrained before `(endBit + 7) / 8`, strict `FHCRC`/reserved-`FLG`/exact-EOF rejection documented against the 8 explicit Python `gzip`/`zlib` strictness deltas, and shipped `src/` gaps (`FHCRC` skipped, unchecked `HLIT`/`HDIST`, `build_slow` multi-symbol incomplete trees) accurately reconciled.
6. **Heuristic completeness & FP-density bounds:** Explicitly unclaimed and disproved by the 3 `BoundaryDiscovery` counterexamples.
7. **W3 fresh-HT member-`k` header check & disabled ablation flags:** Member `0` guarded by `repaired_gzip`, members `k ≥ 1` rely on `m3a::gzip::parse_header`; disabled flags (`L983_FIX`, `DIRECT_C0`, `W5DecoupledSpsc2t`, `Barrier`) remain outside the core dispatch claim.

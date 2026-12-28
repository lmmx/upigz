# Full RFC 1951/1952 algorithm closure and assumptions inventory

27 December 2026. Continuation from [Lean proof strengthening and Wave 5 integration](2026-12-27-lean-proof-strengthening.md) (`research/lean-proof-distillation@a703240559b90405a80c6962dffb4d073d589bff`). Per priority, this pass focused strictly on completing the concrete RFC 1951/1952 mathematical semantics, closing the end-to-end correctness theorem for the reviewed W3/W5 algorithms, and auditing every remaining abstract assumption. CFAR `CostSemantics.lean` was checkpointed as-is at Checkpoint 1 with no further cost-layer integration or calibration.

The fresh read-only independent audit returned **`VERDICT: PASS`** with zero blocking findings: all `551/551` public entries from `a7032405` are retained (`0` missing, `0` kind mismatches, `551/551` exact string matches, `0` type-string diffs, `0` retained axiom changes), `248` new public entries were added (`799` total, `428` elaborated theorems), zero disallowed axioms appear, clean 12-module rebuild passed in `48,021 ms` (`548` jobs, `0` errors, `0` warnings) within the global `200,000` heartbeat budget, `research/semantics_check` passed `20/20` release tests (`0` warnings), and `rfc_diff_vectors.py` verified `56/56` vectors (`28/28` valid exact match, `28/28` adversarial rejected, `336/336` Lean `#eval` dispatch parity).

No production decoder code (`src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`), frozen W3 qualification (`research/qualification/`), `research/cost_model/`, `ready/*` tags, or hardware dispatch was modified. Vendored `lean/Zip/Spec/LZ77.lean` is byte-identical.

## 1. Pins, checkpoints, and toolchain

| Item | Ref / Pin |
| --- | --- |
| Starting commit | `research/lean-proof-distillation` @ `a703240559b90405a80c6962dffb4d073d589bff` |
| W3 selected-path reference | `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` |
| W5 selected-path reference | `research/w5-adversarial-review` @ `9104fceae4ca4b6a89abc1483c50ba6c78941795` (auditing `cc8d264347bedfdbda8453a08cd823c16d9fecdf`) |
| CFAR checkpoint source *(paused after CP1)* | `research/cfar-perf-interface` @ `6b02c4ee8e006a8476ddfbaa388c2ecc29035eae` |
| Checkpoint 1 (`Upigz.Huffman` + checkpointed `Upigz.CostSemantics`) | `c7815fb7d7597a1f024779d7d1b5a5cc33db17a6` |
| Checkpoint 2 (`Upigz.BitDecoder` dynamic Huffman + `FHCRC`) | `9b7afc0f1ce7481fad12f889a7e59a04361f5a16` |
| Checkpoint 3 (`Upigz.EndToEnd` W3/W5 correctness theorem) | `d63fbd1ebcede6e033060e98a80eca96b764c097` |
| Checkpoint 4 (`dynamic_rfc.rs`, `rfc_diff_vectors`, assumptions audit) | `5a85fca83d94442e4934a4860457cce5b8db1b4e` |
| Final reviewed commit (Checkpoint 5) | `research/lean-proof-distillation` @ `2ea22c7409a11d2beba384b589d9e7afed464957` |
| Lean toolchain / Mathlib | `leanprover/lean4:v4.35.0-rc2` / `mathlib4` @ `v4.35.0-rc2` (`065356127b1dc0016f66b7283ce0ce2c4055aa55`) |
| Vendored `lean-zip` | `kim-em/lean-zip` @ `2f7a63f38195bc667a926881b55d10c9f8a88eeb` (`lean/Zip/Spec/LZ77.lean`, SHA-256 `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196`, unchanged) |

Pinned audit documents on the research branch:
- [ALGORITHM-ASSUMPTIONS-AUDIT.md](https://github.com/lmmx/upigz/blob/2ea22c7409a11d2beba384b589d9e7afed464957/research/lean_distillation/ALGORITHM-ASSUMPTIONS-AUDIT.md)
- [RFC-COMPLETE-INDEPENDENT-REVIEW.md](https://github.com/lmmx/upigz/blob/2ea22c7409a11d2beba384b589d9e7afed464957/research/lean_distillation/RFC-COMPLETE-INDEPENDENT-REVIEW.md)

Local receipts in [`2026-12-27-lean-full-algorithm-closure/`](2026-12-27-lean-full-algorithm-closure/): `audit.py`, `AuditEnv.lean`, `rfc_diff_vectors.py`, `strengthened_census.json`, `rfc_complete_census.json`, `rfc_complete_signature_diff.txt`, `rfc_complete_axioms.txt`, `rfc_complete_timings.txt`, and `rfc_diff_vectors.json`.

## 2. Source census (first-party, vendored, and imported counted separately)

Counts match [`strengthened_census.json`](2026-12-27-lean-full-algorithm-closure/strengthened_census.json) (`a7032405`) and [`rfc_complete_census.json`](2026-12-27-lean-full-algorithm-closure/rfc_complete_census.json) (`2ea22c74`).

| Scope / Module | Total lines (a7032405 → 2ea22c74) | Code lines (a7032405 → 2ea22c74) | Theorems pub/priv (a7032405 → 2ea22c74) | Def-like (a7032405 → 2ea22c74) | Direct Mathlib imports |
| --- | ---: | ---: | ---: | ---: | ---: |
| `lean/Upigz/BackwardPhi.lean` | 859 → 859 | 703 → 703 | 26/12 → 26/12 | 18 → 18 | 1 → 1 |
| `lean/Upigz/BitDecoder.lean` | 1,687 → 3,674 | 1,492 → 3,347 | 59/11 → 97/45 | 31 → 42 | 0 → 0 |
| `lean/Upigz/BitPack.lean` | 60 → 60 | 42 → 42 | 8/0 → 8/0 | 0 → 0 | 0 → 0 |
| `lean/Upigz/Composition.lean` | 1,789 → 1,789 | 1,480 → 1,480 | 70/14 → 70/14 | 38 → 38 | 2 → 2 |
| `lean/Upigz/CostSemantics.lean` *(checkpointed CP1)* | — → 615 | — → 453 | — → 27/3 | — → 23 | — → 0 |
| `lean/Upigz/EndToEnd.lean` *(new)* | — → 1,454 | — → 1,214 | — → 16/22 | — → 26 | — → 0 |
| `lean/Upigz/Huffman.lean` *(new)* | — → 1,053 | — → 941 | — → 24/23 | — → 20 | — → 0 |
| `lean/Upigz/RingLinear.lean` | 599 → 599 | 481 → 481 | 24/4 → 24/4 | 17 → 17 | 0 → 0 |
| `lean/Upigz/Speculative.lean` | 249 → 249 | 151 → 151 | 15/0 → 15/0 | 9 → 9 | 0 → 0 |
| `lean/Upigz/StreamIntegrity.lean` | 652 → 652 | 505 → 505 | 43/2 → 43/2 | 24 → 24 | 3 → 3 |
| `lean/Upigz/TokenReplay.lean` | 976 → 976 | 816 → 816 | 33/20 → 33/20 | 25 → 25 | 0 → 0 |
| `lean/Upigz/Wave5Composition.lean` | 625 → 625 | 484 → 484 | 28/6 → 28/6 | 12 → 12 | 0 → 0 |
| **First-party `Upigz` total (9 → 12 modules)** | **7,496 → 12,605** | **6,154 → 10,617** | **306/69 → 411/151 (375 → 562)** | **174 → 254** | **5 → 5 distinct** |
| Vendored `lean/Zip/Spec/LZ77.lean` *(separate)* | 642 → 642 | 503 → 503 | 25/7 → 25/7 (32) | 6 → 6 | 0 → 0 |

All five direct Mathlib imports are unchanged and counted separately from first-party LOC. Zero active `sorry`, `admit`, `native_decide`, `bv_decide`, custom `axiom`, `set_option maxHeartbeats`, `unsafe`, `partial`, or `opaque` declarations exist in any module.

## 3. Completed concrete RFC 1951/1952 semantics and end-to-end theorem

- **`Upigz.Huffman` (core Lean, zero `Upigz` imports):** Implements `kraftCheck` (pure `Nat` Kraft step), RFC 1951 §3.2.7 `validateLens` (strict complete 19-symbol precode max 7 bits; `litLen` `257..=286` max 15 with EOB present, complete or single-symbol len-1; `dist` `1..=30` max 15, empty or complete or single-symbol len-1), canonical codeword assignment (`buildCanonicalEntries`), `buildHuffTable_entries_valid`, `buildHuffTable_prefix_free`, `decodeHuff` (`_progress`, `_prefix_invariant`, `_mem`, `_encodeCode`), 8 rejection theorems, empty/single-symbol boundary proofs, and axiom-free `fixedLitLenLens_kraft_complete`.
- **`Upigz.BitDecoder` (extended in place, preserving all 551 prior signatures):**
  - Replaced `skipGzipFHCRC` with `verifyGzipFHCRC` verifying the low 16 bits of `crc32 (bs.take pos)` when `FLG & 0x02 ≠ 0`, plus `rfc1952MemberDecoder_rejects_bad_fhcrc`.
  - Implemented RFC 1951 §3.2.7 dynamic Huffman (`clOrder`, `readPrecodeLens`, `decodeCodeLengths` with repeat codes `16/17/18` across the combined `hlit + hdist` boundary, `decodeDynamicHeader` rejecting `hlit > 286` / `hdist > 30`, `decodeDynamicBody` proving `eobFree`, `nonEmpty`, `refBounds`, `distsValid`, and `decodeDynamicBlock`).
  - Wired `BTYPE = 10` (`btype = 2`) into `decodeDeflateBlockStep` (rejecting reserved `BTYPE = 11` via `decodeDeflateBlockStep_rejects_btype3`). All three valid RFC 1951 block types (`00`, `01`, `10`) now instantiate `WellFormedBlockDecoder` and `VerifiedMemberDecoder`, with `rfc1952MemberDecoder_exact_consumption` and `rfc1952MemberDecoder_concat_exact`.
  - Preserved `vectorMember1..2` / `two_member_gzip_vector`, added real dynamic + `FHCRC` `vectorMember3` (35 B, `FHCRC = 0xC990`, payload `b"cdcdc"` with overlapping match `len=3, dist=2`, verified with Python `gzip.decompress`), `three_member_gzip_vector`, and 5 negative kernel-checked rejection vectors (`vectorMember3_bad_fhcrc_rejected`, `dynamic_btype3_rejected`, `dynamic_rep16_start_rejected`, `dynamic_oversubscribed_rejected`, `dynamic_incomplete_rejected`, all `decide +kernel`).
- **`Upigz.EndToEnd` (full reviewed W3/W5 algorithm theorem):**
  - Concrete boundary discovery & false-positive recovery (`prefilterDynamicBlock`, `discoverBlockCandidates`, `probeGzipHeader`, `runChunkedPartitions`, `decodeMemberChunks`, `decodeMemberChunks_eq_decodeDeflateStream`, `decodeMemberChunks_chunk_invariants`, `probeGzipHeader_fake_immune`) holding for arbitrary poisoned candidate lists `cs : List Nat`.
  - Exact reviewed W3/W5 dispatch alternatives (`W5DispatchPath`: `direct1T`, `w3M3aTokenRing`, `w5HighThreadTokenRing`, `w5HighThread6A`, `w5SplitDirect2T`, `fallbackDirect`) and `selectW5Dispatch` matching `cc8d2643:research/w5_candidate/src/lib.rs:174-190,371-383` with reconciled thresholds `w3RewindAt = 32768 + 65214 = 97982` and `w5HTRewindAt = 32768 + 163518 = 196286` (`LIN_OUT_MARGIN = 322`).
  - `replayChunksWithMode` genuinely executes `encodeSymbols`, 8-byte zero-padded `replayTokens`, `RingLinear.runRing` (at `w3RewindAt`/`w5HTRewindAt`), 6A `extractChunkWindowMap?`/`isAllBytesB` → `directSuffixDecode`, 3-way `crcCombine`, and `isize` fold.
  - Top-level theorems: `decodeMemberSpeculative_eq_rfc1952`, `decodeStreamSpeculative_eq_rfc1952`, `selectW5Dispatch_eq_rfc1952`, `decodeMemberSpeculative_progress`, `decodeMemberSpeculative_windowMap_and_backwardPhi`, `decodeMemberSpeculative_resource_bounds`, `endToEnd_three_member_all_dispatches`, and `kernel_eval_dynamic_fhcrc_dispatches`.
- **`Upigz.CostSemantics` (checkpointed at CP1, paused per priority):** Retains all 18 original CFAR theorems verbatim plus reconciled W3/W5 strides (`65214` / `163518`), concrete `runRingRewinds` / `runRingRewinds_bound`, and `encodeSymbols_cost_bridge`.

## 4. Signature preservation and elaborated axiom inventory

From [`rfc_complete_signature_diff.txt`](2026-12-27-lean-full-algorithm-closure/rfc_complete_signature_diff.txt) and [`rfc_complete_axioms.txt`](2026-12-27-lean-full-algorithm-closure/rfc_complete_axioms.txt):

- `a7032405` public entries: `551` (`319` theorems). Current public entries: `799` (`428` theorems).
- Missing entries: `0`. Kind mismatches: `0`. Exact string matches: **`551/551`**. Type-string diffs: `0`. Retained axiom changes: `0`. Newly added public entries: `248`.
- Disallowed axioms (`sorryAx`, `Lean.ofReduceBool`, `Lean.trustCompiler`, custom axioms): `0`.

| Axiom set | `a7032405` (319 thms) | `2ea22c74` (428 thms) |
| --- | ---: | ---: |
| `[]` (axiom-free) | 18 | 23 |
| `[propext]` | 25 | 44 |
| `[Quot.sound]` | 7 | 7 |
| `[Quot.sound, propext]` | 152 | 196 |
| `[Classical.choice, Quot.sound, propext]` | 117 | 158 |

## 5. Build timings, heartbeat ceilings, and differential verification

Clean first-party rebuild (`lake --dir lean build Zip Upigz`; [`rfc_complete_timings.txt`](2026-12-27-lean-full-algorithm-closure/rfc_complete_timings.txt)): **`48,021 ms`**, `548` jobs, `0` errors, `0` warnings. Global `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false`, zero overrides.

| Module | Build time | Empirical per-declaration ceiling | Module | Build time | Empirical per-declaration ceiling |
| --- | ---: | ---: | --- | ---: | ---: |
| `Upigz.BitPack` | 905 ms | ≤ 5,000 | `Upigz.Wave5Composition` | 9.0 s | ≤ 5,000 |
| `Upigz.Speculative` | 1.5 s | ≤ 5,000 | `Upigz.RingLinear` | 9.0 s | ≤ 5,000 |
| `Upigz.TokenReplay` | 3.6 s | ≤ 5,000 | `Upigz.BackwardPhi` | 9.1 s | ≤ 5,000 |
| `Zip.Spec.LZ77` *(vendored)* | 5.3 s | — | `Upigz.CostSemantics` | 5.7 s | ≤ 5,000 |
| `Upigz.StreamIntegrity` | 6.0 s | ≤ 5,000 | `Upigz.EndToEnd` | 6.1 s | ≤ 5,000 |
| `Upigz.Huffman` | 6.8 s | ≤ 5,000 | `Upigz.BitDecoder` | 25 s | ≤ 50,000 |
| `Upigz.Composition` | 7.7 s | ≤ 10,000 | | | |

**Rust differential suite (`research/semantics_check`):**
- `cargo test --release`: **`20 passed; 0 failed`**, `0` warnings (`16` prior + `4` new `dynamic_rfc` tests).
- `cargo run --release`: `semantics_check: ALL CHECKS PASSED`, `strengthened: ALL CHECKS PASSED`, `dynamic_rfc: ALL CHECKS PASSED` (`0` warnings; `huff_valid_cases=9`, `huff_reject_cases=21`, `huff_roundtrip_entries=332`, `dyn_writer_cases=66`, `dyn_overlap_cases=32`, `dyn_handcrafted_cases=7`, `malformed_reject_cases=42`, `dispatch_valid_parity_cases=180`, `dispatch_malformed_parity_cases=60`, `dispatch_rewind_events=20`).

**Python ↔ Lean `#eval` differential suite ([`rfc_diff_vectors.py`](2026-12-27-lean-full-algorithm-closure/rfc_diff_vectors.py), [`rfc_diff_vectors.json`](2026-12-27-lean-full-algorithm-closure/rfc_diff_vectors.json)):**
- **`56` vectors** (`28` valid + `28` adversarial), Lean `#eval` runtime `16.43s` (reproduced at `16.54s` by independent auditor), zero `native_decide`.
- **`28/28` valid exact match** across Python `gzip.decompress`, `rfc1952MemberDecoder`, and all 6 `W5DispatchPath`s with poisoned candidates `[1, 13, 19, 999]` (`336/336` dispatch parity).
- **`28/28` adversarial rejected** by Lean and all 6 dispatch paths.
- **5 explicit Python stdlib strictness differences recorded in JSON:** `gzip.decompress` accepted bad `FHCRC` and reserved `FLG` (`0x20`/`0x40`/`0x80`) while `zlib` and Lean rejected all 4; `zlib.decompress(wbits=31)` accepted trailing garbage while `gzip.decompress` and Lean rejected it.

## 6. Reconciliation and explicit remaining assumptions

Four layers remain distinct: Layer 1 (checked Lean reference semantics) ≠ Layer 2 (production Rust refinement) ≠ Layer 3 (integer `CostOps` algebra) ≠ Layer 4 (empirical CFAR projectors / hardware).

Key reconciliations verified against source lines in `ALGORITHM-ASSUMPTIONS-AUDIT.md`:
- `HLIT > 286` / `HDIST > 30`: Lean, W3, and W5 reject at header; shipped `src/fast.rs:697-698` and `src/inflate.rs:314-315` do not reject eagerly (only `src/fast.rs:778` `dynamic_header_strict` used by `par::find_block` checks it).
- Incomplete trees: Lean (`Huffman.lean:67-90`) and W5 (`build_opt_inline_rfc`) match exact RFC 1951 §3.2.7 (allowing single-symbol len-1 & empty dist, rejecting multi-symbol incomplete trees); shipped `src/fast.rs:230-232` delegates to permissive `build_slow`, while `dynamic_header_strict` (`:848-850`) is over-strict.
- `FHCRC`: Lean, W3, and W5 validate CRC-16; shipped `src/main.rs:45-47` skips 2 bytes.
- Ring strides: W3 `m3a_lin_composed` / W5 lowthread use `32768 + 65214 = 97982` (192 KiB ring); W5 `highthread` streaming uses `32768 + 163518 = 196286` (384 KiB ring, enum name `RewindSize::R192K`); `LIN_OUT_MARGIN = 322` matches across all three. W5 fresh-HT `check_bounds` validates member `0` with `repaired_gzip::parse_header_bounded` while members `k >= 1` on the retained W3 arm rely on `m3a::gzip::parse_header`.

**Remaining assumptions (never masked by theorem counts):**
- **Category I — Remaining mathematical/formalization obligations:** cross-equivalence to vendored `lean-zip`'s `Deflate.Spec.decode.go`, block-finder hit-rate & worst-case FP retry bound (`max_fp_retries = 4`), speculative parallel multi-member header finder concurrency (`probe_header_bounded`), weak-memory/lock-free SPSC & bounded-queue deadlock freedom, `m3b_ctor` 4 KiB checkpoint emission wiring, `MTIME`/`XFL`/`OS` metadata & shipped `FHCRC` delta, strict vs permissive incomplete-tree delta, wiring `traceBackChecked` (instead of total `traceBack`) and `runRingItems` (instead of `runRing`) inside `EndToEnd.lean`, and strengthening kernel evaluation beyond the 5-byte `vectorMember3` snippet.
- **Category II — Separate deferred programmes:** formal Layer 2 Rust implementation refinement (bit-buffer refills, subtable builders, SIMD/SWAR/L2 copy, `IN_PAD` safety, `crc32fast` PCLMULQDQ, OOM/I/O errors) and Layer 3–4 CFAR cost-layer integration & physical i9-10900K calibration.

**Independent review non-blocking observations (`VERDICT: PASS`):** (1) `replayChunkTokenRing` checks `runRing.isSome` while forwarding `replayTokens` output (`runRing_byte_eq_resolveLZ77` proves window equality separately), (2) `endToEnd_three_member_all_dispatches` rewrites through `decodeStreamSpeculative_eq_rfc1952` while `kernel_eval_dynamic_fhcrc_dispatches` directly kernel-evaluates 3 modes on 5-byte `vectorMember3` (full-window `≥ 32 KiB` rewinds covered in `semantics_check`), (3) `ALGORITHM-ASSUMPTIONS-AUDIT.md:47-53` omits the `repairs/` prefix in `repaired_{tables,gzip}.rs` shorthand, and (4) `traceBack` / `runRing` / `isAllBytesB` choices in `EndToEnd.lean` match Category I #8–#9.

## 7. Reproducible verification

```bash
git fetch origin research/lean-proof-distillation
git checkout 2ea22c7409a11d2beba384b589d9e7afed464957

lake --dir lean exe cache get
rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*
lake --dir lean build Zip Upigz

python3 research/lean_distillation/audit.py --repo-root .
UPIGZ_AUDIT_OUT=/tmp/upigz_audit UPIGZ_AUDIT_PREFIX=rfc_complete \
  lake --dir lean env lean research/lean_distillation/AuditEnv.lean
python3 research/lean_distillation/rfc_diff_vectors.py
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo test --release \
  --manifest-path research/semantics_check/Cargo.toml
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo run --release \
  --manifest-path research/semantics_check/Cargo.toml
```

# Compositional Parallel Algorithm Closure and Independent Adversarial Audit

27 December 2026. Closes the five remaining Layer-1 compositional parallel-algorithm mathematical obligations identified in `ALGORITHM-ASSUMPTIONS-AUDIT.md` over `research/lean-proof-distillation@2ea22c7409a11d2beba384b589d9e7afed464957`, wires the concrete 4 KiB checkpoint encoder and bounded rolling ring replay directly into `EndToEnd`, verifies them with Rust and Python ↔ Lean differential suites, and records a fresh read-only independent adversarial non-vacuity audit (`VERDICT: PASS`). No production code (`src/`, `Cargo.toml`, `Cargo.lock`, `build.rs`, `csrc/`, `bench/`), frozen qualification, cost model, CI, or hardware dispatch was modified.

## 1. Exact Pins and Tranche History

- **Base commit (`rfc_complete`):** `research/lean-proof-distillation@2ea22c7409a11d2beba384b589d9e7afed464957` (previous journal: `2026-12-27-lean-full-algorithm-closure.md`)
- **Lean toolchain:** `leanprover/lean4:v4.35.0-rc2` (`11acb17ec6b07a8f9e9173e6845197929540936b`)
- **Mathlib pin:** `leanprover-community/mathlib4` @ `v4.35.0-rc2` (`065356127b1dc0016f66b7283ce0ce2c4055aa55`; 5 direct imports, unchanged)
- **Vendored `lean/Zip/Spec/LZ77.lean` SHA-256 (unchanged):** `91d40eaf630ced4518ba72472e9129666eee1cd60495bc6b334bfd3381ea6196`
- **Global compiler settings (`lean/lakefile.lean`):** `maxHeartbeats = 200000`, `autoImplicit = false`, `relaxedAutoImplicit = false`
- **Checkpoint chain on `research/lean-proof-distillation`:**
  - `34a46a3be36aff07d7ec7c92e7d337d1abc2c08f` — Five new Lean modules (`BoundaryDiscovery`, `MultiMemberPlan`, `CheckpointEncoder`, `RingReplay`, `ParallelSchedule`), registered in `lean/lakefile.lean` and `AuditEnv.lean`
  - `e8ba216d411d3109dbbe76a667a1ebfe0b9153c4` — `EndToEnd` compositional pipeline integration (`replayTokensOnRing` wired directly into `replayChunkTokenRing`, typed rolling-ring `decodeMemberCompositional` / `decodeStreamCompositional`, `compositional_parallel_closure`, `compositional_vectors_kernel`)
  - `80fc9408153844b6904b5affaa0f9a14720c9dc7` — Rust compositional twin (`research/semantics_check/src/compositional.rs`), extended Python ↔ Lean differential suite (`rfc_diff_vectors.py`, 72 vectors), and updated `ALGORITHM-ASSUMPTIONS-AUDIT.md`
  - `b2e52fdf92d2f4f3243474b3bb5f5e12586a4975` — Direct `extractChunkWindowMap4K?` wiring (`CheckpointEncoder.encodeCheckpoints4K` → `extractWindowViaCheckpoints` → `traceBackCheckedWithCheckpoints` → `BackwardPhi.traceBackChecked`) into `EndToEnd.replayTypedBlocks6AAux`, unconditional `decodeMemberCompositional_checkpoint_and_windowMap`, kernel-checked `checkpoint_window_extract_kernel`, and `Composition.lean` table count fix (`68` → `70`)
  - `4b6a97cbc368c118a211bedfeb71030e5c6fd1cc` — Independent read-only adversarial non-vacuity review (`COMPOSITIONAL-ADVERSARIAL-REVIEW.md`, `VERDICT: PASS`) and final `compositional_*` receipts

## 2. Before / After Census (First-Party Separate from Dependencies)

Companion raw receipts are stored under `docs/journal/2026-12-27-lean-compositional-parallel-closure/`.

| Scope | Modules | Total lines | Code lines | Source theorems (pub / priv / total) | Def-like | Direct Mathlib imports | Elaborated pub theorems | Def/ind-like (env) | Bad axioms | Flags |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `rfc_complete` (`2ea22c74`) | 12 | 12,605 | 10,617 | 411 / 151 / 562 | 254 | 5 | 428 | — | 0 | `{}` |
| `compositional` (`4b6a97cb`) | 17 | 19,468 | 16,647 | 517 / 236 / 753 | 328 | 5 | 556 | 486 | 0 | `{}` |
| Vendored `Zip.Spec.LZ77` (counted separately, unchanged) | 1 | 642 | 503 | 25 / 7 / 32 | 6 | 0 | — | — | 0 | `{}` |

Added declarations by module (`compositional_signature_diff.txt`): `BoundaryDiscovery` (28), `CheckpointEncoder` (28), `EndToEnd` (25), `MultiMemberPlan` (35), `ParallelSchedule` (92), `RingReplay` (35); total `+243` declarations.

**Signature preservation (`rfc_complete` @ `2ea22c74` → `compositional` @ `b2e52fdf`):**

- `old_total = 799`, `new_total = 1042`
- `exact_match = 799`, `missing = 0`, `kind_mismatch = 0`, `type_changed = 0`, `added = 243`
- `old_theorems = 428`, `new_theorems = 556`, `retained_axiom_deltas = 0`
- Zero `sorry`, `admit`, `native_decide`, `bv_decide`, `unsafe`, `partial`, `opaque`, `set_option maxHeartbeats`, `Lean.ofReduceBool`, `Lean.trustCompiler`, or custom `axiom` declarations anywhere in executable proof code.

Per-module source breakdown (`compositional_census.json`):

| Module (`lean/Upigz/`) | Lines | Code lines | Pub / Priv theorems | Def-like | Heartbeat ceiling |
|---|---:|---:|---:|---:|---|
| `BitPack.lean` | 60 | 42 | 8 / 0 | 0 | `<=5000` |
| `Speculative.lean` | 249 | 151 | 15 / 0 | 9 | `<=5000` |
| `Composition.lean` | 1,789 | 1,480 | 70 / 14 | 38 | `<=10000` |
| `TokenReplay.lean` | 976 | 816 | 33 / 20 | 25 | `<=5000` |
| `RingLinear.lean` | 599 | 481 | 24 / 4 | 17 | `<=5000` |
| `BackwardPhi.lean` | 859 | 703 | 26 / 12 | 18 | `<=5000` |
| `StreamIntegrity.lean` | 652 | 505 | 43 / 2 | 24 | `<=5000` |
| `Wave5Composition.lean` | 625 | 484 | 28 / 6 | 12 | `<=5000` |
| `Huffman.lean` | 1,053 | 941 | 24 / 23 | 20 | `<=5000` |
| `BitDecoder.lean` | 3,674 | 3,347 | 97 / 45 | 42 | `<=50000` |
| `CostSemantics.lean` | 615 | 453 | 27 / 3 | 23 | `<=5000` |
| `BoundaryDiscovery.lean` | 1,845 | 1,687 | 17 / 31 | 10 | `<=50000` |
| `MultiMemberPlan.lean` | 928 | 783 | 14 / 12 | 16 | `<=5000` |
| `CheckpointEncoder.lean` | 668 | 562 | 14 / 13 | 7 | `<=5000` |
| `RingReplay.lean` | 950 | 824 | 24 / 10 | 11 | `<=10000` |
| `ParallelSchedule.lean` | 1,014 | 860 | 23 / 3 | 17 | `<=5000` |
| `EndToEnd.lean` | 2,912 | 2,528 | 30 / 38 | 39 | `<=5000` |

Clean first-party rebuild (`rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip* && lake --dir lean build Zip Upigz`): `Build completed successfully (553 jobs).`, **`WALL_MS = 66255`** (66.3 s), zero errors, zero warnings. All 17 modules remain well under the 200,000 heartbeat guideline (maximum `<=50000` in `BitDecoder` and `BoundaryDiscovery`; `EndToEnd` is `<=5000`).

## 3. Five Closed Compositional Parallel Obligations & Explicit Counterexamples

All five obligations are packaged into `Upigz.EndToEnd.compositional_parallel_closure` and verified directly by kernel evaluation (`decide +kernel`) in `compositional_vectors_kernel` and `checkpoint_window_extract_kernel`.

1. **Concrete speculative boundary discovery, bounded retry & suffix independence (`Upigz.BoundaryDiscovery`):**
   - `prefilterDynamicBits`, `probeStoredBlock`, `runWithBoundedRetry`, `runWithBoundedRetryPartitions`, `decodeDeflateBlockStep_suffix_only`, `decodeUntilStop_suffix_only`, `genuine_start_exact_cursor`, `runWithBoundedRetry_retries_le`, `runWithBoundedRetry_sound`, `runWithBoundedRetry_eq_decodeDeflateStream`, `runWithBoundedRetry_none_iff`.
   - **Explicit counterexamples (no false completeness or FP-density claims):**
     - `prefilter_not_complete_counterexample`: `prefilterDynamicBits` returns `false` on valid stored block `storedHiBytes`.
     - `prefilter_false_positive_counterexample`: `prefilterDynamicBits` returns `true` at non-boundary bit offset `40` inside `storedWithFakeDynHeader`.
     - `retry_cap_exhaustion_counterexample`: for any `maxRetries : Nat`, `maxRetries + 1` odd false-positive candidates exhaust the cap (`retries = maxRetries`) and fall back cleanly to exact `decodeUntilStop`.
2. **Multi-member speculative header discovery & chunk-plan reconciliation (`Upigz.MultiMemberPlan`):**
   - `MemberChunkPlan`, `probeHeaderCandidate`, `findNextHeaderCandidate`, `buildMemberChunkPlan`, `reconcileChunkPlan`, `decodePlannedMember`, `decodePlannedStream`, `probeHeaderCandidate_prefix_invariant`, `reconcileChunkPlan_eq_decodeDeflateStream`, `decodePlannedMember_eq_rfc1952`, `decodePlannedStream_eq_rfc1952`, `fake_embedded_header_cannot_commit`.
   - **Embedded fake-header witnesses:** `embeddedFakeHeaderMember_triggers_probe` (`probeHeaderCandidate bs 15 = some 25`), `embedded_fake_header_reconciled_vector` (exact agreement with `decodeAllMembers`; note `buildMemberChunkPlan` uses `scanStart = max (bodyByte + 8) skipCandUpto = 18 > 15`, so byte `15` is skipped in that vector), and `embedded_fake_header_dyn_stored_probe` in `rfc_diff_vectors.json` (valid fake header at byte `140` inside `scanStart = 18 ≤ 140 < 203`, actively scanned and reconciled).
3. **Concrete 4 KiB checkpoint encoder & direct `traceBackChecked` wiring (`Upigz.CheckpointEncoder` + `Upigz.EndToEnd`):**
   - `checkpointStride4K := 4096`, `encodeCheckpoints`, `encodeCheckpoints4K`, `encodeCheckpoints_all_valid`, `encodeCheckpoints_checkpoints_nonempty`, `encodeCheckpoints_sorted`, `encodeCheckpoints4K_deflate_gap_bound` (`≤ 4096 + 258 = 4354` bytes), `traceBackChecked_take`, `traceBackChecked_checkpoint_jump`, `traceBackCheckedWithCheckpoints` (`_eq_resolve`, `_out_of_range_none`, `_short_history_bot`), `extractWindowViaCheckpoints_4k_sound`.
   - Wired directly into `EndToEnd.replayTypedBlocks6AAux` via `extractChunkWindowMap4K?` (`encodeCheckpoints4K` → `extractWindowViaCheckpoints` → `traceBackCheckedWithCheckpoints` → `BackwardPhi.traceBackChecked`), proved unconditionally in `decodeMemberCompositional_checkpoint_and_windowMap` (deriving `3 ≤ len ≤ 258 ∧ 1 ≤ dist ≤ window` from `decodeDeflateStreamLoop_invariants`), and kernel-executed on both marker-retaining (`isAllBytesB = false`) and marker-extinct (`isAllBytesB = true`) chunks in `checkpoint_window_extract_kernel`.
4. **Actual rolling bounded-ring replay output (`Upigz.RingReplay` + `Upigz.EndToEnd`):**
   - `RingSync` (covering warm-up and steady-state), `runRingItemsEmit` (using `pushStoredRing` for `.stored` and `rewindIfFull` for symbols), `replayTokensOnRing` (8-byte zero-pad + bounded ring only), `replayChunkOnBoundedRing`, `replayBlocksOnBoundedRing`, instantiated at both `w3RewindAt = 97982` (192 KiB ring, `LIN_OUT_MARGIN = 322`) and `w5HTRewindAt = 196286` (384 KiB ring, `LIN_OUT_MARGIN = 322`).
   - `EndToEnd.replayChunkTokenRing` returns ring-emitted `seg` directly from `RingReplay.replayTokensOnRing` (no silent bypass); `EndToEnd.decodeMemberCompositional` / `decodeStreamCompositional` run `replayTypedBlocksWithMode` carrying only bounded `(ring, crc, sz)` from `[]` across all 6 dispatch paths (`decodeStreamCompositional_eq_rfc1952`, `selectW5Dispatch_compositional_eq_rfc1952`).
5. **Abstract bounded-queue parallel scheduling & ordered publication (`Upigz.ParallelSchedule`):**
   - Sequentially consistent small-step model (`PipeConfig`, `PipeState`, `PipeStep`, `PipeInv`) with credit reservation (`st.dispatched - st.nextWrite < cfg.cap`) and `1 ≤ cfg.cap`: `pipeInv_init`, `pipeInv_preserved`, `pipeInv_queue_bound`, `pipe_deadlock_free`, `pipe_step_decreases_rank`, `pipe_terminates_fair`, `pipe_ordered_publication_sound`, `pipe_malformed_fails_cleanly`, `split2T_pipelined_eq_barrier`, `split2T_matches_pipe_terminal`.
   - **Load-bearing credit-reservation counterexample:** `naive_pool_deadlock_counterexample` proves an unreserved pool (`poolCap = 1, numChunks = 2`) deadlocks in 1 step at stuck non-terminal `⟨0, [1]⟩`.

## 4. RFC 1951/1952 Validity vs Project Rejection Policy

| Feature / Corner Case | RFC 1951 / 1952 | Lean Reference (`lean/Upigz/`) | W3 / W5 Candidates | Shipped `src/` | Python `gzip` / `zlib` |
|---|---|---|---|---|---|
| `HLIT ≤ 286`, `HDIST ≤ 30` | Mandatory header bounds (§3.2.7) | Strict reject | Strict reject | `src/fast.rs:697-698` & `src/inflate.rs:314-315` unchecked; `dynamic_header_strict` checks | Both reject |
| Single-symbol len-1 & empty distance trees | Allowed (§3.2.7) | Accepted (`Huffman.lean`) | W5 `repaired_tables.rs` accepts | `build()` accepts via `build_slow`; `dynamic_header_strict` over-strictly rejects | Both accept |
| Multi-symbol incomplete trees (`left > 0, nz ≥ 2`) | Forbidden (§3.2.7) | Rejected | W5 (`cc8d2643`) deletes `build_slow` and rejects | `build()` / `build_slow()` permissively accept | Both reject |
| `FHCRC` CRC-16 (`FLG & 0x02`) | Optional; validated when present | Strictly validated | Strictly validated (`m3a/gzip.rs`, `repaired_gzip.rs`) | Skipped (`src/main.rs:45-47`) | `zlib` rejects; `gzip.decompress` ignores |
| Reserved gzip `FLG` bits (`0xE0`) | Must be zero | Strictly rejected | Strictly rejected | Unchecked (`src/main.rs:31-48`) | `zlib` rejects; `gzip.decompress` accepts |
| Trailing garbage / exact EOF | Invalid | Rejected | Rejected | Expects valid member boundaries | `gzip.decompress` rejects; `zlib.decompress(wbits=31)` accepts (`unused_data=1`) |
| `CRC-32` & `ISIZE` mod `2^32` | Mandatory 8-byte LE trailer | Strictly validated | Strictly validated | Not validated (`src/main.rs:7`) | Both validate |

## 5. Differential Verification Results

- **Rust `research/semantics_check` (`compositional_semantics_check.txt`):**
  - `cargo test --release`: `5 passed; 0 failed` (lib) + `20 passed; 0 failed` (bin) = **`25 passed, 0 failed`**, `0` warnings.
  - `cargo run --release`: `ALL CHECKS PASSED` across base, `strengthened`, `dynamic_rfc`, and `compositional`, `0` warnings.
  - Covers 64–262 KiB genuine dynamic/mixed streams (`rr_max_stream_bytes = 262402`, `rr_w3_rewinds = 8`, `rr_w5ht_rewinds = 2`), `cp_max_gap_seen = 4353 <= 4354`, fake gzip headers in both stored and dynamic payloads, `6,610` randomized out-of-order scheduler steps at `cap ∈ {1, 2, 4, 6}`, `naive_pool_deadlock_counterexample`, and all 3 `BoundaryDiscovery` counterexamples.
- **Python ↔ Lean `#eval` (`rfc_diff_vectors.json`, schema v2, `34.02s`):**
  - `72` total vectors (`56` base + `16` large/compositional 1–3.3 KiB dynamic `zlib`, embedded fake-header, and 4-member streams)
  - `44/44` valid exact match (`0` mismatches); `28/28` adversarial rejected by Lean and all 6 speculative dispatch paths
  - `432/432` speculative dispatch parity; `64/64` `decodeStreamCompositional` (`maxRetries = 4`); `16/16` `decodePlannedStream`
  - `14/14` `replayBlocksOnBoundedRing` at `w3RewindAt = 97982` and `14/14` at `w5HTRewindAt = 196286`
  - `14/14` `encodeCheckpoints4K` valid, non-empty, sorted (max gap `3272 <= 4354`); `2/2` `extractWindowViaCheckpoints`; `1/1` `traceBackCheckedWithCheckpoints`; `2/2` `probeHeaderCandidate`; `6/6` heavily poisoned adversarial; `6/6` counterexample witnesses
  - `5` documented strictness deltas (`adv_bad_fhcrc`, `adv_reserved_flg_0x{20,40,80}` accepted by Python `gzip.decompress`; `adv_trailing_garbage` accepted by `zlib.decompress(wbits=31)` with `unused_data = 1`).

## 6. Independent Adversarial Review & Caveats

A fresh, strictly read-only independent reviewer audited `2ea22c74..b2e52fdf` and all receipts (`COMPOSITIONAL-ADVERSARIAL-REVIEW.md` @ `4b6a97cb`): **`VERDICT: PASS`**, zero blocking findings, byte-for-byte match on `audit.py` and `AuditEnv.lean`, identical `rfc_diff_vectors.json` modulo runtime (`35.157s` vs `34.021s`).

Non-blocking caveats recorded transparently:
1. `MultiMemberPlan.lean:917-918` docstring describes `embedded_fake_header_reconciled_vector` as encountering and rejecting byte `15`, whereas `buildMemberChunkPlan` starts scanning at `scanStart = max (bodyByte + 8) skipCandUpto = 18 > 15` (so byte `15` is skipped; `embedded_fake_header_dyn_stored_probe` at byte `140` exercises in-window scanning and reconciliation). `ALGORITHM-ASSUMPTIONS-AUDIT.md:167` reflects this accurately; `MultiMemberPlan.lean`'s docstring was left untouched to preserve the audited Lean SHA.
2. `EndToEnd.lean:61-63` header docstring item 3 predates `ParallelSchedule.lean`.
3. `EndToEnd.replayTypedBlocksSplit2T` recomputes `(crc, size)` via `ParallelSchedule.runSplit2TPipelined` on `(pOut, aOut, bOut)` and does not invoke `extractChunkWindowMap4K?` / `directSuffixDecode`.
4. `EndToEnd.replayTypedBlocksWithMode` routes `.direct1T` and `.fallbackDirect` through `RingReplay.replayBlocksOnBoundedRing w3RewindAt`.
5. `EndToEnd.compositional_vectors_kernel` uses payloads `< 32 KiB` (so the 6A checkpoint switch is directly kernel-checked by `checkpoint_window_extract_kernel`).
6. Legacy `decodeMemberSpeculative`, `prefilterDynamicBlock`, `extractChunkWindowMap?`, and total `traceBack` are retained alongside the compositional pipeline for exact backward compatibility with `2ea22c74`.
7. `MultiMemberPlan.fake_embedded_header_cannot_commit` leaves `_hfake` unused because `selfDelimiting` proves the stronger unconditional result.

## 7. Remaining Assumptions (Honest Separation)

- **Category I — Open Layer-1 mathematical obligations:**
  1. Cross-equivalence between `Upigz.BitDecoder` and `lean-zip`'s `Deflate.Spec.decode.go` (`Zip.Spec.LZ77` supplies `resolveLZ77` only).
  2. Unmodeled gzip metadata (`MTIME`, `XFL`, `OS`) and unconstrained unused padding bits in the final partial byte before the trailer.
  3. Fair-scheduling assumption and immutable `PipeConfig` chunk oracle in `ParallelSchedule.lean` (no adversarial OS starvation proof or bit-level worker interleaving refinement).
  4. Legacy `replayChunkTokenRing` fallback to unbounded `replayTokens` when `¬ distsWithinB window c` (unreachable for RFC 1951 streams).
  5. `replayTypedBlocks6AAux` gating `directSuffixDecode` on `window ≤ ring'.length && distsWithinB window tailSyms` and `isAllBytesB φ = true`.
  6. Shipped `src/` deviations (`src/main.rs` skips `FHCRC`/reserved flags/trailer verification; `src/fast.rs` allows multi-symbol incomplete trees in `build_slow` and over-strictly rejects single-symbol/empty trees in `dynamic_header_strict`) and W5 member-`k ≥ 1` header check relying on W3's `m3a::gzip`.
  7. Heuristic discovery completeness and worst-case FP-density bounds remain explicitly **unclaimed** (disproved by `BoundaryDiscovery` counterexamples).
- **Category II — Deferred separate programmes:**
  1. **Layer-2 Rust implementation refinement:** translation validation / extraction linking `Upigz` models to Rust `fast_bce`/W5 code, weak-memory atomics (`Relaxed`/`Acquire`/`Release`), `Mutex`/`Condvar` wakeups, `std::thread::scope` panic/join, `DecoupledSpsc2t`, two-level bit-reversed Huffman tables (`LB = 11`/`DB = 8`), SIMD/SWAR overlapping copies, `IN_PAD` safety, `crc32fast`, allocator/OOM, and `Write` sink error handling.
  2. **Layer 3–4 CFAR cost integration & physical hardware calibration:** deferred until explicitly resumed.

## 8. Reproducible Verification Commands

From a checkout of `research/lean-proof-distillation@4b6a97cbc368c118a211bedfeb71030e5c6fd1cc`:

```bash
rm -rf lean/.lake/build/lib/lean/Upigz* lean/.lake/build/lib/lean/Zip*
lake --dir lean build Zip Upigz
python3 research/lean_distillation/audit.py --repo-root . > /tmp/compositional_census.json
UPIGZ_AUDIT_OUT=/tmp UPIGZ_AUDIT_PREFIX=compositional lake --dir lean env lean research/lean_distillation/AuditEnv.lean
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo test --release --manifest-path research/semantics_check/Cargo.toml
CARGO_TARGET_DIR=/tmp/upigz-semcheck-target cargo run --release --manifest-path research/semantics_check/Cargo.toml
python3 research/lean_distillation/rfc_diff_vectors.py
```

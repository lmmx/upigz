# Algorithm Assumptions Audit & Layer Reconciliation

This document audits the checked Lean 4 reference formalization (`lean/Upigz/`, 12 modules,
`HEAD = d63fbd1ebcede6e033060e98a80eca96b764c097`) against:

1. Shipped repository Rust sources (`src/fast.rs`, `src/inflate.rs`, `src/main.rs`, `src/par.rs`).
2. Reviewed Wave 3 candidate (`ca4c8a7c:research/integration_candidate/...`).
3. Reviewed Wave 5 candidate (`9104fcea` / `cc8d2643:research/w5_candidate/...`).

All claims are anchored to exact relative paths and line numbers verified in this repository.
Theorem counts are reported strictly as inventory metadata and **never** imply implementation completeness.

---

## 1. Explicit 4-Layer Separation Statement

Correctness, cost, and performance claims in this repository span four distinct layers that are **not** interchangeable:

1. **Layer 1 — Checked Reference Semantics (`lean/Upigz/`, `lean/Zip/Spec/LZ77.lean`):**
   Pure, total, structurally terminating Lean 4 (`v4.35.0-rc2`) functional models over mathematical
   `List UInt8`, `Nat`, and `BitVec 32`. Proves soundness, exact observational equality across
   dispatches, algebraic monoid laws, and RFC 1951/1952 bit-level decoding/validation.
   **Does not** prove properties of Rust machine code, memory layout, SIMD intrinsics, threads, or I/O.
2. **Layer 2 — Production / Candidate Rust Refinement (`src/`, `ca4c8a7c`, `9104fcea`/`cc8d2643`):**
   Executable Rust implementations featuring `u64` bit refills, SWAR/AVX2-style copy loops, table-driven
   Huffman lookup (`LB = 11`, `DB = 8`), `IN_PAD` trailing zero padding, `crc32fast` SIMD kernels,
   bounded-memory rings, `std::thread::scope` parallelism, `Mutex`/`Condvar` queues, heap allocation,
   and `Write` sinks. **No extraction or translation validation** currently connects Layer 2 to Layer 1.
3. **Layer 3 — Integer `CostOps` Algebra (`lean/Upigz/CostSemantics.lean`):**
   Commutative monoid over 17 exact `Nat` operation counters, work-span `ParCost`, byte-conservation,
   token-stream traffic deltas, and bounded linear-ring rewind counts. Models **abstract integer counts**,
   not wall-clock cycles, cache misses, or branch mispredictions.
4. **Layer 4 — Empirical CFAR Projectors & Hardware (`research/cost_model/`, i9-10900K):**
   Fitted performance parameters (e.g., `W5_SPLIT_F_STAR = 0.61`, `W5_BYPASS_B2_BYTES = 1 MiB`),
   Cachegrind instruction proxies, and physical Intel i9-10900K measurements. **Out of scope** for Lean
   proofs; correctness of Layer 1 is independent of tuned Layer 4 thresholds.

> **Key Principle:** Layer 1 checked reference semantics ≠ Layer 2 production Rust refinement ≠ Layer 3 integer `CostOps` algebra ≠ Layer 4 empirical CFAR projectors / hardware.

---

## 2. Exact File / Line Reconciliation Table

| Aspect | Lean Checked Reference (`lean/Upigz/`) | Shipped `src/` | W3 Candidate (`ca4c8a7c`) | W5 Candidate (`9104fcea` / `cc8d2643`) | Status / Delta |
|---|---|---|---|---|---|
| **`HLIT > 286` / `HDIST > 30`** | `BitDecoder.lean:1398-1401` (`if hlit > 286 ∨ hdist > 30 then none`); `Huffman.lean:74-75,83-84` | `src/fast.rs:697-698` (`dynamic_header`, called by `tables` at `:684`): **unchecked**; `src/fast.rs:778` (`dynamic_header_strict`, called only by `par::find_block` via `header_ok` at `:635`): checked; `src/inflate.rs:314-315`: **unchecked** | `fast_bce.rs:663` (`dynamic_header_strict`) and `fast_bce.rs:791` (`dynamic_header`): **both check** `if hlit > 286 \|\| hdist > 30` | Inherits W3 checks; `repaired_tables.rs` enforces RFC bounds via `build_opt_inline_rfc` (`cc8d2643`) | **Gap in shipped `src/`**: decode paths `src/fast.rs:697-698` and `src/inflate.rs:314-315` do not reject `HLIT > 286` / `HDIST > 30` |
| **Incomplete Huffman trees (single-symbol len-1 & empty dist vs multi-symbol incomplete)** | `Huffman.lean:67-90`: `precode` requires `kraftCheck == some 0`; `litLen` requires `left == 0` OR `(countNonZero == 1 ∧ blCount 1 == 1)` plus `lens[256] > 0`; `dist` allows `countNonZero == 0`, `left == 0`, OR `(countNonZero == 1 ∧ blCount 1 == 1)` | `src/fast.rs:230-232,127-204`: `build()` delegates **any** `left != 0` to `build_slow()` (permissive: accepts multi-symbol incomplete trees); only `dynamic_header_strict` (`:848-850`) rejects `!complete(...)` (and even rejects valid single-symbol len-1 / empty dist in `par::find_block` prefilter); `src/inflate.rs:107,359-360`: permissive `build` | `fast_bce.rs:673-674,731-732`: `dynamic_header_strict` enforces `codes_complete` (precode/lit/dist); `fast_bce.rs:856-857`: `dynamic_header` calls permissive `build` with `build_slow` fallback | `9104fcea:repaired_tables.rs:95-103,167-189`: `build_opt_inline_rfc` rejects `nz == 0` unless `allow_empty` (`dist` only) and rejects `left != 0` unless `nz == 1 && count[1] == 1`. Commit `cc8d2643` deletes `build_slow` and enforces `build_opt_inline_rfc` across all W5 arms | **Aligned in Lean & W5 (`cc8d2643`)**; shipped `src/fast.rs` decode path is permissive on multi-symbol incomplete trees, while `dynamic_header_strict` is over-strict on single-symbol/empty trees |
| **`FHCRC` CRC-16 validation** | `BitDecoder.lean:2151-2159` (`verifyGzipFHCRC`: low 16 bits of `crc32 (bs.take pos)`); called by `parseGzipHeader` at `:2176` | `src/main.rs:45-47`: `gz_body` skips 2 bytes **without validating CRC-16** (and `src/main.rs:7` notes no CRC checks); `src/inflate.rs:271`: raw DEFLATE only | `m3a/gzip.rs:51-62`: validates `FHCRC` CRC-16 via `crc32fast::Hasher` | `repaired_gzip.rs:71-83` (`parse_header_bounded`) and `:129-140` (`probe_header_bounded`): validates `FHCRC` CRC-16 strictly within `buf[..data_len]` | **Aligned in Lean, W3, W5**; **absent in shipped `src/main.rs`** |
| **Reserved `BTYPE = 11` & codes `286/287`, `30/31`** | `BitDecoder.lean:485-510` (fixed lit/len rejects `198..=199`, i.e., `286/287`), `:688-697` (fixed dist rejects `30/31` via `distBaseExtra = none`), `EndToEnd.lean:549-550` (`btype = n + 3 => none`) | `src/fast.rs:105-122` (`lit_entry`/`dist_entry` map `286/287`, `>= 30` to `INVALID`), `:692` (`_ => Err("invalid block type")`); `src/inflate.rs:77,363` (same) | `fast_bce.rs`: rejects `BTYPE = 11` and maps `286/287`/`30/31` to `INVALID` | `repaired_tables.rs:56-77`: `lit_entry` (`_ => INVALID \| l`), `dist_entry` (`sym >= 30 => INVALID \| l`), rejects `BTYPE = 11` | **Aligned across all four** (for dynamic blocks, `HLIT <= 286` / `HDIST <= 30` excludes `286/287` and `30/31` structurally in Lean/W3/W5) |
| **Ring buffer stride (`65214` / `163518`)** | `EndToEnd.lean:98` (`w3RewindAt := window + 65214 = 97982`); `EndToEnd.lean:102` (`w5HTRewindAt := window + 163518 = 196286`); `CostSemantics.lean:372-380,518-528` (`ringStrideW3 = 65214`, `ringStrideW5HT = 163518`) | N/A (`src/par.rs` uses unbounded `Vec<u16>` `sym` buffer; no linear rewind ring) | `m3a/tokens.rs:20,35,40,124`: `R192K => WINDOW + 64*1024 - LIN_OUT_MARGIN` = `32768 + 65214 = 97982` (`98,304` `u16` = **192 KiB**) | `highthread/tokens.rs:34-40`: `R192K => 196_608 - LIN_OUT_MARGIN` = `32768 + 163518 = 196286` (`196,608` `u16` = **384 KiB**) | **Reconciled explicitly** in Lean (`w3RewindAt` vs `w5HTRewindAt`). Note naming quirk in W5: `RewindSize::R192K` holds `196,608` `u16` entries (`384 KiB`), twice W3's `192 KiB` byte budget |
| **`LIN_OUT_MARGIN = 322`** | `EndToEnd.lean:29-30,97,101`: `LIN_OUT_MARGIN = 322` (`258 + 64`) | N/A (`src/fast.rs` uses `OUT_MARGIN` without linear ring) | `m3a/tokens.rs:11`: `LIN_OUT_MARGIN = 258 + 64 = 322` | `highthread/tokens.rs:14`: `LIN_OUT_MARGIN = 322` | **Exact numeric match** across Lean, W3, and W5 |
| **Fresh HT dispatch retention (`selectW5Dispatch`)** | `EndToEnd.lean:128-141`: `mode = .fresh, t >= 3, compressedBytes >= 2 * max chunkBytes 65536` selects `.w3M3aTokenRing`; `mode = .stream` selects `.w5HighThread6A` | N/A (single-strategy `par::decompress`) | N/A (W3 is the retained implementation) | `9104fcea:lib.rs:171-190,371-383`: `select_path` returns `HighThread`, and `decode_fresh_w5_candidate` routes it to `w3_m3a::decode_fresh_padded_composed_stats` (`W3RewindSize::R192K`) | **Exact dispatch match** between `EndToEnd.selectW5Dispatch` and W5 `lib.rs` (note: Lean's `w5HighThreadTokenRing` models the ablation arm explicitly as well) |
| **W3 fresh-HT member-0 vs member-`k` header check** | `EndToEnd.lean:1278-1299`: `decodeStreamSpeculative` runs full `parseGzipHeader` (incl. `FHCRC` and reserved flags) identically on **every** member `0, 1, ..., k` | `src/main.rs:26-49,51-77`: `gz_body` used for every member, but without `FHCRC`, reserved-flag, or bounds checks | `m3a/gzip.rs:7-64`: strict `parse_header` (checks magic, `CM=8`, `flg & 0xe0`, `FEXTRA`/`FNAME`/`FCOMMENT`, `FHCRC`), using unchecked `usize` additions (`at + 10`, `p + xlen`) | `9104fcea:lib.rs:334-345,356,374`: `check_bounds` validates **member 0 only** via `repaired_gzip::parse_header_bounded` (checked arithmetic + `data_len`); members `k >= 1` on the retained W3 fresh-HT arm rely on W3's `m3a::gzip::parse_header` | **Documented boundary** (recorded in `EndToEnd.lean:69-71`): W5 `check_bounds` guards member 0 with `repaired_gzip`, while members `k >= 1` rely on `m3a::gzip` |

---

## 3. Differential Verification Receipt (`rfc_diff_vectors.json`)

Executed via `python3 research/lean_distillation/rfc_diff_vectors.py` (using `lake --dir lean env lean`
with `#eval` — zero `native_decide`), cross-checking Python stdlib (`gzip.decompress`,
`zlib.decompress(wbits=31)`, `zlib.decompressobj(wbits=31)`) against both
`decodeAllMembers rfc1952MemberDecoder.toMemberDecoder` and `decodeStreamSpeculative` across **all 6**
`W5DispatchPath`s with poisoned false-positive candidates `[1, 13, 19, 999]`:

- **Total vectors:** `56` (`28` valid + `28` adversarial)
- **Valid vectors:** `28` total, **`0` mismatches** (real `zlib` levels `1, 6, 9` on prose, JSON, skewed binary, repetitive RLE/overlapping matches; multi-member real `zlib`; all-headers `FEXTRA+FNAME+FCOMMENT+FHCRC`; handcrafted repeat codes `16`, `17`, `18`, cross-boundary `HLIT|HDIST` repeats `16` and `17`, single-symbol len-1 EOB-only lit/len, empty dist tree, single-symbol len-1 dist tree, max code length `15`, explicit overlapping `dist=1,2,3,7`, plus Lean `vectorMember1..3` and concatenation)
- **Dispatch parity checks:** **`336 / 336`** (`56 × 6` paths, all matching)
- **Adversarial rejection:** **`28 / 28`** rejected by Lean reference decoder **and** **`28 / 28`** rejected by all 6 dispatch paths
- **Lean `#eval` runtime:** `16.43s`
- **Explicit `zlib` / `gzip` vs Lean strictness differences (5 documented, not hidden):**
  - `adv_bad_fhcrc`: Python `gzip.decompress` accepted (ignores `FHCRC`), whereas `zlib` and Lean reject.
  - `adv_reserved_flg_0x20`, `adv_reserved_flg_0x40`, `adv_reserved_flg_0x80`: Python `gzip.decompress` accepted (does not reject reserved `FLG` bits), whereas `zlib` and Lean reject.
  - `adv_trailing_garbage`: `zlib.decompress(wbits=31)` accepted (`len=2`) and `zlib.decompressobj(wbits=31)` reached `eof=True` with `unused_data=1` (streaming API leaves trailing bytes unconsumed), whereas `gzip.decompress` and Lean `decodeAllMembers` reject trailing garbage.

---

## 4. Module-by-Module Audit of All 12 `Upigz` Lean Modules

Line and theorem counts below are purely inventory metadata from the current tree (zero `sorry`,
zero `admit`, zero `native_decide`, zero `bv_decide`, zero custom `axiom` declarations in executable
proof code).

| Module (`lean/Upigz/`) | Lines | Theorems | What It Proves | Exact Remaining Assumptions / Hypotheses / Scope Boundaries |
|---|---:|---:|---|---|
| `BitPack.lean` | 60 | 8 | Pure `Nat` bitfield packing/unpacking (`(hi <<< k) \|\|\| lo`) lemmas (`pack2_shiftRight`, `pack2_and_mask`, `pack2_lt`, `pack2_reconstruct`). | Pure `Nat` arithmetic only; does not model fixed-width machine overflow or Rust shifts. |
| `Speculative.lean` | 249 | 15 | Generic `resolve` over arbitrary inhabited alphabet `α`, exact equality `resolve_byte` against `Deflate.Spec.resolveLZ77`, naturality `resolve_map`, marker-substitution theorem `speculative_resolve`, `copied_suffix_window`. | Assumes symbol stream is already decoded; does not prove equivalence to `lean-zip`'s `Deflate.Spec.decode.go`. |
| `Composition.lean` | 1789 | 68 | `WindowMap n` endomorphism monoid & `MulAction`, suffix-window reduction, `activeDom` minimality, marker extinction (`dead_marker_*`), short-history exactness, `decodeUntilStop` monotonicity, chaining, false-positive rejection, fallback merge. | Parameterized by abstract `BlockDecoder` interface; assumes `decodeUntilStop` reaches candidate boundaries cleanly when well-formed. Does not bound candidate-finder miss rate. |
| `TokenReplay.lean` | 976 | 33 | 32-bit packed `TokenCmd` bijection (`packCmd`/`unpackCmd`), multi-sentinel `flushLits`, `replayTokens` exact equivalence to `resolveLZ77`, `encodeSymbols` literal need & 8-byte zero-pad invariance. | Pure `List`/`Nat` model; does not verify Rust `Vec` capacity growth, AVX2 unaligned loads, or `lp > lits_safe` scalar-tail branching. |
| `RingLinear.lean` | 599 | 24 | Linear-rewind ring (`rewindIfFull`, `runRing`, `runRingItems`) preserves trailing `n`-entry window identically to unbounded `resolve`/`resolveLZ77` for any `rewindAt ≥ n`, including overlapping copies and multiple rewinds; length ceiling `max r.length (rewindAt + 258)`. | `runRingItems` handles stored items alongside matches, but `EndToEnd.lean` wires `runRing` (not `runRingItems`) over decoded symbols; assumes caller provides `n ≤ r.length` and `distsWithinLZ77 n`. |
| `BackwardPhi.lean` | 859 | 26 | Demand-driven backward resolution (`traceBack`, `traceBackChecked`), `remap_match_lt`, checkpoint jumps (`selectCheckpoint`, `traceBack_via_checkpoint_search`), separation of errors (`none`) from legitimate short-history `some .bot`. | `EndToEnd.lean:1338` wires total `traceBack` (not `Option`-valued `traceBackChecked`); assumes caller-supplied checkpoint table `(cmdIdx, outPos)` is valid and does not verify `m3b_ctor`'s 4 KiB checkpoint emission. |
| `StreamIntegrity.lean` | 652 | 43 | IEEE 802.3 CRC-32 (`0xEDB88320`) `GF(2)` linearity, `CrcChunk` monoid & `crcCombine` associativity/equivalence to append, kernel-checked `"123456789" → 0xCBF43926#32`, `ISIZE` mod `2^32` fold, 8-byte LE trailer round-trip, multi-member `decodeAllMembers` exact concatenation. | Algebraic bit-serial CRC-32 model; does not refine `crc32fast`'s PCLMULQDQ or slicing-by-8 tables. `MemberDecoder` is abstract here (instantiated in `BitDecoder.lean`). |
| `Wave5Composition.lean` | 625 | 28 | Wave 5 composition invariants bridging `WindowMap.allBytes`, `DirectAfterDeath` (`6A`), `Split-Direct 2T` 3-way `crcCombine` chaining, and `TokenReplay`. | Pure compositional theorems; does not model thread scheduling, `ExecMode::Barrier` vs `Pipelined`, or `f* = 0.61` runtime selection overhead. |
| `Huffman.lean` | 1053 | 24 | RFC 1951 §3.2.2/§3.2.7 `kraftCheck`, `validateLens` (strict precode; single-symbol len-1 exception for lit/len & dist; empty allowed for dist; EOB `256` required), canonical assignment, `PrefixFree`, and MSB-first `decodeHuff` soundness & determinism. | Pure linear-entry `HuffTable` lookup; does not prove equivalence to two-level `LB = 11`/`DB = 8` bit-reversed lookup tables (`build_opt_inline_rfc`) in Rust. |
| `BitDecoder.lean` | 3674 | 97 | Bit reader primitives (LSB/MSB), stored (`00`), fixed (`01`), and dynamic (`10`) Huffman decoders, cross-boundary `HLIT\|HDIST` repeats, `parseGzipHeader` + `verifyGzipFHCRC`, `decodeGzipMemberOne`, `rfc1952MemberDecoder : VerifiedMemberDecoder`, exact consumption, concatenation, kernel-checked 3-member + negative vectors. | Does **not** interpret `MTIME`, `XFL`, or `OS` metadata; does **not** constrain unused padding bits in the final partial byte before the trailer (`(endBit + 7) / 8`); not proved equivalent to `lean-zip`'s `Deflate.Spec.decode.go`. |
| `CostSemantics.lean` | 615 | 27 | `CostOps` commutative monoid (17 fields), `ParCost` work-span algebra, `resolveLZ77WithCost` noninterference, `token_stream_exact_size`, `m3a_vs_m0_aux_traffic_delta`, `encodeSymbols_cost_bridge`, bounded rewind counts (`runRingRewinds_w3_bound`, `runRingRewinds_w5_ht_bound`), `DirectAfterDeath` cost saving. | Abstract integer operation counts only; does not model CPU microarchitecture, L1/L2/L3 cache hierarchy, memory bandwidth, or wall-clock latency. |
| `EndToEnd.lean` | 1454 | 16 | Composes all Layer-1 modules: `selectW5Dispatch`, `prefilterDynamicBlock`, `discoverBlockCandidates`, `probeGzipHeader`, `decodeMemberChunks_eq_decodeDeflateStream` (arbitrary candidate lists incl. poisoned FPs), `replayChunksWithMode` over all 6 `W5DispatchPath`s, `decodeMemberSpeculative_eq_rfc1952`, `decodeStreamSpeculative_eq_rfc1952`, `probeGzipHeader_fake_immune`, resource bounds, kernel-checked 3-member all-dispatch theorem. | Explicitly lists remaining Layer-1 assumptions at lines 48–76: no Rust refinement, no concurrency/deadlock model, no streaming I/O or OOM model, no candidate-finder completeness/FP-retry bound, no PCLMULQDQ CRC-32 refinement, empirical `f* = 0.61`, W3 fresh-HT member-`k` header check, unconstrained final-byte padding bits, disabled ablation flags (`L983_FIX = false`, `DIRECT_C0 = false`, `W5DecoupledSpsc2t`, `Barrier`). |

---

## 5. Category I — Remaining Mathematical / Formalization Obligations

These obligations belong to formal specification/proof closure (independent of low-level SIMD/hardware calibration):

1. **Cross-equivalence to `lean-zip`'s `Deflate.Spec.decode.go`:**
   `lean/Zip/Spec/LZ77.lean` supplies `resolveLZ77`, not `Deflate.Spec.decode.go`. `Upigz.BitDecoder`
   implements RFC 1951 directly; formal equivalence against an external reference bit-decoder (`lean-zip`'s
   `Deflate.Spec.decode.go`) remains unproved.
2. **Block-finder heuristic hit-rate & worst-case FP retry bound (`max_fp_retries = 4`):**
   `EndToEnd.decodeMemberChunks_eq_decodeDeflateStream` proves soundness for *arbitrary* candidate lists,
   but there is no theorem bounding false-positive density, guaranteeing split discovery, or modeling W5's
   `max_fp_retries = 4` cap (`9104fcea:research/w5_candidate/src/lowthread/split_direct_2t.rs:56,72`).
3. **Speculative parallel multi-member header scanner (`probe_header_bounded`):**
   `EndToEnd.probeGzipHeader` mirrors `repaired_gzip::probe_header_bounded`, and `probeGzipHeader_fake_immune`
   proves embedded fake `0x1F 0x8B 0x08` bytes cannot corrupt sequential member framing, **but** the parallel
   speculative multi-member pre-scan/chunk-plan reconciliation loop (e.g., `cc8d2643`'s `ChunkPlan` /
   `find_chunks_repaired_after`) is not modeled end-to-end as a parallel schedule.
4. **Concurrency, weak-memory, lock-free SPSC, & bounded-queue deadlock freedom:**
   `std::thread::scope`, `Mutex`/`Condvar` bounded queues (`cap = t + 2`), `AtomicUsize` `Relaxed` ordering
   in `src/par.rs:112`, `Pipelined` vs `Barrier` interleavings, and `DecoupledSpsc2t` bounded-spin rings
   have no formal concurrency or progress/deadlock-freedom proof.
5. **`m3b_ctor` 4 KiB checkpoint emission wiring:**
   `BackwardPhi.lean:362` assumes a valid coarse checkpoint table `(cmdIdx, outPos)` as input; no Lean
   definition or proof yet connects a concrete `m3b_ctor` encoder emitting checkpoints every 4 KiB to
   `selectCheckpoint` / `traceBack_via_checkpoint_search`.
6. **`MTIME` / `XFL` / `OS` metadata & optional `FHCRC` on shipped `src/main.rs`:**
   `BitDecoder.parseGzipHeader` skips `MTIME`/`XFL`/`OS` without modeling their semantics (though RFC 1952
   allows ignoring them on decompression). Separately, shipped `src/main.rs:45-47` skips `FHCRC` without
   validating it (unlike Lean, W3, and W5).
7. **Strict vs permissive incomplete-tree delta vs shipped `src/fast.rs`:**
   Lean (`Huffman.lean:67-90`) and W5 (`cc8d2643`) enforce RFC 1951 §3.2.7 completeness with single-symbol
   len-1 and empty-distance exceptions. Shipped `src/fast.rs:230-232,767-768` (`dynamic_header`) allows
   multi-symbol incomplete trees via `build_slow`, while `src/fast.rs:848-850` (`dynamic_header_strict`)
   rejects valid single-symbol len-1 / empty-distance trees.
8. **`Option`-valued `traceBackChecked` wiring inside `EndToEnd`:**
   `EndToEnd.lean:1338` connects decoded chunks to total `BackwardPhi.traceBack` (which uses `!` partial
   indexing on out-of-range inputs) rather than `BackwardPhi.traceBackChecked` (`BackwardPhi.lean:685-843`).
   Wiring `traceBackChecked` into `EndToEnd` would eliminate relying on preconditions to distinguish error
   states (`none`) from legitimate short-history `some .bot`.
9. **`runRingItems` stored-block dispatch integration:**
   `RingLinear.lean:456-575` verifies `runRingItems` (supporting literal-slice stored items), but
   `EndToEnd.lean:785,1346` currently invokes `runRing` over symbol-expanded `c.map ofLZ77`.

---

## 6. Category II — Separate Deferred Programmes

These items are outside pure Layer-1 Lean proof distillation and require separate tooling/programmes:

1. **Layer 2 Rust Implementation Refinement:**
   - Translation validation or mechanized refinement linking `Upigz` models to Rust `fast_bce` / W5 code.
   - Bit-reversed two-level Huffman tables (`LB = 11`, `DB = 8`, `LIT_ENOUGH = 2342`, `DIST_ENOUGH = 402`).
   - SWAR/SIMD/AVX2-style copy loops (`l2_copy`, `u16`/`u8` overlapping copies), `u64` bit refills, and
     `IN_PAD = 16` / `64` trailing-zero safety across all callers.
   - Equivalence of `crc32fast` (PCLMULQDQ / slicing-by-8) to `StreamIntegrity.crc32`.
   - `Vec` growth, bomb-safe preallocation heuristics, OOM handling, and `Write` sink error/partial-write paths.
   - Disabled/ablation flags (`L983_FIX = false`, `DIRECT_C0 = false`, `W5DecoupledSpsc2t`, `Barrier`).
2. **Layer 3–4 CFAR Cost Integration & Physical Hardware Calibration:**
   - Connecting `CostSemantics.CostOps` counters end-to-end to `research/cost_model/model.py` and Cachegrind
     instruction/branch receipts.
   - Re-validating empirical thresholds (`W5_SPLIT_F_STAR = 0.61`, `W5_BYPASS_B2_BYTES = 1 MiB`) and
     L2-residency / bandwidth claims on physical Intel i9-10900K hardware (especially reconciling W5's
     384 KiB `u16` ring vs W3's 192 KiB `u16` ring).

# Algorithm Assumptions Audit & Layer Reconciliation

This document audits the checked Lean 4 reference formalization (`lean/Upigz/`, 19 modules,
`research/lean-proof-distillation` over base `4b6a97c`, adding `IndependentSpec.lean`,
`ScheduledDecode.lean`, and direct checkpoint/extinction/`directSuffixDecode` wiring in
`EndToEnd.replayTypedBlocksSplit2T`) against:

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
   dispatches, algebraic monoid laws, RFC 1951/1952 bit-level decoding/validation, bounded-retry
   boundary discovery, multi-member chunk-plan reconciliation, concrete 4 KiB checkpoint encoding,
   rolling bounded-ring replay, and sequentially consistent bounded-queue parallel scheduling.
   **Does not** prove properties of Rust machine code, memory layout, weak-memory atomics, SIMD
   intrinsics, OS threads, or I/O.
2. **Layer 2 — Production / Candidate Rust Refinement (`src/`, `ca4c8a7c`, `9104fcea`/`cc8d2643`):**
   Executable Rust implementations featuring `u64` bit refills, SWAR/AVX2-style copy loops, table-driven
   Huffman lookup (`LB = 11`, `DB = 8`), `IN_PAD` trailing zero padding, `crc32fast` SIMD kernels,
   bounded-memory rings, `std::thread::scope` parallelism, `Mutex`/`Condvar` queues, `AtomicUsize`
   coordination, heap allocation, and `Write` sinks. **No extraction or translation validation**
   currently connects Layer 2 to Layer 1.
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
| **`HLIT > 286` / `HDIST > 30`** | `BitDecoder.lean:1401` (`if hlit > 286 ∨ hdist > 30 then none`); `Huffman.lean:74-75,83-84` | `src/fast.rs:697-698` (`dynamic_header`, called by `tables` at `:684`): **unchecked**; `src/fast.rs:778` (`dynamic_header_strict`, called only by `par::find_block` via `header_ok` at `:635`): checked; `src/inflate.rs:314-315`: **unchecked** | `fast_bce.rs:663` (`dynamic_header_strict`) and `fast_bce.rs:791` (`dynamic_header`): **both check** `if hlit > 286 \|\| hdist > 30` | Inherits W3 checks; `research/w5_candidate/src/repairs/repaired_tables.rs` enforces RFC bounds via `build_opt_inline_rfc` (`cc8d2643`) | **Gap in shipped `src/`**: decode paths `src/fast.rs:697-698` and `src/inflate.rs:314-315` do not reject `HLIT > 286` / `HDIST > 30` |
| **Incomplete Huffman trees (single-symbol len-1 & empty dist vs multi-symbol incomplete)** | `Huffman.lean:67-90`: `precode` requires `kraftCheck == some 0`; `litLen` requires `left == 0` OR `(countNonZero == 1 ∧ blCount 1 == 1)` plus `lens[256] > 0`; `dist` allows `countNonZero == 0`, `left == 0`, OR `(countNonZero == 1 ∧ blCount 1 == 1)` | `src/fast.rs:229-231,127-204`: `build()` delegates **any** `left != 0` to `build_slow()` (permissive: accepts multi-symbol incomplete trees); only `dynamic_header_strict` (`:848-850`) rejects `!complete(...)` (and even rejects valid single-symbol len-1 / empty dist in `par::find_block` prefilter); `src/inflate.rs:107,359-360`: permissive `build` | `fast_bce.rs:673-674,731-732`: `dynamic_header_strict` enforces `codes_complete` (precode/lit/dist); `fast_bce.rs:856-857`: `dynamic_header` calls permissive `build` with `build_slow` fallback | `9104fcea:research/w5_candidate/src/repairs/repaired_tables.rs:95-103,167-189`: `build_opt_inline_rfc` rejects `nz == 0` unless `allow_empty` (`dist` only) and rejects `left != 0` unless `nz == 1 && count[1] == 1`. Commit `cc8d2643` deletes `build_slow` and enforces `build_opt_inline_rfc` across all W5 arms | **Aligned in Lean & W5 (`cc8d2643`)**; shipped `src/fast.rs` decode path is permissive on multi-symbol incomplete trees, while `dynamic_header_strict` is over-strict on single-symbol/empty trees |
| **`FHCRC` CRC-16 validation** | `BitDecoder.lean:2151-2159` (`verifyGzipFHCRC`: low 16 bits of `crc32 (bs.take pos)`); called by `parseGzipHeader` at `:2176` | `src/main.rs:45-47`: `gz_body` skips 2 bytes **without validating CRC-16** (and `src/main.rs:7` notes no CRC checks); `src/inflate.rs:271`: raw DEFLATE only | `m3a/gzip.rs:51-62`: validates `FHCRC` CRC-16 via `crc32fast::Hasher` | `research/w5_candidate/src/repairs/repaired_gzip.rs:71-83` (`parse_header_bounded`) and `:129-140` (`probe_header_bounded`): validates `FHCRC` CRC-16 strictly within `buf[..data_len]` | **Aligned in Lean, W3, W5**; **absent in shipped `src/main.rs`** |
| **Reserved `BTYPE = 11` & codes `286/287`, `30/31`** | `BitDecoder.lean:485-510` (fixed lit/len rejects `198..=199`, i.e., `286/287`), `:688-697` (fixed dist rejects `30/31` via `distBaseExtra = none`), `EndToEnd.lean:549-550` (`btype = n + 3 => none`) | `src/fast.rs:105-122` (`lit_entry`/`dist_entry` map `286/287`, `>= 30` to `INVALID`), `:692` (`_ => Err("invalid block type")`); `src/inflate.rs:77,363` (same) | `fast_bce.rs`: rejects `BTYPE = 11` and maps `286/287`/`30/31` to `INVALID` | `research/w5_candidate/src/repairs/repaired_tables.rs:56-77`: `lit_entry` (`_ => INVALID \| l`), `dist_entry` (`sym >= 30 => INVALID \| l`), rejects `BTYPE = 11` | **Aligned across all four** (for dynamic blocks, `HLIT <= 286` / `HDIST <= 30` excludes `286/287` and `30/31` structurally in Lean/W3/W5) |
| **Ring buffer stride (`65214` / `163518`)** | `EndToEnd.lean:103` (`w3RewindAt := window + 65214 = 97982`); `EndToEnd.lean:107` (`w5HTRewindAt := window + 163518 = 196286`); `RingReplay.lean:44,47` (matching constants); `CostSemantics.lean:372-380,518-528` (`ringStrideW3 = 65214`, `ringStrideW5HT = 163518`) | N/A (`src/par.rs` uses unbounded `Vec<u16>` `sym` buffer; no linear rewind ring) | `m3a/tokens.rs:20,35,40,124`: `R192K => WINDOW + 64*1024 - LIN_OUT_MARGIN` = `32768 + 65214 = 97982` (`98,304` `u16` = **192 KiB**) | `research/w5_candidate/src/highthread/tokens.rs:34-40`: `R192K => 196_608 - LIN_OUT_MARGIN` = `32768 + 163518 = 196286` (`196,608` `u16` = **384 KiB**) | **Reconciled explicitly** in Lean (`w3RewindAt` vs `w5HTRewindAt`). Note naming quirk in W5: `RewindSize::R192K` holds `196,608` `u16` entries (`384 KiB`), twice W3's `192 KiB` byte budget |
| **`LIN_OUT_MARGIN = 322`** | `EndToEnd.lean:34-35,102,106`: `LIN_OUT_MARGIN = 322` (`258 + 64`) | N/A (`src/fast.rs` uses `OUT_MARGIN` without linear ring) | `m3a/tokens.rs:11`: `LIN_OUT_MARGIN = 258 + 64 = 322` | `research/w5_candidate/src/highthread/tokens.rs:14`: `LIN_OUT_MARGIN = 322` | **Exact numeric match** across Lean, W3, and W5 |
| **Fresh HT dispatch retention (`selectW5Dispatch`)** | `EndToEnd.lean:133-141`: `mode = .fresh, t >= 3, compressedBytes >= 2 * max chunkBytes 65536` selects `.w3M3aTokenRing`; `mode = .stream` selects `.w5HighThread6A` | N/A (single-strategy `par::decompress`) | N/A (W3 is the retained implementation) | `9104fcea:research/w5_candidate/src/lib.rs:171-190,371-383`: `select_path` returns `HighThread`, and `decode_fresh_w5_candidate` routes it to `w3_m3a::decode_fresh_padded_composed_stats` (`W3RewindSize::R192K`) | **Exact dispatch match** between `EndToEnd.selectW5Dispatch` and W5 `lib.rs` (note: Lean's `w5HighThreadTokenRing` models the ablation arm explicitly as well) |
| **W3 fresh-HT member-0 vs member-`k` header check** | `EndToEnd.lean:1345-1364` (`decodeStreamSpeculative`) & `:2649-2684` (`decodeStreamCompositional`): full `parseGzipHeader` (incl. `FHCRC` and reserved flags) on **every** member `0, 1, ..., k` | `src/main.rs:26-49,51-77`: `gz_body` used for every member, but without `FHCRC`, reserved-flag, or bounds checks | `m3a/gzip.rs:7-64`: strict `parse_header` (checks magic, `CM=8`, `flg & 0xe0`, `FEXTRA`/`FNAME`/`FCOMMENT`, `FHCRC`), using unchecked `usize` additions (`at + 10`, `p + xlen`) | `9104fcea:research/w5_candidate/src/lib.rs:334-345,356,374`: `check_bounds` validates **member 0 only** via `research/w5_candidate/src/repairs/repaired_gzip.rs` (`parse_header_bounded`, checked arithmetic + `data_len`); members `k >= 1` on the retained W3 fresh-HT arm rely on W3's `m3a::gzip::parse_header` | **Documented boundary** (recorded in `EndToEnd.lean:74-76`): W5 `check_bounds` guards member 0 with `repaired_gzip`, while members `k >= 1` rely on `m3a::gzip` |

---

## 3. RFC 1951/1952 Validity vs Project Rejection Policy

This table separates what RFC 1951/1952 permits from what our Lean reference decoder, W3/W5 candidates, shipped `src/`, and Python stdlib (`gzip` / `zlib`) enforce or reject:

| Feature / Corner Case | RFC 1951 / 1952 | Lean Reference (`lean/Upigz/`) | W3 / W5 Candidates | Shipped `src/` | Python `gzip` / `zlib` |
|---|---|---|---|---|---|
| **`HLIT ≤ 286`, `HDIST ≤ 30`** | §3.2.7: codes `286–287` and `30–31` never occur in compressed data; header encodes `HLIT ∈ [257, 286]`, `HDIST ∈ [1, 30]` | Strict reject: `if hlit > 286 ∨ hdist > 30 then none` (`BitDecoder.lean:1401`) | W3 & W5 strict reject in `dynamic_header_strict`, `dynamic_header`, and `repaired_tables.rs` | `src/fast.rs:697-698` & `src/inflate.rs:314-315` **unchecked**; only `src/fast.rs:778` (`par::find_block`) checks | `zlib` / `gzip` reject (`adv_hlit_287/288`, `adv_hdist_31/32`) |
| **Single-symbol len-1 Huffman trees** | §3.2.7 explicitly allows a single distance code of length 1 (and decoders accept single-symbol len-1 lit/len EOB-only trees) | Accepted by `validateLens` (`Huffman.lean:81,90`) | W5 `repaired_tables.rs` accepts (`nz == 1 && count[1] == 1`) | `src/fast.rs` `build()` accepts via `build_slow()`; `dynamic_header_strict` (`:848-850`) **over-strictly rejects** in prefilter | `zlib` / `gzip` accept (`hand_dyn_single_sym_eob_only`, `hand_dyn_single_sym_dist_len1`) |
| **Empty distance tree (all zeros)** | §3.2.7 explicitly allows a single distance code of length 0 when no distance codes are used | Accepted by `validateLens` (`Huffman.lean:89`: `countNonZero lens == 0`) | W5 `repaired_tables.rs` accepts (`allow_empty` for `dist` only) | `src/fast.rs` `build()` accepts via `build_slow()`; `dynamic_header_strict` **over-strictly rejects** | `zlib` / `gzip` accept (`hand_dyn_empty_dist_tree`) |
| **Multi-symbol incomplete Huffman trees (`left > 0`, `nz ≥ 2`)** | §3.2.7 forbids incomplete trees except the single-symbol / empty-dist cases above | **Rejected** (`Huffman.lean:72,81,90`) | W3 `dynamic_header_strict` rejects (`dynamic_header` falls back to `build_slow`); W5 `cc8d2643` deletes `build_slow` and **rejects** across all arms | `src/fast.rs:229-231` & `src/inflate.rs:107` **permissively accept** via `build_slow()` | `zlib` / `gzip` reject (`adv_incomplete_{precode,litlen,dist}`) |
| **`EOB` symbol `256` length `> 0`** | §3.2.7: every lit/len tree must encode end-of-block `256` | **Rejected** if `lens[256] == 0` (`Huffman.lean:77`) | Strict reject in W3/W5 | Rejected on lookup if absent | `zlib` / `gzip` reject (`adv_missing_eob_256`) |
| **`FHCRC` CRC-16 (when `FLG & 0x02 != 0`)** | RFC 1952 §2.3.1: optional header field; if present, holds low 16 bits of header CRC-32 | **Strictly validated** (`BitDecoder.lean:2151-2159,2176`) | Strictly validated in W3 `m3a/gzip.rs:51-62` and W5 `repaired_gzip.rs:71-83,129-140` | **Skipped without validation** (`src/main.rs:45-47`) | `zlib` rejects; **Python `gzip.decompress` ignores `FHCRC`** (`adv_bad_fhcrc`) |
| **Reserved gzip `FLG` bits (`0xE0`)** | RFC 1952 §2.3.1: bits 5, 6, 7 are reserved and **must be zero** | **Strictly rejected** (`flg &&& 0xE0 != 0`) | Strictly rejected in W3 `m3a/gzip.rs` and W5 `repaired_gzip.rs` | Unchecked in `src/main.rs:31-48` | `zlib` rejects; **Python `gzip.decompress` accepts** (`adv_reserved_flg_0x{20,40,80}`) |
| **Reserved `BTYPE = 11` & codes `286/287`, `30/31`** | RFC 1951 §3.2.3, §3.2.5: reserved / invalid | **Rejected** (`BitDecoder.lean:485-510,688-697`, `EndToEnd.lean:549-550`) | Rejected in W3 and W5 (`repaired_tables.rs:56-77`) | Rejected (`src/fast.rs:105-122,692`, `src/inflate.rs:77,363`) | `zlib` / `gzip` reject (`adv_btype_11`, `adv_reserved_{litlen,dist}_*`) |
| **Trailing garbage / exact-EOF trailer** | RFC 1952 §2.2: a gzip file is a series of valid members; arbitrary non-gzip trailing bytes are invalid | **Rejected** (`decodeAllMembers` requires exact EOF) | Rejected on strict multi-member framing | `src/main.rs` expects valid member boundaries | `gzip.decompress` rejects; **`zlib.decompress(wbits=31)` accepts** and `decompressobj` leaves `unused_data=1` (`adv_trailing_garbage`) |
| **Unused padding bits in final partial byte** | RFC 1951 §3.2.3 / RFC 1952: remaining bits before byte-aligned trailer are ignored | **Unconstrained** (`trailerPos := (endBit + 7) / 8`, `BitDecoder.lean:2476`) | Unconstrained (`verify_deflate_end_bounded`) | Unconstrained | Ignored by `zlib` / `gzip` |
| **`MTIME`, `XFL`, `OS` metadata fields** | RFC 1952 §2.3.1: informational metadata; decompressors may ignore | **Skipped / uninterpreted** (`BitDecoder.parseGzipHeader`) | Skipped / uninterpreted | Skipped / uninterpreted (`src/main.rs:32`) | Ignored on `gzip.decompress` / `zlib.decompress` |
| **`CRC-32` & `ISIZE` mod `2^32` trailer** | RFC 1952 §2.3.1: mandatory 8-byte LE trailer check | **Strictly validated** (`verifyTrailer`) | Strictly validated in W3 / W5 | **Not validated** in `src/main.rs:7` | Strictly validated (`adv_bad_crc32`, `adv_bad_isize`, `adv_truncated_trailer`) |
| **Cross-boundary `HLIT \| HDIST` repeats (`16`/`17`/`18`) & overflow** | RFC 1951 §3.2.7: code lengths are decoded as a single sequence of length `HLIT + HDIST`; repeat `16` forbidden at index 0; overflow forbidden | **Accepted** across boundary; repeat-16 at index 0 and overflows **rejected** | W3 / W5 follow RFC 1951 single-sequence decoding | `src/fast.rs` / `src/inflate.rs` follow single-sequence decoding | `zlib` / `gzip` match Lean (`hand_dyn_cross_hlit_hdist_repeat{16,17}`, `adv_repeat*`) |

---

## 4. Differential Verification Receipt (`rfc_diff_vectors.json`, schema v3)

Executed via `python3 research/lean_distillation/rfc_diff_vectors.py` (using `lake --dir lean env lean`
with `#eval` and `#check` — zero `native_decide`), cross-checking Python stdlib (`gzip.decompress`,
`zlib.decompress(wbits=31)`, `zlib.decompressobj(wbits=31)`) against:

- `decodeAllMembers rfc1952MemberDecoder.toMemberDecoder` (all 77 vectors),
- `decodeStreamSpeculative` across **all 6** `W5DispatchPath`s (`[1, 13, 19, 999]` on all 59 base vectors; heavily poisoned 13-offset list `[1, 3, 5, 13, 18, 19, 23, 31, 64, 127, 255, 999, 99999]` on 17 large/compositional vectors + 9 representative adversarial vectors),
- `EndToEnd.decodeStreamCompositional` (`maxRetries = 4`, varied `chunkBytes ∈ {16, 64, 256}`) across `.direct1T`, `.w3M3aTokenRing`, `.w5HighThread6A`, and `.w5SplitDirect2T`,
- `MultiMemberPlan.decodePlannedStream` (varied `chunkBytes ∈ {16, 64, 256}`) and `probeHeaderCandidate`,
- `RingReplay.replayBlocksOnBoundedRing` at both `w3RewindAt = 97982` and `w5HTRewindAt = 196286`,
- `CheckpointEncoder.encodeCheckpoints4K` (validity, sortedness, gap bound `≤ 4354`), `extractWindowViaCheckpoints`, and `traceBackCheckedWithCheckpoints`,
- `ScheduledDecode.decodeStreamScheduled` across 4 core paths (`direct1T`, `w3M3aTokenRing`, `w5HighThread6A`, `w5SplitDirect2T`) and `cap ∈ {1, 2, 4}` (12 checks per stream) on 4 valid multi-member / fake-header streams and 3 multi-member adversarial streams,
- `EXT34K` (`large_3block_rle_34k_extinction`): genuine 3-block dynamic striped-RLE stream (`33,750` B uncompressed, block 0 = `33,024` B `> 32 KiB`, block 1 uses `dist=32768` & overlap `dist=10`, block 2 uses `dist=413` & `dist=1000`), verifying `extractChunkWindowMap4K? 32768 cP` → `isAllBytesB φP = true`, `directSuffixDecode cA (tailN 32768 p0) == some p1`, `decodeMemberScheduled 4 _ .w5SplitDirect2T 4 64 bs == some (expected, [])`, and `encodeCheckpoints4K 32768` emitting **9 checkpoints** with max gap `4128 ≤ 4354` B,
- Headline `#check`s across `BoundaryDiscovery`, `MultiMemberPlan`, `ParallelSchedule`, `EndToEnd`, `IndependentSpec`, and `ScheduledDecode`, plus all 6 explicit counterexample / fake-header witnesses.

Receipt totals:

- **Total vectors:** `77` (`59` base [`28` valid + `31` adversarial] + `18` large/compositional valid)
- **Valid vectors:** `46` total, **`0` mismatches** (all 28 original vectors + 12 genuine 1 KiB–3.3 KiB multi-block dynamic `zlib` streams across levels `1, 6, 9` + 3 embedded fake-header streams + `multimember_dyn_stored_fixed_fhcrc` `[2, 0, 1, 2]` + `multimember_6_mixed_fhcrc_fakehdr` with in-window fake header at local offset `23 ≥ 18` + `large_3block_rle_34k_extinction` `[2, 2, 2]`)
- **Speculative dispatch parity checks:** **`456 / 456`** (`(59 + 17) × 6` paths, all matching)
- **Compositional dispatch parity checks (`decodeStreamCompositional`, `maxRetries = 4`):** **`68 / 68`** (`17 × 4` paths, all matching)
- **Planned multi-member checks (`decodePlannedStream`):** **`17 / 17`**
- **Fake-header wire probe triggers (`probeHeaderCandidate`):** **`3 / 3`** (`embedded_fake_header_stored` at byte `15`, `embedded_fake_header_dyn_stored_probe` at byte `140`, `multimember_6_mixed_fhcrc_fakehdr` at in-window local offset `23 ≥ scanStart = 18`)
- **Bounded-ring block replay (`RingReplay.replayBlocksOnBoundedRing`):** **`14 / 14`** at `w3RewindAt = 97982` **and** **`14 / 14`** at `w5HTRewindAt = 196286` (exact output bytes, `crc32`, and `isize`)
- **4 KiB checkpoint encoder (`encodeCheckpoints4K`):** **`14 / 14`** base single-member checks (plus `EXT34K` verified separately with `9` checkpoints), max gap **`4128 ≤ 4354`** bytes
- **Checkpointed window extraction (`extractWindowViaCheckpoints`):** **`2 / 2`**; **tail traceback (`traceBackCheckedWithCheckpoints`):** **`1 / 1`**
- **Scheduled concrete pipeline checks (`ScheduledDecode.decodeStreamScheduled`, 4 paths × `cap ∈ {1, 2, 4}`):** **`7 / 7`** streams (`84 / 84` path×cap checks: 4 valid multi-member / fake-header streams + 3 adversarial multi-member streams)
- **34 KiB dynamic extinction & `Split-Direct 2T` check (`EXT34K`):** **`PASS`** (`9` checkpoints, max gap `4128 ≤ 4354`, `φP` all-bytes `true`, `directSuffixDecode cA` `true`, `decodeMemberScheduled .w5SplitDirect2T` `true`)
- **Adversarial rejection:** **`31 / 31`** rejected by Lean reference decoder, **`31 / 31`** rejected by all 6 speculative dispatch paths; **`9 / 9`** heavily poisoned adversarial vectors (13 poisoned offsets) rejected by all 6 speculative paths, all 4 compositional paths, and `decodePlannedStream`
- **Explicit counterexample/theorem checks:** **`6 / 6`** (`#check` + `#eval`)
- **Lean `#eval` runtime:** **`59.78s`**
- **Rust `semantics_check` twin (`CARGO_TARGET_DIR=/tmp/upigz-semcheck-target`):** `26/26` unit tests + all 5 suites `ALL CHECKS PASSED`, including a `67,126`-byte 3-block dynamic extinction stream (`phi_p` & `phi_a` both all-bytes), in-window fake header at offset `23 ≥ 18`, and non-oracle `ScheduledDecode` (`cap ∈ {1, 2, 4}`, `18` valid + `12` malformed runs).
- **Explicit `zlib` / `gzip` vs Lean strictness differences (8 documented, not hidden):**
  - `adv_bad_fhcrc`: Python `gzip.decompress` accepted (ignores `FHCRC`), whereas `zlib` and Lean reject.
  - `adv_reserved_flg_0x20`, `adv_reserved_flg_0x40`, `adv_reserved_flg_0x80`: Python `gzip.decompress` accepted (does not reject reserved `FLG` bits), whereas `zlib` and Lean reject.
  - `adv_trailing_garbage`: `zlib.decompress(wbits=31)` accepted (`len=2`) and `zlib.decompressobj(wbits=31)` reached `eof=True` with `unused_data=1`.
  - `adv_mm_truncated_member2`, `adv_mm_bad_crc_member2`, `adv_mm_bad_isize_member2`: single-shot `zlib.decompress(wbits=31)` / `decompressobj` accepted member 1 (`len=2`) leaving member 2 unconsumed (`unused_data ∈ {20, 23}`), whereas `gzip.decompress` and Lean `decodeAllMembers` / `decodeStreamScheduled` reject the stream.

---

## 5. Module-by-Module Audit of All 19 `Upigz` Lean Modules

Line and theorem counts below match `python3 research/lean_distillation/audit.py --repo-root .` verbatim
(`23,430` total lines, `20,255` code lines; `584` public / `252` private / `836` total source theorems;
`368` definition-like declarations; `5` distinct Mathlib imports; zero `sorry`, zero `admit`, zero
`native_decide`, zero `bv_decide`, zero custom `axiom` declarations in executable proof code).
Elaborated constant/axiom counts are recorded in `research/lean_distillation/gapclosure_axioms.txt`.

| Module (`lean/Upigz/`) | Lines | Public Theorems | What It Proves | Exact Remaining Assumptions / Hypotheses / Scope Boundaries |
|---|---:|---:|---|---|
| `BitPack.lean` | 60 | 8 | Pure `Nat` bitfield packing/unpacking (`(hi <<< k) \|\|\| lo`) lemmas (`pack2_shiftRight`, `pack2_and_mask`, `pack2_lt`, `pack2_reconstruct`). | Pure `Nat` arithmetic only; does not model fixed-width machine overflow or Rust shifts. |
| `Speculative.lean` | 249 | 15 | Generic `resolve` over arbitrary inhabited alphabet `α`, exact equality `resolve_byte` against `Deflate.Spec.resolveLZ77`, naturality `resolve_map`, marker-substitution theorem `speculative_resolve`, `copied_suffix_window`. | Assumes symbol stream is already decoded; does not prove equivalence to unvendored `lean-zip` `Deflate.Spec.decode.go`. |
| `Composition.lean` | 1789 | 70 | `WindowMap n` endomorphism monoid & `MulAction`, suffix-window reduction, `activeDom` minimality, marker extinction (`dead_marker_*`), short-history exactness, `decodeUntilStop` monotonicity, chaining, false-positive rejection, fallback merge. | Parameterized by abstract `BlockDecoder` interface; does not bound candidate-finder miss rate or FP density (see `BoundaryDiscovery` counterexamples). |
| `TokenReplay.lean` | 976 | 33 | 32-bit packed `TokenCmd` bijection (`packCmd`/`unpackCmd`), multi-sentinel `flushLits`, `replayTokens` exact equivalence to `resolveLZ77`, `encodeSymbols` literal need & 8-byte zero-pad invariance. | Pure `List`/`Nat` model; does not verify Rust `Vec` capacity growth, AVX2 unaligned loads, or `lp > lits_safe` scalar-tail branching. |
| `RingLinear.lean` | 599 | 24 | Linear-rewind ring (`rewindIfFull`, `runRing`, `runRingItems`) preserves trailing `n`-entry window identically to unbounded `resolve`/`resolveLZ77` for any `rewindAt ≥ n`, including overlapping copies and multiple rewinds; length ceiling `max r.length (rewindAt + 258)`. | Assumes caller provides `n ≤ r.length` and `distsWithinLZ77 n`. |
| `BackwardPhi.lean` | 859 | 26 | Demand-driven backward resolution (`traceBack`, `traceBackChecked`), `remap_match_lt`, checkpoint jumps (`selectCheckpoint`, `traceBack_via_checkpoint_search`), separation of errors (`none`) from legitimate short-history `some .bot`. | `EndToEnd.decodeMemberSpeculative_windowMap_and_backwardPhi` still references total `traceBack`; `CheckpointEncoder` + `EndToEnd.replayTypedBlocks6AAux` / `replayTypedBlocksSplit2T` use Option-valued `traceBackCheckedWithCheckpoints`. |
| `StreamIntegrity.lean` | 652 | 43 | IEEE 802.3 CRC-32 (`0xEDB88320`) `GF(2)` linearity, `CrcChunk` monoid & `crcCombine` associativity/equivalence to append, kernel-checked `"123456789" → 0xCBF43926#32`, `ISIZE` mod `2^32` fold, 8-byte LE trailer round-trip, multi-member `decodeAllMembers` exact concatenation. | Algebraic bit-serial CRC-32 model; does not refine `crc32fast`'s PCLMULQDQ or slicing-by-8 tables. `MemberDecoder` is abstract here (instantiated in `BitDecoder.lean`). |
| `Wave5Composition.lean` | 625 | 28 | Wave 5 composition invariants bridging `WindowMap.allBytes`, `DirectAfterDeath` (`6A`), `Split-Direct 2T` 3-way `crcCombine` chaining, and `TokenReplay`. | Pure compositional theorems; does not model Rust weak-memory atomics, `std::thread::scope`, or `f* = 0.61` runtime selection overhead. |
| `Huffman.lean` | 1053 | 24 | RFC 1951 §3.2.2/§3.2.7 `kraftCheck`, `validateLens` (strict precode; single-symbol len-1 exception for lit/len & dist; empty allowed for dist; EOB `256` required), canonical assignment, `PrefixFree`, and MSB-first `decodeHuff` soundness & determinism. | Pure linear-entry `HuffTable` lookup; does not prove equivalence to two-level `LB = 11`/`DB = 8` bit-reversed lookup tables (`build_opt_inline_rfc`) in Rust. |
| `BitDecoder.lean` | 3674 | 97 | Bit reader primitives (LSB/MSB), stored (`00`), fixed (`01`), and dynamic (`10`) Huffman decoders, cross-boundary `HLIT\|HDIST` repeats, `parseGzipHeader` + `verifyGzipFHCRC`, `decodeGzipMemberOne`, `rfc1952MemberDecoder : VerifiedMemberDecoder`, exact consumption, concatenation, kernel-checked 3-member + negative vectors. | Does **not** interpret `MTIME`, `XFL`, or `OS` metadata; does **not** constrain unused padding bits in the final partial byte before the trailer (`(endBit + 7) / 8`). Equivalence to internal declarative `IndependentSpec` is proved; unvendored external `lean-zip` `Deflate.Spec.decode.go` remains external. |
| `CostSemantics.lean` | 615 | 27 | `CostOps` commutative monoid (17 fields), `ParCost` work-span algebra, `resolveLZ77WithCost` noninterference, `token_stream_exact_size`, `m3a_vs_m0_aux_traffic_delta`, `encodeSymbols_cost_bridge`, bounded rewind counts (`runRingRewinds_w3_bound`, `runRingRewinds_w5_ht_bound`), `DirectAfterDeath` cost saving. | Abstract integer operation counts only; does not model CPU microarchitecture, cache hierarchy, memory bandwidth, or wall-clock latency. |
| `BoundaryDiscovery.lean` | 1845 | 17 | Concrete bit-level probes (`prefilterDynamicBits`, `probeStoredBlock`), bounded retry with deterministic exact fallback (`runWithBoundedRetry`, `runWithBoundedRetryPartitions`, `runWithBoundedRetry_retries_le`, `runWithBoundedRetry_sound`, `runWithBoundedRetry_eq_decodeDeflateStream`, `runWithBoundedRetry_none_iff`), bit-level suffix independence (`bitEqFrom`, `decodeDeflateBlockStep_suffix_only`, `decodeUntilStop_suffix_only`, `genuine_start_exact_cursor`), and **3 explicit counterexamples**. | Proves **no** heuristic completeness and **no** false-positive density bound (both disproved by counterexample). |
| `MultiMemberPlan.lean` | 930 | 14 | Speculative multi-member header scanner & chunk planner (`MemberChunkPlan`, `probeHeaderCandidate`, `findNextHeaderCandidate`, `buildMemberChunkPlan`), reconciliation loop (`reconcileChunkPlan`, `planAndDecodeMember`, `decodePlannedMember`, `decodePlannedStream`), `fake_embedded_header_cannot_commit`, `embeddedFakeHeaderMember_triggers_probe`, and `embedded_fake_header_reconciled_vector` (docstring corrected to clarify `scanStart = 18 > 15`). | Models deterministic planned reconciliation; does not model parallel OS-thread speculative prefetch racing or Rust unchecked arithmetic in W3's `m3a/gzip.rs`. |
| `CheckpointEncoder.lean` | 668 | 14 | Concrete stride-parameterized checkpoint encoder (`encodeCheckpoints`, `encodeCheckpoints4K` with `checkpointStride4K = 4096`), `encodeCheckpoints_all_valid`, `encodeCheckpoints_checkpoints_nonempty`, `encodeCheckpoints_sorted`, `encodeCheckpoints4K_deflate_gap_bound` (`≤ 4354` bytes), Option-valued `traceBackCheckedWithCheckpoints`, and `extractWindowViaCheckpoints`. | Pure functional model; does not refine Rust heap representation or cache locality of `m3b_ctor`. |
| `RingReplay.lean` | 950 | 24 | Rolling bounded linear-ring replay (`RingSync`, `pushStoredRing`, `runRingItemsEmit`, `replayTokensOnRing`, `replayChunkOnBoundedRing`, `replayBlocksOnBoundedRing`), `replayTokensOnRing_zero_pad_invariance`, `replayBlocksOnBoundedRing_eq_resolveLZ77`, instantiated at `w3RewindAt = 97982` and `w5HTRewindAt = 196286`. | Pure `List UInt8` ring state; does not refine Rust `Vec<u16>` capacity, SIMD/SWAR overlapping copies, or `IN_PAD` buffer safety. |
| `ParallelSchedule.lean` | 1014 | 23 | Sequentially consistent bounded-queue out-of-order pipeline (`PipeConfig`, `PipeState`, `PipeStep`, `PipeInv`), `pipeInv_init`, `pipeInv_preserved`, `pipeInv_queue_bound`, `pipe_deadlock_free`, `pipe_step_decreases_rank`, `pipe_terminates_fair`, `pipe_ordered_publication_sound`, `pipe_malformed_fails_cleanly`, `naive_pool_deadlock_counterexample`, and `split2T_pipelined_eq_barrier`. | Generic `PipeConfig` oracle model; instantiated concretely without oracle assumptions in `ScheduledDecode.lean`. Still requires fair scheduling for liveness; no weak-memory / `Mutex` / `Condvar` refinement. |
| `EndToEnd.lean` | 3209 | 42 | Composes the decoder, replay, checkpoint, discovery, and scheduling stack: `selectW5Dispatch`, speculative & compositional pipelines, direct `replayTokensOnRing` wiring, direct `extractChunkWindowMap4K?` wiring in `replayTypedBlocks6AAux`, **real checkpointed `isAllBytesB` + `directSuffixDecode` + `crcCombine` wiring in `replayTypedBlocksSplit2T`** (with bounded-ring fallback), `replayTypedBlocksSplit2T_matches_pipelined_and_barrier`, `split2T_checkpoint_extinction_kernel`, `compositional_parallel_closure`, and `compositional_vectors_kernel`. | `replayChunkTokenRing` retains legacy fallback when `¬ distsWithinB window c`; `replayTypedBlocks6AAux` and `replayTypedBlocksSplit2T` gate `directSuffixDecode` on `window ≤ ring.length && distsWithinB && isAllBytesB`; non-compositional `decodeMemberSpeculative_windowMap_and_backwardPhi` still references total `traceBack`. |
| `IndependentSpec.lean` | 2442 | 37 | Independent **fuel-free inductive/relational** RFC 1951/1952 specification over a flat bit stream (`TakesBits`, `lsbVal`, `msbVal`, `kraftWeightedSum`, `HuffCodeRel`, closed-form canonical `fixedLitLenEntries`/`fixedDistEntries`, verbatim `rfcLengthTable`/`rfcDistTable`, `StoredBlockRel`, `HuffBodyRel`, `FixedBlockRel`, `ValidLensRel`, `CodeLengthsRel`, `DynamicHeaderRel`, `DynamicBlockRel`, `DeflateBlockRel`, `DeflateStreamRel`, `GzipHeaderRel`, `GzipMemberRel`, `GzipStreamRel`), bidirectional `↔` equivalences (`decodeGzipMemberOne_iff_GzipMemberRel`, `decodeAllMembers_iff_GzipStreamRel`), determinism, exact consumption, and multi-member concatenation. | Internal independent declarative/relational specification inside this repo; does **not** prove equivalence to unvendored external `lean-zip` `Deflate.Spec.decode.go` (which is not present in `lean/Zip/Spec/`). `ReadPrecodeLensRel` wraps `readPrecodeLens`. |
| `ScheduledDecode.lean` | 1221 | 18 | Concrete **non-oracle** scheduled pipeline connecting `ParallelSchedule` directly to `EndToEnd`: per-chunk segmentizers across all 6 dispatch paths (`replayTypedBlocksToSegments`, `replayTypedBlocksToSegments_flatten`, `replayBlocksSplit2TToSegments_len3`), concrete `memberPipeChunks`/`memberPipeConfig`, real trailer check directly against `st.foldedCrc`/`st.foldedIsize` (`finalizeScheduledMember`), `scheduledMember_terminal_eq_rfc1952`, `scheduledMember_terminal_iff_independentSpec`, `scheduledMember_terminates_fair`, `scheduledMember_split2T_matches_pipelined_and_barrier`, computable out-of-order executor (`schedStep`, `runPipeToTerminal`), `decodeMemberScheduled` / `decodeStreamScheduled`, `selectW5Dispatch_scheduled_eq_rfc1952` (`cap = threads + 2`), `scheduled_multimember_composition_and_publication`, `gap_closure_unified_theorem`, and kernel witnesses (`inWindowFakeHeaderMember_hits_scanner`, `scheduled_vectors_kernel`). | Liveness (`scheduledMember_terminates_fair`) still assumes a **fair scheduler** (no adversarial OS starvation). Models sequentially consistent small-step interleavings over concrete decoded segments, **not** Rust weak-memory atomics, `Mutex`/`Condvar`, or `std::thread::scope`. |

---

## 6. Previously Open Obligations — Now **CLOSED** (with Explicit Counterexamples)

All prior Category I compositional obligations **and** the three follow-on gap-closure obligations are
now **CLOSED** at Layer 1 and bundled into `Upigz.ScheduledDecode.gap_closure_unified_theorem` (alongside
`Upigz.EndToEnd.compositional_parallel_closure`):

1. **CLOSED — Bounded FP retry cap (`max_fp_retries = 4`), bit-level boundary probes, and suffix independence (`Upigz.BoundaryDiscovery`):**
   - With explicit counterexamples `prefilter_not_complete_counterexample`, `prefilter_false_positive_counterexample`, and `retry_cap_exhaustion_counterexample`.
2. **CLOSED — Speculative multi-member header scanner & chunk-plan reconciliation (`Upigz.MultiMemberPlan`):**
   - Including `embeddedFakeHeaderMember_triggers_probe` (offset `15`), `embedded_fake_header_reconciled_vector` (docstring corrected: `scanStart = 18 > 15`), `inWindowFakeHeaderMember_hits_scanner` (local offset `23 ≥ 18`), `embedded_fake_header_dyn_stored_probe` (offset `140`), and `multimember_6_mixed_fhcrc_fakehdr` (in-window local offset `23 ≥ 18`).
3. **CLOSED — Concrete 4 KiB checkpoint emission (`m3b_ctor`) & Option-valued `traceBackChecked` wiring (`Upigz.CheckpointEncoder`):**
   - Wired directly into both `EndToEnd.replayTypedBlocks6AAux` and `EndToEnd.replayTypedBlocksSplit2T`.
4. **CLOSED — Rolling bounded linear-ring replay & `runRingItemsEmit` stored-block dispatch (`Upigz.RingReplay` + `EndToEnd.replayChunkTokenRing`).**
5. **CLOSED — Real `Split-Direct 2T` checkpointed extinction & `directSuffixDecode` wiring (`EndToEnd.replayTypedBlocksSplit2T`):**
   - Upgraded body (exact signature preserved) runs `extractChunkWindowMap4K?` + `isAllBytesB` + `directSuffixDecode` on both middle `(btA, cA)` and suffix `rest`, threading `crcP`/`szP`/`crcA`/`szA` via `crcCombine`, with bounded-ring fallback when extinction/window preconditions do not hold. Proved in `replayTypedBlocksSplit2T_eq_resolveLZ77` and `replayTypedBlocksSplit2T_matches_pipelined_and_barrier`, and kernel-checked in `split2T_checkpoint_extinction_kernel`.
6. **CLOSED — Independent fuel-free relational RFC 1951/1952 specification (`Upigz.IndependentSpec`):**
   - Direct flat-bit relational specification (`TakesBits`, `kraftWeightedSum`, `HuffCodeRel`, canonical fixed tables, verbatim RFC length/distance tables, inductive grammar relations `StoredBlockRel`..`GzipStreamRel`) with bidirectional `↔` equivalences (`decodeGzipMemberOne_iff_GzipMemberRel`, `decodeAllMembers_iff_GzipStreamRel`), determinism, exact consumption, and multi-member concatenation.
7. **CLOSED (SC model) — Concrete non-oracle scheduled pipeline & real trailer publication (`Upigz.ScheduledDecode`):**
   - Eliminates `PipeConfig.chunks` oracle assumptions by constructing `memberPipeChunks` directly from `parseGzipHeader` + `planAndDecodeTypedMember` + `replayTypedBlocksToSegments` across all 6 dispatch paths, validating the trailer directly against `st.foldedCrc`/`st.foldedIsize` (`finalizeScheduledMember`), providing a computable out-of-order bounded-queue executor (`schedStep`, `runPipeToTerminal`, `decodeMemberScheduled`, `decodeStreamScheduled`), and proving schedule independence, exact consumption, W5 dispatch (`cap = threads + 2`), and multi-member `crcCombine`/`isize` publication (`scheduled_multimember_composition_and_publication`).
8. **CLOSED (validation) — Genuine `>32 KiB` extinction & in-window fake-header tests (`rfc_diff_vectors.json` schema v3, Rust `semantics_check`):**
   - Lean `#eval` validates `large_3block_rle_34k_extinction` (`33,750` B, 9 checkpoints, max gap `4128 ≤ 4354`, `φP` all-bytes, `directSuffixDecode`, `decodeMemberScheduled .w5SplitDirect2T`), `multimember_6_mixed_fhcrc_fakehdr` (in-window fake header at local offset `23 ≥ 18`), 13 poisoned offsets, and `ScheduledDecode` across 4 paths × `cap ∈ {1, 2, 4}`. Rust `semantics_check` validates a `67,126`-byte 3-block dynamic extinction stream (both `φP` and `φA` all-bytes) alongside the in-window fake-header and non-oracle scheduled checks.

---

## 7. Category I — Honest Remaining Mathematical / Scope Assumptions

The following obligations remain **open** and are explicitly distinguished from what is closed:

1. **External unvendored `lean-zip` `Deflate.Spec.decode.go` equivalence:**
   `lean/Zip/Spec/LZ77.lean` supplies `resolveLZ77`, not `Deflate.Spec.decode.go`. `IndependentSpec.lean`
   proves bidirectional equivalence between `BitDecoder` and an *internal* fuel-free declarative/relational
   RFC 1951/1952 specification, **not** against an external unvendored `lean-zip` bit decoder.
2. **Fair-scheduling liveness assumption (`ParallelSchedule.lean`, `ScheduledDecode.lean`):**
   `scheduledMember_terminates_fair` requires an explicit fair scheduler (`sched`) guaranteeing progress on
   non-terminal states; it provides no adversarial OS thread-starvation guarantee.
3. **`ReadPrecodeLensRel` in `IndependentSpec.lean`:**
   `ReadPrecodeLensRel` currently delegates to `BitDecoder.readPrecodeLens` rather than re-specifying the
   19-entry `CL_ORDER` loop as an inductive relation.
4. **RFC 1951/1952 validity vs project/stdlib rejection policy (`MTIME`/`XFL`/`OS`, `FHCRC`, incomplete trees, padding bits):**
   - `parseGzipHeader` skips `MTIME`/`XFL`/`OS` (permitted by RFC 1952 on decompression).
   - Final partial-byte padding bits before `(endBit + 7) / 8` remain unconstrained.
   - Shipped `src/main.rs:45-47` skips `FHCRC` and reserved-flag validation; shipped `src/fast.rs` / `src/inflate.rs` decode paths accept multi-symbol incomplete trees via `build_slow`, while `dynamic_header_strict` over-strictly rejects valid single-symbol len-1 / empty-dist trees.
5. **Minor internal fallbacks (`EndToEnd.lean`):**
   - `replayChunkTokenRing` retains a legacy fallback to unbounded `replayTokens` when `¬ distsWithinB window c` (unreachable for valid RFC 1951 streams).
   - `replayTypedBlocks6AAux` and `replayTypedBlocksSplit2T` gate `directSuffixDecode` on `window ≤ ring.length && distsWithinB && isAllBytesB`, falling back to `replayChunkOnBoundedRing` / `replayBlocksOnBoundedRingGo` otherwise.
   - Non-compositional `decodeMemberSpeculative_windowMap_and_backwardPhi` still references total `BackwardPhi.traceBack`.
6. **W3 fresh-HT member-`k` header check (`9104fcea:research/w5_candidate/src/lib.rs:334-345,356,374`):**
   `check_bounds` validates member 0 with `repaired_gzip::parse_header_bounded`, while members `k ≥ 1` on the retained W3 fresh-HT arm rely on W3's `m3a::gzip::parse_header` (unchecked `usize` additions).
7. **Heuristic completeness & FP-density bounds (explicitly unclaimed):**
   Neither `prefilterDynamicBits` completeness nor a worst-case FP-density bound holds in general (disproved by `prefilter_not_complete_counterexample`, `prefilter_false_positive_counterexample`, and `retry_cap_exhaustion_counterexample`).

---

## 8. Category II — Separate Deferred Programmes

These items are outside pure Layer-1 Lean proof distillation and require separate tooling/programmes:

1. **Layer 2 Rust Implementation Refinement:**
   - Translation validation or mechanized refinement linking `Upigz` models to Rust `fast_bce` / W5 code.
   - Weak-memory / lock-free concurrency refinement: `AtomicUsize` (`Relaxed`/`Acquire`/`Release`),
     `Mutex`/`Condvar` wakeup correctness & spurious wakeups, `std::thread::scope` panic/join semantics,
     and `DecoupledSpsc2t` bounded-spin rings.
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

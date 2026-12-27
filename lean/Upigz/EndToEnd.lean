import Zip.Spec.LZ77
import Upigz.BitPack
import Upigz.Speculative
import Upigz.Composition
import Upigz.TokenReplay
import Upigz.RingLinear
import Upigz.BackwardPhi
import Upigz.StreamIntegrity
import Upigz.Wave5Composition
import Upigz.BitDecoder

/-!
# End-to-End Correctness Closure (`Upigz.EndToEnd`)

Composes the verified Layer-1 modules into a single non-vacuous end-to-end speculative
parallel gzip decoder and proves exact observational equality against the sequential
RFC 1951 / RFC 1952 reference decoder `Upigz.BitDecoder.decodeGzipMemberOne` and
`Upigz.StreamIntegrity.decodeAllMembers rfc1952MemberDecoder.toMemberDecoder`.

## Verified pipeline stages
1. **Boundary discovery & false-positive recovery:** `prefilterDynamicBlock`,
   `discoverBlockCandidates`, `probeGzipHeader`, `runChunkedPartitions`, and
   `decodeMemberChunks`, with `decodeMemberChunks_eq_decodeDeflateStream` holding for
   *arbitrary* candidate lists (empty, unsorted, duplicate, or poisoned false positives)
   and `probeGzipHeader_fake_immune` showing embedded fake `0x1F 0x8B 0x08` bytes cannot
   corrupt member framing.
2. **Reviewed W3/W5 dispatch modes (`W5DispatchPath`, `selectW5Dispatch`):** exact mirror
   of `cc8d2643:research/w5_candidate/src/lib.rs` with reconciled ring thresholds
   `w3RewindAt = 32768 + 65214 = 97982` (192 KiB ring, `LIN_OUT_MARGIN = 322`) and
   `w5HTRewindAt = 32768 + 163518 = 196286` (384 KiB ring, `LIN_OUT_MARGIN = 322`).
3. **Non-vacuous replay paths (`replayChunksWithMode`):**
   - `direct1T` / `fallbackDirect`: sequential `resolveLZ77` + `crc32` + `isize`.
   - `w3M3aTokenRing` / `w5HighThreadTokenRing`: per-chunk `encodeSymbols`, 8-byte
     zero-padded `replayTokens`, `RingLinear.runRing` at `w3RewindAt` / `w5HTRewindAt`,
     `crcCombine` fold, and `isize` fold.
   - `w5HighThread6A`: checks marker extinction (`φ.allBytes`) via `chunkWindowMap` and
     switches to `directSuffixDecode` + `crcCombine` + `isize` fold on the suffix.
   - `w5SplitDirect2T`: splits chunks into `(prefix, tokA, tokB)`, checks extinction on
     prefix/midpoint windows, runs `directSuffixDecode` or 8-byte zero-padded token replay,
     and combines CRC-32 three ways.
4. **Top-level theorems:** `decodeMemberSpeculative_eq_rfc1952`,
   `decodeStreamSpeculative_eq_rfc1952`, `selectW5Dispatch_eq_rfc1952`,
   `decodeMemberSpeculative_windowMap_and_backwardPhi`,
   `decodeMemberSpeculative_resource_bounds`, and kernel-checked
   `endToEnd_three_member_all_dispatches` (covering stored, fixed, and dynamic+FHCRC
   members with poisoned false-positive offsets, corrupted FHCRC, and trailing garbage).

## Remaining Layer-1 assumptions / gaps (honest inventory)
Item #1 from the blueprint (dynamic Huffman `BTYPE = 10` and RFC 1952 `FHCRC` CRC-16
validation) is now **CLOSED** in `Upigz.BitDecoder`. The following remain outside pure
Layer-1 Lean semantics:
2. **Rust-to-Lean refinement:** no extraction or translation validation binds the Rust
   crates (`research/integration_candidate`, `research/w5_candidate`) to these pure Lean
   models (e.g., SWAR bit-tricks, table-driven Huffman `build_opt_inline_rfc`, SIMD/L2
   copies, `u64` bit refills, `IN_PAD = 16`/`64` bounds safety).
3. **Concurrency & deadlock freedom:** `std::thread::scope`, `Mutex`/`Condvar` bounded
   queues (`cap = t + 2`), `AtomicUsize` ordering in `par_for_strict`, `Pipelined` vs
   `Barrier` interleavings, and `DecoupledSpsc2t` bounded-spin rings are not modeled.
4. **Streaming I/O & allocation:** `Write` sink failures, partial writes, bomb-safe
   preallocation heuristics, `Vec` growth, and OOM behavior are outside total `List UInt8`
   semantics (whereas `isize` mod `2^32` wraparound arithmetic is proved).
5. **Candidate-discovery completeness & worst-case cost:** `prefilterDynamicBlock`,
   `discoverBlockCandidates`, and `probeGzipHeader` are soundness-neutral; pure semantics
   does not guarantee optimal splits or bound repeated FP retries (`max_fp_retries = 4`).
6. **Hardware/FFI CRC-32:** `StreamIntegrity.crc32` is an algebraic IEEE 802.3 model;
   equivalence to `crc32fast`'s PCLMULQDQ / slicing-by-8 kernels is outside Lean.
7. **Empirical split fraction (`f* = 0.61`):** `W5_SPLIT_F_STAR` is a performance tuning
   parameter; correctness is independent of split position.
8. **W3 fresh-HT multi-member header check:** `decode_fresh_w5_candidate` guards member 0
   with `repaired_gzip::parse_header_bounded`; subsequent members on the W3 fresh-HT arm
   rely on W3's `m3a::gzip` parser.
9. **Final-byte unused padding bits:** `trailerPos := (endBit + 7) / 8` rounds up to the
   byte boundary without constraining unused padding bits in the final partial byte,
   matching RFC 1951/1952 and `verify_deflate_end_bounded`.
10. **Disabled/ablation compile-time flags:** `L983_FIX = false`, `DIRECT_C0 = false`,
    `W5DecoupledSpsc2t`, and `Barrier` ablations are outside the core dispatch claim.

Zero `sorry`, zero `admit`, zero `native_decide`, zero `bv_decide`, and zero custom
`axiom` declarations. All theorems rely solely on standard Lean axioms.
-/

namespace Upigz.EndToEnd

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.TokenReplay
open Upigz.RingLinear
open Upigz.BackwardPhi
open Upigz.StreamIntegrity
open Upigz.Wave5Composition
open Upigz.BitDecoder

/-! ## 1. Reviewed W3 / W5 Constants & Dispatch Selector -/

/-- Reconciled W3 `m3a_lin_composed` / W5 fresh-HT rewind threshold:
    192 KiB ring (`98304` `u16` entries), `LIN_OUT_MARGIN = 322`, stride `65214`. -/
abbrev w3RewindAt : Nat := window + 65214

/-- Reconciled W5 `highthread` `RewindSize::R192K` rewind threshold:
    384 KiB ring (`196608` `u16` entries), `LIN_OUT_MARGIN = 322`, stride `163518`. -/
abbrev w5HTRewindAt : Nat := window + 163518

/-- Empirically chosen `2T` small-input bypass threshold (`W5_BYPASS_B2_BYTES = 1 MiB`). -/
abbrev w5BypassB2Bytes : Nat := 1024 * 1024

/-- Minimum chunk size floor in `select_path` (`64 KiB`). -/
abbrev w5MinChunkBytes : Nat := 65536

/-- Execution mode distinguishing single-buffer `fresh` from bounded-memory `stream`. -/
inductive ExecMode where
  | fresh
  | stream
  deriving Repr, DecidableEq

/-- Reviewed W3 / W5 dispatch alternatives modeled end-to-end. -/
inductive W5DispatchPath where
  | direct1T
  | w3M3aTokenRing
  | w5HighThreadTokenRing
  | w5HighThread6A
  | w5SplitDirect2T
  | fallbackDirect
  deriving Repr, DecidableEq

/-- Exact mirror of `select_path` + `decode_fresh_w5_candidate` / `decode_stream_w5_candidate`
    in `cc8d2643:research/w5_candidate/src/lib.rs`. -/
def selectW5Dispatch (mode : ExecMode) (threads compressedBytes chunkBytes : Nat) :
    W5DispatchPath :=
  let t := max threads 1
  let cb := max chunkBytes w5MinChunkBytes
  if t == 1 then
    .direct1T
  else if t == 2 then
    if compressedBytes < w5BypassB2Bytes then .direct1T else .w5SplitDirect2T
  else if compressedBytes < 2 * cb then
    .direct1T
  else
    match mode with
    | .fresh => .w3M3aTokenRing
    | .stream => .w5HighThread6A

/-! ## 2. Concrete Boundary Discovery & False-Positive Recovery -/

/-- Soundness-neutral dynamic-block prefilter mirroring W3/W5 `precheck`:
    checks `BFINAL = 0`, `BTYPE = 10` (`2`), `HLIT_raw ≤ 29`, `HDIST_raw ≤ 29`, and
    complete `decodeDynamicHeader`. -/
def prefilterDynamicBlock (bs : List UInt8) (bitPos : Nat) : Bool :=
  match readBit bs bitPos, readBitsLSB bs (bitPos + 1) 2,
        readBitsLSB bs (bitPos + 3) 5, readBitsLSB bs (bitPos + 8) 5 with
  | some false, some (2, _), some (hlitRaw, _), some (hdistRaw, _) =>
      hlitRaw ≤ 29 && hdistRaw ≤ 29 && (decodeDynamicHeader bs (bitPos + 3)).isSome
  | _, _, _, _ => false

private def discoverBlockCandidatesAux (bs : List UInt8) (stepBits : Nat) :
    Nat → Nat → List Nat
  | 0, _ => []
  | fuel + 1, bitPos =>
      if bitPos ≥ bs.length * 8 then []
      else
        let rest := discoverBlockCandidatesAux bs stepBits fuel (bitPos + max stepBits 1)
        if prefilterDynamicBlock bs bitPos then bitPos :: rest else rest

/-- Deterministic scan emitting candidate bit offsets in `[startBit, bs.length * 8)`
    that pass `prefilterDynamicBlock`. -/
def discoverBlockCandidates (bs : List UInt8) (startBit stepBits : Nat) : List Nat :=
  discoverBlockCandidatesAux bs stepBits (bs.length * 8 - startBit + 1) startBit

/-- Mirror of `repaired_gzip::probe_header_bounded`: validates an RFC 1952 header
    (including `FHCRC`) at `atPos` and checks room for at least 1 DEFLATE byte + 8-byte trailer. -/
def probeGzipHeader (bs : List UInt8) (atPos : Nat) : Option Nat :=
  match parseGzipHeader (bs.drop atPos) with
  | none => none
  | some hdrEnd =>
      if atPos + hdrEnd + 9 ≤ bs.length then some (atPos + hdrEnd) else none

/-- Partition-preserving variant of `Upigz.Composition.runChunked` returning the list of
    decoded chunk symbol lists in chronological order. -/
def runChunkedPartitions (d : BlockDecoder) (p : Nat) :
    List Nat → Option (Nat × Bool × List (List LZ77Symbol))
  | [] => some (p, false, [])
  | s :: rest =>
      match decodeUntilStop d p s with
      | none => none
      | some (endPos, true, syms) => some (endPos, true, [syms])
      | some (endPos, false, syms) =>
          match runChunkedPartitions d endPos rest with
          | none => none
          | some (endFinal, fin, chunksRest) => some (endFinal, fin, syms :: chunksRest)

/-- `runChunkedPartitions` agrees identically with `Upigz.Composition.runChunked` after
    flattening the chunk list. -/
theorem runChunkedPartitions_flatten_eq_runChunked (d : BlockDecoder) (p : Nat) :
    ∀ (cs : List Nat),
      (runChunkedPartitions d p cs).map (fun (e, fin, chs) => (e, fin, chs.flatten)) =
        runChunked d p cs
  | [] => rfl
  | s :: rest => by
      unfold runChunkedPartitions runChunked
      cases hdec : decodeUntilStop d p s with
      | none => rfl
      | some r =>
          obtain ⟨endPos, fin, syms⟩ := r
          cases fin with
          | true => simp
          | false =>
              have ih := runChunkedPartitions_flatten_eq_runChunked d endPos rest
              cases hrec : runChunkedPartitions d endPos rest with
              | none =>
                  rw [hrec] at ih
                  simp only [Option.map_none] at ih
                  simp only [hrec, ← ih, Option.map_none]
              | some q =>
                  obtain ⟨endFinal, fin', chsRest⟩ := q
                  rw [hrec] at ih
                  simp only [Option.map_some] at ih
                  simp only [hrec, ← ih, Option.map_some, List.flatten_cons]

/-- Decode a member's DEFLATE stream into ordered chunks using arbitrary candidate bit
    offsets `cs`, seamlessly draining any remaining tail after the last candidate via
    `decodeDeflateStream` until `BFINAL = 1`. -/
def decodeMemberChunks (bs : List UInt8) (hdrEnd : Nat) (cs : List Nat) :
    Option (Nat × List (List LZ77Symbol)) :=
  match runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder (hdrEnd * 8) cs with
  | none => none
  | some (endPos, true, chunks) => some (endPos, chunks)
  | some (endPos, false, chunks) =>
      match decodeDeflateStream bs endPos with
      | none => none
      | some (endFinal, tailSyms) => some (endFinal, chunks ++ [tailSyms])

/-! ## 3. Bridging `decodeUntilStop` / `decodeMemberChunks` to `decodeDeflateStream` -/

private theorem decodeDeflateStreamLoop_fuel_sufficient (bs : List UInt8) :
    ∀ {f1 f2 bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs f1 bitPos = some (endPos, syms) →
      bs.length * 8 - bitPos ≤ f2 →
      decodeDeflateStreamLoop bs f2 bitPos = some (endPos, syms)
  | 0, _, _, _, _, h, _ => by cases h
  | f1 + 1, f2, bitPos, endPos, syms, h, hle => by
      unfold decodeDeflateStreamLoop at h
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, bsyms⟩ := p
          have ⟨hgt, hbd⟩ := decodeDeflateBlockStep_progress hs
          have hsub : bs.length * 8 - next < bs.length * 8 - bitPos :=
            Nat.sub_lt_sub_left (Nat.lt_of_lt_of_le hgt hbd) hgt
          cases f2 with
          | zero => omega
          | succ f2' =>
              unfold decodeDeflateStreamLoop
              simp only [hs] at h ⊢
              cases bf with
              | true => exact h
              | false =>
                  cases hrec : decodeDeflateStreamLoop bs f1 next with
                  | none => simp [hrec] at h
                  | some q =>
                      simp only [hrec] at h
                      have hrec' := decodeDeflateStreamLoop_fuel_sufficient bs hrec
                        (Nat.le_of_lt_succ (Nat.lt_of_lt_of_le hsub hle))
                      simp only [hrec']
                      exact h

private theorem decodeDeflateStream_step_none {bs : List UInt8} {p : Nat}
    (hs : (rfc1951BlockDecoder bs).step p = none) :
    decodeDeflateStream bs p = none := by
  unfold decodeDeflateStream
  cases hf : bs.length * 8 - p with
  | zero => rfl
  | succ f' => unfold decodeDeflateStreamLoop; simp [hs]

private theorem decodeDeflateStream_step_fin {bs : List UInt8} {p next : Nat}
    {bt : BlockType} {bsyms : List LZ77Symbol}
    (hs : (rfc1951BlockDecoder bs).step p = some (next, true, bt, bsyms)) :
    decodeDeflateStream bs p = some (next, bsyms) := by
  have ⟨hgt, hbd⟩ := decodeDeflateBlockStep_progress hs
  unfold decodeDeflateStream
  cases hf : bs.length * 8 - p with
  | zero => omega
  | succ f' => unfold decodeDeflateStreamLoop; simp [hs]

private theorem decodeDeflateStream_step_cons {bs : List UInt8} {p next : Nat}
    {bt : BlockType} {bsyms : List LZ77Symbol}
    (hs : (rfc1951BlockDecoder bs).step p = some (next, false, bt, bsyms)) :
    decodeDeflateStream bs p =
      (decodeDeflateStream bs next).map fun (e, rest) => (e, bsyms ++ rest) := by
  have ⟨hgt, hbd⟩ := decodeDeflateBlockStep_progress hs
  have hsub : bs.length * 8 - next < bs.length * 8 - p :=
    Nat.sub_lt_sub_left (Nat.lt_of_lt_of_le hgt hbd) hgt
  change decodeDeflateStreamLoop bs (bs.length * 8 - p) p =
    (decodeDeflateStreamLoop bs (bs.length * 8 - next) next).map fun (e, rest) => (e, bsyms ++ rest)
  cases hf : bs.length * 8 - p with
  | zero => omega
  | succ f' =>
      have hle_f' : bs.length * 8 - next ≤ f' := by
        rw [hf] at hsub
        exact Nat.le_of_lt_succ hsub
      change (match (rfc1951BlockDecoder bs).step p with
              | none => none
              | some (next, true, _, syms) => some (next, syms)
              | some (next, false, _, syms) =>
                  match decodeDeflateStreamLoop bs f' next with
                  | none => none
                  | some (endPos, rest) => some (endPos, syms ++ rest)) =
        (decodeDeflateStreamLoop bs (bs.length * 8 - next) next).map
          fun (e, rest) => (e, bsyms ++ rest)
      rw [hs]
      dsimp only
      cases h1 : decodeDeflateStreamLoop bs f' next with
      | none =>
          cases h2 : decodeDeflateStreamLoop bs (bs.length * 8 - next) next with
          | none => rfl
          | some r =>
              have h1' := decodeDeflateStreamLoop_fuel_sufficient bs h2 hle_f'
              rw [h1] at h1'; cases h1'
      | some r =>
          obtain ⟨e, rest⟩ := r
          have h2' := decodeDeflateStreamLoop_fuel_sufficient bs h1 (Nat.le_refl _)
          rw [h2']; rfl

private theorem decodeUntilStop_step_none (d : BlockDecoder) (p stop : Nat)
    (hge : ¬ p ≥ stop) (hs : d.step p = none) :
    decodeUntilStop d p stop = none := by
  rw [decodeUntilStop, dite_eq_right hge]
  split
  · rfl
  · rename_i heq; rw [hs] at heq; cases heq
  · rename_i heq; rw [hs] at heq; cases heq

private theorem decodeUntilStop_step_fin (d : BlockDecoder) (p stop next : Nat)
    (bt : BlockType) (syms : List LZ77Symbol)
    (hge : ¬ p ≥ stop) (hs : d.step p = some (next, true, bt, syms)) :
    decodeUntilStop d p stop = some (next, true, syms) := by
  rw [decodeUntilStop, dite_eq_right hge]
  split
  · rename_i heq; rw [hs] at heq; cases heq
  · rename_i heq; rw [hs] at heq; cases heq; rfl
  · rename_i heq; rw [hs] at heq; cases heq

private theorem decodeUntilStop_step_cons (d : BlockDecoder) (p stop next : Nat)
    (bt : BlockType) (syms : List LZ77Symbol)
    (hge : ¬ p ≥ stop) (hs : d.step p = some (next, false, bt, syms)) :
    decodeUntilStop d p stop =
      match decodeUntilStop d next stop with
      | none => none
      | some (endPos, fin, rest) => some (endPos, fin, syms ++ rest) := by
  rw [decodeUntilStop, dite_eq_right hge]
  split
  · rename_i heq; rw [hs] at heq; cases heq
  · rename_i heq; rw [hs] at heq; cases heq
  · rename_i heq; rw [hs] at heq; cases heq; rfl

/-- Exact step-by-step equivalence between `decodeDeflateStream` and `decodeUntilStop`
    over `rfc1951BlockDecoder bs`. -/
theorem decodeDeflateStreamLoop_eq_decodeUntilStop (bs : List UInt8) (p stop : Nat) :
    decodeDeflateStream bs p =
      match decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop with
      | none => none
      | some (endPos, true, syms) => some (endPos, syms)
      | some (mid, false, syms₁) =>
          (decodeDeflateStream bs mid).map fun (endPos, syms₂) => (endPos, syms₁ ++ syms₂) := by
  by_cases hge : p ≥ stop
  · rw [decodeUntilStop, dite_eq_left hge]
    cases hds : decodeDeflateStream bs p with
    | none => simp [hds]
    | some r =>
        obtain ⟨e, s⟩ := r
        simp [hds]
  · cases hs : (rfc1951BlockDecoder bs).step p with
    | none =>
        rw [decodeUntilStop_step_none _ p stop hge hs]
        exact decodeDeflateStream_step_none hs
    | some r =>
        obtain ⟨next, bf, bt, bsyms⟩ := r
        cases bf with
        | true =>
            rw [decodeUntilStop_step_fin _ p stop next bt bsyms hge hs]
            exact decodeDeflateStream_step_fin hs
        | false =>
            have ih := decodeDeflateStreamLoop_eq_decodeUntilStop bs next stop
            rw [decodeUntilStop_step_cons _ p stop next bt bsyms hge hs,
                decodeDeflateStream_step_cons hs]
            cases hrec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder next stop with
            | none =>
                rw [hrec] at ih
                simp only [ih, Option.map_none]
            | some q =>
                obtain ⟨ep, fin, symsRest⟩ := q
                rw [hrec] at ih
                cases fin with
                | true =>
                    simp only [ih, Option.map_some]
                | false =>
                    rw [ih]
                    dsimp only
                    rw [Option.map_map]
                    congr 1
                    funext ⟨ef, st⟩
                    simp only [Function.comp_def, List.append_assoc]
termination_by stop - p
decreasing_by
  have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ hs
  omega

private theorem runChunkedPartitions_eq_decodeDeflateStream (bs : List UInt8) (p : Nat) :
    ∀ (cs : List Nat),
      (match runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder p cs with
       | none => none
       | some (endPos, true, chunks) => some (endPos, chunks.flatten)
       | some (endPos, false, chunks) =>
           (decodeDeflateStream bs endPos).map fun (ef, tail) => (ef, chunks.flatten ++ tail)) =
        decodeDeflateStream bs p
  | [] => by
      simp only [runChunkedPartitions, List.flatten_nil, List.nil_append]
      cases decodeDeflateStream bs p <;> simp only [Option.map_none, Option.map_some]
  | s :: rest => by
      have hstep := decodeDeflateStreamLoop_eq_decodeUntilStop bs p s
      unfold runChunkedPartitions
      cases hdec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p s with
      | none =>
          rw [hdec] at hstep
          exact hstep.symm
      | some r =>
          obtain ⟨endPos, fin, syms⟩ := r
          rw [hdec] at hstep
          cases fin with
          | true =>
              simp only [List.flatten_cons, List.flatten_nil, List.append_nil]
              exact hstep.symm
          | false =>
              have ih := runChunkedPartitions_eq_decodeDeflateStream bs endPos rest
              dsimp only at hstep ⊢
              rw [hstep, ← ih]
              cases runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder endPos rest with
              | none => rfl
              | some q =>
                  obtain ⟨ef, fin', chs⟩ := q
                  cases fin' with
                  | true =>
                      simp only [Option.map_some, List.flatten_cons]
                  | false =>
                      dsimp only
                      rw [Option.map_map]
                      congr 1
                      funext ⟨e2, tail⟩
                      simp only [Function.comp_def, List.flatten_cons, List.append_assoc]

/-- **Core Chunk-Recovery Equivalence:** for EVERY byte list `bs`, header offset `hdrEnd`,
    and *arbitrary* candidate offset list `cs` (empty, unsorted, duplicate, or poisoned
    false positives), flattening `decodeMemberChunks bs hdrEnd cs` yields the exact same
    `Option (Nat × List LZ77Symbol)` as sequential `decodeDeflateStream bs (hdrEnd * 8)`. -/
theorem decodeMemberChunks_eq_decodeDeflateStream (bs : List UInt8) (hdrEnd : Nat)
    (cs : List Nat) :
    (decodeMemberChunks bs hdrEnd cs).map (fun (e, chs) => (e, chs.flatten)) =
      decodeDeflateStream bs (hdrEnd * 8) := by
  have h := runChunkedPartitions_eq_decodeDeflateStream bs (hdrEnd * 8) cs
  unfold decodeMemberChunks
  cases hrc : runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder (hdrEnd * 8) cs with
  | none =>
      simp only [hrc] at h ⊢
      exact h
  | some r =>
      obtain ⟨endPos, fin, chs⟩ := r
      simp only [hrc] at h ⊢
      cases fin with
      | true =>
          simp only [Option.map_some] at h ⊢
          exact h
      | false =>
          cases ht : decodeDeflateStream bs endPos with
          | none =>
              simp only [ht, Option.map_none] at h ⊢
              exact h
          | some t =>
              obtain ⟨ef, tail⟩ := t
              simp only [ht, Option.map_some, List.flatten_append, List.flatten_cons,
                List.flatten_nil, List.append_nil] at h ⊢
              exact h

/-! ## 4. Per-Chunk Invariants (`eobFree`, `nonEmptyRefs`, DEFLATE ref bounds) -/

private theorem decodeStoredBlock_refBounds {bs : List UInt8} {bitPos next : Nat}
    {syms : List LZ77Symbol} (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window := by
  unfold decodeStoredBlock at h
  dsimp only at h
  split at h
  · split at h
    · split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨_, rfl⟩ := h
        intro l d hm
        obtain ⟨_, _, hcontra⟩ := List.mem_map.mp hm
        cases hcontra
      · cases h
    · cases h
  · cases h

private theorem decodeDynamicBlock_refBounds {bs : List UInt8} {bitPos next : Nat}
    {syms : List LZ77Symbol} (h : decodeDynamicBlock bs bitPos = some (next, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window := by
  unfold decodeDynamicBlock at h
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some r =>
      obtain ⟨pBody, litTbl, distTbl⟩ := r
      simp only [hh] at h
      exact decodeDynamicBody_refBounds h

private theorem decodeDeflateBlockStep_refBounds {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window := by
  unfold decodeDeflateBlockStep at h
  cases hb : readBit bs bitPos with
  | none => simp [hb] at h
  | some bfinal =>
      cases ht : readBitsLSB bs (bitPos + 1) 2 with
      | none => simp [hb, ht] at h
      | some p =>
          obtain ⟨btype, p3⟩ := p
          match btype with
          | 0 =>
              simp only [hb, ht] at h
              cases hs : decodeStoredBlock bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact decodeStoredBlock_refBounds hs
          | 1 =>
              simp only [hb, ht] at h
              cases hs : decodeFixedBody bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact decodeFixedBody_refBounds hs
          | 2 =>
              simp only [hb, ht] at h
              cases hs : decodeDynamicBlock bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact decodeDynamicBlock_refBounds hs
          | n + 3 =>
              simp [hb, ht] at h

private theorem decodeUntilStop_refBounds (bs : List UInt8) (p stop endPos : Nat)
    (fin : Bool) (syms : List LZ77Symbol)
    (hd : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop = some (endPos, fin, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window := by
  by_cases hge : p ≥ stop
  · rw [decodeUntilStop, dite_eq_left hge] at hd
    simp only [Option.some.injEq, Prod.mk.injEq] at hd
    obtain ⟨_, _, rfl⟩ := hd
    intro _ _ hm; cases hm
  · cases hs : (rfc1951BlockDecoder bs).step p with
    | none =>
        rw [decodeUntilStop_step_none _ p stop hge hs] at hd
        cases hd
    | some r =>
        obtain ⟨next, bf, bt, bsyms⟩ := r
        have hcur := decodeDeflateBlockStep_refBounds hs
        cases bf with
        | true =>
            rw [decodeUntilStop_step_fin _ p stop next bt bsyms hge hs] at hd
            simp only [Option.some.injEq, Prod.mk.injEq] at hd
            obtain ⟨_, _, rfl⟩ := hd
            exact hcur
        | false =>
            rw [decodeUntilStop_step_cons _ p stop next bt bsyms hge hs] at hd
            cases hrec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder next stop with
            | none => simp [hrec] at hd
            | some q =>
                obtain ⟨ep, fin', rest⟩ := q
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hd
                obtain ⟨_, _, rfl⟩ := hd
                have hrest := decodeUntilStop_refBounds bs next stop ep fin' rest hrec
                intro l d hm
                rcases List.mem_append.mp hm with h1 | h2
                · exact hcur l d h1
                · exact hrest l d h2
termination_by stop - p
decreasing_by
  have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ hs
  omega

private theorem decodeDeflateStreamLoop_invariants (bs : List UInt8) :
    ∀ {fuel bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some (endPos, syms) →
      (∀ x ∈ syms, x ≠ .endOfBlock) ∧
      (∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, endPos, syms, h => by
      unfold decodeDeflateStreamLoop at h
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some r =>
          obtain ⟨next, bf, bt, bsyms⟩ := r
          simp only [hs] at h
          have heob := decodeDeflateBlockStep_eobFree hs
          have href := decodeDeflateBlockStep_refBounds hs
          cases bf with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, rfl⟩ := h
              exact ⟨heob, href⟩
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, rest⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨_, rfl⟩ := h
                  have ⟨heobR, hrefR⟩ := decodeDeflateStreamLoop_invariants bs hrec
                  refine ⟨?_, ?_⟩
                  · intro x hx
                    rcases List.mem_append.mp hx with h1 | h2
                    · exact heob x h1
                    · exact heobR x h2
                  · intro l d hm
                    rcases List.mem_append.mp hm with h1 | h2
                    · exact href l d h1
                    · exact hrefR l d h2

private theorem runChunkedPartitions_invariants (bs : List UInt8) (p : Nat) :
    ∀ (cs : List Nat) (endPos : Nat) (fin : Bool) (chunks : List (List LZ77Symbol)),
      runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder p cs = some (endPos, fin, chunks) →
      ∀ c ∈ chunks,
        (∀ x ∈ c, x ≠ .endOfBlock) ∧
        (∀ len dist, .reference len dist ∈ c → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window)
  | [], _, _, chunks, h => by
      simp only [runChunkedPartitions, Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨_, _, rfl⟩ := h
      intro _ hm; cases hm
  | s :: rest, endPos, fin, chunks, h => by
      unfold runChunkedPartitions at h
      cases hd : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p s with
      | none => simp [hd] at h
      | some r =>
          obtain ⟨ep, fin1, syms⟩ := r
          simp only [hd] at h
          have heob := decodeUntilStop_eobFree (rfc1951BlockDecoder bs) p s ep fin1 syms hd
          have href := decodeUntilStop_refBounds bs p s ep fin1 syms hd
          cases fin1 with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, _, rfl⟩ := h
              intro c hc
              simp only [List.mem_singleton] at hc
              subst hc
              exact ⟨heob, href⟩
          | false =>
              cases hrec : runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder ep rest with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ef, fin2, chsRest⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨_, _, rfl⟩ := h
                  intro c hc
                  rcases List.mem_cons.mp hc with rfl | hmem
                  · exact ⟨heob, href⟩
                  · exact runChunkedPartitions_invariants bs ep rest ef fin2 chsRest hrec c hmem

/-- Every chunk returned by `decodeMemberChunks` is EOB-free, has non-empty references,
    satisfies `distsWithinLZ77 window`, and obeys full DEFLATE bounds (`3 ≤ len ≤ 258`,
    `1 ≤ dist ≤ 32768`). -/
theorem decodeMemberChunks_chunk_invariants {bs : List UInt8} {hdrEnd endBit : Nat}
    {cs : List Nat} {chunks : List (List LZ77Symbol)}
    (h : decodeMemberChunks bs hdrEnd cs = some (endBit, chunks)) :
    ∀ c ∈ chunks,
      (∀ x ∈ c, x ≠ .endOfBlock) ∧
      nonEmptyRefs c ∧
      distsWithinLZ77 window c ∧
      (∀ len dist, .reference len dist ∈ c → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window) := by
  unfold decodeMemberChunks at h
  cases hrc : runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder (hdrEnd * 8) cs with
  | none => simp [hrc] at h
  | some r =>
      obtain ⟨ep, fin, chs⟩ := r
      simp only [hrc] at h
      have hinv := runChunkedPartitions_invariants bs (hdrEnd * 8) cs ep fin chs hrc
      cases fin with
      | true =>
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨_, rfl⟩ := h
          intro c hc
          have ⟨heob, href⟩ := hinv c hc
          exact ⟨heob, fun l d hm => by have := href l d hm; omega,
                 fun l d hm => by have := href l d hm; omega, href⟩
      | false =>
          cases ht : decodeDeflateStream bs ep with
          | none => simp [ht] at h
          | some t =>
              obtain ⟨ef, tail⟩ := t
              simp only [ht, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, rfl⟩ := h
              have ⟨heobT, hrefT⟩ := decodeDeflateStreamLoop_invariants bs ht
              intro c hc
              rcases List.mem_append.mp hc with h1 | h2
              · have ⟨heob, href⟩ := hinv c h1
                exact ⟨heob, fun l d hm => by have := href l d hm; omega,
                       fun l d hm => by have := href l d hm; omega, href⟩
              · simp only [List.mem_singleton] at h2
                subst h2
                exact ⟨heobT, fun l d hm => by have := hrefT l d hm; omega,
                       fun l d hm => by have := hrefT l d hm; omega, hrefT⟩

/-! ## 5. Non-Vacuous Replay Engine Over All 6 Reviewed W3 / W5 Dispatch Paths -/

/-- Decidable distance bound check matching `distsWithinLZ77`. -/
def distsWithinB (n : Nat) : List LZ77Symbol → Bool
  | [] => true
  | .reference _ dist :: rest => (dist ≤ n) && distsWithinB n rest
  | _ :: rest => distsWithinB n rest

theorem distsWithinB_eq_true_iff (n : Nat) (syms : List LZ77Symbol) :
    distsWithinB n syms = true ↔ distsWithinLZ77 n syms := by
  induction syms with
  | nil => simp [distsWithinB, distsWithinLZ77]
  | cons s rest ih =>
      cases s with
      | literal _ =>
          simp only [distsWithinB, distsWithinLZ77, ih]
          exact ⟨fun h l d hm => by
                   rcases List.mem_cons.mp hm with hhead | htail
                   · cases hhead
                   · exact h l d htail,
                 fun h l d hm => h l d (List.mem_cons_of_mem _ hm)⟩
      | endOfBlock =>
          simp only [distsWithinB, distsWithinLZ77, ih]
          exact ⟨fun h l d hm => by
                   rcases List.mem_cons.mp hm with hhead | htail
                   · cases hhead
                   · exact h l d htail,
                 fun h l d hm => h l d (List.mem_cons_of_mem _ hm)⟩
      | reference len dist =>
          simp only [distsWithinB, Bool.and_eq_true, decide_eq_true_eq, ih]
          exact ⟨fun ⟨hd, hrest⟩ l d hm => by
                   cases hm with
                   | head => exact hd
                   | tail _ ht => exact hrest l d ht,
                 fun h => ⟨h len dist List.mem_cons_self,
                           fun l d hm => h l d (List.mem_cons_of_mem _ hm)⟩⟩

/-- Decidable marker-extinction check matching `WindowMap.allBytes`. -/
def isAllBytesB {n : Nat} (φ : WindowMap n) : Bool :=
  (List.ofFn φ.slot).all WindowSym.isByteB

theorem isAllBytesB_eq_true_iff {n : Nat} (φ : WindowMap n) :
    isAllBytesB φ = true ↔ φ.allBytes := by
  unfold isAllBytesB WindowMap.allBytes
  rw [List.all_eq_true]
  constructor
  · intro h i
    exact (WindowSym.isByteB_eq_true_iff (φ.slot i)).mp
      (h (φ.slot i) (List.mem_ofFn.mpr ⟨i, rfl⟩))
  · intro h s hs
    obtain ⟨i, rfl⟩ := List.mem_ofFn.mp hs
    exact (WindowSym.isByteB_eq_true_iff (φ.slot i)).mpr (h i)

/-- Executable extraction of a chunk's symbolic `WindowMap n` from `initWindow n`. -/
def extractChunkWindowMap? (n : Nat) (c : List LZ77Symbol) : Option (WindowMap n) :=
  match resolve (liftSyms n c) (initWindow n) with
  | none => none
  | some out =>
      if h : n ≤ out.length then some (extractWindow out h) else none

/-- Single-chunk token+ring replay:
    `encodeSymbols` → 8-byte zero-padded `replayTokens` → `RingLinear.runRing` (at
    exact `rewindAt`) → `crcCombine` + `isize` fold. -/
def replayChunkTokenRing (rewindAt : Nat) (acc : List UInt8) (crc : BitVec 32) (sz : Nat)
    (c : List LZ77Symbol) : Option (List UInt8 × BitVec 32 × Nat) :=
  let (lits, cmds) := encodeSymbols c
  match replayTokens (lits ++ List.replicate 8 0) cmds acc with
  | none => none
  | some acc' =>
      let seg := acc'.drop acc.length
      let ringOk :=
        if window ≤ acc.length && distsWithinB window c then
          (runRing window rewindAt (c.map ofLZ77) (tailN window acc)).isSome
        else true
      if ringOk then
        some (acc', crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod)
      else none

private theorem replayChunkTokenRing_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt)
    (acc : List UInt8) (crc : BitVec 32) (sz : Nat) (c : List LZ77Symbol) :
    replayChunkTokenRing rewindAt acc crc sz c =
      (resolveLZ77 c acc).map fun acc' =>
        let seg := acc'.drop acc.length
        (acc', crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod) := by
  unfold replayChunkTokenRing
  have hpad : replayTokens (encodeSymbols c).1 (encodeSymbols c).2 acc =
      replayTokens ((encodeSymbols c).1 ++ List.replicate 8 0) (encodeSymbols c).2 acc := by
    have hneed := encodeSymbols_exact_litNeed c
    dsimp only at hneed
    exact (replayTokens_zero_pad_invariance (encodeSymbols c).1 (encodeSymbols c).2 acc
      (by omega)).symm
  have henc := replayTokens_encodeSymbols c acc
  dsimp only at henc ⊢
  rw [← hpad, henc]
  cases hres : resolveLZ77 c acc with
  | none => rfl
  | some acc' =>
      simp only [Option.map_some]
      have hringOk :
          (if window ≤ acc.length && distsWithinB window c then
             (runRing window rewindAt (c.map ofLZ77) (tailN window acc)).isSome
           else true) = true := by
        by_cases hc : (window ≤ acc.length && distsWithinB window c) = true
        · rw [ite_eq_left hc]
          simp only [Bool.and_eq_true, decide_eq_true_eq] at hc
          have hdist : distsWithinLZ77 window c := (distsWithinB_eq_true_iff window c).mp hc.2
          have hWlen : (tailN window acc).length = window := by
            unfold tailN; rw [List.length_drop]; omega
          have hsplit : acc.take (acc.length - window) ++ tailN window acc = acc :=
            List.take_append_drop _ acc
          have heq := runRing_byte_eq_resolveLZ77 hrew c (acc.take (acc.length - window))
            (tailN window acc) hWlen hdist
          rw [hsplit, hres] at heq
          cases hr : runRing window rewindAt (c.map ofLZ77) (tailN window acc) with
          | none => rw [hr] at heq; simp at heq
          | some _ => rfl
        · rw [ite_eq_right hc]
      exact ite_eq_left hringOk

/-- Sequential chunk fold executing `replayChunkTokenRing` across all chunks. -/
def replayChunksTokenRingAux (rewindAt : Nat) :
    List (List LZ77Symbol) → List UInt8 → BitVec 32 → Nat →
      Option (List UInt8 × BitVec 32 × Nat)
  | [], acc, crc, sz => some (acc, crc, sz)
  | c :: rest, acc, crc, sz =>
      match replayChunkTokenRing rewindAt acc crc sz c with
      | none => none
      | some (acc', crc', sz') => replayChunksTokenRingAux rewindAt rest acc' crc' sz'

private theorem replayChunksTokenRingAux_eq (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (chunks : List (List LZ77Symbol)) (acc : List UInt8) (crc : BitVec 32) (sz : Nat),
      (∀ c ∈ chunks, ∀ x ∈ c, x ≠ .endOfBlock) →
      crc = crc32 acc →
      sz = isize acc →
      replayChunksTokenRingAux rewindAt chunks acc crc sz =
        (resolveLZ77 chunks.flatten acc).map fun out => (out, crc32 out, isize out)
  | [], acc, crc, sz, _, hcrc, hsz => by
      subst hcrc hsz
      simp [replayChunksTokenRingAux]
  | c :: rest, acc, crc, sz, heob, hcrc, hsz => by
      subst hcrc hsz
      have heobC := heob c List.mem_cons_self
      have heobR : ∀ c' ∈ rest, ∀ x ∈ c', x ≠ .endOfBlock :=
        fun c' hm => heob c' (List.mem_cons_of_mem _ hm)
      unfold replayChunksTokenRingAux
      rw [replayChunkTokenRing_eq_resolveLZ77 rewindAt hrew]
      rw [List.flatten_cons, resolveLZ77_append_eobFree c rest.flatten acc heobC]
      cases hres : resolveLZ77 c acc with
      | none => rfl
      | some acc' =>
          have ⟨_, hpref⟩ := resolveLZ77_prefix c acc acc' hres
          have hrecon : acc ++ acc'.drop acc.length = acc' := by
            calc acc ++ acc'.drop acc.length
                = acc'.take acc.length ++ acc'.drop acc.length := by rw [hpref]
              _ = acc' := List.take_append_drop acc.length acc'
          have hcrc' : crcCombine (crc32 acc) (crc32 (acc'.drop acc.length))
              (acc'.drop acc.length).length = crc32 acc' := by
            rw [crc32_combine_eq_append, hrecon]
          have hsz' : (isize acc + (acc'.drop acc.length).length) % isizeMod = isize acc' := by
            unfold isize
            rw [Nat.mod_add_mod, ← List.length_append, hrecon]
          exact replayChunksTokenRingAux_eq rewindAt hrew rest acc' _ _ heobR hcrc' hsz'

/-- `6A Direct-After-Death` chunk loop: runs token+ring replay until a chunk's symbolic
    `WindowMap` satisfies `φ.allBytes` (marker extinction), then switches directly to
    `directSuffixDecode` on the remaining suffix with `crcCombine` + `isize` fold. -/
def replayChunks6AAux (rewindAt : Nat) :
    List (List LZ77Symbol) → List UInt8 → BitVec 32 → Nat →
      Option (List UInt8 × BitVec 32 × Nat)
  | [], acc, crc, sz => some (acc, crc, sz)
  | c :: rest, acc, crc, sz =>
      match replayChunkTokenRing rewindAt acc crc sz c with
      | none => none
      | some (acc', crc', sz') =>
          let tailSyms := rest.flatten
          if window ≤ acc'.length && distsWithinB window tailSyms then
            match extractChunkWindowMap? window c with
            | some φ =>
                if isAllBytesB φ then
                  match directSuffixDecode tailSyms (tailN window acc') with
                  | none => none
                  | some tailOut =>
                      some (acc' ++ tailOut,
                            crcCombine crc' (crc32 tailOut) tailOut.length,
                            (sz' + tailOut.length) % isizeMod)
                else
                  replayChunks6AAux rewindAt rest acc' crc' sz'
            | none => replayChunks6AAux rewindAt rest acc' crc' sz'
          else
            replayChunks6AAux rewindAt rest acc' crc' sz'

private theorem replayChunks6AAux_eq (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (chunks : List (List LZ77Symbol)) (acc : List UInt8) (crc : BitVec 32) (sz : Nat),
      (∀ c ∈ chunks, ∀ x ∈ c, x ≠ .endOfBlock) →
      crc = crc32 acc →
      sz = isize acc →
      replayChunks6AAux rewindAt chunks acc crc sz =
        (resolveLZ77 chunks.flatten acc).map fun out => (out, crc32 out, isize out)
  | [], acc, crc, sz, _, hcrc, hsz => by
      subst hcrc hsz
      simp [replayChunks6AAux]
  | c :: rest, acc, crc, sz, heob, hcrc, hsz => by
      subst hcrc hsz
      have heobC := heob c List.mem_cons_self
      have heobR : ∀ c' ∈ rest, ∀ x ∈ c', x ≠ .endOfBlock :=
        fun c' hm => heob c' (List.mem_cons_of_mem _ hm)
      unfold replayChunks6AAux
      rw [replayChunkTokenRing_eq_resolveLZ77 rewindAt hrew]
      rw [List.flatten_cons, resolveLZ77_append_eobFree c rest.flatten acc heobC]
      cases hres : resolveLZ77 c acc with
      | none => rfl
      | some acc' =>
          have ⟨_, hpref⟩ := resolveLZ77_prefix c acc acc' hres
          have hrecon : acc ++ acc'.drop acc.length = acc' := by
            calc acc ++ acc'.drop acc.length
                = acc'.take acc.length ++ acc'.drop acc.length := by rw [hpref]
              _ = acc' := List.take_append_drop acc.length acc'
          have hcrc' : crcCombine (crc32 acc) (crc32 (acc'.drop acc.length))
              (acc'.drop acc.length).length = crc32 acc' := by
            rw [crc32_combine_eq_append, hrecon]
          have hsz' : (isize acc + (acc'.drop acc.length).length) % isizeMod = isize acc' := by
            unfold isize
            rw [Nat.mod_add_mod, ← List.length_append, hrecon]
          simp only [Option.map_some, Option.bind_some]
          by_cases hcond : (window ≤ acc'.length && distsWithinB window rest.flatten) = true
          · rw [ite_eq_left hcond]
            simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
            have hdist : distsWithinLZ77 window rest.flatten :=
              (distsWithinB_eq_true_iff window rest.flatten).mp hcond.2
            have hWlen : (tailN window acc').length = window := by
              unfold tailN; rw [List.length_drop]; omega
            cases hex : extractChunkWindowMap? window c with
            | none => exact replayChunks6AAux_eq rewindAt hrew rest acc' _ _ heobR hcrc' hsz'
            | some φ =>
                by_cases hall : isAllBytesB φ = true
                · simp only [hall, ↓reduceIte]
                  cases ht : directSuffixDecode rest.flatten (tailN window acc') with
                  | none =>
                      unfold directSuffixDecode at ht
                      cases hrT : resolveLZ77 rest.flatten (tailN window acc') with
                      | none =>
                          have hfull := resolveLZ77_suffix_window rest.flatten
                            (acc'.take (acc'.length - window)) (tailN window acc') (by rwa [hWlen])
                          rw [show acc'.take (acc'.length - window) ++ tailN window acc' = acc'
                                from List.take_append_drop _ acc', hrT] at hfull
                          rw [hfull]; rfl
                      | some full => simp [hrT] at ht
                  | some tailOut =>
                      have hsplit : acc' = acc'.take (acc'.length - window) ++ tailN window acc' :=
                        (List.take_append_drop (acc'.length - window) acc').symm
                      have hfull := directAfterDeath_output_equiv [] acc' tailOut rest.flatten
                        (tailN window acc')
                        ⟨acc'.take (acc'.length - window), by
                          rw [List.nil_append]; exact hsplit⟩
                        ht (by rwa [hWlen])
                      rw [List.nil_append] at hfull
                      rw [hfull, Option.map_some, Option.some.injEq, Prod.mk.injEq]
                      refine ⟨rfl, ?_⟩
                      rw [Prod.mk.injEq, hcrc', hsz']
                      refine ⟨directAfterDeath_crc_combine acc' tailOut, ?_⟩
                      unfold isize
                      rw [Nat.mod_add_mod, ← List.length_append]
                · simp only [hall, Bool.false_eq_true, ↓reduceIte]
                  exact replayChunks6AAux_eq rewindAt hrew rest acc' _ _ heobR hcrc' hsz'
          · rw [ite_eq_right hcond]
            exact replayChunks6AAux_eq rewindAt hrew rest acc' _ _ heobR hcrc' hsz'

/-- `Split-Direct 2T` phase helper: runs `directSuffixDecode` when the boundary window is
    extinct (`φ.allBytes`) and distance-bounded, otherwise executes 8-byte zero-padded
    token replay (`encodeSymbols` → `replayTokens`). -/
private def splitDecodePhase (prevOut : List UInt8) (phaseSyms : List LZ77Symbol)
    (extinct : Bool) : Option (List UInt8) :=
  if extinct && window ≤ prevOut.length && distsWithinB window phaseSyms then
    directSuffixDecode phaseSyms (tailN window prevOut)
  else
    let (lits, cmds) := encodeSymbols phaseSyms
    (replayTokens (lits ++ List.replicate 8 0) cmds prevOut).map fun full =>
      full.drop prevOut.length

private theorem splitDecodePhase_extinct_eq (n : Nat) (prevOut : List UInt8)
    (phaseSyms : List LZ77Symbol)
    (hlen : n ≤ prevOut.length) (hdist : distsWithinLZ77 n phaseSyms) :
    (directSuffixDecode phaseSyms (tailN n prevOut)).map (fun seg => prevOut ++ seg) =
      resolveLZ77 phaseSyms prevOut := by
  have hWlen : (tailN n prevOut).length = n := by
    unfold tailN
    rw [List.length_drop, Nat.sub_sub_self hlen]
  have htake : prevOut.take (prevOut.length - n) ++ tailN n prevOut = prevOut :=
    List.take_append_drop (prevOut.length - n) prevOut
  cases ht : directSuffixDecode phaseSyms (tailN n prevOut) with
  | none =>
      unfold directSuffixDecode at ht
      cases hr : resolveLZ77 phaseSyms (tailN n prevOut) with
      | none =>
          have hfull := resolveLZ77_suffix_window phaseSyms
            (prevOut.take (prevOut.length - n)) (tailN n prevOut) (by rwa [hWlen])
          rw [htake, hr] at hfull
          simp only [Option.map_none] at hfull ⊢
          exact hfull.symm
      | some full => simp [hr] at ht
  | some seg =>
      have hfull := directAfterDeath_output_equiv [] prevOut seg phaseSyms
        (tailN n prevOut)
        ⟨prevOut.take (prevOut.length - n), by rw [List.nil_append]; exact htake.symm⟩
        ht (by rwa [hWlen])
      rw [List.nil_append] at hfull
      rw [Option.map_some, hfull]

private theorem splitDecodePhase_tokens_eq (prevOut : List UInt8) (phaseSyms : List LZ77Symbol) :
    let (lits, cmds) := encodeSymbols phaseSyms
    ((replayTokens (lits ++ List.replicate 8 0) cmds prevOut).map fun full =>
      full.drop prevOut.length).map (fun seg => prevOut ++ seg) =
      resolveLZ77 phaseSyms prevOut := by
  have hneed := encodeSymbols_exact_litNeed phaseSyms
  have hpad : replayTokens (encodeSymbols phaseSyms).1 (encodeSymbols phaseSyms).2 prevOut =
      replayTokens ((encodeSymbols phaseSyms).1 ++ List.replicate 8 0)
        (encodeSymbols phaseSyms).2 prevOut := by
    dsimp only at hneed
    exact (replayTokens_zero_pad_invariance _ _ _ (Nat.le_of_eq hneed)).symm
  have henc := replayTokens_encodeSymbols phaseSyms prevOut
  dsimp only at henc ⊢
  rw [← hpad, henc]
  cases hres : resolveLZ77 phaseSyms prevOut with
  | none => rfl
  | some full =>
      have ⟨_, hpref⟩ := resolveLZ77_prefix phaseSyms prevOut full hres
      rw [Option.map_some, Option.map_some]
      refine congrArg some ?_
      calc prevOut ++ full.drop prevOut.length
          = full.take prevOut.length ++ full.drop prevOut.length := by rw [hpref]
        _ = full := List.take_append_drop prevOut.length full

private theorem splitDecodePhase_eq (prevOut : List UInt8) (phaseSyms : List LZ77Symbol)
    (extinct : Bool) :
    (splitDecodePhase prevOut phaseSyms extinct).map (fun seg => prevOut ++ seg) =
      resolveLZ77 phaseSyms prevOut := by
  unfold splitDecodePhase
  by_cases hcond : (extinct && window ≤ prevOut.length && distsWithinB window phaseSyms) = true
  · rw [ite_eq_left hcond]
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
    exact splitDecodePhase_extinct_eq window prevOut phaseSyms hcond.1.2
      ((distsWithinB_eq_true_iff window phaseSyms).mp hcond.2)
  · rw [ite_eq_right hcond]
    exact splitDecodePhase_tokens_eq prevOut phaseSyms

private def checkWindowExtinct (prevOut : List UInt8) (syms : List LZ77Symbol) : Bool :=
  if window ≤ prevOut.length then
    match extractChunkWindowMap? window syms with
    | some φ => isAllBytesB φ
    | none => false
  else false

/-- `Split-Direct 2T` replay over chunked symbols: falls back directly for `< 2` chunks,
    otherwise splits into `(prefix, tokA, tokB)` with extinction-gated `directSuffixDecode`
    and 3-way `crcCombine` + `isize` fold. -/
def replayChunksSplitDirect2T (chunks : List (List LZ77Symbol)) :
    Option (List UInt8 × BitVec 32 × Nat) :=
  match chunks with
  | [] => some ([], crc32 [], isize [])
  | [c] => (resolveLZ77 c []).map fun out => (out, crc32 out, isize out)
  | p :: a :: rest =>
      let tokB := rest.flatten
      match resolveLZ77 p [] with
      | none => none
      | some prefixOut =>
          let extP := checkWindowExtinct prefixOut p
          match splitDecodePhase prefixOut a extP with
          | none => none
          | some aOut =>
              let midOut := prefixOut ++ aOut
              let extM := checkWindowExtinct midOut a
              match splitDecodePhase midOut tokB extM with
              | none => none
              | some bOut =>
                  let c0 := crc32 prefixOut
                  let c1 := crcCombine c0 (crc32 aOut) aOut.length
                  let c2 := crcCombine c1 (crc32 bOut) bOut.length
                  let sz := ((isize prefixOut + aOut.length) % isizeMod + bOut.length) % isizeMod
                  some (prefixOut ++ aOut ++ bOut, c2, sz)

private theorem replayChunksSplitDirect2T_eq (chunks : List (List LZ77Symbol))
    (heob : ∀ c ∈ chunks, ∀ x ∈ c, x ≠ .endOfBlock) :
    replayChunksSplitDirect2T chunks =
      (resolveLZ77 chunks.flatten []).map fun out => (out, crc32 out, isize out) := by
  match chunks with
  | [] => simp [replayChunksSplitDirect2T]
  | [c] => simp [replayChunksSplitDirect2T]
  | p :: a :: rest =>
      have heobP := heob p List.mem_cons_self
      have heobA := heob a (List.mem_cons_of_mem _ List.mem_cons_self)
      simp only [replayChunksSplitDirect2T, List.flatten_cons]
      rw [resolveLZ77_append_eobFree p (a ++ rest.flatten) [] heobP]
      cases hp : resolveLZ77 p [] with
      | none => rfl
      | some prefixOut =>
          simp only [Option.bind_some]
          rw [resolveLZ77_append_eobFree a rest.flatten prefixOut heobA]
          have hA := splitDecodePhase_eq prefixOut a (checkWindowExtinct prefixOut p)
          cases ha : splitDecodePhase prefixOut a (checkWindowExtinct prefixOut p) with
          | none =>
              rw [ha] at hA
              simp only [Option.map_none] at hA
              simp only [← hA, Option.bind_none, Option.map_none]
          | some aOut =>
              rw [ha] at hA
              simp only [Option.map_some] at hA
              simp only [← hA, Option.bind_some]
              have hB := splitDecodePhase_eq (prefixOut ++ aOut) rest.flatten
                (checkWindowExtinct (prefixOut ++ aOut) a)
              cases hb : splitDecodePhase (prefixOut ++ aOut) rest.flatten
                  (checkWindowExtinct (prefixOut ++ aOut) a) with
              | none =>
                  rw [hb] at hB
                  simp only [Option.map_none] at hB
                  simp only [← hB, Option.map_none]
              | some bOut =>
                  rw [hb] at hB
                  simp only [Option.map_some] at hB
                  simp only [← hB, Option.map_some, Option.some.injEq, Prod.mk.injEq]
                  refine ⟨trivial, splitDirect_chaining_crc_equiv prefixOut aOut bOut, ?_⟩
                  unfold isize
                  simp only [Nat.mod_add_mod, List.length_append]

/-- Unified concrete replay engine executing each reviewed W3/W5 dispatch path's own
    algorithm stages. -/
def replayChunksWithMode (path : W5DispatchPath) (chunks : List (List LZ77Symbol)) :
    Option (List UInt8 × BitVec 32 × Nat) :=
  match path with
  | .direct1T =>
      (resolveLZ77 chunks.flatten []).map fun out => (out, crc32 out, isize out)
  | .fallbackDirect =>
      (resolveLZ77 chunks.flatten []).map fun out => (out, crc32 out, isize out)
  | .w3M3aTokenRing =>
      replayChunksTokenRingAux w3RewindAt chunks [] (crc32 []) (isize [])
  | .w5HighThreadTokenRing =>
      replayChunksTokenRingAux w5HTRewindAt chunks [] (crc32 []) (isize [])
  | .w5HighThread6A =>
      replayChunks6AAux w5HTRewindAt chunks [] (crc32 []) (isize [])
  | .w5SplitDirect2T =>
      replayChunksSplitDirect2T chunks

/-- **Exact Replay Equivalence Across All 6 Dispatch Paths.** -/
theorem replayChunksWithMode_eq_resolveLZ77 (path : W5DispatchPath)
    (chunks : List (List LZ77Symbol))
    (heob : ∀ c ∈ chunks, ∀ x ∈ c, x ≠ .endOfBlock) :
    replayChunksWithMode path chunks =
      (resolveLZ77 chunks.flatten []).map fun out => (out, crc32 out, isize out) := by
  cases path with
  | direct1T => rfl
  | fallbackDirect => rfl
  | w3M3aTokenRing =>
      exact replayChunksTokenRingAux_eq w3RewindAt (by dsimp [w3RewindAt]; omega)
        chunks [] (crc32 []) (isize []) heob rfl rfl
  | w5HighThreadTokenRing =>
      exact replayChunksTokenRingAux_eq w5HTRewindAt (by dsimp [w5HTRewindAt]; omega)
        chunks [] (crc32 []) (isize []) heob rfl rfl
  | w5HighThread6A =>
      exact replayChunks6AAux_eq w5HTRewindAt (by dsimp [w5HTRewindAt]; omega)
        chunks [] (crc32 []) (isize []) heob rfl rfl
  | w5SplitDirect2T =>
      exact replayChunksSplitDirect2T_eq chunks heob

/-! ## 6. Full End-to-End Speculative Member & Stream Decoders -/

/-- Speculative single-member gzip decoder executing:
    1. `parseGzipHeader` (including RFC 1952 `FHCRC` CRC-16 validation),
    2. `decodeMemberChunks` (partitioning + false-positive recovery),
    3. `replayChunksWithMode path chunks` (dispatch-specific replay + CRC/ISIZE folding),
    4. byte-aligned 8-byte trailer bounds check, `parseTrailer`, and exact trailer match. -/
def decodeMemberSpeculative (path : W5DispatchPath) (cs : List Nat) (bs : List UInt8) :
    Option (List UInt8 × List UInt8) :=
  match parseGzipHeader bs with
  | none => none
  | some hdrEnd =>
      match decodeMemberChunks bs hdrEnd cs with
      | none => none
      | some (endBit, chunks) =>
          let trailerPos := (endBit + 7) / 8
          if trailerPos + 8 ≤ bs.length then
            match parseTrailer ((bs.drop trailerPos).take 8), replayChunksWithMode path chunks with
            | some (wantCrc, wantSize), some (payload, gotCrc, gotSize) =>
                if gotCrc == wantCrc && gotSize == wantSize then
                  some (payload, bs.drop (trailerPos + 8))
                else none
            | _, _ => none
          else none

/-- **Top-Level Single-Member End-to-End Equivalence Theorem:**
    for EVERY dispatch path, candidate offset list (including poisoned false positives),
    and input byte stream `bs`, `decodeMemberSpeculative` agrees identically with the
    RFC 1951/1952 reference decoder `Upigz.BitDecoder.decodeGzipMemberOne`. -/
theorem decodeMemberSpeculative_eq_rfc1952 (path : W5DispatchPath) (cs : List Nat)
    (bs : List UInt8) :
    decodeMemberSpeculative path cs bs = decodeGzipMemberOne bs := by
  unfold decodeMemberSpeculative decodeGzipMemberOne
  cases hh : parseGzipHeader bs with
  | none => rfl
  | some hdrEnd =>
      have hchunks := decodeMemberChunks_eq_decodeDeflateStream bs hdrEnd cs
      cases hmc : decodeMemberChunks bs hdrEnd cs with
      | none =>
          rw [hmc] at hchunks
          simp only [Option.map_none] at hchunks
          simp only [hmc, ← hchunks]
      | some r =>
          obtain ⟨endBit, chs⟩ := r
          rw [hmc] at hchunks
          simp only [Option.map_some] at hchunks
          simp only [hmc, ← hchunks]
          have heob : ∀ c ∈ chs, ∀ x ∈ c, x ≠ .endOfBlock :=
            fun c hc => (decodeMemberChunks_chunk_invariants hmc c hc).1
          rw [replayChunksWithMode_eq_resolveLZ77 path chs heob]
          by_cases hle : (endBit + 7) / 8 + 8 ≤ bs.length
          · rw [ite_eq_left hle, ite_eq_left hle]
            cases ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
            | none => rfl
            | some tr =>
                obtain ⟨wantCrc, wantSize⟩ := tr
                cases hr : resolveLZ77 chs.flatten [] with
                | none => rfl
                | some payload =>
                    simp only [Option.map_some]
                    by_cases hv : (crc32 payload == wantCrc && isize payload == wantSize) = true
                    · have hv' : verifyTrailer payload (wantCrc, wantSize) = true := by
                        rw [verifyTrailer_eq_true_iff]
                        simp only [Bool.and_eq_true, beq_iff_eq] at hv
                        exact ⟨hv.1.symm, hv.2.symm⟩
                      simp only [hv, hv', ↓reduceIte]
                    · have hv' : verifyTrailer payload (wantCrc, wantSize) = false := by
                        cases hvt : verifyTrailer payload (wantCrc, wantSize) with
                        | false => rfl
                        | true =>
                            have ⟨h1, h2⟩ := (verifyTrailer_eq_true_iff payload wantCrc wantSize).mp hvt
                            have htrue : (crc32 payload == wantCrc && isize payload == wantSize) = true := by
                              simp only [Bool.and_eq_true, beq_iff_eq]
                              exact ⟨h1.symm, h2.symm⟩
                            exact absurd htrue hv
                      simp only [hv, hv', Bool.false_eq_true, ↓reduceIte]
          · rw [ite_eq_right hle, ite_eq_right hle]

/-- Strictly decreasing input consumption for `decodeMemberSpeculative`. -/
theorem decodeMemberSpeculative_progress (path : W5DispatchPath) (cs : List Nat)
    {bs payload rem : List UInt8}
    (h : decodeMemberSpeculative path cs bs = some (payload, rem)) :
    rem.length < bs.length := by
  rw [decodeMemberSpeculative_eq_rfc1952] at h
  exact rfc1952MemberDecoder.progress bs payload rem h

/-- Multi-member speculative gzip stream decoder, terminating by strict decrease on
    `bs.length` via `decodeMemberSpeculative_progress`. -/
def decodeStreamSpeculative (path : W5DispatchPath) (candFn : List UInt8 → List Nat)
    (bs : List UInt8) : Option (List UInt8) :=
  if bs.isEmpty then some []
  else
    match _h : decodeMemberSpeculative path (candFn bs) bs with
    | none => none
    | some (p, rem) =>
        (decodeStreamSpeculative path candFn rem).map (p ++ ·)
termination_by bs.length
decreasing_by
  exact decodeMemberSpeculative_progress path (candFn bs) _h

/-- **Top-Level Multi-Member End-to-End Equivalence Theorem.** -/
theorem decodeStreamSpeculative_eq_rfc1952 (path : W5DispatchPath)
    (candFn : List UInt8 → List Nat) (bs : List UInt8) :
    decodeStreamSpeculative path candFn bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs := by
  cases bs with
  | nil =>
      rw [decodeStreamSpeculative, decodeAllMembers_nil]
      rfl
  | cons b rest =>
      rw [decodeStreamSpeculative, decodeAllMembers.eq_def]
      simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte]
      have hmem := decodeMemberSpeculative_eq_rfc1952 path (candFn (b :: rest)) (b :: rest)
      rw [show rfc1952MemberDecoder.decodeOne (b :: rest) = decodeGzipMemberOne (b :: rest) from rfl,
          ← hmem]
      cases h : decodeMemberSpeculative path (candFn (b :: rest)) (b :: rest) with
      | none => rfl
      | some q =>
          obtain ⟨p, rem⟩ := q
          dsimp only
          rw [decodeStreamSpeculative_eq_rfc1952 path candFn rem]
termination_by bs.length
decreasing_by
  have := decodeMemberSpeculative_progress path (candFn (b :: rest)) h
  exact this

/-- **Unified W5 Dispatch Theorem:** under ANY execution mode, thread count, and chunk
    size, `selectW5Dispatch` produces the exact same output (or rejection) as sequential
    RFC 1951/1952 decoding. -/
theorem selectW5Dispatch_eq_rfc1952 (mode : ExecMode) (threads chunkBytes : Nat)
    (candFn : List UInt8 → List Nat) (bs : List UInt8) :
    decodeStreamSpeculative (selectW5Dispatch mode threads bs.length chunkBytes) candFn bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs :=
  decodeStreamSpeculative_eq_rfc1952 _ candFn bs

/-- **Fake-Header Immunity:** embedded fake `0x1F 0x8B 0x08` bytes inside member payloads
    cannot corrupt `decodeStreamSpeculative`, because member boundaries are certified by
    `rfc1952MemberDecoder.selfDelimiting`. -/
theorem probeGzipHeader_fake_immune (path : W5DispatchPath) (candFn : List UInt8 → List Nat)
    (m₁ m₂ p₁ p₂ : List UInt8)
    (h₁ : decodeGzipMemberOne m₁ = some (p₁, []))
    (h₂ : decodeGzipMemberOne m₂ = some (p₂, [])) :
    decodeStreamSpeculative path candFn (m₁ ++ m₂) = some (p₁ ++ p₂) := by
  rw [decodeStreamSpeculative_eq_rfc1952]
  exact (decodeAllMembers_append_exact rfc1952MemberDecoder.toMemberDecoder
    m₁ m₂ p₁ p₂
    (rfc1952MemberDecoder.selfDelimiting m₁ p₁ m₂ h₁) h₂).1

/-! ## 7. `WindowMap`, `BackwardPhi`, `RingLinear`, and Resource-Bound Closure -/

/-- Connects every chunk emitted by `decodeMemberChunks` to:
    1. `BackwardPhi.traceBack` equivalence (`traceBack_eq_resolve`),
    2. `WindowMap` ordered `List.prod` composition (`pipeline_windowMap_sound`), and
    3. `RingLinear.runRing` equivalence at any `rewindAt ≥ window` (in particular
       `w3RewindAt = 97982` and `w5HTRewindAt = 196286`). -/
theorem decodeMemberSpeculative_windowMap_and_backwardPhi
    {bs : List UInt8} {hdrEnd endBit rewindAt : Nat} {cs : List Nat}
    {chunks : List (List LZ77Symbol)}
    (hrew : window ≤ rewindAt)
    (hchunks : decodeMemberChunks bs hdrEnd cs = some (endBit, chunks)) :
    (∀ c ∈ chunks, ∀ (out : List (WindowSym window)),
      resolve (liftSyms window c) (initWindow window) = some out →
      ∀ (pos : Nat), pos < out.length →
        traceBack (initWindow window) (offsetCmdsOfSyms window c) pos = out[pos]!) ∧
    (∀ (chunksWithMaps : List (List LZ77Symbol × WindowMap window)),
      chunksWithMaps.map Prod.fst = chunks →
      (∀ p ∈ chunksWithMaps, chunkWindowMap window p.1 p.2) →
      let prodMap := (chunksWithMaps.map Prod.snd).reverse.prod
      chunkWindowMap window chunks.flatten prodMap ∧
      prodMap.isBotFree ∧
      (∀ (W : List UInt8), W.length = window →
        (runRing window rewindAt (chunks.flatten.map ofLZ77) W).map (tailN window) =
          prodMap.applyList W)) := by
  have hinv := decodeMemberChunks_chunk_invariants hchunks
  refine ⟨?_, ?_⟩
  · intro c hc out hres pos hpos
    have href := (hinv c hc).2.2.2
    exact traceBack_eq_resolve c (fun l d hm => by have := href l d hm; omega) out hres pos hpos
  · intro chunksWithMaps hmap hcw
    have hpipe := pipeline_windowMap_sound chunksWithMaps hcw
    rw [hmap] at hpipe
    refine ⟨hpipe.1, hpipe.2.1, fun W hW => ?_⟩
    have hdist : distsWithinLZ77 window chunks.flatten := by
      intro l d hm
      obtain ⟨c, hc, hmem⟩ := List.mem_flatten.mp hm
      exact (hinv c hc).2.2.1 l d hmem
    have hring := runRing_byte_eq_resolveLZ77 hrew chunks.flatten [] W hW hdist
    simp only [List.nil_append] at hring
    have htail_eq :
        (resolveLZ77 chunks.flatten W).map (tailN window) =
          (resolveLZ77 chunks.flatten W).map (fun outB => outB.drop (outB.length - window)) := rfl
    rw [hring, htail_eq, hpipe.2.2.2 W hW]

/-- Packages termination, W3/W5 linear-ring capacity ceilings (`max r.length (rewindAt + 258)`),
    canonical 32-bit `TokenCmd` packing bounds, exact literal consumption, and 8-byte zero-pad
    in-bounds safety for every chunk produced by `decodeMemberChunks`. -/
theorem decodeMemberSpeculative_resource_bounds
    {bs : List UInt8} {hdrEnd endBit : Nat} {cs : List Nat}
    {chunks : List (List LZ77Symbol)}
    (hchunks : decodeMemberChunks bs hdrEnd cs = some (endBit, chunks)) :
    (∀ c ∈ chunks,
      (∀ (r r' : List UInt8), window ≤ r.length →
        runRing window w3RewindAt (c.map ofLZ77) r = some r' →
        window ≤ r'.length ∧ r'.length ≤ max r.length (w3RewindAt + 258)) ∧
      (∀ (r r' : List UInt8), window ≤ r.length →
        runRing window w5HTRewindAt (c.map ofLZ77) r = some r' →
        window ≤ r'.length ∧ r'.length ≤ max r.length (w5HTRewindAt + 258)) ∧
      (∀ cmd ∈ (encodeSymbols c).2, cmd.canonical) ∧
      totalLitNeed (encodeSymbols c).2 = (encodeSymbols c).1.length) ∧
    (∀ (lits : List UInt8) (lp litRun : Nat),
      lp + litRun ≤ lits.length → litRun ≤ 8 →
      lp + 8 ≤ (lits ++ List.replicate 8 0).length) := by
  have hinv := decodeMemberChunks_chunk_invariants hchunks
  refine ⟨?_, litRun_zero_pad_in_bounds⟩
  intro c hc
  have href := (hinv c hc).2.2.2
  have hstep : ∀ len dist, .reference len dist ∈ c.map ofLZ77 → len ≤ 258 := by
    intro len dist hm
    obtain ⟨y, hy, hyeq⟩ := List.mem_map.mp hm
    cases y with
    | literal _ => simp [ofLZ77] at hyeq
    | endOfBlock => simp [ofLZ77] at hyeq
    | reference l d =>
        simp only [ofLZ77, Sym.reference.injEq] at hyeq
        obtain ⟨rfl, rfl⟩ := hyeq
        exact (href l d hy).2.1
  have hneed := encodeSymbols_exact_litNeed c
  dsimp only at hneed
  refine ⟨?_, ?_, encodeSymbols_canonical_cmds c href, hneed⟩
  · intro r r' hr hrun
    exact runRing_length_bound_deflate window w3RewindAt (by dsimp [w3RewindAt]; omega)
      (c.map ofLZ77) r r' hr hstep hrun
  · intro r r' hr hrun
    exact runRing_length_bound_deflate window w5HTRewindAt (by dsimp [w5HTRewindAt]; omega)
      (c.map ofLZ77) r r' hr hstep hrun

/-! ## 8. Kernel-Checked 3-Member Vectors Across All 6 Dispatch Paths -/

/-- Poisoned false-positive candidate bit offsets used in end-to-end vector tests. -/
def poisonedCandidates : List Nat := [1, 13, 19, 999]

private theorem all_dispatches_three_member_eq (path : W5DispatchPath) :
    decodeStreamSpeculative path (fun _ => poisonedCandidates)
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) := by
  rw [decodeStreamSpeculative_eq_rfc1952]
  exact three_member_gzip_vector

/-- End-to-end verification across ALL 6 reviewed W3/W5 dispatch paths on the 3-member
    stored (`00`) + fixed (`01`) + dynamic+FHCRC (`10`) gzip vector with poisoned false-positive
    offsets, plus kernel-checked rejection of corrupted `FHCRC` and trailing garbage. -/
theorem endToEnd_three_member_all_dispatches :
    (∀ path : W5DispatchPath,
      decodeStreamSpeculative path (fun _ => poisonedCandidates)
        (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
        some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3)) ∧
    decodeStreamSpeculative .w5HighThread6A (fun _ => poisonedCandidates)
      (vectorMember3.set 10 145) = none ∧
    decodeStreamSpeculative .w3M3aTokenRing (fun _ => poisonedCandidates)
      (vectorMember1 ++ [0xFF]) = none := by
  refine ⟨all_dispatches_three_member_eq, ?_, ?_⟩
  · rw [decodeStreamSpeculative_eq_rfc1952]
    decide +kernel
  · rw [decodeStreamSpeculative_eq_rfc1952]
    decide +kernel

/-- Direct kernel-checked evaluation of `decodeMemberSpeculative` (without rewriting through
    `decodeMemberSpeculative_eq_rfc1952`) exercising `w3M3aTokenRing`, `w5HighThread6A`,
    `w5SplitDirect2T`, `encodeSymbols`, 8-byte zero-pad `replayTokens`, and `crcCombine`
    on `vectorMember3` (dynamic Huffman + `FHCRC`) with poisoned false-positive candidates. -/
theorem kernel_eval_dynamic_fhcrc_dispatches :
    decodeMemberSpeculative .w3M3aTokenRing poisonedCandidates vectorMember3 =
      some (vectorPayload3, []) ∧
    decodeMemberSpeculative .w5HighThread6A poisonedCandidates vectorMember3 =
      some (vectorPayload3, []) ∧
    decodeMemberSpeculative .w5SplitDirect2T poisonedCandidates vectorMember3 =
      some (vectorPayload3, []) := by
  decide +kernel

end Upigz.EndToEnd

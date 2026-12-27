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
import Upigz.BoundaryDiscovery
import Upigz.MultiMemberPlan
import Upigz.CheckpointEncoder
import Upigz.RingReplay
import Upigz.ParallelSchedule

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
3. **Concurrency & deadlock freedom:** `Upigz.ParallelSchedule` models bounded-queue
   sequentially consistent interleavings (`cap ≥ 1`), credit reservation, fair termination,
   ordered publication, and `Pipelined` vs `Barrier` equivalence. Rust `std::thread::scope`,
   `Mutex`/`Condvar`, weak-memory `AtomicUsize` ordering in `par_for_strict`, OS starvation,
   and `DecoupledSpsc2t` bounded-spin rings remain outside Layer-1 Lean semantics.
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

theorem decodeDeflateStreamLoop_invariants (bs : List UInt8) :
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

/-- Executable 4 KiB checkpointed extraction of a chunk's symbolic `WindowMap n`, routing
    directly through `CheckpointEncoder.encodeCheckpoints4K` →
    `CheckpointEncoder.extractWindowViaCheckpoints` →
    `CheckpointEncoder.traceBackCheckedWithCheckpoints` →
    `BackwardPhi.traceBackChecked`. -/
def extractChunkWindowMap4K? (n : Nat) (c : List LZ77Symbol) : Option (WindowMap n) :=
  let tbl := CheckpointEncoder.encodeCheckpoints4K n c
  CheckpointEncoder.extractWindowViaCheckpoints (initWindow n) tbl (outEnd n tbl.cmds)

/-- For distance-bounded chunks, checkpointed backward extraction `extractChunkWindowMap4K?`
    equals forward symbolic extraction `extractChunkWindowMap?`. -/
theorem extractChunkWindowMap4K?_eq_extractChunkWindowMap? {n : Nat} (c : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ c → 0 < dist ∧ dist ≤ n) :
    extractChunkWindowMap4K? n c = extractChunkWindowMap? n c := by
  unfold extractChunkWindowMap4K? extractChunkWindowMap?
  set tbl := CheckpointEncoder.encodeCheckpoints4K n c
  have hcmds : tbl.cmds = offsetCmdsOfSyms n c :=
    CheckpointEncoder.encodeCheckpoints_cmds_eq CheckpointEncoder.checkpointStride4K n c
  have hinit_len : (initWindow n).length = n := by simp [initWindow]
  have hvalid : validCmds (initWindow n).length tbl.cmds := by
    rw [hinit_len, hcmds]; exact validCmds_offsetCmdsOfSyms n c hdist
  obtain ⟨out, hex, hlen_out⟩ := execForward_length tbl.cmds (initWindow n) hvalid
  have hres : resolve (liftSyms n c) (initWindow n) = some out := by
    have h := execForward_offsetCmdsOfSyms (n := n) c (initWindow n)
    rw [hinit_len, ← hcmds] at h
    exact h.symm.trans hex
  rw [hres]
  have hout_len : out.length = outEnd n tbl.cmds :=
    hlen_out.trans (congrArg (fun k => outEnd k tbl.cmds) hinit_len)
  dsimp only
  by_cases hn : n ≤ out.length
  · rw [dite_eq_left hn]
    have hcp := CheckpointEncoder.extractWindowViaCheckpoints_4k_sound
      (initWindow n) hinit_len c hdist out hres hn
    change CheckpointEncoder.extractWindowViaCheckpoints (initWindow n) tbl (outEnd n tbl.cmds) =
      some (extractWindow out hn)
    rw [← hout_len]
    exact hcp
  · rw [dite_eq_right hn]
    unfold CheckpointEncoder.extractWindowViaCheckpoints
    have hnot : ¬ n ≤ outEnd n tbl.cmds := by omega
    rw [ite_eq_right hnot]

/-- A successful `extractChunkWindowMap4K?` on a valid EOB-free, positive-distance-bounded chunk
    certifies `chunkWindowMap n c φ` (and `isAllBytesB φ = true` implies `φ.allBytes`). -/
theorem extractChunkWindowMap4K?_chunkWindowMap {n : Nat} {c : List LZ77Symbol}
    {φ : WindowMap n}
    (hdist : ∀ len dist, .reference len dist ∈ c → 0 < dist ∧ dist ≤ n)
    (heob : ∀ x ∈ c, x ≠ .endOfBlock)
    (h : extractChunkWindowMap4K? n c = some φ) :
    chunkWindowMap n c φ ∧ (isAllBytesB φ = true → φ.allBytes) := by
  have hdistW : distsWithinLZ77 n c := fun l d hm => (hdist l d hm).2
  rw [extractChunkWindowMap4K?_eq_extractChunkWindowMap? c hdist] at h
  unfold extractChunkWindowMap? at h
  cases hres : resolve (liftSyms n c) (initWindow n) with
  | none => simp [hres] at h
  | some out =>
      simp only [hres] at h
      split at h
      · rename_i hn
        simp only [Option.some.injEq] at h
        exact ⟨⟨hdistW, heob, out, hn, hres, h⟩, (isAllBytesB_eq_true_iff φ).mp⟩
      · simp at h

private theorem ringSync_tailN_self (n : Nat) (acc : List UInt8) :
    RingReplay.RingSync n (tailN n acc) acc := by
  by_cases h : n ≤ acc.length
  · unfold RingReplay.RingSync tailN
    have hlen : (acc.drop (acc.length - n)).length = n := by rw [List.length_drop]; omega
    exact ⟨by omega, by rw [hlen, Nat.sub_self, List.drop_zero], by omega, fun _ => h⟩
  · have hself : tailN n acc = acc := by
      unfold tailN
      rw [show acc.length - n = 0 from by omega, List.drop_zero]
    rw [hself]
    exact RingReplay.RingSync.refl n acc

/-- Single-chunk token+ring replay:
    `encodeSymbols` → 8-byte zero-padded `RingReplay.replayTokensOnRing` on the bounded
    ring `tailN window acc` (at exact `rewindAt`) → emit `seg` directly from the ring →
    `crcCombine` + `isize` fold. When `c` has distances exceeding `window` (unreachable for
    RFC 1951 streams), falls back to exact `replayTokens`. -/
def replayChunkTokenRing (rewindAt : Nat) (acc : List UInt8) (crc : BitVec 32) (sz : Nat)
    (c : List LZ77Symbol) : Option (List UInt8 × BitVec 32 × Nat) :=
  let (lits, cmds) := encodeSymbols c
  if distsWithinB window c then
    match RingReplay.replayTokensOnRing window rewindAt (lits ++ List.replicate 8 0) cmds
        (tailN window acc) [] with
    | none => none
    | some (_, seg) =>
        some (acc ++ seg, crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod)
  else
    match replayTokens (lits ++ List.replicate 8 0) cmds acc with
    | none => none
    | some acc' =>
        let seg := acc'.drop acc.length
        some (acc', crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod)

private theorem replayChunkTokenRing_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt)
    (acc : List UInt8) (crc : BitVec 32) (sz : Nat) (c : List LZ77Symbol) :
    replayChunkTokenRing rewindAt acc crc sz c =
      (resolveLZ77 c acc).map fun acc' =>
        let seg := acc'.drop acc.length
        (acc', crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod) := by
  unfold replayChunkTokenRing
  by_cases hdistB : distsWithinB window c = true
  · simp only [hdistB, ↓reduceIte]
    have hdist : distsWithinLZ77 window c := (distsWithinB_eq_true_iff window c).mp hdistB
    have hrel := RingReplay.replayTokensOnRing_sync_eq_resolveLZ77 window rewindAt hrew c
      (tailN window acc) acc (ringSync_tailN_self window acc) hdist
    dsimp only at hrel ⊢
    cases hres : resolveLZ77 c acc with
    | none =>
        simp only [hres] at hrel
        rw [hrel]
        rfl
    | some out =>
        simp only [hres] at hrel
        obtain ⟨ring', seg, hrun, hout, _⟩ := hrel
        rw [hrun]
        simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq]
        have hdrop : out.drop acc.length = seg := by
          rw [hout, List.drop_left]
        exact ⟨hout.symm, by rw [hdrop], by rw [hdrop]⟩
  · simp only [hdistB, Bool.false_eq_true, ↓reduceIte]
    have hpad : replayTokens (encodeSymbols c).1 (encodeSymbols c).2 acc =
        replayTokens ((encodeSymbols c).1 ++ List.replicate 8 0) (encodeSymbols c).2 acc := by
      have hneed := encodeSymbols_exact_litNeed c
      dsimp only at hneed
      exact (replayTokens_zero_pad_invariance (encodeSymbols c).1 (encodeSymbols c).2 acc
        (by omega)).symm
    have henc := replayTokens_encodeSymbols c acc
    dsimp only at henc ⊢
    rw [← hpad, henc]
    cases resolveLZ77 c acc <;> rfl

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

/-! ## 9. Compositional Typed-Block Partitioning, Rolling-Ring Dispatch & Unified Closure -/

/-- Fuel-bounded typed-block decoder mirroring `decodeUntilStop` while preserving each
    block's exact `BlockType` (`.stored`, `.fixed`, `.dynamic`) so `.stored` blocks flow
    directly through `RingReplay.runRingItemsEmit` / `pushStoredRing`. Uses structural fuel
    for clean, direct kernel evaluation under `decide +kernel`. -/
def decodeTypedUntilStopLoop (bs : List UInt8) :
    Nat → Nat → Nat → Option (Nat × Bool × List (BlockType × List LZ77Symbol))
  | 0, p, _ => some (p, false, [])
  | fuel + 1, p, stop =>
      if p ≥ stop then
        some (p, false, [])
      else
        match (rfc1951BlockDecoder bs).step p with
        | none => none
        | some (next, true, bt, syms) => some (next, true, [(bt, syms)])
        | some (next, false, bt, syms) =>
            match decodeTypedUntilStopLoop bs fuel next stop with
            | none => none
            | some (endPos, fin, rest) => some (endPos, fin, (bt, syms) :: rest)

/-- Decode typed DEFLATE blocks starting at bit offset `p` until reaching `stop` or
    `BFINAL = 1`. -/
def decodeTypedUntilStop (bs : List UInt8) (p stop : Nat) :
    Option (Nat × Bool × List (BlockType × List LZ77Symbol)) :=
  decodeTypedUntilStopLoop bs (stop - p) p stop

private theorem decodeTypedUntilStopLoop_eq_of_sufficient_fuel (bs : List UInt8) :
    ∀ (k f1 f2 p stop : Nat),
      stop - p ≤ k →
      stop - p ≤ f1 →
      stop - p ≤ f2 →
      decodeTypedUntilStopLoop bs f1 p stop = decodeTypedUntilStopLoop bs f2 p stop
  | 0, f1, f2, p, stop, hk, _, _ => by
      have hge : p ≥ stop := by omega
      cases f1 <;> cases f2 <;> simp [decodeTypedUntilStopLoop, hge]
  | k + 1, f1, f2, p, stop, hk, hf1, hf2 => by
      by_cases hge : p ≥ stop
      · cases f1 <;> cases f2 <;> simp [decodeTypedUntilStopLoop, hge]
      · cases f1 with
        | zero => omega
        | succ f1' =>
            cases f2 with
            | zero => omega
            | succ f2' =>
                unfold decodeTypedUntilStopLoop
                simp only [hge, ↓reduceIte]
                cases hs : (rfc1951BlockDecoder bs).step p with
                | none => rfl
                | some r =>
                    obtain ⟨next, bf, bt, syms⟩ := r
                    have ⟨hgt, _⟩ := decodeDeflateBlockStep_progress hs
                    cases bf with
                    | true => rfl
                    | false =>
                        have hrec := decodeTypedUntilStopLoop_eq_of_sufficient_fuel bs k f1' f2'
                          next stop (by omega) (by omega) (by omega)
                        simp only [hrec]

theorem decodeTypedUntilStop_step_eq (bs : List UInt8) (p stop : Nat)
    (hlt : ¬ p ≥ stop) :
    decodeTypedUntilStop bs p stop =
      match (rfc1951BlockDecoder bs).step p with
      | none => none
      | some (next, true, bt, syms) => some (next, true, [(bt, syms)])
      | some (next, false, bt, syms) =>
          (decodeTypedUntilStop bs next stop).map fun (e, f, rest) => (e, f, (bt, syms) :: rest) := by
  unfold decodeTypedUntilStop
  have hf : stop - p = (stop - p - 1) + 1 := by omega
  conv_lhs =>
    rw [hf]
    unfold decodeTypedUntilStopLoop
  simp only [hlt, ↓reduceIte]
  cases hs : (rfc1951BlockDecoder bs).step p with
  | none => rfl
  | some r =>
      obtain ⟨next, bf, bt, syms⟩ := r
      have ⟨hgt, _⟩ := decodeDeflateBlockStep_progress hs
      cases bf with
      | true => rfl
      | false =>
          have hfuel := decodeTypedUntilStopLoop_eq_of_sufficient_fuel bs
            (stop - next) (stop - p - 1) (stop - next) next stop
            (Nat.le_refl _) (by omega) (Nat.le_refl _)
          dsimp only
          rw [hfuel]
          cases decodeTypedUntilStopLoop bs (stop - next) next stop <;> rfl

/-- Exact bridge from `decodeTypedUntilStop` (forgetting `BlockType` and flattening) to
    `Upigz.Composition.decodeUntilStop`. -/
theorem decodeTypedUntilStop_eq_decodeUntilStop (bs : List UInt8) (p stop : Nat) :
    (decodeTypedUntilStop bs p stop).map
      (fun (e, f, blks) => (e, f, (blks.map Prod.snd).flatten)) =
    decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop := by
  by_cases hge : p ≥ stop
  · rw [decodeUntilStop, dite_eq_left hge]
    unfold decodeTypedUntilStop
    rw [show stop - p = 0 from by omega]
    simp [decodeTypedUntilStopLoop]
  · rw [decodeTypedUntilStop_step_eq bs p stop hge]
    cases hs : (rfc1951BlockDecoder bs).step p with
    | none =>
        rw [decodeUntilStop_step_none _ p stop hge hs]
        rfl
    | some r =>
        obtain ⟨next, bf, bt, bsyms⟩ := r
        cases bf with
        | true =>
            rw [decodeUntilStop_step_fin _ p stop next bt bsyms hge hs]
            simp
        | false =>
            rw [decodeUntilStop_step_cons _ p stop next bt bsyms hge hs]
            have ih := decodeTypedUntilStop_eq_decodeUntilStop bs next stop
            simp only
            cases hrec : decodeTypedUntilStop bs next stop with
            | none =>
                rw [hrec] at ih
                simp only [Option.map_none] at ih ⊢
                rw [← ih]
            | some q =>
                obtain ⟨e, f, rest⟩ := q
                rw [hrec] at ih
                simp only [Option.map_some] at ih ⊢
                rw [← ih]
                simp
termination_by stop - p
decreasing_by
  have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ hs
  omega

/-- Exact splitting law for `decodeTypedUntilStop` at any intermediate cursor `s ≤ stop`. -/
theorem decodeTypedUntilStop_split_le (bs : List UInt8) (p s stop : Nat) (hle : s ≤ stop) :
    match decodeTypedUntilStop bs p s with
    | none => decodeTypedUntilStop bs p stop = none
    | some (e₁, true, b₁) => decodeTypedUntilStop bs p stop = some (e₁, true, b₁)
    | some (e₁, false, b₁) =>
        decodeTypedUntilStop bs p stop =
          (decodeTypedUntilStop bs e₁ stop).map (fun (e₂, f₂, b₂) => (e₂, f₂, b₁ ++ b₂)) := by
  by_cases hge : p ≥ s
  · have heq : decodeTypedUntilStop bs p s = some (p, false, []) := by
      unfold decodeTypedUntilStop
      rw [show s - p = 0 from by omega]
      rfl
    rw [heq]
    dsimp only
    cases decodeTypedUntilStop bs p stop <;> simp
  · rw [decodeTypedUntilStop_step_eq bs p s hge,
        decodeTypedUntilStop_step_eq bs p stop (by omega)]
    cases hs : (rfc1951BlockDecoder bs).step p with
    | none => rfl
    | some r =>
        obtain ⟨next, bf, bt, bsyms⟩ := r
        cases bf with
        | true => rfl
        | false =>
            have ih := decodeTypedUntilStop_split_le bs next s stop hle
            cases hrec : decodeTypedUntilStop bs next s with
            | none =>
                rw [hrec] at ih
                simp only [hrec, Option.map_none]
                rw [ih]; rfl
            | some q =>
                obtain ⟨e₁, f₁, rest₁⟩ := q
                rw [hrec] at ih
                simp only [hrec, Option.map_some]
                cases f₁ with
                | true =>
                    dsimp only at ih ⊢
                    rw [ih]; rfl
                | false =>
                    dsimp only at ih ⊢
                    rw [ih]
                    cases decodeTypedUntilStop bs e₁ stop with
                    | none => rfl
                    | some t => obtain ⟨e₂, f₂, b₂⟩ := t; simp
termination_by s - p
decreasing_by
  have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ hs
  omega

theorem decodeTypedUntilStop_invariants (bs : List UInt8) (p stop endPos : Nat)
    (fin : Bool) (blocks : List (BlockType × List LZ77Symbol))
    (hd : decodeTypedUntilStop bs p stop = some (endPos, fin, blocks)) :
    ∀ blk ∈ blocks,
      (∀ x ∈ blk.2, x ≠ .endOfBlock) ∧
      distsWithinLZ77 window blk.2 := by
  by_cases hge : p ≥ stop
  · unfold decodeTypedUntilStop at hd
    rw [show stop - p = 0 from by omega] at hd
    simp only [decodeTypedUntilStopLoop, Option.some.injEq, Prod.mk.injEq] at hd
    obtain ⟨_, _, rfl⟩ := hd
    intro _ hm; cases hm
  · rw [decodeTypedUntilStop_step_eq bs p stop hge] at hd
    cases hs : (rfc1951BlockDecoder bs).step p with
    | none => simp [hs] at hd
    | some r =>
        obtain ⟨next, bf, bt, bsyms⟩ := r
        simp only [hs] at hd
        have heob := decodeDeflateBlockStep_eobFree hs
        have hdist := decodeDeflateBlockStep_distsValid hs
        cases bf with
        | true =>
            simp only [Option.some.injEq, Prod.mk.injEq] at hd
            obtain ⟨_, _, rfl⟩ := hd
            intro blk hmem
            simp only [List.mem_singleton] at hmem
            subst hmem
            exact ⟨heob, hdist⟩
        | false =>
            cases hrec : decodeTypedUntilStop bs next stop with
            | none => simp [hrec] at hd
            | some q =>
                obtain ⟨ep, f, rest⟩ := q
                simp only [hrec, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hd
                obtain ⟨_, _, rfl⟩ := hd
                have ih := decodeTypedUntilStop_invariants bs next stop ep f rest hrec
                intro blk hmem
                rcases List.mem_cons.mp hmem with rfl | htail
                · exact ⟨heob, hdist⟩
                · exact ih blk htail
termination_by stop - p
decreasing_by
  have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ hs
  omega

/-- Bounded-retry typed-block partitioning loop mirroring
    `BoundaryDiscovery.runWithBoundedRetryAux` while preserving each block's exact
    `BlockType`. Once `used ≥ maxRetries` or `cands` is exhausted, it falls back
    deterministically to `decodeTypedUntilStop bs cur stop`. -/
def decodeBlockTypedPartitionsAux (bs : List UInt8) (maxRetries used cur stop : Nat) :
    List Nat → Option (Nat × Bool × List (BlockType × List LZ77Symbol) × Nat)
  | [] =>
      (decodeTypedUntilStop bs cur stop).map fun (endPos, fin, blks) => (endPos, fin, blks, used)
  | s :: rest =>
      if used ≥ maxRetries then
        (decodeTypedUntilStop bs cur stop).map fun (endPos, fin, blks) => (endPos, fin, blks, used)
      else if s ≤ cur ∨ s ≥ stop then
        decodeBlockTypedPartitionsAux bs maxRetries used cur stop rest
      else
        match decodeTypedUntilStop bs cur s with
        | none => none
        | some (endPos, true, blks) => some (endPos, true, blks, used)
        | some (endPos, false, blks) =>
            let used' := if endPos = s then used else used + 1
            match decodeBlockTypedPartitionsAux bs maxRetries used' endPos stop rest with
            | none => none
            | some (endFinal, fin, restBlks, finalUsed) =>
                some (endFinal, fin, blks ++ restBlks, finalUsed)

/-- Top-level bounded-retry typed-block partitioner over `[p, bs.length * 8)`. -/
def decodeBlockTypedPartitions (bs : List UInt8) (p : Nat) (cands : List Nat) (maxRetries : Nat) :
    Option (Nat × Bool × List (BlockType × List LZ77Symbol) × Nat) :=
  decodeBlockTypedPartitionsAux bs maxRetries 0 p (bs.length * 8) cands

/-- Exact forgetful simulation connecting `decodeBlockTypedPartitionsAux` directly to
    `BoundaryDiscovery.runWithBoundedRetryAux`. -/
theorem decodeBlockTypedPartitionsAux_eq_runWithBoundedRetryAux (bs : List UInt8)
    (maxRetries : Nat) :
    ∀ (cands : List Nat) (used cur stop : Nat),
      (decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands).map
        (fun (e, f, blks, r) => (e, f, (blks.map Prod.snd).flatten, r)) =
      BoundaryDiscovery.runWithBoundedRetryAux
        (rfc1951BlockDecoder bs).toBlockDecoder maxRetries used cur stop cands
  | [], used, cur, stop => by
      unfold decodeBlockTypedPartitionsAux BoundaryDiscovery.runWithBoundedRetryAux
      rw [← decodeTypedUntilStop_eq_decodeUntilStop bs cur stop]
      cases decodeTypedUntilStop bs cur stop <;> simp
  | s :: rest, used, cur, stop => by
      unfold decodeBlockTypedPartitionsAux BoundaryDiscovery.runWithBoundedRetryAux
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap, ite_eq_left hcap,
            ← decodeTypedUntilStop_eq_decodeUntilStop bs cur stop]
        cases decodeTypedUntilStop bs cur stop <;> simp
      · rw [ite_eq_right hcap, ite_eq_right hcap]
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip, ite_eq_left hskip]
          exact decodeBlockTypedPartitionsAux_eq_runWithBoundedRetryAux bs maxRetries
            rest used cur stop
        · rw [ite_eq_right hskip, ite_eq_right hskip]
          have hstep := decodeTypedUntilStop_eq_decodeUntilStop bs cur s
          cases hd : decodeTypedUntilStop bs cur s with
          | none =>
              rw [hd] at hstep
              simp only [Option.map_none] at hstep
              rw [← hstep]
              rfl
          | some q =>
              obtain ⟨ep, bf, blks⟩ := q
              rw [hd] at hstep
              simp only [Option.map_some] at hstep
              rw [← hstep]
              cases bf with
              | true => simp
              | false =>
                  have ih := decodeBlockTypedPartitionsAux_eq_runWithBoundedRetryAux bs maxRetries
                    rest (if ep = s then used else used + 1) ep stop
                  cases hrec : decodeBlockTypedPartitionsAux bs maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none =>
                      rw [hrec] at ih
                      simp only [Option.map_none] at ih
                      dsimp only
                      rw [hrec, ← ih]
                      rfl
                  | some t =>
                      obtain ⟨eF, finF, restBlks, rF⟩ := t
                      rw [hrec] at ih
                      simp only [Option.map_some] at ih
                      dsimp only
                      rw [hrec, ← ih]
                      simp [List.map_append, List.flatten_append]

private theorem decodeBlockTypedPartitionsAux_eq_decodeTypedUntilStop (bs : List UInt8)
    (maxRetries : Nat) :
    ∀ (cands : List Nat) (used cur stop : Nat),
      (decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands).map
        (fun (e, f, blks, _) => (e, f, blks)) =
      decodeTypedUntilStop bs cur stop
  | [], used, cur, stop => by
      unfold decodeBlockTypedPartitionsAux
      cases decodeTypedUntilStop bs cur stop <;> simp
  | s :: rest, used, cur, stop => by
      unfold decodeBlockTypedPartitionsAux
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap]
        cases decodeTypedUntilStop bs cur stop <;> simp
      · rw [ite_eq_right hcap]
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip]
          exact decodeBlockTypedPartitionsAux_eq_decodeTypedUntilStop bs maxRetries
            rest used cur stop
        · rw [ite_eq_right hskip]
          have hsplit := decodeTypedUntilStop_split_le bs cur s stop (by omega)
          cases hd : decodeTypedUntilStop bs cur s with
          | none =>
              rw [hd] at hsplit
              simp [hsplit]
          | some r =>
              obtain ⟨ep, bf, blks⟩ := r
              rw [hd] at hsplit
              cases bf with
              | true => simp [hsplit]
              | false =>
                  have ih := decodeBlockTypedPartitionsAux_eq_decodeTypedUntilStop bs maxRetries
                    rest (if ep = s then used else used + 1) ep stop
                  dsimp only at hsplit ⊢
                  rw [hsplit]
                  cases hrec : decodeBlockTypedPartitionsAux bs maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none =>
                      rw [hrec] at ih
                      simp only [Option.map_none] at ih
                      rw [← ih]
                      rfl
                  | some t =>
                      obtain ⟨eF, finF, restBlks, rF⟩ := t
                      rw [hrec] at ih
                      simp only [Option.map_some] at ih
                      rw [← ih]
                      rfl

private theorem decodeBlockTypedPartitionsAux_retries_le (bs : List UInt8) (maxRetries stop : Nat) :
    ∀ (cands : List Nat) (used cur endBit : Nat) (fin : Bool)
      (blocks : List (BlockType × List LZ77Symbol)) (retries : Nat),
      used ≤ maxRetries →
      decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands =
        some (endBit, fin, blocks, retries) →
      retries ≤ maxRetries
  | [], used, cur, _, _, _, retries, hused, hrun => by
      unfold decodeBlockTypedPartitionsAux at hrun
      cases hdt : decodeTypedUntilStop bs cur stop with
      | none => simp [hdt] at hrun
      | some _ =>
          simp only [hdt, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hrun
          obtain ⟨_, _, _, rfl⟩ := hrun
          exact hused
  | s :: rest, used, cur, endBit, fin, blocks, retries, hused, hrun => by
      unfold decodeBlockTypedPartitionsAux at hrun
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap] at hrun
        cases hdt : decodeTypedUntilStop bs cur stop with
        | none => simp [hdt] at hrun
        | some _ =>
            simp only [hdt, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hrun
            obtain ⟨_, _, _, rfl⟩ := hrun
            exact hused
      · rw [ite_eq_right hcap] at hrun
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip] at hrun
          exact decodeBlockTypedPartitionsAux_retries_le bs maxRetries stop rest
            used cur endBit fin blocks retries hused hrun
        · rw [ite_eq_right hskip] at hrun
          cases hdt : decodeTypedUntilStop bs cur s with
          | none => simp [hdt] at hrun
          | some r =>
              obtain ⟨ep, bf, blks⟩ := r
              cases bf with
              | true =>
                  simp only [hdt, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, _, rfl⟩ := hrun
                  exact hused
              | false =>
                  simp only [hdt] at hrun
                  have hused' : (if ep = s then used else used + 1) ≤ maxRetries := by
                    split <;> omega
                  cases hrec : decodeBlockTypedPartitionsAux bs maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none => simp [hrec] at hrun
                  | some q =>
                      obtain ⟨eF, finF, blksF, rF⟩ := q
                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hrun
                      obtain ⟨_, _, _, rfl⟩ := hrun
                      exact decodeBlockTypedPartitionsAux_retries_le bs maxRetries stop rest
                        (if ep = s then used else used + 1) ep eF finF blksF rF hused' hrec

private theorem decodeBlockTypedPartitionsAux_spec (bs : List UInt8) (maxRetries used cur stop : Nat)
    (cands : List Nat) :
    (match decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands with
     | none => decodeDeflateStream bs cur = none
     | some (endBit, true, blocks, _) =>
         decodeDeflateStream bs cur = some (endBit, (blocks.map Prod.snd).flatten)
     | some (endBit, false, blocks, _) =>
         decodeDeflateStream bs cur =
           (decodeDeflateStream bs endBit).map fun (e, tail) =>
             (e, (blocks.map Prod.snd).flatten ++ tail)) ∧
    (∀ endBit fin blocks retries,
      decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands =
        some (endBit, fin, blocks, retries) →
      (used ≤ maxRetries → retries ≤ maxRetries) ∧
      ∀ blk ∈ blocks, (∀ x ∈ blk.2, x ≠ .endOfBlock) ∧ distsWithinLZ77 window blk.2) := by
  have htyped := decodeBlockTypedPartitionsAux_eq_decodeTypedUntilStop bs maxRetries cands used cur stop
  have hu := decodeTypedUntilStop_eq_decodeUntilStop bs cur stop
  have hbridge := decodeDeflateStreamLoop_eq_decodeUntilStop bs cur stop
  refine ⟨?_, ?_⟩
  · cases hr : decodeBlockTypedPartitionsAux bs maxRetries used cur stop cands with
    | none =>
        rw [hr] at htyped
        simp only [Option.map_none] at htyped
        rw [← htyped] at hu
        simp only [Option.map_none] at hu
        rw [← hu] at hbridge
        exact hbridge
    | some q =>
        obtain ⟨endBit, fin, blocks, retries⟩ := q
        rw [hr] at htyped
        simp only [Option.map_some] at htyped
        rw [← htyped] at hu
        simp only [Option.map_some] at hu
        rw [← hu] at hbridge
        cases fin <;> exact hbridge
  · intro endBit fin blocks retries hr
    rw [hr] at htyped
    simp only [Option.map_some] at htyped
    exact ⟨fun hused => decodeBlockTypedPartitionsAux_retries_le bs maxRetries stop
        cands used cur endBit fin blocks retries hused hr,
      decodeTypedUntilStop_invariants bs cur stop endBit fin blocks htyped.symm⟩

/-! ### Reconciling `MultiMemberPlan` over typed blocks -/

/-- Fuel-bounded typed reconciliation loop mirroring `MultiMemberPlan.reconcileChunkPlanLoop`,
    executing `decodeBlockTypedPartitionsAux` up to `plan.provisionalBodyEnd * 8`, stepping
    past disproved fake embedded headers, and draining the unbounded tail to `BFINAL = 1`. -/
def reconcileTypedChunkPlanLoop (fuel : Nat) (bs : List UInt8) (curBit maxRetries chunkBytes : Nat)
    (plan : MultiMemberPlan.MemberChunkPlan) : Option (Nat × List (BlockType × List LZ77Symbol)) :=
  match fuel with
  | 0 => none
  | fuel + 1 =>
      match decodeBlockTypedPartitionsAux bs maxRetries 0 curBit
          (plan.provisionalBodyEnd * 8) plan.starts with
      | none => none
      | some (endBit, true, blocks, _) => some (endBit, blocks)
      | some (endBit, false, blocks, _) =>
          if plan.boundedByCandidate then
            let resumeByte := endBit / 8
            let nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
            let nextPlan := MultiMemberPlan.buildMemberChunkPlan bs resumeByte nextSkip chunkBytes
            match reconcileTypedChunkPlanLoop fuel bs endBit maxRetries chunkBytes nextPlan with
            | none => none
            | some (finalBit, tailBlocks) => some (finalBit, blocks ++ tailBlocks)
          else
            match decodeTypedUntilStop bs endBit (bs.length * 8) with
            | some (finalBit, true, tailBlocks) => some (finalBit, blocks ++ tailBlocks)
            | _ => none

/-- Plan a member's chunks via `MultiMemberPlan.buildMemberChunkPlan` and decode typed
    blocks with bounded-retry candidate stepping and fake-header reconciliation. -/
def planAndDecodeTypedMember (bs : List UInt8) (hdrEnd maxRetries chunkBytes : Nat) :
    Option (Nat × List (BlockType × List LZ77Symbol)) :=
  let plan := MultiMemberPlan.buildMemberChunkPlan bs hdrEnd 0 chunkBytes
  reconcileTypedChunkPlanLoop (bs.length + 3) bs (hdrEnd * 8) maxRetries chunkBytes plan

private def typedPlanFuelOk (bsLen fuel : Nat) (plan : MultiMemberPlan.MemberChunkPlan) : Prop :=
  match plan.boundedByCandidate, plan.nextHeaderCandidate with
  | false, _ => 1 ≤ fuel
  | true, some k =>
      if k < bsLen then bsLen - k + 1 ≤ fuel else 2 ≤ fuel
  | true, none => bsLen + 2 ≤ fuel

private theorem typedPlanFuelOk_step {bs : List UInt8} {fuel endBit chunkBytes : Nat}
    {plan : MultiMemberPlan.MemberChunkPlan}
    (hb : plan.boundedByCandidate = true)
    (hfuel : typedPlanFuelOk bs.length (fuel + 1) plan) :
    let resumeByte := endBit / 8
    let nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
    typedPlanFuelOk bs.length fuel
      (MultiMemberPlan.buildMemberChunkPlan bs resumeByte nextSkip chunkBytes) := by
  intro resumeByte nextSkip
  unfold typedPlanFuelOk at hfuel ⊢
  rw [hb] at hfuel
  unfold MultiMemberPlan.buildMemberChunkPlan
  dsimp only
  cases hnext : MultiMemberPlan.findNextHeaderCandidate bs (max (resumeByte + 8) nextSkip)
      (bs.length - 8) with
  | none =>
      simp only [Option.isSome_none]
      cases hcand : plan.nextHeaderCandidate with
      | none => rw [hcand] at hfuel; omega
      | some k =>
          rw [hcand] at hfuel
          by_cases hk : k < bs.length <;> simp only [hk, ↓reduceIte] at hfuel <;> omega
  | some k' =>
      obtain ⟨hge, hlt, _⟩ := MultiMemberPlan.findNextHeaderCandidate_bounds hnext
      have hk'_lt : k' < bs.length := by omega
      simp only [Option.isSome_some, hk'_lt, ↓reduceIte]
      cases hcand : plan.nextHeaderCandidate with
      | none =>
          rw [hcand] at hfuel
          omega
      | some k =>
          rw [hcand] at hfuel
          have hskip : k + 1 ≤ nextSkip := by
            simp only [nextSkip, hcand, Option.getD_some]
            omega
          by_cases hk : k < bs.length
          · simp only [hk, ↓reduceIte] at hfuel
            omega
          · omega

theorem decodeUntilStop_ge_stop_of_false (d : BlockDecoder) (stop x e : Nat)
    (sy : List LZ77Symbol)
    (hx : decodeUntilStop d x stop = some (e, false, sy)) :
    e ≥ stop := by
  by_cases hxc : x ≥ stop
  · rw [decodeUntilStop, dite_eq_left hxc] at hx
    simp only [Option.some.injEq, Prod.mk.injEq] at hx
    obtain ⟨rfl, _, _⟩ := hx
    exact hxc
  · cases hst : d.step x with
    | none => rw [decodeUntilStop_step_none _ _ _ hxc hst] at hx; cases hx
    | some r =>
        obtain ⟨nx, bf, bt, bsy⟩ := r
        cases bf with
        | true => rw [decodeUntilStop_step_fin _ _ _ _ _ _ hxc hst] at hx; cases hx
        | false =>
            rw [decodeUntilStop_step_cons _ _ _ _ _ _ hxc hst] at hx
            cases hrec : decodeUntilStop d nx stop with
            | none => simp [hrec] at hx
            | some t =>
                obtain ⟨e', f', s'⟩ := t
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hx
                obtain ⟨rfl, rfl, _⟩ := hx
                exact decodeUntilStop_ge_stop_of_false d stop nx e' s' hrec
termination_by stop - x
decreasing_by
  have := d.progress _ _ _ _ _ hst
  omega

theorem decodeTypedUntilStop_eof_eq_decodeDeflateStream (bs : List UInt8) (p : Nat) :
    (match decodeTypedUntilStop bs p (bs.length * 8) with
     | some (finalBit, true, tailBlocks) => some (finalBit, (tailBlocks.map Prod.snd).flatten)
     | _ => none) =
    decodeDeflateStream bs p := by
  have hbridge := decodeDeflateStreamLoop_eq_decodeUntilStop bs p (bs.length * 8)
  have hu := decodeTypedUntilStop_eq_decodeUntilStop bs p (bs.length * 8)
  cases hdt : decodeTypedUntilStop bs p (bs.length * 8) with
  | none =>
      rw [hdt] at hu
      simp only [Option.map_none] at hu
      rw [← hu] at hbridge
      exact hbridge.symm
  | some q =>
      obtain ⟨endBit, fin, tailBlocks⟩ := q
      rw [hdt] at hu
      simp only [Option.map_some] at hu
      rw [← hu] at hbridge
      cases fin with
      | true => exact hbridge.symm
      | false =>
          have hge : endBit ≥ bs.length * 8 :=
            decodeUntilStop_ge_stop_of_false (rfc1951BlockDecoder bs).toBlockDecoder
              (bs.length * 8) p endBit (tailBlocks.map Prod.snd).flatten hu.symm
          have hnone : decodeDeflateStream bs endBit = none := by
            apply decodeDeflateStream_step_none
            cases hst : (rfc1951BlockDecoder bs).step endBit with
            | none => rfl
            | some r =>
                obtain ⟨nx, bf, bt, bsy⟩ := r
                have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hst
                omega
          dsimp only at hbridge ⊢
          rw [hnone] at hbridge
          exact hbridge.symm

private theorem reconcileTypedChunkPlanLoop_spec (bs : List UInt8) (maxRetries chunkBytes : Nat) :
    ∀ (fuel curBit : Nat) (plan : MultiMemberPlan.MemberChunkPlan),
      typedPlanFuelOk bs.length fuel plan →
      match reconcileTypedChunkPlanLoop fuel bs curBit maxRetries chunkBytes plan with
      | none => decodeDeflateStream bs curBit = none
      | some (endBit, blocks) =>
          decodeDeflateStream bs curBit = some (endBit, (blocks.map Prod.snd).flatten) ∧
          ∀ blk ∈ blocks,
            (∀ x ∈ blk.2, x ≠ .endOfBlock) ∧ distsWithinLZ77 window blk.2
  | 0, _, plan, hfuel => by
      unfold typedPlanFuelOk at hfuel
      cases hbc : plan.boundedByCandidate <;> cases hnc : plan.nextHeaderCandidate <;>
        simp [hbc, hnc] at hfuel
  | fuel + 1, curBit, plan, hfuel => by
      unfold reconcileTypedChunkPlanLoop
      have ⟨hpart, hpartInv⟩ := decodeBlockTypedPartitionsAux_spec bs maxRetries 0 curBit
        (plan.provisionalBodyEnd * 8) plan.starts
      cases hr : decodeBlockTypedPartitionsAux bs maxRetries 0 curBit
          (plan.provisionalBodyEnd * 8) plan.starts with
      | none =>
          rw [hr] at hpart
          exact hpart
      | some q =>
          obtain ⟨endBit, bf, blocks, retries⟩ := q
          rw [hr] at hpart
          have hwf1 := (hpartInv endBit bf blocks retries hr).2
          cases bf with
          | true => exact ⟨hpart, hwf1⟩
          | false =>
              dsimp only at hpart ⊢
              by_cases hbc : plan.boundedByCandidate = true
              · rw [ite_eq_left hbc]
                set resumeByte := endBit / 8
                set nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
                set nextPlan := MultiMemberPlan.buildMemberChunkPlan bs resumeByte nextSkip chunkBytes
                have hnextFuel : typedPlanFuelOk bs.length fuel nextPlan :=
                  typedPlanFuelOk_step hbc hfuel
                have ih := reconcileTypedChunkPlanLoop_spec bs maxRetries chunkBytes
                  fuel endBit nextPlan hnextFuel
                cases hrec : reconcileTypedChunkPlanLoop fuel bs endBit maxRetries chunkBytes nextPlan with
                | none =>
                    rw [hrec] at ih
                    rw [hpart, ih]
                    rfl
                | some t =>
                    obtain ⟨finalBit, tailBlocks⟩ := t
                    rw [hrec] at ih
                    obtain ⟨hdecTail, hwf2⟩ := ih
                    refine ⟨?_, ?_⟩
                    · rw [hpart, hdecTail]
                      simp [List.map_append, List.flatten_append]
                    · intro blk hmem
                      rcases List.mem_append.mp hmem with h1 | h2
                      · exact hwf1 blk h1
                      · exact hwf2 blk h2
              · rw [ite_eq_right hbc]
                have heof := decodeTypedUntilStop_eof_eq_decodeDeflateStream bs endBit
                cases ht : decodeTypedUntilStop bs endBit (bs.length * 8) with
                | none =>
                    rw [ht] at heof
                    rw [hpart, ← heof]
                    rfl
                | some t =>
                    obtain ⟨finalBit, finT, tailBlocks⟩ := t
                    rw [ht] at heof
                    cases finT with
                    | false =>
                        rw [hpart, ← heof]
                        rfl
                    | true =>
                        have hwfTail := decodeTypedUntilStop_invariants bs endBit
                          (bs.length * 8) finalBit true tailBlocks ht
                        refine ⟨?_, ?_⟩
                        · rw [hpart, ← heof]
                          simp [List.map_append, List.flatten_append]
                        · intro blk hmem
                          rcases List.mem_append.mp hmem with h1 | h2
                          · exact hwf1 blk h1
                          · exact hwfTail blk h2

private theorem typedPlanFuelOk_initial (bsLen : Nat) (plan : MultiMemberPlan.MemberChunkPlan) :
    typedPlanFuelOk bsLen (bsLen + 3) plan := by
  unfold typedPlanFuelOk
  cases plan.boundedByCandidate <;> cases hnc : plan.nextHeaderCandidate
  · omega
  · omega
  · omega
  · rename_i k
    by_cases hk : k < bsLen <;> simp only [hk, ↓reduceIte] <;> omega

/-- Exact equivalence between `planAndDecodeTypedMember` and `decodeDeflateStream`,
    plus per-block well-formedness (`eobFree` and `distsWithinLZ77 window`). -/
theorem planAndDecodeTypedMember_spec (bs : List UInt8) (hdrEnd maxRetries chunkBytes : Nat) :
    match planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
    | none => decodeDeflateStream bs (hdrEnd * 8) = none
    | some (endBit, blocks) =>
        decodeDeflateStream bs (hdrEnd * 8) = some (endBit, (blocks.map Prod.snd).flatten) ∧
        ∀ blk ∈ blocks,
          (∀ x ∈ blk.2, x ≠ .endOfBlock) ∧ distsWithinLZ77 window blk.2 :=
  reconcileTypedChunkPlanLoop_spec bs maxRetries chunkBytes (bs.length + 3) (hdrEnd * 8)
    (MultiMemberPlan.buildMemberChunkPlan bs hdrEnd 0 chunkBytes)
    (typedPlanFuelOk_initial bs.length _)

/-! ### Rolling bounded-ring typed-block replay across all 6 dispatch paths -/

/-- `6A Direct-After-Death` replay carrying ONLY the rolling bounded `(ring, crc, sz)` state
    (starting from `[]`, never an unbounded `acc`) until a block achieves `φ.allBytes`
    marker extinction (extracted via `extractChunkWindowMap4K?`, routing through
    `CheckpointEncoder.encodeCheckpoints4K` → `extractWindowViaCheckpoints` →
    `traceBackCheckedWithCheckpoints` → `BackwardPhi.traceBackChecked`), then executing
    `directSuffixDecode` on the tail using `tailN window ring`. -/
def replayTypedBlocks6AAux (rewindAt : Nat) (ring : List UInt8) (crc : BitVec 32) (sz : Nat) :
    List (BlockType × List LZ77Symbol) → Option (List UInt8 × BitVec 32 × Nat)
  | [] => some ([], crc, sz)
  | (bt, c) :: rest =>
      match RingReplay.replayChunkOnBoundedRing rewindAt ring crc sz bt c with
      | none => none
      | some (ring', seg, crc', sz') =>
          let tailSyms := (rest.map Prod.snd).flatten
          if window ≤ ring'.length && distsWithinB window tailSyms then
            match extractChunkWindowMap4K? window c with
            | some φ =>
                if isAllBytesB φ then
                  match directSuffixDecode tailSyms (tailN window ring') with
                  | none => none
                  | some tailOut =>
                      some (seg ++ tailOut,
                            crcCombine crc' (crc32 tailOut) tailOut.length,
                            (sz' + tailOut.length) % isizeMod)
                else
                  (replayTypedBlocks6AAux rewindAt ring' crc' sz' rest).map
                    fun (tail, cf, sf) => (seg ++ tail, cf, sf)
            | none =>
                (replayTypedBlocks6AAux rewindAt ring' crc' sz' rest).map
                  fun (tail, cf, sf) => (seg ++ tail, cf, sf)
          else
            (replayTypedBlocks6AAux rewindAt ring' crc' sz' rest).map
              fun (tail, cf, sf) => (seg ++ tail, cf, sf)

theorem replayTypedBlocks6AAux_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (blocks : List (BlockType × List LZ77Symbol))
      (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat),
      RingReplay.RingSync window ring hist →
      crc = crc32 hist →
      sz = isize hist →
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      replayTypedBlocks6AAux rewindAt ring crc sz blocks =
        match resolveLZ77 (blocks.map Prod.snd).flatten hist with
        | some out => some (out.drop hist.length, crc32 out, isize out)
        | none => none
  | [], _, hist, crc, sz, _, hcrc, hsz, _, _ => by
      simp [replayTypedBlocks6AAux, hcrc, hsz]
  | (bt, c) :: rest, ring, hist, crc, sz, hsync, hcrc, hsz, heob, hdist => by
      have heobC := heob (bt, c) List.mem_cons_self
      have hdistC := hdist (bt, c) List.mem_cons_self
      have heobR : ∀ p ∈ rest, ∀ s ∈ p.2, s ≠ .endOfBlock :=
        fun p hp => heob p (List.mem_cons_of_mem _ hp)
      have hdistR : ∀ p ∈ rest, distsWithinLZ77 window p.2 :=
        fun p hp => hdist p (List.mem_cons_of_mem _ hp)
      have hstep := RingReplay.replayChunkOnBoundedRing_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz bt c hsync hdistC hcrc hsz
      simp only [replayTypedBlocks6AAux, List.map_cons, List.flatten_cons]
      rw [resolveLZ77_append_eobFree c (rest.map Prod.snd).flatten hist heobC]
      cases hc : resolveLZ77 c hist with
      | none =>
          simp only [hc] at hstep
          simp [hstep]
      | some mid =>
          simp only [hc] at hstep
          simp only [Option.bind_some]
          obtain ⟨ring', seg, hchunk, hmid, hsync'⟩ := hstep
          rw [hchunk]
          dsimp only
          have hih := replayTypedBlocks6AAux_eq_resolveLZ77 rewindAt hrew
            rest ring' mid (crc32 mid) (isize mid) hsync' rfl rfl heobR hdistR
          have hdrop_eq : ∀ (out : List UInt8),
              resolveLZ77 (rest.map Prod.snd).flatten mid = some out →
              seg ++ out.drop mid.length = out.drop hist.length := by
            intro out htail
            have ⟨_, hpref⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten mid out htail
            rw [hmid] at hpref ⊢
            have hsplit : (hist ++ seg) ++ out.drop (hist ++ seg).length = out := by
              conv_lhs => arg 1; rw [← hpref]
              exact List.take_append_drop _ out
            conv_rhs => rw [← hsplit]
            rw [List.append_assoc, List.drop_left]
          have hrec_eq :
              (replayTypedBlocks6AAux rewindAt ring' (crc32 mid) (isize mid) rest).map
                (fun (tail, cf, sf) => (seg ++ tail, cf, sf)) =
              match resolveLZ77 (rest.map Prod.snd).flatten mid with
              | some out => some (out.drop hist.length, crc32 out, isize out)
              | none => none := by
            rw [hih]
            cases htail : resolveLZ77 (rest.map Prod.snd).flatten mid with
            | none => rfl
            | some out =>
                simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, and_true]
                exact hdrop_eq out htail
          set tailSyms := (rest.map Prod.snd).flatten
          by_cases hcond : (window ≤ ring'.length && distsWithinB window tailSyms) = true
          · rw [ite_eq_left hcond]
            simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
            have hmid_len : window ≤ mid.length := hsync'.2.2.2 hcond.1
            have htail_eq : tailN window ring' = tailN window mid := hsync'.2.1
            have hWlen : (tailN window mid).length = window := by
              unfold tailN; rw [List.length_drop]; omega
            cases hex : extractChunkWindowMap4K? window c with
            | none => exact hrec_eq
            | some φ =>
                dsimp only
                by_cases hall : isAllBytesB φ = true
                · rw [ite_eq_left hall, htail_eq]
                  have hsplitM : mid = mid.take (mid.length - window) ++ tailN window mid :=
                    (List.take_append_drop (mid.length - window) mid).symm
                  have hdistTail : distsWithinLZ77 window tailSyms :=
                    (distsWithinB_eq_true_iff window tailSyms).mp hcond.2
                  cases ht : directSuffixDecode tailSyms (tailN window mid) with
                  | none =>
                      unfold directSuffixDecode at ht
                      cases hrT : resolveLZ77 tailSyms (tailN window mid) with
                      | none =>
                          have hfull := resolveLZ77_suffix_window tailSyms
                            (mid.take (mid.length - window)) (tailN window mid) (by rwa [hWlen])
                          rw [← hsplitM, hrT] at hfull
                          rw [hfull]
                          rfl
                      | some full => simp [hrT] at ht
                  | some tailOut =>
                      have hfull := directAfterDeath_output_equiv [] mid tailOut tailSyms
                        (tailN window mid)
                        ⟨mid.take (mid.length - window), by rw [List.nil_append]; exact hsplitM⟩
                        ht (by rwa [hWlen])
                      rw [List.nil_append] at hfull
                      rw [hfull, Option.some.injEq, Prod.mk.injEq]
                      refine ⟨by rw [hmid, List.append_assoc, List.drop_left], ?_⟩
                      rw [Prod.mk.injEq]
                      exact ⟨directAfterDeath_crc_combine mid tailOut,
                        by unfold isize; rw [Nat.mod_add_mod, ← List.length_append]⟩
                · rw [ite_eq_right hall]
                  exact hrec_eq
          · rw [ite_eq_right hcond]
            exact hrec_eq

theorem replayBlocksOnBoundedRingGo_sync (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (blocks : List (BlockType × List LZ77Symbol))
      (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat),
      RingReplay.RingSync window ring hist →
      crc = crc32 hist →
      sz = isize hist →
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      RingReplay.replayBlocksOnBoundedRingGo rewindAt ring crc sz blocks =
        match resolveLZ77 (blocks.map Prod.snd).flatten hist with
        | some out => some (out.drop hist.length, crc32 out, isize out)
        | none => none
  | [], _, hist, crc, sz, _, hcrc, hsz, _, _ => by
      simp [RingReplay.replayBlocksOnBoundedRingGo, hcrc, hsz]
  | (bt, c) :: rest, ring, hist, crc, sz, hsync, hcrc, hsz, heob, hdist => by
      have heobC := heob (bt, c) List.mem_cons_self
      have hdistC := hdist (bt, c) List.mem_cons_self
      have hstep := RingReplay.replayChunkOnBoundedRing_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz bt c hsync hdistC hcrc hsz
      simp only [List.map_cons, List.flatten_cons, RingReplay.replayBlocksOnBoundedRingGo]
      rw [resolveLZ77_append_eobFree c (rest.map Prod.snd).flatten hist heobC]
      cases hc : resolveLZ77 c hist with
      | none =>
          simp only [hc] at hstep
          simp [hstep]
      | some mid =>
          simp only [hc] at hstep
          obtain ⟨ring', seg, hchunk, hmid, hsync'⟩ := hstep
          rw [hchunk]
          dsimp only
          have hih := replayBlocksOnBoundedRingGo_sync rewindAt hrew
            rest ring' mid (crc32 mid) (isize mid) hsync' rfl rfl
            (fun p hp => heob p (List.mem_cons_of_mem _ hp))
            (fun p hp => hdist p (List.mem_cons_of_mem _ hp))
          rw [hih]
          simp only [Option.bind_some]
          cases htail : resolveLZ77 (rest.map Prod.snd).flatten mid with
          | none => simp
          | some out =>
              simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, and_true]
              have ⟨_, hpref⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten mid out htail
              rw [hmid] at hpref ⊢
              have hsplit : (hist ++ seg) ++ out.drop (hist ++ seg).length = out := by
                conv_lhs => arg 1; rw [← hpref]
                exact List.take_append_drop _ out
              conv_rhs => rw [← hsplit]
              rw [List.append_assoc, List.drop_left]

/-- Synchronize a trailing window after appending `seg` onto a full ring (`n ≤ r.length`). -/
theorem ringSync_tailN_append_of_full {n : Nat} {r hist seg : List UInt8}
    (hsync : RingReplay.RingSync n r hist) (hfull : n ≤ r.length) :
    RingReplay.RingSync n (tailN n (tailN n r ++ seg)) (hist ++ seg) := by
  have htail_self : ∀ {l : List UInt8}, l.length = n → tailN n l = l := by
    intro l hl
    unfold tailN
    rw [hl, Nat.sub_self, List.drop_zero]
  have hhist_len : n ≤ hist.length := hsync.2.2.2 hfull
  have htr_len : (tailN n r).length = n := by unfold tailN; rw [List.length_drop]; omega
  have hsync_t : RingReplay.RingSync n (tailN n r) hist :=
    ⟨by omega, (htail_self htr_len).trans hsync.2.1, by omega, fun _ => hhist_len⟩
  have happ := hsync_t.append seg
  have hr_len : (tailN n (tailN n r ++ seg)).length = n := by
    change ((tailN n r ++ seg).drop ((tailN n r ++ seg).length - n)).length = n
    rw [List.length_drop, List.length_append, htr_len]; omega
  exact ⟨by rw [hr_len, List.length_append]; omega,
    (htail_self hr_len).trans happ.2.1,
    by omega,
    fun _ => by rw [List.length_append]; omega⟩

/-- `Split-Direct 2T` rolling-ring replay with real 4 KiB checkpointed marker-extinction
    checks (`extractChunkWindowMap4K?`) and `directSuffixDecode`:
    1. Replays prefix `(btP, cP)` on the bounded ring starting at `[]`, threading `(ringP, pOut, crcP, szP)`.
    2. For middle `(btA, cA)`, if `window ≤ ringP.length ∧ distsWithinB window cA` and
       `extractChunkWindowMap4K? window cP = some φP` with `isAllBytesB φP = true`, executes
       `directSuffixDecode cA (tailN window ringP)` and chains `crcCombine crcP (crc32 aOut) aOut.length`
       and `(szP + aOut.length) % isizeMod`; otherwise runs `RingReplay.replayChunkOnBoundedRing`
       starting from `(ringP, crcP, szP)`.
    3. For suffix `rest`, if `window ≤ ringA.length ∧ distsWithinB window tailSyms` and
       `extractChunkWindowMap4K? window cA = some φA` with `isAllBytesB φA = true`, executes
       `directSuffixDecode tailSyms (tailN window ringA)` and chains `crcCombine crcA (crc32 bOut) bOut.length`
       and `(szA + bOut.length) % isizeMod`; otherwise runs `RingReplay.replayBlocksOnBoundedRingGo`
       starting from `(ringA, crcA, szA)`.
    Never discards `crcP/szP/crcA/szA`. -/
def replayTypedBlocksSplit2T (blocks : List (BlockType × List LZ77Symbol)) :
    Option (List UInt8 × BitVec 32 × Nat) :=
  match blocks with
  | [] => some ([], crc32 [], isize [])
  | [b] => RingReplay.replayBlocksOnBoundedRing w5HTRewindAt [b]
  | (btP, cP) :: (btA, cA) :: rest =>
      match RingReplay.replayChunkOnBoundedRing w5HTRewindAt [] 0#32 0 btP cP with
      | none => none
      | some (ringP, pOut, crcP, szP) =>
          let stepA : Option (List UInt8 × List UInt8 × BitVec 32 × Nat) :=
            if window ≤ ringP.length && distsWithinB window cA then
              match extractChunkWindowMap4K? window cP with
              | some φP =>
                  if isAllBytesB φP then
                    match directSuffixDecode cA (tailN window ringP) with
                    | none => none
                    | some aOut =>
                        some (tailN window (tailN window ringP ++ aOut),
                              aOut,
                              crcCombine crcP (crc32 aOut) aOut.length,
                              (szP + aOut.length) % isizeMod)
                  else
                    RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP crcP szP btA cA
              | none =>
                  RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP crcP szP btA cA
            else
              RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP crcP szP btA cA
          match stepA with
          | none => none
          | some (ringA, aOut, crcA, szA) =>
              let tailSyms := (rest.map Prod.snd).flatten
              let stepB : Option (List UInt8 × BitVec 32 × Nat) :=
                if window ≤ ringA.length && distsWithinB window tailSyms then
                  match extractChunkWindowMap4K? window cA with
                  | some φA =>
                      if isAllBytesB φA then
                        match directSuffixDecode tailSyms (tailN window ringA) with
                        | none => none
                        | some bOut =>
                            some (bOut,
                                  crcCombine crcA (crc32 bOut) bOut.length,
                                  (szA + bOut.length) % isizeMod)
                      else
                        RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA crcA szA rest
                  | none =>
                      RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA crcA szA rest
                else
                  RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA crcA szA rest
              match stepB with
              | none => none
              | some (bOut, crcFinal, szFinal) =>
                  some (pOut ++ aOut ++ bOut, crcFinal, szFinal)

private theorem directSuffix_step_equiv
    {n : Nat} {ring hist : List UInt8} {syms : List LZ77Symbol}
    (hsync : RingReplay.RingSync n ring hist)
    (hfull : n ≤ ring.length)
    (hdist : distsWithinLZ77 n syms) :
    match directSuffixDecode syms (tailN n ring) with
    | none => resolveLZ77 syms hist = none
    | some seg => resolveLZ77 syms hist = some (hist ++ seg) := by
  have hhist_len : n ≤ hist.length := hsync.2.2.2 hfull
  have htail_eq : tailN n ring = tailN n hist := hsync.2.1
  have hWlen : (tailN n hist).length = n := by
    unfold tailN; rw [List.length_drop]; omega
  have hsplit : hist = hist.take (hist.length - n) ++ tailN n hist :=
    (List.take_append_drop (hist.length - n) hist).symm
  rw [htail_eq]
  cases ht : directSuffixDecode syms (tailN n hist) with
  | none =>
      unfold directSuffixDecode at ht
      cases hr : resolveLZ77 syms (tailN n hist) with
      | none =>
          have hfull_eq := resolveLZ77_suffix_window syms
            (hist.take (hist.length - n)) (tailN n hist) (by rwa [hWlen])
          rw [← hsplit, hr] at hfull_eq
          exact hfull_eq
      | some full => simp [hr] at ht
  | some seg =>
      have hfull_eq := directAfterDeath_output_equiv [] hist seg syms
        (tailN n hist) ⟨hist.take (hist.length - n), by rw [List.nil_append]; exact hsplit⟩
        ht (by rwa [hWlen])
      rw [List.nil_append] at hfull_eq
      exact hfull_eq

theorem replayTypedBlocksSplit2T_eq_resolveLZ77
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    replayTypedBlocksSplit2T blocks =
      (resolveLZ77 (blocks.map Prod.snd).flatten []).map fun out =>
        (out, crc32 out, isize out) := by
  have hrew : window ≤ w5HTRewindAt := by dsimp [w5HTRewindAt]; omega
  match blocks with
  | [] => simp [replayTypedBlocksSplit2T]
  | [b] =>
      exact RingReplay.replayBlocksOnBoundedRing_w5ht_eq_resolveLZ77 [b] heob hdist
  | (btP, cP) :: (btA, cA) :: rest =>
      have heobP := heob (btP, cP) List.mem_cons_self
      have heobA := heob (btA, cA) (List.mem_cons_of_mem _ List.mem_cons_self)
      have heobR : ∀ p ∈ rest, ∀ s ∈ p.2, s ≠ .endOfBlock :=
        fun p hp => heob p (List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hp))
      have hdistP := hdist (btP, cP) List.mem_cons_self
      have hdistA := hdist (btA, cA) (List.mem_cons_of_mem _ List.mem_cons_self)
      have hdistR : ∀ p ∈ rest, distsWithinLZ77 window p.2 :=
        fun p hp => hdist p (List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hp))
      simp only [replayTypedBlocksSplit2T, List.map_cons, List.flatten_cons]
      rw [resolveLZ77_append_eobFree cP (cA ++ (rest.map Prod.snd).flatten) [] heobP]
      have hP := RingReplay.replayChunkOnBoundedRing_eq_resolveLZ77 w5HTRewindAt hrew
        [] [] 0#32 0 btP cP (RingReplay.RingSync.nil window) hdistP crc32_nil.symm rfl
      cases hcP : resolveLZ77 cP [] with
      | none =>
          simp only [hcP] at hP
          simp [hP]
      | some outP =>
          simp only [hcP] at hP
          obtain ⟨ringP, segP, hchP, hmidP, hsyncP⟩ := hP
          rw [hchP]
          dsimp only at hmidP ⊢
          rw [List.nil_append] at hmidP
          rw [hmidP] at hsyncP ⊢
          simp only [Option.bind_some]
          rw [resolveLZ77_append_eobFree cA (rest.map Prod.snd).flatten segP heobA]
          -- Prove phase A (whether directSuffixDecode or rolling ring) satisfies the unified contract
          set stepA : Option (List UInt8 × List UInt8 × BitVec 32 × Nat) :=
            if window ≤ ringP.length && distsWithinB window cA then
              match extractChunkWindowMap4K? window cP with
              | some φP =>
                  if isAllBytesB φP then
                    match directSuffixDecode cA (tailN window ringP) with
                    | none => none
                    | some aOut =>
                        some (tailN window (tailN window ringP ++ aOut),
                              aOut,
                              crcCombine (crc32 segP) (crc32 aOut) aOut.length,
                              (isize segP + aOut.length) % isizeMod)
                  else
                    RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
              | none =>
                  RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
            else
              RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
          have hA_spec :
              match resolveLZ77 cA segP with
              | none => stepA = none
              | some outA =>
                  ∃ ringA segA,
                    stepA = some (ringA, segA, crc32 outA, isize outA) ∧
                    outA = segP ++ segA ∧
                    RingReplay.RingSync window ringA outA := by
            have hA_ring := RingReplay.replayChunkOnBoundedRing_eq_resolveLZ77 w5HTRewindAt hrew
              ringP segP (crc32 segP) (isize segP) btA cA hsyncP hdistA rfl rfl
            have hA_ring_spec :
                match resolveLZ77 cA segP with
                | none => RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA = none
                | some outA =>
                    ∃ ringA segA,
                      RingReplay.replayChunkOnBoundedRing w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA =
                        some (ringA, segA, crc32 outA, isize outA) ∧
                      outA = segP ++ segA ∧
                      RingReplay.RingSync window ringA outA := by
              cases hc : resolveLZ77 cA segP with
              | none => simpa [hc] using hA_ring
              | some outA => simpa [hc] using hA_ring
            dsimp only [stepA]
            by_cases hcondA : (window ≤ ringP.length && distsWithinB window cA) = true
            · rw [ite_eq_left hcondA]
              cases hexP : extractChunkWindowMap4K? window cP with
              | none => exact hA_ring_spec
              | some φP =>
                  dsimp only
                  by_cases hallP : isAllBytesB φP = true
                  · rw [ite_eq_left hallP]
                    simp only [Bool.and_eq_true, decide_eq_true_eq] at hcondA
                    have hdsA := directSuffix_step_equiv hsyncP hcondA.1 hdistA
                    cases htA : directSuffixDecode cA (tailN window ringP) with
                    | none => rw [htA] at hdsA; rw [hdsA]
                    | some aOut =>
                        rw [htA] at hdsA
                        rw [hdsA]
                        refine ⟨tailN window (tailN window ringP ++ aOut), aOut, ?_, rfl,
                          ringSync_tailN_append_of_full hsyncP hcondA.1⟩
                        simp only [Option.some.injEq, Prod.mk.injEq, true_and]
                        exact ⟨directAfterDeath_crc_combine segP aOut,
                          by unfold isize; rw [Nat.mod_add_mod, ← List.length_append]⟩
                  · rw [ite_eq_right hallP]; exact hA_ring_spec
            · rw [ite_eq_right hcondA]; exact hA_ring_spec
          cases hcA : resolveLZ77 cA segP with
          | none =>
              rw [hcA] at hA_spec
              change (match stepA with | none => none | some (ringA, aOut, crcA, szA) => _) = none
              rw [hA_spec]
          | some outA =>
              rw [hcA] at hA_spec
              obtain ⟨ringA, segA, hstA, hmidA, hsyncA⟩ := hA_spec
              change (match stepA with | none => none | some (ringA, aOut, crcA, szA) => _) = _
              rw [hstA]
              dsimp only
              have hB_ring := replayBlocksOnBoundedRingGo_sync w5HTRewindAt hrew
                rest ringA outA (crc32 outA) (isize outA) hsyncA rfl rfl heobR hdistR
              set tailSyms := (rest.map Prod.snd).flatten
              have hdistTail : distsWithinLZ77 window tailSyms := by
                intro l d hm
                obtain ⟨syms, hms, hmem⟩ := List.mem_flatten.mp hm
                obtain ⟨blk, hblk, rfl⟩ := List.mem_map.mp hms
                exact hdistR blk hblk l d hmem
              set stepB : Option (List UInt8 × BitVec 32 × Nat) :=
                if window ≤ ringA.length && distsWithinB window tailSyms then
                  match extractChunkWindowMap4K? window cA with
                  | some φA =>
                      if isAllBytesB φA then
                        match directSuffixDecode tailSyms (tailN window ringA) with
                        | none => none
                        | some bOut =>
                            some (bOut,
                                  crcCombine (crc32 outA) (crc32 bOut) bOut.length,
                                  (isize outA + bOut.length) % isizeMod)
                      else
                        RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA (crc32 outA) (isize outA) rest
                  | none =>
                      RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA (crc32 outA) (isize outA) rest
                else
                  RingReplay.replayBlocksOnBoundedRingGo w5HTRewindAt ringA (crc32 outA) (isize outA) rest
              have hB_spec :
                  stepB = match resolveLZ77 tailSyms outA with
                          | some outB => some (outB.drop outA.length, crc32 outB, isize outB)
                          | none => none := by
                dsimp only [stepB]
                by_cases hcondB : (window ≤ ringA.length && distsWithinB window tailSyms) = true
                · rw [ite_eq_left hcondB]
                  cases hexA : extractChunkWindowMap4K? window cA with
                  | none => exact hB_ring
                  | some φA =>
                      dsimp only
                      by_cases hallA : isAllBytesB φA = true
                      · rw [ite_eq_left hallA]
                        simp only [Bool.and_eq_true, decide_eq_true_eq] at hcondB
                        have hdsB := directSuffix_step_equiv hsyncA hcondB.1 hdistTail
                        cases htB : directSuffixDecode tailSyms (tailN window ringA) with
                        | none => rw [htB] at hdsB; rw [hdsB]
                        | some bOut =>
                            rw [htB] at hdsB
                            rw [hdsB]
                            simp only [Option.some.injEq, Prod.mk.injEq]
                            refine ⟨by rw [List.drop_left],
                              directAfterDeath_crc_combine outA bOut,
                              by unfold isize; rw [Nat.mod_add_mod, ← List.length_append]⟩
                      · rw [ite_eq_right hallA]; exact hB_ring
                · rw [ite_eq_right hcondB]; exact hB_ring
              change (match stepB with | none => none | some (bOut, crcFinal, szFinal) => _) = _
              rw [hB_spec]
              cases hcB : resolveLZ77 tailSyms outA with
              | none => simp [hcB]
              | some outB =>
                  simp only [hcB, Option.bind_some, Option.map_some, Option.some.injEq,
                    Prod.mk.injEq, and_true]
                  have ⟨_, hprefB⟩ := resolveLZ77_prefix tailSyms outA outB hcB
                  have hrecon : outA ++ outB.drop outA.length = outB := by
                    calc outA ++ outB.drop outA.length
                        = outB.take outA.length ++ outB.drop outA.length := by rw [hprefB]
                      _ = outB := List.take_append_drop _ outB
                  rw [← hmidA, hrecon]

/-- Connects `replayTypedBlocksSplit2T` directly to `ParallelSchedule.runSplit2TPipelined`
    and `ParallelSchedule.runSplit2TBarrier` on the concrete decoded segment triple `(pOut, aOut, bOut)`. -/
theorem replayTypedBlocksSplit2T_matches_pipelined_and_barrier
    (btP : BlockType) (cP : List LZ77Symbol)
    (btA : BlockType) (cA : List LZ77Symbol)
    (rest : List (BlockType × List LZ77Symbol))
    (out : List UInt8) (crc : BitVec 32) (sz : Nat)
    (heob : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, distsWithinLZ77 window p.2)
    (hrun : replayTypedBlocksSplit2T ((btP, cP) :: (btA, cA) :: rest) = some (out, crc, sz)) :
    ∃ pOut aOut bOut,
      resolveLZ77 cP [] = some pOut ∧
      resolveLZ77 cA pOut = some (pOut ++ aOut) ∧
      resolveLZ77 (rest.map Prod.snd).flatten (pOut ++ aOut) = some (pOut ++ aOut ++ bOut) ∧
      (out, crc, sz) =
        ((ParallelSchedule.runSplit2TPipelined pOut aOut bOut).bytes,
         (ParallelSchedule.runSplit2TPipelined pOut aOut bOut).crc,
         (ParallelSchedule.runSplit2TPipelined pOut aOut bOut).size) ∧
      ParallelSchedule.runSplit2TPipelined pOut aOut bOut =
        ParallelSchedule.runSplit2TBarrier pOut aOut bOut := by
  have heq := replayTypedBlocksSplit2T_eq_resolveLZ77 ((btP, cP) :: (btA, cA) :: rest) heob hdist
  rw [hrun] at heq
  simp only [List.map_cons, List.flatten_cons] at heq
  have heobP := heob (btP, cP) List.mem_cons_self
  have heobA := heob (btA, cA) (List.mem_cons_of_mem _ List.mem_cons_self)
  rw [resolveLZ77_append_eobFree cP (cA ++ (rest.map Prod.snd).flatten) [] heobP] at heq
  cases hp : resolveLZ77 cP [] with
  | none => simp [hp] at heq
  | some pOut =>
      simp only [hp, Option.bind_some] at heq
      rw [resolveLZ77_append_eobFree cA (rest.map Prod.snd).flatten pOut heobA] at heq
      cases ha : resolveLZ77 cA pOut with
      | none => simp [ha] at heq
      | some midA =>
          simp only [ha, Option.bind_some] at heq
          cases hb : resolveLZ77 (rest.map Prod.snd).flatten midA with
          | none => simp [hb] at heq
          | some full =>
              simp only [hb, Option.map_some] at heq
              have hsome := Option.some.inj heq
              simp only [Prod.mk.injEq] at hsome
              obtain ⟨hout, hcrc_eq, hsz_eq⟩ := hsome
              have ⟨_, hprefA⟩ := resolveLZ77_prefix cA pOut midA ha
              have ⟨_, hprefB⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten midA full hb
              let aOut := midA.drop pOut.length
              let bOut := full.drop midA.length
              have hmidA_eq : midA = pOut ++ aOut := by
                have := (List.take_append_drop pOut.length midA).symm
                rwa [hprefA] at this
              have hfull_eq : full = pOut ++ aOut ++ bOut := by
                have htmp : full = midA ++ bOut := by
                  have := (List.take_append_drop midA.length full).symm
                  rwa [hprefB] at this
                rw [htmp, hmidA_eq]
              have ⟨hpb, hbytes, hcrc, hisz⟩ :=
                ParallelSchedule.split2T_pipelined_eq_barrier pOut aOut bOut
              refine ⟨pOut, aOut, bOut, rfl, hmidA_eq ▸ ha, ?_, ?_, hpb⟩
              · rw [show pOut ++ aOut ++ bOut = full from hfull_eq.symm, ← hmidA_eq]; exact hb
              · rw [hout, hcrc_eq, hsz_eq, hbytes, hcrc, hisz, ← hfull_eq]

/-- Direct kernel-checked witness (`decide +kernel`) executing the small-window (`n = 8`)
    `Split-Direct 2T` extinction-gated checkpoint path:
    `extractChunkWindowMap4K? 8 cP` certifies `isAllBytesB = true`, chunks `cA` and `cB`
    decode via `directSuffixDecode` on `tailN 8`, and the threaded `crcCombine`/`isize`
    fold matches `resolveLZ77` on `cP ++ cA ++ cB`. -/
theorem split2T_checkpoint_extinction_kernel :
    let cP : List LZ77Symbol := List.replicate 8 (.literal 65) ++ [.literal 66]
    let cA : List LZ77Symbol := [.reference 3 2, .literal 67]
    let cB : List LZ77Symbol := [.reference 4 4, .literal 68]
    (match resolveLZ77 cP [], extractChunkWindowMap4K? 8 cP with
    | some pOut, some φP =>
        isAllBytesB φP &&
        match directSuffixDecode cA (tailN 8 pOut) with
        | some aOut =>
            let ringA := tailN 8 (tailN 8 pOut ++ aOut)
            match directSuffixDecode cB ringA with
            | some bOut =>
                let crcA := crcCombine (crc32 pOut) (crc32 aOut) aOut.length
                let crcF := crcCombine crcA (crc32 bOut) bOut.length
                let szF := ((isize pOut + aOut.length) % isizeMod + bOut.length) % isizeMod
                (resolveLZ77 (cP ++ cA ++ cB) [] == some (pOut ++ aOut ++ bOut)) &&
                (crcF == crc32 (pOut ++ aOut ++ bOut)) &&
                (szF == isize (pOut ++ aOut ++ bOut))
            | none => false
        | none => false
    | _, _ => false) = true := by
  decide +kernel

/-- Unified rolling bounded-ring replay over typed blocks across all 6 reviewed W3/W5
    dispatch paths (carrying ONLY bounded rings from `[]`, never an unbounded `acc`). -/
def replayTypedBlocksWithMode (path : W5DispatchPath)
    (blocks : List (BlockType × List LZ77Symbol)) : Option (List UInt8 × BitVec 32 × Nat) :=
  match path with
  | .direct1T | .fallbackDirect | .w3M3aTokenRing =>
      RingReplay.replayBlocksOnBoundedRing w3RewindAt blocks
  | .w5HighThreadTokenRing =>
      RingReplay.replayBlocksOnBoundedRing w5HTRewindAt blocks
  | .w5HighThread6A =>
      replayTypedBlocks6AAux w5HTRewindAt [] 0#32 0 blocks
  | .w5SplitDirect2T =>
      replayTypedBlocksSplit2T blocks

/-- **Exact Rolling-Ring Replay Equivalence Across All 6 Dispatch Paths.** -/
theorem replayTypedBlocksWithMode_eq_resolveLZ77 (path : W5DispatchPath)
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    replayTypedBlocksWithMode path blocks =
      (resolveLZ77 (blocks.map Prod.snd).flatten []).map fun out =>
        (out, crc32 out, isize out) := by
  cases path with
  | direct1T | fallbackDirect | w3M3aTokenRing =>
      exact RingReplay.replayBlocksOnBoundedRing_w3_eq_resolveLZ77 blocks heob hdist
  | w5HighThreadTokenRing =>
      exact RingReplay.replayBlocksOnBoundedRing_w5ht_eq_resolveLZ77 blocks heob hdist
  | w5HighThread6A =>
      have h := replayTypedBlocks6AAux_eq_resolveLZ77 w5HTRewindAt
        (by dsimp [w5HTRewindAt]; omega)
        blocks [] [] 0#32 0 (RingReplay.RingSync.nil window) crc32_nil.symm rfl heob hdist
      simp only [replayTypedBlocksWithMode, h]
      cases resolveLZ77 (blocks.map Prod.snd).flatten [] <;> simp
  | w5SplitDirect2T =>
      exact replayTypedBlocksSplit2T_eq_resolveLZ77 blocks heob hdist

/-! ### Compositional member & stream decoders -/

/-- Compositional single-member gzip decoder executing:
    1. `parseGzipHeader` (including RFC 1952 `FHCRC` CRC-16 check),
    2. `planAndDecodeTypedMember` (`MultiMemberPlan` + fake-header reconciliation +
       `BoundaryDiscovery` bounded-retry candidate stepping preserving `BlockType`),
    3. `replayTypedBlocksWithMode` (rolling bounded ring + `pushStoredRing` for `.stored` +
       `replayTokensOnRing` with 8B zero-pad for `.fixed`/`.dynamic` + 6A `directSuffixDecode`
       gated by `extractChunkWindowMap4K?` / `CheckpointEncoder.encodeCheckpoints4K` /
       `traceBackCheckedWithCheckpoints` + 3-way `crcCombine` via
       `ParallelSchedule.runSplit2TPipelined`),
    4. byte-aligned 8-byte trailer bounds check, `parseTrailer`, and exact trailer match. -/
def decodeMemberCompositional (path : W5DispatchPath) (maxRetries chunkBytes : Nat)
    (bs : List UInt8) : Option (List UInt8 × List UInt8) :=
  match parseGzipHeader bs with
  | none => none
  | some hdrEnd =>
      match planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
      | none => none
      | some (endBit, blocks) =>
          let trailerPos := (endBit + 7) / 8
          if trailerPos + 8 ≤ bs.length then
            match parseTrailer ((bs.drop trailerPos).take 8),
                  replayTypedBlocksWithMode path blocks with
            | some (wantCrc, wantSize), some (payload, gotCrc, gotSize) =>
                if gotCrc == wantCrc && gotSize == wantSize then
                  some (payload, bs.drop (trailerPos + 8))
                else none
            | _, _ => none
          else none

/-- **Compositional Single-Member Equivalence Theorem:** for EVERY dispatch path, retry cap,
    chunk size, and input byte stream `bs`, `decodeMemberCompositional` equals the RFC 1951/1952
    reference decoder `Upigz.BitDecoder.decodeGzipMemberOne`. -/
theorem decodeMemberCompositional_eq_rfc1952 (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeMemberCompositional path maxRetries chunkBytes bs = decodeGzipMemberOne bs := by
  unfold decodeMemberCompositional decodeGzipMemberOne
  cases hh : parseGzipHeader bs with
  | none => rfl
  | some hdrEnd =>
      have hplan := planAndDecodeTypedMember_spec bs hdrEnd maxRetries chunkBytes
      cases hp : planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
      | none =>
          rw [hp] at hplan
          simp only [hp, hplan]
      | some q =>
          obtain ⟨endBit, blocks⟩ := q
          rw [hp] at hplan
          obtain ⟨hdef, hwf⟩ := hplan
          simp only [hp, hdef]
          have heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock := fun p hp => (hwf p hp).1
          have hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2 := fun p hp => (hwf p hp).2
          rw [replayTypedBlocksWithMode_eq_resolveLZ77 path blocks heob hdist]
          by_cases hle : (endBit + 7) / 8 + 8 ≤ bs.length
          · rw [ite_eq_left hle, ite_eq_left hle]
            cases ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
            | none => rfl
            | some tr =>
                obtain ⟨wantCrc, wantSize⟩ := tr
                cases hr : resolveLZ77 (blocks.map Prod.snd).flatten [] with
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

/-- Strictly decreasing input consumption for `decodeMemberCompositional`. -/
theorem decodeMemberCompositional_progress (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) {bs payload rem : List UInt8}
    (h : decodeMemberCompositional path maxRetries chunkBytes bs = some (payload, rem)) :
    rem.length < bs.length := by
  rw [decodeMemberCompositional_eq_rfc1952] at h
  exact rfc1952MemberDecoder.progress bs payload rem h

/-- Multi-member compositional gzip stream decoder, terminating on `bs.length` via
    `decodeMemberCompositional_progress`. -/
def decodeStreamCompositional (path : W5DispatchPath) (maxRetries chunkBytes : Nat)
    (bs : List UInt8) : Option (List UInt8) :=
  if bs.isEmpty then some []
  else
    match _h : decodeMemberCompositional path maxRetries chunkBytes bs with
    | none => none
    | some (p, rem) =>
        (decodeStreamCompositional path maxRetries chunkBytes rem).map (p ++ ·)
termination_by bs.length
decreasing_by
  exact decodeMemberCompositional_progress path maxRetries chunkBytes _h

/-- **Compositional Multi-Member Equivalence Theorem.** -/
theorem decodeStreamCompositional_eq_rfc1952 (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeStreamCompositional path maxRetries chunkBytes bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs := by
  cases bs with
  | nil =>
      rw [decodeStreamCompositional, decodeAllMembers_nil]
      rfl
  | cons b rest =>
      rw [decodeStreamCompositional, decodeAllMembers.eq_def]
      simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte]
      have hmem := decodeMemberCompositional_eq_rfc1952 path maxRetries chunkBytes (b :: rest)
      rw [show rfc1952MemberDecoder.decodeOne (b :: rest) = decodeGzipMemberOne (b :: rest) from rfl,
          ← hmem]
      cases h : decodeMemberCompositional path maxRetries chunkBytes (b :: rest) with
      | none => rfl
      | some q =>
          obtain ⟨p, rem⟩ := q
          dsimp only
          rw [decodeStreamCompositional_eq_rfc1952 path maxRetries chunkBytes rem]
termination_by bs.length
decreasing_by
  exact decodeMemberCompositional_progress path maxRetries chunkBytes h

/-- **Unified W5 Compositional Dispatch Theorem.** -/
theorem selectW5Dispatch_compositional_eq_rfc1952 (mode : ExecMode)
    (threads maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeStreamCompositional (selectW5Dispatch mode threads bs.length chunkBytes)
      maxRetries chunkBytes bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs :=
  decodeStreamCompositional_eq_rfc1952 _ maxRetries chunkBytes bs

/-- **Unified Compositional Parallel Closure Theorem:**
    Packages in a single theorem:
    1. exact RFC 1951/1952 observational equality (`decodeStreamCompositional_eq_rfc1952`),
    2. bounded-ring / `runRingItemsEmit` output equality at both `w3RewindAt = 97982` and
       `w5HTRewindAt = 196286` (`RingReplay.replayBlocksOnBoundedRing_eq_resolveLZ77`),
    3. concrete 4 KiB checkpoint encoding (`≤ 4354` byte gap bound), exact checked window
       extraction, and clean `some .bot` short-history handling (`CheckpointEncoder`),
    4. fake embedded header immunity (`MultiMemberPlan.fake_embedded_header_cannot_commit`),
    5. bounded retry cap and exact soundness (`BoundaryDiscovery`),
    6. bounded-queue `cap ≥ 1` deadlock-freedom, fair termination, ordered publication,
       and 2T `SplitDirect` `Pipelined` vs `Barrier` equivalence (`ParallelSchedule`). -/
theorem compositional_parallel_closure :
    (∀ (path : W5DispatchPath) (maxRetries chunkBytes : Nat) (bs : List UInt8),
      decodeStreamCompositional path maxRetries chunkBytes bs =
        decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs) ∧
    (∀ (blocks : List (BlockType × List LZ77Symbol)),
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      RingReplay.replayBlocksOnBoundedRing w3RewindAt blocks =
        (resolveLZ77 (blocks.map Prod.snd).flatten []).map (fun out => (out, crc32 out, isize out)) ∧
      RingReplay.replayBlocksOnBoundedRing w5HTRewindAt blocks =
        (resolveLZ77 (blocks.map Prod.snd).flatten []).map (fun out => (out, crc32 out, isize out))) ∧
    ((∀ (initLen : Nat) (syms : List LZ77Symbol),
        (∀ len dist, .reference len dist ∈ syms → len ≤ 258) →
        let tbl := CheckpointEncoder.encodeCheckpoints4K initLen syms
        let hne : tbl.checkpoints ≠ [] :=
          CheckpointEncoder.encodeCheckpoints_checkpoints_nonempty
            CheckpointEncoder.checkpointStride4K initLen syms
        tbl.checkpoints.IsChain (fun cp₁ cp₂ => cp₂.outPos - cp₁.outPos ≤ 4354) ∧
        outEnd initLen tbl.cmds - (tbl.checkpoints.getLast hne).outPos ≤ 4354) ∧
     (∀ {n : Nat} (init : List (WindowSym n)), init.length = n →
        ∀ (syms : List LZ77Symbol),
          (∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n) →
          ∀ (out : List (WindowSym n)),
            resolve (liftSyms n syms) init = some out →
            ∀ (hn : n ≤ out.length),
              CheckpointEncoder.extractWindowViaCheckpoints init
                (CheckpointEncoder.encodeCheckpoints4K n syms) out.length =
                some (extractWindow out hn)) ∧
     (∀ {n k : Nat} (hk : k ≤ n) (tbl : CheckpointEncoder.CheckpointTable) (pos : Nat),
        pos < n - k →
        CheckpointEncoder.traceBackCheckedWithCheckpoints (shortInitWindow n k hk) tbl pos =
          some .bot)) ∧
    (∀ (m rest p : List UInt8) (chunkBytes : Nat),
      decodeGzipMemberOne m = some (p, []) →
      (∃ k, 0 < k ∧ k < m.length ∧ (MultiMemberPlan.probeHeaderCandidate (m ++ rest) k).isSome) →
      MultiMemberPlan.decodePlannedMember (m ++ rest) chunkBytes = some (p, rest) ∧
      MultiMemberPlan.decodePlannedStream (m ++ rest) chunkBytes =
        (decodeAllMembers rfc1952MemberDecoder.toMemberDecoder rest).map (p ++ ·)) ∧
    (∀ (d : BlockDecoder) (maxRetries p stop : Nat) (cands : List Nat)
       (endPos : Nat) (fin : Bool) (syms : List LZ77Symbol) (retries : Nat),
      BoundaryDiscovery.runWithBoundedRetry d maxRetries p stop cands =
        some (endPos, fin, syms, retries) →
      retries ≤ maxRetries ∧
      decodeUntilStop d p endPos = some (endPos, fin, syms) ∧
      (if fin then isFinalBoundary d p endPos else isTrueBoundary d p endPos)) ∧
    ((∀ (cfg : ParallelSchedule.PipeConfig) (st : ParallelSchedule.PipeState),
        ParallelSchedule.PipeInv cfg st → ¬ ParallelSchedule.isTerminal cfg st →
        ∃ st', ParallelSchedule.PipeStep cfg st st') ∧
     (∀ (cfg : ParallelSchedule.PipeConfig)
        (sched : ParallelSchedule.PipeState → ParallelSchedule.PipeState),
        (∀ s, ParallelSchedule.PipeInv cfg s → ¬ ParallelSchedule.isTerminal cfg s →
          ParallelSchedule.PipeStep cfg s (sched s)) →
        ∃ k st, k ≤ ParallelSchedule.pipeRank cfg ParallelSchedule.initState ∧
          ParallelSchedule.PipeStepsN cfg k ParallelSchedule.initState st ∧
          ParallelSchedule.isTerminal cfg st) ∧
     (∀ (cfg : ParallelSchedule.PipeConfig) (outs : List (List UInt8)),
        cfg.chunks = outs.map some →
        ∀ (st : ParallelSchedule.PipeState),
          ParallelSchedule.PipeSteps cfg ParallelSchedule.initState st →
          ParallelSchedule.isTerminal cfg st →
          st.failed = false ∧
          st.published = outs ∧
          st.foldedCrc = crc32 outs.flatten ∧
          st.foldedIsize = isize outs.flatten) ∧
     (∀ (p a b : List UInt8),
        ParallelSchedule.runSplit2TPipelined p a b = ParallelSchedule.runSplit2TBarrier p a b ∧
        (ParallelSchedule.runSplit2TPipelined p a b).bytes = p ++ a ++ b ∧
        (ParallelSchedule.runSplit2TPipelined p a b).crc = crc32 (p ++ a ++ b) ∧
        (ParallelSchedule.runSplit2TPipelined p a b).size = isize (p ++ a ++ b))) := by
  refine ⟨decodeStreamCompositional_eq_rfc1952, ?_, ?_, ?_, ?_, ?_⟩
  · intro blocks heob hdist
    exact ⟨RingReplay.replayBlocksOnBoundedRing_w3_eq_resolveLZ77 blocks heob hdist,
           RingReplay.replayBlocksOnBoundedRing_w5ht_eq_resolveLZ77 blocks heob hdist⟩
  · exact ⟨CheckpointEncoder.encodeCheckpoints4K_deflate_gap_bound,
           fun init hlen syms hdist out hres hn =>
             CheckpointEncoder.extractWindowViaCheckpoints_4k_sound init hlen syms hdist out hres hn,
           CheckpointEncoder.traceBackCheckedWithCheckpoints_short_history_bot⟩
  · exact MultiMemberPlan.fake_embedded_header_cannot_commit
  · intro d maxRetries p stop cands endPos fin syms retries hrun
    have hle := BoundaryDiscovery.runWithBoundedRetry_retries_le
      d maxRetries p stop cands endPos fin syms retries hrun
    have ⟨hdec, hbd⟩ := BoundaryDiscovery.runWithBoundedRetry_sound
      d maxRetries p stop cands endPos fin syms retries hrun
    exact ⟨hle, hdec, hbd⟩
  · exact ⟨ParallelSchedule.pipe_deadlock_free,
           ParallelSchedule.pipe_terminates_fair,
           ParallelSchedule.pipe_ordered_publication_sound,
           ParallelSchedule.split2T_pipelined_eq_barrier⟩

/-- Direct kernel-checked evaluation (`decide +kernel`, without rewriting through `eq_rfc1952`)
    of `decodeStreamCompositional` across `.w3M3aTokenRing`, `.w5HighThread6A`, and
    `.w5SplitDirect2T` on:
    - the 3-member stored (`00`) + fixed (`01`) + dynamic+`FHCRC` (`10`) vector,
    - `MultiMemberPlan.embeddedFakeHeaderMember ++ vectorMember1` (real embedded fake header),
    - corrupted `FHCRC` (`vectorMember3.set 10 145`) returning `none`. -/
theorem compositional_vectors_kernel :
    decodeStreamCompositional .w3M3aTokenRing 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamCompositional .w5HighThread6A 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamCompositional .w5SplitDirect2T 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamCompositional .w3M3aTokenRing 4 16
      (MultiMemberPlan.embeddedFakeHeaderMember ++ vectorMember1) =
      some (vectorMember1 ++ vectorPayload1) ∧
    decodeStreamCompositional .w5HighThread6A 4 16
      (MultiMemberPlan.embeddedFakeHeaderMember ++ vectorMember1) =
      some (vectorMember1 ++ vectorPayload1) ∧
    decodeStreamCompositional .w3M3aTokenRing 4 16
      (vectorMember3.set 10 145) = none := by
  decide +kernel

/-- Connects every block produced by `planAndDecodeTypedMember` directly to:
    1. `CheckpointEncoder.encodeCheckpoints4K` (`≤ 4354` byte gap bound, unconditionally via
       `decodeDeflateStreamLoop_invariants`),
    2. `CheckpointEncoder.traceBackCheckedWithCheckpoints` exactness against `resolve`, and
    3. `extractChunkWindowMap4K?` exactness and `chunkWindowMap` soundness (plus ordered
       `WindowMap` composition via `pipeline_windowMap_sound`). -/
theorem decodeMemberCompositional_checkpoint_and_windowMap
    {bs : List UInt8} {hdrEnd endBit maxRetries chunkBytes : Nat}
    {blocks : List (BlockType × List LZ77Symbol)}
    (hplan : planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes = some (endBit, blocks)) :
    (∀ blk ∈ blocks,
      let tbl := CheckpointEncoder.encodeCheckpoints4K window blk.2
      let hne : tbl.checkpoints ≠ [] :=
        CheckpointEncoder.encodeCheckpoints_checkpoints_nonempty
          CheckpointEncoder.checkpointStride4K window blk.2
      tbl.checkpoints.IsChain (fun cp₁ cp₂ => cp₂.outPos - cp₁.outPos ≤ 4354) ∧
      outEnd window tbl.cmds - (tbl.checkpoints.getLast hne).outPos ≤ 4354) ∧
    (∀ blk ∈ blocks, ∀ (out : List (WindowSym window)),
      resolve (liftSyms window blk.2) (initWindow window) = some out →
      ∀ (pos : Nat), pos < out.length →
        CheckpointEncoder.traceBackCheckedWithCheckpoints (initWindow window)
          (CheckpointEncoder.encodeCheckpoints4K window blk.2) pos = some out[pos]!) ∧
    (∀ blk ∈ blocks, ∀ (out : List (WindowSym window)),
      resolve (liftSyms window blk.2) (initWindow window) = some out →
      ∀ (hw : window ≤ out.length),
        extractChunkWindowMap4K? window blk.2 = some (extractWindow out hw) ∧
        chunkWindowMap window blk.2 (extractWindow out hw)) ∧
    (∀ (blksWithMaps : List (List LZ77Symbol × WindowMap window)),
      blksWithMaps.map Prod.fst = blocks.map Prod.snd →
      (∀ p ∈ blksWithMaps, extractChunkWindowMap4K? window p.1 = some p.2) →
      chunkWindowMap window (blocks.map Prod.snd).flatten
        (blksWithMaps.map Prod.snd).reverse.prod) := by
  have hspec := planAndDecodeTypedMember_spec bs hdrEnd maxRetries chunkBytes
  rw [hplan] at hspec
  obtain ⟨hdef, hwf⟩ := hspec
  have hrbAll :
      ∀ len dist, .reference len dist ∈ (blocks.map Prod.snd).flatten →
        3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window :=
    (decodeDeflateStreamLoop_invariants bs (by simpa [decodeDeflateStream] using hdef)).2
  have hrbBlk :
      ∀ blk ∈ blocks, ∀ len dist, .reference len dist ∈ blk.2 →
        3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window := by
    intro blk hblk l d hm
    exact hrbAll l d (List.mem_flatten.mpr ⟨blk.2, List.mem_map.mpr ⟨blk, hblk, rfl⟩, hm⟩)
  have hdist' : ∀ blk ∈ blocks, ∀ len dist, .reference len dist ∈ blk.2 → 0 < dist ∧ dist ≤ window := by
    intro blk hblk l d hm
    have ⟨_, _, h1, h2⟩ := hrbBlk blk hblk l d hm
    exact ⟨Nat.lt_of_lt_of_le Nat.zero_lt_one h1, h2⟩
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro blk hblk
    exact CheckpointEncoder.encodeCheckpoints4K_deflate_gap_bound window blk.2
      (fun l d hm => (hrbBlk blk hblk l d hm).2.1)
  · intro blk hblk out hres pos hpos
    have hinit_len : (initWindow window).length = window := List.length_ofFn
    exact CheckpointEncoder.traceBackCheckedWithCheckpoints_eq_resolve
      CheckpointEncoder.checkpointStride4K (initWindow window) hinit_len
      blk.2 (hdist' blk hblk) out hres pos hpos
  · intro blk hblk out hres hw
    have hex : extractChunkWindowMap4K? window blk.2 = some (extractWindow out hw) := by
      rw [extractChunkWindowMap4K?_eq_extractChunkWindowMap? blk.2 (hdist' blk hblk)]
      unfold extractChunkWindowMap?
      rw [hres]
      dsimp only
      rw [dite_eq_left hw]
    exact ⟨hex, ⟨(hwf blk hblk).2, (hwf blk hblk).1, out, hw, hres, rfl⟩⟩
  · intro blksWithMaps hmap hex
    have hcw : ∀ p ∈ blksWithMaps, chunkWindowMap window p.1 p.2 := by
      intro p hp
      have hmem : p.1 ∈ blocks.map Prod.snd := hmap ▸ List.mem_map.mpr ⟨p, hp, rfl⟩
      obtain ⟨blk, hblk, hfst⟩ := List.mem_map.mp hmem
      have hwfB := hwf blk hblk
      have hdistB := hdist' blk hblk
      rw [hfst] at hwfB hdistB
      exact (extractChunkWindowMap4K?_chunkWindowMap hdistB hwfB.1 (hex p hp)).1
    have hpipe := pipeline_windowMap_sound blksWithMaps hcw
    rw [hmap] at hpipe
    exact hpipe.1

/-- Direct kernel-checked execution (`decide +kernel`) of `extractChunkWindowMap4K?`
    (`CheckpointEncoder.encodeCheckpoints4K` → `extractWindowViaCheckpoints` →
    `traceBackCheckedWithCheckpoints` → `BackwardPhi.traceBackChecked`) on a concrete
    chunk mixing symbolic window references, literals, and an overlapping match (`len = 4 > dist = 2`). -/
theorem checkpoint_window_extract_kernel :
    let syms : List LZ77Symbol := [.reference 3 5, .literal 65, .reference 4 2]
    ((extractChunkWindowMap4K? 8 syms).map fun φ => List.ofFn φ.slot) =
      some [.ref ⟨3, by decide⟩, .ref ⟨4, by decide⟩, .ref ⟨5, by decide⟩, .byte 65,
            .ref ⟨5, by decide⟩, .byte 65, .ref ⟨5, by decide⟩, .byte 65] ∧
    (extractChunkWindowMap4K? 8 syms).map (fun φ => isAllBytesB φ) = some false ∧
    (extractChunkWindowMap4K? 8 (List.replicate 8 (.literal 90))).map
      (fun φ => isAllBytesB φ) = some true := by
  decide +kernel

end Upigz.EndToEnd

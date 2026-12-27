import Upigz.Composition
import Upigz.StreamIntegrity
import Upigz.BitDecoder

/-!
# Multi-Member Chunk Planning, Speculative Header Reconciliation, and Embedded Fake-Header Safety

Formalizes multi-member speculative header discovery and chunk-plan reconciliation mirroring
the W5 repaired finder design:

* **Speculative header probing & chunk planning** (`MemberChunkPlan`, `probeHeaderCandidate`,
  `findNextHeaderCandidateLoop`, `findNextHeaderCandidate`, `buildChunkStartsLoop`,
  `buildChunkStarts`, `buildMemberChunkPlan`): scans for candidate RFC 1952 member headers
  whose following bit offset decodes at least one valid RFC 1951 block.
* **Chunk-partitioned execution & reconciliation** (`runChunkedPartitions`,
  `reconcileChunkPlanLoop`, `reconcileChunkPlan`, `planAndDecodeMember`, `decodePlannedMember`,
  `decodePlannedStreamFold`, `decodePlannedStream`): partitions speculative decoding across
  planned chunk boundaries and reconciles false-positive embedded headers by advancing
  `nextSkip` past the rejected candidate (or draining the unbounded tail) while remaining
  bit-exact against `decodeDeflateStream`.
* **Soundness & RFC 1952 equivalence theorems**:
  - `probeHeaderCandidate_prefix_invariant`
  - `reconcileChunkPlan_eq_decodeDeflateStream`
  - `decodePlannedMember_eq_rfc1952`
  - `decodePlannedStream_eq_rfc1952`
  - `decodePlannedStreamFold_spec`
  - `fake_embedded_header_cannot_commit`
* **Concrete kernel-checked embedded fake-header vector** (`embeddedFakeHeaderMember`,
  `embeddedFakeHeaderMember_structure`, `embeddedFakeHeaderMember_valid`,
  `embeddedFakeHeaderMember_triggers_probe`, `embedded_fake_header_reconciled_vector`),
  checked by pure kernel reduction (`decide +kernel`).

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.MultiMemberPlan

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.StreamIntegrity
open Upigz.BitDecoder

/-! ## 1. Structures, speculative header discovery, and chunk planning -/

/-- Speculative chunk plan for decoding one gzip member body starting at `bodyByte`. -/
structure MemberChunkPlan where
  bodyByte : Nat
  starts : List Nat
  provisionalBodyEnd : Nat
  boundedByCandidate : Bool
  nextHeaderCandidate : Option Nat
deriving Repr, DecidableEq

/-- Probe whether byte offset `atByte` in `bs` begins a syntactically valid RFC 1952 header
    followed immediately by at least one valid RFC 1951 DEFLATE block. Returns the byte offset
    of that member's DEFLATE body if both checks succeed. -/
def probeHeaderCandidate (bs : List UInt8) (atByte : Nat) : Option Nat :=
  match parseGzipHeader (bs.drop atByte) with
  | none => none
  | some hdrEnd =>
      if (decodeDeflateBlockStep (bs.drop atByte) (hdrEnd * 8)).isSome then
        some (atByte + hdrEnd)
      else
        none

/-- Fuel-bounded scan over byte offsets `[cur, endByte)` for the first offset accepted by
    `probeHeaderCandidate`. -/
def findNextHeaderCandidateLoop (fuel : Nat) (bs : List UInt8) (cur endByte : Nat) :
    Option Nat :=
  match fuel with
  | 0 => none
  | fuel + 1 =>
      if cur < endByte then
        if (probeHeaderCandidate bs cur).isSome then
          some cur
        else
          findNextHeaderCandidateLoop fuel bs (cur + 1) endByte
      else
        none

/-- Scan byte offsets `[fromByte, endByte)` for the first speculative header candidate. -/
def findNextHeaderCandidate (bs : List UInt8) (fromByte endByte : Nat) : Option Nat :=
  findNextHeaderCandidateLoop (endByte - fromByte) bs fromByte endByte

private theorem findNextHeaderCandidateLoop_bounds (fuel : Nat) (bs : List UInt8) :
    ∀ {cur endByte k : Nat},
      findNextHeaderCandidateLoop fuel bs cur endByte = some k →
      cur ≤ k ∧ k < endByte ∧ (probeHeaderCandidate bs k).isSome = true := by
  induction fuel with
  | zero =>
      intro _ _ _ h
      cases h
  | succ fuel ih =>
      intro cur endByte k h
      unfold findNextHeaderCandidateLoop at h
      by_cases hlt : cur < endByte
      · rw [ite_eq_left hlt] at h
        by_cases hp : (probeHeaderCandidate bs cur).isSome = true
        · rw [ite_eq_left hp] at h
          simp only [Option.some.injEq] at h
          subst h
          exact ⟨Nat.le_refl _, hlt, hp⟩
        · rw [ite_eq_right hp] at h
          obtain ⟨h1, h2, h3⟩ := ih h
          exact ⟨by omega, h2, h3⟩
      · rw [ite_eq_right hlt] at h
        cases h

theorem findNextHeaderCandidate_bounds {bs : List UInt8} {fromByte endByte k : Nat}
    (h : findNextHeaderCandidate bs fromByte endByte = some k) :
    fromByte ≤ k ∧ k < endByte ∧ (probeHeaderCandidate bs k).isSome = true :=
  findNextHeaderCandidateLoop_bounds (endByte - fromByte) bs h

/-- Fuel-bounded construction of bit-offset chunk boundaries strictly below `stopBit`. -/
def buildChunkStartsLoop (fuel : Nat) (cur stopBit stepBit : Nat) : List Nat :=
  match fuel with
  | 0 => []
  | fuel + 1 =>
      if cur < stopBit then
        cur :: buildChunkStartsLoop fuel (cur + stepBit) stopBit stepBit
      else
        []

/-- Build chunk-start bit offsets stepping by `max chunkBytes 1` bytes inside
    `[startByte * 8, endByte * 8)`. -/
def buildChunkStarts (startByte endByte chunkBytes : Nat) : List Nat :=
  let stepBytes := max chunkBytes 1
  let startBit := startByte * 8
  let endBit := endByte * 8
  let stepBit := stepBytes * 8
  buildChunkStartsLoop (endByte - startByte) (startBit + stepBit) endBit stepBit

/-- Build a speculative `MemberChunkPlan` starting at `bodyByte`, skipping any previously
    rejected header candidates below `skipCandUpto`. -/
def buildMemberChunkPlan (bs : List UInt8) (bodyByte skipCandUpto chunkBytes : Nat) :
    MemberChunkPlan :=
  let bodyEnd := bs.length - 8
  let scanStart := max (bodyByte + 8) skipCandUpto
  let cand := findNextHeaderCandidate bs scanStart bodyEnd
  let provisionalBodyEnd :=
    match cand with
    | some k => min k bodyEnd
    | none => bodyEnd
  { bodyByte := bodyByte
    starts := buildChunkStarts bodyByte provisionalBodyEnd chunkBytes
    provisionalBodyEnd := provisionalBodyEnd
    boundedByCandidate := cand.isSome
    nextHeaderCandidate := cand }

/-! ## 2. Chunk-partitioned execution and plan reconciliation -/

/-- Exact chunk-partitioning fold matching `runChunked`, retaining per-chunk symbol lists. -/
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

/-- Flattening `runChunkedPartitions` reproduces `runChunked` identically. -/
theorem runChunkedPartitions_flatten (d : BlockDecoder) (p : Nat) :
    ∀ (cs : List Nat),
      (runChunkedPartitions d p cs).map (fun (e, f, chunks) => (e, f, chunks.flatten)) =
        runChunked d p cs
  | [] => rfl
  | s :: rest => by
      unfold runChunkedPartitions runChunked
      cases hdec : decodeUntilStop d p s with
      | none => rfl
      | some r =>
          obtain ⟨endPos, bf, syms⟩ := r
          cases bf with
          | true => simp
          | false =>
              have ih := runChunkedPartitions_flatten d endPos rest
              cases htail : runChunkedPartitions d endPos rest with
              | none =>
                  rw [htail] at ih
                  simp only [Option.map_none] at ih
                  simp only [htail, ← ih, Option.map_none]
              | some r2 =>
                  obtain ⟨eF, finF, chunksRest⟩ := r2
                  rw [htail] at ih
                  simp only [Option.map_some] at ih
                  simp only [htail, ← ih, Option.map_some, List.flatten_cons]

/-- Every chunk emitted by `runChunkedPartitions` for a `WellFormedBlockDecoder` is EOB-free,
    contains only non-empty references, and stays within DEFLATE's 32 KiB window. -/
theorem runChunkedPartitions_wellFormed (d : WellFormedBlockDecoder) :
    ∀ (cs : List Nat) (p endFinal : Nat) (fin : Bool) (chunks : List (List LZ77Symbol)),
      runChunkedPartitions d.toBlockDecoder p cs = some (endFinal, fin, chunks) →
      ∀ c ∈ chunks,
        (∀ x ∈ c, x ≠ .endOfBlock) ∧ nonEmptyRefs c ∧ distsWithinLZ77 window c
  | [], _, _, _, _, hrun, _, hc => by
      simp only [runChunkedPartitions, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨_, _, rfl⟩ := hrun
      cases hc
  | s :: rest, p, endFinal, fin, chunks, hrun, c, hc => by
      unfold runChunkedPartitions at hrun
      cases hdec : decodeUntilStop d.toBlockDecoder p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms⟩ := r
          cases bf with
          | true =>
              simp only [hdec, Option.some.injEq, Prod.mk.injEq] at hrun
              obtain ⟨_, _, hc_eq⟩ := hrun
              rw [← hc_eq, List.mem_singleton] at hc
              rw [hc]
              exact ⟨decodeUntilStop_eobFree d p s endPos true syms hdec,
                decodeUntilStop_nonEmpty d p s endPos true syms hdec,
                decodeUntilStop_distsValid d p s endPos true syms hdec⟩
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunkedPartitions d.toBlockDecoder endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, finF, chunksRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, hc_eq⟩ := hrun
                  rw [← hc_eq] at hc
                  rcases List.mem_cons.mp hc with hhead | hmem
                  · rw [hhead]
                    exact ⟨decodeUntilStop_eobFree d p s endPos false syms hdec,
                      decodeUntilStop_nonEmpty d p s endPos false syms hdec,
                      decodeUntilStop_distsValid d p s endPos false syms hdec⟩
                  · exact runChunkedPartitions_wellFormed d rest endPos eF finF chunksRest htail c hmem

/-! ### Exact bridge between `decodeUntilStop` and `decodeDeflateStream` -/

private theorem decodeDeflateStreamLoop_eq_of_sufficient_fuel (bs : List UInt8) :
    ∀ (k f1 f2 bitPos : Nat),
      bs.length * 8 - bitPos ≤ k →
      bs.length * 8 - bitPos ≤ f1 →
      bs.length * 8 - bitPos ≤ f2 →
      decodeDeflateStreamLoop bs f1 bitPos = decodeDeflateStreamLoop bs f2 bitPos
  | 0, f1, f2, bitPos, hk, _, _ => by
      have hge : bs.length * 8 ≤ bitPos := by omega
      have hstep_none : (rfc1951BlockDecoder bs).step bitPos = none := by
        cases hs : (rfc1951BlockDecoder bs).step bitPos with
        | none => rfl
        | some r =>
            obtain ⟨next, bf, bt, syms⟩ := r
            have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hs
            omega
      cases f1 <;> cases f2 <;> simp [decodeDeflateStreamLoop, hstep_none]
  | k + 1, f1, f2, bitPos, hk, hf1, hf2 => by
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none =>
          cases f1 <;> cases f2 <;> simp [decodeDeflateStreamLoop, hs]
      | some r =>
          obtain ⟨next, bf, bt, syms⟩ := r
          have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hs
          cases f1 with
          | zero => omega
          | succ f1' =>
              cases f2 with
              | zero => omega
              | succ f2' =>
                  unfold decodeDeflateStreamLoop
                  simp only [hs]
                  cases bf with
                  | true => rfl
                  | false =>
                      have hrec := decodeDeflateStreamLoop_eq_of_sufficient_fuel bs k f1' f2' next
                        (by omega) (by omega) (by omega)
                      simp only [hrec]

private theorem decodeDeflateStream_step_none {bs : List UInt8} {p : Nat}
    (hs : (rfc1951BlockDecoder bs).step p = none) :
    decodeDeflateStream bs p = none := by
  unfold decodeDeflateStream
  cases h : bs.length * 8 - p with
  | zero => rfl
  | succ f => simp [decodeDeflateStreamLoop, hs]

private theorem decodeDeflateStream_step_true {bs : List UInt8} {p next : Nat}
    {bt : BlockType} {syms : List LZ77Symbol}
    (hs : (rfc1951BlockDecoder bs).step p = some (next, true, bt, syms)) :
    decodeDeflateStream bs p = some (next, syms) := by
  have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hs
  unfold decodeDeflateStream
  have hf : ∃ f, bs.length * 8 - p = f + 1 := ⟨bs.length * 8 - p - 1, by omega⟩
  obtain ⟨f, hf⟩ := hf
  rw [hf]
  simp [decodeDeflateStreamLoop, hs]

private theorem decodeDeflateStream_step_false {bs : List UInt8} {p next : Nat}
    {bt : BlockType} {syms : List LZ77Symbol}
    (hs : (rfc1951BlockDecoder bs).step p = some (next, false, bt, syms)) :
    decodeDeflateStream bs p =
      (decodeDeflateStream bs next).map (fun (e, rest) => (e, syms ++ rest)) := by
  have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hs
  unfold decodeDeflateStream
  have hf : bs.length * 8 - p = (bs.length * 8 - p - 1) + 1 := by omega
  conv_lhs =>
    rw [hf]
    unfold decodeDeflateStreamLoop
  simp only [hs]
  have heq := decodeDeflateStreamLoop_eq_of_sufficient_fuel bs
    (bs.length * 8 - next) (bs.length * 8 - p - 1) (bs.length * 8 - next) next
    (Nat.le_refl _) (by omega) (Nat.le_refl _)
  rw [heq]
  cases decodeDeflateStreamLoop bs (bs.length * 8 - next) next <;> simp

private theorem decodeDeflateStreamLoop_wellFormed (bs : List UInt8) :
    ∀ {fuel bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some (endPos, syms) →
      (∀ x ∈ syms, x ≠ .endOfBlock) ∧ nonEmptyRefs syms ∧ distsWithinLZ77 window syms
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, endPos, syms, h => by
      unfold decodeDeflateStreamLoop at h
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some r =>
          obtain ⟨next, bf, bt, bsyms⟩ := r
          simp only [hs] at h
          have he := decodeDeflateBlockStep_eobFree hs
          have hn := decodeDeflateBlockStep_nonEmpty hs
          have hd := decodeDeflateBlockStep_distsValid hs
          cases bf with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, rfl⟩ := h
              exact ⟨he, hn, hd⟩
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, tail⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨_, rfl⟩ := h
                  obtain ⟨he2, hn2, hd2⟩ := decodeDeflateStreamLoop_wellFormed bs hrec
                  refine ⟨?_, ?_, ?_⟩
                  · intro x hx
                    rcases List.mem_append.mp hx with h1 | h2
                    · exact he x h1
                    · exact he2 x h2
                  · intro l d hm
                    rcases List.mem_append.mp hm with h1 | h2
                    · exact hn l d h1
                    · exact hn2 l d h2
                  · intro l d hm
                    rcases List.mem_append.mp hm with h1 | h2
                    · exact hd l d h1
                    · exact hd2 l d h2

private theorem decodeDeflateStream_wellFormed {bs : List UInt8} {bitPos endPos : Nat}
    {syms : List LZ77Symbol}
    (h : decodeDeflateStream bs bitPos = some (endPos, syms)) :
    (∀ x ∈ syms, x ≠ .endOfBlock) ∧ nonEmptyRefs syms ∧ distsWithinLZ77 window syms :=
  decodeDeflateStreamLoop_wellFormed bs h

private theorem decodeUntilStop_to_decodeDeflateStream (bs : List UInt8) (stop : Nat) :
    ∀ (p : Nat),
      match decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop with
      | none => decodeDeflateStream bs p = none
      | some (endPos, true, syms) => decodeDeflateStream bs p = some (endPos, syms)
      | some (endPos, false, syms) =>
          decodeDeflateStream bs p =
            (decodeDeflateStream bs endPos).map (fun (e, rest) => (e, syms ++ rest)) := by
  intro p
  cases h : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop with
  | none =>
      rw [decodeUntilStop] at h
      by_cases hge : p ≥ stop
      · rw [dite_eq_left hge] at h; cases h
      · rw [dite_eq_right hge] at h
        split at h
        · rename_i hs
          exact decodeDeflateStream_step_none hs
        · cases h
        · rename_i next bt bsyms hs
          cases hrec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder next stop with
          | none =>
              have ih := decodeUntilStop_to_decodeDeflateStream bs stop next
              rw [hrec] at ih
              dsimp only at ih
              rw [decodeDeflateStream_step_false hs, ih]
              rfl
          | some r =>
              simp [hrec] at h
  | some r =>
      obtain ⟨endPos, fin, syms⟩ := r
      rw [decodeUntilStop] at h
      by_cases hge : p ≥ stop
      · rw [dite_eq_left hge] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl, rfl⟩ := h
        dsimp only
        cases decodeDeflateStream bs p <;> simp
      · rw [dite_eq_right hge] at h
        split at h
        · cases h
        · rename_i next bt bsyms hs
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl, rfl⟩ := h
          exact decodeDeflateStream_step_true hs
        · rename_i next bt bsyms hs
          cases hrec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder next stop with
          | none => simp [hrec] at h
          | some q =>
              obtain ⟨ep, f, rest⟩ := q
              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl, rfl⟩ := h
              have ih := decodeUntilStop_to_decodeDeflateStream bs stop next
              rw [hrec] at ih
              cases f with
              | true =>
                  dsimp only at ih ⊢
                  rw [decodeDeflateStream_step_false hs, ih]
                  rfl
              | false =>
                  dsimp only at ih ⊢
                  rw [decodeDeflateStream_step_false hs, ih]
                  cases decodeDeflateStream bs ep <;> simp [List.append_assoc]
termination_by p => stop - p
decreasing_by
  all_goals
    have := (rfc1951BlockDecoder bs).progress _ _ _ _ _ ‹_›
    omega

private theorem runChunkedPartitions_to_decodeDeflateStream (bs : List UInt8) :
    ∀ (cs : List Nat) (p : Nat),
      match runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder p cs with
      | none => decodeDeflateStream bs p = none
      | some (endPos, true, chunks) =>
          decodeDeflateStream bs p = some (endPos, chunks.flatten)
      | some (endPos, false, chunks) =>
          decodeDeflateStream bs p =
            (decodeDeflateStream bs endPos).map (fun (e, rest) => (e, chunks.flatten ++ rest))
  | [], p => by
      simp only [runChunkedPartitions, List.flatten_nil, List.nil_append]
      cases decodeDeflateStream bs p <;> simp
  | s :: rest, p => by
      unfold runChunkedPartitions
      have h1 := decodeUntilStop_to_decodeDeflateStream bs s p
      cases hdec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p s with
      | none =>
          rw [hdec] at h1
          exact h1
      | some r =>
          obtain ⟨endPos, bf, syms⟩ := r
          rw [hdec] at h1
          dsimp only at h1
          cases bf with
          | true =>
              simpa using h1
          | false =>
              have ih := runChunkedPartitions_to_decodeDeflateStream bs rest endPos
              cases htail : runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder endPos rest with
              | none =>
                  rw [htail] at ih
                  simp only [htail, h1, ih, Option.map_none]
              | some r2 =>
                  obtain ⟨eF, finF, chunksRest⟩ := r2
                  rw [htail] at ih
                  cases finF with
                  | true =>
                      simp only [htail, h1, ih, Option.map_some, List.flatten_cons]
                  | false =>
                      simp only [htail, h1, ih, List.flatten_cons]
                      cases decodeDeflateStream bs eF <;> simp [List.append_assoc]

/-! ### Plan reconciliation loop -/

/-- Fuel-bounded reconciliation loop executing `runChunkedPartitions` against `plan` from the
    exact bit cursor `curBit`. When a speculative header candidate stops decoding before
    `bfinal = true`, the candidate is skipped (`nextSkip` advances strictly past it) and
    reconciliation continues bit-exact from `endBit`. When the plan is unbounded, the remaining
    tail is drained directly with `decodeDeflateStream`. -/
def reconcileChunkPlanLoop (fuel : Nat) (bs : List UInt8) (curBit chunkBytes : Nat)
    (plan : MemberChunkPlan) : Option (Nat × List (List LZ77Symbol)) :=
  match fuel with
  | 0 => none
  | fuel + 1 =>
      match runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder curBit plan.starts with
      | none => none
      | some (endBit, true, chunks) => some (endBit, chunks)
      | some (endBit, false, chunks) =>
          if plan.boundedByCandidate then
            let resumeByte := endBit / 8
            let nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
            let nextPlan := buildMemberChunkPlan bs resumeByte nextSkip chunkBytes
            match reconcileChunkPlanLoop fuel bs endBit chunkBytes nextPlan with
            | none => none
            | some (finalBit, tailChunks) => some (finalBit, chunks ++ tailChunks)
          else
            match decodeDeflateStream bs endBit with
            | none => none
            | some (finalBit, tailSyms) => some (finalBit, chunks ++ [tailSyms])

/-- Sufficient-fuel invariant guaranteeing `reconcileChunkPlanLoop` never exhausts fuel. -/
private def planFuelOk (bsLen fuel : Nat) (plan : MemberChunkPlan) : Prop :=
  match plan.boundedByCandidate, plan.nextHeaderCandidate with
  | false, _ => 1 ≤ fuel
  | true, some k =>
      if k < bsLen then bsLen - k + 1 ≤ fuel else 2 ≤ fuel
  | true, none => bsLen + 2 ≤ fuel

private theorem planFuelOk_step {bs : List UInt8} {fuel endBit chunkBytes : Nat}
    {plan : MemberChunkPlan}
    (hb : plan.boundedByCandidate = true)
    (hfuel : planFuelOk bs.length (fuel + 1) plan) :
    let resumeByte := endBit / 8
    let nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
    planFuelOk bs.length fuel (buildMemberChunkPlan bs resumeByte nextSkip chunkBytes) := by
  intro resumeByte nextSkip
  unfold planFuelOk at hfuel ⊢
  rw [hb] at hfuel
  unfold buildMemberChunkPlan
  dsimp only
  cases hnext : findNextHeaderCandidate bs (max (resumeByte + 8) nextSkip) (bs.length - 8) with
  | none =>
      simp only [Option.isSome_none]
      cases hcand : plan.nextHeaderCandidate with
      | none => rw [hcand] at hfuel; omega
      | some k =>
          rw [hcand] at hfuel
          by_cases hk : k < bs.length <;> simp only [hk, ↓reduceIte] at hfuel <;> omega
  | some k' =>
      obtain ⟨hge, hlt, _⟩ := findNextHeaderCandidate_bounds hnext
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

private theorem reconcileChunkPlanLoop_spec (bs : List UInt8) (chunkBytes : Nat) :
    ∀ (fuel curBit : Nat) (plan : MemberChunkPlan),
      planFuelOk bs.length fuel plan →
      match reconcileChunkPlanLoop fuel bs curBit chunkBytes plan with
      | none => decodeDeflateStream bs curBit = none
      | some (endBit, chunks) =>
          decodeDeflateStream bs curBit = some (endBit, chunks.flatten) ∧
          ∀ c ∈ chunks,
            (∀ x ∈ c, x ≠ .endOfBlock) ∧ nonEmptyRefs c ∧ distsWithinLZ77 window c
  | 0, _, plan, hfuel => by
      unfold planFuelOk at hfuel
      cases hbc : plan.boundedByCandidate <;> cases hnc : plan.nextHeaderCandidate <;>
        simp [hbc, hnc] at hfuel
  | fuel + 1, curBit, plan, hfuel => by
      unfold reconcileChunkPlanLoop
      have hrun := runChunkedPartitions_to_decodeDeflateStream bs plan.starts curBit
      cases hr : runChunkedPartitions (rfc1951BlockDecoder bs).toBlockDecoder curBit plan.starts with
      | none =>
          rw [hr] at hrun
          exact hrun
      | some r =>
          obtain ⟨endBit, bf, chunks⟩ := r
          rw [hr] at hrun
          have hwf1 := runChunkedPartitions_wellFormed (rfc1951BlockDecoder bs)
            plan.starts curBit endBit bf chunks hr
          cases bf with
          | true =>
              exact ⟨hrun, hwf1⟩
          | false =>
              dsimp only at hrun ⊢
              by_cases hbc : plan.boundedByCandidate = true
              · rw [ite_eq_left hbc]
                set resumeByte := endBit / 8
                set nextSkip := max (plan.nextHeaderCandidate.getD resumeByte + 1) (resumeByte + 1)
                set nextPlan := buildMemberChunkPlan bs resumeByte nextSkip chunkBytes
                have hnextFuel : planFuelOk bs.length fuel nextPlan :=
                  planFuelOk_step hbc hfuel
                have ih := reconcileChunkPlanLoop_spec bs chunkBytes fuel endBit nextPlan hnextFuel
                cases hrec : reconcileChunkPlanLoop fuel bs endBit chunkBytes nextPlan with
                | none =>
                    rw [hrec] at ih
                    rw [hrun, ih]
                    rfl
                | some q =>
                    obtain ⟨finalBit, tailChunks⟩ := q
                    rw [hrec] at ih
                    obtain ⟨hdecTail, hwf2⟩ := ih
                    refine ⟨?_, ?_⟩
                    · rw [hrun, hdecTail]
                      simp [List.flatten_append]
                    · intro c hc
                      rcases List.mem_append.mp hc with h1 | h2
                      · exact hwf1 c h1
                      · exact hwf2 c h2
              · rw [ite_eq_right hbc]
                cases htail : decodeDeflateStream bs endBit with
                | none =>
                    rw [hrun, htail]
                    rfl
                | some q =>
                    obtain ⟨finalBit, tailSyms⟩ := q
                    have hwfTail := decodeDeflateStream_wellFormed htail
                    refine ⟨?_, ?_⟩
                    · rw [hrun, htail]
                      simp [List.flatten_append]
                    · intro c hc
                      rcases List.mem_append.mp hc with h1 | h2
                      · exact hwf1 c h1
                      · simp only [List.mem_singleton] at h2
                        subst h2
                        exact hwfTail

/-- Reconcile a speculative `MemberChunkPlan` starting at `bodyByte * 8`. -/
def reconcileChunkPlan (bs : List UInt8) (bodyByte chunkBytes : Nat)
    (plan : MemberChunkPlan) : Option (Nat × List (List LZ77Symbol)) :=
  reconcileChunkPlanLoop (bs.length + 3) bs (bodyByte * 8) chunkBytes plan

/-- Build a `MemberChunkPlan` anchored at `hdrEnd` and immediately reconcile it, guaranteeing
    `plan.bodyByte = hdrEnd` by construction. -/
def planAndDecodeMember (bs : List UInt8) (hdrEnd chunkBytes : Nat) :
    MemberChunkPlan × Option (Nat × List (List LZ77Symbol)) :=
  let plan := buildMemberChunkPlan bs hdrEnd 0 chunkBytes
  (plan, reconcileChunkPlan bs hdrEnd chunkBytes plan)

/-- Decode one RFC 1952 gzip member from the front of `bs` using speculative chunk planning and
    reconciliation. -/
def decodePlannedMember (bs : List UInt8) (chunkBytes : Nat) :
    Option (List UInt8 × List UInt8) :=
  match parseGzipHeader bs with
  | none => none
  | some hdrEnd =>
      let plan := buildMemberChunkPlan bs hdrEnd 0 chunkBytes
      match reconcileChunkPlan bs hdrEnd chunkBytes plan with
      | none => none
      | some (endBit, chunks) =>
          let trailerPos := (endBit + 7) / 8
          if trailerPos + 8 ≤ bs.length then
            match parseTrailer ((bs.drop trailerPos).take 8), resolveLZ77 chunks.flatten [] with
            | some trailer, some payload =>
                if verifyTrailer payload trailer then
                  some (payload, bs.drop (trailerPos + 8))
                else none
            | _, _ => none
          else none

/-! ## 3. Core soundness and RFC 1952 equivalence theorems -/

/-- Prefix invariance of speculative gzip header probing: once a candidate header and its first
    DEFLATE block succeed at offset `k`, appending arbitrary trailing bytes preserves the probe. -/
theorem probeHeaderCandidate_prefix_invariant (bs rest : List UInt8) (k b : Nat)
    (h : probeHeaderCandidate bs k = some b) :
    probeHeaderCandidate (bs ++ rest) k = some b := by
  unfold probeHeaderCandidate at h ⊢
  cases hh : parseGzipHeader (bs.drop k) with
  | none => simp [hh] at h
  | some hdrEnd =>
      simp only [hh] at h
      have ⟨hh10, hhle⟩ := parseGzipHeader_bounds hh
      have hk_le : k ≤ bs.length := by
        simp only [List.length_drop] at hhle
        omega
      have hdrop : (bs ++ rest).drop k = bs.drop k ++ rest :=
        List.drop_append_of_le_length hk_le
      rw [hdrop, parseGzipHeader_prefix_invariant hh]
      by_cases hblk : (decodeDeflateBlockStep (bs.drop k) (hdrEnd * 8)).isSome = true
      · rw [ite_eq_left hblk] at h
        obtain ⟨r, hr⟩ := Option.isSome_iff_exists.mp hblk
        have hblk' : (decodeDeflateBlockStep (bs.drop k ++ rest) (hdrEnd * 8)).isSome = true := by
          rw [decodeDeflateBlockStep_prefix_invariant hr]
          rfl
        simp only [hblk', ↓reduceIte]
        exact h
      · rw [ite_eq_right hblk] at h
        cases h

private theorem planFuelOk_initial (bsLen : Nat) (plan : MemberChunkPlan) :
    planFuelOk bsLen (bsLen + 3) plan := by
  unfold planFuelOk
  cases plan.boundedByCandidate <;> cases hnc : plan.nextHeaderCandidate
  · omega
  · omega
  · omega
  · rename_i k
    by_cases hk : k < bsLen <;> simp only [hk, ↓reduceIte] <;> omega

/-- Exact equivalence between `reconcileChunkPlan` and direct sequential `decodeDeflateStream`,
    including well-formedness of every reconciled chunk (`eobFree`, `nonEmptyRefs`, and
    `distsWithinLZ77 window`). -/
theorem reconcileChunkPlan_eq_decodeDeflateStream (bs : List UInt8)
    (bodyByte chunkBytes : Nat) (plan : MemberChunkPlan)
    (_hbb : plan.bodyByte = bodyByte) :
    (∀ endBit chunks,
      reconcileChunkPlan bs bodyByte chunkBytes plan = some (endBit, chunks) →
        decodeDeflateStream bs (bodyByte * 8) = some (endBit, chunks.flatten) ∧
        ∀ c ∈ chunks,
          (∀ x ∈ c, x ≠ .endOfBlock) ∧ nonEmptyRefs c ∧ distsWithinLZ77 window c) ∧
    (∀ endBit syms,
      decodeDeflateStream bs (bodyByte * 8) = some (endBit, syms) →
        ∃ chunks,
          reconcileChunkPlan bs bodyByte chunkBytes plan = some (endBit, chunks) ∧
          chunks.flatten = syms ∧
          ∀ c ∈ chunks,
            (∀ x ∈ c, x ≠ .endOfBlock) ∧ nonEmptyRefs c ∧ distsWithinLZ77 window c) ∧
    (reconcileChunkPlan bs bodyByte chunkBytes plan = none ↔
      decodeDeflateStream bs (bodyByte * 8) = none) := by
  have hspec := reconcileChunkPlanLoop_spec bs chunkBytes (bs.length + 3) (bodyByte * 8) plan
    (planFuelOk_initial bs.length plan)
  change (match reconcileChunkPlan bs bodyByte chunkBytes plan with
    | none => decodeDeflateStream bs (bodyByte * 8) = none
    | some (endBit, chunks) =>
        decodeDeflateStream bs (bodyByte * 8) = some (endBit, chunks.flatten) ∧
        ∀ c ∈ chunks,
          (∀ x ∈ c, x ≠ .endOfBlock) ∧ nonEmptyRefs c ∧ distsWithinLZ77 window c) at hspec
  cases hr : reconcileChunkPlan bs bodyByte chunkBytes plan with
  | none =>
      rw [hr] at hspec
      dsimp only at hspec
      refine ⟨?_, ?_, ?_⟩
      · intro _ _ h; cases h
      · intro _ _ h; rw [hspec] at h; cases h
      · exact ⟨fun _ => hspec, fun _ => rfl⟩
  | some r =>
      obtain ⟨e, cs⟩ := r
      rw [hr] at hspec
      dsimp only at hspec
      obtain ⟨hdec, hwf⟩ := hspec
      refine ⟨?_, ?_, ?_⟩
      · intro endBit chunks h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        exact ⟨hdec, hwf⟩
      · intro endBit syms h
        rw [hdec] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        exact ⟨cs, rfl, rfl, hwf⟩
      · constructor
        · intro h; cases h
        · intro h; rw [hdec] at h; cases h

/-- Planned single-member decoding equals RFC 1952 `decodeGzipMemberOne` unconditionally for
    every byte stream and chunk size. -/
theorem decodePlannedMember_eq_rfc1952 (bs : List UInt8) (chunkBytes : Nat) :
    decodePlannedMember bs chunkBytes = decodeGzipMemberOne bs := by
  unfold decodePlannedMember decodeGzipMemberOne
  cases hh : parseGzipHeader bs with
  | none => rfl
  | some hdrEnd =>
      simp only
      set plan := buildMemberChunkPlan bs hdrEnd 0 chunkBytes
      have hrec := reconcileChunkPlan_eq_decodeDeflateStream bs hdrEnd chunkBytes plan rfl
      cases hr : reconcileChunkPlan bs hdrEnd chunkBytes plan with
      | none =>
          have hd : decodeDeflateStream bs (hdrEnd * 8) = none := hrec.2.2.mp hr
          simp [hd]
      | some p =>
          obtain ⟨endBit, chunks⟩ := p
          have hd : decodeDeflateStream bs (hdrEnd * 8) = some (endBit, chunks.flatten) :=
            (hrec.1 endBit chunks hr).1
          simp only [hd]
          rfl

theorem decodePlannedMember_progress (bs payload rem : List UInt8) (chunkBytes : Nat)
    (h : decodePlannedMember bs chunkBytes = some (payload, rem)) :
    rem.length < bs.length := by
  rw [decodePlannedMember_eq_rfc1952] at h
  exact rfc1952MemberDecoder.progress bs payload rem h

/-- Multi-member planned decoding folding `crcCombine`, `ISIZE`, and ordered concatenation
    across all members until exact EOF. -/
def decodePlannedStreamFold (bs : List UInt8) (chunkBytes : Nat) :
    Option (List UInt8 × BitVec 32 × Nat) :=
  match bs with
  | [] => some ([], 0#32, 0)
  | b :: rest =>
      match _h : decodePlannedMember (b :: rest) chunkBytes with
      | none => none
      | some (payload, rem) =>
          (decodePlannedStreamFold rem chunkBytes).map fun (tail, tailCrc, tailSz) =>
            (payload ++ tail,
             crcCombine (crc32 payload) tailCrc tail.length,
             (isize payload + tailSz) % isizeMod)
termination_by bs.length
decreasing_by exact decodePlannedMember_progress (b :: rest) payload rem chunkBytes _h

/-- Multi-member planned decoding returning the ordered concatenation of all member payloads. -/
def decodePlannedStream (bs : List UInt8) (chunkBytes : Nat) : Option (List UInt8) :=
  (decodePlannedStreamFold bs chunkBytes).map (·.1)

/-- The folded `CRC32` and `ISIZE` returned by `decodePlannedStreamFold` match the exact
    `crc32` and `isize` of the concatenated output payload. -/
theorem decodePlannedStreamFold_spec (bs : List UInt8) (chunkBytes : Nat) :
    ∀ payload crc sz,
      decodePlannedStreamFold bs chunkBytes = some (payload, crc, sz) →
      crc = crc32 payload ∧ sz = isize payload := by
  cases bs with
  | nil =>
      intro payload crc sz h
      rw [decodePlannedStreamFold] at h
      simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl, rfl⟩ := h
      exact ⟨crc32_nil.symm, rfl⟩
  | cons b rest =>
      intro payload crc sz h
      rw [decodePlannedStreamFold] at h
      split at h
      · cases h
      · rename_i p rem hmem
        cases htail : decodePlannedStreamFold rem chunkBytes with
        | none => simp [htail] at h
        | some t =>
            obtain ⟨tail, tailCrc, tailSz⟩ := t
            simp only [htail, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
            obtain ⟨rfl, rfl, rfl⟩ := h
            have ⟨hcrc, hsz⟩ := decodePlannedStreamFold_spec rem chunkBytes tail tailCrc tailSz htail
            rw [hcrc, hsz]
            exact ⟨crc32_combine_eq_append p tail, (isize_append p tail).symm⟩
termination_by bs.length
decreasing_by exact decodePlannedMember_progress _ _ _ _ ‹_›

/-- Planned multi-member decoding equals RFC 1952 `decodeAllMembers` unconditionally for every
    byte stream and chunk size. -/
theorem decodePlannedStream_eq_rfc1952 (bs : List UInt8) (chunkBytes : Nat) :
    decodePlannedStream bs chunkBytes =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs := by
  unfold decodePlannedStream
  cases bs with
  | nil =>
      rw [decodePlannedStreamFold, decodeAllMembers_nil]
      rfl
  | cons b rest =>
      rw [decodePlannedStreamFold, decodeAllMembers]
      have hmem := decodePlannedMember_eq_rfc1952 (b :: rest) chunkBytes
      split
      · rename_i hm
        have hm' : rfc1952MemberDecoder.decodeOne (b :: rest) = none := hmem.symm.trans hm
        split
        · rfl
        · rename_i p' r' h'
          rw [hm'] at h'; cases h'
      · rename_i payload rem hm
        have hm' : rfc1952MemberDecoder.decodeOne (b :: rest) = some (payload, rem) :=
          hmem.symm.trans hm
        have ih : (decodePlannedStreamFold rem chunkBytes).map (·.1) =
            decodeAllMembers rfc1952MemberDecoder.toMemberDecoder rem :=
          decodePlannedStream_eq_rfc1952 rem chunkBytes
        split
        · rename_i h'
          rw [hm'] at h'; cases h'
        · rename_i p' r' h'
          rw [hm'] at h'
          simp only [Option.some.injEq, Prod.mk.injEq] at h'
          obtain ⟨rfl, rfl⟩ := h'
          rw [← ih]
          cases decodePlannedStreamFold rem chunkBytes <;> rfl
termination_by bs.length
decreasing_by exact decodePlannedMember_progress _ _ _ _ ‹_›

/-- **Fake embedded header safety:** for any valid self-delimiting gzip member `m`, any trailing
    bytes `rest`, and any `chunkBytes`, even when an interior byte offset `0 < k < m.length`
    passes `probeHeaderCandidate` (a genuine RFC 1952 header + valid first DEFLATE block inside
    `m`), planned decoding cannot commit early at `k` and produces the exact member boundary
    and stream concatenation. -/
theorem fake_embedded_header_cannot_commit
    (m rest p : List UInt8) (chunkBytes : Nat)
    (hvalid : decodeGzipMemberOne m = some (p, []))
    (_hfake : ∃ k, 0 < k ∧ k < m.length ∧ (probeHeaderCandidate (m ++ rest) k).isSome) :
    decodePlannedMember (m ++ rest) chunkBytes = some (p, rest) ∧
    decodePlannedStream (m ++ rest) chunkBytes =
      (decodeAllMembers rfc1952MemberDecoder.toMemberDecoder rest).map (p ++ ·) := by
  have hsd : decodeGzipMemberOne (m ++ rest) = some (p, rest) :=
    rfc1952MemberDecoder.selfDelimiting m p rest hvalid
  refine ⟨?_, ?_⟩
  · rw [decodePlannedMember_eq_rfc1952]
    exact hsd
  · rw [decodePlannedStream_eq_rfc1952]
    exact decodeAllMembers_cons rfc1952MemberDecoder.toMemberDecoder m rest p hsd

/-! ## 4. Concrete kernel-checked embedded fake-header vector -/

/-- Valid 48-byte RFC 1952 gzip member whose stored-block payload is literally `vectorMember1`
    (25 bytes beginning at byte offset `15` with a valid gzip header and valid first DEFLATE
    block). Trailer: `CRC32 = 0x2DCC4072`, `ISIZE = 25`. -/
def embeddedFakeHeaderMember : List UInt8 :=
  [31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
   1, 25, 0, 230, 255,
   31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
   1, 2, 0, 253, 255, 72, 105,
   14, 14, 23, 77, 2, 0, 0, 0,
   114, 64, 204, 45, 25, 0, 0, 0]

/-- `embeddedFakeHeaderMember` consists of a 10-byte RFC 1952 header (`FLG = 0`), a single
    final stored block carrying `vectorMember1`, and the exact 8-byte trailer. -/
theorem embeddedFakeHeaderMember_structure :
    embeddedFakeHeaderMember =
      [31, 139, 8, 0, 0, 0, 0, 0, 0, 255] ++
      encodeStoredBlock true vectorMember1 ++
      encodeTrailer (crc32 vectorMember1) (isize vectorMember1) := by
  decide +kernel

/-- `embeddedFakeHeaderMember` is a valid standalone RFC 1952 member whose payload is
    `vectorMember1`. -/
theorem embeddedFakeHeaderMember_valid :
    decodeGzipMemberOne embeddedFakeHeaderMember = some (vectorMember1, []) := by
  decide +kernel

/-- The embedded `vectorMember1` starting at byte offset `15` genuinely triggers
    `probeHeaderCandidate` (both header and first DEFLATE block parse validly). -/
theorem embeddedFakeHeaderMember_triggers_probe :
    (probeHeaderCandidate embeddedFakeHeaderMember 15).isSome = true := by
  decide +kernel

/-- Planned multi-member decoding with chunk size `16` skips byte `15` under
    `scanStart = max (bodyByte + 8) skipCandUpto = 18 > 15` (even though
    `probeHeaderCandidate` triggers at byte `15`), then decodes both real members
    identically to `decodeAllMembers`. -/
theorem embedded_fake_header_reconciled_vector :
    decodePlannedStream (embeddedFakeHeaderMember ++ vectorMember1) 16 =
      some (vectorMember1 ++ vectorPayload1) ∧
    decodePlannedStream (embeddedFakeHeaderMember ++ vectorMember1) 16 =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
        (embeddedFakeHeaderMember ++ vectorMember1) := by
  refine ⟨by decide +kernel,
    decodePlannedStream_eq_rfc1952 (embeddedFakeHeaderMember ++ vectorMember1) 16⟩

end Upigz.MultiMemberPlan

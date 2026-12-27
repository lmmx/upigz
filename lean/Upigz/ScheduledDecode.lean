import Upigz.EndToEnd
import Upigz.ParallelSchedule
import Upigz.IndependentSpec

/-!
# Concrete Scheduled Decoding Pipeline (`Upigz.ScheduledDecode`)

Connects the bounded-queue out-of-order pipeline state machine (`Upigz.ParallelSchedule`)
directly to the concrete RFC 1951/1952 decoder (`Upigz.EndToEnd.planAndDecodeTypedMember`,
bounded-ring replay, 4 KiB checkpointed marker-extinction `directSuffixDecode`, and
`Split-Direct 2T`), eliminating the abstract `PipeConfig.chunks` oracle assumption.

Key theorems:
1. **Concrete per-chunk segmentizers across all 6 dispatch paths** (`replayTypedBlocksToSegments`,
   `replayTypedBlocksToSegments_flatten`, `replayBlocksSplit2TToSegments_len3`).
2. **Concrete `PipeConfig` and real trailer verification against `st.foldedCrc` /
   `st.foldedIsize`** (`memberPipeConfig`, `finalizeScheduledMember`).
3. **Schedule independence, deadlock freedom, queue bounds (`inFlightCount ≤ cap`), and fair
   termination** (`scheduledMember_terminal_eq_rfc1952`,
   `scheduledMember_terminal_iff_independentSpec`, `scheduledMember_terminates_fair`,
   `scheduledMember_split2T_matches_pipelined_and_barrier`).
4. **Computable out-of-order bounded-queue executor** (`schedStep`, `runPipeToTerminal`,
   `decodeMemberScheduled`, `decodeStreamScheduled`) with zero `Classical.choice`.
5. **Exact consumption, W5 dispatch (`cap = threads + 2`), multi-member composition & CRC
   publication** (`decodeMemberScheduled_exact_consumption`,
   `decodeStreamScheduled_eq_rfc1952`, `decodeStreamScheduled_iff_independentSpec`,
   `selectW5Dispatch_scheduled_eq_rfc1952`,
   `scheduled_multimember_composition_and_publication`, `gap_closure_unified_theorem`).
6. **Kernel-checked concrete witnesses** (`inWindowFakeHeaderMember`,
   `inWindowFakeHeaderMember_hits_scanner`, `scheduled_vectors_kernel`).

## Honesty note
Liveness (`pipe_terminates_fair`) still requires an explicit fair-scheduling assumption
(no adversarial OS starvation). This module models sequentially consistent small-step
interleavings over concrete decoded chunks, NOT Rust weak-memory atomics, `Mutex`/`Condvar`,
or `std::thread::scope`.

Zero `sorry`, zero `admit`, zero `native_decide`, zero `bv_decide`, zero custom axioms.
-/

namespace Upigz.ScheduledDecode

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.RingLinear
open Upigz.StreamIntegrity
open Upigz.Wave5Composition
open Upigz.BitDecoder
open Upigz.RingReplay
open Upigz.ParallelSchedule
open Upigz.EndToEnd
open Upigz.IndependentSpec

/-! ## 1. Concrete per-chunk segmentizers across all 6 dispatch paths -/

private theorem directSuffix_step_equiv'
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

/-- Rolling bounded-ring replay returning individual per-block byte segments. -/
def replayBlocksToSegments (rewindAt : Nat) (ring : List UInt8) (crc : BitVec 32) (sz : Nat) :
    List (BlockType × List LZ77Symbol) → Option (List (List UInt8))
  | [] => some []
  | (bt, c) :: rest =>
      match replayChunkOnBoundedRing rewindAt ring crc sz bt c with
      | none => none
      | some (ring', seg, crc', sz') =>
          (replayBlocksToSegments rewindAt ring' crc' sz' rest).map (seg :: ·)

private theorem replayBlocksToSegments_sync (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (blocks : List (BlockType × List LZ77Symbol))
      (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat),
      RingSync window ring hist →
      crc = crc32 hist →
      sz = isize hist →
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      (replayBlocksToSegments rewindAt ring crc sz blocks).map List.flatten =
        (resolveLZ77 (blocks.map Prod.snd).flatten hist).map (·.drop hist.length)
  | [], _, hist, _, _, _, _, _, _, _ => by
      simp [replayBlocksToSegments]
  | (bt, c) :: rest, ring, hist, crc, sz, hsync, hcrc, hsz, heob, hdist => by
      have heobC := heob (bt, c) List.mem_cons_self
      have hdistC := hdist (bt, c) List.mem_cons_self
      have hstep := replayChunkOnBoundedRing_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz bt c hsync hdistC hcrc hsz
      simp only [replayBlocksToSegments, List.map_cons, List.flatten_cons]
      rw [resolveLZ77_append_eobFree c (rest.map Prod.snd).flatten hist heobC]
      cases hc : resolveLZ77 c hist with
      | none => simp only [hc] at hstep; simp [hstep]
      | some mid =>
          simp only [hc] at hstep
          obtain ⟨ring', seg, hchunk, hmid, hsync'⟩ := hstep
          rw [hchunk]; dsimp only
          have hih := replayBlocksToSegments_sync rewindAt hrew rest ring' mid
            (crc32 mid) (isize mid) hsync' rfl rfl
            (fun p hp => heob p (List.mem_cons_of_mem _ hp))
            (fun p hp => hdist p (List.mem_cons_of_mem _ hp))
          rw [Option.map_map]
          have hcomp : (List.flatten ∘ List.cons seg) = (fun xs => seg ++ xs) ∘ List.flatten := by
            funext xs; simp
          rw [hcomp, ← Option.map_map, hih]
          simp only [Option.bind_some]
          cases htail : resolveLZ77 (rest.map Prod.snd).flatten mid with
          | none => simp
          | some out =>
              simp only [Option.map_some, Option.some.injEq]
              have ⟨_, hpref⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten mid out htail
              rw [hmid] at hpref ⊢
              have hsplit : (hist ++ seg) ++ out.drop (hist ++ seg).length = out := by
                conv_lhs => arg 1; rw [← hpref]
                exact List.take_append_drop _ out
              conv_rhs => rw [← hsplit]
              rw [List.append_assoc, List.drop_left]

/-- Rolling bounded-ring `6A Direct-After-Death` segmentizer using
    `extractChunkWindowMap4K?` and `directSuffixDecode` when marker extinction holds. -/
def replayBlocks6AToSegments (rewindAt : Nat) (ring : List UInt8) (crc : BitVec 32) (sz : Nat) :
    List (BlockType × List LZ77Symbol) → Option (List (List UInt8))
  | [] => some []
  | (bt, c) :: rest =>
      match replayChunkOnBoundedRing rewindAt ring crc sz bt c with
      | none => none
      | some (ring', seg, crc', sz') =>
          let tailSyms := (rest.map Prod.snd).flatten
          if window ≤ ring'.length && distsWithinB window tailSyms then
            match extractChunkWindowMap4K? window c with
            | some φ =>
                if isAllBytesB φ then
                  (directSuffixDecode tailSyms (tailN window ring')).map fun tailOut =>
                    [seg, tailOut]
                else
                  (replayBlocks6AToSegments rewindAt ring' crc' sz' rest).map (seg :: ·)
            | none =>
                (replayBlocks6AToSegments rewindAt ring' crc' sz' rest).map (seg :: ·)
          else
            (replayBlocks6AToSegments rewindAt ring' crc' sz' rest).map (seg :: ·)

private theorem replayBlocks6AToSegments_sync (rewindAt : Nat) (hrew : window ≤ rewindAt) :
    ∀ (blocks : List (BlockType × List LZ77Symbol))
      (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat),
      RingSync window ring hist →
      crc = crc32 hist →
      sz = isize hist →
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      (replayBlocks6AToSegments rewindAt ring crc sz blocks).map List.flatten =
        (resolveLZ77 (blocks.map Prod.snd).flatten hist).map (·.drop hist.length)
  | [], _, hist, _, _, _, _, _, _, _ => by
      simp [replayBlocks6AToSegments]
  | (bt, c) :: rest, ring, hist, crc, sz, hsync, hcrc, hsz, heob, hdist => by
      have heobC := heob (bt, c) List.mem_cons_self
      have hdistC := hdist (bt, c) List.mem_cons_self
      have hstep := replayChunkOnBoundedRing_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz bt c hsync hdistC hcrc hsz
      simp only [replayBlocks6AToSegments, List.map_cons, List.flatten_cons]
      rw [resolveLZ77_append_eobFree c (rest.map Prod.snd).flatten hist heobC]
      cases hc : resolveLZ77 c hist with
      | none => simp only [hc] at hstep; simp [hstep]
      | some mid =>
          simp only [hc] at hstep
          obtain ⟨ring', seg, hchunk, hmid, hsync'⟩ := hstep
          rw [hchunk]; dsimp only
          have hih := replayBlocks6AToSegments_sync rewindAt hrew rest ring' mid
            (crc32 mid) (isize mid) hsync' rfl rfl
            (fun p hp => heob p (List.mem_cons_of_mem _ hp))
            (fun p hp => hdist p (List.mem_cons_of_mem _ hp))
          have hrec_eq :
              ((replayBlocks6AToSegments rewindAt ring' (crc32 mid) (isize mid) rest).map
                (seg :: ·)).map List.flatten =
              (resolveLZ77 (rest.map Prod.snd).flatten mid).map (·.drop hist.length) := by
            rw [Option.map_map]
            have hcomp : (List.flatten ∘ List.cons seg) = (fun xs => seg ++ xs) ∘ List.flatten := by
              funext xs; simp
            rw [hcomp, ← Option.map_map, hih]
            cases htail : resolveLZ77 (rest.map Prod.snd).flatten mid with
            | none => simp
            | some out =>
                simp only [Option.map_some, Option.some.injEq]
                have ⟨_, hpref⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten mid out htail
                rw [hmid] at hpref ⊢
                have hsplit : (hist ++ seg) ++ out.drop (hist ++ seg).length = out := by
                  conv_lhs => arg 1; rw [← hpref]
                  exact List.take_append_drop _ out
                conv_rhs => rw [← hsplit]
                rw [List.append_assoc, List.drop_left]
          simp only [Option.bind_some]
          set tailSyms := (rest.map Prod.snd).flatten
          by_cases hcond : (window ≤ ring'.length && distsWithinB window tailSyms) = true
          · rw [ite_eq_left hcond]
            cases hex : extractChunkWindowMap4K? window c with
            | none => exact hrec_eq
            | some φ =>
                dsimp only
                by_cases hall : isAllBytesB φ = true
                · rw [ite_eq_left hall]
                  simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
                  have hdistTail := (distsWithinB_eq_true_iff window tailSyms).mp hcond.2
                  have hds := directSuffix_step_equiv' hsync' hcond.1 hdistTail
                  cases ht : directSuffixDecode tailSyms (tailN window ring') with
                  | none => rw [ht] at hds; simp [hds]
                  | some tailOut =>
                      rw [ht] at hds; rw [hds]
                      simp [hmid, List.append_assoc]
                · rw [ite_eq_right hall]; exact hrec_eq
          · rw [ite_eq_right hcond]; exact hrec_eq

/-- `Split-Direct 2T` segmentizer producing `[pOut, aOut, bOut]` for `≥ 2` blocks using
    the exact same 4 KiB checkpointed marker-extinction `directSuffixDecode` path as
    `EndToEnd.replayTypedBlocksSplit2T`. -/
def replayBlocksSplit2TToSegments :
    List (BlockType × List LZ77Symbol) → Option (List (List UInt8))
  | [] => some []
  | [b] => replayBlocksToSegments RingReplay.w5HTRewindAt [] 0#32 0 [b]
  | (btP, cP) :: (btA, cA) :: rest =>
      match replayChunkOnBoundedRing RingReplay.w5HTRewindAt [] 0#32 0 btP cP with
      | none => none
      | some (ringP, pOut, crcP, szP) =>
          let stepA : Option (List UInt8 × List UInt8 × BitVec 32 × Nat) :=
            if window ≤ ringP.length && distsWithinB window cA then
              match extractChunkWindowMap4K? window cP with
              | some φP =>
                  if isAllBytesB φP then
                    (directSuffixDecode cA (tailN window ringP)).map fun aOut =>
                      (tailN window (tailN window ringP ++ aOut),
                       aOut,
                       crcCombine crcP (crc32 aOut) aOut.length,
                       (szP + aOut.length) % isizeMod)
                  else
                    replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA
              | none =>
                  replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA
            else
              replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA
          match stepA with
          | none => none
          | some (ringA, aOut, crcA, szA) =>
              let tailSyms := (rest.map Prod.snd).flatten
              let stepB : Option (List UInt8) :=
                if window ≤ ringA.length && distsWithinB window tailSyms then
                  match extractChunkWindowMap4K? window cA with
                  | some φA =>
                      if isAllBytesB φA then
                        directSuffixDecode tailSyms (tailN window ringA)
                      else
                        (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA crcA szA rest).map Prod.fst
                  | none =>
                      (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA crcA szA rest).map Prod.fst
                else
                  (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA crcA szA rest).map Prod.fst
              stepB.map fun bOut => [pOut, aOut, bOut]

/-- Unified per-chunk segmentizer across all 6 reviewed W3/W5 dispatch paths. -/
def replayTypedBlocksToSegments (path : W5DispatchPath)
    (blocks : List (BlockType × List LZ77Symbol)) : Option (List (List UInt8)) :=
  match path with
  | .direct1T | .fallbackDirect | .w3M3aTokenRing =>
      replayBlocksToSegments RingReplay.w3RewindAt [] 0#32 0 blocks
  | .w5HighThreadTokenRing =>
      replayBlocksToSegments RingReplay.w5HTRewindAt [] 0#32 0 blocks
  | .w5HighThread6A =>
      replayBlocks6AToSegments RingReplay.w5HTRewindAt [] 0#32 0 blocks
  | .w5SplitDirect2T =>
      replayBlocksSplit2TToSegments blocks

private theorem replayBlocksSplit2TToSegments_flatten
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    (replayBlocksSplit2TToSegments blocks).map List.flatten =
      resolveLZ77 (blocks.map Prod.snd).flatten [] := by
  have hrew : window ≤ RingReplay.w5HTRewindAt := by dsimp [RingReplay.w5HTRewindAt]; omega
  match blocks with
  | [] => simp [replayBlocksSplit2TToSegments]
  | [b] =>
      simpa [replayBlocksSplit2TToSegments] using
        replayBlocksToSegments_sync RingReplay.w5HTRewindAt hrew [b] [] [] 0#32 0
          (RingSync.nil window) crc32_nil.symm rfl heob hdist
  | (btP, cP) :: (btA, cA) :: rest =>
      have heobP := heob (btP, cP) List.mem_cons_self
      have heobA := heob (btA, cA) (List.mem_cons_of_mem _ List.mem_cons_self)
      have heobR : ∀ p ∈ rest, ∀ s ∈ p.2, s ≠ .endOfBlock :=
        fun p hp => heob p (List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hp))
      have hdistP := hdist (btP, cP) List.mem_cons_self
      have hdistA := hdist (btA, cA) (List.mem_cons_of_mem _ List.mem_cons_self)
      have hdistR : ∀ p ∈ rest, distsWithinLZ77 window p.2 :=
        fun p hp => hdist p (List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hp))
      simp only [replayBlocksSplit2TToSegments, List.map_cons, List.flatten_cons]
      rw [resolveLZ77_append_eobFree cP (cA ++ (rest.map Prod.snd).flatten) [] heobP]
      have hP := replayChunkOnBoundedRing_eq_resolveLZ77 RingReplay.w5HTRewindAt hrew
        [] [] 0#32 0 btP cP (RingSync.nil window) hdistP crc32_nil.symm rfl
      cases hcP : resolveLZ77 cP [] with
      | none => simp only [hcP] at hP; simp [hP]
      | some outP =>
          simp only [hcP] at hP
          obtain ⟨ringP, segP, hchP, hmidP, hsyncP⟩ := hP
          rw [hchP]; dsimp only at hmidP ⊢
          rw [List.nil_append] at hmidP
          rw [hmidP] at hsyncP ⊢
          simp only [Option.bind_some]
          rw [resolveLZ77_append_eobFree cA (rest.map Prod.snd).flatten segP heobA]
          set stepA : Option (List UInt8 × List UInt8 × BitVec 32 × Nat) :=
            if window ≤ ringP.length && distsWithinB window cA then
              match extractChunkWindowMap4K? window cP with
              | some φP =>
                  if isAllBytesB φP then
                    (directSuffixDecode cA (tailN window ringP)).map fun aOut =>
                      (tailN window (tailN window ringP ++ aOut),
                       aOut,
                       crcCombine (crc32 segP) (crc32 aOut) aOut.length,
                       (isize segP + aOut.length) % isizeMod)
                  else
                    replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
              | none =>
                  replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
            else
              replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP (crc32 segP) (isize segP) btA cA
          have hA_spec :
              match resolveLZ77 cA segP with
              | some outA =>
                  ∃ ringA segA,
                    stepA = some (ringA, segA, crc32 outA, isize outA) ∧
                    outA = segP ++ segA ∧
                    RingSync window ringA outA
              | none => stepA = none := by
            have hA_ring := replayChunkOnBoundedRing_eq_resolveLZ77 RingReplay.w5HTRewindAt hrew
              ringP segP (crc32 segP) (isize segP) btA cA hsyncP hdistA rfl rfl
            dsimp only [stepA]
            by_cases hcondA : (window ≤ ringP.length && distsWithinB window cA) = true
            · rw [ite_eq_left hcondA]
              cases hexP : extractChunkWindowMap4K? window cP with
              | none => exact hA_ring
              | some φP =>
                  dsimp only
                  by_cases hallP : isAllBytesB φP = true
                  · rw [ite_eq_left hallP]
                    simp only [Bool.and_eq_true, decide_eq_true_eq] at hcondA
                    have hdsA := directSuffix_step_equiv' hsyncP hcondA.1 hdistA
                    cases htA : directSuffixDecode cA (tailN window ringP) with
                    | none => rw [htA] at hdsA; rw [hdsA]; rfl
                    | some aOut =>
                        rw [htA] at hdsA; rw [hdsA]
                        refine ⟨tailN window (tailN window ringP ++ aOut), aOut, ?_, rfl,
                          ringSync_tailN_append_of_full hsyncP hcondA.1⟩
                        simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, true_and]
                        exact ⟨directAfterDeath_crc_combine segP aOut,
                          by unfold isize; rw [Nat.mod_add_mod, ← List.length_append]⟩
                  · rw [ite_eq_right hallP]; exact hA_ring
            · rw [ite_eq_right hcondA]; exact hA_ring
          cases hcA : resolveLZ77 cA segP with
          | none =>
              rw [hcA] at hA_spec
              simp only [hA_spec]; rfl
          | some outA =>
              rw [hcA] at hA_spec
              obtain ⟨ringA, segA, hstA, hmidA, hsyncA⟩ := hA_spec
              simp only [hstA]
              have hB_ring := replayBlocksOnBoundedRingGo_sync RingReplay.w5HTRewindAt hrew
                rest ringA outA (crc32 outA) (isize outA) hsyncA rfl rfl heobR hdistR
              set tailSyms := (rest.map Prod.snd).flatten
              have hdistTail : distsWithinLZ77 window tailSyms := by
                intro l d hm
                obtain ⟨syms, hms, hmem⟩ := List.mem_flatten.mp hm
                obtain ⟨blk, hblk, rfl⟩ := List.mem_map.mp hms
                exact hdistR blk hblk l d hmem
              set stepB : Option (List UInt8) :=
                if window ≤ ringA.length && distsWithinB window tailSyms then
                  match extractChunkWindowMap4K? window cA with
                  | some φA =>
                      if isAllBytesB φA then
                        directSuffixDecode tailSyms (tailN window ringA)
                      else
                        (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA (crc32 outA) (isize outA) rest).map Prod.fst
                  | none =>
                      (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA (crc32 outA) (isize outA) rest).map Prod.fst
                else
                  (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA (crc32 outA) (isize outA) rest).map Prod.fst
              have hB_spec :
                  stepB = (resolveLZ77 tailSyms outA).map (·.drop outA.length) := by
                dsimp only [stepB]
                have hB_ring_fst :
                    (replayBlocksOnBoundedRingGo RingReplay.w5HTRewindAt ringA (crc32 outA) (isize outA) rest).map Prod.fst =
                    (resolveLZ77 tailSyms outA).map (·.drop outA.length) := by
                  rw [hB_ring]; cases resolveLZ77 tailSyms outA <;> rfl
                by_cases hcondB : (window ≤ ringA.length && distsWithinB window tailSyms) = true
                · rw [ite_eq_left hcondB]
                  cases hexA : extractChunkWindowMap4K? window cA with
                  | none => exact hB_ring_fst
                  | some φA =>
                      dsimp only
                      by_cases hallA : isAllBytesB φA = true
                      · rw [ite_eq_left hallA]
                        simp only [Bool.and_eq_true, decide_eq_true_eq] at hcondB
                        have hdsB := directSuffix_step_equiv' hsyncA hcondB.1 hdistTail
                        cases htB : directSuffixDecode tailSyms (tailN window ringA) with
                        | none => rw [htB] at hdsB; rw [hdsB]; rfl
                        | some bOut => rw [htB] at hdsB; rw [hdsB]; simp
                      · rw [ite_eq_right hallA]; exact hB_ring_fst
                · rw [ite_eq_right hcondB]; exact hB_ring_fst
              change (stepB.map (fun bOut => [segP, segA, bOut])).map List.flatten = _
              rw [hB_spec]
              cases hcB : resolveLZ77 tailSyms outA with
              | none => simp [hcB]
              | some outB =>
                  simp only [hcB, Option.map_some, List.flatten_cons,
                    List.flatten_nil, List.append_nil, Option.bind_some]
                  have ⟨_, hprefB⟩ := resolveLZ77_prefix tailSyms outA outB hcB
                  have hrecon : outA ++ outB.drop outA.length = outB := by
                    calc outA ++ outB.drop outA.length
                        = outB.take outA.length ++ outB.drop outA.length := by rw [hprefB]
                      _ = outB := List.take_append_drop _ outB
                  rw [← List.append_assoc, ← hmidA, hrecon]

/-- **Segmentizer Soundness Across All 6 Dispatch Paths.** -/
theorem replayTypedBlocksToSegments_flatten (path : W5DispatchPath)
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    (replayTypedBlocksToSegments path blocks).map List.flatten =
      resolveLZ77 (blocks.map Prod.snd).flatten [] := by
  cases path with
  | direct1T | fallbackDirect | w3M3aTokenRing =>
      have hrew : window ≤ RingReplay.w3RewindAt := by dsimp [RingReplay.w3RewindAt]; omega
      simpa [replayTypedBlocksToSegments] using
        replayBlocksToSegments_sync RingReplay.w3RewindAt hrew blocks [] [] 0#32 0
          (RingSync.nil window) crc32_nil.symm rfl heob hdist
  | w5HighThreadTokenRing =>
      have hrew : window ≤ RingReplay.w5HTRewindAt := by dsimp [RingReplay.w5HTRewindAt]; omega
      simpa [replayTypedBlocksToSegments] using
        replayBlocksToSegments_sync RingReplay.w5HTRewindAt hrew blocks [] [] 0#32 0
          (RingSync.nil window) crc32_nil.symm rfl heob hdist
  | w5HighThread6A =>
      have hrew : window ≤ RingReplay.w5HTRewindAt := by dsimp [RingReplay.w5HTRewindAt]; omega
      simpa [replayTypedBlocksToSegments] using
        replayBlocks6AToSegments_sync RingReplay.w5HTRewindAt hrew blocks [] [] 0#32 0
          (RingSync.nil window) crc32_nil.symm rfl heob hdist
  | w5SplitDirect2T =>
      exact replayBlocksSplit2TToSegments_flatten blocks heob hdist

/-- On any `≥ 2`-block member, `replayBlocksSplit2TToSegments` produces exactly 3 segments
    `[pOut, aOut, bOut]` matching `replayTypedBlocksSplit2T`, `runSplit2TPipelined`, and
    `runSplit2TBarrier`. -/
theorem replayBlocksSplit2TToSegments_len3
    (btP : BlockType) (cP : List LZ77Symbol)
    (btA : BlockType) (cA : List LZ77Symbol)
    (rest : List (BlockType × List LZ77Symbol))
    (segs : List (List UInt8))
    (heob : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, distsWithinLZ77 window p.2)
    (hrun : replayBlocksSplit2TToSegments ((btP, cP) :: (btA, cA) :: rest) = some segs) :
    ∃ pOut aOut bOut,
      segs = [pOut, aOut, bOut] ∧
      replayTypedBlocksSplit2T ((btP, cP) :: (btA, cA) :: rest) =
        some ((runSplit2TPipelined pOut aOut bOut).bytes,
              (runSplit2TPipelined pOut aOut bOut).crc,
              (runSplit2TPipelined pOut aOut bOut).size) ∧
      runSplit2TPipelined pOut aOut bOut = runSplit2TBarrier pOut aOut bOut := by
  have hlen3 : ∃ pOut aOut bOut, segs = [pOut, aOut, bOut] := by
    unfold replayBlocksSplit2TToSegments at hrun
    cases hP : replayChunkOnBoundedRing RingReplay.w5HTRewindAt [] 0#32 0 btP cP with
    | none => simp [hP] at hrun
    | some rP =>
        obtain ⟨ringP, pOut, crcP, szP⟩ := rP
        simp only [hP] at hrun
        cases hA : (if window ≤ ringP.length && distsWithinB window cA then
            match extractChunkWindowMap4K? window cP with
            | some φP =>
                if isAllBytesB φP then
                  (directSuffixDecode cA (tailN window ringP)).map fun aOut =>
                    (tailN window (tailN window ringP ++ aOut),
                     aOut,
                     crcCombine crcP (crc32 aOut) aOut.length,
                     (szP + aOut.length) % isizeMod)
                else replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA
            | none => replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA
          else replayChunkOnBoundedRing RingReplay.w5HTRewindAt ringP crcP szP btA cA) with
        | none => simp only [hA] at hrun; cases hrun
        | some rA =>
            obtain ⟨ringA, aOut, crcA, szA⟩ := rA
            simp only [hA, Option.map_eq_some_iff] at hrun
            obtain ⟨bOut, _, rfl⟩ := hrun
            exact ⟨pOut, aOut, bOut, rfl⟩
  obtain ⟨pOut, aOut, bOut, rfl⟩ := hlen3
  have hflat := replayBlocksSplit2TToSegments_flatten ((btP, cP) :: (btA, cA) :: rest) heob hdist
  rw [hrun] at hflat
  simp only [Option.map_some, List.flatten_cons, List.flatten_nil, List.append_nil] at hflat
  have hsplit := replayTypedBlocksSplit2T_eq_resolveLZ77 ((btP, cP) :: (btA, cA) :: rest) heob hdist
  rw [← hflat] at hsplit
  simp only [Option.map_some] at hsplit
  have ⟨hpb, hb, hc, hs⟩ := split2T_pipelined_eq_barrier pOut aOut bOut
  refine ⟨pOut, aOut, bOut, rfl, ?_, hpb⟩
  rw [hsplit, hb, hc, hs, List.append_assoc]

/-! ## 2. Concrete `PipeConfig` & trailer publication (no oracle assumptions) -/

/-- Decode the header, planned/retried typed blocks, and trailer metadata from `bs`,
    emitting the concrete segment list into the bounded-queue pipeline (`[none]` on any
    parse/decode/replay failure). -/
def memberPipeChunks (path : W5DispatchPath) (maxRetries chunkBytes : Nat)
    (bs : List UInt8) : List (Option (List UInt8)) :=
  match parseGzipHeader bs with
  | none => [none]
  | some hdrEnd =>
      match planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
      | none => [none]
      | some (endBit, blocks) =>
          let tp := (endBit + 7) / 8
          if tp + 8 ≤ bs.length then
            match parseTrailer ((bs.drop tp).take 8), replayTypedBlocksToSegments path blocks with
            | some _, some segs => segs.map some
            | _, _ => [none]
          else [none]

/-- Concrete `ParallelSchedule.PipeConfig` built directly from real decoded chunks of `bs`. -/
def memberPipeConfig (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) : PipeConfig :=
  ⟨cap, hcap, memberPipeChunks path maxRetries chunkBytes bs⟩

/-- Parsed trailer metadata `(consumedBytes, wantCrc, wantSize)` produced by the front-end
    parser for `bs`. -/
def memberTrailerOf (bs : List UInt8) (maxRetries chunkBytes : Nat) :
    Option (Nat × BitVec 32 × Nat) :=
  match parseGzipHeader bs with
  | none => none
  | some hdrEnd =>
      match planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
      | none => none
      | some (endBit, _) =>
          let tp := (endBit + 7) / 8
          if tp + 8 ≤ bs.length then
            (parseTrailer ((bs.drop tp).take 8)).map fun (wc, ws) => (tp + 8, wc, ws)
          else none

/-- Finalize a terminal `PipeState` by validating the gzip trailer **directly against
    `st.foldedCrc` and `st.foldedIsize`** and publishing `st.published.flatten`. -/
def finalizeScheduledMember (bs : List UInt8) (maxRetries chunkBytes : Nat)
    (st : PipeState) : Option (List UInt8 × List UInt8) :=
  if st.failed then none
  else
    match memberTrailerOf bs maxRetries chunkBytes with
    | none => none
    | some (consumed, wantCrc, wantSize) =>
        if st.foldedCrc == wantCrc && st.foldedIsize == wantSize then
          some (st.published.flatten, bs.drop consumed)
        else none

/-! ## 3. Schedule independence, fair termination & Split-2T theorem -/

/-- **Concrete Schedule-Independence Theorem:**
    For EVERY queue capacity `cap ≥ 1`, dispatch path `path`, retry cap, chunk size, input
    `bs`, and EVERY reachable terminal state `st` of `memberPipeConfig`, finalizing `st`
    (checking `st.foldedCrc` / `st.foldedIsize` against the parsed trailer) equals
    `Upigz.BitDecoder.decodeGzipMemberOne bs` identically. -/
theorem scheduledMember_terminal_eq_rfc1952
    (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) (st : PipeState)
    (hsteps : PipeSteps (memberPipeConfig cap hcap path maxRetries chunkBytes bs) initState st)
    (hterm : isTerminal (memberPipeConfig cap hcap path maxRetries chunkBytes bs) st) :
    finalizeScheduledMember bs maxRetries chunkBytes st = decodeGzipMemberOne bs := by
  let cfg := memberPipeConfig cap hcap path maxRetries chunkBytes bs
  unfold finalizeScheduledMember memberTrailerOf decodeGzipMemberOne
  cases hh : parseGzipHeader bs with
  | none =>
      have hbad : ∃ i, cfg.chunks[i]? = some none := ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh]⟩
      have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
      simp [hf]
  | some hdrEnd =>
      have hplan := planAndDecodeTypedMember_spec bs hdrEnd maxRetries chunkBytes
      cases hp : planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes with
      | none =>
          rw [hp] at hplan
          have hbad : ∃ i, cfg.chunks[i]? = some none := ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp]⟩
          have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
          simp [hf, hplan]
      | some q =>
          obtain ⟨endBit, blocks⟩ := q
          rw [hp] at hplan
          obtain ⟨hdef, hwf⟩ := hplan
          simp only [hp, hdef]
          let tp := (endBit + 7) / 8
          by_cases hle : tp + 8 ≤ bs.length
          · dsimp only [tp] at hle ⊢
            rw [ite_eq_left hle, ite_eq_left hle]
            cases ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
            | none =>
                have hbad : ∃ i, cfg.chunks[i]? = some none :=
                  ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle, ht]⟩
                have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
                simp [hf]
            | some tr =>
                obtain ⟨wc, ws⟩ := tr
                have heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock := fun p hp => (hwf p hp).1
                have hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2 := fun p hp => (hwf p hp).2
                have hseg := replayTypedBlocksToSegments_flatten path blocks heob hdist
                cases hs : replayTypedBlocksToSegments path blocks with
                | none =>
                    rw [hs] at hseg
                    have hres : resolveLZ77 (blocks.map Prod.snd).flatten [] = none := by
                      simpa using hseg.symm
                    have hbad : ∃ i, cfg.chunks[i]? = some none :=
                      ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle, ht, hs]⟩
                    have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
                    simp [hf, hres]
                | some segs =>
                    rw [hs] at hseg
                    have hres : resolveLZ77 (blocks.map Prod.snd).flatten [] = some segs.flatten := by
                      simpa using hseg.symm
                    have hvalid : cfg.chunks = segs.map some := by
                      simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle, ht, hs]
                    have ⟨hnf, hpub, hcrc, hisz⟩ :=
                      pipe_ordered_publication_sound cfg segs hvalid st hsteps hterm
                    rw [hnf, hpub, hcrc, hisz, hres]
                    simp only [Bool.false_eq_true, ↓reduceIte, Option.map_some]
                    by_cases hv : (crc32 segs.flatten == wc && isize segs.flatten == ws) = true
                    · have hv' : verifyTrailer segs.flatten (wc, ws) = true := by
                        rw [verifyTrailer_eq_true_iff]
                        simp only [Bool.and_eq_true, beq_iff_eq] at hv
                        exact ⟨hv.1.symm, hv.2.symm⟩
                      simp [hv, hv']
                    · have hv' : verifyTrailer segs.flatten (wc, ws) = false := by
                        cases hvt : verifyTrailer segs.flatten (wc, ws) with
                        | false => rfl
                        | true =>
                            have ⟨h1, h2⟩ := (verifyTrailer_eq_true_iff segs.flatten wc ws).mp hvt
                            have htrue : (crc32 segs.flatten == wc && isize segs.flatten == ws) = true := by
                              simp only [Bool.and_eq_true, beq_iff_eq]
                              exact ⟨h1.symm, h2.symm⟩
                            exact absurd htrue hv
                      simp [hv, hv']
          · dsimp only [tp] at hle ⊢
            rw [ite_eq_right hle, ite_eq_right hle]
            have hbad : ∃ i, cfg.chunks[i]? = some none :=
              ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle]⟩
            have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
            simp [hf]

theorem scheduledMember_terminal_iff_independentSpec
    (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs payload rem : List UInt8) (st : PipeState)
    (hsteps : PipeSteps (memberPipeConfig cap hcap path maxRetries chunkBytes bs) initState st)
    (hterm : isTerminal (memberPipeConfig cap hcap path maxRetries chunkBytes bs) st) :
    finalizeScheduledMember bs maxRetries chunkBytes st = some (payload, rem) ↔
      GzipMemberRel bs payload rem := by
  rw [scheduledMember_terminal_eq_rfc1952 cap hcap path maxRetries chunkBytes bs st hsteps hterm]
  exact decodeGzipMemberOne_iff_GzipMemberRel bs payload rem

/-- **Fair Termination & Queue Bound Theorem over Concrete `memberPipeConfig`:**
    Under ANY fair scheduler on `memberPipeConfig`, execution terminates in at most
    `pipeRank cfg initState = 5 * cfg.chunks.length + 1` steps with `inFlightCount ≤ cap`,
    and finalizing the terminal state equals `decodeGzipMemberOne bs`. -/
theorem scheduledMember_terminates_fair
    (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8)
    (sched : PipeState → PipeState)
    (hsched : ∀ s, PipeInv (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s →
      ¬ isTerminal (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s →
      PipeStep (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s (sched s)) :
    ∃ k st,
      let cfg := memberPipeConfig cap hcap path maxRetries chunkBytes bs
      k ≤ pipeRank cfg initState ∧
      PipeStepsN cfg k initState st ∧
      isTerminal cfg st ∧
      st.inFlightCount ≤ cap ∧
      finalizeScheduledMember bs maxRetries chunkBytes st = decodeGzipMemberOne bs := by
  let cfg := memberPipeConfig cap hcap path maxRetries chunkBytes bs
  obtain ⟨k, st, hk, htr, hterm⟩ := pipe_terminates_fair cfg sched hsched
  have hsteps := htr.toPipeSteps
  have hinv := pipeInv_steps (pipeInv_init cfg) hsteps
  have hq := (pipeInv_queue_bound hinv).1
  exact ⟨k, st, hk, htr, hterm, hq,
    scheduledMember_terminal_eq_rfc1952 cap hcap path maxRetries chunkBytes bs st hsteps hterm⟩

/-- **Concrete `Split-Direct 2T` Scheduled Pipeline Theorem:**
    On any valid `≥ 2`-block member under `.w5SplitDirect2T`, every terminal `PipeSteps`
    execution over `memberPipeConfig` publishes the exact 3-segment list `[pOut, aOut, bOut]`
    matching `replayTypedBlocksSplit2T`, `runSplit2TPipelined`, and `runSplit2TBarrier`. -/
theorem scheduledMember_split2T_matches_pipelined_and_barrier
    (cap : Nat) (hcap : 1 ≤ cap) (maxRetries chunkBytes : Nat) (bs : List UInt8)
    (hdrEnd endBit : Nat) (btP btA : BlockType) (cP cA : List LZ77Symbol)
    (rest : List (BlockType × List LZ77Symbol)) (st : PipeState)
    (hh : parseGzipHeader bs = some hdrEnd)
    (hp : planAndDecodeTypedMember bs hdrEnd maxRetries chunkBytes =
      some (endBit, (btP, cP) :: (btA, cA) :: rest))
    (hle : (endBit + 7) / 8 + 8 ≤ bs.length)
    (ht : (parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8)).isSome = true)
    (hsteps : PipeSteps (memberPipeConfig cap hcap .w5SplitDirect2T maxRetries chunkBytes bs)
      initState st)
    (hterm : isTerminal (memberPipeConfig cap hcap .w5SplitDirect2T maxRetries chunkBytes bs) st)
    (hnotfail : st.failed = false) :
    ∃ pOut aOut bOut,
      st.published = [pOut, aOut, bOut] ∧
      st.foldedCrc = (runSplit2TPipelined pOut aOut bOut).crc ∧
      st.foldedIsize = (runSplit2TPipelined pOut aOut bOut).size ∧
      replayTypedBlocksSplit2T ((btP, cP) :: (btA, cA) :: rest) =
        some ((runSplit2TPipelined pOut aOut bOut).bytes,
              (runSplit2TPipelined pOut aOut bOut).crc,
              (runSplit2TPipelined pOut aOut bOut).size) ∧
      runSplit2TPipelined pOut aOut bOut = runSplit2TBarrier pOut aOut bOut := by
  let cfg := memberPipeConfig cap hcap .w5SplitDirect2T maxRetries chunkBytes bs
  have hplan := planAndDecodeTypedMember_spec bs hdrEnd maxRetries chunkBytes
  rw [hp] at hplan
  obtain ⟨_, hwf⟩ := hplan
  have heob : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, ∀ s ∈ p.2, s ≠ .endOfBlock :=
    fun p hm => (hwf p hm).1
  have hdist : ∀ p ∈ (btP, cP) :: (btA, cA) :: rest, distsWithinLZ77 window p.2 :=
    fun p hm => (hwf p hm).2
  cases htr : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
  | none => simp [htr] at ht
  | some tr =>
      cases hseg : replayBlocksSplit2TToSegments ((btP, cP) :: (btA, cA) :: rest) with
      | none =>
          have hbad : ∃ i, cfg.chunks[i]? = some none :=
            ⟨0, by simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle, htr,
                          replayTypedBlocksToSegments, hseg]⟩
          have hf := pipe_malformed_fails_cleanly cfg hbad st hsteps hterm
          rw [hnotfail] at hf; cases hf
      | some segs =>
          have hvalid : cfg.chunks = segs.map some := by
            simp [cfg, memberPipeConfig, memberPipeChunks, hh, hp, hle, htr,
                  replayTypedBlocksToSegments, hseg]
          have ⟨_, hpub, hcrc, hisz⟩ :=
            pipe_ordered_publication_sound cfg segs hvalid st hsteps hterm
          obtain ⟨pOut, aOut, bOut, rfl, hrep, hpb⟩ :=
            replayBlocksSplit2TToSegments_len3 btP cP btA cA rest segs heob hdist hseg
          have ⟨_, hbytes, hc, hs⟩ := split2T_pipelined_eq_barrier pOut aOut bOut
          have hflat : [pOut, aOut, bOut].flatten = pOut ++ aOut ++ bOut := by
            simp [List.append_assoc]
          refine ⟨pOut, aOut, bOut, hpub, ?_, ?_, hrep, hpb⟩
          · rw [hcrc, hflat, hc]
          · rw [hisz, hflat, hs]

/-! ## 4. Computable out-of-order bounded-queue executor (zero `Classical.choice`) -/

/-- Deterministic computable out-of-order scheduler for `ParallelSchedule.PipeConfig`:
    fills Pass-1 credits up to `cfg.cap`, completes Pass-1 LIFO (head of `p1InFlight`),
    commits in-order (`nextCommit`), completes replay head-first, and publishes in-order. -/
def schedStep (cfg : PipeConfig) (st : PipeState) : PipeState :=
  if st.failed || st.nextWrite == cfg.chunks.length then st
  else if st.dispatched < cfg.chunks.length && st.dispatched - st.nextWrite < cfg.cap then
    { st with
      dispatched := st.dispatched + 1
      p1InFlight := st.dispatched :: st.p1InFlight }
  else
    match st.p1InFlight with
    | idx :: _ =>
        { st with
          p1InFlight := st.p1InFlight.erase idx
          p1Done := (idx, cfg.chunks[idx]!) :: st.p1Done }
    | [] =>
        match lookupKey st.nextCommit st.p1Done with
        | some (some bs) =>
            { st with
              p1Done := removeKey st.nextCommit st.p1Done
              replayQueue := (st.nextCommit, bs) :: st.replayQueue
              nextCommit := st.nextCommit + 1 }
        | some none =>
            { st with
              p1Done := removeKey st.nextCommit st.p1Done
              failed := true }
        | none =>
            match st.replayQueue with
            | (seq, bs) :: _ =>
                { st with
                  replayQueue := removeKey seq st.replayQueue
                  writeMap := (seq, bs) :: st.writeMap }
            | [] =>
                match lookupKey st.nextWrite st.writeMap with
                | some bs =>
                    { st with
                      writeMap := removeKey st.nextWrite st.writeMap
                      published := st.published ++ [bs]
                      foldedCrc := crcCombine st.foldedCrc (crc32 bs) bs.length
                      foldedIsize := (st.foldedIsize + isize bs) % isizeMod
                      nextWrite := st.nextWrite + 1 }
                | none => st

/-- Every non-terminal invocation of `schedStep` is a genuine `ParallelSchedule.PipeStep`. -/
theorem schedStep_sound (cfg : PipeConfig) (st : PipeState)
    (hinv : PipeInv cfg st) (hnt : ¬ isTerminal cfg st) :
    PipeStep cfg st (schedStep cfg st) := by
  have hnot : st.failed = false := by
    cases hf : st.failed
    · rfl
    · exact absurd (Or.inl hf) hnt
  have hnw_ne : st.nextWrite ≠ cfg.chunks.length := fun heq => hnt (Or.inr heq)
  have hnw_lt : st.nextWrite < cfg.chunks.length := by
    have ⟨h1, h2, h3⟩ := hinv.cursors_le; omega
  have hguard : (st.failed || st.nextWrite == cfg.chunks.length) = false := by
    simp [hnot, hnw_ne]
  unfold schedStep
  rw [ite_eq_right (by simp [hguard])]
  by_cases hdisp : (st.dispatched < cfg.chunks.length && st.dispatched - st.nextWrite < cfg.cap) = true
  · rw [ite_eq_left hdisp]
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hdisp
    exact PipeStep.dispatchP1 st hnot hdisp.1 hdisp.2
  · rw [ite_eq_right hdisp]
    cases hp1 : st.p1InFlight with
    | cons idx rest =>
        simpa [hp1] using PipeStep.completeP1 st idx hnot (by rw [hp1]; exact List.mem_cons_self)
    | nil =>
        cases hdone : lookupKey st.nextCommit st.p1Done with
        | some r =>
            cases r with
            | some bs => simpa [hp1, hdone] using PipeStep.commitFrontOk st bs hnot hdone
            | none => simpa [hp1, hdone] using PipeStep.commitFrontErr st hnot hdone
        | none =>
            have hCD_eq : st.nextCommit = st.dispatched := by
              have ⟨_, hCD, _⟩ := hinv.cursors_le
              by_contra hne
              have hlt : st.nextCommit < st.dispatched := by omega
              rcases (hinv.p1_partition hnot st.nextCommit).mpr ⟨Nat.le_refl _, hlt⟩ with hm | hs
              · rw [hp1] at hm; cases hm
              · simp [hdone] at hs
            cases hrq : st.replayQueue with
            | cons p rest =>
                simpa [hp1, hdone, hrq] using
                  PipeStep.completeReplay st p.1 p.2 hnot (by rw [hrq]; exact List.mem_cons_self)
            | nil =>
                have hWC_lt : st.nextWrite < st.nextCommit := by
                  have ⟨hWC, _, hDL⟩ := hinv.cursors_le
                  by_contra hge
                  have hcap := cfg.hcap
                  have hlt : st.dispatched < cfg.chunks.length := by omega
                  have hcred : st.dispatched - st.nextWrite < cfg.cap := by omega
                  exact absurd (by simp [hlt, hcred]) hdisp
                rcases (hinv.p2_partition st.nextWrite).mpr ⟨Nat.le_refl _, hWC_lt⟩ with h1 | h2
                · simp [hrq, lookupKey] at h1
                · cases hwm : lookupKey st.nextWrite st.writeMap with
                  | none => simp [hwm] at h2
                  | some bs =>
                      simpa [hp1, hdone, hrq, hwm] using PipeStep.publishOrdered st bs hnot hwm

/-- Bounded step executor for `schedStep`. -/
def runPipeLoop (cfg : PipeConfig) : Nat → PipeState → PipeState
  | 0, st => st
  | fuel + 1, st =>
      if st.failed || st.nextWrite == cfg.chunks.length then st
      else runPipeLoop cfg fuel (schedStep cfg st)

/-- Execute `cfg` from `initState` to termination using `pipeRank cfg initState` fuel. -/
def runPipeToTerminal (cfg : PipeConfig) : PipeState :=
  runPipeLoop cfg (pipeRank cfg initState) initState

private theorem runPipeLoop_spec (cfg : PipeConfig) :
    ∀ (fuel : Nat) (st : PipeState),
      PipeInv cfg st →
      pipeRank cfg st ≤ fuel →
      PipeSteps cfg st (runPipeLoop cfg fuel st) ∧
      isTerminal cfg (runPipeLoop cfg fuel st)
  | 0, st, hinv, hle => by
      unfold runPipeLoop
      by_cases ht : isTerminal cfg st
      · exact ⟨.refl st, ht⟩
      · have hs := schedStep_sound cfg st hinv ht
        have hdec := pipe_step_decreases_rank hinv hs
        omega
  | fuel + 1, st, hinv, hle => by
      unfold runPipeLoop
      by_cases hg : (st.failed || st.nextWrite == cfg.chunks.length) = true
      · rw [ite_eq_left hg]
        simp only [Bool.or_eq_true, beq_iff_eq] at hg
        exact ⟨.refl st, hg⟩
      · rw [ite_eq_right hg]
        have hnt : ¬ isTerminal cfg st := by
          intro ht
          have : (st.failed || st.nextWrite == cfg.chunks.length) = true := by
            rcases ht with hf | heq
            · simp [hf]
            · simp [heq]
          exact hg this
        have hs := schedStep_sound cfg st hinv hnt
        have hdec := pipe_step_decreases_rank hinv hs
        have ⟨hrest, hterm⟩ := runPipeLoop_spec cfg fuel (schedStep cfg st)
          (pipeInv_preserved hinv hs) (by omega)
        exact ⟨.step hs hrest, hterm⟩

theorem runPipeToTerminal_spec (cfg : PipeConfig) :
    PipeSteps cfg initState (runPipeToTerminal cfg) ∧
    isTerminal cfg (runPipeToTerminal cfg) ∧
    (runPipeToTerminal cfg).inFlightCount ≤ cfg.cap := by
  have ⟨hsteps, hterm⟩ := runPipeLoop_spec cfg (pipeRank cfg initState) initState
    (pipeInv_init cfg) (Nat.le_refl _)
  have hinv := pipeInv_steps (pipeInv_init cfg) hsteps
  exact ⟨hsteps, hterm, (pipeInv_queue_bound hinv).1⟩

/-! ## 5. Executable scheduled single-member & multi-member decoders -/

/-- Executable single-member decoder running the concrete bounded-queue pipeline
    `memberPipeConfig` via `runPipeToTerminal` and finalizing against `st.foldedCrc` /
    `st.foldedIsize`. -/
def decodeMemberScheduled (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) : Option (List UInt8 × List UInt8) :=
  let cfg := memberPipeConfig cap hcap path maxRetries chunkBytes bs
  finalizeScheduledMember bs maxRetries chunkBytes (runPipeToTerminal cfg)

theorem decodeMemberScheduled_eq_rfc1952 (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeMemberScheduled cap hcap path maxRetries chunkBytes bs = decodeGzipMemberOne bs := by
  unfold decodeMemberScheduled
  have ⟨hsteps, hterm, _⟩ :=
    runPipeToTerminal_spec (memberPipeConfig cap hcap path maxRetries chunkBytes bs)
  exact scheduledMember_terminal_eq_rfc1952 cap hcap path maxRetries chunkBytes bs _ hsteps hterm

theorem decodeMemberScheduled_progress (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) {bs payload rem : List UInt8}
    (h : decodeMemberScheduled cap hcap path maxRetries chunkBytes bs = some (payload, rem)) :
    rem.length < bs.length := by
  rw [decodeMemberScheduled_eq_rfc1952] at h
  exact rfc1952MemberDecoder.progress bs payload rem h

theorem decodeMemberScheduled_exact_consumption (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) {bs payload rem : List UInt8}
    (h : decodeMemberScheduled cap hcap path maxRetries chunkBytes bs = some (payload, rem)) :
    ∃ raw, bs = raw ++ rem ∧ 18 ≤ raw.length ∧
      decodeMemberScheduled cap hcap path maxRetries chunkBytes raw = some (payload, []) := by
  simp only [decodeMemberScheduled_eq_rfc1952] at h ⊢
  obtain ⟨raw, hsp, hlen, hraw⟩ := rfc1952MemberDecoder_exact_consumption h
  exact ⟨raw, hsp, hlen, hraw⟩

/-- Executable multi-member scheduled gzip stream decoder terminating on `bs.length`. -/
def decodeStreamScheduled (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) : Option (List UInt8) :=
  if bs.isEmpty then some []
  else
    match _h : decodeMemberScheduled cap hcap path maxRetries chunkBytes bs with
    | none => none
    | some (p, rem) =>
        (decodeStreamScheduled cap hcap path maxRetries chunkBytes rem).map (p ++ ·)
termination_by bs.length
decreasing_by
  exact decodeMemberScheduled_progress cap hcap path maxRetries chunkBytes _h

theorem decodeStreamScheduled_eq_rfc1952 (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeStreamScheduled cap hcap path maxRetries chunkBytes bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs := by
  cases bs with
  | nil =>
      rw [decodeStreamScheduled, decodeAllMembers_nil]
      rfl
  | cons b rest =>
      rw [decodeStreamScheduled, decodeAllMembers.eq_def]
      simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte]
      have hmem := decodeMemberScheduled_eq_rfc1952 cap hcap path maxRetries chunkBytes (b :: rest)
      rw [show rfc1952MemberDecoder.decodeOne (b :: rest) = decodeGzipMemberOne (b :: rest) from rfl,
          ← hmem]
      cases h : decodeMemberScheduled cap hcap path maxRetries chunkBytes (b :: rest) with
      | none => rfl
      | some q =>
          obtain ⟨p, rem⟩ := q
          dsimp only
          rw [decodeStreamScheduled_eq_rfc1952 cap hcap path maxRetries chunkBytes rem]
termination_by bs.length
decreasing_by
  exact decodeMemberScheduled_progress cap hcap path maxRetries chunkBytes h

theorem decodeStreamScheduled_iff_independentSpec (cap : Nat) (hcap : 1 ≤ cap)
    (path : W5DispatchPath) (maxRetries chunkBytes : Nat) (bs out : List UInt8) :
    decodeStreamScheduled cap hcap path maxRetries chunkBytes bs = some out ↔
      GzipStreamRel bs out := by
  rw [decodeStreamScheduled_eq_rfc1952]
  exact decodeAllMembers_iff_GzipStreamRel bs out

/-- **W5 Dispatch Theorem with Bounded Queue `cap = threads + 2`.** -/
theorem selectW5Dispatch_scheduled_eq_rfc1952 (mode : ExecMode)
    (threads maxRetries chunkBytes : Nat) (bs : List UInt8) :
    decodeStreamScheduled (threads + 2) (by omega)
      (selectW5Dispatch mode threads bs.length chunkBytes) maxRetries chunkBytes bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs :=
  decodeStreamScheduled_eq_rfc1952 (threads + 2) (by omega) _ maxRetries chunkBytes bs

/-- **Multi-Member Composition & CRC/ISIZE Publication Theorem:**
    For any list of valid self-delimiting gzip members, `decodeStreamScheduled` outputs their
    exact concatenation, every member's terminal `PipeState` publishes its exact payload with
    matching `foldedCrc` and `foldedIsize`, and the member-level `crcCombine` / `isize` folds
    equal `crc32` and `isize` of the concatenated stream. -/
theorem scheduled_multimember_composition_and_publication
    (cap : Nat) (hcap : 1 ≤ cap) (path : W5DispatchPath)
    (maxRetries chunkBytes : Nat)
    (members : List (List UInt8 × List UInt8))
    (hvalid : ∀ mp ∈ members, GzipMemberRel mp.1 mp.2 []) :
    decodeStreamScheduled cap hcap path maxRetries chunkBytes (members.map Prod.fst).flatten =
        some (members.map Prod.snd).flatten ∧
    GzipStreamRel (members.map Prod.fst).flatten (members.map Prod.snd).flatten ∧
    (∀ mp ∈ members, ∀ st : PipeState,
      PipeSteps (memberPipeConfig cap hcap path maxRetries chunkBytes mp.1) initState st →
      isTerminal (memberPipeConfig cap hcap path maxRetries chunkBytes mp.1) st →
      st.failed = false ∧
      st.published.flatten = mp.2 ∧
      st.foldedCrc = crc32 mp.2 ∧
      st.foldedIsize = isize mp.2 ∧
      finalizeScheduledMember mp.1 maxRetries chunkBytes st = some (mp.2, [])) ∧
    (members.foldl (fun (acc : BitVec 32 × Nat) mp =>
        (crcCombine acc.1 (crc32 mp.2) mp.2.length, acc.2 + mp.2.length)) (0#32, 0)).1 =
      crc32 (members.map Prod.snd).flatten ∧
    members.foldl (fun acc mp => (acc + isize mp.2) % isizeMod) 0 =
      isize (members.map Prod.snd).flatten := by
  have hcat := rfc1952MemberDecoder_concat_exact members fun mp hm =>
    (decodeGzipMemberOne_iff_GzipMemberRel mp.1 mp.2 []).mpr (hvalid mp hm)
  refine ⟨?_, ?_, ?_, hcat.2.1, hcat.2.2⟩
  · rw [decodeStreamScheduled_eq_rfc1952]; exact hcat.1
  · exact (decodeAllMembers_iff_GzipStreamRel _ _).mp hcat.1
  · intro mp hm st hsteps hterm
    have hfin := scheduledMember_terminal_eq_rfc1952 cap hcap path maxRetries chunkBytes mp.1 st hsteps hterm
    have h1 := (decodeGzipMemberOne_iff_GzipMemberRel mp.1 mp.2 []).mpr (hvalid mp hm)
    rw [h1] at hfin
    have hinv := pipeInv_steps (pipeInv_init _) hsteps
    unfold finalizeScheduledMember at hfin
    cases hf : st.failed with
    | true => simp [hf] at hfin
    | false =>
        simp only [hf, Bool.false_eq_true, ↓reduceIte] at hfin
        cases htr : memberTrailerOf mp.1 maxRetries chunkBytes with
        | none => simp [htr] at hfin
        | some tr =>
            obtain ⟨cons, wc, ws⟩ := tr
            simp only [htr] at hfin
            split at hfin
            · rename_i hchk
              simp only [Option.some.injEq, Prod.mk.injEq] at hfin
              obtain ⟨hpub, hdrop⟩ := hfin
              simp only [Bool.and_eq_true, beq_iff_eq] at hchk
              exact ⟨rfl, hpub, by rw [hinv.crc_sound, hpub], by rw [hinv.isize_sound, hpub], by
                unfold finalizeScheduledMember
                simp [hf, htr, hchk.1, hchk.2, hpub, hdrop]⟩
            · cases hfin

/-- **Unified Gap-Closure Theorem:**
    Bundles in one statement:
    1. Independent declarative/relational RFC 1951/1952 equivalence (`IndependentSpec`),
    2. Concrete non-oracle `ScheduledDecode` equivalence, exact consumption & W5 dispatch
       (`cap = threads + 2`),
    3. Fair termination with bounded `inFlightCount ≤ cap` over concrete `memberPipeConfig`,
    4. Real `Split-Direct 2T` checkpointed direct-suffix wiring matching `runSplit2TPipelined`
       and `runSplit2TBarrier`, and
    5. Multi-member composition with `crcCombine` / `isize` publication. -/
theorem gap_closure_unified_theorem :
    (∀ bs out, decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs = some out ↔
      GzipStreamRel bs out) ∧
    (∀ mode threads maxRetries chunkBytes bs,
      decodeStreamScheduled (threads + 2) (by omega)
        (selectW5Dispatch mode threads bs.length chunkBytes) maxRetries chunkBytes bs =
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs) ∧
    (∀ cap (hcap : 1 ≤ cap) path maxRetries chunkBytes bs
       (sched : PipeState → PipeState),
      (∀ s, PipeInv (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s →
        ¬ isTerminal (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s →
        PipeStep (memberPipeConfig cap hcap path maxRetries chunkBytes bs) s (sched s)) →
      ∃ k st,
        let cfg := memberPipeConfig cap hcap path maxRetries chunkBytes bs
        k ≤ pipeRank cfg initState ∧
        PipeStepsN cfg k initState st ∧
        isTerminal cfg st ∧
        st.inFlightCount ≤ cap ∧
        finalizeScheduledMember bs maxRetries chunkBytes st = decodeGzipMemberOne bs) ∧
    (∀ btP cP btA cA rest out crc sz,
      (∀ p ∈ (btP, cP) :: (btA, cA) :: rest, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ (btP, cP) :: (btA, cA) :: rest, distsWithinLZ77 window p.2) →
      replayTypedBlocksSplit2T ((btP, cP) :: (btA, cA) :: rest) = some (out, crc, sz) →
      ∃ pOut aOut bOut,
        resolveLZ77 cP [] = some pOut ∧
        resolveLZ77 cA pOut = some (pOut ++ aOut) ∧
        resolveLZ77 (rest.map Prod.snd).flatten (pOut ++ aOut) = some (pOut ++ aOut ++ bOut) ∧
        (out, crc, sz) =
          ((runSplit2TPipelined pOut aOut bOut).bytes,
           (runSplit2TPipelined pOut aOut bOut).crc,
           (runSplit2TPipelined pOut aOut bOut).size) ∧
        runSplit2TPipelined pOut aOut bOut = runSplit2TBarrier pOut aOut bOut) ∧
    (∀ cap (hcap : 1 ≤ cap) path maxRetries chunkBytes bs payload rem,
      decodeMemberScheduled cap hcap path maxRetries chunkBytes bs = some (payload, rem) →
      ∃ raw, bs = raw ++ rem ∧ 18 ≤ raw.length ∧
        decodeMemberScheduled cap hcap path maxRetries chunkBytes raw = some (payload, [])) :=
  ⟨decodeAllMembers_iff_GzipStreamRel,
   selectW5Dispatch_scheduled_eq_rfc1952,
   scheduledMember_terminates_fair,
   replayTypedBlocksSplit2T_matches_pipelined_and_barrier,
   fun cap hcap path maxRetries chunkBytes _ _ _ h =>
     decodeMemberScheduled_exact_consumption cap hcap path maxRetries chunkBytes h⟩

/-! ## 6. Kernel-checked witnesses (`decide +kernel`) -/

/-- Valid 56-byte RFC 1952 stored gzip member containing 8 padding bytes followed by
    `vectorMember1` at byte offset `23 ≥ scanStart = 18`, so `MultiMemberPlan.findNextHeaderCandidate`
    actively scans, hits, and reconciles the fake embedded header at byte `23`. -/
def inWindowFakeHeaderMember : List UInt8 :=
  [31, 139, 8, 0, 0, 0, 0, 0, 0, 255] ++
  encodeStoredBlock true (List.replicate 8 65 ++ vectorMember1) ++
  encodeTrailer (crc32 (List.replicate 8 65 ++ vectorMember1))
    (isize (List.replicate 8 65 ++ vectorMember1))

theorem inWindowFakeHeaderMember_hits_scanner :
    MultiMemberPlan.findNextHeaderCandidate
      (inWindowFakeHeaderMember ++ vectorMember1) 18
      ((inWindowFakeHeaderMember ++ vectorMember1).length - 8) = some 23 ∧
    (MultiMemberPlan.probeHeaderCandidate (inWindowFakeHeaderMember ++ vectorMember1) 23).isSome = true := by
  decide +kernel

theorem scheduled_vectors_kernel :
    decodeStreamScheduled 4 (by decide) .w3M3aTokenRing 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamScheduled 2 (by decide) .w5HighThread6A 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamScheduled 4 (by decide) .w5SplitDirect2T 4 16
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) ∧
    decodeStreamScheduled 4 (by decide) .w3M3aTokenRing 4 16
      (inWindowFakeHeaderMember ++ vectorMember1) =
      some (List.replicate 8 65 ++ vectorMember1 ++ vectorPayload1) ∧
    decodeStreamScheduled 2 (by decide) .w5HighThread6A 4 16
      (inWindowFakeHeaderMember ++ vectorMember1) =
      some (List.replicate 8 65 ++ vectorMember1 ++ vectorPayload1) ∧
    decodeStreamScheduled 4 (by decide) .w5SplitDirect2T 4 16
      (inWindowFakeHeaderMember ++ vectorMember1) =
      some (List.replicate 8 65 ++ vectorMember1 ++ vectorPayload1) ∧
    decodeStreamScheduled 4 (by decide) .w3M3aTokenRing 4 16
      (vectorMember3.set 10 145) = none ∧
    decodeStreamScheduled 4 (by decide) .w5SplitDirect2T 4 16
      (vectorMember1.set 17 0) = none ∧
    decodeStreamScheduled 4 (by decide) .w5HighThread6A 4 16
      (vectorMember1 ++ [0]) = none := by
  simp only [decodeStreamScheduled_eq_rfc1952]
  have h123 :
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
        (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) := by
    have hm1 : rfc1952MemberDecoder.decodeOne (vectorMember1 ++ (vectorMember2 ++ vectorMember3)) =
        some (vectorPayload1, vectorMember2 ++ vectorMember3) := by decide +kernel
    have hm2 : rfc1952MemberDecoder.decodeOne (vectorMember2 ++ vectorMember3) =
        some (vectorPayload2, vectorMember3) := by decide +kernel
    have hm3 : rfc1952MemberDecoder.decodeOne (vectorMember3 ++ []) =
        some (vectorPayload3, []) := by decide +kernel
    rw [List.append_assoc,
        decodeAllMembers_cons _ vectorMember1 (vectorMember2 ++ vectorMember3) vectorPayload1 hm1,
        decodeAllMembers_cons _ vectorMember2 vectorMember3 vectorPayload2 hm2,
        show vectorMember3 = vectorMember3 ++ [] by simp,
        decodeAllMembers_cons _ vectorMember3 [] vectorPayload3 hm3,
        decodeAllMembers_nil]
    simp [List.append_assoc]
  have hfake :
      decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
        (inWindowFakeHeaderMember ++ vectorMember1) =
      some (List.replicate 8 65 ++ vectorMember1 ++ vectorPayload1) := by
    have hmA : rfc1952MemberDecoder.decodeOne (inWindowFakeHeaderMember ++ vectorMember1) =
        some (List.replicate 8 65 ++ vectorMember1, vectorMember1) := by decide +kernel
    have hmB : rfc1952MemberDecoder.decodeOne (vectorMember1 ++ []) =
        some (vectorPayload1, []) := by decide +kernel
    rw [decodeAllMembers_cons _ inWindowFakeHeaderMember vectorMember1 _ hmA,
        show vectorMember1 = vectorMember1 ++ [] by simp,
        decodeAllMembers_cons _ vectorMember1 [] vectorPayload1 hmB,
        decodeAllMembers_nil]
    simp
  have hbad1 : decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
      (vectorMember3.set 10 145) = none := by
    have hn : rfc1952MemberDecoder.decodeOne (vectorMember3.set 10 145) = none := by decide +kernel
    cases hb : vectorMember3.set 10 145 with
    | nil =>
        have hpos : (vectorMember3.set 10 145).length ≠ 0 := by decide +kernel
        rw [hb] at hpos; simp at hpos
    | cons b rest =>
        rw [hb] at hn
        rw [decodeAllMembers]
        split
        · rfl
        · rename_i p r hsome; rw [hn] at hsome; cases hsome
  have hbad2 : decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
      (vectorMember1.set 17 0) = none := by
    have hn : rfc1952MemberDecoder.decodeOne (vectorMember1.set 17 0) = none := by decide +kernel
    cases hb : vectorMember1.set 17 0 with
    | nil =>
        have hpos : (vectorMember1.set 17 0).length ≠ 0 := by decide +kernel
        rw [hb] at hpos; simp at hpos
    | cons b rest =>
        rw [hb] at hn
        rw [decodeAllMembers]
        split
        · rfl
        · rename_i p r hsome; rw [hn] at hsome; cases hsome
  have hbad3 : decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
      (vectorMember1 ++ [0]) = none := by
    have hm : rfc1952MemberDecoder.decodeOne (vectorMember1 ++ [0]) =
        some (vectorPayload1, [0]) := by decide +kernel
    have hn : rfc1952MemberDecoder.decodeOne [0] = none := by decide +kernel
    rw [decodeAllMembers_cons _ vectorMember1 [0] vectorPayload1 hm,
        decodeAllMembers]
    split
    · rfl
    · rename_i p r hsome; rw [hn] at hsome; cases hsome
  exact ⟨h123, h123, h123, hfake, hfake, hfake, hbad1, hbad2, hbad3⟩

end Upigz.ScheduledDecode

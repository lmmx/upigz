import Upigz.Composition
import Upigz.BackwardPhi

/-!
# Concrete 4 KiB Checkpoint Encoder and Checked Backward Window Extraction

Implements a concrete stride-parameterized checkpoint encoder mirroring `m3b_ctor`
(specialized at `checkpointStride4K = 4096`), together with Option-valued checkpointed
backward tracing and window extraction:

* `encodeCheckpoints` / `encodeCheckpoints4K`: emits contiguous `OffsetCmd` records and a
  sorted, non-empty list of valid `Checkpoint` entries spaced at most `stride + maxLen - 1`
  output bytes apart (`≤ 4096 + 258 = 4354` bytes for DEFLATE via
  `encodeCheckpoints4K_deflate_gap_bound`).
* `traceBackChecked_take` / `traceBackChecked_checkpoint_jump`: Option-valued analogues of
  `traceBack_take` and `traceBack_checkpoint_jump` preserving the separation between `none`
  (out-of-range or invalid match distance) and `some .bot` (short-history absent slot).
* `traceBackCheckedWithCheckpoints`: resolves a position using `selectCheckpoint`,
  `findCmdFrom`, and `traceBackChecked`, proven exact against `resolve`
  (`traceBackCheckedWithCheckpoints_eq_resolve`), cleanly `none` out of range
  (`traceBackCheckedWithCheckpoints_out_of_range_none`), and `some .bot` on short-history
  absent slots (`traceBackCheckedWithCheckpoints_short_history_bot`).
* `extractWindowViaCheckpoints`: reconstructs `Option (WindowMap n)` over the final `n`
  positions, proven equal to `some (extractWindow out hn)`
  (`extractWindowViaCheckpoints_eq_extractWindow` and `extractWindowViaCheckpoints_4k_sound`).

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.CheckpointEncoder

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.BackwardPhi

/-! ## Concrete Stride-Parameterized Checkpoint Encoder -/

/-- Default 4 KiB checkpoint stride mirroring `m3b_ctor`. -/
abbrev checkpointStride4K : Nat := 4096

/-- An encoded command stream together with its initial output offset and coarse checkpoints. -/
structure CheckpointTable where
  initLen : Nat
  cmds : List OffsetCmd
  checkpoints : List Checkpoint
  deriving Repr, DecidableEq

/-- Emit contiguous `OffsetCmd` entries and checkpoints whenever `nextTarget ≤ outPos`. -/
def encodeCheckpointsAux (stride : Nat) :
    List LZ77Symbol → Nat → Nat → Nat → List OffsetCmd × List Checkpoint
  | [], _, _, _ => ([], [])
  | .endOfBlock :: _, _, _, _ => ([], [])
  | .literal b :: rest, cmdIdx, outPos, nextTarget =>
      let c : OffsetCmd := { outStart := outPos, kind := .lits [b] }
      let (emit, nextTarget') :=
        if nextTarget ≤ outPos then ([{ cmdIdx := cmdIdx, outPos := outPos }], outPos + stride)
        else ([], nextTarget)
      let (cmds, cps) := encodeCheckpointsAux stride rest (cmdIdx + 1) (outPos + 1) nextTarget'
      (c :: cmds, emit ++ cps)
  | .reference len dist :: rest, cmdIdx, outPos, nextTarget =>
      let c : OffsetCmd := { outStart := outPos, kind := .matchCmd len dist }
      let (emit, nextTarget') :=
        if nextTarget ≤ outPos then ([{ cmdIdx := cmdIdx, outPos := outPos }], outPos + stride)
        else ([], nextTarget)
      let (cmds, cps) := encodeCheckpointsAux stride rest (cmdIdx + 1) (outPos + len) nextTarget'
      (c :: cmds, emit ++ cps)

/-- Encode an LZ77 symbol stream with checkpoint stride `stride` starting at output offset
    `initLen`. When the stream produces at least one command, `{ cmdIdx := 0, outPos := initLen }`
    is always emitted first by `encodeCheckpointsAux`; when empty or starting at EOB, a single
    initial checkpoint `{ cmdIdx := 0, outPos := initLen }` is returned. -/
def encodeCheckpoints (stride initLen : Nat) (syms : List LZ77Symbol) : CheckpointTable :=
  let (cmds, cps) := encodeCheckpointsAux stride syms 0 initLen initLen
  let cps' :=
    match cps with
    | [] => [{ cmdIdx := 0, outPos := initLen }]
    | _ => cps
  { initLen := initLen, cmds := cmds, checkpoints := cps' }

/-- Concrete 4 KiB checkpoint encoder (`stride = 4096`). -/
def encodeCheckpoints4K (initLen : Nat) (syms : List LZ77Symbol) : CheckpointTable :=
  encodeCheckpoints checkpointStride4K initLen syms

/-! ## Option-Valued Checkpointed Lookup and Window Extraction -/

/-- Checkpointed backward `Φ_k` lookup using `Option (WindowSym n)` to separate errors (`none`)
    from legitimate short-history absent slots (`some .bot`). -/
def traceBackCheckedWithCheckpoints {n : Nat} (init : List (WindowSym n))
    (tbl : CheckpointTable) (pos : Nat) : Option (WindowSym n) :=
  if pos < init.length then
    some init[pos]!
  else
    let cp := selectCheckpoint init.length tbl.checkpoints pos
    match findCmdFrom tbl.cmds cp.cmdIdx pos with
    | some j => traceBackChecked init (tbl.cmds.take (j + 1)) pos
    | none => none

/-- Reconstruct the final `n`-slot `WindowMap` at output length `totalLen` via checkpointed
    backward lookup. -/
def extractWindowViaCheckpoints {n : Nat} (init : List (WindowSym n))
    (tbl : CheckpointTable) (totalLen : Nat) : Option (WindowMap n) :=
  if n ≤ totalLen then
    ((List.ofFn fun (j : Fin n) =>
      traceBackCheckedWithCheckpoints init tbl (totalLen - n + j.val)).mapM _root_.id).bind
      fun syms =>
        if hlen : syms.length = n then
          some (WindowMap.mk fun j => syms[j.val]'(hlen.symm ▸ j.isLt))
        else
          none
  else
    none

/-! ## Encoder Structural Properties -/

private theorem encodeCheckpointsAux_cmds_eq (stride : Nat) :
    ∀ (syms : List LZ77Symbol) (cmdIdx outPos nextTarget : Nat),
      (encodeCheckpointsAux stride syms cmdIdx outPos nextTarget).1 =
        offsetCmdsOfSyms outPos syms
  | [], _, _, _ => rfl
  | .endOfBlock :: _, _, _, _ => rfl
  | .literal b :: rest, cmdIdx, outPos, nextTarget => by
      simp only [encodeCheckpointsAux, offsetCmdsOfSyms]
      congr 1
      split <;> exact encodeCheckpointsAux_cmds_eq stride rest (cmdIdx + 1) (outPos + 1) _
  | .reference len dist :: rest, cmdIdx, outPos, nextTarget => by
      simp only [encodeCheckpointsAux, offsetCmdsOfSyms]
      congr 1
      split <;> exact encodeCheckpointsAux_cmds_eq stride rest (cmdIdx + 1) (outPos + len) _

/-- The encoded command list equals `offsetCmdsOfSyms initLen syms`. -/
theorem encodeCheckpoints_cmds_eq (stride initLen : Nat) (syms : List LZ77Symbol) :
    (encodeCheckpoints stride initLen syms).cmds = offsetCmdsOfSyms initLen syms :=
  encodeCheckpointsAux_cmds_eq stride syms 0 initLen initLen

private theorem outEnd_append_local :
    ∀ (cursor : Nat) (a b : List OffsetCmd),
      outEnd cursor (a ++ b) = outEnd (outEnd cursor a) b
  | _, [], _ => rfl
  | cursor, c :: cs, b => outEnd_append_local (cursor + c.outLen) cs b

private theorem outEnd_ge_local : ∀ (cursor : Nat) (cmds : List OffsetCmd),
    cursor ≤ outEnd cursor cmds
  | cursor, [] => Nat.le_refl cursor
  | cursor, c :: rest =>
      Nat.le_trans (Nat.le_add_right _ _) (outEnd_ge_local (cursor + c.outLen) rest)

private theorem validCmds_split_local :
    ∀ (cursor : Nat) (a b : List OffsetCmd),
      validCmds cursor (a ++ b) →
      validCmds cursor a ∧ validCmds (outEnd cursor a) b
  | _, [], _, h => ⟨trivial, h⟩
  | cursor, x :: xs, b, ⟨h1, h2, h3⟩ => by
      obtain ⟨ha, hb⟩ := validCmds_split_local (cursor + x.outLen) xs b h3
      exact ⟨⟨h1, h2, ha⟩, hb⟩

private theorem validCmds_drop_outStart_ge_local :
    ∀ (cursor : Nat) (cmds : List OffsetCmd),
      validCmds cursor cmds → ∀ c ∈ cmds, cursor ≤ c.outStart
  | _, [], _, _, h => nomatch h
  | cursor, x :: xs, ⟨hstart, _, hrest⟩, c, hc => by
      rcases List.mem_cons.mp hc with rfl | hmem
      · omega
      · have := validCmds_drop_outStart_ge_local (cursor + x.outLen) xs hrest c hmem; omega

private theorem encodeCheckpointsAux_valid (stride initLen : Nat) :
    ∀ (syms : List LZ77Symbol) (pre : List OffsetCmd) (nextTarget : Nat),
      let res := encodeCheckpointsAux stride syms pre.length (outEnd initLen pre) nextTarget
      ∀ cp ∈ res.2, cp.validFor initLen (pre ++ res.1)
  | [], _, _, _, h => nomatch h
  | .endOfBlock :: _, _, _, _, h => nomatch h
  | .literal b :: rest, pre, nextTarget, cp, hcp => by
      let c : OffsetCmd := { outStart := outEnd initLen pre, kind := .lits [b] }
      have hlen_pre : (pre ++ [c]).length = pre.length + 1 := by simp
      have hend_pre : outEnd initLen (pre ++ [c]) = outEnd initLen pre + 1 := by
        rw [outEnd_append_local]; simp [outEnd, c, OffsetCmd.outLen]
      simp only [encodeCheckpointsAux] at hcp ⊢
      by_cases hcond : nextTarget ≤ outEnd initLen pre
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append, List.mem_cons] at hcp ⊢
        rcases hcp with rfl | hmem
        · refine ⟨by simp, ?_⟩
          have htake : (pre ++ c :: (encodeCheckpointsAux stride rest (pre.length + 1)
              (outEnd initLen pre + 1) (outEnd initLen pre + stride)).1).take pre.length = pre := by
            rw [List.take_append_of_le_length (Nat.le_refl _), List.take_length]
          rw [htake]
        · have ih := encodeCheckpointsAux_valid stride initLen rest (pre ++ [c])
            (outEnd initLen pre + stride) cp
          rw [hlen_pre, hend_pre] at ih
          simpa [c, List.append_assoc] using ih hmem
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp ⊢
        have ih := encodeCheckpointsAux_valid stride initLen rest (pre ++ [c]) nextTarget cp
        rw [hlen_pre, hend_pre] at ih
        simpa [c, List.append_assoc] using ih hcp
  | .reference len dist :: rest, pre, nextTarget, cp, hcp => by
      let c : OffsetCmd := { outStart := outEnd initLen pre, kind := .matchCmd len dist }
      have hlen_pre : (pre ++ [c]).length = pre.length + 1 := by simp
      have hend_pre : outEnd initLen (pre ++ [c]) = outEnd initLen pre + len := by
        rw [outEnd_append_local]; simp [outEnd, c, OffsetCmd.outLen]
      simp only [encodeCheckpointsAux] at hcp ⊢
      by_cases hcond : nextTarget ≤ outEnd initLen pre
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append, List.mem_cons] at hcp ⊢
        rcases hcp with rfl | hmem
        · refine ⟨by simp, ?_⟩
          have htake : (pre ++ c :: (encodeCheckpointsAux stride rest (pre.length + 1)
              (outEnd initLen pre + len) (outEnd initLen pre + stride)).1).take pre.length = pre := by
            rw [List.take_append_of_le_length (Nat.le_refl _), List.take_length]
          rw [htake]
        · have ih := encodeCheckpointsAux_valid stride initLen rest (pre ++ [c])
            (outEnd initLen pre + stride) cp
          rw [hlen_pre, hend_pre] at ih
          simpa [c, List.append_assoc] using ih hmem
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp ⊢
        have ih := encodeCheckpointsAux_valid stride initLen rest (pre ++ [c]) nextTarget cp
        rw [hlen_pre, hend_pre] at ih
        simpa [c, List.append_assoc] using ih hcp

/-- Every checkpoint emitted by `encodeCheckpoints` is valid for `offsetCmdsOfSyms initLen syms`. -/
theorem encodeCheckpoints_all_valid (stride initLen : Nat) (syms : List LZ77Symbol) :
    ∀ cp ∈ (encodeCheckpoints stride initLen syms).checkpoints,
      cp.validFor initLen (offsetCmdsOfSyms initLen syms) := by
  intro cp hcp
  unfold encodeCheckpoints at hcp
  rw [← encodeCheckpointsAux_cmds_eq stride syms 0 initLen initLen]
  cases hcps : (encodeCheckpointsAux stride syms 0 initLen initLen).2 with
  | nil =>
      simp only [hcps, List.mem_singleton] at hcp
      subst hcp
      exact ⟨Nat.zero_le _, rfl⟩
  | cons hd tl =>
      simp only [hcps] at hcp
      have hv := encodeCheckpointsAux_valid stride initLen syms [] initLen cp
      simp only [List.length_nil, outEnd, List.nil_append] at hv
      exact hv (hcps ▸ hcp)

/-- The checkpoint list produced by `encodeCheckpoints` is always non-empty. -/
theorem encodeCheckpoints_checkpoints_nonempty (stride initLen : Nat) (syms : List LZ77Symbol) :
    (encodeCheckpoints stride initLen syms).checkpoints ≠ [] := by
  unfold encodeCheckpoints
  cases hcps : (encodeCheckpointsAux stride syms 0 initLen initLen).2 <;> simp [hcps]

private theorem encodeCheckpointsAux_mem_bounds (stride : Nat) :
    ∀ (syms : List LZ77Symbol) (cmdIdx outPos nextTarget : Nat) (cp : Checkpoint),
      cp ∈ (encodeCheckpointsAux stride syms cmdIdx outPos nextTarget).2 →
      cmdIdx ≤ cp.cmdIdx ∧ outPos ≤ cp.outPos ∧
      (nextTarget ≤ outPos → outPos ≤ cp.outPos) ∧
      (outPos < nextTarget → nextTarget ≤ cp.outPos)
  | [], _, _, _, _, h => nomatch h
  | .endOfBlock :: _, _, _, _, _, h => nomatch h
  | .literal _ :: rest, cmdIdx, outPos, nextTarget, cp, hcp => by
      simp only [encodeCheckpointsAux] at hcp
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append, List.mem_cons] at hcp
        rcases hcp with rfl | hmem
        · exact ⟨Nat.le_refl _, Nat.le_refl _, fun _ => Nat.le_refl _, fun h => by omega⟩
        · obtain ⟨h1, h2, _, _⟩ :=
            encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + 1)
              (outPos + stride) cp hmem
          exact ⟨by omega, by omega, fun _ => by omega, fun h => by omega⟩
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp
        obtain ⟨h1, h2, _, h4⟩ :=
          encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + 1)
            nextTarget cp hcp
        have hnt : nextTarget ≤ cp.outPos := by
          by_cases hlt : outPos + 1 < nextTarget
          · exact h4 hlt
          · omega
        exact ⟨by omega, by omega, fun h => absurd h hcond, fun _ => hnt⟩
  | .reference len _ :: rest, cmdIdx, outPos, nextTarget, cp, hcp => by
      simp only [encodeCheckpointsAux] at hcp
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append, List.mem_cons] at hcp
        rcases hcp with rfl | hmem
        · exact ⟨Nat.le_refl _, Nat.le_refl _, fun _ => Nat.le_refl _, fun h => by omega⟩
        · obtain ⟨h1, h2, _, _⟩ :=
            encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + len)
              (outPos + stride) cp hmem
          exact ⟨by omega, by omega, fun _ => by omega, fun h => by omega⟩
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp
        obtain ⟨h1, h2, _, h4⟩ :=
          encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + len)
            nextTarget cp hcp
        have hnt : nextTarget ≤ cp.outPos := by
          by_cases hlt : outPos + len < nextTarget
          · exact h4 hlt
          · omega
        exact ⟨by omega, by omega, fun h => absurd h hcond, fun _ => hnt⟩

private theorem encodeCheckpointsAux_mem_nextTarget_le (stride : Nat) :
    ∀ (syms : List LZ77Symbol) (cmdIdx outPos nextTarget : Nat) (cp : Checkpoint),
      cp ∈ (encodeCheckpointsAux stride syms cmdIdx outPos nextTarget).2 →
      nextTarget ≤ outPos ∨ nextTarget ≤ cp.outPos
  | [], _, _, _, _, h => nomatch h
  | .endOfBlock :: _, _, _, _, _, h => nomatch h
  | .literal _ :: rest, cmdIdx, outPos, nextTarget, cp, hcp => by
      simp only [encodeCheckpointsAux] at hcp
      by_cases hcond : nextTarget ≤ outPos
      · exact Or.inl hcond
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp
        rcases encodeCheckpointsAux_mem_nextTarget_le stride rest (cmdIdx + 1) (outPos + 1)
            nextTarget cp hcp with hle | hle
        · have := (encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + 1)
            nextTarget cp hcp).2.1
          exact Or.inr (Nat.le_trans hle this)
        · exact Or.inr hle
  | .reference len _ :: rest, cmdIdx, outPos, nextTarget, cp, hcp => by
      simp only [encodeCheckpointsAux] at hcp
      by_cases hcond : nextTarget ≤ outPos
      · exact Or.inl hcond
      · simp only [hcond, ↓reduceIte, List.nil_append] at hcp
        rcases encodeCheckpointsAux_mem_nextTarget_le stride rest (cmdIdx + 1) (outPos + len)
            nextTarget cp hcp with hle | hle
        · have := (encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + len)
            nextTarget cp hcp).2.1
          exact Or.inr (Nat.le_trans hle this)
        · exact Or.inr hle

private theorem encodeCheckpointsAux_pairwise (stride : Nat) :
    ∀ (syms : List LZ77Symbol) (cmdIdx outPos nextTarget : Nat),
      let cps := (encodeCheckpointsAux stride syms cmdIdx outPos nextTarget).2
      cps.Pairwise (fun a b => a.cmdIdx < b.cmdIdx ∧ a.outPos ≤ b.outPos ∧
        (0 < stride → a.outPos < b.outPos))
  | [], _, _, _ => List.Pairwise.nil
  | .endOfBlock :: _, _, _, _ => List.Pairwise.nil
  | .literal _ :: rest, cmdIdx, outPos, nextTarget => by
      simp only [encodeCheckpointsAux]
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append]
        refine List.pairwise_cons.mpr ⟨?_, encodeCheckpointsAux_pairwise stride rest
          (cmdIdx + 1) (outPos + 1) (outPos + stride)⟩
        intro cp hcp
        obtain ⟨hcmd, hout, _, _⟩ :=
          encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + 1)
            (outPos + stride) cp hcp
        refine ⟨by dsimp only; omega, by dsimp only; omega, fun hstride => ?_⟩
        rcases encodeCheckpointsAux_mem_nextTarget_le stride rest (cmdIdx + 1) (outPos + 1)
            (outPos + stride) cp hcp with hle | hle
        · dsimp only; omega
        · dsimp only; omega
      · simp only [hcond, ↓reduceIte, List.nil_append]
        exact encodeCheckpointsAux_pairwise stride rest (cmdIdx + 1) (outPos + 1) nextTarget
  | .reference len _ :: rest, cmdIdx, outPos, nextTarget => by
      simp only [encodeCheckpointsAux]
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append]
        refine List.pairwise_cons.mpr ⟨?_, encodeCheckpointsAux_pairwise stride rest
          (cmdIdx + 1) (outPos + len) (outPos + stride)⟩
        intro cp hcp
        obtain ⟨hcmd, hout, _, _⟩ :=
          encodeCheckpointsAux_mem_bounds stride rest (cmdIdx + 1) (outPos + len)
            (outPos + stride) cp hcp
        refine ⟨by dsimp only; omega, by dsimp only; omega, fun hstride => ?_⟩
        rcases encodeCheckpointsAux_mem_nextTarget_le stride rest (cmdIdx + 1) (outPos + len)
            (outPos + stride) cp hcp with hle | hle
        · dsimp only; omega
        · dsimp only; omega
      · simp only [hcond, ↓reduceIte, List.nil_append]
        exact encodeCheckpointsAux_pairwise stride rest (cmdIdx + 1) (outPos + len) nextTarget

/-- Checkpoints emitted by `encodeCheckpoints` are strictly increasing in `cmdIdx`,
    non-decreasing in `outPos`, and strictly increasing in `outPos` whenever `0 < stride`. -/
theorem encodeCheckpoints_sorted (stride initLen : Nat) (syms : List LZ77Symbol) :
    let cps := (encodeCheckpoints stride initLen syms).checkpoints
    cps.Pairwise (fun a b => a.cmdIdx < b.cmdIdx) ∧
    cps.Pairwise (fun a b => a.outPos ≤ b.outPos) ∧
    (0 < stride → cps.Pairwise (fun a b => a.outPos < b.outPos)) := by
  have hp : (encodeCheckpoints stride initLen syms).checkpoints.Pairwise
      (fun a b => a.cmdIdx < b.cmdIdx ∧ a.outPos ≤ b.outPos ∧
        (0 < stride → a.outPos < b.outPos)) := by
    unfold encodeCheckpoints
    have h := encodeCheckpointsAux_pairwise stride syms 0 initLen initLen
    cases hcps : (encodeCheckpointsAux stride syms 0 initLen initLen).2 with
    | nil => simp [hcps]
    | cons hd tl =>
        rw [hcps] at h
        simpa [hcps] using h
  exact ⟨hp.imp (fun h => h.1),
         hp.imp (fun h => h.2.1),
         fun hstride => hp.imp (fun h => h.2.2 hstride)⟩

/-! ## Gap Bound Proofs (4 KiB + 258 = 4354 Bytes for DEFLATE) -/

private theorem encodeCheckpointsAux_gap_inv (stride maxLen : Nat)
    (hstride : 0 < stride) (hmax : 1 ≤ maxLen) :
    ∀ (syms : List LZ77Symbol) (cmdIdx outPos nextTarget : Nat) (prev : Checkpoint),
      (∀ len dist, .reference len dist ∈ syms → len ≤ maxLen) →
      prev.outPos ≤ outPos →
      nextTarget = prev.outPos + stride →
      outPos ≤ prev.outPos + stride + maxLen - 1 →
      let res := encodeCheckpointsAux stride syms cmdIdx outPos nextTarget
      (prev :: res.2).IsChain (fun a b => b.outPos - a.outPos ≤ stride + maxLen - 1) ∧
      outEnd outPos res.1 - ((prev :: res.2).getLast (List.cons_ne_nil _ _)).outPos ≤
        stride + maxLen - 1
  | [], _, _, _, prev, _, hle, _, hub => by
      simp only [encodeCheckpointsAux, outEnd, List.getLast_singleton]
      exact ⟨by simp, by omega⟩
  | .endOfBlock :: _, _, _, _, prev, _, hle, _, hub => by
      simp only [encodeCheckpointsAux, outEnd, List.getLast_singleton]
      exact ⟨by simp, by omega⟩
  | .literal b :: rest, cmdIdx, outPos, nextTarget, prev, hlen, hle, hnt, hub => by
      have hrest_len : ∀ l d, .reference l d ∈ rest → l ≤ maxLen :=
        fun l d hm => hlen l d (List.mem_cons_of_mem _ hm)
      simp only [encodeCheckpointsAux, outEnd, OffsetCmd.outLen, List.length_singleton]
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append]
        have ⟨hchain, hlast⟩ :=
          encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest (cmdIdx + 1) (outPos + 1)
            (outPos + stride) { cmdIdx := cmdIdx, outPos := outPos } hrest_len
            (by dsimp only; omega) rfl (by dsimp only; omega)
        refine ⟨List.isChain_cons_cons.mpr ⟨by dsimp only; omega, hchain⟩, ?_⟩
        simpa [List.getLast_cons (List.cons_ne_nil _ _)] using hlast
      · simp only [hcond, ↓reduceIte, List.nil_append]
        exact encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest (cmdIdx + 1) (outPos + 1)
          nextTarget prev hrest_len (by omega) hnt (by omega)
  | .reference len dist :: rest, cmdIdx, outPos, nextTarget, prev, hlen, hle, hnt, hub => by
      have hlen_self : len ≤ maxLen := hlen len dist List.mem_cons_self
      have hrest_len : ∀ l d, .reference l d ∈ rest → l ≤ maxLen :=
        fun l d hm => hlen l d (List.mem_cons_of_mem _ hm)
      simp only [encodeCheckpointsAux, outEnd, OffsetCmd.outLen]
      by_cases hcond : nextTarget ≤ outPos
      · simp only [hcond, ↓reduceIte, List.cons_append, List.nil_append]
        have ⟨hchain, hlast⟩ :=
          encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest (cmdIdx + 1) (outPos + len)
            (outPos + stride) { cmdIdx := cmdIdx, outPos := outPos } hrest_len
            (by dsimp only; omega) rfl (by dsimp only; omega)
        refine ⟨List.isChain_cons_cons.mpr ⟨by dsimp only; omega, hchain⟩, ?_⟩
        simpa [List.getLast_cons (List.cons_ne_nil _ _)] using hlast
      · simp only [hcond, ↓reduceIte, List.nil_append]
        exact encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest (cmdIdx + 1) (outPos + len)
          nextTarget prev hrest_len (by omega) hnt (by omega)

/-- **Checkpoint gap bound.** When `0 < stride`, `1 ≤ maxLen`, and every back-reference has
    length `≤ maxLen`, every consecutive pair of checkpoints and the final checkpoint to
    `outEnd` are separated by at most `stride + maxLen` output bytes (tightly
    `stride + maxLen - 1`). -/
theorem encodeCheckpoints_gap_bound (stride maxLen initLen : Nat) (syms : List LZ77Symbol)
    (hstride : 0 < stride) (hmax : 1 ≤ maxLen)
    (hlen : ∀ len dist, .reference len dist ∈ syms → len ≤ maxLen) :
    let tbl := encodeCheckpoints stride initLen syms
    let hne : tbl.checkpoints ≠ [] := encodeCheckpoints_checkpoints_nonempty stride initLen syms
    tbl.checkpoints.IsChain (fun cp₁ cp₂ => cp₂.outPos - cp₁.outPos ≤ stride + maxLen) ∧
    outEnd initLen tbl.cmds - (tbl.checkpoints.getLast hne).outPos ≤ stride + maxLen := by
  have htight :
      let tbl := encodeCheckpoints stride initLen syms
      let hne : tbl.checkpoints ≠ [] := encodeCheckpoints_checkpoints_nonempty stride initLen syms
      tbl.checkpoints.IsChain (fun cp₁ cp₂ => cp₂.outPos - cp₁.outPos ≤ stride + maxLen - 1) ∧
      outEnd initLen tbl.cmds - (tbl.checkpoints.getLast hne).outPos ≤ stride + maxLen - 1 := by
    cases syms with
    | nil =>
        simp [encodeCheckpoints, encodeCheckpointsAux, outEnd]
    | cons s rest =>
        cases s with
        | endOfBlock =>
            simp [encodeCheckpoints, encodeCheckpointsAux, outEnd]
        | literal b =>
            have hrest_len : ∀ l d, .reference l d ∈ rest → l ≤ maxLen :=
              fun l d hm => hlen l d (List.mem_cons_of_mem _ hm)
            have hinv := encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest 1
              (initLen + 1) (initLen + stride) { cmdIdx := 0, outPos := initLen } hrest_len
              (by dsimp only; omega) rfl (by dsimp only; omega)
            simpa [encodeCheckpoints, encodeCheckpointsAux, outEnd, OffsetCmd.outLen] using hinv
        | reference len dist =>
            have hlen_self : len ≤ maxLen := hlen len dist List.mem_cons_self
            have hrest_len : ∀ l d, .reference l d ∈ rest → l ≤ maxLen :=
              fun l d hm => hlen l d (List.mem_cons_of_mem _ hm)
            have hinv := encodeCheckpointsAux_gap_inv stride maxLen hstride hmax rest 1
              (initLen + len) (initLen + stride) { cmdIdx := 0, outPos := initLen } hrest_len
              (by dsimp only; omega) rfl (by dsimp only; omega)
            simpa [encodeCheckpoints, encodeCheckpointsAux, outEnd, OffsetCmd.outLen] using hinv
  refine ⟨htight.1.imp (fun _ _ h => Nat.le_trans h (Nat.sub_le _ _)),
          Nat.le_trans htight.2 (Nat.sub_le _ _)⟩

/-- **Concrete DEFLATE 4 KiB checkpoint gap bound (`4096 + 258 = 4354` bytes).** -/
theorem encodeCheckpoints4K_deflate_gap_bound (initLen : Nat) (syms : List LZ77Symbol)
    (hlen : ∀ len dist, .reference len dist ∈ syms → len ≤ 258) :
    let tbl := encodeCheckpoints4K initLen syms
    let hne : tbl.checkpoints ≠ [] :=
      encodeCheckpoints_checkpoints_nonempty checkpointStride4K initLen syms
    tbl.checkpoints.IsChain (fun cp₁ cp₂ => cp₂.outPos - cp₁.outPos ≤ 4354) ∧
    outEnd initLen tbl.cmds - (tbl.checkpoints.getLast hne).outPos ≤ 4354 :=
  encodeCheckpoints_gap_bound checkpointStride4K 258 initLen syms (by decide) (by omega) hlen

/-! ## Option-Valued Prefix Truncation and Checkpoint Jump Soundness -/

private theorem traceBackChecked_skip_after_local {n : Nat} (init : List (WindowSym n))
    (before after : List OffsetCmd) (pos : Nat)
    (hafter : ∀ c ∈ after, pos < c.outStart) :
    traceBackChecked init (before ++ after) pos = traceBackChecked init before pos := by
  unfold traceBackChecked; rw [List.reverse_append]
  have hrev : ∀ c ∈ after.reverse, pos < c.outStart :=
    fun c hc => hafter c (List.mem_reverse.mp hc)
  generalize after.reverse = rAfter at hrev
  induction rAfter with
  | nil => simp
  | cons c cs ih =>
      simp only [List.cons_append, traceBackCheckedRev, hrev c List.mem_cons_self, ↓reduceIte]
      exact ih (fun c' hc' => hrev c' (List.mem_cons_of_mem _ hc'))

/-- **Option-valued prefix-truncation invariance (`traceBackChecked_take`).** -/
theorem traceBackChecked_take {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (k pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcover : pos < outEnd init.length (cmds.take k)) :
    traceBackChecked init cmds pos = traceBackChecked init (cmds.take k) pos := by
  have hsplit := (List.take_append_drop k cmds).symm
  rw [show traceBackChecked init cmds pos = traceBackChecked init (cmds.take k ++ cmds.drop k) pos
        from congrArg (fun l => traceBackChecked init l pos) hsplit]
  apply traceBackChecked_skip_after_local
  have hdrop_val := (validCmds_split_local init.length (cmds.take k) (cmds.drop k)
    (hsplit ▸ hvalid)).2
  intro c hc
  exact Nat.lt_of_lt_of_le hcover (validCmds_drop_outStart_ge_local _ _ hdrop_val c hc)

/-- **Option-valued checkpoint jump soundness (`traceBackChecked_checkpoint_jump`).** -/
theorem traceBackChecked_checkpoint_jump {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cp : Checkpoint) (j pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcp : cp.validFor init.length cmds)
    (hge : cp.outPos ≤ pos)
    (hfind : findCmdFrom cmds cp.cmdIdx pos = some j) :
    cp.cmdIdx ≤ j ∧ j < cmds.length ∧
    traceBackChecked init cmds pos = traceBackChecked init (cmds.take (j + 1)) pos := by
  obtain ⟨hge_j, hlt_j, _, _, hcov⟩ :=
    findCmdFrom_sound init.length cmds cp j pos hvalid hcp hge hfind
  exact ⟨hge_j, hlt_j, traceBackChecked_take init cmds (j + 1) pos hvalid hcov⟩

/-! ## End-to-End Checkpointed Resolution and Window Extraction -/

/-- Exactness of `traceBackCheckedWithCheckpoints` against `execForward` for any valid table. -/
theorem traceBackCheckedWithCheckpoints_eq_forward {n : Nat} (init : List (WindowSym n))
    (tbl : CheckpointTable) (out : List (WindowSym n)) (pos : Nat)
    (hvalid : validCmds init.length tbl.cmds)
    (hcps : ∀ cp ∈ tbl.checkpoints, cp.validFor init.length tbl.cmds)
    (hex : execForward tbl.cmds init = some out)
    (hpos : pos < out.length) :
    traceBackCheckedWithCheckpoints init tbl pos = some out[pos]! := by
  unfold traceBackCheckedWithCheckpoints
  by_cases hinit : pos < init.length
  · simp only [hinit, ↓reduceIte]
    rw [execForward_getElem_lt tbl.cmds init out hex pos hinit]
  · simp only [hinit, ↓reduceIte]
    have hpos_ge : init.length ≤ pos := Nat.le_of_not_lt hinit
    let cp := selectCheckpoint init.length tbl.checkpoints pos
    obtain ⟨hcp_val, hcp_le⟩ := selectCheckpoint_valid init.length tbl.cmds tbl.checkpoints pos hcps
    have hge : cp.outPos ≤ pos := hcp_le hpos_ge
    obtain ⟨out', hex', hlen_out⟩ := execForward_length tbl.cmds init hvalid
    rw [hex, Option.some.injEq] at hex'; subst hex'
    have hlt_end : pos < outEnd init.length tbl.cmds := by omega
    obtain ⟨j, hfind, _, _, _, _, _⟩ :=
      findCmdFrom_spec init.length tbl.cmds cp pos hvalid hcp_val hge hlt_end
    rw [hfind]
    obtain ⟨_, _, hjump⟩ :=
      traceBackChecked_checkpoint_jump init tbl.cmds cp j pos hvalid hcp_val hge hfind
    exact hjump.symm.trans (traceBackChecked_eq_forward init tbl.cmds hvalid out hex pos hpos)

/-- **Exactness of `traceBackCheckedWithCheckpoints` against `Upigz.Speculative.resolve`.** -/
theorem traceBackCheckedWithCheckpoints_eq_resolve {n : Nat} (stride : Nat)
    (init : List (WindowSym n)) (hlen : init.length = n) (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n)) (hres : resolve (liftSyms n syms) init = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBackCheckedWithCheckpoints init (encodeCheckpoints stride n syms) pos = some out[pos]! := by
  have hcmds : (encodeCheckpoints stride n syms).cmds = offsetCmdsOfSyms n syms :=
    encodeCheckpoints_cmds_eq stride n syms
  have hvalid : validCmds init.length (encodeCheckpoints stride n syms).cmds := by
    rw [hlen, hcmds]; exact validCmds_offsetCmdsOfSyms n syms hdist
  have hcps : ∀ cp ∈ (encodeCheckpoints stride n syms).checkpoints,
      cp.validFor init.length (encodeCheckpoints stride n syms).cmds := by
    rw [hlen, hcmds]; exact encodeCheckpoints_all_valid stride n syms
  have hex : execForward (encodeCheckpoints stride n syms).cmds init = some out := by
    rw [hcmds]
    have h := execForward_offsetCmdsOfSyms (n := n) syms init
    rwa [hlen, hres] at h
  exact traceBackCheckedWithCheckpoints_eq_forward init (encodeCheckpoints stride n syms) out pos
    hvalid hcps hex hpos

private theorem outEnd_take_le :
    ∀ (cursor : Nat) (cmds : List OffsetCmd) (k : Nat),
      outEnd cursor (cmds.take k) ≤ outEnd cursor cmds
  | cursor, cmds, k => by
      have hsplit : cmds = cmds.take k ++ cmds.drop k := (List.take_append_drop k cmds).symm
      conv_rhs => rw [hsplit, outEnd_append_local]
      exact outEnd_ge_local _ _

/-- **Out-of-range positions cleanly return `none`** through the checkpointed lookup pipeline. -/
theorem traceBackCheckedWithCheckpoints_out_of_range_none {n : Nat}
    (init : List (WindowSym n)) (tbl : CheckpointTable) (pos : Nat)
    (hvalid : validCmds init.length tbl.cmds)
    (hcps : ∀ cp ∈ tbl.checkpoints, cp.validFor init.length tbl.cmds)
    (hoob : outEnd init.length tbl.cmds ≤ pos) :
    traceBackCheckedWithCheckpoints init tbl pos = none := by
  have hinit_le : init.length ≤ outEnd init.length tbl.cmds := outEnd_ge_local init.length tbl.cmds
  have hnot : ¬ pos < init.length := by omega
  unfold traceBackCheckedWithCheckpoints
  simp only [hnot, ↓reduceIte]
  let cp := selectCheckpoint init.length tbl.checkpoints pos
  obtain ⟨hcp_val, hcp_le⟩ := selectCheckpoint_valid init.length tbl.cmds tbl.checkpoints pos hcps
  have hge : cp.outPos ≤ pos := hcp_le (by omega)
  cases hfind : findCmdFrom tbl.cmds cp.cmdIdx pos with
  | none => rfl
  | some j =>
      exfalso
      obtain ⟨_, _, _, _, hcov⟩ :=
        findCmdFrom_sound init.length tbl.cmds cp j pos hvalid hcp_val hge hfind
      have hle := outEnd_take_le init.length tbl.cmds (j + 1)
      omega

/-- **Short-history absent slots cleanly return `some .bot`** (`some .bot ≠ none`) through
    the full checkpointed lookup pipeline. -/
theorem traceBackCheckedWithCheckpoints_short_history_bot {n k : Nat} (hk : k ≤ n)
    (tbl : CheckpointTable) (pos : Nat) (hpos : pos < n - k) :
    traceBackCheckedWithCheckpoints (shortInitWindow n k hk) tbl pos = some .bot := by
  have hlen : (shortInitWindow n k hk).length = n := shortInitWindow_length n k hk
  have hlt : pos < (shortInitWindow n k hk).length := by omega
  unfold traceBackCheckedWithCheckpoints
  simp only [hlt, ↓reduceIte, Option.some.injEq]
  unfold shortInitWindow
  rw [getElem!_pos _ pos (by simp; omega), List.getElem_append_left (by simp [hpos])]
  simp

private theorem mapM_id_map_some {α : Type} :
    ∀ (xs : List α), (xs.map some).mapM _root_.id = some xs
  | [] => rfl
  | x :: xs => by
      rw [List.map_cons, List.mapM_cons]
      change (some x).bind (fun a => ((xs.map some).mapM _root_.id).bind (fun as => some (a :: as)))
        = some (x :: xs)
      rw [mapM_id_map_some xs]
      rfl

/-- **Exactness of `extractWindowViaCheckpoints` against `extractWindow`.** -/
theorem extractWindowViaCheckpoints_eq_extractWindow {n : Nat} (stride : Nat)
    (init : List (WindowSym n)) (hlen : init.length = n) (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n)) (hres : resolve (liftSyms n syms) init = some out)
    (hn : n ≤ out.length) :
    extractWindowViaCheckpoints init (encodeCheckpoints stride n syms) out.length =
      some (extractWindow out hn) := by
  unfold extractWindowViaCheckpoints
  simp only [hn, ↓reduceIte]
  have hlist :
      (List.ofFn fun (j : Fin n) =>
        traceBackCheckedWithCheckpoints init (encodeCheckpoints stride n syms)
          (out.length - n + j.val)) =
      (List.ofFn (extractWindow out hn).slot).map some := by
    apply List.ext_getElem (by simp)
    intro i h1 h2
    simp only [List.getElem_ofFn, List.getElem_map]
    have hpos : out.length - n + i < out.length := by
      simp only [List.length_ofFn] at h1; omega
    rw [traceBackCheckedWithCheckpoints_eq_resolve stride init hlen syms hdist out hres _ hpos,
      getElem!_pos out _ hpos]
    rfl
  rw [hlist, mapM_id_map_some]
  simp only [Option.bind_some, List.length_ofFn, ↓reduceDIte, Option.some.injEq]
  ext j
  simp [List.getElem_ofFn]

/-- **Concrete 4 KiB window extraction soundness corollary (`encodeCheckpoints4K`).** -/
theorem extractWindowViaCheckpoints_4k_sound {n : Nat}
    (init : List (WindowSym n)) (hlen : init.length = n) (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n)) (hres : resolve (liftSyms n syms) init = some out)
    (hn : n ≤ out.length) :
    extractWindowViaCheckpoints init (encodeCheckpoints4K n syms) out.length =
      some (extractWindow out hn) :=
  extractWindowViaCheckpoints_eq_extractWindow checkpointStride4K init hlen syms hdist out hres hn

end Upigz.CheckpointEncoder

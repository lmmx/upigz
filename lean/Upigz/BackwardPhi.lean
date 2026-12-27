import Mathlib.Data.List.Induction
import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.Composition

/-!
# Demand-driven backward `Φ_k` resolution (M3b / M3c)

Models demand-driven backward resolution over offset-indexed LZ77 commands and coarse
checkpoint tables `(cmdIdx, outPos)`:
* `remap_match_lt`: every valid match remap strictly decreases `pos`.
* `traceBack_eq_forward` / `traceBack_phi_eq_extractWindow`: exactness against forward
  execution and `extractWindow`.
* `traceBack_eq_resolve` / `traceBack_short_history`: unified corollaries of
  `traceBack_eq_resolve_init`.
* `traceBack_skip_after` / `traceBack_jump_before_checkpoint` / `traceBack_checkpoint_jump`:
  unified corollaries of `traceBack_take`; `findCmdFrom`, `selectCheckpoint`, and
  `traceBack_via_checkpoint_search` discharge the reachability hypotheses end-to-end.
* `traceBackChecked` separates out-of-range and invalid-distance errors (`none`) from
  legitimate short-history absent slots (`some .bot`), projecting back via
  `traceBackChecked_getD_eq_traceBack`.

Uses Mathlib's `List.reverseRecOn` (replacing bespoke `list_rev_ind`) and shared helpers from
`Upigz.Speculative`. All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.BackwardPhi

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition

/-! ## Offset-indexed commands -/

/-- Payload of a single output-producing LZ77 command. -/
inductive OffsetCmdKind where
  | lits (bs : List UInt8)
  | matchCmd (len dist : Nat)
  deriving Repr, DecidableEq

/-- An LZ77 command tagged with its starting output offset `outStart`. -/
structure OffsetCmd where
  outStart : Nat
  kind : OffsetCmdKind
  deriving Repr, DecidableEq

/-- Number of output symbols produced by `c`. -/
def OffsetCmd.outLen (c : OffsetCmd) : Nat :=
  match c.kind with
  | .lits bs => bs.length
  | .matchCmd len _ => len

/-- Exact modular overlap remap for a match starting at `matchStart` with distance `dist`. -/
def remapMatch (matchStart dist pos : Nat) : Nat :=
  matchStart - dist + (pos - matchStart) % dist

/-- Every valid match remap strictly decreases the output position (below `matchStart ≤ pos`). -/
theorem remap_match_lt (matchStart dist pos : Nat)
    (hpos : matchStart ≤ pos) (hd0 : 0 < dist) (hdle : dist ≤ matchStart) :
    remapMatch matchStart dist pos < matchStart ∧ remapMatch matchStart dist pos < pos := by
  unfold remapMatch
  have hmod : (pos - matchStart) % dist < dist := Nat.mod_lt _ hd0
  omega

/-- Forward execution of a single `OffsetCmd` over `WindowSym n`. -/
def stepForward {n : Nat} (acc : List (WindowSym n)) (c : OffsetCmd) :
    Option (List (WindowSym n)) :=
  match c.kind with
  | .lits bs => some (acc ++ bs.map WindowSym.byte)
  | .matchCmd len dist =>
      if dist == 0 || dist > acc.length then none
      else
        let start := acc.length - dist
        let copied := List.ofFn fun (i : Fin len) => acc[start + (i.val % dist)]!
        some (acc ++ copied)

/-- Forward execution of a command list. -/
def execForward {n : Nat} : List (OffsetCmd) → List (WindowSym n) → Option (List (WindowSym n))
  | [], acc => some acc
  | c :: rest, acc => (stepForward acc c).bind (execForward rest)

/-- Validity predicate: contiguous `outStart` offsets starting at `cursor`, with valid match
    distances (`0 < dist ≤ cursor`). -/
def validCmds : Nat → List OffsetCmd → Prop
  | _, [] => True
  | cursor, c :: rest =>
      c.outStart = cursor ∧
      (match c.kind with
       | .lits _ => True
       | .matchCmd _ dist => 0 < dist ∧ dist ≤ cursor) ∧
      validCmds (cursor + c.outLen) rest

/-- Total output end offset after executing `cmds` starting from `cursor`. -/
def outEnd (cursor : Nat) : List OffsetCmd → Nat
  | [] => cursor
  | c :: rest => outEnd (cursor + c.outLen) rest

theorem execForward_length {n : Nat} :
    ∀ (cmds : List OffsetCmd) (acc : List (WindowSym n)),
      validCmds acc.length cmds →
      ∃ out, execForward cmds acc = some out ∧ out.length = outEnd acc.length cmds
  | [], acc, _ => ⟨acc, rfl, rfl⟩
  | c :: rest, acc, ⟨_, hkind, hrest⟩ => by
      simp only [execForward, stepForward, outEnd]
      cases hk : c.kind with
      | lits bs =>
          have hlen : (acc ++ bs.map WindowSym.byte).length = acc.length + c.outLen := by
            simp [OffsetCmd.outLen, hk]
          obtain ⟨out, hout, hlen_out⟩ := execForward_length rest (acc ++ bs.map WindowSym.byte) (hlen ▸ hrest)
          exact ⟨out, by simpa using hout, by rw [hlen_out, hlen]⟩
      | matchCmd len dist =>
          have hkd : 0 < dist ∧ dist ≤ acc.length := by rwa [hk] at hkind
          have hnot : ¬ (dist == 0 || dist > acc.length) = true := by
            rw [ref_invalid_iff]; exact fun h => h.elim (by omega) (by omega)
          simp only [hnot, Bool.false_eq_true, ↓reduceIte, Option.bind_some]
          let copied := List.ofFn fun (i : Fin len) => acc[acc.length - dist + i.val % dist]!
          have hlen : (acc ++ copied).length = acc.length + c.outLen := by
            simp [copied, OffsetCmd.outLen, hk]
          obtain ⟨out, hout, hlen_out⟩ := execForward_length rest (acc ++ copied) (hlen ▸ hrest)
          exact ⟨out, hout, by rw [hlen_out, hlen]⟩

theorem execForward_append {n : Nat} :
    ∀ (a b : List OffsetCmd) (acc : List (WindowSym n)),
      execForward (a ++ b) acc = (execForward a acc).bind (execForward b)
  | [], _, _ => by simp [execForward]
  | c :: cs, b, acc => by
      simp only [List.cons_append, execForward]
      cases stepForward acc c with
      | none => simp
      | some acc' => exact execForward_append cs b acc'

/-- Forward step preserves every existing index `< acc.length` and never shrinks `acc`. -/
theorem stepForward_extends {n : Nat} (acc acc' : List (WindowSym n)) (c : OffsetCmd)
    (hstep : stepForward acc c = some acc') :
    ∃ suf, acc' = acc ++ suf := by
  unfold stepForward at hstep
  cases hk : c.kind with
  | lits bs =>
      simp only [hk, Option.some.injEq] at hstep
      exact ⟨bs.map WindowSym.byte, hstep.symm⟩
  | matchCmd _ _ =>
      simp only [hk] at hstep
      split at hstep
      · contradiction
      · simp only [Option.some.injEq] at hstep; exact ⟨_, hstep.symm⟩

private theorem execForward_extends {n : Nat} :
    ∀ (cmds : List OffsetCmd) (acc out : List (WindowSym n)),
      execForward cmds acc = some out → acc <+: out
  | [], acc, out, h => by simp [execForward] at h; subst h; exact List.prefix_refl _
  | c :: rest, acc, out, h => by
      simp only [execForward] at h
      cases hstep : stepForward acc c with
      | none => rw [hstep] at h; contradiction
      | some acc' =>
          rw [hstep, Option.bind_some] at h
          obtain ⟨suf, rfl⟩ := stepForward_extends acc acc' c hstep
          exact (List.prefix_append _ _).trans (execForward_extends rest _ out h)

theorem stepForward_getElem_lt {n : Nat} (acc acc' : List (WindowSym n)) (c : OffsetCmd)
    (hstep : stepForward acc c = some acc') (pos : Nat) (hlt : pos < acc.length) :
    acc'[pos]! = acc[pos]! := by
  obtain ⟨suf, rfl⟩ := stepForward_extends acc acc' c hstep
  rw [getElem!_pos (acc ++ suf) pos (by rw [List.length_append]; omega),
    getElem!_pos acc pos hlt, List.getElem_append_left hlt]

theorem execForward_getElem_lt {n : Nat} (cmds : List OffsetCmd) (acc out : List (WindowSym n))
    (h : execForward cmds acc = some out) (pos : Nat) (hlt : pos < acc.length) :
    out[pos]! = acc[pos]! := by
  obtain ⟨suf, rfl⟩ := execForward_extends cmds acc out h
  rw [getElem!_pos (acc ++ suf) pos (by rw [List.length_append]; omega),
    getElem!_pos acc pos hlt, List.getElem_append_left hlt]

/-! ## Demand-driven backward tracing -/

/-- Trace `pos` backwards through a reversed command list. Note: `.bot` conflates
    short-history absent slots with invalid-distance / out-of-range errors; use
    `traceBackChecked` (which returns `Option (WindowSym n)`) to distinguish `some .bot`
    from `none`. -/
def traceBackRev {n : Nat} (init : List (WindowSym n)) : List OffsetCmd → Nat → WindowSym n
  | [], pos => init[pos]!
  | c :: rest, pos =>
      if pos < c.outStart then
        traceBackRev init rest pos
      else if pos < c.outStart + c.outLen then
        match c.kind with
        | .lits bs => .byte bs[pos - c.outStart]!
        | .matchCmd _ dist =>
            if dist == 0 || dist > c.outStart then .bot
            else traceBackRev init rest (remapMatch c.outStart dist pos)
      else
        .bot

/-- Demand-driven backward `Φ_k` lookup on a forward-ordered command list. -/
def traceBack {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd) (pos : Nat) :
    WindowSym n :=
  traceBackRev init cmds.reverse pos

private theorem validCmds_split :
    ∀ (cursor : Nat) (a b : List OffsetCmd),
      validCmds cursor (a ++ b) →
      validCmds cursor a ∧ validCmds (outEnd cursor a) b
  | _, [], _, h => ⟨trivial, h⟩
  | cursor, x :: xs, b, ⟨h1, h2, h3⟩ => by
      obtain ⟨ha, hb⟩ := validCmds_split (cursor + x.outLen) xs b h3
      exact ⟨⟨h1, h2, ha⟩, hb⟩

/-- **Exactness Theorem (`traceBack_eq_forward`).** Uses Mathlib's `List.reverseRecOn` and
    `validCmds_split` (eliminating bespoke `list_rev_ind` and `validCmds_snoc`). -/
theorem traceBack_eq_forward {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd)
    (hvalid : validCmds init.length cmds) :
    ∀ out, execForward cmds init = some out →
      ∀ pos, pos < out.length → traceBack init cmds pos = out[pos]! := by
  have haux : ∀ (prefixCmds : List OffsetCmd) (acc : List (WindowSym n)),
      validCmds init.length prefixCmds →
      execForward prefixCmds init = some acc →
      ∀ pos, pos < acc.length → traceBackRev init prefixCmds.reverse pos = acc[pos]! := by
    intro prefixCmds
    refine List.reverseRecOn prefixCmds ?_ ?_
    · intro acc _ hex pos _
      simp [execForward] at hex; subst hex; simp [traceBackRev]
    · intro cs c ih acc hval hex pos hpos
      obtain ⟨hval_cs, hval_c, hkind_c, _⟩ := validCmds_split init.length cs [c] hval
      obtain ⟨accPrev, hexPrev, hlenPrev⟩ := execForward_length cs init hval_cs
      rw [execForward_append, hexPrev, Option.bind_some] at hex
      simp only [execForward] at hex
      cases hstep : stepForward accPrev c with
      | none => rw [hstep] at hex; contradiction
      | some acc' =>
          rw [hstep, Option.bind_some, Option.some.injEq] at hex; subst hex
          have hstart_eq : c.outStart = accPrev.length := by rw [hval_c, hlenPrev]
          rw [List.reverse_append, List.reverse_singleton, List.singleton_append]
          simp only [traceBackRev]
          by_cases hlt : pos < c.outStart
          · simp only [hlt, ↓reduceIte]
            have hpos_prev : pos < accPrev.length := by omega
            rw [ih accPrev hval_cs hexPrev pos hpos_prev]
            exact (stepForward_getElem_lt accPrev acc' c hstep pos hpos_prev).symm
          · simp only [hlt, ↓reduceIte]
            unfold stepForward at hstep
            cases hk : c.kind with
            | lits bs =>
                simp only [hk, Option.some.injEq] at hstep; subst hstep
                have hlen_c : c.outLen = bs.length := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_map] at hpos; omega
                simp only [hwin, ↓reduceIte]
                rw [getElem!_pos (accPrev ++ bs.map WindowSym.byte) pos hpos,
                  List.getElem_append_right (by omega), List.getElem_map,
                  getElem!_pos bs (pos - c.outStart) (by omega)]
                congr 1; simp [hstart_eq]
            | matchCmd len dist =>
                simp only [hk] at hstep
                have hkind : 0 < dist ∧ dist ≤ outEnd init.length cs := by rwa [hk] at hkind_c
                have hnot : ¬ (dist == 0 || dist > accPrev.length) = true := by
                  rw [ref_invalid_iff]; exact fun h => h.elim (by omega) (by omega)
                have hnot_c : ¬ (dist == 0 || dist > c.outStart) = true := by rwa [hstart_eq]
                rw [ite_eq_right hnot, Option.some.injEq] at hstep; subst hstep
                have hlen_c : c.outLen = len := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_ofFn] at hpos; omega
                simp only [hwin, ↓reduceIte, hnot_c, Bool.false_eq_true]
                have hsrc_lt : remapMatch c.outStart dist pos < accPrev.length := by
                  rw [← hstart_eq]
                  exact (remap_match_lt c.outStart dist pos (by omega) hkind.1 (by omega)).1
                rw [ih accPrev hval_cs hexPrev _ hsrc_lt,
                  getElem!_pos _ pos hpos, List.getElem_append_right (by omega), List.getElem_ofFn]
                unfold remapMatch; rw [hstart_eq]
  intro out hex pos hpos
  exact haux cmds out hvalid hex pos hpos

/-- Corollary: evaluating `traceBack` at the final `n` positions equals `extractWindow`. -/
theorem traceBack_phi_eq_extractWindow {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (hvalid : validCmds init.length cmds)
    (out : List (WindowSym n)) (hex : execForward cmds init = some out)
    (hn : n ≤ out.length) (j : Fin n) :
    traceBack init cmds (out.length - n + j.val) = (extractWindow out hn).slot j := by
  have hpos : out.length - n + j.val < out.length := by omega
  rw [traceBack_eq_forward init cmds hvalid out hex _ hpos, getElem!_pos out _ hpos]
  rfl

/-! ## Connecting `OffsetCmd` directly to `List LZ77Symbol` and `resolve` -/

/-- Build contiguous offset-indexed commands from a `List LZ77Symbol` (stopping at EOB). -/
def offsetCmdsOfSyms (cursor : Nat) : List LZ77Symbol → List OffsetCmd
  | [] => []
  | .endOfBlock :: _ => []
  | .literal b :: rest =>
      { outStart := cursor, kind := .lits [b] } :: offsetCmdsOfSyms (cursor + 1) rest
  | .reference len dist :: rest =>
      { outStart := cursor, kind := .matchCmd len dist } :: offsetCmdsOfSyms (cursor + len) rest

theorem execForward_offsetCmdsOfSyms {n : Nat} :
    ∀ (syms : List LZ77Symbol) (acc : List (WindowSym n)),
      execForward (offsetCmdsOfSyms acc.length syms) acc = resolve (liftSyms n syms) acc
  | [], _ => rfl
  | .endOfBlock :: _, _ => rfl
  | .literal b :: rest, acc => by
      simp only [offsetCmdsOfSyms, execForward, stepForward,
        Option.bind_some, liftSyms, List.map_cons, ofLZ77, Sym.map, resolve]
      have hlen : (acc ++ [WindowSym.byte b]).length = acc.length + 1 := by simp
      rw [← hlen]
      exact execForward_offsetCmdsOfSyms rest (acc ++ [WindowSym.byte b])
  | .reference len dist :: rest, acc => by
      simp only [offsetCmdsOfSyms, execForward, stepForward,
        liftSyms, List.map_cons, ofLZ77, Sym.map, resolve]
      split
      · rfl
      · simp only [Option.bind_some]
        let copied := List.ofFn fun (i : Fin len) => acc[acc.length - dist + i.val % dist]!
        have hlen : (acc ++ copied).length = acc.length + len := by simp [copied]
        rw [← hlen]
        exact execForward_offsetCmdsOfSyms rest (acc ++ copied)

theorem validCmds_offsetCmdsOfSyms :
    ∀ (cursor : Nat) (syms : List LZ77Symbol),
      (∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ cursor) →
      validCmds cursor (offsetCmdsOfSyms cursor syms)
  | _, [], _ => trivial
  | _, .endOfBlock :: _, _ => trivial
  | cursor, .literal _ :: rest, h => by
      simp only [offsetCmdsOfSyms, validCmds, OffsetCmd.outLen, List.length_singleton]
      exact ⟨trivial, trivial, validCmds_offsetCmdsOfSyms (cursor + 1) rest
        (fun l d hm => by have := h l d (List.mem_cons_of_mem _ hm); omega)⟩
  | cursor, .reference len dist :: rest, h => by
      simp only [offsetCmdsOfSyms, validCmds, OffsetCmd.outLen]
      exact ⟨trivial, h len dist List.mem_cons_self, validCmds_offsetCmdsOfSyms (cursor + len) rest
        (fun l d hm => by have := h l d (List.mem_cons_of_mem _ hm); omega)⟩

/-- Shared `resolve` bridge for any `n`-element initial window (`initWindow n` or `shortInitWindow n k`). -/
private theorem traceBack_eq_resolve_init {n : Nat} (init : List (WindowSym n)) (hlen : init.length = n)
    (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n)) (hres : resolve (liftSyms n syms) init = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBack init (offsetCmdsOfSyms n syms) pos = out[pos]! :=
  traceBack_eq_forward init (offsetCmdsOfSyms n syms)
    (by rw [hlen]; exact validCmds_offsetCmdsOfSyms n syms hdist) out
    (by have h := execForward_offsetCmdsOfSyms (n := n) syms init; rwa [hlen, hres] at h)
    pos hpos

/-- **Exactness against `Upigz.Speculative.resolve`.** -/
theorem traceBack_eq_resolve {n : Nat} (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n))
    (hres : resolve (liftSyms n syms) (initWindow n) = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBack (initWindow n) (offsetCmdsOfSyms n syms) pos = out[pos]! :=
  traceBack_eq_resolve_init (initWindow n) (by simp) syms hdist out hres pos hpos

/-- Short-history corollary (`shortInitWindow n k`). -/
theorem traceBack_short_history {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n))
    (hres : resolve (liftSyms n syms) (shortInitWindow n k hk) = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBack (shortInitWindow n k hk) (offsetCmdsOfSyms n syms) pos = out[pos]! :=
  traceBack_eq_resolve_init (shortInitWindow n k hk) (by simp) syms hdist out hres pos hpos

/-! ## Checkpoint Jump Soundness (M3c) -/

/-- A coarse checkpoint `(cmdIdx, outPos)` recorded during `m3b_ctor`. -/
structure Checkpoint where
  cmdIdx : Nat
  outPos : Nat
  deriving Repr, DecidableEq

/-- A checkpoint is valid for `cmds` starting at `initLen` iff `cmdIdx ≤ cmds.length` and
    `outPos = outEnd initLen (cmds.take cmdIdx)`. -/
def Checkpoint.validFor (initLen : Nat) (cmds : List OffsetCmd) (cp : Checkpoint) : Prop :=
  cp.cmdIdx ≤ cmds.length ∧ cp.outPos = outEnd initLen (cmds.take cp.cmdIdx)

/-- Skipping any suffix of commands whose `outStart` is strictly greater than `pos` does not
    change `traceBack`. -/
theorem traceBack_skip_after {n : Nat} (init : List (WindowSym n))
    (before after : List OffsetCmd) (pos : Nat)
    (hafter : ∀ c ∈ after, pos < c.outStart) :
    traceBack init (before ++ after) pos = traceBack init before pos := by
  unfold traceBack; rw [List.reverse_append]
  have hrev : ∀ c ∈ after.reverse, pos < c.outStart := fun c hc => hafter c (List.mem_reverse.mp hc)
  generalize after.reverse = rAfter at hrev
  induction rAfter with
  | nil => simp
  | cons c cs ih =>
      simp only [List.cons_append, traceBackRev, hrev c List.mem_cons_self, ↓reduceIte]
      exact ih (fun c' hc' => hrev c' (List.mem_cons_of_mem _ hc'))

private theorem validCmds_drop_outStart_ge :
    ∀ (cursor : Nat) (cmds : List OffsetCmd),
      validCmds cursor cmds → ∀ c ∈ cmds, cursor ≤ c.outStart
  | _, [], _, _, h => nomatch h
  | cursor, x :: xs, ⟨hstart, _, hrest⟩, c, hc => by
      rcases List.mem_cons.mp hc with rfl | hmem
      · omega
      · have := validCmds_drop_outStart_ge (cursor + x.outLen) xs hrest c hmem; omega

/-- **Prefix-truncation invariance (`traceBack_take`):** exact mathematical statement behind both
    checkpoint jump theorems (addresses Pass A finding #2). -/
theorem traceBack_take {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd) (k pos : Nat)
    (hvalid : validCmds init.length cmds) (hcover : pos < outEnd init.length (cmds.take k)) :
    traceBack init cmds pos = traceBack init (cmds.take k) pos := by
  have hsplit := (List.take_append_drop k cmds).symm
  rw [show traceBack init cmds pos = traceBack init (cmds.take k ++ cmds.drop k) pos
        from congrArg (fun l => traceBack init l pos) hsplit]
  apply traceBack_skip_after
  have hdrop_val := (validCmds_split init.length (cmds.take k) (cmds.drop k) (hsplit ▸ hvalid)).2
  intro c hc
  exact Nat.lt_of_lt_of_le hcover (validCmds_drop_outStart_ge _ _ hdrop_val c hc)

/-- **Checkpoint Jump Soundness (direct backward jump).** -/
theorem traceBack_jump_before_checkpoint {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cp : Checkpoint) (pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcp : cp.validFor init.length cmds)
    (hpos : pos < cp.outPos) :
    traceBack init cmds pos = traceBack init (cmds.take cp.cmdIdx) pos :=
  traceBack_take init cmds cp.cmdIdx pos hvalid (hcp.2 ▸ hpos)

/-! ## Forward Search from Checkpoints (M3c) -/

/-- Scan forward from command index `idx`, returning the first index whose command ends
    strictly after `pos`. -/
def findCmdFromAux : List OffsetCmd → Nat → Nat → Option Nat
  | [], _, _ => none
  | c :: rest, idx, pos =>
      if pos < c.outStart + c.outLen then some idx
      else findCmdFromAux rest (idx + 1) pos

/-- Find the first command index `j ≥ startIdx` whose output range ends strictly after `pos`. -/
def findCmdFrom (cmds : List OffsetCmd) (startIdx pos : Nat) : Option Nat :=
  findCmdFromAux (cmds.drop startIdx) startIdx pos

/-- Select the checkpoint in `cps` with the largest `outPos ≤ pos`, defaulting to
    `{ cmdIdx := 0, outPos := initLen }`. -/
def selectCheckpoint (initLen : Nat) (cps : List Checkpoint) (pos : Nat) : Checkpoint :=
  cps.foldl
    (fun best cp => if cp.outPos ≤ pos && best.outPos < cp.outPos then cp else best)
    { cmdIdx := 0, outPos := initLen }

private theorem outEnd_ge : ∀ (cursor : Nat) (cmds : List OffsetCmd), cursor ≤ outEnd cursor cmds
  | cursor, [] => Nat.le_refl cursor
  | cursor, c :: rest => Nat.le_trans (Nat.le_add_right _ _) (outEnd_ge (cursor + c.outLen) rest)

private theorem outEnd_append :
    ∀ (cursor : Nat) (a b : List OffsetCmd),
      outEnd cursor (a ++ b) = outEnd (outEnd cursor a) b
  | _, [], _ => rfl
  | cursor, c :: cs, b => outEnd_append (cursor + c.outLen) cs b

private theorem take_eq_take_append_drop_take {α : Type} (l : List α) (s j : Nat) (hsj : s ≤ j) :
    l.take (j + 1) = l.take s ++ (l.drop s).take (j - s + 1) := by
  have hsplit : l = l.take s ++ l.drop s := (List.take_append_drop s l).symm
  conv_lhs => rw [hsplit]
  rw [List.take_append, List.take_take, Nat.min_eq_right (by omega)]
  by_cases hle : s ≤ l.length
  · have hmin : (l.take s).length = s := by rw [List.length_take]; omega
    rw [hmin]
    congr 2; omega
  · have hdrop : l.drop s = [] := List.drop_eq_nil_of_le (by omega)
    simp [hdrop]

private theorem findCmdFromAux_sound :
    ∀ (tail : List OffsetCmd) (cursor idx pos j : Nat),
      validCmds cursor tail →
      cursor ≤ pos →
      findCmdFromAux tail idx pos = some j →
      idx ≤ j ∧
      ∃ hlt : j - idx < tail.length,
        tail[j - idx].outStart ≤ pos ∧
        pos < tail[j - idx].outStart + tail[j - idx].outLen ∧
        pos < outEnd cursor (tail.take (j - idx + 1))
  | [], _, _, _, _, _, _, h => by simp [findCmdFromAux] at h
  | c :: rest, cursor, idx, pos, j, ⟨hstart, _, hrest⟩, hcur, hfind => by
      simp only [findCmdFromAux] at hfind
      by_cases hlt : pos < c.outStart + c.outLen
      · simp only [hlt, ↓reduceIte, Option.some.injEq] at hfind
        subst hfind
        refine ⟨Nat.le_refl _, ?_⟩
        simp only [Nat.sub_self, List.length_cons, Nat.zero_lt_succ, exists_true_left,
          List.getElem_cons_zero, List.take_succ_cons, List.take_zero, outEnd]
        exact ⟨by omega, hlt, by omega⟩
      · simp only [hlt, ↓reduceIte] at hfind
        have hcur' : cursor + c.outLen ≤ pos := by omega
        obtain ⟨hge, hsub, h1, h2, h3⟩ :=
          findCmdFromAux_sound rest (cursor + c.outLen) (idx + 1) pos j hrest hcur' hfind
        have hidx_eq : j - idx = (j - (idx + 1)) + 1 := by omega
        refine ⟨by omega, by simp only [List.length_cons]; omega, ?_, ?_, ?_⟩
        · simp only [hidx_eq, List.getElem_cons_succ]; exact h1
        · simp only [hidx_eq, List.getElem_cons_succ]; exact h2
        · simp only [hidx_eq, List.take_succ_cons, outEnd]; exact h3

private theorem findCmdFromAux_exists :
    ∀ (tail : List OffsetCmd) (cursor idx pos : Nat),
      validCmds cursor tail →
      cursor ≤ pos →
      pos < outEnd cursor tail →
      ∃ j, findCmdFromAux tail idx pos = some j
  | [], cursor, _, pos, _, hcur, hlt => by
      simp only [outEnd] at hlt; omega
  | c :: rest, cursor, idx, pos, ⟨hstart, _, hrest⟩, hcur, hlt => by
      simp only [findCmdFromAux]
      by_cases hwin : pos < c.outStart + c.outLen
      · exact ⟨idx, by simp [hwin]⟩
      · simp only [hwin, ↓reduceIte]
        exact findCmdFromAux_exists rest (cursor + c.outLen) (idx + 1) pos hrest
          (by omega) (by simpa [outEnd] using hlt)

/-- **Soundness of `findCmdFrom`.** When `findCmdFrom` returns `some j` starting from a valid
    checkpoint at or before `pos`, `j` is an in-bounds index `≥ cp.cmdIdx` whose command covers
    `pos` and whose prefix covers `pos`. -/
theorem findCmdFrom_sound (initLen : Nat) (cmds : List OffsetCmd) (cp : Checkpoint)
    (j pos : Nat)
    (hvalid : validCmds initLen cmds)
    (hcp : cp.validFor initLen cmds)
    (hge : cp.outPos ≤ pos)
    (hfind : findCmdFrom cmds cp.cmdIdx pos = some j) :
    cp.cmdIdx ≤ j ∧
    ∃ hlt : j < cmds.length,
      cmds[j].outStart ≤ pos ∧
      pos < cmds[j].outStart + cmds[j].outLen ∧
      pos < outEnd initLen (cmds.take (j + 1)) := by
  have hsplit : cmds = cmds.take cp.cmdIdx ++ cmds.drop cp.cmdIdx :=
    (List.take_append_drop cp.cmdIdx cmds).symm
  have hdrop_val : validCmds cp.outPos (cmds.drop cp.cmdIdx) := by
    rw [hcp.2]
    exact (validCmds_split initLen (cmds.take cp.cmdIdx) (cmds.drop cp.cmdIdx) (hsplit ▸ hvalid)).2
  obtain ⟨hge_j, hsub, h1, h2, h3⟩ :=
    findCmdFromAux_sound (cmds.drop cp.cmdIdx) cp.outPos cp.cmdIdx pos j hdrop_val hge hfind
  have hlt : j < cmds.length := by
    rw [List.length_drop] at hsub; omega
  have hget : (cmds.drop cp.cmdIdx)[j - cp.cmdIdx]'hsub = cmds[j]'hlt := by
    rw [List.getElem_drop]
    congr 1; omega
  rw [hget] at h1 h2
  have hcov : pos < outEnd initLen (cmds.take (j + 1)) := by
    rw [take_eq_take_append_drop_take cmds cp.cmdIdx j hge_j, outEnd_append, ← hcp.2]
    exact h3
  exact ⟨hge_j, hlt, h1, h2, hcov⟩

/-- **Completeness and soundness of `findCmdFrom`.** For any valid checkpoint with
    `cp.outPos ≤ pos < outEnd initLen cmds`, `findCmdFrom` finds the covering command `j`. -/
theorem findCmdFrom_spec (initLen : Nat) (cmds : List OffsetCmd) (cp : Checkpoint) (pos : Nat)
    (hvalid : validCmds initLen cmds)
    (hcp : cp.validFor initLen cmds)
    (hge : cp.outPos ≤ pos)
    (hlt_end : pos < outEnd initLen cmds) :
    ∃ j, findCmdFrom cmds cp.cmdIdx pos = some j ∧
      cp.cmdIdx ≤ j ∧
      ∃ hlt : j < cmds.length,
        cmds[j].outStart ≤ pos ∧
        pos < cmds[j].outStart + cmds[j].outLen ∧
        pos < outEnd initLen (cmds.take (j + 1)) := by
  have hsplit : cmds = cmds.take cp.cmdIdx ++ cmds.drop cp.cmdIdx :=
    (List.take_append_drop cp.cmdIdx cmds).symm
  have hdrop_val : validCmds cp.outPos (cmds.drop cp.cmdIdx) := by
    rw [hcp.2]
    exact (validCmds_split initLen (cmds.take cp.cmdIdx) (cmds.drop cp.cmdIdx) (hsplit ▸ hvalid)).2
  have hdrop_end : pos < outEnd cp.outPos (cmds.drop cp.cmdIdx) := by
    rw [hcp.2, ← outEnd_append, ← hsplit]
    exact hlt_end
  obtain ⟨j, hfind⟩ :=
    findCmdFromAux_exists (cmds.drop cp.cmdIdx) cp.outPos cp.cmdIdx pos hdrop_val hge hdrop_end
  exact ⟨j, hfind, findCmdFrom_sound initLen cmds cp j pos hvalid hcp hge hfind⟩

/-- **Checkpoint Jump Soundness (M3c forward-from-checkpoint + backward jump).**
    Every hypothesis is load-bearing: `findCmdFrom` from a valid checkpoint `cp` with
    `cp.outPos ≤ pos` yields an in-bounds `j ≥ cp.cmdIdx` such that truncating `cmds` to
    `j + 1` preserves `traceBack`. -/
theorem traceBack_checkpoint_jump {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cp : Checkpoint) (j pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcp : cp.validFor init.length cmds)
    (hge : cp.outPos ≤ pos)
    (hfind : findCmdFrom cmds cp.cmdIdx pos = some j) :
    cp.cmdIdx ≤ j ∧ j < cmds.length ∧
    traceBack init cmds pos = traceBack init (cmds.take (j + 1)) pos := by
  obtain ⟨hge_j, hlt_j, _, _, hcov⟩ := findCmdFrom_sound init.length cmds cp j pos hvalid hcp hge hfind
  exact ⟨hge_j, hlt_j, traceBack_take init cmds (j + 1) pos hvalid hcov⟩

private theorem selectCheckpoint_foldl_inv (initLen : Nat) (cmds : List OffsetCmd) (pos : Nat) :
    ∀ (cps : List Checkpoint) (best : Checkpoint),
      (∀ cp ∈ cps, cp.validFor initLen cmds) →
      best.validFor initLen cmds →
      (initLen ≤ pos → best.outPos ≤ pos) →
      let res := cps.foldl
        (fun acc cp => if cp.outPos ≤ pos && acc.outPos < cp.outPos then cp else acc) best
      res.validFor initLen cmds ∧ (initLen ≤ pos → res.outPos ≤ pos)
  | [], best, _, hbest, hle => ⟨hbest, hle⟩
  | cp :: rest, best, hvalid, hbest, hle => by
      simp only [List.foldl_cons]
      apply selectCheckpoint_foldl_inv initLen cmds pos rest _
        (fun c hc => hvalid c (List.mem_cons_of_mem _ hc))
      · split
        · exact hvalid cp List.mem_cons_self
        · exact hbest
      · intro hinit
        split
        · rename_i hcond
          simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
          exact hcond.1
        · exact hle hinit

/-- `selectCheckpoint` always returns a valid checkpoint, and when `initLen ≤ pos` its
    `outPos` is at most `pos`. -/
theorem selectCheckpoint_valid (initLen : Nat) (cmds : List OffsetCmd)
    (cps : List Checkpoint) (pos : Nat)
    (hvalid : ∀ cp ∈ cps, cp.validFor initLen cmds) :
    (selectCheckpoint initLen cps pos).validFor initLen cmds ∧
    (initLen ≤ pos → (selectCheckpoint initLen cps pos).outPos ≤ pos) :=
  selectCheckpoint_foldl_inv initLen cmds pos cps { cmdIdx := 0, outPos := initLen }
    hvalid ⟨Nat.zero_le _, rfl⟩ id

/-- **End-to-end checkpoint search + backward trace exactness.** Selecting a checkpoint from
    any valid list `cps`, scanning forward with `findCmdFrom`, and running `traceBack` on
    `cmds.take (j + 1)` reproduces `out[pos]!` for any `init.length ≤ pos < out.length`. -/
theorem traceBack_via_checkpoint_search {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cps : List Checkpoint)
    (out : List (WindowSym n)) (pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcps : ∀ cp ∈ cps, cp.validFor init.length cmds)
    (hex : execForward cmds init = some out)
    (hpos_ge : init.length ≤ pos)
    (hpos_lt : pos < out.length) :
    let cp := selectCheckpoint init.length cps pos
    ∃ j, findCmdFrom cmds cp.cmdIdx pos = some j ∧
      cp.cmdIdx ≤ j ∧ j < cmds.length ∧
      traceBack init (cmds.take (j + 1)) pos = out[pos]! := by
  obtain ⟨hcp_val, hcp_le⟩ := selectCheckpoint_valid init.length cmds cps pos hcps
  have hge := hcp_le hpos_ge
  obtain ⟨out', hex', hlen_out⟩ := execForward_length cmds init hvalid
  rw [hex, Option.some.injEq] at hex'; subst hex'
  have hlt_end : pos < outEnd init.length cmds := by omega
  obtain ⟨j, hfind, hge_j, hlt_j, _, _, _⟩ :=
    findCmdFrom_spec init.length cmds (selectCheckpoint init.length cps pos) pos
      hvalid hcp_val hge hlt_end
  obtain ⟨_, _, hjump⟩ :=
    traceBack_checkpoint_jump init cmds (selectCheckpoint init.length cps pos) j pos
      hvalid hcp_val hge hfind
  have hfwd := traceBack_eq_forward init cmds hvalid out hex pos hpos_lt
  exact ⟨j, hfind, hge_j, hlt_j, hjump.symm.trans hfwd⟩

/-- Companion to `traceBack_via_checkpoint_search` for positions strictly inside `init`. -/
theorem traceBack_via_checkpoint_init {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cps : List Checkpoint)
    (out : List (WindowSym n)) (pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcps : ∀ cp ∈ cps, cp.validFor init.length cmds)
    (hex : execForward cmds init = some out)
    (hpos_init : pos < init.length) :
    let cp := selectCheckpoint init.length cps pos
    pos < cp.outPos ∧ traceBack init (cmds.take cp.cmdIdx) pos = out[pos]! := by
  obtain ⟨hcp_val, _⟩ := selectCheckpoint_valid init.length cmds cps pos hcps
  have hcp_ge : init.length ≤ (selectCheckpoint init.length cps pos).outPos := by
    rw [hcp_val.2]; exact outEnd_ge _ _
  have hpos_cp : pos < (selectCheckpoint init.length cps pos).outPos := Nat.lt_of_lt_of_le hpos_init hcp_ge
  obtain ⟨out', hex', hlen_out⟩ := execForward_length cmds init hvalid
  rw [hex, Option.some.injEq] at hex'; subst hex'
  have hpos_out : pos < out.length := by
    have := outEnd_ge init.length cmds; omega
  have hjump := traceBack_jump_before_checkpoint init cmds (selectCheckpoint init.length cps pos) pos
    hvalid hcp_val hpos_cp
  have hfwd := traceBack_eq_forward init cmds hvalid out hex pos hpos_out
  exact ⟨hpos_cp, hjump.symm.trans hfwd⟩

/-! ## Error-channel-separated backward tracing (resolves `.bot` conflation) -/

/-- Checked variant of `traceBackRev` returning `none` on out-of-range positions and invalid
    match distances, while preserving `some .bot` for legitimate short-history absent slots. -/
def traceBackCheckedRev {n : Nat} (init : List (WindowSym n)) :
    List OffsetCmd → Nat → Option (WindowSym n)
  | [], pos => if pos < init.length then some init[pos]! else none
  | c :: rest, pos =>
      if pos < c.outStart then
        traceBackCheckedRev init rest pos
      else if pos < c.outStart + c.outLen then
        match c.kind with
        | .lits bs => some (.byte bs[pos - c.outStart]!)
        | .matchCmd _ dist =>
            if dist == 0 || dist > c.outStart then none
            else traceBackCheckedRev init rest (remapMatch c.outStart dist pos)
      else
        none

/-- Checked demand-driven backward `Φ_k` lookup on a forward-ordered command list. -/
def traceBackChecked {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd) (pos : Nat) :
    Option (WindowSym n) :=
  traceBackCheckedRev init cmds.reverse pos

private theorem traceBackCheckedRev_getD_eq_traceBackRev {n : Nat}
    (init : List (WindowSym n)) :
    ∀ (rcmds : List OffsetCmd) (pos : Nat),
      (traceBackCheckedRev init rcmds pos).getD .bot = traceBackRev init rcmds pos
  | [], pos => by
      simp only [traceBackCheckedRev, traceBackRev]
      by_cases h : pos < init.length
      · simp [h]
      · simp [h]; rfl
  | c :: rest, pos => by
      simp only [traceBackCheckedRev, traceBackRev]
      by_cases h1 : pos < c.outStart
      · simp only [h1, ↓reduceIte]
        exact traceBackCheckedRev_getD_eq_traceBackRev init rest pos
      · simp only [h1, ↓reduceIte]
        by_cases h2 : pos < c.outStart + c.outLen
        · simp only [h2, ↓reduceIte]
          cases c.kind with
          | lits bs => rfl
          | matchCmd _ dist =>
              simp only
              split
              · rfl
              · exact traceBackCheckedRev_getD_eq_traceBackRev init rest _
        · simp [h2]

/-- Exact projection back to the legacy `traceBack`: replacing `none` with `.bot` recovers
    `traceBack` identically. -/
theorem traceBackChecked_getD_eq_traceBack {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (pos : Nat) :
    (traceBackChecked init cmds pos).getD .bot = traceBack init cmds pos :=
  traceBackCheckedRev_getD_eq_traceBackRev init cmds.reverse pos

/-- **Exactness Theorem for `traceBackChecked`.** For every valid in-range lookup,
    `traceBackChecked` succeeds with `some out[pos]!`. -/
theorem traceBackChecked_eq_forward {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd)
    (hvalid : validCmds init.length cmds) :
    ∀ out, execForward cmds init = some out →
      ∀ pos, pos < out.length → traceBackChecked init cmds pos = some out[pos]! := by
  have haux : ∀ (prefixCmds : List OffsetCmd) (acc : List (WindowSym n)),
      validCmds init.length prefixCmds →
      execForward prefixCmds init = some acc →
      ∀ pos, pos < acc.length → traceBackCheckedRev init prefixCmds.reverse pos = some acc[pos]! := by
    intro prefixCmds
    refine List.reverseRecOn prefixCmds ?_ ?_
    · intro acc _ hex pos hpos
      simp [execForward] at hex; subst hex
      simp [traceBackCheckedRev, hpos]
    · intro cs c ih acc hval hex pos hpos
      obtain ⟨hval_cs, hval_c, hkind_c, _⟩ := validCmds_split init.length cs [c] hval
      obtain ⟨accPrev, hexPrev, hlenPrev⟩ := execForward_length cs init hval_cs
      rw [execForward_append, hexPrev, Option.bind_some] at hex
      simp only [execForward] at hex
      cases hstep : stepForward accPrev c with
      | none => rw [hstep] at hex; contradiction
      | some acc' =>
          rw [hstep, Option.bind_some, Option.some.injEq] at hex; subst hex
          have hstart_eq : c.outStart = accPrev.length := by rw [hval_c, hlenPrev]
          rw [List.reverse_append, List.reverse_singleton, List.singleton_append]
          simp only [traceBackCheckedRev]
          by_cases hlt : pos < c.outStart
          · simp only [hlt, ↓reduceIte]
            have hpos_prev : pos < accPrev.length := by omega
            rw [ih accPrev hval_cs hexPrev pos hpos_prev,
              stepForward_getElem_lt accPrev acc' c hstep pos hpos_prev]
          · simp only [hlt, ↓reduceIte]
            unfold stepForward at hstep
            cases hk : c.kind with
            | lits bs =>
                simp only [hk, Option.some.injEq] at hstep; subst hstep
                have hlen_c : c.outLen = bs.length := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_map] at hpos; omega
                simp only [hwin, ↓reduceIte, Option.some.injEq]
                rw [getElem!_pos (accPrev ++ bs.map WindowSym.byte) pos hpos,
                  List.getElem_append_right (by omega), List.getElem_map,
                  getElem!_pos bs (pos - c.outStart) (by omega)]
                congr 1; simp [hstart_eq]
            | matchCmd len dist =>
                simp only [hk] at hstep
                have hkind : 0 < dist ∧ dist ≤ outEnd init.length cs := by rwa [hk] at hkind_c
                have hnot : ¬ (dist == 0 || dist > accPrev.length) = true := by
                  rw [ref_invalid_iff]; exact fun h => h.elim (by omega) (by omega)
                have hnot_c : ¬ (dist == 0 || dist > c.outStart) = true := by rwa [hstart_eq]
                rw [ite_eq_right hnot, Option.some.injEq] at hstep; subst hstep
                have hlen_c : c.outLen = len := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_ofFn] at hpos; omega
                simp only [hwin, ↓reduceIte, hnot_c, Bool.false_eq_true]
                have hsrc_lt : remapMatch c.outStart dist pos < accPrev.length := by
                  rw [← hstart_eq]
                  exact (remap_match_lt c.outStart dist pos (by omega) hkind.1 (by omega)).1
                rw [ih accPrev hval_cs hexPrev _ hsrc_lt,
                  getElem!_pos _ pos hpos, List.getElem_append_right (by omega), List.getElem_ofFn]
                unfold remapMatch; rw [hstart_eq]
  intro out hex pos hpos
  exact haux cmds out hvalid hex pos hpos

/-- Skipping any suffix of commands whose `outStart` is strictly greater than `pos` does not
    change `traceBackChecked`. -/
private theorem traceBackChecked_skip_after {n : Nat} (init : List (WindowSym n))
    (before after : List OffsetCmd) (pos : Nat)
    (hafter : ∀ c ∈ after, pos < c.outStart) :
    traceBackChecked init (before ++ after) pos = traceBackChecked init before pos := by
  unfold traceBackChecked; rw [List.reverse_append]
  have hrev : ∀ c ∈ after.reverse, pos < c.outStart := fun c hc => hafter c (List.mem_reverse.mp hc)
  generalize after.reverse = rAfter at hrev
  induction rAfter with
  | nil => simp
  | cons c cs ih =>
      simp only [List.cons_append, traceBackCheckedRev, hrev c List.mem_cons_self, ↓reduceIte]
      exact ih (fun c' hc' => hrev c' (List.mem_cons_of_mem _ hc'))

/-- Out-of-range positions cleanly return `none` rather than `.bot`. -/
theorem traceBackChecked_out_of_range_none {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hoob : outEnd init.length cmds ≤ pos) :
    traceBackChecked init cmds pos = none := by
  refine List.reverseRecOn cmds ?_ ?_ hvalid hoob
  · intro _ hle
    have hnot : ¬ pos < init.length := by simpa [outEnd] using hle
    simp [traceBackChecked, traceBackCheckedRev, hnot]
  · intro cs c _ hval hle
    obtain ⟨_, hval_c, _, _⟩ := validCmds_split init.length cs [c] hval
    have hend : c.outStart + c.outLen ≤ pos := by
      rw [outEnd_append] at hle
      simpa [outEnd, hval_c] using hle
    have hnot1 : ¬ pos < c.outStart := by omega
    have hnot2 : ¬ pos < c.outStart + c.outLen := by omega
    unfold traceBackChecked
    rw [List.reverse_append, List.reverse_singleton, List.singleton_append]
    simp [traceBackCheckedRev, hnot1, hnot2]

/-- Invalid match distances cleanly return `none` rather than `.bot`. -/
theorem traceBackChecked_invalid_dist_none {n : Nat} (init : List (WindowSym n))
    (pre suf : List OffsetCmd) (c : OffsetCmd) (len dist pos : Nat)
    (hkind : c.kind = .matchCmd len dist)
    (hstart : c.outStart ≤ pos)
    (hend : pos < c.outStart + len)
    (hbad : (dist == 0 || dist > c.outStart) = true)
    (hsuf : ∀ c' ∈ suf, pos < c'.outStart) :
    traceBackChecked init (pre ++ c :: suf) pos = none := by
  have hsplit : pre ++ c :: suf = (pre ++ [c]) ++ suf := by simp
  rw [hsplit, traceBackChecked_skip_after init (pre ++ [c]) suf pos hsuf]
  unfold traceBackChecked
  rw [List.reverse_append, List.reverse_singleton, List.singleton_append]
  have hnot : ¬ pos < c.outStart := by omega
  have hlen : c.outLen = len := by simp [OffsetCmd.outLen, hkind]
  have hwin : pos < c.outStart + c.outLen := by omega
  simp [traceBackCheckedRev, hnot, hwin, hkind, hbad]

/-- Short-history absent slots cleanly return `some .bot`, distinguishing them from `none`
    errors (`some .bot ≠ none`). -/
theorem traceBackChecked_short_history_bot {n k : Nat} (hk : k ≤ n)
    (cmds : List OffsetCmd) (pos : Nat)
    (hpos : pos < n - k)
    (hcmds : ∀ c ∈ cmds, pos < c.outStart) :
    traceBackChecked (shortInitWindow n k hk) cmds pos = some .bot := by
  have hskip := traceBackChecked_skip_after (shortInitWindow n k hk) [] cmds pos hcmds
  simp only [List.nil_append] at hskip
  rw [hskip]
  have hlen : (shortInitWindow n k hk).length = n := shortInitWindow_length n k hk
  have hlt : pos < (shortInitWindow n k hk).length := by omega
  simp only [traceBackChecked, List.reverse_nil, traceBackCheckedRev, hlt, ↓reduceIte,
    Option.some.injEq]
  unfold shortInitWindow
  rw [getElem!_pos _ pos (by simp; omega), List.getElem_append_left (by simp [hpos])]
  simp

end Upigz.BackwardPhi

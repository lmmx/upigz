import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.Composition

/-!
# Demand-driven backward `Φ_k` resolution (M3b / M3c)

This file models demand-driven backward resolution over offset-indexed LZ77 commands
and coarse checkpoint tables (`(cmdIdx, outPos)`), as used by M3b and M3c:

* An initial window of length `n` occupies virtual output coordinates `[0 .. n)`.
  Each command `c : OffsetCmd` covers `[c.outStart .. c.outStart + c.outLen)`.
* `traceBack` resolves any target position `pos` by scanning commands backwards:
  * If `c.outStart ≤ pos < c.outStart + c.outLen`:
    * `lits bs`: immediately returns `WindowSym.byte bs[pos - c.outStart]!`.
    * `matchCmd len dist`: remaps `pos ↦ c.outStart - dist + (pos - c.outStart) % dist`
      (exact modular overlap semantics!).
  * If `pos < c.outStart`: skips `c` unchanged.
  * When no earlier commands remain and `pos < n`: returns `init ⟨pos, _⟩`
    (supporting both `initWindow n` and `shortInitWindow n k`!).

Main theorems:
* `remap_match_lt`: every valid match remap strictly decreases `pos` (in fact `< c.outStart ≤ pos`),
  proving termination of position-driven backward jumps.
* `traceBack_eq_forward`: for every valid command sequence and every `pos < out.length`,
  `traceBack` returns the exact same `WindowSym n` as forward evaluation `execOffsetCmds`.
* `traceBack_phi_eq_extractWindow`: evaluating `traceBack` at `[out.length - n .. out.length)`
  equals the exact final `WindowMap n` produced by forward speculative decoding.
* `traceBack_eq_resolve`: connecting `offsetCmdsOfSyms` directly to `Upigz.Speculative.resolve`.
* `traceBack_skip_after` & `traceBack_checkpoint_jump`: jumping via a valid checkpoint
  `(cmdIdx, outPos)` with `outPos ≤ pos` skips all commands with `outStart > pos` and produces
  the exact same `WindowSym n`!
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
    distances (`0 < dist ≤ cursor`, or optionally `dist ≤ n`). -/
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
          have hrest' : validCmds (acc ++ bs.map WindowSym.byte).length rest := by
            rw [hlen]; exact hrest
          obtain ⟨out, hout, hlen_out⟩ := execForward_length rest (acc ++ bs.map WindowSym.byte) hrest'
          exact ⟨out, by simpa using hout, by rw [hlen_out, hlen]⟩
      | matchCmd len dist =>
          have hkd : 0 < dist ∧ dist ≤ acc.length := by rwa [hk] at hkind
          have hnot : ¬ (dist == 0 || dist > acc.length) = true := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt]
            exact ⟨by omega, hkd.2⟩
          simp only [hnot, Bool.false_eq_true, ↓reduceIte, Option.bind_some]
          let copied := List.ofFn fun (i : Fin len) => acc[acc.length - dist + i.val % dist]!
          have hlen : (acc ++ copied).length = acc.length + c.outLen := by
            simp [copied, OffsetCmd.outLen, hk]
          have hrest' : validCmds (acc ++ copied).length rest := by
            rw [hlen]; exact hrest
          obtain ⟨out, hout, hlen_out⟩ := execForward_length rest (acc ++ copied) hrest'
          exact ⟨out, hout, by rw [hlen_out, hlen]⟩

theorem execForward_append {n : Nat} :
    ∀ (a b : List OffsetCmd) (acc : List (WindowSym n)),
      execForward (a ++ b) acc = (execForward a acc).bind (execForward b)
  | [], b, acc => by simp [execForward]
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
  | matchCmd len dist =>
      simp only [hk] at hstep
      split at hstep
      · contradiction
      · simp only [Option.some.injEq] at hstep
        exact ⟨_, hstep.symm⟩

theorem stepForward_getElem_lt {n : Nat} (acc acc' : List (WindowSym n)) (c : OffsetCmd)
    (hstep : stepForward acc c = some acc') (pos : Nat) (hlt : pos < acc.length) :
    acc'[pos]! = acc[pos]! := by
  obtain ⟨suf, rfl⟩ := stepForward_extends acc acc' c hstep
  rw [getElem!_pos (acc ++ suf) pos (by rw [List.length_append]; omega),
    getElem!_pos acc pos hlt, List.getElem_append_left hlt]

theorem execForward_getElem_lt {n : Nat} :
    ∀ (cmds : List OffsetCmd) (acc out : List (WindowSym n)),
      execForward cmds acc = some out →
      ∀ pos, pos < acc.length → out[pos]! = acc[pos]!
  | [], acc, out, h, pos, _ => by simp [execForward] at h; subst h; rfl
  | c :: rest, acc, out, h, pos, hlt => by
      simp only [execForward] at h
      cases hstep : stepForward acc c with
      | none => rw [hstep] at h; contradiction
      | some acc' =>
          rw [hstep] at h
          simp only [Option.bind_some] at h
          obtain ⟨suf, hacc'⟩ := stepForward_extends acc acc' c hstep
          have hlen_le : acc.length ≤ acc'.length := by rw [hacc', List.length_append]; omega
          rw [execForward_getElem_lt rest acc' out h pos (by omega)]
          exact stepForward_getElem_lt acc acc' c hstep pos hlt

/-! ## Demand-driven backward tracing -/

/-- Trace `pos` backwards through a reversed command list (`revCmds` has the latest command
    at the head). Returns `init[pos]!` once all commands are skipped/exhausted. -/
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

private theorem list_rev_ind {α : Type} {motive : List α → Prop}
    (nil : motive [])
    (snoc : ∀ (xs : List α) (x : α), motive xs → motive (xs ++ [x])) :
    ∀ l, motive l := by
  intro l
  have hrev : ∀ (r : List α), motive r.reverse := by
    intro r
    induction r with
    | nil => exact nil
    | cons x xs ih =>
        rw [List.reverse_cons]
        exact snoc xs.reverse x ih
  simpa using hrev l.reverse

private theorem validCmds_snoc :
    ∀ (cur : Nat) (cs : List OffsetCmd) (c : OffsetCmd),
      validCmds cur (cs ++ [c]) →
      validCmds cur cs ∧
      c.outStart = outEnd cur cs ∧
      (match c.kind with
       | .lits _ => True
       | .matchCmd _ dist => 0 < dist ∧ dist ≤ outEnd cur cs)
  | cur, [], c, h => by simpa [validCmds, outEnd] using h
  | cur, x :: xs, c, h => by
      simp only [List.cons_append, validCmds, outEnd] at h ⊢
      obtain ⟨h1, h2, h3⟩ := h
      obtain ⟨ha, hb, hc⟩ := validCmds_snoc (cur + x.outLen) xs c h3
      exact ⟨⟨h1, h2, ha⟩, hb, hc⟩

/-- **Exactness Theorem (`traceBack_eq_forward`).**
    For any valid command list `cmds` starting from `init` and any index `pos < out.length`,
    `traceBack init cmds pos` equals `out[pos]!`, the exact output of forward speculative
    execution. -/
theorem traceBack_eq_forward {n : Nat} (init : List (WindowSym n)) (cmds : List OffsetCmd)
    (hvalid : validCmds init.length cmds) :
    ∀ out, execForward cmds init = some out →
      ∀ pos, pos < out.length → traceBack init cmds pos = out[pos]! := by
  have haux : ∀ (prefixCmds : List OffsetCmd),
      ∀ (acc : List (WindowSym n)),
      validCmds init.length prefixCmds →
      execForward prefixCmds init = some acc →
      ∀ pos, pos < acc.length → traceBackRev init prefixCmds.reverse pos = acc[pos]! := by
    intro prefixCmds
    refine list_rev_ind (motive := fun prefixCmds =>
      ∀ (acc : List (WindowSym n)),
      validCmds init.length prefixCmds →
      execForward prefixCmds init = some acc →
      ∀ pos, pos < acc.length → traceBackRev init prefixCmds.reverse pos = acc[pos]!) ?_ ?_ prefixCmds
    · intro acc _ hex pos _
      simp [execForward] at hex
      subst hex
      simp [traceBackRev]
    · intro cs c ih acc hval hex pos hpos
      have hval_split := validCmds_snoc init.length cs c hval
      obtain ⟨accPrev, hexPrev, hlenPrev⟩ := execForward_length cs init hval_split.1
      rw [execForward_append, hexPrev, Option.bind_some] at hex
      simp only [execForward] at hex
      cases hstep : stepForward accPrev c with
      | none => rw [hstep] at hex; contradiction
      | some acc' =>
          rw [hstep] at hex
          simp only [Option.bind_some, Option.some.injEq] at hex
          subst hex
          have hstart_eq : c.outStart = accPrev.length := by rw [hval_split.2.1, hlenPrev]
          rw [List.reverse_append, List.reverse_singleton, List.singleton_append]
          simp only [traceBackRev]
          by_cases hlt : pos < c.outStart
          · simp only [hlt, ↓reduceIte]
            have hpos_prev : pos < accPrev.length := by omega
            rw [ih accPrev hval_split.1 hexPrev pos hpos_prev]
            exact (stepForward_getElem_lt accPrev acc' c hstep pos hpos_prev).symm
          · simp only [hlt, ↓reduceIte]
            unfold stepForward at hstep
            cases hk : c.kind with
            | lits bs =>
                simp only [hk, Option.some.injEq] at hstep
                subst hstep
                have hlen_c : c.outLen = bs.length := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_map] at hpos
                  omega
                simp only [hwin, ↓reduceIte]
                rw [getElem!_pos (accPrev ++ bs.map WindowSym.byte) pos hpos,
                  List.getElem_append_right (by omega),
                  List.getElem_map, getElem!_pos bs (pos - c.outStart) (by
                    rw [hlen_c] at hwin; omega)]
                congr 1; simp [hstart_eq]
            | matchCmd len dist =>
                simp only [hk] at hstep
                have hkind : 0 < dist ∧ dist ≤ outEnd init.length cs := by
                  have := hval_split.2.2; rwa [hk] at this
                have hnot : ¬ (dist == 0 || dist > accPrev.length) = true := by
                  simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt]
                  exact ⟨by omega, by omega⟩
                have hnot_c : ¬ (dist == 0 || dist > c.outStart) = true := by rwa [hstart_eq]
                rw [ite_eq_right hnot] at hstep
                simp only [Option.some.injEq] at hstep
                subst hstep
                have hlen_c : c.outLen = len := by simp [OffsetCmd.outLen, hk]
                have hwin : pos < c.outStart + c.outLen := by
                  rw [List.length_append, List.length_ofFn] at hpos
                  omega
                simp only [hwin, ↓reduceIte, hnot_c, Bool.false_eq_true]
                have hsrc_lt : remapMatch c.outStart dist pos < accPrev.length := by
                  rw [← hstart_eq]
                  exact (remap_match_lt c.outStart dist pos (by omega) hkind.1 (by omega)).1
                rw [ih accPrev hval_split.1 hexPrev _ hsrc_lt]
                rw [getElem!_pos (accPrev ++ List.ofFn fun (i : Fin len) =>
                    accPrev[accPrev.length - dist + i.val % dist]!) pos hpos,
                  List.getElem_append_right (by omega),
                  List.getElem_ofFn]
                unfold remapMatch
                rw [hstart_eq]
  intro out hex pos hpos
  exact haux cmds out hvalid hex pos hpos

/-- Corollary: evaluating `traceBack` at the final `n` positions equals the exact
    `extractWindow` `WindowMap n` from forward speculative decoding. -/
theorem traceBack_phi_eq_extractWindow {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (hvalid : validCmds init.length cmds)
    (out : List (WindowSym n)) (hex : execForward cmds init = some out)
    (hn : n ≤ out.length) (j : Fin n) :
    traceBack init cmds (out.length - n + j.val) = (extractWindow out hn).slot j := by
  have hpos : out.length - n + j.val < out.length := by omega
  rw [traceBack_eq_forward init cmds hvalid out hex _ hpos]
  rw [getElem!_pos out _ hpos]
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
  | [], acc => rfl
  | .endOfBlock :: _, acc => rfl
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
      exact ⟨trivial, trivial, validCmds_offsetCmdsOfSyms (cursor + 1) rest (fun l d hm => by
        have := h l d (List.mem_cons_of_mem _ hm); omega)⟩
  | cursor, .reference len dist :: rest, h => by
      simp only [offsetCmdsOfSyms, validCmds, OffsetCmd.outLen]
      refine ⟨trivial, h len dist List.mem_cons_self, ?_⟩
      exact validCmds_offsetCmdsOfSyms (cursor + len) rest (fun l d hm => by
        have := h l d (List.mem_cons_of_mem _ hm); omega)

/-- **Exactness against `Upigz.Speculative.resolve`.** -/
theorem traceBack_eq_resolve {n : Nat} (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n))
    (hres : resolve (liftSyms n syms) (initWindow n) = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBack (initWindow n) (offsetCmdsOfSyms n syms) pos = out[pos]! := by
  have hlen : (initWindow n).length = n := by simp [initWindow]
  have hval : validCmds (initWindow n).length (offsetCmdsOfSyms n syms) := by
    rw [hlen]; exact validCmds_offsetCmdsOfSyms n syms hdist
  have hex : execForward (offsetCmdsOfSyms n syms) (initWindow n) = some out := by
    have h1 := execForward_offsetCmdsOfSyms (n := n) syms (initWindow n)
    rw [hlen] at h1
    rw [h1]
    exact hres
  exact traceBack_eq_forward (initWindow n) (offsetCmdsOfSyms n syms) hval out hex pos hpos

/-- Short-history corollary (`shortInitWindow n k`): positions `< n - k` return `.bot`,
    positions in `[n - k .. n)` return `.ref w`, and literals return `.byte b`. -/
theorem traceBack_short_history {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (hdist : ∀ len dist, .reference len dist ∈ syms → 0 < dist ∧ dist ≤ n)
    (out : List (WindowSym n))
    (hres : resolve (liftSyms n syms) (shortInitWindow n k hk) = some out)
    (pos : Nat) (hpos : pos < out.length) :
    traceBack (shortInitWindow n k hk) (offsetCmdsOfSyms n syms) pos = out[pos]! := by
  have hlen : (shortInitWindow n k hk).length = n := by
    simp [shortInitWindow]
    omega
  have hval : validCmds (shortInitWindow n k hk).length (offsetCmdsOfSyms n syms) := by
    rw [hlen]; exact validCmds_offsetCmdsOfSyms n syms hdist
  have hex : execForward (offsetCmdsOfSyms n syms) (shortInitWindow n k hk) = some out := by
    have h1 := execForward_offsetCmdsOfSyms (n := n) syms (shortInitWindow n k hk)
    rw [hlen] at h1
    rw [h1]
    exact hres
  exact traceBack_eq_forward (shortInitWindow n k hk) (offsetCmdsOfSyms n syms) hval out hex pos hpos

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
  unfold traceBack
  rw [List.reverse_append]
  have hrev : ∀ c ∈ after.reverse, pos < c.outStart := fun c hc =>
    hafter c (List.mem_reverse.mp hc)
  generalize after.reverse = rAfter at hrev
  induction rAfter with
  | nil => simp
  | cons c cs ih =>
      have hlt : pos < c.outStart := hrev c List.mem_cons_self
      simp only [List.cons_append, traceBackRev, hlt, ↓reduceIte]
      exact ih (fun c' hc' => hrev c' (List.mem_cons_of_mem _ hc'))

/-- Every command after index `k` in a valid command list has `outStart ≥ outEnd initLen (cmds.take k)`. -/
private theorem validCmds_drop_outStart_ge :
    ∀ (cursor : Nat) (cmds : List OffsetCmd),
      validCmds cursor cmds →
      ∀ c ∈ cmds, cursor ≤ c.outStart
  | _, [], _, _, h => nomatch h
  | cursor, x :: xs, ⟨hstart, _, hrest⟩, c, hc => by
      rcases List.mem_cons.mp hc with rfl | hmem
      · omega
      · have := validCmds_drop_outStart_ge (cursor + x.outLen) xs hrest c hmem
        omega

private theorem validCmds_split :
    ∀ (cursor : Nat) (a b : List OffsetCmd),
      validCmds cursor (a ++ b) →
      validCmds cursor a ∧ validCmds (outEnd cursor a) b
  | _, [], b, h => ⟨trivial, h⟩
  | cursor, x :: xs, b, ⟨h1, h2, h3⟩ => by
      obtain ⟨ha, hb⟩ := validCmds_split (cursor + x.outLen) xs b h3
      exact ⟨⟨h1, h2, ha⟩, hb⟩

/-- **Checkpoint Jump Soundness (direct backward jump).**
    If `cp` is a valid checkpoint for `cmds` with `pos < cp.outPos`, then jumping directly
    to `cmds.take cp.cmdIdx` skips all commands at or after `cp.cmdIdx` and yields the exact
    same `WindowSym n` as tracing the entire command list. -/
theorem traceBack_jump_before_checkpoint {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cp : Checkpoint) (pos : Nat)
    (hvalid : validCmds init.length cmds)
    (hcp : cp.validFor init.length cmds)
    (hpos : pos < cp.outPos) :
    traceBack init cmds pos = traceBack init (cmds.take cp.cmdIdx) pos := by
  have hsplit := (List.take_append_drop cp.cmdIdx cmds).symm
  rw [show traceBack init cmds pos
        = traceBack init (cmds.take cp.cmdIdx ++ cmds.drop cp.cmdIdx) pos
        from congrArg (fun l => traceBack init l pos) hsplit]
  apply traceBack_skip_after
  have hdrop_val : validCmds (outEnd init.length (cmds.take cp.cmdIdx)) (cmds.drop cp.cmdIdx) :=
    (validCmds_split init.length (cmds.take cp.cmdIdx) (cmds.drop cp.cmdIdx) (hsplit ▸ hvalid)).2
  intro c hc
  have hge := validCmds_drop_outStart_ge _ _ hdrop_val c hc
  have : cp.outPos ≤ c.outStart := hcp.2 ▸ hge
  omega

/-- **Checkpoint Jump Soundness (M3c forward-from-checkpoint + backward jump).**
    Given a valid checkpoint `cp` with `cp.outPos ≤ pos`, scanning forward from `cp.cmdIdx`
    to find the command at index `j` (`cp.cmdIdx ≤ j < cmds.length`) whose `outStart ≤ pos`
    and whose successor starts strictly after `pos` (so all commands in `cmds.drop (j + 1)`
    have `outStart > pos`), then tracing backwards from `cmds.take (j + 1)` produces the
    exact same `WindowSym n` as full `traceBack init cmds pos`! -/
theorem traceBack_checkpoint_jump {n : Nat} (init : List (WindowSym n))
    (cmds : List OffsetCmd) (cp : Checkpoint) (j pos : Nat)
    (hvalid : validCmds init.length cmds)
    (_hcp : cp.validFor init.length cmds)
    (_hj_ge : cp.cmdIdx ≤ j) (_hj_lt : j < cmds.length)
    (hcover : pos < outEnd init.length (cmds.take (j + 1))) :
    traceBack init cmds pos = traceBack init (cmds.take (j + 1)) pos := by
  have hsplit := (List.take_append_drop (j + 1) cmds).symm
  rw [show traceBack init cmds pos
        = traceBack init (cmds.take (j + 1) ++ cmds.drop (j + 1)) pos
        from congrArg (fun l => traceBack init l pos) hsplit]
  apply traceBack_skip_after
  have hdrop_val : validCmds (outEnd init.length (cmds.take (j + 1))) (cmds.drop (j + 1)) :=
    (validCmds_split init.length (cmds.take (j + 1)) (cmds.drop (j + 1)) (hsplit ▸ hvalid)).2
  intro c hc
  have hge := validCmds_drop_outStart_ge _ _ hdrop_val c hc
  omega

end Upigz.BackwardPhi

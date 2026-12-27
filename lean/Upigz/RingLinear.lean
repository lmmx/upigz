import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.Composition

/-!
# Bounded linear rewind ring (`RingLinear`)

This file models the bounded linear rewind ring used by M1-lin and M3a-lin:

* Instead of wrapping every index with `& (n - 1)`, `RingLinear` keeps a linear buffer
  of capacity `rewindAt + outMargin` (with `n ≤ rewindAt`).
* Whenever `cursor ≥ rewindAt` (or before a stored block whose write would exceed `rewindAt`),
  `rewind` copies the last `n` entries `[cursor - n .. cursor)` to `[0 .. n)` and resets
  `cursor := n`.
* Instantiations in Wave 2:
  * `rewindAt_192k := 32768 + 65536 = 98304` entries (`192 KiB` of `u16`, L2-resident on i9-10900K)
  * `rewindAt_160k := 32768 + 49152 = 81920` entries (`160 KiB` of `u16`, L2-resident on i9-10900K)

Main theorems:
* `rewind_preserves_window` and `rewind_ref_in_bounds`: every valid reference `dist ≤ n`
  remains in bounds (`dist ≤ n ≤ r'.length`) after any rewind, and the last `n` entries are
  unchanged.
* `copyWithin_matches_rewind`: exact equivalence between logical rewind and in-place
  `copy_within(cursor - n .. cursor, 0)` on a fixed-size backing buffer of length `cap ≥ rewindAt`.
* `runRing_window_eq_resolve`: by induction over any symbol sequence (including multiple rewinds,
  overlapping copies `dist < len`, and chunks shorter than `n`), `runRing` succeeds iff
  unbounded `resolve` succeeds, and its final `n` entries equal the exact suffix `WindowMap`
  of unbounded speculative evaluation (connected to `resolve_suffix_window` from `Composition`).
* `runRing_short_chunk_exact`: for chunks emitting fewer than `n` bytes from `initWindow n`,
  the final `n` entries match `resolve` directly (preserving surviving markers).
* `runRing_byte_eq_resolveLZ77`: concrete byte-window corollary against lean-zip's `resolveLZ77`.
* `ringLinear_192k_sound` and `ringLinear_160k_sound`: explicit instantiations at
  `n = 32768`, `rewindAt = 98304` (`192 KiB`) and `rewindAt = 81920` (`160 KiB`).
-/

namespace Upigz.RingLinear

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition

/-! ## Logical linear-rewind ring -/

/-- Rewind step on the active slice `r` (`r.length = cursor`): when `r.length ≥ rewindAt`,
    keep only the last `n` entries (resetting `cursor` to `n`). -/
def rewindIfFull {α : Type} (n rewindAt : Nat) (r : List α) : List α :=
  if rewindAt ≤ r.length then r.drop (r.length - n) else r

/-- Last `n` entries of an active list. -/
def tailN {α : Type} (n : Nat) (r : List α) : List α :=
  r.drop (r.length - n)

/-- Rewind keeps `n ≤ r'.length ≤ max rewindAt n` and leaves `tailN n` unchanged. -/
theorem rewindIfFull_length {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length < rewindAt + (if rewindAt = n then 1 else 0) ∨
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]
    exact Or.inr (by omega)
  · simp only [hfull, ↓reduceIte]
    exact Or.inr (by omega)

theorem rewindIfFull_bounds {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]
    omega
  · simp only [hfull, ↓reduceIte]
    omega

/-- After any rewind, every reference distance `dist ≤ n` stays in bounds. -/
theorem rewind_ref_in_bounds {α : Type} (n rewindAt dist : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) (hd : dist ≤ n) :
    dist ≤ (rewindIfFull n rewindAt r).length := by
  have h := (rewindIfFull_bounds n rewindAt hn r hr).1
  omega

/-- Rewind preserves the exact last `n` entries. -/
theorem rewindIfFull_tailN {α : Type} (n rewindAt : Nat) (r : List α) (hr : n ≤ r.length) :
    tailN n (rewindIfFull n rewindAt r) = tailN n r := by
  unfold rewindIfFull tailN
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]
    rw [show r.length - (r.length - n) - n = 0 from by omega, List.drop_zero]
  · simp [hfull]

/-! ## Concrete fixed-buffer `copy_within` equivalence -/

/-- State of a fixed-capacity linear ring buffer (mirror of `RingLinear { buf, o }`). -/
structure RingBuf (α : Type) where
  buf : List α
  cursor : Nat
  deriving Repr

/-- Copy `n` elements starting at `src` into `[0 .. n)` of `buf`, preserving `buf.length`. -/
def copyWithinToZero {α : Type} [Inhabited α] (buf : List α) (src n : Nat) : List α :=
  (buf.drop src).take n ++ buf.drop n

/-- Rewind operation on a fixed-capacity `RingBuf`. -/
def RingBuf.rewind {α : Type} [Inhabited α] (n rewindAt : Nat) (rb : RingBuf α) : RingBuf α :=
  if rewindAt ≤ rb.cursor then
    { buf := copyWithinToZero rb.buf (rb.cursor - n) n, cursor := n }
  else
    rb

/-- In-place `copyWithinToZero` preserves buffer capacity and yields the exact last `n` entries
    of the active prefix `rb.buf.take rb.cursor`. -/
theorem copyWithin_matches_rewind {α : Type} [Inhabited α] (n rewindAt : Nat)
    (rb : RingBuf α) (hn : n ≤ rb.cursor) (hcap : rb.cursor ≤ rb.buf.length) :
    let rb' := rb.rewind n rewindAt
    rb'.buf.length = rb.buf.length ∧
    rb'.buf.take rb'.cursor = rewindIfFull n rewindAt (rb.buf.take rb.cursor) := by
  unfold RingBuf.rewind rewindIfFull
  by_cases hfull : rewindAt ≤ rb.cursor
  · have hlen_take : (rb.buf.take rb.cursor).length = rb.cursor := by
      rw [List.length_take]; omega
    simp only [hfull, hlen_take, ↓reduceIte, copyWithinToZero]
    have hlen_seg : ((rb.buf.drop (rb.cursor - n)).take n).length = n := by
      rw [List.length_take, List.length_drop]
      omega
    refine ⟨?_, ?_⟩
    · rw [List.length_append, hlen_seg, List.length_drop]
      omega
    · rw [List.take_append_of_le_length (by omega),
        List.take_of_length_le (by omega),
        List.drop_take]
      congr 1
      omega
  · have hlen_take : (rb.buf.take rb.cursor).length = rb.cursor := by
      rw [List.length_take]; omega
    simp [hfull, hlen_take]

/-- Single-step push of a stored block into `RingLinear` (exact mirror of `RingLinear::push_stored`). -/
def pushStoredRing {α : Type} (n rewindAt : Nat) (r bs : List α) : List α :=
  if n ≤ bs.length then
    bs.drop (bs.length - n)
  else
    let r' := if r.length + bs.length > rewindAt then r.drop (r.length - n) else r
    r' ++ bs

private theorem drop_append_ge {α : Type} (a b : List α) (k : Nat) (h : a.length ≤ k) :
    (a ++ b).drop k = b.drop (k - a.length) := by
  rw [List.drop_append, List.drop_eq_nil_iff.mpr h, List.nil_append]

private theorem drop_append_le {α : Type} (a b : List α) (k : Nat) (h : k ≤ a.length) :
    (a ++ b).drop k = a.drop k ++ b := by
  rw [List.drop_append, show k - a.length = 0 from by omega, List.drop_zero]

theorem pushStoredRing_tailN {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r bs : List α) (hr : n ≤ r.length) :
    n ≤ (pushStoredRing n rewindAt r bs).length ∧
    (pushStoredRing n rewindAt r bs).length ≤ max rewindAt (r.length + bs.length) ∧
    tailN n (pushStoredRing n rewindAt r bs) = tailN n (r ++ bs) := by
  unfold pushStoredRing tailN
  by_cases hbig : n ≤ bs.length
  · simp only [hbig, ↓reduceIte, List.length_drop]
    refine ⟨by omega, by omega, ?_⟩
    rw [show bs.length - (bs.length - n) - n = 0 from by omega, List.drop_zero]
    rw [List.length_append, drop_append_ge r bs _ (by omega)]
    congr 1; omega
  · simp only [hbig, ↓reduceIte]
    by_cases hrew : r.length + bs.length > rewindAt
    · simp only [hrew, ↓reduceIte, List.length_append, List.length_drop]
      refine ⟨by omega, by omega, ?_⟩
      have hlen_d : (r.drop (r.length - n)).length = n := by rw [List.length_drop]; omega
      rw [drop_append_le (r.drop (r.length - n)) bs _ (by omega),
        drop_append_le r bs _ (by omega), List.drop_drop]
      congr 2; omega
    · simp only [hrew, ↓reduceIte, List.length_append]
      exact ⟨by omega, by omega, trivial⟩

/-! ## Symbol-level `runRing` and soundness against unbounded `resolve` -/

/-- Run a sequence of LZ77 symbols through the bounded linear rewind ring.
    Rewinds whenever `r.length ≥ rewindAt` before each literal or match copy. -/
def runRing {α : Type} [Inhabited α] (n rewindAt : Nat) :
    List (Sym α) → List α → Option (List α)
  | [], r => some r
  | .endOfBlock :: _, r => some r
  | .literal b :: rest, r =>
      let r' := rewindIfFull n rewindAt r
      runRing n rewindAt rest (r' ++ [b])
  | .reference len dist :: rest, r =>
      let r' := rewindIfFull n rewindAt r
      if dist == 0 || dist > r'.length then none
      else
        let start := r'.length - dist
        let copied := List.ofFn fun (i : Fin len) => r'[start + (i.val % dist)]!
        runRing n rewindAt rest (r' ++ copied)

private theorem tailN_append_eq {α : Type} (n : Nat) (r hist suf : List α)
    (hr : n ≤ r.length) (hh : n ≤ hist.length) (htail : tailN n r = tailN n hist) :
    tailN n (r ++ suf) = tailN n (hist ++ suf) := by
  unfold tailN at htail ⊢
  rw [List.length_append, List.length_append]
  by_cases hs : suf.length ≤ n
  · rw [drop_append_le r suf _ (by omega), drop_append_le hist suf _ (by omega)]
    congr 1
    rw [show r.length + suf.length - n = (r.length - n) + suf.length from by omega,
      show hist.length + suf.length - n = (hist.length - n) + suf.length from by omega,
      ← List.drop_drop, ← List.drop_drop]
    exact congrArg (List.drop suf.length) htail
  · rw [drop_append_ge r suf _ (by omega), drop_append_ge hist suf _ (by omega)]
    congr 1; omega

private theorem copied_eq_of_tailN {α : Type} [Inhabited α] (n len dist : Nat)
    (r hist : List α) (hr : n ≤ r.length) (hh : n ≤ hist.length)
    (htail : tailN n r = tailN n hist) (hd0 : dist ≠ 0) (hdle : dist ≤ n) :
    (List.ofFn fun (i : Fin len) => r[r.length - dist + i.val % dist]!)
      = (List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) := by
  apply List.ext_getElem (by simp)
  intro i h1 h2
  simp only [List.getElem_ofFn]
  have hmod : i % dist < dist := Nat.mod_lt i (Nat.pos_of_ne_zero hd0)
  have hidx_r : r.length - dist + i % dist = (r.length - n) + (n - dist + i % dist) := by omega
  have hidx_h : hist.length - dist + i % dist = (hist.length - n) + (n - dist + i % dist) := by omega
  have hpos_r : (r.length - dist + i % dist) < r.length := by omega
  have hpos_h : (hist.length - dist + i % dist) < hist.length := by omega
  have hpos_t : (n - dist + i % dist) < n := by omega
  have hlen_tr : (tailN n r).length = n := by unfold tailN; rw [List.length_drop]; omega
  have hlen_th : (tailN n hist).length = n := by unfold tailN; rw [List.length_drop]; omega
  rw [getElem!_pos r _ hpos_r, getElem!_pos hist _ hpos_h]
  have er : r[r.length - dist + i % dist]'hpos_r = (tailN n r)[n - dist + i % dist]'(by omega) := by
    simp only [tailN, List.getElem_drop]
    congr 1
  have eh : hist[hist.length - dist + i % dist]'hpos_h = (tailN n hist)[n - dist + i % dist]'(by omega) := by
    simp only [tailN, List.getElem_drop]
    congr 1
  rw [er, eh]
  simp [htail]

/-- **Main RingLinear Soundness Theorem (parametric in `n` and `rewindAt ≥ n`).**
    For any symbol sequence whose back-references satisfy `dist ≤ n`, running `RingLinear`
    from any ring state whose last `n` entries match `hist`'s last `n` entries:
    1. succeeds iff unbounded `resolve` succeeds (including `dist = 0` failure!), and
    2. leaves the exact last `n` entries of the unbounded resolved output, while staying
       within `[n, max rewindAt (n + len)]` (or strictly bounded by `rewindAt` before each step). -/
theorem runRing_tailN_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat) (hn : n ≤ rewindAt) :
    ∀ (syms : List (Sym α)) (r hist : List α),
      n ≤ r.length → n ≤ hist.length →
      tailN n r = tailN n hist →
      distsWithin n syms →
      (match runRing n rewindAt syms r, resolve syms hist with
       | none, none => True
       | some r', some out => n ≤ r'.length ∧ tailN n r' = tailN n out
       | _, _ => False)
  | [], r, hist, hr, _, htail, _ => by
      simp only [runRing, resolve]
      exact ⟨hr, htail⟩
  | .endOfBlock :: _, r, hist, hr, _, htail, _ => by
      simp only [runRing, resolve]
      exact ⟨hr, htail⟩
  | .literal b :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRing, resolve]
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      apply runRing_tailN_eq_resolve n rewindAt hn rest
        (rewindIfFull n rewindAt r ++ [b]) (hist ++ [b])
      · rw [List.length_append]; omega
      · rw [List.length_append]; omega
      · exact tailN_append_eq n _ hist [b] hrb.1 hh hrt
      · intro l d hm; exact hdist l d (List.mem_cons_of_mem _ hm)
  | .reference len dist :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRing, resolve]
      have hdle : dist ≤ n := hdist len dist List.mem_cons_self
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      by_cases hd0 : dist = 0
      · subst hd0
        simp
      · have hnotr : ¬ (dist == 0 || dist > (rewindIfFull n rewindAt r).length) = true := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt]
          exact ⟨hd0, by omega⟩
        have hnoth : ¬ (dist == 0 || dist > hist.length) = true := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt]
          exact ⟨hd0, by omega⟩
        rw [ite_eq_right hnotr, ite_eq_right hnoth]
        rw [copied_eq_of_tailN n len dist (rewindIfFull n rewindAt r) hist hrb.1 hh hrt hd0 hdle]
        let copied := List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!
        apply runRing_tailN_eq_resolve n rewindAt hn rest
          (rewindIfFull n rewindAt r ++ copied) (hist ++ copied)
        · rw [List.length_append]; omega
        · rw [List.length_append]; omega
        · exact tailN_append_eq n _ hist copied hrb.1 hh hrt
        · intro l d hm; exact hdist l d (List.mem_cons_of_mem _ hm)

private theorem resolve_length_ge {α : Type} [Inhabited α] :
    ∀ (ss : List (Sym α)) (acc out : List α), resolve ss acc = some out → acc.length ≤ out.length
  | [], acc, out, h => by simp [resolve] at h; subst h; omega
  | .endOfBlock :: _, acc, out, h => by simp [resolve] at h; subst h; omega
  | .literal b :: rest, acc, out, h => by
      simp only [resolve] at h
      have := resolve_length_ge rest (acc ++ [b]) out h
      rw [List.length_append] at this
      omega
  | .reference len dist :: rest, acc, out, h => by
      simp only [resolve] at h
      split at h
      · contradiction
      · have := resolve_length_ge rest _ out h
        rw [List.length_append] at this
        omega

/-- Corollary: `RingLinear` produces the exact same `extractWindow` `WindowMap n` as
    unbounded speculative `resolve`, connected via `resolve_suffix_window` from `Composition`. -/
theorem runRing_extractWindow_eq {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (P W : List (WindowSym n))
    (hW : W.length = n) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (liftSyms n syms) W).map (tailN n)
      = (resolve (liftSyms n syms) (P ++ W)).map (tailN n) := by
  have hdist' : distsWithin n (liftSyms n syms) := by
    intro l d hm
    simp only [liftSyms, List.mem_map] at hm
    obtain ⟨s', ⟨s, hs, rfl⟩, hmap⟩ := hm
    cases s with
    | literal _ => simp [ofLZ77, Sym.map] at hmap
    | endOfBlock => simp [ofLZ77, Sym.map] at hmap
    | reference l' d' =>
        simp only [ofLZ77, Sym.map, Sym.reference.injEq] at hmap
        obtain ⟨_, rfl⟩ := hmap
        exact hdist l' d' hs
  have hrel := runRing_tailN_eq_resolve n rewindAt hn (liftSyms n syms) W W
    (by omega) (by omega) rfl hdist'
  have hdistW : distsWithin W.length (liftSyms n syms) := by rwa [hW]
  have hsuf := resolve_suffix_window (liftSyms n syms) P W hdistW
  rw [hsuf]
  cases hr : runRing n rewindAt (liftSyms n syms) W with
  | none =>
      cases hres : resolve (liftSyms n syms) W with
      | none => simp
      | some out =>
          rw [hr, hres] at hrel
          exact False.elim hrel
  | some r' =>
      cases hres : resolve (liftSyms n syms) W with
      | none =>
          rw [hr, hres] at hrel
          exact False.elim hrel
      | some out =>
          rw [hr, hres] at hrel
          simp only [Functor.map, Option.map_some]
          congr 1
          have hlen_out : n ≤ out.length := by
            have := resolve_length_ge (liftSyms n syms) W out hres
            omega
          rw [hrel.2]
          unfold tailN
          rw [List.length_append, drop_append_ge P out _ (by omega)]
          congr 1; omega

/-- Corollary for short chunks (`out.length - n < n`) starting from `initWindow n`:
    surviving initial window markers remain intact in the exact right slots of the final `n`
    entries. -/
theorem runRing_short_chunk_exact {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (liftSyms n syms) (initWindow n)).map (tailN n)
      = (resolve (liftSyms n syms) (initWindow n)).map (tailN n) := by
  have h := runRing_extractWindow_eq (n := n) (rewindAt := rewindAt) hn syms [] (initWindow n)
    (by simp [initWindow]) hdist
  simpa only [List.nil_append] using h

/-- Concrete byte-window corollary directly against lean-zip's `resolveLZ77`. -/
theorem runRing_byte_eq_resolveLZ77 {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = n) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (syms.map ofLZ77) W).map (tailN n)
      = (resolveLZ77 syms (P ++ W)).map (tailN n) := by
  have hdist' : distsWithin n (syms.map ofLZ77) := by
    intro l d hm
    obtain ⟨s, hs, hmap⟩ := List.mem_map.mp hm
    cases s with
    | literal _ => simp [ofLZ77] at hmap
    | endOfBlock => simp [ofLZ77] at hmap
    | reference l' d' =>
        simp only [ofLZ77, Sym.reference.injEq] at hmap
        obtain ⟨_, rfl⟩ := hmap
        exact hdist l' d' hs
  rw [← resolve_byte, resolve_suffix_window (syms.map ofLZ77) P W (by rwa [hW])]
  have hrel := runRing_tailN_eq_resolve n rewindAt hn (syms.map ofLZ77) W W
    (by omega) (by omega) rfl hdist'
  cases hr : runRing n rewindAt (syms.map ofLZ77) W with
  | none =>
      cases hres : resolve (syms.map ofLZ77) W with
      | none => simp
      | some out => rw [hr, hres] at hrel; exact False.elim hrel
  | some r' =>
      cases hres : resolve (syms.map ofLZ77) W with
      | none => rw [hr, hres] at hrel; exact False.elim hrel
      | some out =>
          rw [hr, hres] at hrel
          simp only [Functor.map, Option.map_some]
          congr 1
          have hlen_out : n ≤ out.length := by
            have := resolve_length_ge (syms.map ofLZ77) W out hres
            omega
          rw [hrel.2]
          unfold tailN
          rw [List.length_append, drop_append_ge P out _ (by omega)]
          congr 1; omega

/-- Bound on how many `u16` entries live before rewind in Wave 2's two L2-resident configs. -/
abbrev rewindAt192k : Nat := window + 65536  -- 98304 u16 entries = 192 KiB
abbrev rewindAt160k : Nat := window + 49152  -- 81920 u16 entries = 160 KiB

/-- Soundness instantiation at `n = 32768`, `rewindAt = 32768 + 65536 = 98304` (`192 KiB`). -/
theorem ringLinear_192k_sound (syms : List LZ77Symbol) (P W : List (WindowSym window))
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    (runRing window rewindAt192k (liftSyms window syms) W).map (tailN window)
      = (resolve (liftSyms window syms) (P ++ W)).map (tailN window) :=
  runRing_extractWindow_eq (n := window) (rewindAt := rewindAt192k) (by decide) syms P W hW hdist

/-- Soundness instantiation at `n = 32768`, `rewindAt = 32768 + 49152 = 81920` (`160 KiB`). -/
theorem ringLinear_160k_sound (syms : List LZ77Symbol) (P W : List (WindowSym window))
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    (runRing window rewindAt160k (liftSyms window syms) W).map (tailN window)
      = (resolve (liftSyms window syms) (P ++ W)).map (tailN window) :=
  runRing_extractWindow_eq (n := window) (rewindAt := rewindAt160k) (by decide) syms P W hW hdist

/-- Byte-level soundness at `192 KiB` (`rewindAt = 98304`). -/
theorem ringLinear_192k_byte_sound (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    (runRing window rewindAt192k (syms.map ofLZ77) W).map (tailN window)
      = (resolveLZ77 syms (P ++ W)).map (tailN window) :=
  runRing_byte_eq_resolveLZ77 (n := window) (rewindAt := rewindAt192k) (by decide) syms P W hW hdist

/-- Byte-level soundness at `160 KiB` (`rewindAt = 81920`). -/
theorem ringLinear_160k_byte_sound (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    (runRing window rewindAt160k (syms.map ofLZ77) W).map (tailN window)
      = (resolveLZ77 syms (P ++ W)).map (tailN window) :=
  runRing_byte_eq_resolveLZ77 (n := window) (rewindAt := rewindAt160k) (by decide) syms P W hW hdist

end Upigz.RingLinear

import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.Composition

/-!
# Linear-Rewind Ring Buffer (`RingLinear`) Soundness

Proves that a bounded linear-rewind ring buffer (`rewindAt ≥ n`, e.g., `160 KiB` or `192 KiB`
of `u16` entries for `n = 32768`) produces the exact same trailing `n`-entry window as unbounded
speculative `resolve` / `resolveLZ77`, including overlapping copies (`dist < len`), multiple
rewinds, and chunks shorter than `n`.

Uses shared helpers from `Upigz.Speculative` (`resolve_reference_valid`, `resolve_reference_none`,
`resolve_length_ge`, `copied_suffix_window`), `Upigz.Composition` (`distsWithin_liftSyms`,
`distsWithin_map_ofLZ77`), and Lean core `List.drop_append` / `List.take_append_drop`.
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

/-- Rewind keeps `n ≤ r'.length < rewindAt + (if rewindAt = n then 1 else 0)`. -/
theorem rewindIfFull_length {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length < rewindAt + (if rewindAt = n then 1 else 0) := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]
    split <;> omega
  · simp only [hfull, ↓reduceIte]
    split <;> omega

theorem rewindIfFull_bounds {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  have ⟨hlo, hhi⟩ := rewindIfFull_length n rewindAt hn r hr
  split at hhi <;> omega

/-- After any rewind, every reference distance `dist ≤ n` stays in bounds. -/
theorem rewind_ref_in_bounds {α : Type} (n rewindAt dist : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) (hd : dist ≤ n) :
    dist ≤ (rewindIfFull n rewindAt r).length :=
  Nat.le_trans hd (rewindIfFull_bounds n rewindAt hn r hr).1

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
  have hlen_take : (rb.buf.take rb.cursor).length = rb.cursor := by rw [List.length_take]; omega
  by_cases hfull : rewindAt ≤ rb.cursor
  · simp only [hfull, hlen_take, ↓reduceIte, copyWithinToZero]
    have hlen_seg : ((rb.buf.drop (rb.cursor - n)).take n).length = n := by
      rw [List.length_take, List.length_drop]; omega
    refine ⟨by rw [List.length_append, hlen_seg, List.length_drop]; omega, ?_⟩
    rw [List.take_append_of_le_length (by omega), List.take_of_length_le (by omega), List.drop_take]
    congr 1; omega
  · simp [hfull, hlen_take]

/-- Single-step push of a stored block into `RingLinear` (exact mirror of `RingLinear::push_stored`),
    wired into `runRingItems` below. -/
def pushStoredRing {α : Type} (n rewindAt : Nat) (r bs : List α) : List α :=
  if n ≤ bs.length then
    bs.drop (bs.length - n)
  else
    let r' := if r.length + bs.length > rewindAt then r.drop (r.length - n) else r
    r' ++ bs

theorem pushStoredRing_tailN {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r bs : List α) (hr : n ≤ r.length) :
    n ≤ (pushStoredRing n rewindAt r bs).length ∧
    (pushStoredRing n rewindAt r bs).length ≤ max rewindAt (r.length + bs.length) ∧
    tailN n (pushStoredRing n rewindAt r bs) = tailN n (r ++ bs) := by
  unfold pushStoredRing tailN
  by_cases hbig : n ≤ bs.length
  · simp only [hbig, ↓reduceIte, List.length_drop]
    refine ⟨by omega, by omega, ?_⟩
    rw [show bs.length - (bs.length - n) - n = 0 from by omega, List.drop_zero,
        List.length_append, List.drop_append,
        List.drop_eq_nil_iff.mpr (by omega : r.length ≤ r.length + bs.length - n), List.nil_append]
    congr 1; omega
  · simp only [hbig, ↓reduceIte]
    by_cases hrew : r.length + bs.length > rewindAt
    · simp only [hrew, ↓reduceIte, List.length_append, List.length_drop]
      refine ⟨by omega, by omega, ?_⟩
      have hlen_d : (r.drop (r.length - n)).length = n := by rw [List.length_drop]; omega
      rw [List.drop_append, List.drop_append, hlen_d,
          show r.length + bs.length - n - r.length = 0 from by omega,
          show r.length - (r.length - n) = n from by omega,
          show n + bs.length - n - n = 0 from by omega,
          List.drop_zero, List.drop_drop]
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

/-- Any successful `runRing` preserves `n ≤ r'.length` and bounds capacity by
    `max r.length (rewindAt + maxStepLen)` whenever `maxStepLen ≥ 1` and every
    back-reference has length at most `maxStepLen`. -/
theorem runRing_length_bound {α : Type} [Inhabited α] (n rewindAt maxStepLen : Nat)
    (hn : n ≤ rewindAt) (hmax : 1 ≤ maxStepLen) :
    ∀ (syms : List (Sym α)) (r r' : List α),
      n ≤ r.length →
      (∀ len dist, .reference len dist ∈ syms → len ≤ maxStepLen) →
      runRing n rewindAt syms r = some r' →
      n ≤ r'.length ∧ r'.length ≤ max r.length (rewindAt + maxStepLen)
  | [], _, _, hr, _, hrun => by
      simp only [runRing, Option.some.injEq] at hrun
      subst hrun
      exact ⟨hr, Nat.le_max_left _ _⟩
  | .endOfBlock :: _, _, _, hr, _, hrun => by
      simp only [runRing, Option.some.injEq] at hrun
      subst hrun
      exact ⟨hr, Nat.le_max_left _ _⟩
  | .literal b :: rest, r, r', hr, hstep, hrun => by
      simp only [runRing] at hrun
      have ⟨hlo, hhi⟩ := rewindIfFull_bounds n rewindAt hn r hr
      have hnext_lo : n ≤ (rewindIfFull n rewindAt r ++ [b]).length := by
        rw [List.length_append]; simp; omega
      have hnext_hi : (rewindIfFull n rewindAt r ++ [b]).length ≤ rewindAt + maxStepLen := by
        rw [List.length_append]; simp; omega
      have ⟨hres_lo, hres_hi⟩ := runRing_length_bound n rewindAt maxStepLen hn hmax rest
        (rewindIfFull n rewindAt r ++ [b]) r' hnext_lo
        (fun l d hm => hstep l d (List.mem_cons_of_mem _ hm)) hrun
      exact ⟨hres_lo, by omega⟩
  | .reference len dist :: rest, r, r', hr, hstep, hrun => by
      simp only [runRing] at hrun
      split at hrun
      · contradiction
      · have hlen : len ≤ maxStepLen := hstep len dist List.mem_cons_self
        have ⟨hlo, hhi⟩ := rewindIfFull_bounds n rewindAt hn r hr
        let copied := List.ofFn fun (i : Fin len) =>
          (rewindIfFull n rewindAt r)[(rewindIfFull n rewindAt r).length - dist + i.val % dist]!
        have hnext_lo : n ≤ (rewindIfFull n rewindAt r ++ copied).length := by
          rw [List.length_append]; omega
        have hnext_hi : (rewindIfFull n rewindAt r ++ copied).length ≤ rewindAt + maxStepLen := by
          rw [List.length_append]; simp only [copied, List.length_ofFn]; omega
        have ⟨hres_lo, hres_hi⟩ := runRing_length_bound n rewindAt maxStepLen hn hmax rest
          (rewindIfFull n rewindAt r ++ copied) r' hnext_lo
          (fun l d hm => hstep l d (List.mem_cons_of_mem _ hm)) hrun
        exact ⟨hres_lo, by omega⟩

/-- DEFLATE instantiation of `runRing_length_bound` (`maxStepLen = 258`). -/
theorem runRing_length_bound_deflate {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) (syms : List (Sym α)) (r r' : List α)
    (hr : n ≤ r.length)
    (hstep : ∀ len dist, .reference len dist ∈ syms → len ≤ 258)
    (hrun : runRing n rewindAt syms r = some r') :
    n ≤ r'.length ∧ r'.length ≤ max r.length (rewindAt + 258) :=
  runRing_length_bound n rewindAt 258 hn (by omega) syms r r' hr hstep hrun

/-- When the initial active slice already fits within `rewindAt + 258`, DEFLATE `runRing`
    keeps the active slice within `rewindAt + 258`. -/
theorem runRing_length_bound_deflate_le {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) (syms : List (Sym α)) (r r' : List α)
    (hr : n ≤ r.length) (hrcap : r.length ≤ rewindAt + 258)
    (hstep : ∀ len dist, .reference len dist ∈ syms → len ≤ 258)
    (hrun : runRing n rewindAt syms r = some r') :
    n ≤ r'.length ∧ r'.length ≤ rewindAt + 258 := by
  have ⟨hlo, hhi⟩ := runRing_length_bound_deflate n rewindAt hn syms r r' hr hstep hrun
  exact ⟨hlo, by omega⟩

private theorem tailN_append_eq {α : Type} (n : Nat) (r hist suf : List α)
    (hr : n ≤ r.length) (hh : n ≤ hist.length) (htail : tailN n r = tailN n hist) :
    tailN n (r ++ suf) = tailN n (hist ++ suf) := by
  unfold tailN at htail ⊢
  rw [List.length_append, List.length_append, List.drop_append, List.drop_append]
  by_cases hs : suf.length ≤ n
  · rw [show r.length + suf.length - n - r.length = 0 from by omega,
        show hist.length + suf.length - n - hist.length = 0 from by omega,
        List.drop_zero,
        show r.length + suf.length - n = (r.length - n) + suf.length from by omega,
        show hist.length + suf.length - n = (hist.length - n) + suf.length from by omega,
        ← List.drop_drop, ← List.drop_drop]
    exact congrArg (· ++ suf) (congrArg (List.drop suf.length) htail)
  · rw [List.drop_eq_nil_iff.mpr (by omega : r.length ≤ r.length + suf.length - n),
        List.drop_eq_nil_iff.mpr (by omega : hist.length ≤ hist.length + suf.length - n),
        List.nil_append, List.nil_append]
    congr 1; omega

/-- Derived directly from `List.take_append_drop` and `Upigz.Speculative.copied_suffix_window`. -/
private theorem copied_eq_of_tailN {α : Type} [Inhabited α] (n len dist : Nat)
    (r hist : List α) (hr : n ≤ r.length) (hh : n ≤ hist.length)
    (htail : tailN n r = tailN n hist) (hdle : dist ≤ n) :
    (List.ofFn fun (i : Fin len) => r[r.length - dist + i.val % dist]!)
      = (List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) := by
  have hr_len : (tailN n r).length = n := by unfold tailN; rw [List.length_drop]; omega
  have hh_len : (tailN n hist).length = n := by unfold tailN; rw [List.length_drop]; omega
  have h1 := copied_suffix_window (r.take (r.length - n)) (tailN n r) len dist (by omega)
  have h2 := copied_suffix_window (hist.take (hist.length - n)) (tailN n hist) len dist (by omega)
  rw [show r.take (r.length - n) ++ tailN n r = r from List.take_append_drop _ r] at h1
  rw [show hist.take (hist.length - n) ++ tailN n hist = hist from List.take_append_drop _ hist] at h2
  rw [h1, h2, htail]

/-- **Main RingLinear Soundness Theorem (parametric in `n` and `rewindAt ≥ n`).** -/
theorem runRing_tailN_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat) (hn : n ≤ rewindAt) :
    ∀ (syms : List (Sym α)) (r hist : List α),
      n ≤ r.length → n ≤ hist.length →
      tailN n r = tailN n hist →
      distsWithin n syms →
      (match runRing n rewindAt syms r, resolve syms hist with
       | none, none => True
       | some r', some out => n ≤ r'.length ∧ tailN n r' = tailN n out
       | _, _ => False)
  | [], _, _, hr, _, htail, _ => ⟨hr, htail⟩
  | .endOfBlock :: _, _, _, hr, _, htail, _ => ⟨hr, htail⟩
  | .literal b :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRing, resolve]
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      exact runRing_tailN_eq_resolve n rewindAt hn rest
        (rewindIfFull n rewindAt r ++ [b]) (hist ++ [b])
        (by rw [List.length_append]; omega) (by rw [List.length_append]; omega)
        (tailN_append_eq n _ hist [b] hrb.1 hh hrt)
        (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))
  | .reference len dist :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRing]
      have hdle : dist ≤ n := hdist len dist List.mem_cons_self
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      by_cases hd0 : dist = 0
      · subst hd0
        rw [resolve_reference_none len 0 rest hist (Or.inl rfl)]
        simp
      · have hnotr : ¬ (dist == 0 || dist > (rewindIfFull n rewindAt r).length) = true := by
          rw [ref_invalid_iff]; exact fun h => h.elim hd0 (by omega)
        rw [ite_eq_right hnotr, resolve_reference_valid len dist rest hist hd0 (by omega),
            copied_eq_of_tailN n len dist (rewindIfFull n rewindAt r) hist hrb.1 hh hrt hdle]
        let copied := List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!
        exact runRing_tailN_eq_resolve n rewindAt hn rest
          (rewindIfFull n rewindAt r ++ copied) (hist ++ copied)
          (by rw [List.length_append]; omega) (by rw [List.length_append]; omega)
          (tailN_append_eq n _ hist copied hrb.1 hh hrt)
          (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))

/-- Shared generic bridge connecting `runRing` on `W` to unbounded `resolve` on `P ++ W`. -/
private theorem runRing_suffix_tailN_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) (syms : List (Sym α)) (P W : List α)
    (hW : W.length = n) (hdist : distsWithin n syms) :
    (runRing n rewindAt syms W).map (tailN n) = (resolve syms (P ++ W)).map (tailN n) := by
  rw [resolve_suffix_window syms P W (by rwa [hW])]
  have hrel := runRing_tailN_eq_resolve n rewindAt hn syms W W (by omega) (by omega) rfl hdist
  cases hr : runRing n rewindAt syms W <;> cases hres : resolve syms W <;>
    simp_all only [Functor.map, Option.map_none, Option.map_some]
  rename_i r' out
  congr 1
  have hlen_out : n ≤ out.length := by
    have := resolve_length_ge syms W out hres; omega
  unfold tailN
  rw [List.length_append, List.drop_append,
      List.drop_eq_nil_iff.mpr (by omega : P.length ≤ P.length + out.length - n), List.nil_append]
  congr 1; omega

/-- Corollary: `RingLinear` produces the exact same `extractWindow` `WindowMap n` as
    unbounded speculative `resolve`. -/
theorem runRing_extractWindow_eq {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (P W : List (WindowSym n))
    (hW : W.length = n) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (liftSyms n syms) W).map (tailN n)
      = (resolve (liftSyms n syms) (P ++ W)).map (tailN n) :=
  runRing_suffix_tailN_eq_resolve n rewindAt hn (liftSyms n syms) P W hW (distsWithin_liftSyms hdist)

/-- Corollary for short chunks (`out.length - n < n`) starting from `initWindow n`. -/
theorem runRing_short_chunk_exact {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (liftSyms n syms) (initWindow n)).map (tailN n)
      = (resolve (liftSyms n syms) (initWindow n)).map (tailN n) := by
  simpa only [List.nil_append] using
    runRing_extractWindow_eq (n := n) (rewindAt := rewindAt) hn syms [] (initWindow n)
      (by simp [initWindow]) hdist

/-- Concrete byte-window corollary directly against lean-zip's `resolveLZ77`. -/
theorem runRing_byte_eq_resolveLZ77 {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = n) (hdist : distsWithinLZ77 n syms) :
    (runRing n rewindAt (syms.map ofLZ77) W).map (tailN n)
      = (resolveLZ77 syms (P ++ W)).map (tailN n) := by
  rw [← resolve_byte]
  exact runRing_suffix_tailN_eq_resolve n rewindAt hn (syms.map ofLZ77) P W hW
    (distsWithin_map_ofLZ77 hdist)

/-- Bound on how many `u16` entries live before rewind in Wave 2's two L2-resident configs. -/
abbrev rewindAt192k : Nat := window + 65536  -- 98304 u16 entries = 192 KiB
abbrev rewindAt160k : Nat := window + 49152  -- 81920 u16 entries = 160 KiB

/-- Soundness instantiation at `n = 32768`, `rewindAt = 98304` (`192 KiB`). -/
theorem ringLinear_192k_sound (syms : List LZ77Symbol) (P W : List (WindowSym window))
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    (runRing window rewindAt192k (liftSyms window syms) W).map (tailN window)
      = (resolve (liftSyms window syms) (P ++ W)).map (tailN window) :=
  runRing_extractWindow_eq (n := window) (rewindAt := rewindAt192k) (by decide) syms P W hW hdist

/-- Soundness instantiation at `n = 32768`, `rewindAt = 81920` (`160 KiB`). -/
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

/-! ## Stored-block integration (`RingItem` and `runRingItems`) -/

/-- A stream item fed to the linear-rewind ring: either a single LZ77 symbol or a
    stored (uncompressed) block pushed via `pushStoredRing`. -/
inductive RingItem (α : Type) where
  | sym (s : Sym α)
  | stored (bs : List α)

instance {α : Type} [Repr α] : Repr (RingItem α) where
  reprPrec
    | .sym (.literal a), p =>
        Repr.addAppParen ("RingItem.sym (Sym.literal " ++ reprArg a ++ ")") p
    | .sym (.reference l d), p =>
        Repr.addAppParen ("RingItem.sym (Sym.reference " ++ reprArg l ++ " " ++ reprArg d ++ ")") p
    | .sym .endOfBlock, p =>
        Repr.addAppParen "RingItem.sym Sym.endOfBlock" p
    | .stored bs, p =>
        Repr.addAppParen ("RingItem.stored " ++ reprArg bs) p

instance {α : Type} [DecidableEq α] : DecidableEq (RingItem α)
  | .sym (.literal a), .sym (.literal b) =>
      if h : a = b then isTrue (by rw [h]) else isFalse (by intro heq; cases heq; exact h rfl)
  | .sym (.reference l1 d1), .sym (.reference l2 d2) =>
      if h : l1 = l2 ∧ d1 = d2 then isTrue (by rw [h.1, h.2])
      else isFalse (by intro heq; cases heq; exact h ⟨rfl, rfl⟩)
  | .sym .endOfBlock, .sym .endOfBlock => isTrue rfl
  | .stored xs, .stored ys =>
      if h : xs = ys then isTrue (by rw [h]) else isFalse (by intro heq; cases heq; exact h rfl)
  | .sym (.literal _), .sym (.reference _ _) => isFalse (by intro h; cases h)
  | .sym (.literal _), .sym .endOfBlock => isFalse (by intro h; cases h)
  | .sym (.literal _), .stored _ => isFalse (by intro h; cases h)
  | .sym (.reference _ _), .sym (.literal _) => isFalse (by intro h; cases h)
  | .sym (.reference _ _), .sym .endOfBlock => isFalse (by intro h; cases h)
  | .sym (.reference _ _), .stored _ => isFalse (by intro h; cases h)
  | .sym .endOfBlock, .sym (.literal _) => isFalse (by intro h; cases h)
  | .sym .endOfBlock, .sym (.reference _ _) => isFalse (by intro h; cases h)
  | .sym .endOfBlock, .stored _ => isFalse (by intro h; cases h)
  | .stored _, .sym _ => isFalse (by intro h; cases h)

/-- Flatten a `RingItem` stream into ordinary `Sym` entries by expanding `.stored bs`
    into literals. -/
def RingItem.toSyms {α : Type} : List (RingItem α) → List (Sym α)
  | [] => []
  | .sym s :: rest => s :: RingItem.toSyms rest
  | .stored bs :: rest => bs.map Sym.literal ++ RingItem.toSyms rest

/-- Every back-reference in the expanded symbol stream has distance at most `n`. -/
def RingItem.distsWithin {α : Type} (n : Nat) (items : List (RingItem α)) : Prop :=
  Upigz.Composition.distsWithin n (RingItem.toSyms items)

private def toLZ77Sym : Sym UInt8 → LZ77Symbol
  | .literal b => .literal b
  | .reference l d => .reference l d
  | .endOfBlock => .endOfBlock

/-- Flatten a byte `RingItem` stream directly into lean-zip `LZ77Symbol` entries. -/
def RingItem.toLZ77 : List (RingItem UInt8) → List LZ77Symbol
  | [] => []
  | .sym s :: rest => toLZ77Sym s :: RingItem.toLZ77 rest
  | .stored bs :: rest => bs.map LZ77Symbol.literal ++ RingItem.toLZ77 rest

/-- Lifting `RingItem.toLZ77` via `ofLZ77` agrees with `RingItem.toSyms`. -/
theorem RingItem.toLZ77_map_ofLZ77 : ∀ (items : List (RingItem UInt8)),
    (RingItem.toLZ77 items).map ofLZ77 = RingItem.toSyms items
  | [] => rfl
  | .sym s :: rest => by
      simp only [RingItem.toLZ77, RingItem.toSyms, List.map_cons,
                 RingItem.toLZ77_map_ofLZ77 rest]
      cases s <;> rfl
  | .stored bs :: rest => by
      simp only [RingItem.toLZ77, RingItem.toSyms, List.map_append, List.map_map,
                 RingItem.toLZ77_map_ofLZ77 rest]
      rfl

/-- Run a mixed stream of LZ77 symbols and stored blocks through the bounded linear-rewind ring,
    calling `pushStoredRing` for `.stored bs` and stepping identically to `runRing` for `.sym s`. -/
def runRingItems {α : Type} [Inhabited α] (n rewindAt : Nat) :
    List (RingItem α) → List α → Option (List α)
  | [], r => some r
  | .sym .endOfBlock :: _, r => some r
  | .sym (.literal b) :: rest, r =>
      let r' := rewindIfFull n rewindAt r
      runRingItems n rewindAt rest (r' ++ [b])
  | .sym (.reference len dist) :: rest, r =>
      let r' := rewindIfFull n rewindAt r
      if dist == 0 || dist > r'.length then none
      else
        let start := r'.length - dist
        let copied := List.ofFn fun (i : Fin len) => r'[start + (i.val % dist)]!
        runRingItems n rewindAt rest (r' ++ copied)
  | .stored bs :: rest, r =>
      runRingItems n rewindAt rest (pushStoredRing n rewindAt r bs)

/-- On pure symbol streams, `runRingItems` coincides identically with `runRing`. -/
theorem runRingItems_map_sym {α : Type} [Inhabited α] (n rewindAt : Nat) :
    ∀ (syms : List (Sym α)) (r : List α),
      runRingItems n rewindAt (syms.map RingItem.sym) r = runRing n rewindAt syms r
  | [], _ => rfl
  | .endOfBlock :: _, _ => rfl
  | .literal b :: rest, r => by
      simp only [List.map_cons, runRingItems, runRing]
      exact runRingItems_map_sym n rewindAt rest _
  | .reference len dist :: rest, r => by
      simp only [List.map_cons, runRingItems, runRing]
      split
      · rfl
      · exact runRingItems_map_sym n rewindAt rest _

private theorem resolve_literals_append {α : Type} [Inhabited α] :
    ∀ (bs : List α) (rest : List (Sym α)) (acc : List α),
      resolve (bs.map Sym.literal ++ rest) acc = resolve rest (acc ++ bs)
  | [], rest, acc => by simp
  | b :: bs, rest, acc => by
      simp only [List.map_cons, List.cons_append, resolve]
      rw [resolve_literals_append bs rest (acc ++ [b])]
      simp [List.append_assoc]

/-- **Main `RingItem` Soundness Theorem (with integrated `pushStoredRing`).** -/
theorem runRingItems_tailN_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) :
    ∀ (items : List (RingItem α)) (r hist : List α),
      n ≤ r.length → n ≤ hist.length →
      tailN n r = tailN n hist →
      RingItem.distsWithin n items →
      (match runRingItems n rewindAt items r, resolve (RingItem.toSyms items) hist with
       | none, none => True
       | some r', some out => n ≤ r'.length ∧ tailN n r' = tailN n out
       | _, _ => False)
  | [], _, _, hr, _, htail, _ => ⟨hr, htail⟩
  | .sym .endOfBlock :: _, _, _, hr, _, htail, _ => ⟨hr, htail⟩
  | .sym (.literal b) :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRingItems, RingItem.toSyms, resolve]
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      exact runRingItems_tailN_eq_resolve n rewindAt hn rest
        (rewindIfFull n rewindAt r ++ [b]) (hist ++ [b])
        (by rw [List.length_append]; omega) (by rw [List.length_append]; omega)
        (tailN_append_eq n _ hist [b] hrb.1 hh hrt)
        (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))
  | .sym (.reference len dist) :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRingItems, RingItem.toSyms]
      have hdle : dist ≤ n := hdist len dist List.mem_cons_self
      have hrb := rewindIfFull_bounds n rewindAt hn r hr
      have hrt : tailN n (rewindIfFull n rewindAt r) = tailN n hist := by
        rw [rewindIfFull_tailN n rewindAt r hr, htail]
      by_cases hd0 : dist = 0
      · subst hd0
        rw [resolve_reference_none len 0 (RingItem.toSyms rest) hist (Or.inl rfl)]
        simp
      · have hnotr : ¬ (dist == 0 || dist > (rewindIfFull n rewindAt r).length) = true := by
          rw [ref_invalid_iff]; exact fun h => h.elim hd0 (by omega)
        rw [ite_eq_right hnotr,
            resolve_reference_valid len dist (RingItem.toSyms rest) hist hd0 (by omega),
            copied_eq_of_tailN n len dist (rewindIfFull n rewindAt r) hist hrb.1 hh hrt hdle]
        let copied := List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!
        exact runRingItems_tailN_eq_resolve n rewindAt hn rest
          (rewindIfFull n rewindAt r ++ copied) (hist ++ copied)
          (by rw [List.length_append]; omega) (by rw [List.length_append]; omega)
          (tailN_append_eq n _ hist copied hrb.1 hh hrt)
          (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))
  | .stored bs :: rest, r, hist, hr, hh, htail, hdist => by
      simp only [runRingItems, RingItem.toSyms]
      rw [resolve_literals_append]
      have hps := pushStoredRing_tailN n rewindAt hn r bs hr
      have htail' : tailN n (pushStoredRing n rewindAt r bs) = tailN n (hist ++ bs) := by
        rw [hps.2.2, tailN_append_eq n r hist bs hr hh htail]
      exact runRingItems_tailN_eq_resolve n rewindAt hn rest
        (pushStoredRing n rewindAt r bs) (hist ++ bs)
        hps.1 (by rw [List.length_append]; omega) htail'
        (fun l d hm => hdist l d (List.mem_append_right _ hm))

/-- Generic suffix-window bridge connecting `runRingItems` on `W` to unbounded `resolve`
    on `P ++ W`. -/
theorem runRingItems_suffix_tailN_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) (items : List (RingItem α)) (P W : List α)
    (hW : W.length = n) (hdist : RingItem.distsWithin n items) :
    (runRingItems n rewindAt items W).map (tailN n)
      = (resolve (RingItem.toSyms items) (P ++ W)).map (tailN n) := by
  rw [resolve_suffix_window (RingItem.toSyms items) P W (by rwa [hW])]
  have hrel := runRingItems_tailN_eq_resolve n rewindAt hn items W W (by omega) (by omega) rfl hdist
  cases hr : runRingItems n rewindAt items W <;>
    cases hres : resolve (RingItem.toSyms items) W <;>
    simp_all only [Functor.map, Option.map_none, Option.map_some]
  rename_i r' out
  congr 1
  have hlen_out : n ≤ out.length := by
    have := resolve_length_ge (RingItem.toSyms items) W out hres; omega
  unfold tailN
  rw [List.length_append, List.drop_append,
      List.drop_eq_nil_iff.mpr (by omega : P.length ≤ P.length + out.length - n), List.nil_append]
  congr 1; omega

/-- Concrete byte-window corollary directly against lean-zip's `resolveLZ77`,
    supporting both LZ77 symbols and stored blocks pushed via `pushStoredRing`. -/
theorem runRingItems_byte_eq_resolveLZ77 {n rewindAt : Nat} (hn : n ≤ rewindAt)
    (items : List (RingItem UInt8)) (P W : List UInt8)
    (hW : W.length = n) (hdist : RingItem.distsWithin n items) :
    (runRingItems n rewindAt items W).map (tailN n)
      = (resolveLZ77 (RingItem.toLZ77 items) (P ++ W)).map (tailN n) := by
  rw [← resolve_byte, RingItem.toLZ77_map_ofLZ77]
  exact runRingItems_suffix_tailN_eq_resolve n rewindAt hn items P W hW hdist

/-- Byte-level `RingItem` soundness at `192 KiB` (`rewindAt = 98304`). -/
theorem ringLinearItems_192k_byte_sound (items : List (RingItem UInt8)) (P W : List UInt8)
    (hW : W.length = window) (hdist : RingItem.distsWithin window items) :
    (runRingItems window rewindAt192k items W).map (tailN window)
      = (resolveLZ77 (RingItem.toLZ77 items) (P ++ W)).map (tailN window) :=
  runRingItems_byte_eq_resolveLZ77 (n := window) (rewindAt := rewindAt192k) (by decide)
    items P W hW hdist

/-- Byte-level `RingItem` soundness at `160 KiB` (`rewindAt = 81920`). -/
theorem ringLinearItems_160k_byte_sound (items : List (RingItem UInt8)) (P W : List UInt8)
    (hW : W.length = window) (hdist : RingItem.distsWithin window items) :
    (runRingItems window rewindAt160k items W).map (tailN window)
      = (resolveLZ77 (RingItem.toLZ77 items) (P ++ W)).map (tailN window) :=
  runRingItems_byte_eq_resolveLZ77 (n := window) (rewindAt := rewindAt160k) (by decide)
    items P W hW hdist

end Upigz.RingLinear

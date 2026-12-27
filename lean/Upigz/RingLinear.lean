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

theorem rewindIfFull_bounds {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]; omega
  · simp only [hfull, ↓reduceIte]; omega

/-- Rewind keeps `n ≤ r'.length ≤ max rewindAt n`.
    Note (Pass A finding #1): operator precedence parses `A ∧ B ∨ C` as `(A ∧ B) ∨ C`;
    retained verbatim for frozen-signature compatibility as a corollary of `rewindIfFull_bounds`. -/
theorem rewindIfFull_length {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) (hr : n ≤ r.length) :
    n ≤ (rewindIfFull n rewindAt r).length ∧
    (rewindIfFull n rewindAt r).length < rewindAt + (if rewindAt = n then 1 else 0) ∨
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]; exact Or.inr (by omega)
  · simp only [hfull, ↓reduceIte]; exact Or.inr (by omega)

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

/-- Single-step push of a stored block into `RingLinear` (exact mirror of `RingLinear::push_stored`).
    Note (Pass A finding #8): proved standalone, not wired into `runRing`. -/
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

end Upigz.RingLinear

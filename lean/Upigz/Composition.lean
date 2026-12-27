import Mathlib.Algebra.Group.Action.Defs
import Mathlib.Algebra.BigOperators.Group.List.Basic
import Zip.Spec.LZ77
import Upigz.Speculative

/-!
# Composition, Window-Map Monoid, Minimality, Extinction, Short-History, and Chaining

Extends `Upigz.Speculative` with the full algebraic foundation for parallel speculative DEFLATE:

* **Window-map endomorphism monoid and partial-history action** (`WindowSym`, `WindowMap`,
  `Monoid (WindowMap n)`, `MulAction (WindowMap n) (Fin n → Option UInt8)`): composition,
  associativity, identities, slot-wise homomorphism `applyFn_comp`, multi-chunk product action
  `applyFn_list_prod`, and partial-history `apply_comp` laws.
* **Suffix-window reduction** (`resolve_suffix_window`, `resolveLZ77_suffix_window`,
  `resolveLZ77_suffix_window_deflate`): resolves against `W` alone when every distance is `≤ W.length`.
* **Necessary & sufficient boundary theorem, `activeDom`, and minimality**
  (`continuation_depends_only_on_windowMap`, `resolve_compose_windowMap`,
  `resolve_compose_extractWindow`, `applyFn_depends_only_on_activeDom`,
  `apply_depends_only_on_activeDom`, `continuation_apply_depends_only_on_activeDom`,
  `activeDom_necessary`, `windowMap_minimal`, `windowMap_minimal_deflate`).
* **Zero-marker absorption / extinction** (`dead_marker_step_literal`, `dead_marker_step_copy`,
  `dead_marker_invariant`, `dead_marker_activeDom_empty`, `dead_marker_comp`).
* **Short-history / malformed-distance exactness** (`short_history_exactness`,
  `short_history_exactness_from_markers`, `short_history_len_zero_counterexample`).
* **Chaining & fallback merge** (`isTrueBoundary_iff_boundaryAt`, `boundaryAt_mono`,
  `trueBoundary_step_gap`, `decodeUntilStop_mono`, `decodeUntilStop_boundary_spec`,
  `chaining_certifies_boundary`, `false_positive_rejected`, `fallback_merge_exact`,
  `fallback_merge_resolve_exact`, `pipeline_soundness_by_induction`).

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.Composition

open Deflate.Spec
open Upigz.Speculative

/-! ## 1. Symbolic window alphabet and `WindowMap` endomorphism monoid -/

/-- A symbolic byte in an `n`-slot sliding window:
    * `bot` — absent/uninitialized history position;
    * `byte b` — concrete byte produced inside the chunk;
    * `ref w` — reference to slot `w` (`0` is `n` bytes back, `n - 1` is `1` byte back) of the
      chunk's incoming window. -/
inductive WindowSym (n : Nat) where
  | bot
  | byte (b : UInt8)
  | ref (w : Fin n)
deriving DecidableEq, Repr

instance (n : Nat) : Inhabited (WindowSym n) := ⟨.bot⟩

/-- True iff the symbol is a concrete byte (neither `bot` nor `ref`). -/
def WindowSym.isByte {n : Nat} : WindowSym n → Prop
  | .byte _ => True
  | _ => False

/-- Decidable check for concrete bytes. -/
def WindowSym.isByteB {n : Nat} : WindowSym n → Bool
  | .byte _ => true
  | _ => false

theorem WindowSym.isByteB_eq_true_iff {n : Nat} (s : WindowSym n) :
    s.isByteB = true ↔ s.isByte := by
  cases s <;> simp [isByteB, isByte]

/-- Endomorphism of the `n`-slot symbolic window. Slot `0` is `n` bytes back; slot `n - 1`
    is `1` byte back. -/
@[ext]
structure WindowMap (n : Nat) where
  slot : Fin n → WindowSym n

/-- Identity window map: every slot references itself. -/
def WindowMap.id (n : Nat) : WindowMap n :=
  ⟨fun w => .ref w⟩

/-- Substitute a window map into a single symbolic value. -/
def WindowSym.subst {n : Nat} (φ : WindowMap n) : WindowSym n → WindowSym n
  | .bot => .bot
  | .byte b => .byte b
  | .ref w => φ.slot w

/-- Monoid composition: `ψ.comp φ` applies `φ` first, then `ψ` to the resulting window. -/
def WindowMap.comp {n : Nat} (ψ φ : WindowMap n) : WindowMap n :=
  ⟨fun w => (ψ.slot w).subst φ⟩

/-- Apply a single symbolic value to a partial history `H : Fin n → Option UInt8`.
    Referencing `bot` or an absent slot (`H w = none`) fails cleanly by returning `none`. -/
def WindowSym.apply {n : Nat} (H : Fin n → Option UInt8) : WindowSym n → Option UInt8
  | .bot => none
  | .byte b => some b
  | .ref w => H w

/-- Total slot-wise application on partial histories (never drops failures hidden in unused slots). -/
def WindowMap.applyFn {n : Nat} (φ : WindowMap n) (H : Fin n → Option UInt8) :
    Fin n → Option UInt8 :=
  fun j => (φ.slot j).apply H

/-- Materialize a concrete byte list as a partial history on `Fin n`. -/
def winFn (n : Nat) (W : List UInt8) : Fin n → Option UInt8 :=
  fun w => W[w.val]?

/-- Apply a window map to a partial history, returning `some` of the `n`-byte output window iff
    every slot resolves to a concrete byte (no `bot`, no reference to `none`). -/
def WindowMap.apply {n : Nat} (φ : WindowMap n) (H : Fin n → Option UInt8) :
    Option (List UInt8) :=
  (List.ofFn φ.slot).mapM (WindowSym.apply H)

/-- Apply a window map to a concrete byte-list window `W`. -/
def WindowMap.applyList {n : Nat} (φ : WindowMap n) (W : List UInt8) : Option (List UInt8) :=
  φ.apply (winFn n W)

/-- True iff no slot of `φ` is `bot`. -/
def WindowMap.isBotFree {n : Nat} (φ : WindowMap n) : Prop :=
  ∀ j : Fin n, φ.slot j ≠ .bot

/-- True iff every slot of `φ` is a concrete byte (no markers and no `bot`). -/
def WindowMap.allBytes {n : Nat} (φ : WindowMap n) : Prop :=
  ∀ j : Fin n, (φ.slot j).isByte

theorem WindowSym.subst_id {n : Nat} (s : WindowSym n) :
    s.subst (WindowMap.id n) = s := by
  cases s <;> rfl

theorem WindowSym.subst_comp {n : Nat} (ψ φ : WindowMap n) (s : WindowSym n) :
    (s.subst ψ).subst φ = s.subst (ψ.comp φ) := by
  cases s <;> rfl

/-- Associativity of `WindowMap` composition. -/
theorem WindowMap.comp_assoc {n : Nat} (χ ψ φ : WindowMap n) :
    (χ.comp ψ).comp φ = χ.comp (ψ.comp φ) := by
  ext j; exact WindowSym.subst_comp ψ φ (χ.slot j)

/-- Left identity of `WindowMap` composition. -/
theorem WindowMap.id_comp {n : Nat} (φ : WindowMap n) :
    (WindowMap.id n).comp φ = φ := by
  ext j; rfl

/-- Right identity of `WindowMap` composition. -/
theorem WindowMap.comp_id {n : Nat} (φ : WindowMap n) :
    φ.comp (WindowMap.id n) = φ := by
  ext j; exact WindowSym.subst_id (φ.slot j)

theorem WindowSym.apply_subst {n : Nat} (φ : WindowMap n) (H : Fin n → Option UInt8)
    (s : WindowSym n) :
    (s.subst φ).apply H = s.apply (φ.applyFn H) := by
  cases s <;> rfl

theorem WindowMap.applyFn_id {n : Nat} (H : Fin n → Option UInt8) :
    (WindowMap.id n).applyFn H = H := by
  funext j; rfl

/-- Unconditional homomorphism law for partial-history application. -/
theorem WindowMap.applyFn_comp {n : Nat} (ψ φ : WindowMap n) (H : Fin n → Option UInt8) :
    (ψ.comp φ).applyFn H = ψ.applyFn (φ.applyFn H) := by
  funext j; exact WindowSym.apply_subst φ H (ψ.slot j)

/-- Standard Mathlib `Monoid` structure on `WindowMap n` under composition. -/
instance WindowMap.instMonoid (n : Nat) : Monoid (WindowMap n) where
  one := WindowMap.id n
  mul := WindowMap.comp
  mul_assoc := WindowMap.comp_assoc
  one_mul := WindowMap.id_comp
  mul_one := WindowMap.comp_id

/-- Standard Mathlib `MulAction` of `WindowMap n` on partial histories `Fin n → Option UInt8`. -/
instance WindowMap.instMulAction (n : Nat) : MulAction (WindowMap n) (Fin n → Option UInt8) where
  smul := WindowMap.applyFn
  one_smul := WindowMap.applyFn_id
  mul_smul := WindowMap.applyFn_comp

/-- Multi-chunk action law expressed via Mathlib's `List.prod`. -/
theorem WindowMap.applyFn_list_prod {n : Nat} (φs : List (WindowMap n))
    (H : Fin n → Option UInt8) :
    φs.prod.applyFn H = φs.foldr WindowMap.applyFn H := by
  induction φs with
  | nil => exact WindowMap.applyFn_id H
  | cons φ rest ih =>
      simp only [List.prod_cons, List.foldr_cons]
      change (φ.comp rest.prod).applyFn H = φ.applyFn (rest.foldr WindowMap.applyFn H)
      rw [WindowMap.applyFn_comp, ih]

private theorem option_mapM_eq_some_iff {α β : Type} (f : α → Option β) :
    ∀ (xs : List α) (ys : List β),
      xs.mapM f = some ys ↔
        xs.length = ys.length ∧ ∀ (i : Nat) (h1 : i < xs.length) (h2 : i < ys.length),
          f xs[i] = some ys[i]
  | [], [] => by simp
  | [], _ :: _ => by simp
  | x :: xs, ys => by
      rw [List.mapM_cons]
      cases hfx : f x with
      | none =>
          change none = some ys ↔ _
          constructor
          · intro h; cases h
          · intro ⟨hlen, hall⟩
            have h0 : 0 < ys.length := by rw [List.length_cons] at hlen; omega
            have := hall 0 (Nat.zero_lt_succ _) h0
            cases ys with
            | nil => cases h0
            | cons y ys' => simp [hfx] at this
      | some b =>
          cases hrest : xs.mapM f with
          | none =>
              change none = some ys ↔ _
              constructor
              · intro h; cases h
              · intro ⟨hlen, hall⟩
                cases ys with
                | nil => rw [List.length_cons, List.length_nil] at hlen; cases hlen
                | cons y ys' =>
                    have htail := (option_mapM_eq_some_iff f xs ys').mpr
                      ⟨by simpa using hlen, fun i h1 h2 => by
                        have := hall (i + 1) (Nat.succ_lt_succ h1) (Nat.succ_lt_succ h2)
                        simpa using this⟩
                    rw [hrest] at htail; cases htail
          | some bs =>
              change some (b :: bs) = some ys ↔ _
              simp only [Option.some.injEq]
              constructor
              · rintro rfl
                obtain ⟨hlen, hall⟩ := (option_mapM_eq_some_iff f xs bs).mp hrest
                refine ⟨by simp [hlen], fun i h1 h2 => ?_⟩
                cases i with
                | zero => simpa using hfx
                | succ j => exact hall j (Nat.lt_of_succ_lt_succ h1) (Nat.lt_of_succ_lt_succ h2)
              · rintro ⟨hlen, hall⟩
                cases ys with
                | nil => rw [List.length_cons, List.length_nil] at hlen; cases hlen
                | cons y ys' =>
                    have hby : b = y := by
                      have h0 := hall 0 (Nat.zero_lt_succ _) (Nat.zero_lt_succ _)
                      simpa [hfx] using h0
                    have hbs : bs = ys' := Option.some.inj <| hrest.symm.trans <|
                      (option_mapM_eq_some_iff f xs ys').mpr
                        ⟨by simpa using hlen, fun i h1 h2 => by
                          have := hall (i + 1) (Nat.succ_lt_succ h1) (Nat.succ_lt_succ h2)
                          simpa using this⟩
                    simp [hby, hbs]

private theorem mapM_isSome_of_forall {α β : Type} (f : α → Option β) :
    ∀ (xs : List α), (∀ x ∈ xs, f x ≠ none) → ∃ ys, xs.mapM f = some ys
  | [], _ => ⟨[], rfl⟩
  | x :: xs, hall => by
      cases hfx : f x with
      | none => exact absurd hfx (hall x List.mem_cons_self)
      | some b =>
          obtain ⟨bs, hbs⟩ := mapM_isSome_of_forall f xs
            (fun y hy => hall y (List.mem_cons_of_mem _ hy))
          exact ⟨b :: bs, by simp [hfx, hbs]⟩

/-- `WindowMap.apply` equals `mapM id` over the materialized slot-wise action `φ.applyFn H`. -/
theorem WindowMap.apply_eq_mapM_applyFn {n : Nat} (φ : WindowMap n) (H : Fin n → Option UInt8) :
    φ.apply H = (List.ofFn (φ.applyFn H)).mapM _root_.id := by
  unfold WindowMap.apply WindowMap.applyFn
  have : List.ofFn (fun j => (φ.slot j).apply H) = (List.ofFn φ.slot).map (WindowSym.apply H) := by
    apply List.ext_getElem <;> simp
  rw [this, List.mapM_map]
  rfl

theorem WindowMap.apply_eq_some_iff {n : Nat} (φ : WindowMap n)
    (H : Fin n → Option UInt8) (W' : List UInt8) :
    φ.apply H = some W' ↔
      W'.length = n ∧ ∀ (j : Fin n) (h : j.val < W'.length),
        (φ.slot j).apply H = some W'[j.val] := by
  unfold WindowMap.apply
  rw [option_mapM_eq_some_iff]
  constructor
  · rintro ⟨hlen, hall⟩
    exact ⟨by simp [hlen.symm], fun j h => by simpa using hall j.val (by simp [j.isLt]) h⟩
  · rintro ⟨hWlen, hall⟩
    exact ⟨by simp [hWlen], fun i h1 h2 => by simpa using hall ⟨i, by simpa using h1⟩ h2⟩

theorem WindowMap.winFn_of_apply {n : Nat} (φ : WindowMap n)
    (H : Fin n → Option UInt8) (W' : List UInt8) (h : φ.apply H = some W') :
    winFn n W' = φ.applyFn H := by
  obtain ⟨hWlen, hall⟩ := (WindowMap.apply_eq_some_iff φ H W').mp h
  funext j
  have hj : j.val < W'.length := by omega
  simp only [winFn, WindowMap.applyFn, List.getElem?_eq_getElem hj]
  exact (hall j hj).symm

/-- `apply_comp` when the first map succeeds on `H`. -/
theorem WindowMap.apply_comp_of_valid {n : Nat} (ψ φ : WindowMap n)
    (H : Fin n → Option UInt8) (W' : List UInt8) (h : φ.apply H = some W') :
    ψ.apply (winFn n W') = (ψ.comp φ).apply H := by
  rw [WindowMap.apply_eq_mapM_applyFn, WindowMap.apply_eq_mapM_applyFn,
    WindowMap.winFn_of_apply φ H W' h, WindowMap.applyFn_comp]

/-- `apply_comp` when every slot of `φ` is defined under `H`. -/
theorem WindowMap.apply_comp_of_total {n : Nat} (ψ φ : WindowMap n)
    (H : Fin n → Option UInt8) (hdef : ∀ w : Fin n, (φ.slot w).apply H ≠ none) :
    (φ.apply H).bind (fun W' => ψ.apply (winFn n W')) = (ψ.comp φ).apply H := by
  obtain ⟨W', hW'⟩ := mapM_isSome_of_forall (WindowSym.apply H) (List.ofFn φ.slot) fun s hs => by
    obtain ⟨w, rfl⟩ := List.mem_ofFn.mp hs
    exact hdef w
  change (φ.apply H) = some W' at hW'
  rw [hW']
  exact WindowMap.apply_comp_of_valid ψ φ H W' hW'

/-- `apply_comp` on concrete `n`-byte windows when `φ` contains no `bot`. -/
theorem WindowMap.apply_comp {n : Nat} (ψ φ : WindowMap n) (W : List UInt8)
    (hW : W.length = n) (hbf : φ.isBotFree) :
    (φ.applyList W).bind (fun W' => ψ.applyList W') = (ψ.comp φ).applyList W := by
  apply WindowMap.apply_comp_of_total ψ φ (winFn n W)
  intro w
  cases hslot : φ.slot w with
  | bot => exact absurd hslot (hbf w)
  | byte _ => simp [WindowSym.apply]
  | ref u => simp [WindowSym.apply, winFn, List.getElem?_eq_getElem (by omega : u.val < W.length)]

/-- Initial symbolic window of `n` markers: slot `w` is `ref w`. -/
def initWindow (n : Nat) : List (WindowSym n) :=
  List.ofFn fun (w : Fin n) => .ref w

@[simp] theorem initWindow_length (n : Nat) : (initWindow n).length = n := by
  simp [initWindow]

/-- Extract the final `n` symbols of a list as a `WindowMap n`. -/
def extractWindow {n : Nat} (out : List (WindowSym n)) (h : n ≤ out.length) : WindowMap n :=
  ⟨fun j => out[out.length - n + j.val]'(by omega)⟩

theorem ofFn_extractWindow {n : Nat} (out : List (WindowSym n)) (h : n ≤ out.length) :
    List.ofFn (extractWindow out h).slot = out.drop (out.length - n) := by
  apply List.ext_getElem
  · simp [List.length_drop]; omega
  · intro i _ _; simp [extractWindow]

theorem extractWindow_ofFn {n : Nat} (Φ : WindowMap n) :
    extractWindow (List.ofFn Φ.slot) (by simp) = Φ := by
  ext j; simp [extractWindow]

/-! ## 2. `resolve_suffix_window` (the missing link from `#20`) -/

/-- Every back-reference in `syms` has distance at most `Wlen`. -/
def distsWithin {α : Type} (Wlen : Nat) (syms : List (Sym α)) : Prop :=
  ∀ len dist, .reference len dist ∈ syms → dist ≤ Wlen

/-- `LZ77Symbol` version of `distsWithin`. -/
def distsWithinLZ77 (Wlen : Nat) (syms : List LZ77Symbol) : Prop :=
  ∀ len dist, .reference len dist ∈ syms → dist ≤ Wlen

/-- Lifting `LZ77Symbol` to `Sym UInt8` preserves `distsWithin`. -/
theorem distsWithin_map_ofLZ77 {Wlen : Nat} {syms : List LZ77Symbol}
    (h : distsWithinLZ77 Wlen syms) : distsWithin Wlen (syms.map ofLZ77) := by
  intro l d hm
  obtain ⟨s, hs, hmap⟩ := List.mem_map.mp hm
  cases s with
  | literal _ => simp [ofLZ77] at hmap
  | endOfBlock => simp [ofLZ77] at hmap
  | reference l' d' =>
      simp only [ofLZ77, Sym.reference.injEq] at hmap
      obtain ⟨_, rfl⟩ := hmap
      exact h l' d' hs

/-- Lift a `LZ77Symbol` list to symbolic byte symbols. -/
def liftSyms (n : Nat) (syms : List LZ77Symbol) : List (Sym (WindowSym n)) :=
  (syms.map ofLZ77).map (Sym.map WindowSym.byte)

/-- Lifting `LZ77Symbol` to `Sym (WindowSym n)` preserves `distsWithin`. -/
theorem distsWithin_liftSyms {n Wlen : Nat} {syms : List LZ77Symbol}
    (h : distsWithinLZ77 Wlen syms) : distsWithin Wlen (liftSyms n syms) := by
  intro l d hm
  obtain ⟨s, hs, hmap⟩ := List.mem_map.mp hm
  cases s with
  | literal _ => simp [Sym.map] at hmap
  | endOfBlock => simp [Sym.map] at hmap
  | reference l' d' =>
      simp only [Sym.map, Sym.reference.injEq] at hmap
      obtain ⟨_, rfl⟩ := hmap
      exact distsWithin_map_ofLZ77 h l' d' hs

/-- **Suffix-window theorem (generic alphabet).** When every reference in `syms` has
    `dist ≤ W.length`, resolving `syms` from `P ++ W` equals resolving from `W` and prepending
    `P` — including failure (`none`), since `dist = 0` fails on both sides. -/
theorem resolve_suffix_window {α : Type} [Inhabited α] :
    ∀ (syms : List (Sym α)) (P W : List α),
      distsWithin W.length syms →
      resolve syms (P ++ W) = (P ++ ·) <$> resolve syms W
  | [], _, _, _ => by simp [resolve]
  | .endOfBlock :: _, _, _, _ => by simp [resolve]
  | .literal b :: rest, P, W, hdist => by
      simp only [resolve]
      have hrest : distsWithin (W ++ [b]).length rest := fun l d hm =>
        Nat.le_trans (hdist l d (List.mem_cons_of_mem _ hm)) (by simp)
      simpa only [List.append_assoc] using resolve_suffix_window rest P (W ++ [b]) hrest
  | .reference len dist :: rest, P, W, hdist => by
      have hdle : dist ≤ W.length := hdist len dist List.mem_cons_self
      by_cases hd0 : dist = 0
      · subst hd0
        rw [resolve_reference_none len 0 rest (P ++ W) (Or.inl rfl),
            resolve_reference_none len 0 rest W (Or.inl rfl)]
        rfl
      · rw [resolve_reference_valid len dist rest (P ++ W) hd0 (by simp; omega),
            resolve_reference_valid len dist rest W hd0 hdle,
            copied_suffix_window P W len dist hdle]
        let copied := List.ofFn fun (i : Fin len) => W[W.length - dist + i.val % dist]!
        have hrest : distsWithin (W ++ copied).length rest := fun l d hm =>
          Nat.le_trans (hdist l d (List.mem_cons_of_mem _ hm)) (by simp)
        simpa only [List.append_assoc] using resolve_suffix_window rest P (W ++ copied) hrest

/-- **Suffix-window theorem for lean-zip's `resolveLZ77`** (the missing link from `#20`). -/
theorem resolveLZ77_suffix_window (syms : List LZ77Symbol) (P W : List UInt8)
    (hdist : distsWithinLZ77 W.length syms) :
    resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W := by
  rw [← resolve_byte, ← resolve_byte]
  exact resolve_suffix_window (syms.map ofLZ77) P W (distsWithin_map_ofLZ77 hdist)

/-- Specialization of `resolveLZ77_suffix_window` to DEFLATE's 32 KiB window. -/
theorem resolveLZ77_suffix_window_deflate (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W :=
  resolveLZ77_suffix_window syms P W (hW ▸ hdist)

/-! ## 3. Necessary & Sufficient Boundary Theorem, `activeDom`, and Minimality -/

private theorem liftSyms_map_subst {n : Nat} (Φ : WindowMap n) (syms : List LZ77Symbol) :
    (liftSyms n syms).map (Sym.map (WindowSym.subst Φ)) = liftSyms n syms := by
  unfold liftSyms
  rw [List.map_map, List.map_map, List.map_map]
  exact List.map_congr_left fun z _ => by cases z <;> rfl

/-- **Chunk continuation depends only on `WindowMap` (prefix stripping).** -/
theorem continuation_depends_only_on_windowMap {n : Nat}
    (out₁ : List (WindowSym n)) (h₁ : n ≤ out₁.length) (syms₂ : List LZ77Symbol)
    (hdist : distsWithinLZ77 n syms₂) :
    resolve (liftSyms n syms₂) out₁ =
      (out₁.take (out₁.length - n) ++ ·) <$>
        resolve (liftSyms n syms₂) (List.ofFn (extractWindow out₁ h₁).slot) := by
  have hsplit : out₁.take (out₁.length - n) ++ List.ofFn (extractWindow out₁ h₁).slot = out₁ := by
    rw [ofFn_extractWindow]; exact List.take_append_drop _ out₁
  have hsw := resolve_suffix_window (liftSyms n syms₂)
    (out₁.take (out₁.length - n)) (List.ofFn (extractWindow out₁ h₁).slot)
    (by rw [List.length_ofFn]; exact distsWithin_liftSyms hdist)
  rwa [hsplit] at hsw

/-- **Symbolic composition theorem:** resolving `syms₂` from `List.ofFn Φ.slot` equals
    resolving `syms₂` from `initWindow n` and substituting `Φ`. -/
theorem resolve_compose_windowMap {n : Nat} (Φ : WindowMap n) (syms₂ : List LZ77Symbol) :
    resolve (liftSyms n syms₂) (List.ofFn Φ.slot) =
      (resolve (liftSyms n syms₂) (initWindow n)).map (List.map (WindowSym.subst Φ)) := by
  have h := (resolve_map (WindowSym.subst Φ) (liftSyms n syms₂) (initWindow n)).symm
  have hinit : (initWindow n).map (WindowSym.subst Φ) = List.ofFn Φ.slot := by
    apply List.ext_getElem <;> simp [initWindow, WindowSym.subst]
  rwa [hinit, liftSyms_map_subst] at h

/-- Corollary: composing the extracted `WindowMap` of chunk 2 with `Φ` gives the monoid
    product `Ψ.comp Φ`. -/
theorem resolve_compose_extractWindow {n : Nat} (Φ : WindowMap n) (syms₂ : List LZ77Symbol)
    (out₂ : List (WindowSym n)) (hres : resolve (liftSyms n syms₂) (initWindow n) = some out₂)
    (h₂ : n ≤ out₂.length) :
    let out₁₂ := out₂.map (WindowSym.subst Φ)
    resolve (liftSyms n syms₂) (List.ofFn Φ.slot) = some out₁₂ ∧
      extractWindow out₁₂ (by simpa [out₁₂] using h₂) = (extractWindow out₂ h₂).comp Φ := by
  refine ⟨by rw [resolve_compose_windowMap, hres]; rfl, ?_⟩
  ext j; simp [extractWindow, WindowMap.comp]

/-- The **active domain** of a window map: incoming window slots referenced by at least one
    output slot of `Φ`. -/
def activeDom {n : Nat} (Φ : WindowMap n) (w : Fin n) : Prop :=
  ∃ j : Fin n, Φ.slot j = .ref w

/-- Decidable Boolean check for membership in `activeDom Φ`. -/
def activeDomB {n : Nat} (Φ : WindowMap n) (w : Fin n) : Bool :=
  (List.finRange n).any fun j => decide (Φ.slot j = .ref w)

theorem activeDomB_eq_true_iff {n : Nat} (Φ : WindowMap n) (w : Fin n) :
    activeDomB Φ w = true ↔ activeDom Φ w := by
  simp [activeDomB, activeDom, List.any_eq_true, List.mem_finRange]

/-- **Downstream resolution observes only `activeDom Φ` (slot-wise).** -/
theorem applyFn_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    Φ.applyFn H₁ = Φ.applyFn H₂ := by
  funext j
  unfold WindowMap.applyFn
  cases h : Φ.slot j with
  | bot => rfl
  | byte _ => rfl
  | ref w => exact hag w ⟨j, h⟩

/-- **Downstream resolution observes only `activeDom Φ` (window application).** -/
theorem apply_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    Φ.apply H₁ = Φ.apply H₂ := by
  rw [WindowMap.apply_eq_mapM_applyFn, WindowMap.apply_eq_mapM_applyFn,
    applyFn_depends_only_on_activeDom Φ H₁ H₂ hag]

/-- Any downstream continuation `syms₂` resolved after `Φ` observes only `H` on `activeDom Φ`.
    Distilled algebraically through `resolve_compose_windowMap` and `applyFn_depends_only_on_activeDom`. -/
theorem continuation_apply_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (syms₂ : List LZ77Symbol) (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (List.mapM (WindowSym.apply H₁)) =
      (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (List.mapM (WindowSym.apply H₂)) := by
  rw [resolve_compose_windowMap Φ syms₂]
  cases resolve (liftSyms n syms₂) (initWindow n) with
  | none => rfl
  | some out =>
      simp only [Option.map_some, Option.bind_some, List.mapM_map]
      have hfn : (WindowSym.apply H₁ ∘ WindowSym.subst Φ) =
          (WindowSym.apply H₂ ∘ WindowSym.subst Φ) := by
        funext s
        simp only [Function.comp_apply, WindowSym.apply_subst,
          applyFn_depends_only_on_activeDom Φ H₁ H₂ hag]
      rw [hfn]

/-- **Necessity of `activeDom`:** if `w ∈ activeDom Φ`, then changing `H` at `w` changes
    `Φ.applyFn H`. -/
theorem activeDom_necessary {n : Nat} (Φ : WindowMap n) (w : Fin n) (hw : activeDom Φ w)
    (H₁ H₂ : Fin n → Option UInt8) (hne : H₁ w ≠ H₂ w) :
    Φ.applyFn H₁ ≠ Φ.applyFn H₂ := by
  obtain ⟨j, hj⟩ := hw
  intro heq
  have := congrFun heq j
  simp only [WindowMap.applyFn, hj, WindowSym.apply] at this
  exact hne this

private theorem uint8_ne_add_one (b : UInt8) : b ≠ b + 1 := by
  intro hb
  have h1 : b.toNat = (b + 1).toNat := congrArg UInt8.toNat hb
  simp only [UInt8.toNat_add, UInt8.toNat_ofNat] at h1
  omega

/-- Helper: any two distinct `WindowSym n` values are separated by a total history `H`
    (always returning `some _`). -/
private theorem windowSym_separated {n : Nat} (x y : WindowSym n) (hne : x ≠ y) :
    ∃ H : Fin n → Option UInt8, (∀ u, (H u).isSome = true) ∧ x.apply H ≠ y.apply H := by
  cases x with
  | bot =>
      cases y with
      | bot => exact absurd rfl hne
      | byte _ | ref _ => exact ⟨fun _ => some 0, fun _ => rfl, by simp [WindowSym.apply]⟩
  | byte b₁ =>
      cases y with
      | bot => exact ⟨fun _ => some 0, fun _ => rfl, by simp [WindowSym.apply]⟩
      | byte _ =>
          exact ⟨fun _ => some 0, fun _ => rfl, fun hb => hne (congrArg WindowSym.byte (Option.some.inj hb))⟩
      | ref _ =>
          exact ⟨fun _ => some (b₁ + 1), fun _ => rfl,
            fun hb => uint8_ne_add_one b₁ (Option.some.inj hb)⟩
  | ref w₁ =>
      cases y with
      | bot => exact ⟨fun _ => some 0, fun _ => rfl, by simp [WindowSym.apply]⟩
      | byte b =>
          exact ⟨fun _ => some (b + 1), fun _ => rfl,
            fun hb => uint8_ne_add_one b (Option.some.inj hb).symm⟩
      | ref w₂ =>
          refine ⟨fun u => if u = w₁ then some 0 else some 1,
            fun u => by dsimp only; split <;> rfl, ?_⟩
          have hwne : w₁ ≠ w₂ := fun hw => hne (congrArg WindowSym.ref hw)
          simp [WindowSym.apply, Ne.symm hwne]

/-- Constructive witness of a differing slot for two distinct `WindowMap n` values
    (avoids `Classical.choice` since `Fin n` is finite and `WindowSym n` has `DecidableEq`). -/
private theorem windowMap_exists_ne {n : Nat} (Φ Ψ : WindowMap n) (hne : Φ ≠ Ψ) :
    ∃ j : Fin n, Φ.slot j ≠ Ψ.slot j := by
  cases h : (List.finRange n).find? (fun j => decide (Φ.slot j ≠ Ψ.slot j)) with
  | some j => exact ⟨j, by simpa using List.find?_some h⟩
  | none =>
      exfalso; apply hne; ext j
      have := List.find?_eq_none.mp h j (List.mem_finRange j)
      exact Decidable.of_not_not (by simpa [decide_eq_true_eq] using this)

private theorem copy_ref_resolve {n len : Nat} (j : Fin n) (f : Fin n → WindowSym n) :
    let d := n - j.val
    resolve (liftSyms n [.reference len d]) (List.ofFn f) =
      some (List.ofFn f ++ List.ofFn fun (i : Fin len) => (List.ofFn f)[j.val + i.val % d]!) := by
  intro d
  simp only [liftSyms, List.map_cons, List.map_nil, ofLZ77, Sym.map]
  rw [resolve_reference_valid len d [] (List.ofFn f) (by omega) (by simp; omega)]
  have hsub : (List.ofFn f).length - d = j.val := by simp [d]; omega
  simp only [resolve]
  congr 2
  apply List.ext_getElem (by simp)
  intro i _ _
  simp only [List.getElem_ofFn, hsub]

/-- **Minimality Theorem for `WindowMap n`.** Any two distinct window maps `Φ ≠ Ψ` are
    distinguished by a single valid 1-byte continuation `syms₂ = [.reference 1 (n - j.val)]`
    (`0 < dist ≤ n`), producing different concrete outputs under some history `H`. -/
theorem windowMap_minimal {n : Nat} (Φ Ψ : WindowMap n) (hne : Φ ≠ Ψ) :
    ∃ (syms₂ : List LZ77Symbol) (H : Fin n → Option UInt8),
      distsWithinLZ77 n syms₂ ∧
      (∀ l d, .reference l d ∈ syms₂ → 0 < d ∧ l ≥ 1) ∧
      (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (fun out =>
        (out.drop n).mapM (WindowSym.apply H)) ≠
      (resolve (liftSyms n syms₂) (List.ofFn Ψ.slot)).bind (fun out =>
        (out.drop n).mapM (WindowSym.apply H)) := by
  obtain ⟨j, hj⟩ := windowMap_exists_ne Φ Ψ hne
  obtain ⟨H, _, hH⟩ := windowSym_separated (Φ.slot j) (Ψ.slot j) hj
  let d := n - j.val
  have hdpos : 0 < d := by omega
  have hdle : d ≤ n := by omega
  refine ⟨[.reference 1 d], H, ?_, ?_, ?_⟩
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨_, rfl⟩ := hm; exact hdle
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨rfl, rfl⟩ := hm; exact ⟨hdpos, by omega⟩
  · rw [copy_ref_resolve (len := 1) j Φ.slot, copy_ref_resolve (len := 1) j Ψ.slot]
    simp only [Option.bind_some]
    rw [List.drop_left' (by simp : (List.ofFn Φ.slot).length = n),
        List.drop_left' (by simp : (List.ofFn Ψ.slot).length = n)]
    have h1 : ∀ (f : Fin n → WindowSym n),
        (List.ofFn fun (i : Fin 1) => (List.ofFn f)[j.val + i.val % d]!) = [f j] := by
      intro f
      simp only [List.ofFn_succ, List.ofFn_zero, Fin.val_zero, Nat.zero_mod, Nat.add_zero]
      rw [getElem!_pos (List.ofFn f) j.val (by simp [j.isLt]), List.getElem_ofFn]
    rw [h1 Φ.slot, h1 Ψ.slot]
    simp only [List.mapM_cons, List.mapM_nil]
    cases hΦ : (Φ.slot j).apply H <;> cases hΨ : (Ψ.slot j).apply H <;> simp_all

/-- **RFC 1951 Minimality Theorem for bot-free `WindowMap n`:** strengthens the separating
    witness to `len = 3` (inside DEFLATE's `3 ≤ len ≤ 258` match-length range; addresses
    Pass A finding #3). Requires `isBotFree` because a trailing `.bot` in an adjacent copied
    slot masks the difference at index `0` under fail-fast `mapM`. -/
theorem windowMap_minimal_deflate {n : Nat} (Φ Ψ : WindowMap n)
    (hΦbf : Φ.isBotFree) (hΨbf : Ψ.isBotFree) (hne : Φ ≠ Ψ) :
    ∃ (syms₂ : List LZ77Symbol) (H : Fin n → Option UInt8),
      distsWithinLZ77 n syms₂ ∧
      (∀ l d, .reference l d ∈ syms₂ → 0 < d ∧ 3 ≤ l ∧ l ≤ 258) ∧
      (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (fun out =>
        (out.drop n).mapM (WindowSym.apply H)) ≠
      (resolve (liftSyms n syms₂) (List.ofFn Ψ.slot)).bind (fun out =>
        (out.drop n).mapM (WindowSym.apply H)) := by
  obtain ⟨j, hj⟩ := windowMap_exists_ne Φ Ψ hne
  obtain ⟨H, hHtot, hH⟩ := windowSym_separated (Φ.slot j) (Ψ.slot j) hj
  let d := n - j.val
  have hdpos : 0 < d := by omega
  have hdle : d ≤ n := by omega
  refine ⟨[.reference 3 d], H, ?_, ?_, ?_⟩
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨_, rfl⟩ := hm; exact hdle
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨rfl, rfl⟩ := hm; exact ⟨hdpos, by omega, by omega⟩
  · rw [copy_ref_resolve (len := 3) j Φ.slot, copy_ref_resolve (len := 3) j Ψ.slot]
    simp only [Option.bind_some]
    rw [List.drop_left' (by simp : (List.ofFn Φ.slot).length = n),
        List.drop_left' (by simp : (List.ofFn Ψ.slot).length = n)]
    have hdef : ∀ (f : Fin n → WindowSym n), (∀ w, f w ≠ .bot) →
        ((List.ofFn fun (i : Fin 3) => (List.ofFn f)[j.val + i.val % d]!).mapM
          (WindowSym.apply H)).bind List.head? = (f j).apply H := by
      intro f hbf
      have hall : ∀ s ∈ (List.ofFn fun (i : Fin 3) => (List.ofFn f)[j.val + i.val % d]!),
          s.apply H ≠ none := by
        intro s hs
        obtain ⟨i, rfl⟩ := List.mem_ofFn.mp hs
        have hlt : j.val + i.val % d < n := by
          have := Nat.mod_lt i.val hdpos; omega
        rw [getElem!_pos (List.ofFn f) _ (by simp [hlt]), List.getElem_ofFn]
        cases hfw : f ⟨j.val + i.val % d, hlt⟩ with
        | bot => exact absurd hfw (hbf _)
        | byte _ => simp [WindowSym.apply]
        | ref u =>
            simp only [WindowSym.apply]
            intro hnone
            have := hHtot u
            simp [hnone] at this
      obtain ⟨ys, hys⟩ := mapM_isSome_of_forall (WindowSym.apply H) _ hall
      rw [hys]
      obtain ⟨hlen, hget⟩ := (option_mapM_eq_some_iff _ _ _).mp hys
      have h0 : 0 < ys.length := by simp at hlen; omega
      have hhead : ys.head? = some ys[0] := by
        cases ys with
        | nil => cases h0
        | cons _ _ => rfl
      simp only [Option.bind_some, hhead]
      have hg0 := hget 0 (by simp) h0
      rw [← hg0]
      simp only [List.getElem_ofFn, Nat.zero_mod, Nat.add_zero]
      rw [getElem!_pos (List.ofFn f) j.val (by simp [j.isLt]), List.getElem_ofFn]
    intro heq
    have := congrArg (fun o => o.bind List.head?) heq
    rw [hdef Φ.slot hΦbf, hdef Ψ.slot hΨbf] at this
    exact hH this

/-! ## 4. Zero-Marker Absorption Theorem (`dead_marker_invariant`) -/

/-- All symbols in the last `n` positions of `acc` are concrete bytes. -/
def tailAllBytes {n : Nat} (acc : List (WindowSym n)) : Prop :=
  ∀ i : Nat, (hi : acc.length - n ≤ i) → (h : i < acc.length) → acc[i].isByte

/-- **Literal step preserves zero-marker tail.** -/
theorem dead_marker_step_literal {n : Nat} (acc : List (WindowSym n)) (b : UInt8)
    (ht : tailAllBytes acc) :
    tailAllBytes (acc ++ [.byte b]) := by
  intro i hi hlt
  simp only [List.length_append, List.length_singleton] at hi hlt
  by_cases h : i < acc.length
  · rw [List.getElem_append_left h]; exact ht i (by omega) h
  · have : i = acc.length := by omega
    subst this; rw [List.getElem_append_right (by omega)]; simp [WindowSym.isByte]

/-- **Valid copy step (`0 < dist ≤ n`) preserves zero-marker tail and copies only bytes.** -/
theorem dead_marker_step_copy {n : Nat} (acc : List (WindowSym n)) (len dist : Nat)
    (ht : tailAllBytes acc) (hd0 : dist ≠ 0) (hdle : dist ≤ n) (hdacc : dist ≤ acc.length) :
    let copied := List.ofFn fun (i : Fin len) => acc[acc.length - dist + i.val % dist]!
    (∀ s ∈ copied, s.isByte) ∧ tailAllBytes (acc ++ copied) := by
  intro copied
  have hcopy : ∀ s ∈ copied, s.isByte := by
    intro s hs
    obtain ⟨i, rfl⟩ := List.mem_ofFn.mp hs
    have hlt : acc.length - dist + i.val % dist < acc.length := by
      have := Nat.mod_lt i.val (Nat.pos_of_ne_zero hd0); omega
    rw [getElem!_pos acc _ hlt]
    exact ht _ (by omega) hlt
  refine ⟨hcopy, fun i hi hlt => ?_⟩
  by_cases h : i < acc.length
  · rw [List.getElem_append_left h]
    exact ht i (by have := List.length_append (as := acc) (bs := copied); omega) h
  · rw [List.getElem_append_right (by omega)]
    exact hcopy _ (List.getElem_mem (by simp only [List.length_append] at hlt; omega))

/-- **Zero-Marker Absorption Theorem (`dead_marker_invariant`).**
    Distilled algebraically through `resolve_suffix_window` and `resolve_map WindowSym.byte`:
    stripping the prefix leaves a pure-byte suffix window, so naturality forces every newly
    emitted symbol to be `.byte _`. -/
theorem dead_marker_invariant {n : Nat} (syms : List LZ77Symbol)
    (acc out : List (WindowSym n))
    (hn : n ≤ acc.length) (ht : tailAllBytes acc) (hdist : distsWithinLZ77 n syms)
    (hres : resolve (liftSyms n syms) acc = some out) :
    n ≤ out.length ∧ (∀ s ∈ out.drop acc.length, s.isByte) ∧ tailAllBytes out := by
  let P := acc.take (acc.length - n)
  let W := acc.drop (acc.length - n)
  have hPW : P ++ W = acc := List.take_append_drop _ acc
  have hWlen : W.length = n := by simp [W, List.length_drop]; omega
  let toByte : WindowSym n → UInt8
    | .byte b => b
    | _ => 0
  have hWbytes : W = (W.map toByte).map WindowSym.byte := by
    apply List.ext_getElem (by simp)
    intro i h1 h2
    simp only [List.getElem_map]
    have hbi : W[i].isByte := by
      simp only [W, List.getElem_drop]
      exact ht (acc.length - n + i) (by omega) (by rw [hWlen] at h1; omega)
    cases h : W[i] with
    | bot | ref _ => simp [h, WindowSym.isByte] at hbi
    | byte b => simp [toByte]
  have hsw := resolve_suffix_window (liftSyms n syms) P W
    (by rw [hWlen]; exact distsWithin_liftSyms hdist)
  rw [hPW, hres] at hsw
  cases hresW : resolve (liftSyms n syms) W with
  | none => rw [hresW] at hsw; simp at hsw
  | some outW =>
      rw [hresW] at hsw
      simp only [Functor.map, Option.map_some, Option.some.injEq] at hsw
      have hrm := resolve_map (WindowSym.byte (n := n)) (syms.map ofLZ77) (W.map toByte)
      have hmap_eq : (syms.map ofLZ77).map (Sym.map WindowSym.byte) = liftSyms n syms := rfl
      rw [hmap_eq, ← hWbytes, hresW] at hrm
      cases hresB : resolve (syms.map ofLZ77) (W.map toByte) with
      | none => rw [hresB] at hrm; simp at hrm
      | some outB =>
          rw [hresB] at hrm
          simp only [Option.map_some, Option.some.injEq] at hrm
          have hP_len : P.length = acc.length - n := by simp [P, List.length_take]
          have hdrop_eq : out.drop acc.length = (outB.drop n).map WindowSym.byte := by
            rw [hsw, ← hrm, List.drop_append]
            have hPle : P.length ≤ acc.length := by omega
            have hPdrop : P.drop acc.length = [] := List.drop_eq_nil_iff.mpr hPle
            rw [hPdrop, List.nil_append, show acc.length - P.length = n by omega, List.map_drop]
          have hlen_outB : n ≤ outB.length := by
            have := resolve_length_ge (syms.map ofLZ77) (W.map toByte) outB hresB
            simpa [hWlen] using this
          have htail_outW : ∀ s ∈ outW, s.isByte := by
            intro s hs
            rw [← hrm] at hs
            obtain ⟨b, _, rfl⟩ := List.mem_map.mp hs
            trivial
          refine ⟨?_, ?_, ?_⟩
          · have := resolve_length_ge (liftSyms n syms) acc out hres; omega
          · intro s hs
            rw [hdrop_eq] at hs
            obtain ⟨b, _, rfl⟩ := List.mem_map.mp hs
            trivial
          · intro i hi hlt
            subst hsw
            have hP_lt : P.length ≤ i := by
              rw [List.length_append, ← hrm, List.length_map] at hi
              omega
            rw [List.getElem_append_right hP_lt]
            exact htail_outW _ (List.getElem_mem (by rw [List.length_append] at hlt; omega))

/-- Corollary: a `WindowMap` satisfying `allBytes` has an empty `activeDom`. -/
theorem dead_marker_activeDom_empty {n : Nat} (Φ : WindowMap n) (hb : Φ.allBytes) :
    ∀ w : Fin n, ¬ activeDom Φ w := by
  intro w ⟨j, hj⟩; have := hb j; rw [hj] at this; exact this

/-- Corollary: once `Φ.allBytes`, composing with any bot-free `Ψ` remains `allBytes`. -/
theorem dead_marker_comp {n : Nat} (Φ Ψ : WindowMap n) (hb : Φ.allBytes) (hbf : Ψ.isBotFree) :
    (Ψ.comp Φ).allBytes := by
  intro j
  simp only [WindowMap.comp]
  cases h : Ψ.slot j with
  | bot => exact absurd h (hbf j)
  | byte _ => simp [WindowSym.subst, WindowSym.isByte]
  | ref w => exact hb w

/-! ## 5. Short-History / Malformed-Distance Exactness Theorem -/

/-- `bot`-padded initial symbolic window for a short history of length `k ≤ n`:
    `n - k` slots of `bot`, followed by `k` markers `ref ⟨n - k + i, _⟩`. -/
def shortInitWindow (n k : Nat) (hk : k ≤ n) : List (WindowSym n) :=
  List.replicate (n - k) .bot ++
    List.ofFn fun (i : Fin k) => .ref ⟨n - k + i.val, by omega⟩

@[simp] theorem shortInitWindow_length (n k : Nat) (hk : k ≤ n) :
    (shortInitWindow n k hk).length = n := by
  simp [shortInitWindow]; omega

/-- Partial history representing a short concrete history `W` of length `k ≤ n`,
    with `none` on the `n - k` leading absent slots. -/
def shortHistFn (n : Nat) (W : List UInt8) : Fin n → Option UInt8 :=
  fun w =>
    if w.val < n - W.length then none
    else W[w.val - (n - W.length)]?

/-- Every match reference in `syms` has length `≥ 1` (in DEFLATE, match lengths are `3..=258`). -/
def nonEmptyRefs (syms : List LZ77Symbol) : Prop :=
  ∀ len dist, .reference len dist ∈ syms → len ≥ 1

private theorem mapM_bot_none {n : Nat} (H : Fin n → Option UInt8) :
    ∀ (xs : List (WindowSym n)), (.bot : WindowSym n) ∈ xs →
      xs.mapM (WindowSym.apply H) = none
  | [], h => nomatch h
  | x :: xs, h => by
      simp only [List.mapM_cons]
      rcases List.mem_cons.mp h with rfl | hx
      · simp [WindowSym.apply]
      · rw [mapM_bot_none H xs hx]; cases WindowSym.apply H x <;> rfl

private theorem short_history_aux {n k : Nat} (hk : k ≤ n) (W : List UInt8) (hW : W.length = k) :
    ∀ (syms : List LZ77Symbol) (accS : List (WindowSym n)) (accB : List UInt8),
      nonEmptyRefs syms →
      accS.mapM (WindowSym.apply (shortHistFn n W)) = some accB →
      (resolve (liftSyms n syms) (List.replicate (n - k) .bot ++ accS)).bind
        (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
        = resolveLZ77 syms accB
  | [], accS, accB, _, hmap => by
      simp only [liftSyms, List.map_nil, resolve, Option.bind_some, resolveLZ77]
      rw [List.drop_left' (List.length_replicate ..)]; exact hmap
  | .endOfBlock :: _, accS, accB, _, hmap => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, Option.bind_some, resolveLZ77]
      rw [List.drop_left' (List.length_replicate ..)]; exact hmap
  | .literal b :: rest, accS, accB, hne, hmap => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, resolveLZ77, List.append_assoc]
      have hmap' : (accS ++ [WindowSym.byte b]).mapM (WindowSym.apply (shortHistFn n W)) =
          some (accB ++ [b]) := by rw [List.mapM_append, hmap]; simp [WindowSym.apply]
      exact short_history_aux hk W hW rest (accS ++ [.byte b]) (accB ++ [b])
        (fun l d hm => hne l d (List.mem_cons_of_mem _ hm)) hmap'
  | .reference len dist :: rest, accS, accB, hne, hmap => by
      have hlen_pos : len ≥ 1 := hne len dist List.mem_cons_self
      obtain ⟨hlen_eq, hget⟩ := (option_mapM_eq_some_iff _ accS accB).mp hmap
      let pad := List.replicate (n - k) (.bot : WindowSym n)
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolveLZ77]
      by_cases hd0 : dist = 0
      · subst hd0
        rw [resolve_reference_none len 0 _ (pad ++ accS) (Or.inl rfl)]
        simp
      · by_cases hdB : dist ≤ accB.length
        · have hdS : dist ≤ accS.length := by omega
          rw [resolve_reference_valid len dist _ (pad ++ accS) hd0 (by simp [pad]; omega)]
          have hnotB : ¬ (dist == 0 || dist > accB.length) = true := by
            rw [ref_invalid_iff]; exact fun h => h.elim hd0 (by omega)
          rw [ite_eq_right hnotB, copied_suffix_window pad accS len dist hdS]
          let copiedS := List.ofFn fun (i : Fin len) => accS[accS.length - dist + i.val % dist]!
          let copiedB := List.ofFn fun (i : Fin len) => accB[accB.length - dist + i.val % dist]!
          rw [List.append_assoc]
          apply short_history_aux hk W hW rest (accS ++ copiedS) (accB ++ copiedB)
            (fun l d hm => hne l d (List.mem_cons_of_mem _ hm))
          rw [List.mapM_append, hmap]
          have hcmap : copiedS.mapM (WindowSym.apply (shortHistFn n W)) = some copiedB := by
            rw [option_mapM_eq_some_iff]
            refine ⟨by simp [copiedS, copiedB], fun i h1 h2 => ?_⟩
            simp only [copiedS, copiedB, List.getElem_ofFn]
            have hltS : accS.length - dist + i % dist < accS.length := by
              have := Nat.mod_lt i (Nat.pos_of_ne_zero hd0); omega
            have hltB : accB.length - dist + i % dist < accB.length := by omega
            rw [getElem!_pos accS _ hltS, getElem!_pos accB _ hltB]
            simpa [show accS.length - dist + i % dist = accB.length - dist + i % dist by omega]
              using hget (accS.length - dist + i % dist) hltS (by omega)
          rw [hcmap]; rfl
        · have hposB : (dist == 0 || dist > accB.length) = true :=
            (ref_invalid_iff dist accB.length).mpr (Or.inr (by omega))
          rw [ite_eq_left hposB]
          by_cases hdN : dist ≤ (pad ++ accS).length
          · rw [resolve_reference_valid len dist _ (pad ++ accS) hd0 hdN]
            let copiedN := List.ofFn fun (i : Fin len) =>
              (pad ++ accS)[(pad ++ accS).length - dist + i.val % dist]!
            have hbot_in : (.bot : WindowSym n) ∈ copiedN := by
              have hlt_pad : (pad ++ accS).length - dist < pad.length := by
                rw [List.length_append] at hdN ⊢; omega
              have hmem : copiedN[0]'(by simp [copiedN]; omega) ∈ copiedN := List.getElem_mem _
              have heq : copiedN[0]'(by simp [copiedN]; omega) = .bot := by
                simp only [copiedN, List.getElem_ofFn, Nat.zero_mod, Nat.add_zero]
                rw [getElem!_pos (pad ++ accS) _ (by omega),
                  List.getElem_append_left hlt_pad]
                simp [pad]
              rwa [heq] at hmem
            change (resolve (liftSyms n rest) (pad ++ accS ++ copiedN)).bind
              (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W))) = none
            cases hres : resolve (liftSyms n rest) (pad ++ accS ++ copiedN) with
            | none => rfl
            | some out =>
                simp only [Option.bind_some]
                obtain ⟨t, ht⟩ := resolve_extends _ _ _ hres
                have hbot_drop : (.bot : WindowSym n) ∈ out.drop (n - k) := by
                  rw [← ht, List.append_assoc, List.append_assoc,
                    List.drop_left' (List.length_replicate ..)]
                  exact List.mem_append_right _ (List.mem_append_left _ hbot_in)
                exact mapM_bot_none (shortHistFn n W) (out.drop (n - k)) hbot_drop
          · rw [resolve_reference_none len dist _ (pad ++ accS) (Or.inr (by omega))]; rfl

/-- **Short-History / Malformed-Distance Exactness Theorem** (starting from `shortInitWindow`). -/
theorem short_history_exactness {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (W : List UInt8) (hW : W.length = k) (hne : nonEmptyRefs syms) :
    (resolve (liftSyms n syms) (shortInitWindow n k hk)).bind
      (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
      = resolveLZ77 syms W := by
  unfold shortInitWindow
  apply short_history_aux hk W hW syms _ _ hne
  rw [option_mapM_eq_some_iff]
  refine ⟨by simp [hW], fun i _ h2 => ?_⟩
  simp only [List.getElem_ofFn, WindowSym.apply, shortHistFn]
  rw [ite_eq_right (by omega : ¬ n - k + i < n - W.length),
    show n - k + i - (n - W.length) = i by omega, List.getElem?_eq_getElem h2]

/-- **Short-History Exactness from the standard full marker window `initWindow n`.**
    Distilled through `WindowMap` masking (`resolve_compose_windowMap` + `WindowSym.apply_subst`). -/
theorem short_history_exactness_from_markers {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (W : List UInt8) (hW : W.length = k) (hne : nonEmptyRefs syms) :
    (resolve (liftSyms n syms) (initWindow n)).bind
      (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
      = resolveLZ77 syms W := by
  let maskMap : WindowMap n := ⟨fun w => if w.val < n - k then .bot else .ref w⟩
  have hmask_fn : maskMap.applyFn (shortHistFn n W) = shortHistFn n W := by
    funext w; simp only [WindowMap.applyFn, maskMap]
    by_cases hw : w.val < n - k
    · simp [hw, WindowSym.apply, shortHistFn, show w.val < n - W.length by omega]
    · simp [hw, WindowSym.apply]
  have hlist : List.ofFn maskMap.slot = shortInitWindow n k hk := by
    apply List.ext_getElem (by simp)
    intro i _ _
    simp only [List.getElem_ofFn, maskMap, shortInitWindow]
    by_cases hi : i < n - k
    · rw [ite_eq_left hi, List.getElem_append_left (by simp [hi])]; simp
    · rw [ite_eq_right hi, List.getElem_append_right (by simp; omega)]
      simp only [List.length_replicate, List.getElem_ofFn, WindowSym.ref.injEq, Fin.ext_iff]; omega
  rw [← short_history_exactness hk syms W hW hne, ← hlist, resolve_compose_windowMap maskMap syms]
  cases resolve (liftSyms n syms) (initWindow n) with
  | none => rfl
  | some out =>
      simp only [Option.map_some, Option.bind_some, ← List.map_drop, List.mapM_map]
      congr 1; funext s
      simp only [Function.comp_apply, WindowSym.apply_subst, hmask_fn]

/-- Counterexample showing why `nonEmptyRefs` (`len ≥ 1`, satisfied by DEFLATE `3..=258`) is
    necessary. -/
theorem short_history_len_zero_counterexample :
    let syms : List LZ77Symbol := [.reference 0 2]
    let W : List UInt8 := [42]
    (resolve (liftSyms 2 syms) (shortInitWindow 2 1 (by omega))).bind
      (fun out => (out.drop 1).mapM (WindowSym.apply (shortHistFn 2 W))) = some [42] ∧
    resolveLZ77 syms W = none := by
  decide

/-! ## 6. Chaining & Fallback Merge Lemma (obligation (b)) -/

/-- DEFLATE block encoding kind (RFC 1951 §3.2.3). -/
inductive BlockType where
  | stored   -- BTYPE = 00
  | fixed    -- BTYPE = 01
  | dynamic  -- BTYPE = 10
deriving DecidableEq, Repr

/-- Deterministic block-level decoder abstracting stored, fixed, and dynamic blocks.
    `step p = some (next, bfinal, btype, syms)` does not read the prior byte history ((a)1). -/
structure BlockDecoder where
  step : Nat → Option (Nat × Bool × BlockType × List LZ77Symbol)
  progress : ∀ p next bf bt syms,
    step p = some (next, bf, bt, syms) → p < next

/-- The `k`-th true block boundary reachable from `start` via non-final steps. -/
def boundaryAt (d : BlockDecoder) (start : Nat) : Nat → Option Nat
  | 0 => some start
  | k + 1 =>
      match boundaryAt d start k with
      | none => none
      | some p =>
          match d.step p with
          | some (next, false, _, _) => some next
          | _ => none

/-- `isTrueBoundary d start s` holds iff `s` is visited as a block start by sequentially
    stepping `d` from `start` (without stepping past a `bfinal = true` block). -/
inductive isTrueBoundary (d : BlockDecoder) (start : Nat) : Nat → Prop where
  | base : isTrueBoundary d start start
  | step {p next : Nat} {bt : BlockType} {syms : List LZ77Symbol} :
      isTrueBoundary d start p →
      d.step p = some (next, false, bt, syms) →
      isTrueBoundary d start next

theorem isTrueBoundary_iff_boundaryAt (d : BlockDecoder) (start s : Nat) :
    isTrueBoundary d start s ↔ ∃ k, boundaryAt d start k = some s := by
  constructor
  · intro h
    induction h with
    | base => exact ⟨0, rfl⟩
    | @step _ _ _ _ _ hst ih =>
        obtain ⟨k, hk⟩ := ih
        exact ⟨k + 1, by simp [boundaryAt, hk, hst]⟩
  · rintro ⟨k, hk⟩
    induction k generalizing s with
    | zero =>
        simp only [boundaryAt, Option.some.injEq] at hk
        subst hk; exact isTrueBoundary.base
    | succ k ih =>
        unfold boundaryAt at hk
        cases hprev : boundaryAt d start k with
        | none => simp [hprev] at hk
        | some p =>
            simp only [hprev] at hk
            cases hst : d.step p with
            | none => simp [hst] at hk
            | some res =>
                obtain ⟨next, bf, bt, syms⟩ := res
                cases bf with
                | true => simp [hst] at hk
                | false =>
                    simp only [hst, Option.some.injEq] at hk
                    subst hk
                    exact isTrueBoundary.step (ih p hprev) hst

theorem boundaryAt_mono (d : BlockDecoder) (start : Nat) :
    ∀ {i j a b : Nat}, i ≤ j →
      boundaryAt d start i = some a →
      boundaryAt d start j = some b →
      a ≤ b
  | i, j, a, b, hij, hi, hj => by
      induction j generalizing b with
      | zero =>
          have : i = 0 := by omega
          subst this; rw [hi] at hj; cases hj; omega
      | succ j ih =>
          by_cases heq : i = j + 1
          · subst heq; rw [hi] at hj; cases hj; omega
          · unfold boundaryAt at hj
            cases hp : boundaryAt d start j with
            | none => simp [hp] at hj
            | some p =>
                simp only [hp] at hj
                cases hs : d.step p with
                | none => simp [hs] at hj
                | some res =>
                    obtain ⟨next, bf, bt, syms⟩ := res
                    cases bf with
                    | true => simp [hs] at hj
                    | false =>
                        simp only [hs, Option.some.injEq] at hj; subst hj
                        have := ih p (by omega) hp
                        have := d.progress p next false bt syms hs
                        omega

/-- No true boundary lies strictly inside a block `[p, next)`. -/
theorem trueBoundary_step_gap (d : BlockDecoder) (start : Nat)
    {p next : Nat} {bt : BlockType} {syms : List LZ77Symbol}
    (hp : isTrueBoundary d start p)
    (hstep : d.step p = some (next, false, bt, syms))
    {q : Nat} (hq : isTrueBoundary d start q) :
    q ≤ p ∨ next ≤ q := by
  obtain ⟨k, hk⟩ := (isTrueBoundary_iff_boundaryAt d start p).mp hp
  obtain ⟨m, hm⟩ := (isTrueBoundary_iff_boundaryAt d start q).mp hq
  have hk1 : boundaryAt d start (k + 1) = some next := by simp [boundaryAt, hk, hstep]
  by_cases hmk : m ≤ k
  · exact Or.inl (boundaryAt_mono d start hmk hm hk)
  · exact Or.inr (boundaryAt_mono d start (by omega) hk1 hm)

/-- Deterministic decoding from bit position `p` until reaching a block start `≥ stop`
    (or the end of the stream via `bfinal = true`). Returns `(endPos, finished, syms)`. -/
def decodeUntilStop (d : BlockDecoder) (p stop : Nat) :
    Option (Nat × Bool × List LZ77Symbol) :=
  if _ : p ≥ stop then
    some (p, false, [])
  else
    match _hstep : d.step p with
    | none => none
    | some (next, true, _, syms) => some (next, true, syms)
    | some (next, false, _, syms) =>
        match decodeUntilStop d next stop with
        | none => none
        | some (endPos, fin, rest) => some (endPos, fin, syms ++ rest)
termination_by stop - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

/-- Single induction principle for successful `decodeUntilStop` runs; discharges
    `mono`, `boundary_spec`, `false_positive_rejected`, and `fallback_merge_exact`
    without repeating well-founded unfolding or termination proofs. -/
private theorem decodeUntilStop_ind (d : BlockDecoder) (stop : Nat)
    (motive : Nat → Nat → Bool → List LZ77Symbol → Prop)
    (hbase : ∀ p, p ≥ stop → motive p p false [])
    (hfin : ∀ p next bt bsyms, ¬ p ≥ stop → d.step p = some (next, true, bt, bsyms) →
      motive p next true bsyms)
    (hstep : ∀ p next bt bsyms endPos fin rest, ¬ p ≥ stop →
      d.step p = some (next, false, bt, bsyms) →
      decodeUntilStop d next stop = some (endPos, fin, rest) →
      motive next endPos fin rest →
      motive p endPos fin (bsyms ++ rest)) :
    ∀ p endPos fin syms, decodeUntilStop d p stop = some (endPos, fin, syms) →
      motive p endPos fin syms
  | p, endPos, fin, syms, hd => by
      rw [decodeUntilStop] at hd
      by_cases hge : p ≥ stop
      · rw [dite_eq_left hge] at hd
        simp only [Option.some.injEq, Prod.mk.injEq] at hd
        obtain ⟨rfl, rfl, rfl⟩ := hd
        exact hbase p hge
      · rw [dite_eq_right hge] at hd
        split at hd
        · contradiction
        · rename_i next bt bsyms hs
          simp only [Option.some.injEq, Prod.mk.injEq] at hd
          obtain ⟨rfl, rfl, rfl⟩ := hd
          exact hfin p next bt bsyms hge hs
        · rename_i next bt bsyms hs
          cases hrec : decodeUntilStop d next stop with
          | none => simp [hrec] at hd
          | some r =>
              obtain ⟨e, f, rest⟩ := r
              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hd
              obtain ⟨rfl, rfl, rfl⟩ := hd
              exact hstep p next bt bsyms e f rest hge hs hrec
                (decodeUntilStop_ind d stop motive hbase hfin hstep next e f rest hrec)
termination_by p _ _ _ => stop - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

/-- `decodeUntilStop` never moves backward. -/
theorem decodeUntilStop_mono (d : BlockDecoder)
    (p stop endPos : Nat) (fin : Bool) (syms : List LZ77Symbol)
    (hd : decodeUntilStop d p stop = some (endPos, fin, syms)) : p ≤ endPos :=
  decodeUntilStop_ind d stop (fun q e _ _ => q ≤ e)
    (fun _ _ => Nat.le_refl _)
    (fun q next bt bsyms _ hs => Nat.le_of_lt (d.progress q next true bt bsyms hs))
    (fun q next bt bsyms _ _ _ _ hs _ ih => Nat.le_trans (Nat.le_of_lt (d.progress q next false bt bsyms hs)) ih)
    p endPos fin syms hd

/-- Every successful non-final `decodeUntilStop` stops at a true boundary `≥ stop`. -/
theorem decodeUntilStop_boundary_spec (d : BlockDecoder) (start : Nat)
    (p stop endPos : Nat) (syms : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (hdec : decodeUntilStop d p stop = some (endPos, false, syms)) :
    isTrueBoundary d start endPos ∧ stop ≤ endPos := by
  have := decodeUntilStop_ind d stop
    (fun q e f _ => f = false → isTrueBoundary d start q → isTrueBoundary d start e ∧ stop ≤ e)
    (fun q hge _ hq => ⟨hq, hge⟩)
    (fun _ _ _ _ _ _ hf => by cases hf)
    (fun _ _ _ _ _ _ _ _ hs _ ih hf hq => ih hf (isTrueBoundary.step hq hs))
    p endPos false syms hdec
  exact this rfl hp

/-- **Chaining Lemma (certification):** if chunk `k` starts at a true boundary `p` and
    deterministic decoding stops at `endPos = s`, then `s` is certified to be a true boundary. -/
theorem chaining_certifies_boundary (d : BlockDecoder) (start p s endPos : Nat)
    (syms : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (hdec : decodeUntilStop d p s = some (endPos, false, syms))
    (heq : endPos = s) :
    isTrueBoundary d start s := by
  have ⟨hb, _⟩ := decodeUntilStop_boundary_spec d start p s endPos syms hp hdec
  rwa [heq] at hb

/-- **Chaining Lemma (false-positive rejection):** if `p < s` is a true boundary and
    `decodeUntilStop d p s` returns `some (endPos, false, syms)` with `endPos ≠ s`,
    then `s` is NOT a true block boundary. -/
theorem false_positive_rejected (d : BlockDecoder) (start p s endPos : Nat)
    (syms : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (hplt : p < s)
    (hdec : decodeUntilStop d p s = some (endPos, false, syms))
    (hne : endPos ≠ s) :
    ¬ isTrueBoundary d start s := by
  have h := decodeUntilStop_ind d s
    (fun q e f _ => f = false → isTrueBoundary d start q → q < s → e ≠ s → ¬ isTrueBoundary d start s)
    (fun _ hge _ _ hlt => by omega)
    (fun _ _ _ _ _ _ hf => by cases hf)
    (fun q next bt bsyms e _ _ _ hst hrec ih hf hq hqlt hne' hs => by
      rcases trueBoundary_step_gap d start hq hst hs with hle | hge
      · omega
      · by_cases hns : next = s
        · subst hns
          rw [decodeUntilStop, dite_eq_left (Nat.le_refl next)] at hrec
          simp only [Option.some.injEq, Prod.mk.injEq] at hrec
          exact hne' hrec.1.symm
        · exact ih hf (isTrueBoundary.step hq hst) (by omega) hne' hs)
    p endPos false syms hdec
  exact h rfl hp hplt hne

/-- **Fallback Merge Lemma (obligation (b)).** -/
theorem fallback_merge_exact (d : BlockDecoder)
    (p s endPos s₂ end₂ : Nat) (fin₂ : Bool) (syms₁ syms₂ : List LZ77Symbol)
    (h1 : decodeUntilStop d p s = some (endPos, false, syms₁))
    (hle : endPos ≤ s₂)
    (h2 : decodeUntilStop d endPos s₂ = some (end₂, fin₂, syms₂)) :
    decodeUntilStop d p s₂ = some (end₂, fin₂, syms₁ ++ syms₂) := by
  have h := decodeUntilStop_ind d s
    (fun q e f sy => f = false → e ≤ s₂ → decodeUntilStop d e s₂ = some (end₂, fin₂, syms₂) →
      decodeUntilStop d q s₂ = some (end₂, fin₂, sy ++ syms₂))
    (fun _ _ _ _ h2' => by simpa using h2')
    (fun _ _ _ _ _ _ hf => by cases hf)
    (fun q next bt bsyms e f rest _ hst hrec ih hf hele h2' => by
      subst hf
      have hq_lt_next := d.progress q next false bt bsyms hst
      have hnext_le_e := decodeUntilStop_mono d next s e false rest hrec
      rw [decodeUntilStop, dite_eq_right (by omega : ¬ q ≥ s₂)]
      split
      · rename_i h'; rw [hst] at h'; contradiction
      · rename_i _ _ _ h'; rw [hst] at h'; simp at h'
      · rename_i nx' bt' sy' h'
        rw [hst] at h'; simp only [Option.some.injEq, Prod.mk.injEq] at h'
        obtain ⟨rfl, _, rfl, rfl⟩ := h'
        rw [ih rfl hele h2', List.append_assoc])
    p endPos false syms₁ h1
  exact h rfl hle h2

/-- Corollary: `fallback_merge_exact` preserves exact `resolveLZ77` semantics when `syms₁`
    contains no internal `endOfBlock`. -/
theorem fallback_merge_resolve_exact (d : BlockDecoder)
    (p s endPos s₂ end₂ : Nat) (fin₂ : Bool) (syms₁ syms₂ : List LZ77Symbol)
    (W : List UInt8)
    (h1 : decodeUntilStop d p s = some (endPos, false, syms₁))
    (hle : endPos ≤ s₂)
    (h2 : decodeUntilStop d endPos s₂ = some (end₂, fin₂, syms₂))
    (heob : ∀ x ∈ syms₁, x ≠ .endOfBlock) :
    (decodeUntilStop d p s₂).bind (fun (_, _, syms) => resolveLZ77 syms W) =
      (resolveLZ77 syms₁ W).bind (fun out₁ => resolveLZ77 syms₂ out₁) := by
  rw [fallback_merge_exact d p s endPos s₂ end₂ fin₂ syms₁ syms₂ h1 hle h2]
  simp only [Option.bind_some]
  exact resolveLZ77_append_eobFree syms₁ syms₂ W heob

/-- `endPos` is the end of the final (`bfinal = true`) block reached from `start`. -/
def isFinalBoundary (d : BlockDecoder) (start endPos : Nat) : Prop :=
  ∃ q bt syms, isTrueBoundary d start q ∧ d.step q = some (endPos, true, bt, syms)

/-- Every successful final `decodeUntilStop` ends at a final block boundary. -/
theorem decodeUntilStop_final_spec (d : BlockDecoder) (start p stop endPos : Nat)
    (syms : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (hdec : decodeUntilStop d p stop = some (endPos, true, syms)) :
    isFinalBoundary d start endPos :=
  decodeUntilStop_ind d stop
    (fun q e f _ => f = true → isTrueBoundary d start q → isFinalBoundary d start e)
    (fun _ _ hf => by cases hf)
    (fun q next bt bsyms _ hs _ hq => ⟨q, bt, bsyms, hq, hs⟩)
    (fun _ _ _ _ _ _ _ _ hs _ ih hf hq => ih hf (isTrueBoundary.step hq hs))
    p endPos true syms hdec rfl hp

/-- Raising the stop position past a `bfinal = true` end position leaves the decode unchanged. -/
theorem decodeUntilStop_final_stop_ge (d : BlockDecoder) (p s₁ s₂ endPos : Nat)
    (syms : List LZ77Symbol)
    (hdec : decodeUntilStop d p s₁ = some (endPos, true, syms))
    (hle : endPos ≤ s₂) :
    decodeUntilStop d p s₂ = some (endPos, true, syms) :=
  decodeUntilStop_ind d s₁
    (fun q e f sy => f = true → e ≤ s₂ → decodeUntilStop d q s₂ = some (e, true, sy))
    (fun _ _ hf => by cases hf)
    (fun q next bt bsyms _ hs _ hele => by
      have hlt := d.progress q next true bt bsyms hs
      rw [decodeUntilStop, dite_eq_right (by omega : ¬ q ≥ s₂)]
      split
      · rename_i h'; rw [hs] at h'; contradiction
      · rename_i _ _ _ h'
        rw [hs] at h'; simp only [Option.some.injEq, Prod.mk.injEq] at h'
        obtain ⟨rfl, _, rfl, rfl⟩ := h'; rfl
      · rename_i _ _ _ h'; rw [hs] at h'; simp at h')
    (fun q next bt bsyms e f rest _ hs hrec ih hf hele => by
      subst hf
      have hlt := d.progress q next false bt bsyms hs
      have hmono := decodeUntilStop_mono d next s₁ e true rest hrec
      rw [decodeUntilStop, dite_eq_right (by omega : ¬ q ≥ s₂)]
      split
      · rename_i h'; rw [hs] at h'; contradiction
      · rename_i _ _ _ h'; rw [hs] at h'; simp at h'
      · rename_i nx' bt' sy' h'
        rw [hs] at h'; simp only [Option.some.injEq, Prod.mk.injEq] at h'
        obtain ⟨rfl, _, rfl, rfl⟩ := h'
        rw [ih rfl hele])
    p endPos true syms hdec rfl hle

/-- **Pipeline soundness by induction over candidate starts.** -/
def runChunked (d : BlockDecoder) (p : Nat) :
    List Nat → Option (Nat × Bool × List LZ77Symbol)
  | [] => some (p, false, [])
  | s :: rest =>
      match decodeUntilStop d p s with
      | none => none
      | some (endPos, true, syms) => some (endPos, true, syms)
      | some (endPos, false, syms) =>
          match runChunked d endPos rest with
          | none => none
          | some (endFinal, fin, symsRest) => some (endFinal, fin, syms ++ symsRest)

/-- Full pipeline soundness covering both non-final (`fin = false`) and final (`fin = true`)
    stream termination: `endFinal` is a true (or final) boundary, and the concatenated symbol
    stream equals direct sequential decoding to `endFinal`. -/
theorem pipeline_soundness_full (d : BlockDecoder) (start : Nat) :
    ∀ (cs : List Nat) (p endFinal : Nat) (fin : Bool) (syms : List LZ77Symbol),
      isTrueBoundary d start p →
      runChunked d p cs = some (endFinal, fin, syms) →
      (if fin then isFinalBoundary d start endFinal else isTrueBoundary d start endFinal) ∧
        decodeUntilStop d p endFinal = some (endFinal, fin, syms)
  | [], p, endFinal, fin, syms, hp, hrun => by
      simp only [runChunked, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨rfl, rfl, rfl⟩ := hrun
      exact ⟨hp, by rw [decodeUntilStop, dite_eq_left (Nat.le_refl p)]⟩
  | s :: rest, p, endFinal, fin, syms, hp, hrun => by
      unfold runChunked at hrun
      cases hdec : decodeUntilStop d p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms₁⟩ := r
          cases bf with
          | true =>
              simp only [hdec, Option.some.injEq, Prod.mk.injEq] at hrun
              obtain ⟨rfl, rfl, rfl⟩ := hrun
              exact ⟨decodeUntilStop_final_spec d start p s endPos syms₁ hp hdec,
                decodeUntilStop_final_stop_ge d p s endPos endPos syms₁ hdec (Nat.le_refl _)⟩
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunked d endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, finF, symsRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨rfl, rfl, rfl⟩ := hrun
                  obtain ⟨hendP, _⟩ :=
                    decodeUntilStop_boundary_spec d start p s endPos syms₁ hp hdec
                  obtain ⟨hendF, hdecRest⟩ :=
                    pipeline_soundness_full d start rest endPos eF finF symsRest hendP htail
                  have hle := decodeUntilStop_mono d endPos eF eF finF symsRest hdecRest
                  exact ⟨hendF,
                    fallback_merge_exact d p s endPos eF eF finF syms₁ symsRest hdec hle hdecRest⟩

/-- Every chunk boundary accepted by `runChunked` is a true boundary, and the final symbol
    stream equals direct sequential decoding to `endFinal` (regardless of false positives in
    `cs`). -/
theorem pipeline_soundness_by_induction (d : BlockDecoder) (start : Nat) :
    ∀ (cs : List Nat) (p endFinal : Nat) (syms : List LZ77Symbol),
      isTrueBoundary d start p →
      runChunked d p cs = some (endFinal, false, syms) →
      isTrueBoundary d start endFinal ∧
        decodeUntilStop d p endFinal = some (endFinal, false, syms) :=
  fun cs p endFinal syms hp hrun =>
    pipeline_soundness_full d start cs p endFinal false syms hp hrun

/-- A `BlockDecoder` whose emitted per-block symbol lists are EOB-free, contain only non-empty
    match references (`len ≥ 1`), and have back-reference distances within DEFLATE's 32 KiB
    window (`dist ≤ 32768`). -/
structure WellFormedBlockDecoder extends BlockDecoder where
  eobFree : ∀ p next bf bt syms,
    step p = some (next, bf, bt, syms) → ∀ x ∈ syms, x ≠ .endOfBlock
  nonEmpty : ∀ p next bf bt syms,
    step p = some (next, bf, bt, syms) → nonEmptyRefs syms
  distsValid : ∀ p next bf bt syms,
    step p = some (next, bf, bt, syms) → distsWithinLZ77 window syms

theorem decodeUntilStop_eobFree (d : WellFormedBlockDecoder)
    (p stop endPos : Nat) (fin : Bool) (syms : List LZ77Symbol)
    (hdec : decodeUntilStop d.toBlockDecoder p stop = some (endPos, fin, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock :=
  decodeUntilStop_ind d.toBlockDecoder stop
    (fun _ _ _ sy => ∀ x ∈ sy, x ≠ .endOfBlock)
    (fun _ _ _ hx => nomatch hx)
    (fun q next bt bsyms _ hs => d.eobFree q next true bt bsyms hs)
    (fun q next bt bsyms _ _ rest _ hs _ ih x hx => by
      rcases List.mem_append.mp hx with h1 | h2
      · exact d.eobFree q next false bt bsyms hs x h1
      · exact ih x h2)
    p endPos fin syms hdec

theorem decodeUntilStop_nonEmpty (d : WellFormedBlockDecoder)
    (p stop endPos : Nat) (fin : Bool) (syms : List LZ77Symbol)
    (hdec : decodeUntilStop d.toBlockDecoder p stop = some (endPos, fin, syms)) :
    nonEmptyRefs syms :=
  decodeUntilStop_ind d.toBlockDecoder stop
    (fun _ _ _ sy => nonEmptyRefs sy)
    (fun _ _ _ _ hm => nomatch hm)
    (fun q next bt bsyms _ hs => d.nonEmpty q next true bt bsyms hs)
    (fun q next bt bsyms _ _ rest _ hs _ ih len dist hm => by
      rcases List.mem_append.mp hm with h1 | h2
      · exact d.nonEmpty q next false bt bsyms hs len dist h1
      · exact ih len dist h2)
    p endPos fin syms hdec

theorem decodeUntilStop_distsValid (d : WellFormedBlockDecoder)
    (p stop endPos : Nat) (fin : Bool) (syms : List LZ77Symbol)
    (hdec : decodeUntilStop d.toBlockDecoder p stop = some (endPos, fin, syms)) :
    distsWithinLZ77 window syms :=
  decodeUntilStop_ind d.toBlockDecoder stop
    (fun _ _ _ sy => distsWithinLZ77 window sy)
    (fun _ _ _ _ hm => nomatch hm)
    (fun q next bt bsyms _ hs => d.distsValid q next true bt bsyms hs)
    (fun q next bt bsyms _ _ rest _ hs _ ih len dist hm => by
      rcases List.mem_append.mp hm with h1 | h2
      · exact d.distsValid q next false bt bsyms hs len dist h1
      · exact ih len dist h2)
    p endPos fin syms hdec

theorem runChunked_eobFree (d : WellFormedBlockDecoder) :
    ∀ (cs : List Nat) (p endFinal : Nat) (fin : Bool) (syms : List LZ77Symbol),
      runChunked d.toBlockDecoder p cs = some (endFinal, fin, syms) →
      ∀ x ∈ syms, x ≠ .endOfBlock
  | [], _, _, _, _, hrun, _, hx => by
      simp only [runChunked, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨_, _, rfl⟩ := hrun; nomatch hx
  | s :: rest, p, endFinal, fin, syms, hrun, x, hx => by
      unfold runChunked at hrun
      cases hdec : decodeUntilStop d.toBlockDecoder p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms₁⟩ := r
          cases bf with
          | true =>
              simp only [hdec, Option.some.injEq, Prod.mk.injEq] at hrun
              obtain ⟨_, _, rfl⟩ := hrun
              exact decodeUntilStop_eobFree d p s endPos true syms₁ hdec x hx
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunked d.toBlockDecoder endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, finF, symsRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, rfl⟩ := hrun
                  rcases List.mem_append.mp hx with h1 | h2
                  · exact decodeUntilStop_eobFree d p s endPos false syms₁ hdec x h1
                  · exact runChunked_eobFree d rest endPos eF finF symsRest htail x h2

theorem runChunked_nonEmpty (d : WellFormedBlockDecoder) :
    ∀ (cs : List Nat) (p endFinal : Nat) (fin : Bool) (syms : List LZ77Symbol),
      runChunked d.toBlockDecoder p cs = some (endFinal, fin, syms) →
      nonEmptyRefs syms
  | [], _, _, _, _, hrun, _, _, hm => by
      simp only [runChunked, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨_, _, rfl⟩ := hrun; nomatch hm
  | s :: rest, p, endFinal, fin, syms, hrun, len, dist, hm => by
      unfold runChunked at hrun
      cases hdec : decodeUntilStop d.toBlockDecoder p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms₁⟩ := r
          cases bf with
          | true =>
              simp only [hdec, Option.some.injEq, Prod.mk.injEq] at hrun
              obtain ⟨_, _, rfl⟩ := hrun
              exact decodeUntilStop_nonEmpty d p s endPos true syms₁ hdec len dist hm
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunked d.toBlockDecoder endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, finF, symsRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, rfl⟩ := hrun
                  rcases List.mem_append.mp hm with h1 | h2
                  · exact decodeUntilStop_nonEmpty d p s endPos false syms₁ hdec len dist h1
                  · exact runChunked_nonEmpty d rest endPos eF finF symsRest htail len dist h2

theorem runChunked_distsValid (d : WellFormedBlockDecoder) :
    ∀ (cs : List Nat) (p endFinal : Nat) (fin : Bool) (syms : List LZ77Symbol),
      runChunked d.toBlockDecoder p cs = some (endFinal, fin, syms) →
      distsWithinLZ77 window syms
  | [], _, _, _, _, hrun, _, _, hm => by
      simp only [runChunked, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨_, _, rfl⟩ := hrun; nomatch hm
  | s :: rest, p, endFinal, fin, syms, hrun, len, dist, hm => by
      unfold runChunked at hrun
      cases hdec : decodeUntilStop d.toBlockDecoder p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms₁⟩ := r
          cases bf with
          | true =>
              simp only [hdec, Option.some.injEq, Prod.mk.injEq] at hrun
              obtain ⟨_, _, rfl⟩ := hrun
              exact decodeUntilStop_distsValid d p s endPos true syms₁ hdec len dist hm
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunked d.toBlockDecoder endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, finF, symsRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, rfl⟩ := hrun
                  rcases List.mem_append.mp hm with h1 | h2
                  · exact decodeUntilStop_distsValid d p s endPos false syms₁ hdec len dist h1
                  · exact runChunked_distsValid d rest endPos eF finF symsRest htail len dist h2

/-- `fallback_merge_resolve_exact` for a `WellFormedBlockDecoder`, with no manual EOB-freeness
    hypothesis. -/
theorem fallback_merge_resolve_wellFormed (d : WellFormedBlockDecoder)
    (p s endPos s₂ end₂ : Nat) (fin₂ : Bool) (syms₁ syms₂ : List LZ77Symbol)
    (W : List UInt8)
    (h1 : decodeUntilStop d.toBlockDecoder p s = some (endPos, false, syms₁))
    (hle : endPos ≤ s₂)
    (h2 : decodeUntilStop d.toBlockDecoder endPos s₂ = some (end₂, fin₂, syms₂)) :
    (decodeUntilStop d.toBlockDecoder p s₂).bind (fun (_, _, syms) => resolveLZ77 syms W) =
      (resolveLZ77 syms₁ W).bind (fun out₁ => resolveLZ77 syms₂ out₁) :=
  fallback_merge_resolve_exact d.toBlockDecoder p s endPos s₂ end₂ fin₂ syms₁ syms₂ W h1 hle h2
    (decodeUntilStop_eobFree d p s endPos false syms₁ h1)

/-- Exact `resolveLZ77` agreement between chunked decoding and direct sequential decoding for
    any `WellFormedBlockDecoder` (both `fin = false` and `fin = true`). -/
theorem pipeline_resolveLZ77_exact (d : WellFormedBlockDecoder) (start : Nat)
    (cs : List Nat) (p endFinal : Nat) (fin : Bool) (syms : List LZ77Symbol)
    (W : List UInt8)
    (hp : isTrueBoundary d.toBlockDecoder start p)
    (hrun : runChunked d.toBlockDecoder p cs = some (endFinal, fin, syms)) :
    (decodeUntilStop d.toBlockDecoder p endFinal).bind (fun (_, _, s) => resolveLZ77 s W) =
      resolveLZ77 syms W := by
  rw [(pipeline_soundness_full d.toBlockDecoder start cs p endFinal fin syms hp hrun).2]
  rfl

/-- Step-wise `resolveLZ77` composition across a non-final chunk step of `runChunked`. -/
theorem runChunked_resolveLZ77_cons (d : WellFormedBlockDecoder)
    (p s endPos endFinal : Nat) (fin : Bool) (syms₁ symsRest : List LZ77Symbol)
    (rest : List Nat) (W : List UInt8)
    (h1 : decodeUntilStop d.toBlockDecoder p s = some (endPos, false, syms₁))
    (h2 : runChunked d.toBlockDecoder endPos rest = some (endFinal, fin, symsRest)) :
    (runChunked d.toBlockDecoder p (s :: rest)).bind (fun (_, _, syms) => resolveLZ77 syms W) =
      (resolveLZ77 syms₁ W).bind (fun out₁ => resolveLZ77 symsRest out₁) := by
  simp only [runChunked, h1, h2, Option.bind_some]
  exact resolveLZ77_append_eobFree syms₁ symsRest W
    (decodeUntilStop_eobFree d p s endPos false syms₁ h1)

private theorem resolve_append_eobFree {α : Type} [Inhabited α] :
    ∀ (xs ys : List (Sym α)) (acc : List α),
      (∀ x ∈ xs, x ≠ .endOfBlock) →
      resolve (xs ++ ys) acc = (resolve xs acc).bind (fun out => resolve ys out)
  | [], _, _, _ => rfl
  | .endOfBlock :: _, _, _, heob => absurd rfl (heob .endOfBlock List.mem_cons_self)
  | .literal b :: rest, ys, acc, heob => by
      simp only [List.cons_append, resolve]
      exact resolve_append_eobFree rest ys (acc ++ [b])
        (fun x hx => heob x (List.mem_cons_of_mem _ hx))
  | .reference len dist :: rest, ys, acc, heob => by
      simp only [List.cons_append, resolve]
      split
      · rfl
      · exact resolve_append_eobFree rest ys _
          (fun x hx => heob x (List.mem_cons_of_mem _ hx))

private theorem liftSyms_append {n : Nat} (xs ys : List LZ77Symbol) :
    liftSyms n (xs ++ ys) = liftSyms n xs ++ liftSyms n ys := by
  simp [liftSyms, List.map_append]

private theorem liftSyms_eobFree {n : Nat} (xs : List LZ77Symbol)
    (heob : ∀ x ∈ xs, x ≠ .endOfBlock) :
    ∀ x ∈ liftSyms n xs, x ≠ .endOfBlock := by
  intro x hx
  unfold liftSyms at hx
  obtain ⟨y, hy, rfl⟩ := List.mem_map.mp hx
  obtain ⟨z, hz, rfl⟩ := List.mem_map.mp hy
  cases z with
  | literal _ => simp [ofLZ77, Sym.map]
  | reference _ _ => simp [ofLZ77, Sym.map]
  | endOfBlock => exact absurd rfl (heob .endOfBlock hz)

private theorem resolve_botFree {n : Nat} :
    ∀ (syms : List (Sym (WindowSym n))) (acc out : List (WindowSym n)),
      (∀ s, .literal s ∈ syms → s ≠ .bot) →
      (∀ s ∈ acc, s ≠ .bot) →
      resolve syms acc = some out →
      ∀ s ∈ out, s ≠ .bot
  | [], acc, out, _, hacc, hres => by
      simp [resolve] at hres; subst hres; exact hacc
  | .endOfBlock :: _, acc, out, _, hacc, hres => by
      simp [resolve] at hres; subst hres; exact hacc
  | .literal b :: rest, acc, out, hsyms, hacc, hres => by
      simp only [resolve] at hres
      apply resolve_botFree rest (acc ++ [b]) out
        (fun s hs => hsyms s (List.mem_cons_of_mem _ hs)) _ hres
      intro s hs
      rcases List.mem_append.mp hs with h1 | h2
      · exact hacc s h1
      · simp only [List.mem_singleton] at h2
        subst h2; exact hsyms s List.mem_cons_self
  | .reference len dist :: rest, acc, out, hsyms, hacc, hres => by
      simp only [resolve] at hres
      split at hres
      · contradiction
      · rename_i hbad
        have hd : dist ≠ 0 ∧ dist ≤ acc.length := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at hbad
          exact hbad
        apply resolve_botFree rest _ out
          (fun s hs => hsyms s (List.mem_cons_of_mem _ hs)) _ hres
        intro s hs
        rcases List.mem_append.mp hs with h1 | h2
        · exact hacc s h1
        · obtain ⟨i, rfl⟩ := List.mem_ofFn.mp h2
          have hlt : acc.length - dist + i.val % dist < acc.length := by
            have := Nat.mod_lt i.val (Nat.pos_of_ne_zero hd.1); omega
          rw [getElem!_pos acc _ hlt]
          exact hacc _ (List.getElem_mem hlt)

private def totalEval {n : Nat} (W : List UInt8) : WindowSym n → UInt8
  | .bot => 0
  | .byte b => b
  | .ref w => W[w.val]!

/-- Relation certifying that a single EOB-free, distance-bounded LZ77 chunk resolves from
    `initWindow n` to a `WindowMap n`. -/
def chunkWindowMap (n : Nat) (c : List LZ77Symbol) (Φ : WindowMap n) : Prop :=
  distsWithinLZ77 n c ∧
  (∀ x ∈ c, x ≠ .endOfBlock) ∧
  ∃ (out : List (WindowSym n)) (h : n ≤ out.length),
    resolve (liftSyms n c) (initWindow n) = some out ∧
    extractWindow out h = Φ

theorem chunkWindowMap_isBotFree {n : Nat} {c : List LZ77Symbol} {Φ : WindowMap n}
    (hc : chunkWindowMap n c Φ) : Φ.isBotFree := by
  obtain ⟨_, _, out, hlen, hres, hex⟩ := hc
  have hbot : ∀ s ∈ out, s ≠ .bot :=
    resolve_botFree (liftSyms n c) (initWindow n) out
      (fun s hs => by
        unfold liftSyms at hs
        obtain ⟨y, _, hy⟩ := List.mem_map.mp hs
        cases y with
        | literal _ => simp only [Sym.map, Sym.literal.injEq] at hy; subst hy; simp
        | reference _ _ => simp [Sym.map] at hy
        | endOfBlock => simp [Sym.map] at hy)
      (fun s hs => by
        obtain ⟨w, rfl⟩ := List.mem_ofFn.mp hs; simp)
      hres
  intro j
  rw [← hex]
  exact hbot _ (List.getElem_mem (by omega))

/-- Composing two certified chunks yields the monoid product `Φ₂.comp Φ₁` (`Φ₂ * Φ₁`). -/
theorem chunkWindowMap_append {n : Nat} {c₁ c₂ : List LZ77Symbol} {Φ₁ Φ₂ : WindowMap n}
    (h1 : chunkWindowMap n c₁ Φ₁) (h2 : chunkWindowMap n c₂ Φ₂) :
    chunkWindowMap n (c₁ ++ c₂) (Φ₂.comp Φ₁) := by
  obtain ⟨hd₁, he₁, out₁, hlen₁, hr₁, hx₁⟩ := h1
  obtain ⟨hd₂, he₂, out₂, hlen₂, hr₂, hx₂⟩ := h2
  refine ⟨?_, ?_, ?_⟩
  · intro len dist hm
    rcases List.mem_append.mp hm with h | h
    · exact hd₁ len dist h
    · exact hd₂ len dist h
  · intro x hx
    rcases List.mem_append.mp hx with h | h
    · exact he₁ x h
    · exact he₂ x h
  · obtain ⟨hres_comp, hex_comp⟩ := resolve_compose_extractWindow Φ₁ c₂ out₂ hr₂ hlen₂
    let P := out₁.take (out₁.length - n)
    let out₂' := out₂.map (WindowSym.subst Φ₁)
    refine ⟨P ++ out₂', by simp [out₂']; omega, ?_, ?_⟩
    · rw [liftSyms_append, resolve_append_eobFree _ _ _ (liftSyms_eobFree c₁ he₁),
        hr₁, Option.bind_some, continuation_depends_only_on_windowMap out₁ hlen₁ c₂ hd₂,
        hx₁, hres_comp]
      rfl
    · ext j
      have hlen2' : n ≤ out₂'.length := by simp [out₂']; omega
      have hidx : (P ++ out₂').length - n + j.val = P.length + (out₂'.length - n + j.val) := by
        simp only [List.length_append]; omega
      have hslot : (extractWindow (P ++ out₂') (by simp [out₂']; omega)).slot j =
          (extractWindow out₂' hlen2').slot j := by
        simp only [extractWindow, hidx, List.getElem_append_right (Nat.le_add_right _ _)]
        congr 1; omega
      rw [hslot, hex_comp, hx₂]

/-- Concrete `resolveLZ77` agreement for a certified chunk: the final `n` bytes of the decoded
    output equal `Φ.applyList W`. -/
theorem chunkWindowMap_resolveLZ77_drop {n : Nat} {c : List LZ77Symbol} {Φ : WindowMap n}
    (hc : chunkWindowMap n c Φ) (W : List UInt8) (hW : W.length = n) :
    (resolveLZ77 c W).map (fun outB => outB.drop (outB.length - n)) = Φ.applyList W := by
  have hbf := chunkWindowMap_isBotFree hc
  obtain ⟨_, _, out, hlen, hres, hex⟩ := hc
  have hmap := resolve_map (totalEval W) (liftSyms n c) (initWindow n)
  have hinit : (initWindow n).map (totalEval W) = W := by
    apply List.ext_getElem
    · simp [initWindow, hW]
    · intro i _ h2
      simp only [initWindow, List.getElem_map, List.getElem_ofFn, totalEval]
      rw [getElem!_pos W i h2]
  have hsyms : (liftSyms n c).map (Sym.map (totalEval W)) = c.map ofLZ77 := by
    unfold liftSyms
    rw [List.map_map]
    have : Sym.map (totalEval W) ∘ Sym.map (WindowSym.byte (n := n)) = id := by
      funext s; cases s <;> rfl
    rw [this, List.map_id]
  rw [hinit, hsyms, resolve_byte, hres] at hmap
  rw [← hmap, Option.map_some, Option.map_some]
  have hdrop : (out.map (totalEval W)).drop ((out.map (totalEval W)).length - n) =
      (List.ofFn Φ.slot).map (totalEval W) := by
    rw [List.length_map, ← List.map_drop, ← ofFn_extractWindow out hlen, hex]
  rw [hdrop]
  symm
  unfold WindowMap.applyList WindowMap.apply
  rw [option_mapM_eq_some_iff]
  refine ⟨by simp, fun i h1 h2 => ?_⟩
  simp only [List.getElem_ofFn, List.getElem_map]
  cases hslot : Φ.slot ⟨i, by simpa using h1⟩ with
  | bot => exact absurd hslot (hbf _)
  | byte b => simp [WindowSym.apply, totalEval]
  | ref u =>
      simp only [WindowSym.apply, winFn, totalEval]
      rw [getElem!_pos W u.val (by omega), List.getElem?_eq_getElem (by omega)]

/-- Chronological folding of `WindowMap.applyList` over bot-free maps equals applying the
    reversed monoid product `φs.reverse.prod`. -/
theorem foldl_applyList_eq_prod {n : Nat} :
    ∀ (φs : List (WindowMap n)) (W : List UInt8),
      W.length = n →
      (∀ φ ∈ φs, φ.isBotFree) →
      φs.foldl (fun acc φ => acc.bind φ.applyList) (some W) = φs.reverse.prod.applyList W
  | [], W, hW, _ => by
      simp only [List.foldl_nil, List.reverse_nil, List.prod_nil]
      symm
      change (WindowMap.id n).apply (winFn n W) = some W
      rw [WindowMap.apply_eq_some_iff]
      exact ⟨hW, fun j hj => by simp [WindowMap.id, WindowSym.apply, winFn, List.getElem?_eq_getElem hj]⟩
  | φ :: rest, W, hW, hbf => by
      have hφbf : φ.isBotFree := hbf φ List.mem_cons_self
      have hrestbf : ∀ ψ ∈ rest, ψ.isBotFree := fun ψ hψ => hbf ψ (List.mem_cons_of_mem _ hψ)
      have hdef : ∀ w : Fin n, (φ.slot w).apply (winFn n W) ≠ none := fun w => by
        cases hslot : φ.slot w with
        | bot => exact absurd hslot (hφbf w)
        | byte _ => simp [WindowSym.apply]
        | ref u => simp [WindowSym.apply, winFn, List.getElem?_eq_getElem (by omega : u.val < W.length)]
      obtain ⟨W', hW'⟩ := mapM_isSome_of_forall (WindowSym.apply (winFn n W)) (List.ofFn φ.slot)
        fun s hs => by obtain ⟨w, rfl⟩ := List.mem_ofFn.mp hs; exact hdef w
      change φ.applyList W = some W' at hW'
      have hW'len : W'.length = n := ((WindowMap.apply_eq_some_iff φ (winFn n W) W').mp hW').1
      simp only [List.foldl_cons, Option.bind_some, hW',
        List.reverse_cons, List.prod_append, List.prod_singleton]
      rw [foldl_applyList_eq_prod rest W' hW'len hrestbf]
      change rest.reverse.prod.applyList W' = (rest.reverse.prod.comp φ).applyList W
      rw [← WindowMap.apply_comp rest.reverse.prod φ W hW hφbf, hW', Option.bind_some]

/-- **Pipeline Window-Map Soundness:** for a chronological list of certified chunks
    `chunks : List (List LZ77Symbol × WindowMap n)`, since `ψ * φ = ψ.comp φ` applies `φ`
    before `ψ`, the reversed product `prodMap = (chunks.map Prod.snd).reverse.prod`:
    1. is the extracted `WindowMap n` of resolving `chunks`'s flattened symbol stream from
       `initWindow n`;
    2. is bot-free;
    3. acts on any partial history `H : Fin n → Option UInt8` via `MulAction` (`•`) identically
       to chronological application `foldr WindowMap.applyFn H` over the reversed list; and
    4. computes the exact final `n`-byte window of `resolveLZ77 flat W` for any `n`-byte `W`. -/
theorem pipeline_windowMap_sound {n : Nat} (chunks : List (List LZ77Symbol × WindowMap n))
    (hchunks : ∀ p ∈ chunks, chunkWindowMap n p.1 p.2) :
    let flat := (chunks.map Prod.fst).flatten
    let prodMap := (chunks.map Prod.snd).reverse.prod
    chunkWindowMap n flat prodMap ∧
      prodMap.isBotFree ∧
      (∀ (H : Fin n → Option UInt8),
        prodMap • H = (chunks.map Prod.snd).reverse.foldr WindowMap.applyFn H) ∧
      (∀ (W : List UInt8), W.length = n →
        (resolveLZ77 flat W).map (fun outB => outB.drop (outB.length - n)) =
          prodMap.applyList W) := by
  have hflat : chunkWindowMap n (chunks.map Prod.fst).flatten (chunks.map Prod.snd).reverse.prod := by
    induction chunks with
    | nil =>
        simp only [List.map_nil, List.flatten_nil, List.reverse_nil, List.prod_nil]
        refine ⟨(fun _ _ hm => nomatch hm), (fun _ hx => nomatch hx), initWindow n, by simp, rfl, ?_⟩
        ext j; simp [extractWindow, initWindow]; rfl
    | cons p rest ih =>
        have hp : chunkWindowMap n p.1 p.2 := hchunks p List.mem_cons_self
        have hr := ih (fun q hq => hchunks q (List.mem_cons_of_mem _ hq))
        simp only [List.map_cons, List.flatten_cons, List.reverse_cons,
          List.prod_append, List.prod_singleton]
        exact chunkWindowMap_append hp hr
  exact ⟨hflat,
    chunkWindowMap_isBotFree hflat,
    fun H => WindowMap.applyFn_list_prod (chunks.map Prod.snd).reverse H,
    fun W hW => chunkWindowMap_resolveLZ77_drop hflat W hW⟩

end Upigz.Composition

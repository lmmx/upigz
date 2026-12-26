import Upigz.Speculative

/-!
# Chunk composition, boundary necessity/sufficiency, and fallback merging

This module builds on `Upigz.Speculative` (kept unchanged) and proves the exact information
required to compose speculative DEFLATE chunks across the 32 KiB history boundary:

* `WindowSym n`: symbolic window values (`bot | byte b | ref w`), unifying an unknown `n`-byte
  history, short histories (`o_k < n`), and chunks shorter than `n`.
* `WindowMap n`: the endomorphism monoid over `n`-slot symbolic windows, with `id`, `comp`,
  `applyFn`, `apply`, and `applyList`. Proves `comp_assoc`, `id_comp`, `comp_id`, `applyFn_comp`,
  `apply_comp_of_valid`, `apply_comp_of_total`, and `apply_comp`.
* `resolve_suffix_window` / `resolveLZ77_suffix_window`: proves
  `resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W` whenever every reference in
  `syms` satisfies `dist ≤ W.length` (the missing link from `#20`).
* **Necessary & Sufficient Boundary Theorem**: chunk continuation depends only on `WindowMap n`
  (`continuation_depends_only_on_windowMap`, `resolve_compose_windowMap`,
  `resolve_compose_extractWindow`), downstream resolution observes only `activeDom Φ`
  (`applyFn_depends_only_on_activeDom`, `apply_depends_only_on_activeDom`,
  `continuation_apply_depends_only_on_activeDom`, `activeDom_necessary`), and `WindowMap n` is
  minimal (`windowMap_minimal`).
* **Zero-Marker Absorption Theorem** (`dead_marker_invariant`): once all `n` window slots hold
  only `byte`, no literal or valid `dist ≤ n` copy can produce `ref` or `bot`, and `activeDom`
  is empty (`dead_marker_activeDom_empty`, `dead_marker_comp`).
* **Short-History / Malformed-Distance Exactness Theorem** (`short_history_exactness`,
  `short_history_exactness_from_markers`): speculative decode plus final `apply` over a
  `bot`-padded short history of length `k ≤ n` succeeds with the exact bytes iff sequential
  `resolveLZ77` succeeds from `W` (when matches have `len ≥ 1`, as in DEFLATE `3..=258`).
  Also includes `short_history_len_zero_counterexample` showing why `len ≥ 1` is needed.
* **Chaining & Fallback Merge Lemma** (`chaining_certifies_boundary`,
  `false_positive_rejected`, `fallback_merge_exact`, `fallback_merge_resolve_exact`,
  `pipeline_soundness_by_induction`): formalizes obligation (b) across arbitrary
  `stored`/`fixed`/`dynamic` block types.

All proofs use standard Lean axioms only (`propext`, `Quot.sound`, and `Classical.choice`
where pulled in by core library lemmas; see `research/CHARTER-AXIONS.txt`), with zero `sorry`.
-/

namespace Upigz.Composition

open Deflate.Spec
open Upigz.Speculative

/-! ## 1. Symbolic window alphabet and `WindowMap` endomorphism monoid -/

/-- A symbolic byte in an `n`-slot sliding window:
    * `bot` — absent/uninitialized history position (e.g. before stream start when `o_k < n`);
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
  ext j
  simp only [WindowMap.comp]
  exact WindowSym.subst_comp ψ φ (χ.slot j)

/-- Left identity of `WindowMap` composition. -/
theorem WindowMap.id_comp {n : Nat} (φ : WindowMap n) :
    (WindowMap.id n).comp φ = φ := by
  ext j
  rfl

/-- Right identity of `WindowMap` composition. -/
theorem WindowMap.comp_id {n : Nat} (φ : WindowMap n) :
    φ.comp (WindowMap.id n) = φ := by
  ext j
  simp only [WindowMap.comp]
  exact WindowSym.subst_id (φ.slot j)

theorem WindowSym.apply_subst {n : Nat} (φ : WindowMap n) (H : Fin n → Option UInt8)
    (s : WindowSym n) :
    (s.subst φ).apply H = s.apply (φ.applyFn H) := by
  cases s <;> rfl

theorem WindowMap.applyFn_id {n : Nat} (H : Fin n → Option UInt8) :
    (WindowMap.id n).applyFn H = H := by
  funext j
  rfl

/-- Unconditional homomorphism law for partial-history application. -/
theorem WindowMap.applyFn_comp {n : Nat} (ψ φ : WindowMap n) (H : Fin n → Option UInt8) :
    (ψ.comp φ).applyFn H = ψ.applyFn (φ.applyFn H) := by
  funext j
  simp only [WindowMap.applyFn, WindowMap.comp]
  exact WindowSym.apply_subst φ H (ψ.slot j)

private theorem mapM_eq_some_iff_forall {α β : Type} (f : α → Option β) :
    ∀ (xs : List α) (ys : List β),
      xs.mapM f = some ys ↔
        xs.length = ys.length ∧ ∀ (i : Nat) (h1 : i < xs.length) (h2 : i < ys.length),
          f xs[i] = some ys[i]
  | [], [] => by simp
  | [], _ :: _ => by simp
  | x :: xs, [] => by
      simp only [List.mapM_cons, bind, Option.bind, List.length_cons, List.length_nil]
      constructor
      · intro h
        cases hfx : f x with
        | none => simp [hfx] at h
        | some b =>
            simp only [hfx] at h
            cases hxs : xs.mapM f with
            | none => simp [hxs] at h
            | some bs => simp [hxs] at h
      · rintro ⟨hlen, _⟩
        omega
  | x :: xs, y :: ys => by
      simp only [List.mapM_cons, bind, Option.bind]
      cases hfx : f x with
      | none =>
          constructor
          · intro h; contradiction
          · rintro ⟨_, hall⟩
            have h0 := hall 0 (by simp) (by simp)
            simp only [List.getElem_cons_zero, hfx] at h0
            contradiction
      | some b =>
          cases hrest : xs.mapM f with
          | none =>
              constructor
              · intro h; contradiction
              · rintro ⟨hlen, hall⟩
                simp only [List.length_cons, Nat.add_right_cancel_iff] at hlen
                have hiff := (mapM_eq_some_iff_forall f xs ys).mpr ⟨hlen, fun i h1 h2 => by
                  have := hall (i + 1) (by simp [h1]) (by simp [h2])
                  simpa using this⟩
                rw [hrest] at hiff
                contradiction
          | some bs =>
              constructor
              · intro h
                rcases h with ⟨rfl, rfl⟩
                obtain ⟨hlen, hall⟩ := (mapM_eq_some_iff_forall f xs ys).mp hrest
                refine ⟨by simp [hlen], fun i h1 h2 => ?_⟩
                cases i with
                | zero => simpa using hfx
                | succ j => exact hall j (by simpa using h1) (by simpa using h2)
              · rintro ⟨hlen, hall⟩
                have hby : b = y := by
                  have := hall 0 (by simp) (by simp)
                  simp only [List.getElem_cons_zero, hfx, Option.some.injEq] at this
                  exact this
                have hbs : bs = ys := by
                  have hiff := (mapM_eq_some_iff_forall f xs ys).mpr
                    ⟨by simpa using hlen, fun i h1 h2 => by
                      have := hall (i + 1) (by simp [h1]) (by simp [h2])
                      simpa using this⟩
                  rw [hrest] at hiff
                  exact Option.some.inj hiff
                simp [hby, hbs]

private theorem mapM_map_option {α β γ : Type} (g : α → β) (f : β → Option γ) :
    ∀ (xs : List α), (xs.map g).mapM f = xs.mapM (fun a => f (g a))
  | [] => rfl
  | x :: xs => by
      simp only [List.map_cons, List.mapM_cons, mapM_map_option g f xs]

theorem WindowMap.apply_eq_some_iff {n : Nat} (φ : WindowMap n)
    (H : Fin n → Option UInt8) (W' : List UInt8) :
    φ.apply H = some W' ↔
      W'.length = n ∧ ∀ (j : Fin n) (h : j.val < W'.length),
        (φ.slot j).apply H = some W'[j.val] := by
  unfold WindowMap.apply
  rw [mapM_eq_some_iff_forall]
  constructor
  · rintro ⟨hlen, hall⟩
    have hWlen : W'.length = n := by simp [hlen.symm]
    refine ⟨hWlen, fun j h => ?_⟩
    have := hall j.val (by simp [j.isLt]) h
    simpa using this
  · rintro ⟨hWlen, hall⟩
    refine ⟨by simp [hWlen], fun i h1 h2 => ?_⟩
    have hi : i < n := by simpa using h1
    simpa using hall ⟨i, hi⟩ h2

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
  rw [WindowMap.winFn_of_apply φ H W' h]
  unfold WindowMap.apply
  have hcomp : List.ofFn (ψ.comp φ).slot = (List.ofFn ψ.slot).map (WindowSym.subst φ) := by
    apply List.ext_getElem <;> simp [WindowMap.comp]
  rw [hcomp, mapM_map_option]
  have hfn : (fun s => (s.subst φ).apply H) = WindowSym.apply (φ.applyFn H) :=
    funext fun s => WindowSym.apply_subst φ H s
  rw [hfn]

private theorem mapM_isSome_of_forall {α β : Type} (f : α → Option β) :
    ∀ (xs : List α), (∀ x ∈ xs, f x ≠ none) → ∃ ys, xs.mapM f = some ys
  | [], _ => ⟨[], rfl⟩
  | x :: xs, hall => by
      have hx := hall x List.mem_cons_self
      cases hfx : f x with
      | none => exact absurd hfx hx
      | some b =>
          obtain ⟨bs, hbs⟩ := mapM_isSome_of_forall f xs
            (fun y hy => hall y (List.mem_cons_of_mem _ hy))
          exact ⟨b :: bs, by simp [hfx, hbs]⟩

/-- `apply_comp` when every slot of `φ` is defined under `H`. -/
theorem WindowMap.apply_comp_of_total {n : Nat} (ψ φ : WindowMap n)
    (H : Fin n → Option UInt8) (hdef : ∀ w : Fin n, (φ.slot w).apply H ≠ none) :
    (φ.apply H).bind (fun W' => ψ.apply (winFn n W')) = (ψ.comp φ).apply H := by
  have hall : ∀ s ∈ List.ofFn φ.slot, s.apply H ≠ none := by
    intro s hs
    obtain ⟨w, rfl⟩ := List.mem_ofFn.mp hs
    exact hdef w
  obtain ⟨W', hW'⟩ := mapM_isSome_of_forall (WindowSym.apply H) (List.ofFn φ.slot) hall
  have hW'' : φ.apply H = some W' := hW'
  rw [hW'']
  exact WindowMap.apply_comp_of_valid ψ φ H W' hW''

/-- `apply_comp` on concrete `n`-byte windows when `φ` contains no `bot`. -/
theorem WindowMap.apply_comp {n : Nat} (ψ φ : WindowMap n) (W : List UInt8)
    (hW : W.length = n) (hbf : φ.isBotFree) :
    (φ.applyList W).bind (fun W' => ψ.applyList W') = (ψ.comp φ).applyList W := by
  apply WindowMap.apply_comp_of_total ψ φ (winFn n W)
  intro w
  cases hslot : φ.slot w with
  | bot => exact absurd hslot (hbf w)
  | byte b => simp [WindowSym.apply]
  | ref u =>
      simp only [WindowSym.apply, winFn, List.getElem?_eq_getElem (by omega : u.val < W.length)]
      simp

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
  · intro i h1 h2
    simp only [extractWindow, List.getElem_ofFn, List.getElem_drop]

theorem extractWindow_ofFn {n : Nat} (Φ : WindowMap n) :
    extractWindow (List.ofFn Φ.slot) (by simp) = Φ := by
  ext j
  simp [extractWindow]

/-! ## 2. `resolve_suffix_window` (the missing link from `#20`) -/

/-- Every back-reference in `syms` has distance at most `Wlen`. -/
def distsWithin {α : Type} (Wlen : Nat) (syms : List (Sym α)) : Prop :=
  ∀ len dist, .reference len dist ∈ syms → dist ≤ Wlen

/-- `LZ77Symbol` version of `distsWithin`. -/
def distsWithinLZ77 (Wlen : Nat) (syms : List LZ77Symbol) : Prop :=
  ∀ len dist, .reference len dist ∈ syms → dist ≤ Wlen

private theorem getElem!_append_add {α : Type} [Inhabited α] (P W : List α) (k : Nat) :
    (P ++ W)[P.length + k]! = W[k]! := by
  rw [List.getElem!_eq_getElem?_getD, List.getElem!_eq_getElem?_getD,
    List.getElem?_append_right (by omega)]
  congr 2; omega

private theorem copied_suffix_window {α : Type} [Inhabited α] (P W : List α) (len dist : Nat)
    (hd : dist ≤ W.length) :
    (List.ofFn fun (i : Fin len) =>
      (P ++ W)[((P ++ W).length - dist) + (i.val % dist)]!)
      = (List.ofFn fun (i : Fin len) => W[(W.length - dist) + (i.val % dist)]!) := by
  apply List.ext_getElem (by simp)
  intro i h1 h2
  simp only [List.getElem_ofFn, List.length_append]
  rw [show P.length + W.length - dist + (i % dist)
        = P.length + (W.length - dist + (i % dist)) from by omega]
  exact getElem!_append_add P W _

/-- **Suffix-window theorem (generic alphabet).** When every reference in `syms` has
    `dist ≤ W.length`, resolving `syms` from `P ++ W` equals resolving from `W` and prepending
    `P` — including failure (`none`), since `dist = 0` fails on both sides. -/
theorem resolve_suffix_window {α : Type} [Inhabited α] :
    ∀ (syms : List (Sym α)) (P W : List α),
      distsWithin W.length syms →
      resolve syms (P ++ W) = (P ++ ·) <$> resolve syms W
  | [], P, W, _ => by simp [resolve]
  | .endOfBlock :: _, P, W, _ => by simp [resolve]
  | .literal b :: rest, P, W, hdist => by
      simp only [resolve]
      have hrest : distsWithin (W ++ [b]).length rest := by
        intro l d hm
        have := hdist l d (List.mem_cons_of_mem _ hm)
        simp only [List.length_append]
        omega
      have ih := resolve_suffix_window rest P (W ++ [b]) hrest
      rwa [← List.append_assoc] at ih
  | .reference len dist :: rest, P, W, hdist => by
      have hdle : dist ≤ W.length := hdist len dist List.mem_cons_self
      simp only [resolve]
      by_cases hd0 : dist = 0
      · subst hd0
        simp
      · have hnotW : ¬ (dist == 0 || dist > W.length) = true := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or]
          exact ⟨hd0, by omega⟩
        have hnotPW : ¬ (dist == 0 || dist > (P ++ W).length) = true := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, List.length_append]
          exact ⟨hd0, by omega⟩
        rw [ite_eq_right hnotPW, ite_eq_right hnotW]
        rw [copied_suffix_window P W len dist hdle]
        let copied := List.ofFn fun (i : Fin len) => W[W.length - dist + i.val % dist]!
        have hrest : distsWithin (W ++ copied).length rest := by
          intro l d hm
          have := hdist l d (List.mem_cons_of_mem _ hm)
          simp only [List.length_append]
          omega
        have ih := resolve_suffix_window rest P (W ++ copied) hrest
        change resolve rest (P ++ W ++ copied) = (P ++ ·) <$> resolve rest (W ++ copied)
        rwa [← List.append_assoc] at ih

/-- **Suffix-window theorem for lean-zip's `resolveLZ77`** (the missing link from `#20`). -/
theorem resolveLZ77_suffix_window (syms : List LZ77Symbol) (P W : List UInt8)
    (hdist : distsWithinLZ77 W.length syms) :
    resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W := by
  rw [← resolve_byte, ← resolve_byte]
  apply resolve_suffix_window
  intro l d hm
  obtain ⟨s, hs, hmap⟩ := List.mem_map.mp hm
  cases s with
  | literal _ => simp [ofLZ77] at hmap
  | endOfBlock => simp [ofLZ77] at hmap
  | reference l' d' =>
      simp only [ofLZ77, Sym.reference.injEq] at hmap
      obtain ⟨_, rfl⟩ := hmap
      exact hdist l' d' hs

/-- Specialization of `resolveLZ77_suffix_window` to DEFLATE's 32 KiB window. -/
theorem resolveLZ77_suffix_window_deflate (syms : List LZ77Symbol) (P W : List UInt8)
    (hW : W.length = window) (hdist : distsWithinLZ77 window syms) :
    resolveLZ77 syms (P ++ W) = (P ++ ·) <$> resolveLZ77 syms W :=
  resolveLZ77_suffix_window syms P W (hW ▸ hdist)

/-! ## 3. Necessary & Sufficient Boundary Theorem, `activeDom`, and Minimality -/

/-- Lift a `LZ77Symbol` list to symbolic byte symbols. -/
def liftSyms (n : Nat) (syms : List LZ77Symbol) : List (Sym (WindowSym n)) :=
  (syms.map ofLZ77).map (Sym.map WindowSym.byte)

/-- **Chunk continuation depends only on `WindowMap` (prefix stripping).**
    If chunk 1 produces `out₁` (`n ≤ out₁.length`) and `syms₂` only references distances `≤ n`,
    then resolving `syms₂` from `out₁` produces the exact same continuation as resolving from
    `List.ofFn (extractWindow out₁ _).slot`, prefixed by `out₁.take (out₁.length - n)`. -/
theorem continuation_depends_only_on_windowMap {n : Nat}
    (out₁ : List (WindowSym n)) (h₁ : n ≤ out₁.length) (syms₂ : List LZ77Symbol)
    (hdist : distsWithinLZ77 n syms₂) :
    resolve (liftSyms n syms₂) out₁ =
      (out₁.take (out₁.length - n) ++ ·) <$>
        resolve (liftSyms n syms₂) (List.ofFn (extractWindow out₁ h₁).slot) := by
  have hsplit : out₁.take (out₁.length - n) ++ List.ofFn (extractWindow out₁ h₁).slot = out₁ := by
    rw [ofFn_extractWindow]
    exact List.take_append_drop _ out₁
  have hlen : (List.ofFn (extractWindow out₁ h₁).slot).length = n := by simp
  have hsw := resolve_suffix_window (liftSyms n syms₂)
    (out₁.take (out₁.length - n)) (List.ofFn (extractWindow out₁ h₁).slot) (by
      rw [hlen]
      intro l d hm
      obtain ⟨s, hs, hmap⟩ := List.mem_map.mp hm
      obtain ⟨z, hz, hzm⟩ := List.mem_map.mp hs
      cases z with
      | literal _ =>
          simp only [ofLZ77] at hzm
          subst hzm
          simp [Sym.map] at hmap
      | endOfBlock =>
          simp only [ofLZ77] at hzm
          subst hzm
          simp [Sym.map] at hmap
      | reference l' d' =>
          simp only [ofLZ77, Sym.map] at hzm hmap
          subst hzm
          simp only [Sym.reference.injEq] at hmap
          obtain ⟨_, rfl⟩ := hmap
          exact hdist l' d' hz)
  rwa [hsplit] at hsw

/-- **Symbolic composition theorem:** resolving `syms₂` from `List.ofFn Φ.slot` equals
    resolving `syms₂` from `initWindow n` and substituting `Φ`. -/
theorem resolve_compose_windowMap {n : Nat} (Φ : WindowMap n) (syms₂ : List LZ77Symbol) :
    resolve (liftSyms n syms₂) (List.ofFn Φ.slot) =
      (resolve (liftSyms n syms₂) (initWindow n)).map (List.map (WindowSym.subst Φ)) := by
  have h := (resolve_map (WindowSym.subst Φ) (liftSyms n syms₂) (initWindow n)).symm
  have hinit : (initWindow n).map (WindowSym.subst Φ) = List.ofFn Φ.slot := by
    apply List.ext_getElem <;> simp [initWindow, WindowSym.subst]
  have hsyms : (liftSyms n syms₂).map (Sym.map (WindowSym.subst Φ)) = liftSyms n syms₂ := by
    unfold liftSyms
    rw [List.map_map, List.map_map, List.map_map]
    exact List.map_congr_left fun z _ => by cases z <;> rfl
  rw [hinit, hsyms] at h
  exact h

/-- Corollary: composing the extracted `WindowMap` of chunk 2 with `Φ` gives the monoid
    product `Ψ.comp Φ`. -/
theorem resolve_compose_extractWindow {n : Nat} (Φ : WindowMap n) (syms₂ : List LZ77Symbol)
    (out₂ : List (WindowSym n)) (hres : resolve (liftSyms n syms₂) (initWindow n) = some out₂)
    (h₂ : n ≤ out₂.length) :
    let out₁₂ := out₂.map (WindowSym.subst Φ)
    resolve (liftSyms n syms₂) (List.ofFn Φ.slot) = some out₁₂ ∧
      extractWindow out₁₂ (by simpa [out₁₂] using h₂) = (extractWindow out₂ h₂).comp Φ := by
  refine ⟨?_, ?_⟩
  · rw [resolve_compose_windowMap, hres]; rfl
  · ext j
    simp [extractWindow, WindowMap.comp]

/-- The **active domain** of a window map: incoming window slots referenced by at least one
    output slot of `Φ`. -/
def activeDom {n : Nat} (Φ : WindowMap n) (w : Fin n) : Prop :=
  ∃ j : Fin n, Φ.slot j = .ref w

/-- Decidable Boolean check for membership in `activeDom Φ`. -/
def activeDomB {n : Nat} (Φ : WindowMap n) (w : Fin n) : Bool :=
  (List.finRange n).any fun j => decide (Φ.slot j = .ref w)

theorem activeDomB_eq_true_iff {n : Nat} (Φ : WindowMap n) (w : Fin n) :
    activeDomB Φ w = true ↔ activeDom Φ w := by
  unfold activeDomB activeDom
  simp [List.any_eq_true, List.mem_finRange]

/-- **Downstream resolution observes only `activeDom Φ` (slot-wise).** -/
theorem applyFn_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    Φ.applyFn H₁ = Φ.applyFn H₂ := by
  funext j
  unfold WindowMap.applyFn
  cases h : Φ.slot j with
  | bot => rfl
  | byte b => rfl
  | ref w => exact hag w ⟨j, h⟩

private theorem mapM_eq_of_forall {α β : Type} (f g : α → Option β) :
    ∀ (xs : List α), (∀ x ∈ xs, f x = g x) → xs.mapM f = xs.mapM g
  | [], _ => rfl
  | x :: xs, h => by
      simp only [List.mapM_cons, h x List.mem_cons_self,
        mapM_eq_of_forall f g xs (fun y hy => h y (List.mem_cons_of_mem _ hy))]

/-- **Downstream resolution observes only `activeDom Φ` (window application).** -/
theorem apply_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    Φ.apply H₁ = Φ.apply H₂ := by
  unfold WindowMap.apply
  apply mapM_eq_of_forall
  intro s hs
  obtain ⟨j, rfl⟩ := List.mem_ofFn.mp hs
  cases h : Φ.slot j with
  | bot => rfl
  | byte b => rfl
  | ref w => exact hag w ⟨j, h⟩

private theorem liftSyms_no_ref {n : Nat} (syms₂ : List LZ77Symbol)
    (sym : Sym (WindowSym n)) (hsym : sym ∈ liftSyms n syms₂)
    (s : WindowSym n) (hs : sym = .literal s) (w : Fin n) (hw : s = .ref w) : False := by
  unfold liftSyms at hsym
  obtain ⟨x, hx, hxm⟩ := List.mem_map.mp hsym
  obtain ⟨z, _, hzm⟩ := List.mem_map.mp hx
  cases z with
  | literal b =>
      simp only [ofLZ77] at hzm
      subst hzm
      simp only [Sym.map] at hxm
      subst hxm
      simp only [Sym.literal.injEq] at hs
      rw [← hs] at hw
      contradiction
  | endOfBlock =>
      simp only [ofLZ77] at hzm; subst hzm; simp [Sym.map] at hxm; subst hxm; simp at hs
  | reference l d =>
      simp only [ofLZ77] at hzm; subst hzm; simp [Sym.map] at hxm; subst hxm; simp at hs

/-- Any downstream continuation `syms₂` resolved after `Φ` observes only `H` on `activeDom Φ`. -/
theorem continuation_apply_depends_only_on_activeDom {n : Nat} (Φ : WindowMap n)
    (syms₂ : List LZ77Symbol) (H₁ H₂ : Fin n → Option UInt8)
    (hag : ∀ w : Fin n, activeDom Φ w → H₁ w = H₂ w) :
    (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (List.mapM (WindowSym.apply H₁)) =
      (resolve (liftSyms n syms₂) (List.ofFn Φ.slot)).bind (List.mapM (WindowSym.apply H₂)) := by
  have h1 : ∀ (syms : List (Sym (WindowSym n))) (acc : List (WindowSym n)),
      (∀ s ∈ acc, ∀ w, s = .ref w → activeDom Φ w) →
      (∀ sym ∈ syms, ∀ s, sym = .literal s → ∀ w, s = .ref w → activeDom Φ w) →
      (resolve syms acc).bind (List.mapM (WindowSym.apply H₁)) =
        (resolve syms acc).bind (List.mapM (WindowSym.apply H₂)) := by
    intro syms
    induction syms with
    | nil =>
        intro acc hacc _
        simp only [resolve, Option.bind_some]
        apply mapM_eq_of_forall
        intro s hs
        cases s with
        | bot => rfl
        | byte b => rfl
        | ref w => exact hag w (hacc (.ref w) hs w rfl)
    | cons sym rest ih =>
        intro acc hacc hsyms
        cases sym with
        | endOfBlock =>
            simp only [resolve, Option.bind_some]
            apply mapM_eq_of_forall
            intro s hs
            cases s with
            | bot => rfl
            | byte b => rfl
            | ref w => exact hag w (hacc (.ref w) hs w rfl)
        | literal b =>
            simp only [resolve]
            apply ih (acc ++ [b])
            · intro s hs w hw
              rcases List.mem_append.mp hs with h | h
              · exact hacc s h w hw
              · simp only [List.mem_singleton] at h
                exact hsyms (.literal b) List.mem_cons_self s (by rw [h]) w hw
            · intro sym' hsym'
              exact hsyms sym' (List.mem_cons_of_mem _ hsym')
        | reference len dist =>
            simp only [resolve]
            split
            · rfl
            · rename_i h
              have hd : dist ≠ 0 ∧ dist ≤ acc.length := by
                simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at h
                exact h
              apply ih
              · intro s hs w hw
                rcases List.mem_append.mp hs with hmem | hmem
                · exact hacc s hmem w hw
                · obtain ⟨i, hi⟩ := List.mem_ofFn.mp hmem
                  have hlt : acc.length - dist + i.val % dist < acc.length := by
                    have := Nat.mod_lt i.val (Nat.pos_of_ne_zero hd.1)
                    omega
                  have heq : acc[acc.length - dist + i.val % dist] = s := by
                    rw [← hi, getElem!_pos acc _ hlt]
                  exact hacc s (heq ▸ List.getElem_mem hlt) w hw
              · intro sym' hsym'
                exact hsyms sym' (List.mem_cons_of_mem _ hsym')
  apply h1
  · intro s hs w hw
    obtain ⟨j, rfl⟩ := List.mem_ofFn.mp hs
    exact ⟨j, hw⟩
  · intro sym hsym s hs w hw
    exact (liftSyms_no_ref syms₂ sym hsym s hs w hw).elim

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

/-- Helper: any two distinct `WindowSym n` values are separated by some partial history `H`. -/
private theorem windowSym_separated {n : Nat} (x y : WindowSym n) (hne : x ≠ y) :
    ∃ H : Fin n → Option UInt8, x.apply H ≠ y.apply H := by
  cases x with
  | bot =>
      cases y with
      | bot => exact absurd rfl hne
      | byte b => exact ⟨fun _ => some 0, by simp [WindowSym.apply]⟩
      | ref w => exact ⟨fun _ => some 0, by simp [WindowSym.apply]⟩
  | byte b₁ =>
      cases y with
      | bot => exact ⟨fun _ => some 0, by simp [WindowSym.apply]⟩
      | byte b₂ =>
          refine ⟨fun _ => some 0, ?_⟩
          intro hb
          simp only [WindowSym.apply, Option.some.injEq] at hb
          exact hne (congrArg WindowSym.byte hb)
      | ref w =>
          refine ⟨fun _ => some (b₁ + 1), ?_⟩
          intro hb
          simp only [WindowSym.apply, Option.some.injEq] at hb
          have h1 : b₁.toNat = (b₁ + 1).toNat := congrArg UInt8.toNat hb
          simp only [UInt8.toNat_add, UInt8.toNat_ofNat] at h1
          omega
  | ref w₁ =>
      cases y with
      | bot => exact ⟨fun _ => some 0, by simp [WindowSym.apply]⟩
      | byte b =>
          refine ⟨fun _ => some (b + 1), ?_⟩
          intro hb
          simp only [WindowSym.apply, Option.some.injEq] at hb
          have h1 : (b + 1).toNat = b.toNat := congrArg UInt8.toNat hb
          simp only [UInt8.toNat_add, UInt8.toNat_ofNat] at h1
          omega
      | ref w₂ =>
          refine ⟨fun u => if u = w₁ then some 0 else some 1, ?_⟩
          have hwne : w₁ ≠ w₂ := fun hw => hne (congrArg WindowSym.ref hw)
          simp [WindowSym.apply, Ne.symm hwne]

/-- Constructive witness of a differing slot for two distinct `WindowMap n` values
    (avoids `Classical.choice` since `Fin n` is finite and `WindowSym n` has `DecidableEq`). -/
private theorem windowMap_exists_ne {n : Nat} (Φ Ψ : WindowMap n) (hne : Φ ≠ Ψ) :
    ∃ j : Fin n, Φ.slot j ≠ Ψ.slot j := by
  cases h : (List.finRange n).find? (fun j => decide (Φ.slot j ≠ Ψ.slot j)) with
  | some j =>
      refine ⟨j, ?_⟩
      have := List.find?_some h
      simpa using this
  | none =>
      exfalso
      apply hne
      ext j
      have hmem : j ∈ List.finRange n := List.mem_finRange j
      have := List.find?_eq_none.mp h j hmem
      simp only [decide_eq_true_eq] at this
      exact Decidable.of_not_not this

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
  obtain ⟨H, hH⟩ := windowSym_separated (Φ.slot j) (Ψ.slot j) hj
  let d := n - j.val
  have hdpos : 0 < d := by omega
  have hdle : d ≤ n := by omega
  refine ⟨[.reference 1 d], H, ?_, ?_, ?_⟩
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨_, rfl⟩ := hm
    exact hdle
  · intro l' d' hm
    simp only [List.mem_singleton, LZ77Symbol.reference.injEq] at hm
    obtain ⟨rfl, rfl⟩ := hm
    exact ⟨hdpos, by omega⟩
  · have hnot : ¬ (d == 0 || d > n) = true := by
      simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or]
      exact ⟨by omega, by omega⟩
    have hidx : n - d = j.val := by omega
    simp only [liftSyms, List.map_cons, List.map_nil, ofLZ77, Sym.map, resolve,
      List.length_ofFn, hidx]
    rw [ite_eq_right hnot, ite_eq_right hnot]
    simp only [Option.bind_some]
    rw [List.drop_left' (by simp : (List.ofFn Φ.slot).length = n),
        List.drop_left' (by simp : (List.ofFn Ψ.slot).length = n)]
    have hcopy : ∀ (f : Fin n → WindowSym n),
        (List.ofFn fun (i : Fin 1) => (List.ofFn f)[j.val + i.val % d]!) = [f j] := by
      intro f
      simp only [List.ofFn_succ, List.ofFn_zero, Fin.val_zero, Nat.zero_mod, Nat.add_zero]
      rw [getElem!_pos (List.ofFn f) j.val (by simp)]
      simp
    rw [hcopy Φ.slot, hcopy Ψ.slot]
    simp only [List.mapM_cons, List.mapM_nil, bind, Option.bind, pure]
    cases h1 : (Φ.slot j).apply H <;> cases h2 : (Ψ.slot j).apply H
    · exact absurd (by rw [h1, h2]) hH
    · simp
    · simp
    · simp only [ne_eq, Option.some.injEq, List.cons.injEq, and_true]
      intro hb
      exact hH (by rw [h1, h2, hb])

/-! ## 4. Zero-Marker Absorption Theorem (`dead_marker_invariant`) -/

/-- All symbols in the last `n` positions of `acc` are concrete bytes. -/
def tailAllBytes {n : Nat} (acc : List (WindowSym n)) : Prop :=
  ∀ i : Nat, (hi : acc.length - n ≤ i) → (h : i < acc.length) → acc[i].isByte

private theorem resolve_extends_generic {α : Type} [Inhabited α] :
    ∀ (syms : List (Sym α)) (acc out : List α),
      resolve syms acc = some out → acc <+: out
  | [], acc, out, h => by simp [resolve] at h; subst h; exact List.prefix_refl _
  | .literal b :: rest, acc, out, h => by
      simp only [resolve] at h
      exact (List.prefix_append _ _).trans (resolve_extends_generic rest _ _ h)
  | .endOfBlock :: _, acc, out, h => by simp [resolve] at h; subst h; exact List.prefix_refl _
  | .reference len dist :: rest, acc, out, h => by
      simp only [resolve] at h
      split at h
      · contradiction
      · exact (List.prefix_append _ _).trans (resolve_extends_generic rest _ _ h)

/-- **Literal step preserves zero-marker tail.** -/
theorem dead_marker_step_literal {n : Nat} (acc : List (WindowSym n)) (b : UInt8)
    (ht : tailAllBytes acc) :
    tailAllBytes (acc ++ [.byte b]) := by
  intro i hi hlt
  simp only [List.length_append, List.length_singleton] at hi hlt
  by_cases h : i < acc.length
  · rw [List.getElem_append_left h]
    exact ht i (by omega) h
  · have heq : i = acc.length := by omega
    subst heq
    rw [List.getElem_append_right (by omega)]
    simp [WindowSym.isByte]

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
      have := Nat.mod_lt i.val (Nat.pos_of_ne_zero hd0)
      omega
    rw [getElem!_pos acc _ hlt]
    exact ht _ (by omega) hlt
  refine ⟨hcopy, ?_⟩
  intro i hi hlt
  by_cases h : i < acc.length
  · rw [List.getElem_append_left h]
    exact ht i (by
      have hlen := List.length_append (as := acc) (bs := copied)
      omega) h
  · rw [List.getElem_append_right (by omega)]
    exact hcopy _ (List.getElem_mem (by
      simp only [List.length_append] at hlt
      omega))

/-- **Zero-Marker Absorption Theorem (`dead_marker_invariant`).**
    Once the last `n` slots of `acc` contain only `byte`, no sequence of literals or valid
    `dist ≤ n` back-references can produce `ref` or `bot`, and the final `WindowMap` stays
    purely `byte`. -/
theorem dead_marker_invariant {n : Nat} :
    ∀ (syms : List LZ77Symbol) (acc out : List (WindowSym n)),
      n ≤ acc.length →
      tailAllBytes acc →
      distsWithinLZ77 n syms →
      resolve (liftSyms n syms) acc = some out →
      n ≤ out.length ∧
        (∀ s ∈ out.drop acc.length, s.isByte) ∧
        tailAllBytes out
  | [], acc, out, hn, ht, _, hres => by
      simp only [liftSyms, List.map_nil, resolve, Option.some.injEq] at hres
      subst hres
      exact ⟨hn, by simp, ht⟩
  | .endOfBlock :: _, acc, out, hn, ht, _, hres => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, Option.some.injEq] at hres
      subst hres
      exact ⟨hn, by simp, ht⟩
  | .literal b :: rest, acc, out, hn, ht, hdist, hres => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve] at hres
      have ht' := dead_marker_step_literal acc b ht
      have hrest : distsWithinLZ77 n rest := fun l d hm => hdist l d (List.mem_cons_of_mem _ hm)
      obtain ⟨houtn, hdrop, htail⟩ :=
        dead_marker_invariant rest (acc ++ [.byte b]) out (by simp; omega) ht' hrest
          (show resolve (liftSyms n rest) (acc ++ [.byte b]) = some out from hres)
      refine ⟨houtn, ?_, htail⟩
      obtain ⟨t, ht_eq⟩ := resolve_extends_generic _ _ _ hres
      have hdrop_eq : out.drop acc.length = .byte b :: t := by
        rw [← ht_eq, List.append_assoc, List.drop_left]
        rfl
      intro s hs
      rw [hdrop_eq] at hs
      rcases List.mem_cons.mp hs with rfl | hts
      · exact trivial
      · apply hdrop s
        rw [← ht_eq, List.drop_left]
        exact hts
  | .reference len dist :: rest, acc, out, hn, ht, hdist, hres => by
      have hdle : dist ≤ n := hdist len dist List.mem_cons_self
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve] at hres
      split at hres
      · contradiction
      · rename_i h
        have hd : dist ≠ 0 ∧ dist ≤ acc.length := by
          simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at h
          exact h
        let copied := List.ofFn fun (i : Fin len) => acc[acc.length - dist + i.val % dist]!
        obtain ⟨hcopy, ht'⟩ := dead_marker_step_copy acc len dist ht hd.1 hdle hd.2
        have hrest : distsWithinLZ77 n rest := fun l d hm => hdist l d (List.mem_cons_of_mem _ hm)
        obtain ⟨houtn, hdrop, htail⟩ :=
          dead_marker_invariant rest (acc ++ copied) out (by simp; omega) ht' hrest hres
        refine ⟨houtn, ?_, htail⟩
        obtain ⟨t, ht_eq⟩ := resolve_extends_generic _ _ _ hres
        have hdrop_eq : out.drop acc.length = copied ++ t := by
          rw [← ht_eq, List.append_assoc, List.drop_left]
        intro s hs
        rw [hdrop_eq] at hs
        rcases List.mem_append.mp hs with hc | hts
        · exact hcopy s hc
        · apply hdrop s
          rw [← ht_eq, List.drop_left]
          exact hts

/-- Corollary: a `WindowMap` satisfying `allBytes` has an empty `activeDom`. -/
theorem dead_marker_activeDom_empty {n : Nat} (Φ : WindowMap n) (hb : Φ.allBytes) :
    ∀ w : Fin n, ¬ activeDom Φ w := by
  intro w ⟨j, hj⟩
  have := hb j
  rw [hj] at this
  exact this

/-- Corollary: once `Φ.allBytes`, composing with any bot-free `Ψ` remains `allBytes`. -/
theorem dead_marker_comp {n : Nat} (Φ Ψ : WindowMap n) (hb : Φ.allBytes) (hbf : Ψ.isBotFree) :
    (Ψ.comp Φ).allBytes := by
  intro j
  simp only [WindowMap.comp]
  cases h : Ψ.slot j with
  | bot => exact absurd h (hbf j)
  | byte b => simp [WindowSym.subst, WindowSym.isByte]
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
      · rw [mapM_bot_none H xs hx]
        cases WindowSym.apply H x <;> rfl

private theorem short_history_aux {n k : Nat} (hk : k ≤ n) (W : List UInt8) (hW : W.length = k) :
    ∀ (syms : List LZ77Symbol) (accS : List (WindowSym n)) (accB : List UInt8),
      nonEmptyRefs syms →
      accS.mapM (WindowSym.apply (shortHistFn n W)) = some accB →
      (resolve (liftSyms n syms) (List.replicate (n - k) .bot ++ accS)).bind
        (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
        = resolveLZ77 syms accB
  | [], accS, accB, _, hmap => by
      simp only [liftSyms, List.map_nil, resolve, Option.bind_some, resolveLZ77]
      rw [List.drop_left' (List.length_replicate ..)]
      exact hmap
  | .endOfBlock :: _, accS, accB, _, hmap => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, Option.bind_some, resolveLZ77]
      rw [List.drop_left' (List.length_replicate ..)]
      exact hmap
  | .literal b :: rest, accS, accB, hne, hmap => by
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, resolveLZ77, List.append_assoc]
      change (resolve (liftSyms n rest)
          (List.replicate (n - k) (.bot : WindowSym n) ++ (accS ++ [.byte b]))).bind
          (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W))) =
        resolveLZ77 rest (accB ++ [b])
      have hrest_ne : nonEmptyRefs rest := fun l d hm => hne l d (List.mem_cons_of_mem _ hm)
      have hmap' : (accS ++ [WindowSym.byte b]).mapM (WindowSym.apply (shortHistFn n W)) = some (accB ++ [b]) := by
        rw [List.mapM_append, hmap]
        simp [WindowSym.apply]
      exact short_history_aux hk W hW rest (accS ++ [.byte b]) (accB ++ [b]) hrest_ne hmap'
  | .reference len dist :: rest, accS, accB, hne, hmap => by
      have hlen_pos : len ≥ 1 := hne len dist List.mem_cons_self
      have hlen_eq : accS.length = accB.length :=
        ((mapM_eq_some_iff_forall _ accS accB).mp hmap).1
      have hget : ∀ (i : Nat) (h1 : i < accS.length) (h2 : i < accB.length),
          accS[i].apply (shortHistFn n W) = some accB[i] :=
        ((mapM_eq_some_iff_forall _ accS accB).mp hmap).2
      simp only [liftSyms, List.map_cons, ofLZ77, Sym.map, resolve, resolveLZ77]
      by_cases hd0 : dist = 0
      · subst hd0; simp
      · by_cases hdB : dist ≤ accB.length
        · have hdS : dist ≤ accS.length := by omega
          have hnotB : ¬ (dist == 0 || dist > accB.length) = true := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or]
            exact ⟨hd0, by omega⟩
          have hnotN : ¬ (dist == 0 || dist > (List.replicate (n - k) (.bot : WindowSym n) ++ accS).length) = true := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or,
              List.length_append, List.length_replicate]
            exact ⟨hd0, by omega⟩
          rw [ite_eq_right hnotN, ite_eq_right hnotB]
          let copiedS := List.ofFn fun (i : Fin len) => accS[accS.length - dist + i.val % dist]!
          let copiedB := List.ofFn fun (i : Fin len) => accB[accB.length - dist + i.val % dist]!
          have hcopied_eq :
              (List.ofFn fun (i : Fin len) =>
                (List.replicate (n - k) (.bot : WindowSym n) ++ accS)[
                  (List.replicate (n - k) (.bot : WindowSym n) ++ accS).length - dist +
                    i.val % dist]!) = copiedS :=
            copied_suffix_window (List.replicate (n - k) .bot) accS len dist hdS
          rw [hcopied_eq]
          change (resolve (liftSyms n rest)
              (List.replicate (n - k) (.bot : WindowSym n) ++ accS ++ copiedS)).bind _ =
            resolveLZ77 rest (accB ++ copiedB)
          rw [List.append_assoc]
          apply short_history_aux hk W hW rest (accS ++ copiedS) (accB ++ copiedB)
          · intro l d hm; exact hne l d (List.mem_cons_of_mem _ hm)
          · rw [List.mapM_append, hmap]
            have hcmap : copiedS.mapM (WindowSym.apply (shortHistFn n W)) = some copiedB := by
              rw [mapM_eq_some_iff_forall]
              refine ⟨by simp [copiedS, copiedB], fun i h1 h2 => ?_⟩
              simp only [copiedS, copiedB, List.getElem_ofFn]
              have hltS : accS.length - dist + i % dist < accS.length := by
                have := Nat.mod_lt i (Nat.pos_of_ne_zero hd0); omega
              have hltB : accB.length - dist + i % dist < accB.length := by omega
              rw [getElem!_pos accS _ hltS, getElem!_pos accB _ hltB]
              have heq_idx : accS.length - dist + i % dist = accB.length - dist + i % dist := by omega
              simpa [heq_idx] using hget (accS.length - dist + i % dist) hltS (by omega)
            rw [hcmap]
            rfl
        · have hposB : (dist == 0 || dist > accB.length) = true := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq]
            right; omega
          rw [ite_eq_left hposB]
          let pad := List.replicate (n - k) (.bot : WindowSym n)
          by_cases hdN : dist ≤ (pad ++ accS).length
          · have hnotN : ¬ (dist == 0 || dist > (pad ++ accS).length) = true := by
              simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or]
              exact ⟨hd0, by omega⟩
            change (if dist == 0 || dist > (pad ++ accS).length then none
              else resolve (liftSyms n rest)
                (pad ++ accS ++ List.ofFn fun (i : Fin len) =>
                  (pad ++ accS)[(pad ++ accS).length - dist + i.val % dist]!)).bind _ = none
            rw [ite_eq_right hnotN]
            let copiedN := List.ofFn fun (i : Fin len) =>
              (pad ++ accS)[(pad ++ accS).length - dist + i.val % dist]!
            have hbot_in : (.bot : WindowSym n) ∈ copiedN := by
              have hpad_len : (pad ++ accS).length = pad.length + accS.length :=
                List.length_append
              have hlt_pad : (pad ++ accS).length - dist < pad.length := by omega
              have hmem : copiedN[0]'(by simp [copiedN]; omega) ∈ copiedN :=
                List.getElem_mem _
              have heq : copiedN[0]'(by simp [copiedN]; omega) = .bot := by
                simp only [copiedN, List.getElem_ofFn, Nat.zero_mod, Nat.add_zero]
                rw [getElem!_pos (pad ++ accS) _ (by omega)]
                rw [List.getElem_append_left hlt_pad]
                simp [pad]
              rwa [heq] at hmem
            cases hres : resolve (liftSyms n rest) (pad ++ accS ++ copiedN) with
            | none => rfl
            | some out =>
                obtain ⟨t, ht⟩ := resolve_extends_generic _ _ _ hres
                have hbot_drop : (.bot : WindowSym n) ∈ out.drop (n - k) := by
                  rw [← ht, List.append_assoc, List.append_assoc,
                    List.drop_left' (List.length_replicate ..)]
                  exact List.mem_append_right _ (List.mem_append_left _ hbot_in)
                exact mapM_bot_none (shortHistFn n W) (out.drop (n - k)) hbot_drop
          · have hposN : (dist == 0 || dist > (pad ++ accS).length) = true := by
              simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq]
              right; omega
            change (if dist == 0 || dist > (pad ++ accS).length then none else _).bind _ = none
            rw [ite_eq_left hposN]
            rfl

/-- **Short-History / Malformed-Distance Exactness Theorem** (starting from `shortInitWindow`).
    Speculative decode over `bot`-padded short history `shortInitWindow n k` followed by
    dropping the `n - k` padding and applying `shortHistFn n W` succeeds with the exact bytes
    iff sequential `resolveLZ77` succeeds from `W` (length `k ≤ n`). -/
theorem short_history_exactness {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (W : List UInt8) (hW : W.length = k) (hne : nonEmptyRefs syms) :
    (resolve (liftSyms n syms) (shortInitWindow n k hk)).bind
      (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
      = resolveLZ77 syms W := by
  unfold shortInitWindow
  apply short_history_aux hk W hW syms
  · intro l d hm; exact hne l d hm
  · rw [mapM_eq_some_iff_forall]
    refine ⟨by simp [hW], fun i h1 h2 => ?_⟩
    simp only [List.getElem_ofFn, WindowSym.apply, shortHistFn]
    have hnot : ¬ (n - k + i < n - W.length) := by omega
    rw [ite_eq_right hnot]
    have hidx : n - k + i - (n - W.length) = i := by omega
    rw [hidx, List.getElem?_eq_getElem h2]

/-- **Short-History Exactness from the standard full marker window `initWindow n`.**
    Starting from `initWindow n`, discarding the `n - k` padding slots and applying
    `shortHistFn n W` yields the exact same `Option (List UInt8)` as `resolveLZ77 syms W`. -/
theorem short_history_exactness_from_markers {n k : Nat} (hk : k ≤ n) (syms : List LZ77Symbol)
    (W : List UInt8) (hW : W.length = k) (hne : nonEmptyRefs syms) :
    (resolve (liftSyms n syms) (initWindow n)).bind
      (fun out => (out.drop (n - k)).mapM (WindowSym.apply (shortHistFn n W)))
      = resolveLZ77 syms W := by
  let mask : WindowSym n → WindowSym n
    | .bot => .bot
    | .byte b => .byte b
    | .ref w => if w.val < n - k then .bot else .ref w
  have hinit : (initWindow n).map mask = shortInitWindow n k hk := by
    apply List.ext_getElem
    · simp
    · intro i h1 h2
      simp only [initWindow, shortInitWindow, List.getElem_map, List.getElem_ofFn, mask]
      by_cases hi : i < n - k
      · rw [ite_eq_left hi, List.getElem_append_left (by simp [hi])]
        simp
      · rw [ite_eq_right hi, List.getElem_append_right (by simp; omega)]
        simp only [List.length_replicate, List.getElem_ofFn, WindowSym.ref.injEq, Fin.ext_iff]
        omega
  have hsyms : (liftSyms n syms).map (Sym.map mask) = liftSyms n syms := by
    unfold liftSyms
    rw [List.map_map, List.map_map, List.map_map]
    exact List.map_congr_left fun z _ => by cases z <;> rfl
  have hrm := resolve_map mask (liftSyms n syms) (initWindow n)
  rw [hsyms, hinit] at hrm
  rw [← short_history_exactness hk syms W hW hne, ← hrm]
  cases resolve (liftSyms n syms) (initWindow n) with
  | none => rfl
  | some out =>
      simp only [Option.map_some, Option.bind_some]
      rw [← List.map_drop, mapM_map_option]
      congr 1
      funext s
      cases s with
      | bot => rfl
      | byte b => rfl
      | ref w =>
          simp only [mask, WindowSym.apply, shortHistFn]
          by_cases hw : w.val < n - k
          · rw [ite_eq_left hw, ite_eq_left (by omega)]
          · rw [ite_eq_right hw]

/-- Counterexample showing why `nonEmptyRefs` (`len ≥ 1`, satisfied by DEFLATE `3..=258`) is
    necessary: a zero-length reference with `k < dist ≤ n` fails in sequential `resolveLZ77`
    but copies zero symbols in speculative decode, leaving no `bot` behind. -/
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
    | @step p next bt syms _ hst ih =>
        obtain ⟨k, hk⟩ := ih
        exact ⟨k + 1, by simp [boundaryAt, hk, hst]⟩
  · rintro ⟨k, hk⟩
    induction k generalizing s with
    | zero =>
        simp only [boundaryAt, Option.some.injEq] at hk
        subst hk
        exact isTrueBoundary.base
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
      have aux : ∀ (k : Nat) (x : Nat),
          boundaryAt d start i = some a →
          boundaryAt d start (i + k) = some x →
          a ≤ x := by
        intro k
        induction k with
        | zero =>
            intro x h1 h2
            simp only [Nat.add_zero] at h2
            rw [h1] at h2
            have := Option.some.inj h2
            omega
        | succ k ih =>
            intro x h1 h2
            have hstep : i + (k + 1) = (i + k) + 1 := by omega
            rw [hstep] at h2
            unfold boundaryAt at h2
            cases hp : boundaryAt d start (i + k) with
            | none => simp [hp] at h2
            | some p =>
                simp only [hp] at h2
                cases hs : d.step p with
                | none => simp [hs] at h2
                | some res =>
                    obtain ⟨next, bf, bt, syms⟩ := res
                    cases bf with
                    | true => simp [hs] at h2
                    | false =>
                        simp only [hs, Option.some.injEq] at h2
                        subst h2
                        have hle1 := ih p h1 hp
                        have hlt2 := d.progress p next false bt syms hs
                        omega
      have hk : j = i + (j - i) := by omega
      rw [hk] at hj
      exact aux (j - i) b hi hj

/-- No true boundary lies strictly inside a block `[p, next)`. -/
theorem trueBoundary_step_gap (d : BlockDecoder) (start : Nat)
    {p next : Nat} {bt : BlockType} {syms : List LZ77Symbol}
    (hp : isTrueBoundary d start p)
    (hstep : d.step p = some (next, false, bt, syms))
    {q : Nat} (hq : isTrueBoundary d start q) :
    q ≤ p ∨ next ≤ q := by
  obtain ⟨k, hk⟩ := (isTrueBoundary_iff_boundaryAt d start p).mp hp
  obtain ⟨m, hm⟩ := (isTrueBoundary_iff_boundaryAt d start q).mp hq
  have hk1 : boundaryAt d start (k + 1) = some next := by
    simp [boundaryAt, hk, hstep]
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

/-- `decodeUntilStop` never moves backward. -/
theorem decodeUntilStop_mono (d : BlockDecoder) :
    ∀ (p stop endPos : Nat) (fin : Bool) (syms : List LZ77Symbol),
      decodeUntilStop d p stop = some (endPos, fin, syms) → p ≤ endPos
  | p, stop, endPos, fin, syms, hd => by
      rw [decodeUntilStop] at hd
      by_cases hge : p ≥ stop
      · rw [dite_eq_left hge] at hd
        simp only [Option.some.injEq, Prod.mk.injEq] at hd
        omega
      · rw [dite_eq_right hge] at hd
        split at hd
        · contradiction
        · rename_i next bt bsyms hstep
          simp only [Option.some.injEq, Prod.mk.injEq] at hd
          have := d.progress p next true bt bsyms hstep
          omega
        · rename_i next bt bsyms hstep
          cases hrec : decodeUntilStop d next stop with
          | none => simp [hrec] at hd
          | some r =>
              obtain ⟨e, f, rest⟩ := r
              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hd
              have h1 := d.progress p next false bt bsyms hstep
              have h2 := decodeUntilStop_mono d next stop e f rest hrec
              omega
termination_by p stop _ _ _ => stop - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

/-- Every successful non-final `decodeUntilStop` stops at a true boundary `≥ stop`. -/
theorem decodeUntilStop_boundary_spec (d : BlockDecoder) (start : Nat) :
    ∀ (p stop endPos : Nat) (syms : List LZ77Symbol),
      isTrueBoundary d start p →
      decodeUntilStop d p stop = some (endPos, false, syms) →
      isTrueBoundary d start endPos ∧ stop ≤ endPos
  | p, stop, endPos, syms, hp, hdec => by
      rw [decodeUntilStop] at hdec
      by_cases hge : p ≥ stop
      · rw [dite_eq_left hge] at hdec
        simp only [Option.some.injEq, Prod.mk.injEq] at hdec
        obtain ⟨rfl, _, _⟩ := hdec
        exact ⟨hp, hge⟩
      · rw [dite_eq_right hge] at hdec
        split at hdec
        · contradiction
        · simp at hdec
        · rename_i next bt bsyms hstep
          cases hrec : decodeUntilStop d next stop with
          | none => simp [hrec] at hdec
          | some r =>
              obtain ⟨e, f, rest⟩ := r
              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hdec
              obtain ⟨rfl, rfl, _⟩ := hdec
              exact decodeUntilStop_boundary_spec d start next stop e rest
                (isTrueBoundary.step hp hstep) hrec
termination_by p stop _ _ => stop - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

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

private theorem false_positive_rejected_aux (d : BlockDecoder) (start : Nat) :
    ∀ (p s endPos : Nat) (syms : List LZ77Symbol),
      isTrueBoundary d start p →
      decodeUntilStop d p s = some (endPos, false, syms) →
      p < s →
      endPos ≠ s →
      ¬ isTrueBoundary d start s
  | p, s, endPos, syms, hp, hdec, hplt, hne, hs => by
      rw [decodeUntilStop] at hdec
      rw [dite_eq_right (by omega : ¬ p ≥ s)] at hdec
      split at hdec
      · contradiction
      · simp at hdec
      · rename_i next bt bsyms hstep
        cases hrec : decodeUntilStop d next s with
        | none => simp [hrec] at hdec
        | some r =>
            obtain ⟨e, f, rest⟩ := r
            simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hdec
            obtain ⟨rfl, rfl, _⟩ := hdec
            rcases trueBoundary_step_gap d start hp hstep hs with hle | hge
            · omega
            · by_cases hns : next = s
              · subst hns
                rw [decodeUntilStop, dite_eq_left (Nat.le_refl next)] at hrec
                simp only [Option.some.injEq, Prod.mk.injEq] at hrec
                exact hne hrec.1.symm
              · exact false_positive_rejected_aux d start next s e rest
                  (isTrueBoundary.step hp hstep) hrec (by omega) hne hs
termination_by p s _ _ => s - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

/-- **Chaining Lemma (false-positive rejection):** if `p < s` is a true boundary and
    `decodeUntilStop d p s` returns `some (endPos, false, syms)` with `endPos ≠ s`,
    then `s` is NOT a true block boundary. -/
theorem false_positive_rejected (d : BlockDecoder) (start p s endPos : Nat)
    (syms : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (hplt : p < s)
    (hdec : decodeUntilStop d p s = some (endPos, false, syms))
    (hne : endPos ≠ s) :
    ¬ isTrueBoundary d start s :=
  false_positive_rejected_aux d start p s endPos syms hp hdec hplt hne

/-- **Fallback Merge Lemma (obligation (b)):** if chunk `k` starts at `p`, stops at `endPos`
    for candidate `s` (even when `endPos ≠ s` because `s` was a false positive), and merging
    extends decoding from `endPos` to any later stop `s₂ ≥ endPos`, the concatenated result
    equals decoding directly from `p` to `s₂` — across arbitrary stored/fixed/dynamic blocks. -/
theorem fallback_merge_exact (d : BlockDecoder) :
    ∀ (p s endPos s₂ end₂ : Nat) (fin₂ : Bool) (syms₁ syms₂ : List LZ77Symbol),
      decodeUntilStop d p s = some (endPos, false, syms₁) →
      endPos ≤ s₂ →
      decodeUntilStop d endPos s₂ = some (end₂, fin₂, syms₂) →
      decodeUntilStop d p s₂ = some (end₂, fin₂, syms₁ ++ syms₂)
  | p, s, endPos, s₂, end₂, fin₂, syms₁, syms₂, h1, hle, h2 => by
      rw [decodeUntilStop] at h1
      by_cases hge : p ≥ s
      · rw [dite_eq_left hge] at h1
        simp only [Option.some.injEq, Prod.mk.injEq] at h1
        obtain ⟨rfl, _, rfl⟩ := h1
        simpa using h2
      · rw [dite_eq_right hge] at h1
        split at h1
        · contradiction
        · simp at h1
        · rename_i next bt bsyms hstep
          cases hrec : decodeUntilStop d next s with
          | none => simp [hrec] at h1
          | some r =>
              obtain ⟨e, f, rest⟩ := r
              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h1
              obtain ⟨rfl, rfl, rfl⟩ := h1
              have hp_lt_next := d.progress p next false bt bsyms hstep
              have hnext_le_e := decodeUntilStop_mono d next s e false rest hrec
              rw [decodeUntilStop, dite_eq_right (by omega : ¬ p ≥ s₂)]
              split
              · rename_i h'
                rw [hstep] at h'; contradiction
              · rename_i _ _ _ h'
                rw [hstep] at h'; simp at h'
              · rename_i nx' bt' sy' h'
                rw [hstep] at h'
                simp only [Option.some.injEq, Prod.mk.injEq] at h'
                obtain ⟨rfl, _, rfl, rfl⟩ := h'
                rw [fallback_merge_exact d next s e s₂ end₂ fin₂ rest syms₂ hrec hle h2]
                simp [List.append_assoc]
termination_by p s _ _ _ _ _ _ => s - p
decreasing_by
  have := d.progress _ _ _ _ _ ‹d.step _ = _›
  omega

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

/-- **Pipeline soundness by induction over candidate starts.**
    Given a starting true boundary `p` and a list of heuristic candidates `cs`,
    accept a candidate only when `endPos = s`; otherwise merge it into the current chunk.
    Returns the final true boundary and the exact concatenated symbol stream. -/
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

/-- Every chunk boundary accepted by `runChunked` is a true boundary, and the final symbol
    stream equals direct sequential decoding to `endFinal` (regardless of false positives in
    `cs`). -/
theorem pipeline_soundness_by_induction (d : BlockDecoder) (start : Nat) :
    ∀ (cs : List Nat) (p endFinal : Nat) (syms : List LZ77Symbol),
      isTrueBoundary d start p →
      runChunked d p cs = some (endFinal, false, syms) →
      isTrueBoundary d start endFinal ∧
        decodeUntilStop d p endFinal = some (endFinal, false, syms)
  | [], p, endFinal, syms, hp, hrun => by
      simp only [runChunked, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨rfl, _, rfl⟩ := hrun
      refine ⟨hp, ?_⟩
      rw [decodeUntilStop, dite_eq_left (Nat.le_refl p)]
  | s :: rest, p, endFinal, syms, hp, hrun => by
      unfold runChunked at hrun
      cases hdec : decodeUntilStop d p s with
      | none => simp [hdec] at hrun
      | some r =>
          obtain ⟨endPos, bf, syms₁⟩ := r
          cases bf with
          | true => simp [hdec] at hrun
          | false =>
              simp only [hdec] at hrun
              cases htail : runChunked d endPos rest with
              | none => simp [htail] at hrun
              | some r2 =>
                  obtain ⟨eF, fin, symsRest⟩ := r2
                  simp only [htail, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨rfl, rfl, rfl⟩ := hrun
                  obtain ⟨hendP, _⟩ :=
                    decodeUntilStop_boundary_spec d start p s endPos syms₁ hp hdec
                  obtain ⟨hendF, hdecRest⟩ :=
                    pipeline_soundness_by_induction d start rest endPos eF symsRest hendP htail
                  have hle := decodeUntilStop_mono d endPos eF eF false symsRest hdecRest
                  exact ⟨hendF,
                    fallback_merge_exact d p s endPos eF eF false syms₁ symsRest hdec hle hdecRest⟩

end Upigz.Composition

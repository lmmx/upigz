import Upigz.Composition

/- Uses comp_assoc, id_comp, comp_id, applyFn_comp and resolve_compose_extractWindow
   of the pinned development. Chronological A then B is B.comp A. -/
namespace Demand
open Upigz.Composition
variable {n : Nat}
abbrev Mask (n : Nat) := Fin n → Prop

def need (A : WindowMap n) (D : Mask n) : Mask n :=
  fun i => ∃ j, D j ∧ A.slot j = .ref i

theorem selected (A : WindowMap n) (D : Mask n) (H G : Fin n → Option UInt8) :
    (∀ j, D j → A.applyFn H j = A.applyFn G j) ↔
    (∀ i, need A D i → H i = G i) := by
  constructor
  · rintro h i ⟨j, hj, he⟩
    simpa [WindowMap.applyFn, he, WindowSym.apply] using h j hj
  · intro h j hj
    unfold WindowMap.applyFn
    cases e : A.slot j with
    | ref i => exact h i ⟨j, hj, e⟩
    | _ => rfl

theorem backwards (A B : WindowMap n) (D : Mask n) :
    need (B.comp A) D = need A (need B D) := by
  funext i
  apply propext
  constructor
  · rintro ⟨j, hj, he⟩
    change (B.slot j).subst A = .ref i at he
    cases e : B.slot j <;> simp [e, WindowSym.subst] at he
    exact ⟨_, ⟨j, hj, e⟩, he⟩
  · rintro ⟨k, ⟨j, hj, e⟩, he⟩
    exact ⟨j, hj, by simp [WindowMap.comp, e, WindowSym.subst, he]⟩

-- U records all body observations, independent of the outgoing window.
structure Summary (n : Nat) where
  win : WindowMap n
  used : Mask n

def join (A B : Summary n) : Summary n :=
  ⟨B.win.comp A.win, fun i => A.used i ∨ need A.win B.used i⟩

def pull (A : Summary n) (D : Mask n) : Mask n :=
  fun i => A.used i ∨ need A.win D i

theorem pull_join (A B : Summary n) (D : Mask n) :
    pull (join A B) D = pull A (pull B D) := by
  funext i
  simp only [pull, join, backwards]
  simp only [need, pull, or_and_right, exists_or, or_assoc]

def uses (Y : List (WindowSym n)) : Mask n := fun i => .ref i ∈ Y

theorem used_join (A : WindowMap n) (X Y : List (WindowSym n)) :
    uses (X ++ Y.map (WindowSym.subst A)) = (join ⟨A, uses X⟩ ⟨WindowMap.id n, uses Y⟩).used := by
  funext i
  simp only [uses, List.mem_append, List.mem_map, join, need]
  apply propext
  apply or_congr Iff.rfl
  constructor
  · rintro ⟨s, h, e⟩
    cases s <;> simp [WindowSym.subst] at e
    exact ⟨_, h, e⟩
  · rintro ⟨j, h, e⟩
    exact ⟨.ref j, h, e⟩

theorem join_assoc (A B C : Summary n) : join (join A B) C = join A (join B C) := by
  simp only [join, WindowMap.comp_assoc]
  exact congrArg (Summary.mk _) (pull_join A B C.used)

noncomputable section
open Classical

def slots (D : Mask n) := (List.finRange n).filter (fun i => decide (D i))
def size (D : Mask n) := (slots D).length
def rank (A : WindowMap n) := size (activeDom A)

@[simp] theorem mem (D : Mask n) (j : Fin n) : j ∈ slots D ↔ D j := by
  simp [slots, List.mem_finRange]

theorem bound (D : Mask n) (l : List (Fin n)) (h : ∀ i, D i → i ∈ l) :
    size D ≤ l.length := by
  apply List.Nodup.length_le_of_subset (List.Pairwise.filter _ (List.nodup_finRange n))
  exact fun {i} hi => h i ((mem D i).mp hi)

theorem no_growth (A : WindowMap n) (D : Mask n) : size (need A D) ≤ size D := by
  let f : Fin n → Option (Fin n) := fun j =>
    match A.slot j with
    | .ref i => some i
    | _ => none
  apply Nat.le_trans (m := ((slots D).filterMap f).length)
  · apply bound
    rintro i ⟨j, hj, e⟩
    exact List.mem_filterMap.mpr ⟨j, (mem D j).mpr hj, by simp [f, e]⟩
  · exact List.length_filterMap_le _ _

theorem allSlots (A : WindowMap n) : need A (fun _ => True) = activeDom A := by
  funext i
  simp [need, activeDom]

theorem decay (A B : WindowMap n) :
    rank (B.comp A) ≤ min (rank A) (rank B) := by
  have h := backwards A B (fun _ => True)
  rw [allSlots, allSlots] at h
  unfold rank
  rw [h]
  apply Nat.le_min.mpr
  constructor
  · apply bound
    rintro i ⟨j, _, he⟩
    exact (mem _ _).mpr ⟨j, he⟩
  · exact no_growth A _
end

#print axioms used_join
#print axioms join_assoc
#print axioms selected
#print axioms backwards
#print axioms pull_join
#print axioms decay
#print axioms resolve_compose_extractWindow
end Demand

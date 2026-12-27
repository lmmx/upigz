import Upigz.Composition
import Upigz.StreamIntegrity
import Upigz.Wave5Composition

/-!
# Bounded-Queue Out-of-Order Parallel Schedule Model (`ParallelSchedule.lean`)

Formalizes the abstract scheduling and ordered-publication invariants of `upigz`'s two-pass
parallel pipeline (`highthread/pipeline.rs`, where the end-to-end credit window is `cap = t + 2`)
and the two-thread `SplitDirect` handoff (`lowthread/split_direct_2t.rs`).

Contents:
1. **Bounded-queue out-of-order pipeline model (`PipeConfig`, `PipeState`, `PipeStep`):**
   Pass-1 jobs execute and complete in arbitrary out-of-order fashion; Pass-1 commits advance
   in order at `nextCommit`; Pass-2 replay jobs execute and complete in arbitrary out-of-order
   fashion; final publication advances in order at `nextWrite`, folding `crcCombine` and
   `isize` modulo `2^32`.
2. **Core invariants, bounds, deadlock-freedom, termination & exact publication:**
   `pipeInv_init`, `pipeInv_preserved`, `pipeInv_steps`, `pipeInv_queue_bound`,
   `pipe_deadlock_free`, `pipe_step_decreases_rank`, `pipe_terminates_fair`,
   `pipe_ordered_publication_sound`, and `pipe_malformed_fails_cleanly`.
3. **Load-bearing credit-reservation counterexample (`naive_pool_deadlock_counterexample`):**
   Demonstrates that when out-of-order Pass-2 buffers compete with `nextWrite` for the same
   bounded pool of capacity `cap` without credit reservation, a reachable non-terminal state
   deadlocks even for `cap = 1, numChunks = 2`.
4. **2T `SplitDirect` `Pipelined` vs `Barrier` equivalence (`split2T_pipelined_eq_barrier`):**
   Proves that left-associated pipelined publication and right-associated barrier handoff yield
   the exact same byte sequence, 3-way `crcCombine`, and `isize` for all `(p, a, b)`, and
   bridges both to `pipe_ordered_publication_sound`.

**Scope & abstraction boundary:**
This file models concurrency as a sequentially consistent, small-step interleaving transition
system under fair scheduling (some enabled transition is taken whenever the state is
non-terminal). It does **not** prove Rust weak-memory refinement (`AtomicUsize` `Relaxed`,
`Acquire`, and `Release` orderings), `Mutex`/`Condvar` wakeup correctness, spurious wakeups,
`std::thread::scope` panic/join semantics, or absence of OS-level thread starvation.
-/

namespace Upigz.ParallelSchedule

open Upigz.StreamIntegrity
open Upigz.Wave5Composition

/-! ## 1. Key-value list helpers -/

/-- Look up the first value associated with key `k` in an association list. -/
def lookupKey {α : Type} (k : Nat) : List (Nat × α) → Option α
  | [] => none
  | (k', v) :: rest => if k = k' then some v else lookupKey k rest

/-- Remove the first entry with key `k` from an association list. -/
def removeKey {α : Type} (k : Nat) : List (Nat × α) → List (Nat × α)
  | [] => []
  | (k', v) :: rest => if k = k' then rest else (k', v) :: removeKey k rest

theorem lookupKey_isSome_iff_mem_keys {α : Type} (k : Nat) (xs : List (Nat × α)) :
    (lookupKey k xs).isSome ↔ k ∈ xs.map Prod.fst := by
  induction xs with
  | nil => simp [lookupKey]
  | cons p rest ih =>
    obtain ⟨k', v⟩ := p
    simp only [lookupKey, List.map_cons, List.mem_cons]
    by_cases h : k = k'
    · simp [h]
    · simp [h, ih]

theorem lookupKey_mem {α : Type} {k : Nat} {v : α} {xs : List (Nat × α)}
    (h : lookupKey k xs = some v) : (k, v) ∈ xs := by
  induction xs with
  | nil => simp [lookupKey] at h
  | cons p rest ih =>
    obtain ⟨k', v'⟩ := p
    simp only [lookupKey] at h
    by_cases hk : k = k'
    · subst hk; simp at h; subst h; simp
    · simp [hk] at h; exact List.mem_cons_of_mem _ (ih h)

theorem mem_lookupKey_of_nodup {α : Type} {k : Nat} {v : α} {xs : List (Nat × α)}
    (hnd : (xs.map Prod.fst).Nodup) (hmem : (k, v) ∈ xs) :
    lookupKey k xs = some v := by
  induction xs with
  | nil => cases hmem
  | cons p rest ih =>
    obtain ⟨k', v'⟩ := p
    rw [List.map_cons, List.nodup_cons] at hnd
    simp only [lookupKey]
    rcases List.mem_cons.mp hmem with heq | hrest
    · cases heq; simp
    · have hne : k ≠ k' := by
        intro hk
        subst hk
        have : k ∈ rest.map Prod.fst := List.mem_map.mpr ⟨(k, v), hrest, rfl⟩
        exact hnd.1 this
      simp [hne, ih hnd.2 hrest]

theorem map_fst_removeKey {α : Type} (k : Nat) (xs : List (Nat × α)) :
    (removeKey k xs).map Prod.fst = (xs.map Prod.fst).erase k := by
  induction xs with
  | nil => simp [removeKey]
  | cons p rest ih =>
    obtain ⟨k', v⟩ := p
    simp only [removeKey, List.map_cons]
    by_cases h : k = k'
    · subst h; simp [List.erase_cons_head]
    · have hne : (k' == k) = false := beq_false_of_ne (Ne.symm h)
      simp [h, List.erase_cons_tail, hne, ih]

theorem nodup_keys_removeKey {α : Type} (k : Nat) {xs : List (Nat × α)}
    (hnd : (xs.map Prod.fst).Nodup) :
    ((removeKey k xs).map Prod.fst).Nodup := by
  rw [map_fst_removeKey]
  exact hnd.erase k

theorem lookupKey_removeKey_self {α : Type} (k : Nat) {xs : List (Nat × α)}
    (hnd : (xs.map Prod.fst).Nodup) :
    lookupKey k (removeKey k xs) = none := by
  cases h : lookupKey k (removeKey k xs) with
  | none => rfl
  | some v =>
    exfalso
    have hmem : k ∈ (removeKey k xs).map Prod.fst :=
      (lookupKey_isSome_iff_mem_keys k (removeKey k xs)).mp (by simp [h])
    rw [map_fst_removeKey] at hmem
    exact (List.Nodup.not_mem_erase hnd) hmem

theorem lookupKey_removeKey_ne {α : Type} {k k' : Nat} (hne : k ≠ k') (xs : List (Nat × α)) :
    lookupKey k (removeKey k' xs) = lookupKey k xs := by
  induction xs with
  | nil => simp [removeKey, lookupKey]
  | cons p rest ih =>
    obtain ⟨x, v⟩ := p
    simp only [removeKey, lookupKey]
    by_cases hx : k' = x
    · subst hx; simp [hne]
    · simp [hx, lookupKey, ih]

theorem length_removeKey_of_isSome {α : Type} (k : Nat) (xs : List (Nat × α))
    (hs : (lookupKey k xs).isSome) :
    (removeKey k xs).length + 1 = xs.length := by
  have hmem : k ∈ xs.map Prod.fst := (lookupKey_isSome_iff_mem_keys k xs).mp hs
  have h1 : (removeKey k xs).length = ((removeKey k xs).map Prod.fst).length := by simp
  rw [h1, map_fst_removeKey, List.length_erase_of_mem hmem]
  have hpos : 0 < (xs.map Prod.fst).length := List.length_pos_of_mem hmem
  simp only [List.length_map] at hpos ⊢
  omega

private theorem nodup_length_le_of_subset {α : Type} [DecidableEq α] :
    ∀ {l₁ l₂ : List α}, l₁.Nodup → (∀ x ∈ l₁, x ∈ l₂) → l₁.length ≤ l₂.length
  | [], _, _, _ => Nat.zero_le _
  | a :: xs, l₂, hnd, hsub => by
    rw [List.nodup_cons] at hnd
    have ha : a ∈ l₂ := hsub a (by simp)
    have hsub' : ∀ x ∈ xs, x ∈ l₂.erase a := fun x hx =>
      (List.mem_erase_of_ne (fun (heq : x = a) => hnd.1 (heq ▸ hx))).mpr (hsub x (by simp [hx]))
    have hle := nodup_length_le_of_subset hnd.2 hsub'
    have hlen_er : (l₂.erase a).length = l₂.length - 1 := List.length_erase_of_mem ha
    have hpos : 0 < l₂.length := List.length_pos_of_mem ha
    simp only [List.length_cons]
    omega

private theorem nodup_append_of_disjoint {α : Type} {l₁ l₂ : List α}
    (h1 : l₁.Nodup) (h2 : l₂.Nodup) (hd : ∀ x, ¬ (x ∈ l₁ ∧ x ∈ l₂)) :
    (l₁ ++ l₂).Nodup := by
  rw [List.nodup_append]
  exact ⟨h1, h2, fun a ha b hb heq => hd a ⟨ha, heq ▸ hb⟩⟩

private theorem list_map_some_eq_imp {α : Type} {l₁ l₂ : List α}
    (h : l₁.map some = l₂.map some) : l₁ = l₂ := by
  induction l₁ generalizing l₂ with
  | nil => cases l₂ with | nil => rfl | cons _ _ => simp at h
  | cons a as ih =>
    cases l₂ with
    | nil => simp at h
    | cons b bs =>
      simp only [List.map_cons, List.cons.injEq, Option.some.injEq] at h
      exact congrArg₂ List.cons h.1 (ih h.2)

/-! ## 2. Bounded-queue out-of-order pipeline model -/

/-- Configuration for the bounded-queue two-pass pipeline.
    Each element of `chunks` represents either a valid decoded payload (`some bs`)
    or a malformed chunk error (`none`). -/
structure PipeConfig where
  cap : Nat
  hcap : 1 ≤ cap
  chunks : List (Option (List UInt8))
  deriving Repr

/-- Pipeline machine state modeling arbitrary out-of-order Pass-1 and Pass-2 completion
    with in-order Pass-1 commit (`nextCommit`) and in-order publication (`nextWrite`). -/
structure PipeState where
  dispatched : Nat
  p1InFlight : List Nat
  p1Done : List (Nat × Option (List UInt8))
  nextCommit : Nat
  replayQueue : List (Nat × List UInt8)
  writeMap : List (Nat × List UInt8)
  nextWrite : Nat
  published : List (List UInt8)
  foldedCrc : BitVec 32
  foldedIsize : Nat
  failed : Bool
  deriving Repr

/-- Initial empty pipeline state. -/
def initState : PipeState :=
  { dispatched := 0
    p1InFlight := []
    p1Done := []
    nextCommit := 0
    replayQueue := []
    writeMap := []
    nextWrite := 0
    published := []
    foldedCrc := crc32 []
    foldedIsize := 0
    failed := false }

/-- Total number of chunks currently resident in in-flight queues and staging maps. -/
def PipeState.inFlightCount (st : PipeState) : Nat :=
  st.p1InFlight.length + st.p1Done.length + st.replayQueue.length + st.writeMap.length

/-- Small-step nondeterministic transition relation for the bounded-queue pipeline.
    All transitions are guarded by `st.failed = false`. -/
inductive PipeStep (cfg : PipeConfig) : PipeState → PipeState → Prop where
  | dispatchP1 (st : PipeState)
      (hnot : st.failed = false)
      (hrem : st.dispatched < cfg.chunks.length)
      (hcred : st.dispatched - st.nextWrite < cfg.cap) :
      PipeStep cfg st
        { st with
          dispatched := st.dispatched + 1
          p1InFlight := st.dispatched :: st.p1InFlight }
  | completeP1 (st : PipeState) (idx : Nat)
      (hnot : st.failed = false)
      (hmem : idx ∈ st.p1InFlight) :
      PipeStep cfg st
        { st with
          p1InFlight := st.p1InFlight.erase idx
          p1Done := (idx, cfg.chunks[idx]!) :: st.p1Done }
  | commitFrontOk (st : PipeState) (bs : List UInt8)
      (hnot : st.failed = false)
      (hlu : lookupKey st.nextCommit st.p1Done = some (some bs)) :
      PipeStep cfg st
        { st with
          p1Done := removeKey st.nextCommit st.p1Done
          replayQueue := (st.nextCommit, bs) :: st.replayQueue
          nextCommit := st.nextCommit + 1 }
  | commitFrontErr (st : PipeState)
      (hnot : st.failed = false)
      (hlu : lookupKey st.nextCommit st.p1Done = some none) :
      PipeStep cfg st
        { st with
          p1Done := removeKey st.nextCommit st.p1Done
          failed := true }
  | completeReplay (st : PipeState) (seq : Nat) (bs : List UInt8)
      (hnot : st.failed = false)
      (hmem : (seq, bs) ∈ st.replayQueue) :
      PipeStep cfg st
        { st with
          replayQueue := removeKey seq st.replayQueue
          writeMap := (seq, bs) :: st.writeMap }
  | publishOrdered (st : PipeState) (bs : List UInt8)
      (hnot : st.failed = false)
      (hlu : lookupKey st.nextWrite st.writeMap = some bs) :
      PipeStep cfg st
        { st with
          writeMap := removeKey st.nextWrite st.writeMap
          published := st.published ++ [bs]
          foldedCrc := crcCombine st.foldedCrc (crc32 bs) bs.length
          foldedIsize := (st.foldedIsize + isize bs) % isizeMod
          nextWrite := st.nextWrite + 1 }

/-- Reflexive-transitive closure of `PipeStep`. -/
inductive PipeSteps (cfg : PipeConfig) : PipeState → PipeState → Prop where
  | refl (st : PipeState) : PipeSteps cfg st st
  | step {a b c : PipeState} : PipeStep cfg a b → PipeSteps cfg b c → PipeSteps cfg a c

/-- Step-counted execution trace for quantitative termination bounds. -/
inductive PipeStepsN (cfg : PipeConfig) : Nat → PipeState → PipeState → Prop where
  | zero (st : PipeState) : PipeStepsN cfg 0 st st
  | succ {n : Nat} {a b c : PipeState} :
      PipeStep cfg a b → PipeStepsN cfg n b c → PipeStepsN cfg (n + 1) a c

/-- Forget the step count from a `PipeStepsN` trace. -/
theorem PipeStepsN.toPipeSteps {cfg : PipeConfig} {n : Nat} {a b : PipeState}
    (h : PipeStepsN cfg n a b) : PipeSteps cfg a b := by
  induction h with
  | zero st => exact .refl st
  | succ hs _ ih => exact .step hs ih

/-- A pipeline state is terminal when it either failed cleanly or published every chunk. -/
def isTerminal (cfg : PipeConfig) (st : PipeState) : Prop :=
  st.failed = true ∨ st.nextWrite = cfg.chunks.length

/-! ## 3. Core invariant, queue bounds, progress, termination & soundness -/

/-- Structural and data-soundness invariant maintained across every reachable pipeline state.
    Notice `p1_subset` holds unconditionally (including after `commitFrontErr` removes the
    failing front entry and sets `failed = true`), while `p1_partition` gives exact coverage
    of `[nextCommit, dispatched)` in every non-failed state. -/
structure PipeInv (cfg : PipeConfig) (st : PipeState) : Prop where
  cursors_le :
    st.nextWrite ≤ st.nextCommit ∧
    st.nextCommit ≤ st.dispatched ∧
    st.dispatched ≤ cfg.chunks.length
  credit_bound : st.dispatched - st.nextWrite ≤ cfg.cap
  nodup_p1InFlight : st.p1InFlight.Nodup
  nodup_p1Done : (st.p1Done.map Prod.fst).Nodup
  nodup_replayQueue : (st.replayQueue.map Prod.fst).Nodup
  nodup_writeMap : (st.writeMap.map Prod.fst).Nodup
  p1_disjoint : ∀ k, ¬ (k ∈ st.p1InFlight ∧ (lookupKey k st.p1Done).isSome)
  p1_subset : ∀ k,
    k ∈ st.p1InFlight ∨ (lookupKey k st.p1Done).isSome →
      st.nextCommit ≤ k ∧ k < st.dispatched
  p1_partition : st.failed = false → ∀ k,
    k ∈ st.p1InFlight ∨ (lookupKey k st.p1Done).isSome ↔
      st.nextCommit ≤ k ∧ k < st.dispatched
  p2_disjoint : ∀ k, ¬ ((lookupKey k st.replayQueue).isSome ∧ (lookupKey k st.writeMap).isSome)
  p2_partition : ∀ k,
    (lookupKey k st.replayQueue).isSome ∨ (lookupKey k st.writeMap).isSome ↔
      st.nextWrite ≤ k ∧ k < st.nextCommit
  p1Done_sound : ∀ k r, lookupKey k st.p1Done = some r → cfg.chunks[k]? = some r
  replayQueue_sound : ∀ k bs, lookupKey k st.replayQueue = some bs → cfg.chunks[k]? = some (some bs)
  writeMap_sound : ∀ k bs, lookupKey k st.writeMap = some bs → cfg.chunks[k]? = some (some bs)
  published_len : st.published.length = st.nextWrite
  published_sound : st.published.map some = cfg.chunks.take st.nextWrite
  crc_sound : st.foldedCrc = crc32 st.published.flatten
  isize_sound : st.foldedIsize = isize st.published.flatten
  failed_witness : st.failed = true → ∃ i : Nat, cfg.chunks[i]? = some none

/-- The initial state satisfies `PipeInv`. -/
theorem pipeInv_init (cfg : PipeConfig) : PipeInv cfg initState where
  cursors_le := by simp [initState]
  credit_bound := by simp [initState]
  nodup_p1InFlight := by simp [initState]
  nodup_p1Done := by simp [initState]
  nodup_replayQueue := by simp [initState]
  nodup_writeMap := by simp [initState]
  p1_disjoint := by intro k; simp [initState, lookupKey]
  p1_subset := by intro k h; simp [initState, lookupKey] at h
  p1_partition := by intro _ k; simp [initState, lookupKey]
  p2_disjoint := by intro k; simp [initState, lookupKey]
  p2_partition := by intro k; simp [initState, lookupKey]
  p1Done_sound := by intro k r h; simp [initState, lookupKey] at h
  replayQueue_sound := by intro k bs h; simp [initState, lookupKey] at h
  writeMap_sound := by intro k bs h; simp [initState, lookupKey] at h
  published_len := by simp [initState]
  published_sound := by simp [initState]
  crc_sound := by simp [initState]
  isize_sound := by simp [initState, isize]
  failed_witness := by intro h; simp [initState] at h

/-- Every single pipeline transition preserves `PipeInv`. -/
theorem pipeInv_preserved {cfg : PipeConfig} {st st' : PipeState}
    (hinv : PipeInv cfg st) (hstep : PipeStep cfg st st') :
    PipeInv cfg st' := by
  obtain ⟨⟨hWC, hCD, hDL⟩, hcred, hnd1, hnd2, hnd3, hnd4,
          hp1d, hp1s, hp1p, hp2d, hp2p, hsd2, hsd3, hsd4,
          hplen, hpsnd, hcrc, hisz, hfw⟩ := hinv
  cases hstep with
  | dispatchP1 hnot hrem hcred_lt =>
    have hp1p' := hp1p hnot
    have hfresh_p1 :
        st.dispatched ∉ st.p1InFlight ∧ ¬ (lookupKey st.dispatched st.p1Done).isSome := by
      constructor
      · intro hm; have := (hp1p' st.dispatched).mp (Or.inl hm); omega
      · intro hm; have := (hp1p' st.dispatched).mp (Or.inr hm); omega
    have hpart : ∀ k,
        k ∈ (st.dispatched :: st.p1InFlight) ∨ (lookupKey k st.p1Done).isSome ↔
          st.nextCommit ≤ k ∧ k < st.dispatched + 1 := fun k => by
      constructor
      · intro h
        rcases h with hm | hd
        · rcases List.mem_cons.mp hm with rfl | hrest
          · exact ⟨hCD, Nat.lt_succ_self _⟩
          · have := (hp1p' k).mp (Or.inl hrest); omega
        · have := (hp1p' k).mp (Or.inr hd); omega
      · intro ⟨hk1, hk2⟩
        by_cases heq : k = st.dispatched
        · subst heq; exact Or.inl (by simp)
        · rcases (hp1p' k).mpr ⟨hk1, by omega⟩ with hm | hd
          · exact Or.inl (List.mem_cons_of_mem _ hm)
          · exact Or.inr hd
    exact
      { cursors_le := by dsimp only; exact ⟨hWC, by omega, by omega⟩
        credit_bound := by dsimp only; omega
        nodup_p1InFlight := List.nodup_cons.mpr ⟨hfresh_p1.1, hnd1⟩
        nodup_p1Done := hnd2
        nodup_replayQueue := hnd3
        nodup_writeMap := hnd4
        p1_disjoint := fun k ⟨hm, hd⟩ => by
          rcases List.mem_cons.mp hm with rfl | hrest
          · exact hfresh_p1.2 hd
          · exact hp1d k ⟨hrest, hd⟩
        p1_subset := fun k h => (hpart k).mp h
        p1_partition := fun _ => hpart
        p2_disjoint := hp2d
        p2_partition := hp2p
        p1Done_sound := hsd2
        replayQueue_sound := hsd3
        writeMap_sound := hsd4
        published_len := hplen
        published_sound := hpsnd
        crc_sound := hcrc
        isize_sound := hisz
        failed_witness := hfw }
  | completeP1 idx hnot hmem =>
    have hp1p' := hp1p hnot
    have hidx_range : st.nextCommit ≤ idx ∧ idx < st.dispatched :=
      (hp1p' idx).mp (Or.inl hmem)
    have hidx_lt_len : idx < cfg.chunks.length := by omega
    have hnot_done : ¬ (lookupKey idx st.p1Done).isSome :=
      fun hd => hp1d idx ⟨hmem, hd⟩
    have hidx_not_keys : idx ∉ st.p1Done.map Prod.fst :=
      fun hm => hnot_done ((lookupKey_isSome_iff_mem_keys idx st.p1Done).mpr hm)
    have hpart : ∀ k,
        k ∈ st.p1InFlight.erase idx ∨ (lookupKey k ((idx, cfg.chunks[idx]!) :: st.p1Done)).isSome ↔
          st.nextCommit ≤ k ∧ k < st.dispatched := fun k => by
      by_cases heq : k = idx
      · subst heq; simp [lookupKey, hidx_range]
      · simp only [lookupKey, heq, ↓reduceIte, List.mem_erase_of_ne heq]
        exact hp1p' k
    exact
      { cursors_le := ⟨hWC, hCD, hDL⟩
        credit_bound := hcred
        nodup_p1InFlight := hnd1.erase idx
        nodup_p1Done := List.nodup_cons.mpr ⟨hidx_not_keys, hnd2⟩
        nodup_replayQueue := hnd3
        nodup_writeMap := hnd4
        p1_disjoint := fun k ⟨hm, hd⟩ => by
          have hne : k ≠ idx := fun heq => by
            subst heq; exact (List.Nodup.not_mem_erase hnd1) hm
          have hm_old : k ∈ st.p1InFlight := List.mem_of_mem_erase hm
          simp only [lookupKey, hne, ↓reduceIte] at hd
          exact hp1d k ⟨hm_old, hd⟩
        p1_subset := fun k h => (hpart k).mp h
        p1_partition := fun _ => hpart
        p2_disjoint := hp2d
        p2_partition := hp2p
        p1Done_sound := fun k r hlu => by
          simp only [lookupKey] at hlu
          by_cases heq : k = idx
          · subst heq
            simp at hlu
            subst hlu
            rw [List.getElem?_eq_getElem hidx_lt_len, Option.getD_some]
          · simp [heq] at hlu
            exact hsd2 k r hlu
        replayQueue_sound := hsd3
        writeMap_sound := hsd4
        published_len := hplen
        published_sound := hpsnd
        crc_sound := hcrc
        isize_sound := hisz
        failed_witness := hfw }
  | commitFrontOk bs hnot hlu =>
    have hp1p' := hp1p hnot
    have hnc_range : st.nextCommit ≤ st.nextCommit ∧ st.nextCommit < st.dispatched :=
      (hp1p' st.nextCommit).mp (Or.inr (by simp [hlu]))
    have hnc_not_p1 : st.nextCommit ∉ st.p1InFlight :=
      fun hm => hp1d st.nextCommit ⟨hm, by simp [hlu]⟩
    have hnc_not_rq : ¬ (lookupKey st.nextCommit st.replayQueue).isSome := by
      intro hs; have := (hp2p st.nextCommit).mp (Or.inl hs); omega
    have hnc_not_wm : ¬ (lookupKey st.nextCommit st.writeMap).isSome := by
      intro hs; have := (hp2p st.nextCommit).mp (Or.inr hs); omega
    have hnc_not_rq_keys : st.nextCommit ∉ st.replayQueue.map Prod.fst :=
      fun hm => hnc_not_rq ((lookupKey_isSome_iff_mem_keys st.nextCommit st.replayQueue).mpr hm)
    have hbs_sound : cfg.chunks[st.nextCommit]? = some (some bs) :=
      hsd2 st.nextCommit (some bs) hlu
    have hpart : ∀ k,
        k ∈ st.p1InFlight ∨ (lookupKey k (removeKey st.nextCommit st.p1Done)).isSome ↔
          st.nextCommit + 1 ≤ k ∧ k < st.dispatched := fun k => by
      by_cases heq : k = st.nextCommit
      · subst heq
        rw [lookupKey_removeKey_self st.nextCommit hnd2]
        simp [hnc_not_p1]; omega
      · rw [lookupKey_removeKey_ne heq, hp1p' k]; omega
    exact
      { cursors_le := by dsimp only; exact ⟨by omega, by omega, hDL⟩
        credit_bound := hcred
        nodup_p1InFlight := hnd1
        nodup_p1Done := nodup_keys_removeKey st.nextCommit hnd2
        nodup_replayQueue := List.nodup_cons.mpr ⟨hnc_not_rq_keys, hnd3⟩
        nodup_writeMap := hnd4
        p1_disjoint := fun k ⟨hm, hd⟩ => by
          by_cases heq : k = st.nextCommit
          · subst heq; exact hnc_not_p1 hm
          · rw [lookupKey_removeKey_ne heq] at hd; exact hp1d k ⟨hm, hd⟩
        p1_subset := fun k h => (hpart k).mp h
        p1_partition := fun _ => hpart
        p2_disjoint := fun k ⟨hr, hw⟩ => by
          simp only [lookupKey] at hr
          by_cases heq : k = st.nextCommit
          · subst heq; exact hnc_not_wm hw
          · simp [heq] at hr; exact hp2d k ⟨hr, hw⟩
        p2_partition := fun k => by
          by_cases heq : k = st.nextCommit
          · subst heq; simp [lookupKey, hWC]
          · simp only [lookupKey, heq, ↓reduceIte]
            rw [hp2p k]; omega
        p1Done_sound := fun k r h => by
          by_cases heq : k = st.nextCommit
          · subst heq; rw [lookupKey_removeKey_self st.nextCommit hnd2] at h; simp at h
          · rw [lookupKey_removeKey_ne heq] at h; exact hsd2 k r h
        replayQueue_sound := fun k b h => by
          simp only [lookupKey] at h
          by_cases heq : k = st.nextCommit
          · subst heq; simp at h; subst h; exact hbs_sound
          · simp [heq] at h; exact hsd3 k b h
        writeMap_sound := hsd4
        published_len := hplen
        published_sound := hpsnd
        crc_sound := hcrc
        isize_sound := hisz
        failed_witness := hfw }
  | commitFrontErr hnot hlu =>
    have hnc_not_p1 : st.nextCommit ∉ st.p1InFlight :=
      fun hm => hp1d st.nextCommit ⟨hm, by simp [hlu]⟩
    exact
      { cursors_le := ⟨hWC, hCD, hDL⟩
        credit_bound := hcred
        nodup_p1InFlight := hnd1
        nodup_p1Done := nodup_keys_removeKey st.nextCommit hnd2
        nodup_replayQueue := hnd3
        nodup_writeMap := hnd4
        p1_disjoint := fun k ⟨hm, hd⟩ => by
          by_cases heq : k = st.nextCommit
          · subst heq; exact hnc_not_p1 hm
          · rw [lookupKey_removeKey_ne heq] at hd; exact hp1d k ⟨hm, hd⟩
        p1_subset := fun k h => by
          by_cases heq : k = st.nextCommit
          · subst heq
            rw [lookupKey_removeKey_self st.nextCommit hnd2] at h
            simp [hnc_not_p1] at h
          · rw [lookupKey_removeKey_ne heq] at h; exact hp1s k h
        p1_partition := fun hfalse => by simp at hfalse
        p2_disjoint := hp2d
        p2_partition := hp2p
        p1Done_sound := fun k r h => by
          by_cases heq : k = st.nextCommit
          · subst heq; rw [lookupKey_removeKey_self st.nextCommit hnd2] at h; simp at h
          · rw [lookupKey_removeKey_ne heq] at h; exact hsd2 k r h
        replayQueue_sound := hsd3
        writeMap_sound := hsd4
        published_len := hplen
        published_sound := hpsnd
        crc_sound := hcrc
        isize_sound := hisz
        failed_witness := fun _ => ⟨st.nextCommit, hsd2 st.nextCommit none hlu⟩ }
  | completeReplay seq bs hnot hmem =>
    have hlu : lookupKey seq st.replayQueue = some bs := mem_lookupKey_of_nodup hnd3 hmem
    have hseq_range : st.nextWrite ≤ seq ∧ seq < st.nextCommit :=
      (hp2p seq).mp (Or.inl (by simp [hlu]))
    have hseq_not_wm : ¬ (lookupKey seq st.writeMap).isSome :=
      fun hw => hp2d seq ⟨by simp [hlu], hw⟩
    have hseq_not_wm_keys : seq ∉ st.writeMap.map Prod.fst :=
      fun hm => hseq_not_wm ((lookupKey_isSome_iff_mem_keys seq st.writeMap).mpr hm)
    have hbs_sound : cfg.chunks[seq]? = some (some bs) := hsd3 seq bs hlu
    exact
      { cursors_le := ⟨hWC, hCD, hDL⟩
        credit_bound := hcred
        nodup_p1InFlight := hnd1
        nodup_p1Done := hnd2
        nodup_replayQueue := nodup_keys_removeKey seq hnd3
        nodup_writeMap := List.nodup_cons.mpr ⟨hseq_not_wm_keys, hnd4⟩
        p1_disjoint := hp1d
        p1_subset := hp1s
        p1_partition := hp1p
        p2_disjoint := fun k ⟨hr, hw⟩ => by
          by_cases heq : k = seq
          · subst heq; rw [lookupKey_removeKey_self k hnd3] at hr; simp at hr
          · rw [lookupKey_removeKey_ne heq] at hr
            simp only [lookupKey, heq, ↓reduceIte] at hw
            exact hp2d k ⟨hr, hw⟩
        p2_partition := fun k => by
          by_cases heq : k = seq
          · subst heq; simp [lookupKey, hseq_range]
          · rw [lookupKey_removeKey_ne heq]
            simp only [lookupKey, heq, ↓reduceIte]
            exact hp2p k
        p1Done_sound := hsd2
        replayQueue_sound := fun k b h => by
          by_cases heq : k = seq
          · subst heq; rw [lookupKey_removeKey_self k hnd3] at h; simp at h
          · rw [lookupKey_removeKey_ne heq] at h; exact hsd3 k b h
        writeMap_sound := fun k b h => by
          simp only [lookupKey] at h
          by_cases heq : k = seq
          · subst heq; simp at h; subst h; exact hbs_sound
          · simp [heq] at h; exact hsd4 k b h
        published_len := hplen
        published_sound := hpsnd
        crc_sound := hcrc
        isize_sound := hisz
        failed_witness := hfw }
  | publishOrdered bs hnot hlu =>
    have hnw_range : st.nextWrite ≤ st.nextWrite ∧ st.nextWrite < st.nextCommit :=
      (hp2p st.nextWrite).mp (Or.inr (by simp [hlu]))
    have hnw_not_rq : ¬ (lookupKey st.nextWrite st.replayQueue).isSome :=
      fun hr => hp2d st.nextWrite ⟨hr, by simp [hlu]⟩
    have hbs_sound : cfg.chunks[st.nextWrite]? = some (some bs) := hsd4 st.nextWrite bs hlu
    have htake_succ :
        cfg.chunks.take (st.nextWrite + 1) =
          cfg.chunks.take st.nextWrite ++ [some bs] := by
      rw [List.take_add_one, hbs_sound, Option.toList_some]
    exact
      { cursors_le := by dsimp only; exact ⟨by omega, hCD, hDL⟩
        credit_bound := by dsimp only; omega
        nodup_p1InFlight := hnd1
        nodup_p1Done := hnd2
        nodup_replayQueue := hnd3
        nodup_writeMap := nodup_keys_removeKey st.nextWrite hnd4
        p1_disjoint := hp1d
        p1_subset := hp1s
        p1_partition := hp1p
        p2_disjoint := fun k ⟨hr, hw⟩ => by
          by_cases heq : k = st.nextWrite
          · subst heq; exact hnw_not_rq hr
          · rw [lookupKey_removeKey_ne heq] at hw; exact hp2d k ⟨hr, hw⟩
        p2_partition := fun k => by
          dsimp only
          by_cases heq : k = st.nextWrite
          · subst heq
            rw [lookupKey_removeKey_self st.nextWrite hnd4]
            simp [hnw_not_rq]; omega
          · rw [lookupKey_removeKey_ne heq, hp2p k]; omega
        p1Done_sound := hsd2
        replayQueue_sound := hsd3
        writeMap_sound := fun k b h => by
          by_cases heq : k = st.nextWrite
          · subst heq; rw [lookupKey_removeKey_self st.nextWrite hnd4] at h; simp at h
          · rw [lookupKey_removeKey_ne heq] at h; exact hsd4 k b h
        published_len := by simp [hplen]
        published_sound := by
          rw [List.map_append, List.map_singleton, hpsnd, htake_succ]
        crc_sound := by
          rw [List.flatten_append, List.flatten_singleton, hcrc, crc32_combine_eq_append]
        isize_sound := by
          rw [List.flatten_append, List.flatten_singleton, hisz, isize_append]
        failed_witness := hfw }

/-- Multi-step preservation of `PipeInv`. -/
theorem pipeInv_steps {cfg : PipeConfig} {st st' : PipeState}
    (hinv : PipeInv cfg st) (hsteps : PipeSteps cfg st st') :
    PipeInv cfg st' := by
  induction hsteps with
  | refl _ => exact hinv
  | step hs _ ih => exact ih (pipeInv_preserved hinv hs)

/-- **Queue-Bound Theorem:**
    Every state satisfying `PipeInv` holds at most `cfg.cap` total items across all four
    in-flight queues and staging maps (and therefore `st.writeMap.length ≤ cfg.cap`). -/
theorem pipeInv_queue_bound {cfg : PipeConfig} {st : PipeState}
    (hinv : PipeInv cfg st) :
    st.inFlightCount ≤ cfg.cap ∧ st.writeMap.length ≤ cfg.cap := by
  have h1_nd : (st.p1InFlight ++ st.p1Done.map Prod.fst).Nodup :=
    nodup_append_of_disjoint hinv.nodup_p1InFlight hinv.nodup_p1Done fun k ⟨hm, hd⟩ =>
      hinv.p1_disjoint k ⟨hm, (lookupKey_isSome_iff_mem_keys k st.p1Done).mpr hd⟩
  have h1_sub : ∀ k ∈ st.p1InFlight ++ st.p1Done.map Prod.fst,
      k ∈ List.range' st.nextCommit (st.dispatched - st.nextCommit) := fun k hk => by
    have hr : st.nextCommit ≤ k ∧ k < st.dispatched :=
      hinv.p1_subset k (by
        rcases List.mem_append.mp hk with hm | hd
        · exact Or.inl hm
        · exact Or.inr ((lookupKey_isSome_iff_mem_keys k st.p1Done).mpr hd))
    rw [List.mem_range'_1]
    omega
  have h1_le : st.p1InFlight.length + st.p1Done.length ≤ st.dispatched - st.nextCommit := by
    have h := nodup_length_le_of_subset h1_nd h1_sub
    simpa [List.length_append, List.length_map, List.length_range'] using h
  have h2_nd : (st.replayQueue.map Prod.fst ++ st.writeMap.map Prod.fst).Nodup :=
    nodup_append_of_disjoint hinv.nodup_replayQueue hinv.nodup_writeMap fun k ⟨hr, hw⟩ =>
      hinv.p2_disjoint k
        ⟨(lookupKey_isSome_iff_mem_keys k st.replayQueue).mpr hr,
         (lookupKey_isSome_iff_mem_keys k st.writeMap).mpr hw⟩
  have h2_sub : ∀ k ∈ st.replayQueue.map Prod.fst ++ st.writeMap.map Prod.fst,
      k ∈ List.range' st.nextWrite (st.nextCommit - st.nextWrite) := fun k hk => by
    have hr : st.nextWrite ≤ k ∧ k < st.nextCommit :=
      (hinv.p2_partition k).mp (by
        rcases List.mem_append.mp hk with hq | hw
        · exact Or.inl ((lookupKey_isSome_iff_mem_keys k st.replayQueue).mpr hq)
        · exact Or.inr ((lookupKey_isSome_iff_mem_keys k st.writeMap).mpr hw))
    rw [List.mem_range'_1]
    omega
  have h2_le : st.replayQueue.length + st.writeMap.length ≤ st.nextCommit - st.nextWrite := by
    have h := nodup_length_le_of_subset h2_nd h2_sub
    simpa [List.length_append, List.length_map, List.length_range'] using h
  have ⟨hWC, hCD, _⟩ := hinv.cursors_le
  have hcred := hinv.credit_bound
  have htot : st.inFlightCount ≤ cfg.cap := by
    unfold PipeState.inFlightCount
    omega
  exact ⟨htot, by unfold PipeState.inFlightCount at htot; omega⟩

/-- **Deadlock-Freedom (Progress) Theorem:**
    For every `cfg.cap ≥ 1`, every non-terminal state satisfying `PipeInv` has at least one
    enabled transition. -/
theorem pipe_deadlock_free (cfg : PipeConfig) (st : PipeState)
    (hinv : PipeInv cfg st) (hnt : ¬ isTerminal cfg st) :
    ∃ st', PipeStep cfg st st' := by
  have hnot : st.failed = false := by
    cases h : st.failed
    · rfl
    · exfalso; exact hnt (Or.inl h)
  have hnw_lt : st.nextWrite < cfg.chunks.length := by
    have ⟨hWC, hCD, hDL⟩ := hinv.cursors_le
    have hne : st.nextWrite ≠ cfg.chunks.length := fun heq => hnt (Or.inr heq)
    omega
  have ⟨hWC, hCD, _⟩ := hinv.cursors_le
  by_cases h1 : st.nextWrite < st.nextCommit
  · rcases (hinv.p2_partition st.nextWrite).mpr ⟨Nat.le_refl _, h1⟩ with hrq | hwm
    · cases hlu : lookupKey st.nextWrite st.replayQueue with
      | none => simp [hlu] at hrq
      | some bs =>
        exact ⟨_, PipeStep.completeReplay st st.nextWrite bs hnot (lookupKey_mem hlu)⟩
    · cases hlu : lookupKey st.nextWrite st.writeMap with
      | none => simp [hlu] at hwm
      | some bs =>
        exact ⟨_, PipeStep.publishOrdered st bs hnot hlu⟩
  · have hWC_eq : st.nextWrite = st.nextCommit := by omega
    by_cases h2 : st.nextCommit < st.dispatched
    · rcases (hinv.p1_partition hnot st.nextCommit).mpr ⟨Nat.le_refl _, h2⟩ with hp1 | hdone
      · exact ⟨_, PipeStep.completeP1 st st.nextCommit hnot hp1⟩
      · cases hlu : lookupKey st.nextCommit st.p1Done with
        | none => simp [hlu] at hdone
        | some r =>
          cases r with
          | none => exact ⟨_, PipeStep.commitFrontErr st hnot hlu⟩
          | some bs => exact ⟨_, PipeStep.commitFrontOk st bs hnot hlu⟩
    · have hCD_eq : st.nextCommit = st.dispatched := by omega
      have hcap := cfg.hcap
      exact ⟨_, PipeStep.dispatchP1 st hnot (by omega) (by omega)⟩

/-- Explicit linear ranking function decreasing strictly on every `PipeStep`.
    At `initState`, `pipeRank cfg initState = 5 * cfg.chunks.length + 1`. -/
def pipeRank (cfg : PipeConfig) (st : PipeState) : Nat :=
  (cfg.chunks.length - st.dispatched) * 5 +
  st.p1InFlight.length * 4 +
  st.p1Done.length * 3 +
  st.replayQueue.length * 2 +
  st.writeMap.length +
  (if st.failed then 0 else 1)

theorem pipeRank_init (cfg : PipeConfig) :
    pipeRank cfg initState = 5 * cfg.chunks.length + 1 := by
  simp [pipeRank, initState]
  omega

/-- Every enabled pipeline step strictly decreases `pipeRank`. -/
theorem pipe_step_decreases_rank {cfg : PipeConfig} {st st' : PipeState}
    (hinv : PipeInv cfg st) (hstep : PipeStep cfg st st') :
    pipeRank cfg st' < pipeRank cfg st := by
  cases hstep with
  | dispatchP1 hnot hrem _ =>
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte, List.length_cons]
    omega
  | completeP1 idx hnot hmem =>
    have hpos : 0 < st.p1InFlight.length := List.length_pos_of_mem hmem
    have hlen : (st.p1InFlight.erase idx).length = st.p1InFlight.length - 1 :=
      List.length_erase_of_mem hmem
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte, hlen, List.length_cons]
    omega
  | commitFrontOk bs hnot hlu =>
    have hlen : (removeKey st.nextCommit st.p1Done).length + 1 = st.p1Done.length :=
      length_removeKey_of_isSome st.nextCommit st.p1Done (by simp [hlu])
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte, List.length_cons]
    omega
  | commitFrontErr hnot hlu =>
    have hlen : (removeKey st.nextCommit st.p1Done).length + 1 = st.p1Done.length :=
      length_removeKey_of_isSome st.nextCommit st.p1Done (by simp [hlu])
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte]
    omega
  | completeReplay seq bs hnot hmem =>
    have hlu : lookupKey seq st.replayQueue = some bs :=
      mem_lookupKey_of_nodup hinv.nodup_replayQueue hmem
    have hlen : (removeKey seq st.replayQueue).length + 1 = st.replayQueue.length :=
      length_removeKey_of_isSome seq st.replayQueue (by simp [hlu])
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte, List.length_cons]
    omega
  | publishOrdered bs hnot hlu =>
    have hlen : (removeKey st.nextWrite st.writeMap).length + 1 = st.writeMap.length :=
      length_removeKey_of_isSome st.nextWrite st.writeMap (by simp [hlu])
    simp only [pipeRank, hnot, Bool.false_eq_true, ↓reduceIte]
    omega

/-- Any `n`-step trace satisfies `n + pipeRank cfg st' ≤ pipeRank cfg st`. -/
theorem pipeStepsN_rank_le {cfg : PipeConfig} {n : Nat} {st st' : PipeState}
    (hinv : PipeInv cfg st) (hsteps : PipeStepsN cfg n st st') :
    n + pipeRank cfg st' ≤ pipeRank cfg st := by
  induction hsteps with
  | zero _ => omega
  | succ hs _ ih =>
    have hdec := pipe_step_decreases_rank hinv hs
    have hrec := ih (pipeInv_preserved hinv hs)
    omega

/-- **Quantitative Termination Theorem (Fair Scheduling):**
    Under ANY valid schedule choosing an enabled step whenever the state is non-terminal,
    every execution from `initState` reaches a terminal state in at most
    `pipeRank cfg initState = 5 * cfg.chunks.length + 1` steps. -/
theorem pipe_terminates_fair (cfg : PipeConfig)
    (sched : PipeState → PipeState)
    (hsched : ∀ s, PipeInv cfg s → ¬ isTerminal cfg s → PipeStep cfg s (sched s)) :
    ∃ k st, k ≤ pipeRank cfg initState ∧ PipeStepsN cfg k initState st ∧ isTerminal cfg st := by
  have haux : ∀ (r : Nat) (st : PipeState),
      PipeInv cfg st → pipeRank cfg st ≤ r →
      ∃ k st', k ≤ pipeRank cfg st ∧ PipeStepsN cfg k st st' ∧ isTerminal cfg st' := by
    intro r
    induction r with
    | zero =>
      intro st hinv hle
      by_cases ht : isTerminal cfg st
      · exact ⟨0, st, Nat.zero_le _, .zero st, ht⟩
      · have hs := hsched st hinv ht
        have hdec := pipe_step_decreases_rank hinv hs
        omega
    | succ r ih =>
      intro st hinv hle
      by_cases ht : isTerminal cfg st
      · exact ⟨0, st, Nat.zero_le _, .zero st, ht⟩
      · have hs := hsched st hinv ht
        have hdec := pipe_step_decreases_rank hinv hs
        obtain ⟨k, st', hk, htr, hterm⟩ :=
          ih (sched st) (pipeInv_preserved hinv hs) (by omega)
        exact ⟨k + 1, st', by omega, .succ hs htr, hterm⟩
  exact haux (pipeRank cfg initState) initState (pipeInv_init cfg) (Nat.le_refl _)

/-- **Ordered Publication Soundness:**
    If every chunk is valid (`cfg.chunks = outs.map some`), then EVERY reachable terminal state
    succeeds (`st.failed = false`), publishes `outs` in exact order, and carries the exact
    `crc32` and `isize` of `outs.flatten`. -/
theorem pipe_ordered_publication_sound (cfg : PipeConfig) (outs : List (List UInt8))
    (hvalid : cfg.chunks = outs.map some)
    (st : PipeState) (hsteps : PipeSteps cfg initState st) (hterm : isTerminal cfg st) :
    st.failed = false ∧
    st.published = outs ∧
    st.foldedCrc = crc32 outs.flatten ∧
    st.foldedIsize = isize outs.flatten := by
  have hinv := pipeInv_steps (pipeInv_init cfg) hsteps
  have hnot_fail : st.failed = false := by
    cases hf : st.failed
    · rfl
    · exfalso
      obtain ⟨i, hi⟩ := hinv.failed_witness hf
      rw [hvalid, List.getElem?_map] at hi
      cases ho : outs[i]? <;> simp [ho] at hi
  have hnw_eq : st.nextWrite = outs.length := by
    rcases hterm with hf | heq
    · rw [hnot_fail] at hf; cases hf
    · rw [hvalid, List.length_map] at heq; exact heq
  have hpub : st.published = outs := by
    have hsnd := hinv.published_sound
    rw [hvalid, hnw_eq, show outs.length = (outs.map some).length by simp, List.take_length] at hsnd
    exact list_map_some_eq_imp hsnd
  refine ⟨hnot_fail, hpub, ?_, ?_⟩
  · rw [hinv.crc_sound, hpub]
  · rw [hinv.isize_sound, hpub]

/-- **Malformed Chunk Clean Failure:**
    If any chunk in `cfg.chunks` is `none`, then EVERY reachable terminal state has
    `st.failed = true`. -/
theorem pipe_malformed_fails_cleanly (cfg : PipeConfig)
    (hbad : ∃ i : Nat, cfg.chunks[i]? = some none)
    (st : PipeState) (hsteps : PipeSteps cfg initState st) (hterm : isTerminal cfg st) :
    st.failed = true := by
  have hinv := pipeInv_steps (pipeInv_init cfg) hsteps
  rcases hterm with hf | heq
  · exact hf
  · exfalso
    obtain ⟨i, hi⟩ := hbad
    have hsnd := hinv.published_sound
    rw [heq, List.take_length] at hsnd
    have hget := congrArg (fun l => l[i]?) hsnd
    simp only [List.getElem?_map, hi] at hget
    cases hp : st.published[i]? <;> simp [hp] at hget

/-! ## 4. Load-bearing necessity counterexample: unreserved shared pool deadlock -/

/-- Minimal state for the unguarded shared-pool bug where out-of-order Pass-2 buffers
    compete with `nextWrite` for the same pool of capacity `poolCap` without reservation. -/
structure NaivePoolState where
  nextWrite : Nat
  held : List Nat
  deriving DecidableEq, Repr

/-- Transition relation for the unreserved shared pool.
    `prefetch` admits any unheld future chunk `k ≥ nextWrite` while `held.length < poolCap`,
    without reserving a slot for `nextWrite`; `publish` requires `nextWrite ∈ held`. -/
inductive NaivePoolStep (poolCap numChunks : Nat) :
    NaivePoolState → NaivePoolState → Prop where
  | prefetch (st : NaivePoolState) (k : Nat)
      (h_lt : k < numChunks)
      (h_ge : st.nextWrite ≤ k)
      (h_not_held : k ∉ st.held)
      (h_room : st.held.length < poolCap) :
      NaivePoolStep poolCap numChunks st { st with held := k :: st.held }
  | publish (st : NaivePoolState)
      (h_lt : st.nextWrite < numChunks)
      (h_ready : st.nextWrite ∈ st.held) :
      NaivePoolStep poolCap numChunks st
        { nextWrite := st.nextWrite + 1, held := st.held.erase st.nextWrite }

/-- **Counterexample (`naive_pool_deadlock_counterexample`):**
    For `poolCap = 1`, `numChunks = 2`, starting from `⟨0, []⟩`, prefetching chunk `1` reaches
    the non-terminal state `⟨0, [1]⟩` in a single step, from which NO transition is enabled.
    This demonstrates why credit reservation (`st.dispatched - st.nextWrite < cfg.cap`) is
    load-bearing for `pipe_deadlock_free`. -/
theorem naive_pool_deadlock_counterexample :
    NaivePoolStep 1 2 ⟨0, []⟩ ⟨0, [1]⟩ ∧
    (0 : Nat) < 2 ∧
    ¬ ∃ st', NaivePoolStep 1 2 ⟨0, [1]⟩ st' := by
  refine ⟨?_, by omega, ?_⟩
  · exact NaivePoolStep.prefetch ⟨0, []⟩ 1 (by omega) (by simp) (by simp) (by simp)
  · rintro ⟨st', hstep⟩
    cases hstep with
    | prefetch k _ _ _ h_room => simp at h_room
    | publish _ h_ready => simp at h_ready

/-! ## 5. 2T `SplitDirect` `Pipelined` vs `Barrier` equivalence -/

/-- Combined output produced by either 2T `SplitDirect` execution mode on `(p, a, b)`. -/
@[ext]
structure Split2TResult where
  bytes : List UInt8
  crc : BitVec 32
  size : Nat
  deriving DecidableEq, Repr

/-- State machine for the pipelined 2T `SplitDirect` mode (left-associated streaming fold:
    publish `p`, then combine `a`, then combine `b`). -/
def runSplit2TPipelined (p a b : List UInt8) : Split2TResult :=
  let s0 : Split2TResult := ⟨[], crc32 [], 0⟩
  let s1 : Split2TResult :=
    ⟨s0.bytes ++ p,
     crcCombine s0.crc (crc32 p) p.length,
     (s0.size + isize p) % isizeMod⟩
  let s2 : Split2TResult :=
    ⟨s1.bytes ++ a,
     crcCombine s1.crc (crc32 a) a.length,
     (s1.size + isize a) % isizeMod⟩
  ⟨s2.bytes ++ b,
   crcCombine s2.crc (crc32 b) b.length,
   (s2.size + isize b) % isizeMod⟩

/-- State machine for the barrier 2T `SplitDirect` mode (Core 1 finishes and combines
    `(a, b)` first; Core 0 finishes `p`, waits at the barrier, and combines `p` with `ab`). -/
def runSplit2TBarrier (p a b : List UInt8) : Split2TResult :=
  let ab : Split2TResult :=
    ⟨a ++ b,
     crcCombine (crc32 a) (crc32 b) b.length,
     (isize a + isize b) % isizeMod⟩
  let pRes : Split2TResult := ⟨p, crc32 p, isize p⟩
  ⟨pRes.bytes ++ ab.bytes,
   crcCombine pRes.crc ab.crc ab.bytes.length,
   (pRes.size + ab.size) % isizeMod⟩

/-- **2T `SplitDirect` `Pipelined` vs `Barrier` Equivalence:**
    Both execution modes produce the exact same ordered byte stream `p ++ a ++ b`, the exact
    same 3-way `crcCombine` (equal to `crc32 (p ++ a ++ b)` via `splitDirect_chaining_crc_equiv`),
    and the exact same `isize` modulo `2^32`. -/
theorem split2T_pipelined_eq_barrier (p a b : List UInt8) :
    runSplit2TPipelined p a b = runSplit2TBarrier p a b ∧
    (runSplit2TPipelined p a b).bytes = p ++ a ++ b ∧
    (runSplit2TPipelined p a b).crc = crc32 (p ++ a ++ b) ∧
    (runSplit2TPipelined p a b).size = isize (p ++ a ++ b) := by
  have hbytesP : (runSplit2TPipelined p a b).bytes = p ++ a ++ b := by
    simp [runSplit2TPipelined]
  have hbytesB : (runSplit2TBarrier p a b).bytes = p ++ a ++ b := by
    simp [runSplit2TBarrier, List.append_assoc]
  have hcrcP : (runSplit2TPipelined p a b).crc = crc32 (p ++ a ++ b) := by
    simp only [runSplit2TPipelined, crcCombine_empty_left]
    exact splitDirect_chaining_crc_equiv p a b
  have hcrcB : (runSplit2TBarrier p a b).crc = crc32 (p ++ a ++ b) := by
    simp only [runSplit2TBarrier, List.length_append]
    rw [← splitDirect_crc_assoc p a b]
    exact splitDirect_chaining_crc_equiv p a b
  have hsizeP : (runSplit2TPipelined p a b).size = isize (p ++ a ++ b) := by
    simp only [runSplit2TPipelined, Nat.zero_add]
    rw [show isize p % isizeMod = isize p from Nat.mod_eq_of_lt (Nat.mod_lt _ (by decide)),
        ← isize_append p a, ← isize_append (p ++ a) b]
  have hsizeB : (runSplit2TBarrier p a b).size = isize (p ++ a ++ b) := by
    simp only [runSplit2TBarrier]
    rw [← isize_append a b, ← isize_append p (a ++ b), List.append_assoc]
  refine ⟨?_, hbytesP, hcrcP, hsizeP⟩
  exact Split2TResult.ext (hbytesP.trans hbytesB.symm)
    (hcrcP.trans hcrcB.symm) (hsizeP.trans hsizeB.symm)

/-- Every terminal execution of the bounded-queue pipeline on `[some p, some a, some b]`
    (for ANY `cap ≥ 1`) matches both `runSplit2TPipelined` and `runSplit2TBarrier`. -/
theorem split2T_matches_pipe_terminal (cap : Nat) (hcap : 1 ≤ cap)
    (p a b : List UInt8) (st : PipeState)
    (hsteps : PipeSteps ⟨cap, hcap, [some p, some a, some b]⟩ initState st)
    (hterm : isTerminal ⟨cap, hcap, [some p, some a, some b]⟩ st) :
    st.failed = false ∧
    st.published.flatten = (runSplit2TPipelined p a b).bytes ∧
    st.foldedCrc = (runSplit2TPipelined p a b).crc ∧
    st.foldedIsize = (runSplit2TPipelined p a b).size ∧
    st.published.flatten = (runSplit2TBarrier p a b).bytes ∧
    st.foldedCrc = (runSplit2TBarrier p a b).crc ∧
    st.foldedIsize = (runSplit2TBarrier p a b).size := by
  have ⟨hf, hpub, hcrc, hisz⟩ :=
    pipe_ordered_publication_sound ⟨cap, hcap, [some p, some a, some b]⟩ [p, a, b] rfl st hsteps hterm
  have ⟨heq, hb, hc, hs⟩ := split2T_pipelined_eq_barrier p a b
  have hflat : [p, a, b].flatten = p ++ a ++ b := by simp [List.append_assoc]
  refine ⟨hf, ?_, ?_, ?_, ?_, ?_, ?_⟩
  · rw [hpub, hflat, hb]
  · rw [hcrc, hflat, hc]
  · rw [hisz, hflat, hs]
  · rw [hpub, hflat, ← heq, hb]
  · rw [hcrc, hflat, ← heq, hc]
  · rw [hisz, hflat, ← heq, hs]

end Upigz.ParallelSchedule

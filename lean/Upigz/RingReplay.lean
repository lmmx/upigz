import Upigz.Speculative
import Upigz.Composition
import Upigz.TokenReplay
import Upigz.RingLinear
import Upigz.StreamIntegrity
import Upigz.Wave5Composition

/-!
# Bounded Linear-Ring Token & Block Replay (`RingReplay`)

Proves end-to-end equivalence between decoding directly on a bounded linear-rewind ring
buffer (carrying only the rolling ring state `ring` plus running `CRC-32` and `ISIZE` across
commands and blocks) and unbounded `Zip.Spec.LZ77.resolveLZ77`.

Key properties:
* **Non-vacuous bounded rolling state:** `runRingItemsEmit`, `replayTokensOnRing`,
  `replayChunkOnBoundedRing`, and `replayBlocksOnBoundedRing` execute every literal run,
  stored block, and back-reference copy directly on the bounded ring and emit output bytes
  exclusively from the ring steps.
* **Warm-up and steady-state synchronization (`RingSync`):** handles both the initial
  warm-up phase (`ring.length < n`, exact equality `ring = hist`) and the steady-state
  rewinding phase (`n ≤ ring.length`, matching `tailN n`).
* **Huge literal runs & stored blocks:** `pushStoredRing` keeps the active ring bounded by
  `rewindAt + n` even when a `.stored` block or `.litOnly` command exceeds `rewindAt`.
* **Exact multi-block theorem:** `replayBlocksOnBoundedRing_eq_resolveLZ77` proves that
  folding `replayChunkOnBoundedRing` from `ring = []` matches `resolveLZ77` on the
  flattened block stream, including `crc32` and `isize`, instantiated at both
  `w3RewindAt = 97982` and `w5HTRewindAt = 196286`.
-/

namespace Upigz.RingReplay

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.TokenReplay
open Upigz.RingLinear
open Upigz.StreamIntegrity
open Upigz.Wave5Composition

/-! ## 1. Rewind thresholds -/

/-- Wave 3 bounded linear ring rewind threshold (`32768 + 65214 = 97982`). -/
abbrev w3RewindAt : Nat := window + 65214

/-- Wave 5 high-throughput bounded linear ring rewind threshold (`32768 + 163518 = 196286`). -/
abbrev w5HTRewindAt : Nat := window + 163518

/-! ## 2. Rolling-ring synchronization invariant (`RingSync`) -/

/-- Synchronization invariant between a bounded rolling ring `r` and the unbounded
    logical history `hist`:
    * `r.length ≤ hist.length`,
    * their trailing `n`-entry windows agree (`tailN n r = tailN n hist`),
    * during warm-up (`r.length < n`), `r = hist` exactly,
    * once filled (`n ≤ r.length`), `n ≤ hist.length` as well. -/
def RingSync {α : Type} (n : Nat) (r hist : List α) : Prop :=
  r.length ≤ hist.length ∧
  tailN n r = tailN n hist ∧
  (r.length < n → r = hist) ∧
  (n ≤ r.length → n ≤ hist.length)

theorem RingSync.nil {α : Type} (n : Nat) : RingSync n ([] : List α) [] := by
  simp [RingSync, tailN]

theorem RingSync.refl {α : Type} (n : Nat) (l : List α) : RingSync n l l :=
  ⟨Nat.le_refl _, rfl, fun _ => rfl, fun h => h⟩

private theorem tailN_append_eq' {α : Type} (n : Nat) (r hist suf : List α)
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

private theorem copied_eq_of_tailN' {α : Type} [Inhabited α] (n len dist : Nat)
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

theorem RingSync.append {α : Type} {n : Nat} {r hist : List α}
    (hs : RingSync n r hist) (seg : List α) :
    RingSync n (r ++ seg) (hist ++ seg) := by
  obtain ⟨hle, htail, hwarm, hfull⟩ := hs
  refine ⟨by simp; omega, ?_, ?_, ?_⟩
  · by_cases hr : r.length < n
    · rw [hwarm hr]
    · have hnr : n ≤ r.length := Nat.le_of_not_lt hr
      exact tailN_append_eq' n r hist seg hnr (hfull hnr) htail
  · intro hlt
    have hr : r.length < n := by simp at hlt; omega
    rw [hwarm hr]
  · intro hge
    simp at hge ⊢; omega

theorem RingSync.rewindIfFull {α : Type} {n rewindAt : Nat} (hn : n ≤ rewindAt)
    {r hist : List α} (hs : RingSync n r hist) :
    RingSync n (rewindIfFull n rewindAt r) hist := by
  unfold Upigz.RingLinear.rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · have hnr : n ≤ r.length := Nat.le_trans hn hfull
    obtain ⟨hle, htail, _, hhist⟩ := hs
    simp only [hfull, ↓reduceIte]
    have hlen : (r.drop (r.length - n)).length = n := by rw [List.length_drop]; omega
    refine ⟨by omega, ?_, by omega, fun _ => hhist hnr⟩
    unfold tailN at htail ⊢
    rw [hlen, Nat.sub_self, List.drop_zero]
    exact htail
  · simp only [hfull, ↓reduceIte]
    exact hs

theorem RingSync.pushStoredRing {α : Type} {n rewindAt : Nat}
    {r hist : List α} (hs : RingSync n r hist) (bs : List α) :
    RingSync n (pushStoredRing n rewindAt r bs) (hist ++ bs) := by
  unfold Upigz.RingLinear.pushStoredRing
  by_cases hbig : n ≤ bs.length
  · simp only [hbig, ↓reduceIte]
    have hlen : (bs.drop (bs.length - n)).length = n := by rw [List.length_drop]; omega
    refine ⟨by simp; omega, ?_, by omega, fun _ => by simp; omega⟩
    unfold tailN
    rw [hlen, Nat.sub_self, List.drop_zero, List.length_append, List.drop_append,
        List.drop_eq_nil_iff.mpr (by omega : hist.length ≤ hist.length + bs.length - n),
        List.nil_append]
    congr 1; omega
  · simp only [hbig, ↓reduceIte]
    by_cases hrew : r.length + bs.length > rewindAt
    · simp only [hrew, ↓reduceIte]
      by_cases hwarm : r.length < n
      · rw [show r.length - n = 0 from by omega, List.drop_zero, hs.2.2.1 hwarm]
        exact RingSync.refl n (hist ++ bs)
      · have hnr : n ≤ r.length := Nat.le_of_not_lt hwarm
        have hlen : (r.drop (r.length - n)).length = n := by rw [List.length_drop]; omega
        have hs' : RingSync n (r.drop (r.length - n)) hist :=
          ⟨by have := hs.1; omega,
           by unfold tailN; rw [hlen, Nat.sub_self, List.drop_zero]; exact hs.2.1,
           by omega,
           fun _ => hs.2.2.2 hnr⟩
        exact hs'.append bs
    · simp only [hrew, ↓reduceIte]
      exact hs.append bs

theorem RingSync.ref_invalid_eq {α : Type} {n dist : Nat} {r hist : List α}
    (hs : RingSync n r hist) (hdle : dist ≤ n) :
    (dist == 0 || dist > r.length) = (dist == 0 || dist > hist.length) := by
  by_cases hr : r.length < n
  · rw [hs.2.2.1 hr]
  · have hnr : n ≤ r.length := Nat.le_of_not_lt hr
    have hnh : n ≤ hist.length := hs.2.2.2 hnr
    have hr_bad : ¬ r.length < dist := by omega
    have hh_bad : ¬ hist.length < dist := by omega
    simp [hr_bad, hh_bad]

theorem RingSync.copied_eq {α : Type} [Inhabited α] {n len dist : Nat} {r hist : List α}
    (hs : RingSync n r hist) (hdle : dist ≤ n) :
    (List.ofFn fun (i : Fin len) => r[r.length - dist + i.val % dist]!)
      = (List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) := by
  by_cases hr : r.length < n
  · rw [hs.2.2.1 hr]
  · have hnr : n ≤ r.length := Nat.le_of_not_lt hr
    exact copied_eq_of_tailN' n len dist r hist hnr (hs.2.2.2 hnr) hs.2.1 hdle

theorem rewindIfFull_length_le {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r : List α) :
    (rewindIfFull n rewindAt r).length ≤ rewindAt := by
  unfold rewindIfFull
  by_cases hfull : rewindAt ≤ r.length
  · simp only [hfull, ↓reduceIte, List.length_drop]; omega
  · simp only [hfull, ↓reduceIte]; omega

theorem pushStoredRing_length_le {α : Type} (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (r bs : List α) :
    (pushStoredRing n rewindAt r bs).length ≤ rewindAt + n := by
  unfold pushStoredRing
  by_cases hbig : n ≤ bs.length
  · simp only [hbig, ↓reduceIte, List.length_drop]; omega
  · simp only [hbig, ↓reduceIte]
    by_cases hrew : r.length + bs.length > rewindAt
    · simp only [hrew, ↓reduceIte, List.length_append, List.length_drop]; omega
    · simp only [hrew, ↓reduceIte, List.length_append]; omega

/-! ## 3. Rolling-ring emitters -/

/-- Run a mixed stream of LZ77 symbols and stored blocks directly on the bounded linear-rewind
    ring `r`, returning `(finalRing, emittedBytes)`. -/
def runRingItemsEmit {α : Type} [Inhabited α] (n rewindAt : Nat) :
    List (RingItem α) → List α → List α → Option (List α × List α)
  | [], r, emitted => some (r, emitted)
  | .sym .endOfBlock :: _, r, emitted => some (r, emitted)
  | .sym (.literal b) :: rest, r, emitted =>
      let r' := rewindIfFull n rewindAt r
      runRingItemsEmit n rewindAt rest (r' ++ [b]) (emitted ++ [b])
  | .sym (.reference len dist) :: rest, r, emitted =>
      let r' := rewindIfFull n rewindAt r
      if dist == 0 || dist > r'.length then none
      else
        let copied := List.ofFn fun (i : Fin len) => r'[r'.length - dist + i.val % dist]!
        runRingItemsEmit n rewindAt rest (r' ++ copied) (emitted ++ copied)
  | .stored bs :: rest, r, emitted =>
      runRingItemsEmit n rewindAt rest (pushStoredRing n rewindAt r bs) (emitted ++ bs)

/-- Extract raw bytes from a symbol list iff every symbol is a `.literal`. -/
def extractStoredBytes : List LZ77Symbol → Option (List UInt8)
  | [] => some []
  | .literal b :: rest => (extractStoredBytes rest).map (b :: ·)
  | .reference _ _ :: _ => none
  | .endOfBlock :: _ => none

/-- Convert a typed DEFLATE block into `RingItem`s, using `.stored bs` for pure-literal
    stored blocks and `.sym (ofLZ77 s)` otherwise. -/
def blockToRingItems (bt : BlockType) (syms : List LZ77Symbol) : List (RingItem UInt8) :=
  match bt with
  | .stored =>
      match extractStoredBytes syms with
      | some bs => [.stored bs]
      | none => syms.map (fun s => .sym (ofLZ77 s))
  | .fixed | .dynamic =>
      syms.map (fun s => .sym (ofLZ77 s))

/-- Execute split-lane token commands `(lits, cmds)` directly on a bounded linear-rewind
    ring `ring`, returning `(finalRing, emittedBytes)`.
    Literal runs (including huge `.litOnly` runs up to `0x7FFFFF`) are pushed via
    `pushStoredRing` so the ring stays strictly bounded. -/
def replayTokensOnRing (n rewindAt : Nat) :
    List UInt8 → List TokenCmd → List UInt8 → List UInt8 → Option (List UInt8 × List UInt8)
  | _, [], ring, emitted => some (ring, emitted)
  | lits, .litOnly k :: rest, ring, emitted =>
      if lits.length < k then none
      else
        let chunk := lits.take k
        replayTokensOnRing n rewindAt (lits.drop k) rest
          (pushStoredRing n rewindAt ring chunk) (emitted ++ chunk)
  | lits, .matchCmd k len dist :: rest, ring, emitted =>
      if lits.length < k then none
      else
        let chunk := lits.take k
        let r1 := pushStoredRing n rewindAt ring chunk
        let r2 := rewindIfFull n rewindAt r1
        if dist == 0 || dist > r2.length then none
        else
          let copied := List.ofFn fun (i : Fin len) => r2[r2.length - dist + i.val % dist]!
          replayTokensOnRing n rewindAt (lits.drop k) rest
            (r2 ++ copied) (emitted ++ chunk ++ copied)

/-- Replay a single DEFLATE block directly on the bounded ring state `(ring, crc, sz)`,
    folding `CRC-32` and `ISIZE` strictly over the ring-emitted bytes `seg`. -/
def replayChunkOnBoundedRing (rewindAt : Nat) (ring : List UInt8)
    (crc : BitVec 32) (sz : Nat) (bt : BlockType) (c : List LZ77Symbol) :
    Option (List UInt8 × List UInt8 × BitVec 32 × Nat) :=
  let res :=
    match bt with
    | .stored => runRingItemsEmit window rewindAt (blockToRingItems bt c) ring []
    | .fixed | .dynamic =>
        let (lits, cmds) := encodeSymbols c
        replayTokensOnRing window rewindAt (lits ++ List.replicate 8 0) cmds ring []
  res.map fun (ring', seg) =>
    (ring', seg, crcCombine crc (crc32 seg) seg.length, (sz + seg.length) % isizeMod)

/-- Recursive driver carrying only `(ring, crc, sz)` across blocks. -/
def replayBlocksOnBoundedRingGo (rewindAt : Nat)
    (ring : List UInt8) (crc : BitVec 32) (sz : Nat) :
    List (BlockType × List LZ77Symbol) → Option (List UInt8 × BitVec 32 × Nat)
  | [] => some ([], crc, sz)
  | (bt, c) :: rest =>
      match replayChunkOnBoundedRing rewindAt ring crc sz bt c with
      | none => none
      | some (ring', seg, crc', sz') =>
          (replayBlocksOnBoundedRingGo rewindAt ring' crc' sz' rest).map fun (tail, cf, sf) =>
            (seg ++ tail, cf, sf)

/-- Replay a sequence of DEFLATE blocks starting from an empty bounded ring `[]`,
    returning `(outputBytes, crc32, isize)`. -/
def replayBlocksOnBoundedRing (rewindAt : Nat)
    (blocks : List (BlockType × List LZ77Symbol)) :
    Option (List UInt8 × BitVec 32 × Nat) :=
  replayBlocksOnBoundedRingGo rewindAt [] 0#32 0 blocks

/-! ## 4. `runRingItemsEmit` soundness and capacity bounds -/

private theorem runRingItemsEmit_fst_eq_runRingItems_aux {α : Type} [Inhabited α]
    (n rewindAt : Nat) :
    ∀ (items : List (RingItem α)) (r emitted : List α),
      (runRingItemsEmit n rewindAt items r emitted).map Prod.fst =
        runRingItems n rewindAt items r
  | [], _, _ => rfl
  | .sym .endOfBlock :: _, _, _ => rfl
  | .sym (.literal b) :: rest, r, emitted => by
      simp only [runRingItemsEmit, runRingItems]
      exact runRingItemsEmit_fst_eq_runRingItems_aux n rewindAt rest _ _
  | .sym (.reference len dist) :: rest, r, emitted => by
      simp only [runRingItemsEmit, runRingItems]
      split
      · rfl
      · exact runRingItemsEmit_fst_eq_runRingItems_aux n rewindAt rest _ _
  | .stored bs :: rest, r, emitted => by
      simp only [runRingItemsEmit, runRingItems]
      exact runRingItemsEmit_fst_eq_runRingItems_aux n rewindAt rest _ _

/-- The final ring state returned by `runRingItemsEmit` agrees identically with `runRingItems`. -/
theorem runRingItemsEmit_fst_eq_runRingItems {α : Type} [Inhabited α]
    (n rewindAt : Nat) (items : List (RingItem α)) (r : List α) :
    (runRingItemsEmit n rewindAt items r []).map Prod.fst =
      runRingItems n rewindAt items r :=
  runRingItemsEmit_fst_eq_runRingItems_aux n rewindAt items r []

private theorem resolve_literals_append' {α : Type} [Inhabited α] :
    ∀ (bs : List α) (rest : List (Sym α)) (acc : List α),
      resolve (bs.map Sym.literal ++ rest) acc = resolve rest (acc ++ bs)
  | [], rest, acc => by simp
  | b :: bs, rest, acc => by
      simp only [List.map_cons, List.cons_append, resolve]
      rw [resolve_literals_append' bs rest (acc ++ [b])]
      simp [List.append_assoc]

private theorem runRingItemsEmit_sync_eq_resolve_aux {α : Type} [Inhabited α]
    (n rewindAt : Nat) (hn : n ≤ rewindAt) :
    ∀ (items : List (RingItem α)) (r hist emitted : List α),
      RingSync n r hist →
      RingItem.distsWithin n items →
      match resolve (RingItem.toSyms items) hist with
      | some out => ∃ r' seg,
          runRingItemsEmit n rewindAt items r emitted = some (r', emitted ++ seg) ∧
          out = hist ++ seg ∧
          RingSync n r' out
      | none =>
          runRingItemsEmit n rewindAt items r emitted = none
  | [], r, hist, emitted, hs, _ =>
      ⟨r, [], by simp [runRingItemsEmit], by simp, hs⟩
  | .sym .endOfBlock :: _, r, hist, emitted, hs, _ =>
      ⟨r, [], by simp [runRingItemsEmit], by simp, hs⟩
  | .sym (.literal b) :: rest, r, hist, emitted, hs, hdist => by
      simp only [RingItem.toSyms, resolve, runRingItemsEmit]
      have hsync' : RingSync n (rewindIfFull n rewindAt r ++ [b]) (hist ++ [b]) :=
        (hs.rewindIfFull hn).append [b]
      have hrest : RingItem.distsWithin n rest := fun l d hm =>
        hdist l d (List.mem_cons_of_mem _ hm)
      have ih := runRingItemsEmit_sync_eq_resolve_aux n rewindAt hn rest
        (rewindIfFull n rewindAt r ++ [b]) (hist ++ [b]) (emitted ++ [b]) hsync' hrest
      cases hres : resolve (RingItem.toSyms rest) (hist ++ [b]) with
      | none => simpa [hres] using ih
      | some out =>
          simp only [hres] at ih
          obtain ⟨r', seg, hrun, hout, hsync_out⟩ := ih
          exact ⟨r', [b] ++ seg, by simpa [List.append_assoc] using hrun,
            by simpa [List.append_assoc] using hout, hsync_out⟩
  | .sym (.reference len dist) :: rest, r, hist, emitted, hs, hdist => by
      simp only [RingItem.toSyms, runRingItemsEmit]
      have hdle : dist ≤ n := hdist len dist List.mem_cons_self
      have hrew_sync : RingSync n (rewindIfFull n rewindAt r) hist := hs.rewindIfFull hn
      have hcond := hrew_sync.ref_invalid_eq hdle
      by_cases hbad : (dist == 0 || dist > hist.length) = true
      · have hbad_r : (dist == 0 || dist > (rewindIfFull n rewindAt r).length) = true :=
          hcond.trans hbad
        simp only [resolve, hbad, hbad_r, ↓reduceIte]
      · have hok_h : (dist == 0 || dist > hist.length) = false :=
          Bool.eq_false_iff.mpr hbad
        have hok_r : (dist == 0 || dist > (rewindIfFull n rewindAt r).length) = false :=
          hcond.trans hok_h
        simp only [resolve, hok_h, hok_r, Bool.false_eq_true, ↓reduceIte]
        have hcopy := hrew_sync.copied_eq (len := len) hdle
        rw [hcopy]
        have hsync' : RingSync n (rewindIfFull n rewindAt r ++
              List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!)
            (hist ++ List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) :=
          hrew_sync.append _
        have hrest : RingItem.distsWithin n rest := fun l d hm =>
          hdist l d (List.mem_cons_of_mem _ hm)
        have ih := runRingItemsEmit_sync_eq_resolve_aux n rewindAt hn rest
          (rewindIfFull n rewindAt r ++
            List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!)
          (hist ++ List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!)
          (emitted ++ List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!)
          hsync' hrest
        cases hres : resolve (RingItem.toSyms rest)
            (hist ++ List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) with
        | none =>
            simp only [hres] at ih
            exact ih
        | some out =>
            simp only [hres] at ih
            obtain ⟨r', seg, hrun, hout, hsync_out⟩ := ih
            exact ⟨r',
              (List.ofFn fun (i : Fin len) => hist[hist.length - dist + i.val % dist]!) ++ seg,
              by rw [List.append_assoc] at hrun; exact hrun,
              by rw [List.append_assoc] at hout; exact hout,
              hsync_out⟩
  | .stored bs :: rest, r, hist, emitted, hs, hdist => by
      simp only [RingItem.toSyms, runRingItemsEmit]
      rw [resolve_literals_append']
      have hsync' : RingSync n (pushStoredRing n rewindAt r bs) (hist ++ bs) :=
        hs.pushStoredRing bs
      have hrest : RingItem.distsWithin n rest := fun l d hm =>
        hdist l d (List.mem_append_right _ hm)
      have ih := runRingItemsEmit_sync_eq_resolve_aux n rewindAt hn rest
        (pushStoredRing n rewindAt r bs) (hist ++ bs) (emitted ++ bs) hsync' hrest
      cases hres : resolve (RingItem.toSyms rest) (hist ++ bs) with
      | none => simpa [hres] using ih
      | some out =>
          simp only [hres] at ih
          obtain ⟨r', seg, hrun, hout, hsync_out⟩ := ih
          exact ⟨r', bs ++ seg, by simpa [List.append_assoc] using hrun,
            by simpa [List.append_assoc] using hout, hsync_out⟩

/-- **Main `runRingItemsEmit` Synchronization Theorem.**
    For any `n ≤ rewindAt`, synchronized state `RingSync n r hist`, and distances within `n`,
    `runRingItemsEmit` emits the exact newly resolved segment `seg` and preserves `RingSync`. -/
theorem runRingItemsEmit_sync_eq_resolve {α : Type} [Inhabited α] (n rewindAt : Nat)
    (hn : n ≤ rewindAt) (items : List (RingItem α)) (r hist : List α)
    (hsync : RingSync n r hist) (hdist : RingItem.distsWithin n items) :
    match resolve (RingItem.toSyms items) hist with
    | some out => ∃ r' seg,
        runRingItemsEmit n rewindAt items r [] = some (r', seg) ∧
        out = hist ++ seg ∧
        RingSync n r' out
    | none =>
        runRingItemsEmit n rewindAt items r [] = none := by
  simpa using runRingItemsEmit_sync_eq_resolve_aux n rewindAt hn items r hist [] hsync hdist

/-- Capacity bound for `runRingItemsEmit`: the active ring length never exceeds
    `max r.length (rewindAt + max maxStepLen n)` even with arbitrary-length stored blocks. -/
theorem runRingItemsEmit_length_bound {α : Type} [Inhabited α]
    (n rewindAt maxStepLen : Nat) (hn : n ≤ rewindAt) (hmax : 1 ≤ maxStepLen) :
    ∀ (items : List (RingItem α)) (r emitted r' seg : List α),
      (∀ len dist, RingItem.sym (.reference len dist) ∈ items → len ≤ maxStepLen) →
      runRingItemsEmit n rewindAt items r emitted = some (r', seg) →
      r'.length ≤ max r.length (rewindAt + max maxStepLen n)
  | [], _, _, _, _, _, hrun => by
      simp only [runRingItemsEmit, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨rfl, _⟩ := hrun
      exact Nat.le_max_left _ _
  | .sym .endOfBlock :: _, _, _, _, _, _, hrun => by
      simp only [runRingItemsEmit, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨rfl, _⟩ := hrun
      exact Nat.le_max_left _ _
  | .sym (.literal b) :: rest, r, emitted, r', seg, hstep, hrun => by
      simp only [runRingItemsEmit] at hrun
      have hrew := rewindIfFull_length_le n rewindAt hn r
      have hih := runRingItemsEmit_length_bound n rewindAt maxStepLen hn hmax rest
        (rewindIfFull n rewindAt r ++ [b]) (emitted ++ [b]) r' seg
        (fun l d hm => hstep l d (List.mem_cons_of_mem _ hm)) hrun
      rw [List.length_append, List.length_singleton] at hih
      omega
  | .sym (.reference len dist) :: rest, r, emitted, r', seg, hstep, hrun => by
      simp only [runRingItemsEmit] at hrun
      split at hrun
      · contradiction
      · have hlen : len ≤ maxStepLen := hstep len dist List.mem_cons_self
        have hrew := rewindIfFull_length_le n rewindAt hn r
        have hih := runRingItemsEmit_length_bound n rewindAt maxStepLen hn hmax rest
          (rewindIfFull n rewindAt r ++ List.ofFn fun (i : Fin len) =>
            (rewindIfFull n rewindAt r)[(rewindIfFull n rewindAt r).length - dist + i.val % dist]!)
          _ r' seg
          (fun l d hm => hstep l d (List.mem_cons_of_mem _ hm)) hrun
        rw [List.length_append, List.length_ofFn] at hih
        omega
  | .stored bs :: rest, r, emitted, r', seg, hstep, hrun => by
      simp only [runRingItemsEmit] at hrun
      have hps := pushStoredRing_length_le n rewindAt hn r bs
      have hih := runRingItemsEmit_length_bound n rewindAt maxStepLen hn hmax rest
        (pushStoredRing n rewindAt r bs) (emitted ++ bs) r' seg
        (fun l d hm => hstep l d (List.mem_cons_of_mem _ hm)) hrun
      omega

/-! ## 5. `replayTokensOnRing` padding invariance, bounds, and soundness -/

/-- Distance bound predicate on a split-lane `TokenCmd` list. -/
def cmdsDistsWithin (n : Nat) (cmds : List TokenCmd) : Prop :=
  ∀ k len dist, .matchCmd k len dist ∈ cmds → dist ≤ n

private theorem flushLits_only_litOnly (m : Nat) :
    ∀ c ∈ (flushLits m).1, ∃ j, c = .litOnly j := by
  induction m using Nat.strongRecOn with
  | ind m ih =>
      cases m with
      | zero => simp [flushLits]
      | succ t =>
          unfold flushLits
          by_cases hle : t + 1 ≤ maxLitRun
          · simp [hle]
          · simp only [hle, ↓reduceIte]
            have hpos : 0 < min (t + 1) maxLitOnly := by dsimp [maxLitOnly]; omega
            intro c' hc'
            rcases List.mem_cons.mp hc' with rfl | hm'
            · exact ⟨_, rfl⟩
            · exact ih (t + 1 - min (t + 1) maxLitOnly) (by omega) c' hm'

private theorem encodeSymbolsAux_cmdsDistsWithin {n : Nat} :
    ∀ (pending : List UInt8) (syms : List LZ77Symbol),
      distsWithinLZ77 n syms →
      cmdsDistsWithin n (encodeSymbolsAux pending syms).2
  | pending, [], _ => by
      intro k len dist hmem
      simp only [encodeSymbolsAux, flushAllLits] at hmem
      rcases h : flushLits pending.length with ⟨cmds, rem⟩
      rw [h] at hmem
      have honly := flushLits_only_litOnly pending.length
      rw [h] at honly; dsimp only at honly
      by_cases hrem : rem = 0
      · subst hrem; simp at hmem
        obtain ⟨m, hm⟩ := honly _ hmem; cases hm
      · rw [beq_eq_false_iff_ne.mpr hrem] at hmem
        simp only [Bool.false_eq_true, ↓reduceIte, List.mem_append, List.mem_singleton] at hmem
        rcases hmem with h1 | h2
        · obtain ⟨m, hm⟩ := honly _ h1; cases hm
        · cases h2
  | pending, .endOfBlock :: _, _ =>
      encodeSymbolsAux_cmdsDistsWithin pending [] (fun _ _ h => by simp at h)
  | pending, .literal b :: rest, hdist =>
      encodeSymbolsAux_cmdsDistsWithin (pending ++ [b]) rest
        (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))
  | pending, .reference len dist :: rest, hdist => by
      simp only [encodeSymbolsAux]
      rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
      rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
      have honly := flushLits_only_litOnly pending.length
      rw [hfl] at honly; dsimp only at honly
      have htail := encodeSymbolsAux_cmdsDistsWithin [] rest
        (fun l d hm => hdist l d (List.mem_cons_of_mem _ hm))
      rw [henc] at htail
      intro k l' d' hc
      simp only [List.mem_append, List.mem_singleton] at hc
      rcases hc with (h1 | h2) | h3
      · obtain ⟨j, hj⟩ := honly _ h1; cases hj
      · cases h2; exact hdist len dist List.mem_cons_self
      · exact htail k l' d' h3

theorem encodeSymbols_cmdsDistsWithin {n : Nat} {syms : List LZ77Symbol}
    (hdist : distsWithinLZ77 n syms) :
    cmdsDistsWithin n (encodeSymbols syms).2 :=
  encodeSymbolsAux_cmdsDistsWithin [] syms hdist

/-- Trailing literal bytes beyond `totalLitNeed cmds` do not affect `replayTokensOnRing`. -/
theorem replayTokensOnRing_append_pad (n rewindAt : Nat)
    (lits pad : List UInt8) (cmds : List TokenCmd) (ring emitted : List UInt8)
    (h : totalLitNeed cmds ≤ lits.length) :
    replayTokensOnRing n rewindAt (lits ++ pad) cmds ring emitted =
      replayTokensOnRing n rewindAt lits cmds ring emitted := by
  induction cmds generalizing lits ring emitted with
  | nil => rfl
  | cons c rest ih =>
      cases c with
      | litOnly k =>
          simp only [totalLitNeed, TokenCmd.litCount] at h
          have hnot1 : ¬ (lits ++ pad).length < k := by rw [List.length_append]; omega
          have hnot2 : ¬ lits.length < k := by omega
          simp only [replayTokensOnRing, hnot1, hnot2, ↓reduceIte]
          rw [List.drop_append_of_le_length (by omega),
              List.take_append_of_le_length (by omega)]
          exact ih (lits.drop k) _ _ (by rw [List.length_drop]; omega)
      | matchCmd k len dist =>
          simp only [totalLitNeed, TokenCmd.litCount] at h
          have hnot1 : ¬ (lits ++ pad).length < k := by rw [List.length_append]; omega
          have hnot2 : ¬ lits.length < k := by omega
          simp only [replayTokensOnRing, hnot1, hnot2, ↓reduceIte]
          rw [List.drop_append_of_le_length (by omega),
              List.take_append_of_le_length (by omega)]
          split
          · rfl
          · exact ih (lits.drop k) _ _ (by rw [List.length_drop]; omega)

/-- Appending the 8-byte zero-padding trailer does not affect `replayTokensOnRing`. -/
theorem replayTokensOnRing_zero_pad_invariance (n rewindAt : Nat)
    (lits : List UInt8) (cmds : List TokenCmd) (ring emitted : List UInt8)
    (h : totalLitNeed cmds ≤ lits.length) :
    replayTokensOnRing n rewindAt (lits ++ List.replicate 8 0) cmds ring emitted =
      replayTokensOnRing n rewindAt lits cmds ring emitted :=
  replayTokensOnRing_append_pad n rewindAt lits (List.replicate 8 0) cmds ring emitted h

/-- Capacity bound for `replayTokensOnRing`: ring length never exceeds
    `max ring.length (rewindAt + max maxStepLen n)` even for `0x7FFFFF`-byte `.litOnly` runs. -/
theorem replayTokensOnRing_length_bound (n rewindAt maxStepLen : Nat)
    (hn : n ≤ rewindAt) (hmax : 1 ≤ maxStepLen) :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (ring emitted ring' seg : List UInt8),
      (∀ k len dist, .matchCmd k len dist ∈ cmds → len ≤ maxStepLen) →
      replayTokensOnRing n rewindAt lits cmds ring emitted = some (ring', seg) →
      ring'.length ≤ max ring.length (rewindAt + max maxStepLen n)
  | _, [], _, _, _, _, _, hrun => by
      simp only [replayTokensOnRing, Option.some.injEq, Prod.mk.injEq] at hrun
      obtain ⟨rfl, _⟩ := hrun
      exact Nat.le_max_left _ _
  | lits, .litOnly k :: rest, ring, emitted, ring', seg, hstep, hrun => by
      simp only [replayTokensOnRing] at hrun
      split at hrun
      · contradiction
      · have hps := pushStoredRing_length_le n rewindAt hn ring (lits.take k)
        have hih := replayTokensOnRing_length_bound n rewindAt maxStepLen hn hmax
          (lits.drop k) rest (pushStoredRing n rewindAt ring (lits.take k))
          (emitted ++ lits.take k) ring' seg
          (fun k' l d hm => hstep k' l d (List.mem_cons_of_mem _ hm)) hrun
        omega
  | lits, .matchCmd k len dist :: rest, ring, emitted, ring', seg, hstep, hrun => by
      simp only [replayTokensOnRing] at hrun
      split at hrun
      · contradiction
      · split at hrun
        · contradiction
        · have hlen : len ≤ maxStepLen := hstep k len dist List.mem_cons_self
          have hrew := rewindIfFull_length_le n rewindAt hn
            (pushStoredRing n rewindAt ring (lits.take k))
          have hih := replayTokensOnRing_length_bound n rewindAt maxStepLen hn hmax
            (lits.drop k) rest _ _ ring' seg
            (fun k' l d hm => hstep k' l d (List.mem_cons_of_mem _ hm)) hrun
          rw [List.length_append, List.length_ofFn] at hih
          omega

private theorem replayTokensOnRing_sync_eq_replayTokens_aux (n rewindAt : Nat)
    (hn : n ≤ rewindAt) :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (ring hist emitted : List UInt8),
      RingSync n ring hist →
      cmdsDistsWithin n cmds →
      match replayTokens lits cmds hist with
      | some out => ∃ ring' seg,
          replayTokensOnRing n rewindAt lits cmds ring emitted = some (ring', emitted ++ seg) ∧
          out = hist ++ seg ∧
          RingSync n ring' out
      | none =>
          replayTokensOnRing n rewindAt lits cmds ring emitted = none
  | _, [], ring, hist, emitted, hs, _ =>
      ⟨ring, [], by simp [replayTokensOnRing], by simp, hs⟩
  | lits, .litOnly k :: rest, ring, hist, emitted, hs, hdist => by
      change match replayTokensSym lits (.litOnly k :: rest) hist with
        | some out => _ | none => _
      simp only [replayTokensSym, replayTokensOnRing]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        have hsync' : RingSync n (pushStoredRing n rewindAt ring (lits.take k))
            (hist ++ lits.take k) :=
          hs.pushStoredRing (lits.take k)
        have hrest : cmdsDistsWithin n rest := fun k' l d hm =>
          hdist k' l d (List.mem_cons_of_mem _ hm)
        have ih := replayTokensOnRing_sync_eq_replayTokens_aux n rewindAt hn
          (lits.drop k) rest (pushStoredRing n rewindAt ring (lits.take k))
          (hist ++ lits.take k) (emitted ++ lits.take k) hsync' hrest
        change match replayTokensSym (lits.drop k) rest (hist ++ lits.take k) with
          | some out => _ | none => _ at ih
        cases hres : replayTokensSym (lits.drop k) rest (hist ++ lits.take k) with
        | none => simpa [hres] using ih
        | some out =>
            simp only [hres] at ih
            obtain ⟨ring', seg, hrun, hout, hsync_out⟩ := ih
            exact ⟨ring', lits.take k ++ seg, by simpa [List.append_assoc] using hrun,
              by simpa [List.append_assoc] using hout, hsync_out⟩
  | lits, .matchCmd k len dist :: rest, ring, hist, emitted, hs, hdist => by
      change match replayTokensSym lits (.matchCmd k len dist :: rest) hist with
        | some out => _ | none => _
      simp only [replayTokensSym, replayTokensOnRing]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        have hdle : dist ≤ n := hdist k len dist List.mem_cons_self
        let r1 := pushStoredRing n rewindAt ring (lits.take k)
        let r2 := rewindIfFull n rewindAt r1
        let h1 := hist ++ lits.take k
        have hs2 : RingSync n r2 h1 := (hs.pushStoredRing (lits.take k)).rewindIfFull hn
        have hcond := hs2.ref_invalid_eq hdle
        by_cases hbad : (dist == 0 || dist > h1.length) = true
        · have hbad_r : (dist == 0 || dist > r2.length) = true := hcond.trans hbad
          rw [hbad, hbad_r]
          simp
        · have hok_h : (dist == 0 || dist > h1.length) = false :=
            Bool.eq_false_iff.mpr hbad
          have hok_r : (dist == 0 || dist > r2.length) = false := hcond.trans hok_h
          have hcopy := hs2.copied_eq (len := len) hdle
          have hsync' : RingSync n (r2 ++
                List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!)
              (h1 ++ List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!) :=
            hs2.append _
          have hrest : cmdsDistsWithin n rest := fun k' l d hm =>
            hdist k' l d (List.mem_cons_of_mem _ hm)
          have ih := replayTokensOnRing_sync_eq_replayTokens_aux n rewindAt hn
            (lits.drop k) rest
            (r2 ++ List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!)
            (h1 ++ List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!)
            (emitted ++ lits.take k ++
              List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!)
            hsync' hrest
          rw [hok_h, hok_r]
          simp only [Bool.false_eq_true, ↓reduceIte]
          rw [hcopy]
          cases hres : replayTokens (lits.drop k) rest
              (h1 ++ List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!) with
          | none =>
              simp only [hres] at ih
              rw [show replayTokensSym (lits.drop k) rest _ =
                    replayTokens (lits.drop k) rest _ from rfl, hres]
              exact ih
          | some out =>
              simp only [hres] at ih
              rw [show replayTokensSym (lits.drop k) rest _ =
                    replayTokens (lits.drop k) rest _ from rfl, hres]
              obtain ⟨ring', seg, hrun, hout, hsync_out⟩ := ih
              refine ⟨ring', lits.take k ++
                (List.ofFn fun (i : Fin len) => h1[h1.length - dist + i.val % dist]!) ++ seg,
                ?_, ?_, hsync_out⟩
              · simp only [List.append_assoc] at hrun ⊢; exact hrun
              · simp only [h1, List.append_assoc] at hout ⊢; exact hout

/-- **Main `replayTokensOnRing` Synchronization Theorem against `resolveLZ77`.** -/
theorem replayTokensOnRing_sync_eq_resolveLZ77 (n rewindAt : Nat) (hn : n ≤ rewindAt)
    (c : List LZ77Symbol) (ring hist : List UInt8)
    (hsync : RingSync n ring hist) (hdist : distsWithinLZ77 n c) :
    let (lits, cmds) := encodeSymbols c
    match resolveLZ77 c hist with
    | some out => ∃ ring' seg,
        replayTokensOnRing n rewindAt (lits ++ List.replicate 8 0) cmds ring [] =
          some (ring', seg) ∧
        out = hist ++ seg ∧
        RingSync n ring' out
    | none =>
        replayTokensOnRing n rewindAt (lits ++ List.replicate 8 0) cmds ring [] = none := by
  have hneed : totalLitNeed (encodeSymbols c).2 = (encodeSymbols c).1.length :=
    encodeSymbols_exact_litNeed c
  have hcd : cmdsDistsWithin n (encodeSymbols c).2 := encodeSymbols_cmdsDistsWithin hdist
  have hrt : replayTokens (encodeSymbols c).1 (encodeSymbols c).2 hist = resolveLZ77 c hist :=
    replayTokens_encodeSymbols c hist
  have hpad := replayTokensOnRing_zero_pad_invariance n rewindAt
    (encodeSymbols c).1 (encodeSymbols c).2 ring [] (Nat.le_of_eq hneed)
  have hrel := replayTokensOnRing_sync_eq_replayTokens_aux n rewindAt hn
    (encodeSymbols c).1 (encodeSymbols c).2 ring hist [] hsync hcd
  rw [hrt] at hrel
  dsimp only
  rw [hpad]
  simpa using hrel

/-! ## 6. Single-chunk and multi-block bounded-ring theorems -/

private theorem extractStoredBytes_spec :
    ∀ (syms : List LZ77Symbol) (bs : List UInt8),
      extractStoredBytes syms = some bs → syms = bs.map LZ77Symbol.literal
  | [], _, h => by simp [extractStoredBytes] at h; subst h; rfl
  | .literal b :: rest, bs, h => by
      simp only [extractStoredBytes] at h
      cases hrec : extractStoredBytes rest with
      | none => simp [hrec] at h
      | some bs' =>
          simp [hrec] at h
          subst h
          exact congrArg (LZ77Symbol.literal b :: ·) (extractStoredBytes_spec rest bs' hrec)
  | .reference _ _ :: _, _, h => by simp [extractStoredBytes] at h
  | .endOfBlock :: _, _, h => by simp [extractStoredBytes] at h

theorem blockToRingItems_toSyms (bt : BlockType) (syms : List LZ77Symbol) :
    RingItem.toSyms (blockToRingItems bt syms) = syms.map ofLZ77 := by
  have hmap : ∀ (ss : List LZ77Symbol),
      RingItem.toSyms (ss.map fun s => RingItem.sym (ofLZ77 s)) = ss.map ofLZ77 := by
    intro ss
    induction ss with
    | nil => rfl
    | cons _ _ ih => simp [RingItem.toSyms, ih]
  cases bt with
  | fixed | dynamic => exact hmap syms
  | stored =>
      simp only [blockToRingItems]
      cases hex : extractStoredBytes syms with
      | none => exact hmap syms
      | some bs =>
          have hsyms := extractStoredBytes_spec syms bs hex
          subst hsyms
          simp [RingItem.toSyms, List.map_map, Function.comp_def, ofLZ77]

theorem blockToRingItems_distsWithin {n : Nat} (bt : BlockType) {syms : List LZ77Symbol}
    (hdist : distsWithinLZ77 n syms) :
    RingItem.distsWithin n (blockToRingItems bt syms) := by
  unfold RingItem.distsWithin
  rw [blockToRingItems_toSyms]
  exact distsWithin_map_ofLZ77 hdist

/-- **Single-chunk split-lane token replay theorem (reusable by `EndToEnd.lean`).** -/
theorem replayTokensOnRing_chunk_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt)
    (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat) (c : List LZ77Symbol)
    (hsync : RingSync window ring hist)
    (hdist : distsWithinLZ77 window c)
    (hcrc : crc = crc32 hist) (hsz : sz = isize hist) :
    let (lits, cmds) := encodeSymbols c
    match resolveLZ77 c hist with
    | some out => ∃ ring' seg,
        replayTokensOnRing window rewindAt (lits ++ List.replicate 8 0) cmds ring [] =
          some (ring', seg) ∧
        out = hist ++ seg ∧
        RingSync window ring' out ∧
        crcCombine crc (crc32 seg) seg.length = crc32 out ∧
        (sz + seg.length) % isizeMod = isize out
    | none =>
        replayTokensOnRing window rewindAt (lits ++ List.replicate 8 0) cmds ring [] = none := by
  have hrel := replayTokensOnRing_sync_eq_resolveLZ77 window rewindAt hrew c ring hist hsync hdist
  cases hres : resolveLZ77 c hist with
  | none => simpa [hres] using hrel
  | some out =>
      simp only [hres] at hrel
      obtain ⟨ring', seg, hrun, hout, hsync'⟩ := hrel
      refine ⟨ring', seg, hrun, hout, hsync', ?_, ?_⟩
      · rw [hcrc, hout, crc32_combine_eq_append]
      · rw [hsz, hout, isize, isize, List.length_append, Nat.mod_add_mod]

/-- **Single-chunk theorem for any block type (`.stored`, `.fixed`, `.dynamic`).** -/
theorem replayChunkOnBoundedRing_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt)
    (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat)
    (bt : BlockType) (c : List LZ77Symbol)
    (hsync : RingSync window ring hist)
    (hdist : distsWithinLZ77 window c)
    (hcrc : crc = crc32 hist) (hsz : sz = isize hist) :
    match resolveLZ77 c hist with
    | some out => ∃ ring' seg,
        replayChunkOnBoundedRing rewindAt ring crc sz bt c =
          some (ring', seg, crc32 out, isize out) ∧
        out = hist ++ seg ∧
        RingSync window ring' out
    | none =>
        replayChunkOnBoundedRing rewindAt ring crc sz bt c = none := by
  cases bt with
  | stored =>
      simp only [replayChunkOnBoundedRing]
      have hrel := runRingItemsEmit_sync_eq_resolve window rewindAt hrew
        (blockToRingItems .stored c) ring hist hsync (blockToRingItems_distsWithin .stored hdist)
      rw [blockToRingItems_toSyms, resolve_byte] at hrel
      cases hres : resolveLZ77 c hist with
      | none =>
          simp only [hres] at hrel
          simp [hrel]
      | some out =>
          simp only [hres] at hrel
          obtain ⟨ring', seg, hrun, hout, hsync'⟩ := hrel
          refine ⟨ring', seg, ?_, hout, hsync'⟩
          rw [hrun]
          simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, true_and]
          exact ⟨by rw [hcrc, hout, crc32_combine_eq_append],
            by rw [hsz, hout, isize, isize, List.length_append, Nat.mod_add_mod]⟩
  | fixed | dynamic =>
      simp only [replayChunkOnBoundedRing]
      have hrel := replayTokensOnRing_chunk_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz c hsync hdist hcrc hsz
      cases hres : resolveLZ77 c hist with
      | none =>
          simp only [hres] at hrel
          simp only [hrel, Option.map_none]
      | some out =>
          simp only [hres] at hrel
          obtain ⟨ring', seg, hrun, hout, hsync', hcrc', hsz'⟩ := hrel
          refine ⟨ring', seg, ?_, hout, hsync'⟩
          rw [hrun]
          simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, true_and]
          exact ⟨hcrc', hsz'⟩

private theorem replayBlocksOnBoundedRingGo_eq_resolveLZ77 (rewindAt : Nat)
    (hrew : window ≤ rewindAt) :
    ∀ (blocks : List (BlockType × List LZ77Symbol))
      (ring hist : List UInt8) (crc : BitVec 32) (sz : Nat),
      RingSync window ring hist →
      crc = crc32 hist →
      sz = isize hist →
      (∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock) →
      (∀ p ∈ blocks, distsWithinLZ77 window p.2) →
      replayBlocksOnBoundedRingGo rewindAt ring crc sz blocks =
        match resolveLZ77 (blocks.map Prod.snd).flatten hist with
        | some out => some (out.drop hist.length, crc32 out, isize out)
        | none => none
  | [], ring, hist, crc, sz, _, hcrc, hsz, _, _ => by
      simp [replayBlocksOnBoundedRingGo, hcrc, hsz]
  | (bt, c) :: rest, ring, hist, crc, sz, hsync, hcrc, hsz, heob, hdist => by
      have heob_c : ∀ s ∈ c, s ≠ .endOfBlock := heob (bt, c) List.mem_cons_self
      have hdist_c : distsWithinLZ77 window c := hdist (bt, c) List.mem_cons_self
      have hstep := replayChunkOnBoundedRing_eq_resolveLZ77 rewindAt hrew
        ring hist crc sz bt c hsync hdist_c hcrc hsz
      simp only [List.map_cons, List.flatten_cons, replayBlocksOnBoundedRingGo]
      rw [resolveLZ77_append_eobFree c (rest.map Prod.snd).flatten hist heob_c]
      cases hc : resolveLZ77 c hist with
      | none =>
          simp only [hc] at hstep
          simp [hstep]
      | some mid =>
          simp only [hc] at hstep
          obtain ⟨ring', seg, hchunk, hmid, hsync'⟩ := hstep
          rw [hchunk]
          simp only [Option.bind_some]
          have hih := replayBlocksOnBoundedRingGo_eq_resolveLZ77 rewindAt hrew
            rest ring' mid (crc32 mid) (isize mid) hsync' rfl rfl
            (fun p hp => heob p (List.mem_cons_of_mem _ hp))
            (fun p hp => hdist p (List.mem_cons_of_mem _ hp))
          rw [hih]
          cases htail : resolveLZ77 (rest.map Prod.snd).flatten mid with
          | none => simp
          | some out =>
              simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq, and_true]
              have ⟨hlen, hpref⟩ := resolveLZ77_prefix (rest.map Prod.snd).flatten mid out htail
              rw [hmid] at hlen hpref ⊢
              have hdrop_mid : out.drop hist.length = seg ++ out.drop (hist ++ seg).length := by
                have hsplit : (hist ++ seg) ++ out.drop (hist ++ seg).length = out := by
                  conv_lhs => arg 1; rw [← hpref]
                  exact List.take_append_drop _ out
                conv_lhs => rw [← hsplit]
                rw [List.append_assoc, List.drop_left]
              exact hdrop_mid.symm

/-- **Main Multi-Block Bounded-Ring Replay Theorem.**
    For any `rewindAt ≥ window` and any sequence of `endOfBlock`-free blocks whose match
    distances stay within `window`, `replayBlocksOnBoundedRing` (carrying only the bounded
    ring state `ring`, `crc`, and `sz`) produces the exact output bytes, `crc32`, and `isize`
    of `resolveLZ77` on the flattened symbol stream. -/
theorem replayBlocksOnBoundedRing_eq_resolveLZ77 (rewindAt : Nat) (hrew : window ≤ rewindAt)
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    replayBlocksOnBoundedRing rewindAt blocks =
      (resolveLZ77 (blocks.map Prod.snd).flatten []).map fun out =>
        (out, crc32 out, isize out) := by
  unfold replayBlocksOnBoundedRing
  rw [replayBlocksOnBoundedRingGo_eq_resolveLZ77 rewindAt hrew blocks [] [] 0#32 0
    (RingSync.nil window) crc32_nil.symm rfl heob hdist]
  cases resolveLZ77 (blocks.map Prod.snd).flatten [] <;> simp

/-- Wave 3 instantiation at `w3RewindAt = 97982`. -/
theorem replayBlocksOnBoundedRing_w3_eq_resolveLZ77
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    replayBlocksOnBoundedRing w3RewindAt blocks =
      (resolveLZ77 (blocks.map Prod.snd).flatten []).map fun out =>
        (out, crc32 out, isize out) :=
  replayBlocksOnBoundedRing_eq_resolveLZ77 w3RewindAt (by decide) blocks heob hdist

/-- Wave 5 high-throughput instantiation at `w5HTRewindAt = 196286`. -/
theorem replayBlocksOnBoundedRing_w5ht_eq_resolveLZ77
    (blocks : List (BlockType × List LZ77Symbol))
    (heob : ∀ p ∈ blocks, ∀ s ∈ p.2, s ≠ .endOfBlock)
    (hdist : ∀ p ∈ blocks, distsWithinLZ77 window p.2) :
    replayBlocksOnBoundedRing w5HTRewindAt blocks =
      (resolveLZ77 (blocks.map Prod.snd).flatten []).map fun out =>
        (out, crc32 out, isize out) :=
  replayBlocksOnBoundedRing_eq_resolveLZ77 w5HTRewindAt (by decide) blocks heob hdist

end Upigz.RingReplay

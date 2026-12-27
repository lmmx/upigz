import Upigz.Composition
import Upigz.Huffman
import Upigz.BitDecoder

/-!
# Bit-Level Boundary Discovery, Bounded Retry, Suffix Independence, and Counterexamples

Extends `Upigz.Composition`, `Upigz.Huffman`, and `Upigz.BitDecoder` with:

* **Concrete bit-level discovery probes** (`prefilterDynamicBits`, `probeStoredBlock`) and
  soundness lemmas connecting them to `decodeDeflateBlockStep`.
* **Bounded retry & deterministic exact fallback** (`runWithBoundedRetry`,
  `runWithBoundedRetryPartitions`) with `runWithBoundedRetry_retries_le`,
  `runWithBoundedRetry_eq_decodeUntilStop`, `runWithBoundedRetry_sound`,
  `runWithBoundedRetryPartitions_flatten`, `runWithBoundedRetry_eq_decodeDeflateStream`,
  and `runWithBoundedRetry_none_iff`.
* **Bit-level suffix independence & exact next-bit cursor** (`bitEqFrom`,
  `decodeDeflateBlockStep_suffix_only`, `decodeUntilStop_suffix_only`,
  `genuine_start_exact_cursor`).
* **Explicit counterexamples** showing heuristic discovery is neither complete
  (`prefilter_not_complete_counterexample`) nor false-positive-free
  (`prefilter_false_positive_counterexample`), and that `maxRetries` caps retry work while
  falling back cleanly to exact decoding (`retry_cap_exhaustion_counterexample`).

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.BoundaryDiscovery

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.Huffman
open Upigz.BitDecoder

/-! ## 1. Concrete bit-level discovery probes -/

/-- Speculative prefilter for a non-final RFC 1951 dynamic Huffman block header (`BTYPE = 10`):
    checks `BFINAL = 0`, `BTYPE = 2`, `HLIT ≤ 29` (`hlit ≤ 286`), `HDIST ≤ 29` (`hdist ≤ 30`),
    reads `hclen = hclenRaw + 4` 3-bit precode lengths via `readPrecodeLens`, and checks that the
    precode table is Kraft-complete (`kraftCheck preLens 7 == some 0`). -/
def prefilterDynamicBits (bs : List UInt8) (bitPos : Nat) : Bool :=
  match readBit bs bitPos, readBitsLSB bs (bitPos + 1) 2 with
  | some false, some (2, p3) =>
      match readBitsLSB bs p3 5 with
      | none => false
      | some (hlitRaw, p1) =>
          match readBitsLSB bs p1 5 with
          | none => false
          | some (hdistRaw, p2) =>
              match readBitsLSB bs p2 4 with
              | none => false
              | some (hclenRaw, p4) =>
                  if hlitRaw ≤ 29 && hdistRaw ≤ 29 then
                    match readPrecodeLens bs p4 (hclenRaw + 4) with
                    | none => false
                    | some (_, preLens) => kraftCheck preLens 7 == some 0
                  else false
  | _, _ => false

/-- Speculative probe for a non-final RFC 1951 stored block (`BTYPE = 00`):
    checks `BFINAL = 0`, `BTYPE = 0`, byte-aligns `(bitPos + 3 + 7) / 8`, reads 16-bit LE
    `len` and `nlen`, and checks `len + nlen == 65535` and `bp + 4 + len ≤ bs.length`. -/
def probeStoredBlock (bs : List UInt8) (bitPos : Nat) : Bool :=
  match readBit bs bitPos, readBitsLSB bs (bitPos + 1) 2 with
  | some false, some (0, p3) =>
      let bp := (p3 + 7) / 8
      match readU16LE bs bp, readU16LE bs (bp + 2) with
      | some len, some nlen =>
          (len + nlen == 65535) && decide (bp + 4 + len ≤ bs.length)
      | _, _ => false
  | _, _ => false

/-- Every valid non-final stored block passes `probeStoredBlock`. -/
theorem probeStoredBlock_of_valid_stored {bs : List UInt8} {bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, false, .stored, syms)) :
    probeStoredBlock bs bitPos = true := by
  unfold decodeDeflateBlockStep at h
  cases hb : readBit bs bitPos with
  | none => simp [hb] at h
  | some bf =>
      cases ht : readBitsLSB bs (bitPos + 1) 2 with
      | none => simp [hb, ht] at h
      | some p =>
          obtain ⟨bt, p3⟩ := p
          match bt with
          | 0 =>
              simp only [hb, ht] at h
              cases hs : decodeStoredBlock bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨_, rfl, _, _⟩ := h
                  unfold probeStoredBlock
                  simp only [hb, ht]
                  unfold decodeStoredBlock at hs
                  dsimp only at hs ⊢
                  cases hlen : readU16LE bs ((p3 + 7) / 8) with
                  | none => simp [hlen] at hs
                  | some len =>
                      cases hnlen : readU16LE bs ((p3 + 7) / 8 + 2) with
                      | none => simp [hlen, hnlen] at hs
                      | some nlen =>
                          simp only [hlen, hnlen] at hs ⊢
                          by_cases hsum : len + nlen = 65535
                          · rw [ite_eq_left hsum] at hs
                            by_cases hbd : (p3 + 7) / 8 + 4 + len ≤ bs.length
                            · simp [hsum, hbd]
                            · rw [ite_eq_right hbd] at hs; cases hs
                          · rw [ite_eq_right hsum] at hs; cases hs
          | 1 => simp [hb, ht] at h
          | 2 => simp [hb, ht] at h
          | _ + 3 => simp [hb, ht] at h

/-- Every valid non-final dynamic Huffman block passes `prefilterDynamicBits`. -/
theorem prefilterDynamicBits_of_valid_dynamic {bs : List UInt8} {bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, false, .dynamic, syms)) :
    prefilterDynamicBits bs bitPos = true := by
  unfold decodeDeflateBlockStep at h
  cases hb : readBit bs bitPos with
  | none => simp [hb] at h
  | some bf =>
      cases ht : readBitsLSB bs (bitPos + 1) 2 with
      | none => simp [hb, ht] at h
      | some p =>
          obtain ⟨bt, p3⟩ := p
          match bt with
          | 0 => simp [hb, ht] at h
          | 1 => simp [hb, ht] at h
          | 2 =>
              simp only [hb, ht] at h
              cases hd : decodeDynamicBlock bs p3 with
              | none => simp [hd] at h
              | some r =>
                  simp only [hd, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨_, rfl, _, _⟩ := h
                  unfold prefilterDynamicBits
                  simp only [hb, ht]
                  unfold decodeDynamicBlock at hd
                  cases hh : decodeDynamicHeader bs p3 with
                  | none => simp [hh] at hd
                  | some q =>
                      unfold decodeDynamicHeader at hh
                      cases h1 : readBitsLSB bs p3 5 with
                      | none => simp [h1] at hh
                      | some q1 =>
                          obtain ⟨hlitRaw, p1⟩ := q1; simp only [h1] at hh ⊢
                          cases h2 : readBitsLSB bs p1 5 with
                          | none => simp [h2] at hh
                          | some q2 =>
                              obtain ⟨hdistRaw, p2⟩ := q2; simp only [h2] at hh ⊢
                              cases h3 : readBitsLSB bs p2 4 with
                              | none => simp [h3] at hh
                              | some q3 =>
                                  obtain ⟨hclenRaw, p4⟩ := q3; simp only [h3] at hh ⊢
                                  by_cases hbad : hlitRaw + 257 > 286 ∨ hdistRaw + 1 > 30
                                  · rw [ite_eq_left hbad] at hh; cases hh
                                  · rw [ite_eq_right hbad] at hh
                                    have hok : (decide (hlitRaw ≤ 29) && decide (hdistRaw ≤ 29)) = true := by
                                      simp only [Bool.and_eq_true, decide_eq_true_eq]; omega
                                    rw [ite_eq_left hok]
                                    cases hpre : readPrecodeLens bs p4 (hclenRaw + 4) with
                                    | none => simp [hpre] at hh
                                    | some q4 =>
                                        obtain ⟨pPre, preLens⟩ := q4
                                        simp only [hpre] at hh ⊢
                                        cases hpt : buildHuffTable .precode preLens with
                                        | none => simp [hpt] at hh
                                        | some _ =>
                                            unfold buildHuffTable at hpt
                                            split at hpt
                                            · rename_i hv
                                              unfold validateLens at hv
                                              simp only [Bool.and_eq_true] at hv
                                              exact hv.2
                                            · cases hpt
          | _ + 3 => simp [hb, ht] at h

/-! ## 2. Bounded retry & deterministic exact fallback -/

/-- Clean unfolding lemma for `decodeUntilStop` when `p < stop`. -/
private theorem decodeUntilStop_step_eq (d : BlockDecoder) (p stop : Nat) (hlt : p < stop) :
    decodeUntilStop d p stop =
      match d.step p with
      | none => none
      | some (next, true, _, syms) => some (next, true, syms)
      | some (next, false, _, syms) =>
          (decodeUntilStop d next stop).map fun (e, f, rest) => (e, f, syms ++ rest) := by
  rw [decodeUntilStop, dite_eq_right (by omega : ¬ p ≥ stop)]
  cases hs : d.step p with
  | none =>
      split
      · rfl
      · rename_i _ _ _ h'; simp at h'
      · rename_i _ _ _ h'; simp at h'
  | some res =>
      obtain ⟨next, bf, bt, syms⟩ := res
      cases bf with
      | true =>
          split
          · rename_i h'; simp at h'
          · rename_i _ _ _ h'; simp at h'; obtain ⟨rfl, rfl, rfl⟩ := h'; rfl
          · rename_i _ _ _ h'; simp at h'
      | false =>
          split
          · rename_i h'; simp at h'
          · rename_i _ _ _ h'; simp at h'
          · rename_i _ _ _ h'
            simp at h'; obtain ⟨rfl, rfl, rfl⟩ := h'
            cases hq : decodeUntilStop d next stop with
            | none => simp only [hq, Option.map_none]
            | some q => obtain ⟨e, f, rest⟩ := q; simp only [hq, Option.map_some]

/-- Auxiliary loop for `runWithBoundedRetry`, tracking `used` rejected false-positive retries
    against `maxRetries`. Once `used ≥ maxRetries` or `cands` is exhausted, it falls back
    deterministically to `decodeUntilStop d cur stop`. -/
def runWithBoundedRetryAux (d : BlockDecoder) (maxRetries used cur stop : Nat) :
    List Nat → Option (Nat × Bool × List LZ77Symbol × Nat)
  | [] =>
      (decodeUntilStop d cur stop).map fun (endPos, fin, syms) => (endPos, fin, syms, used)
  | s :: rest =>
      if used ≥ maxRetries then
        (decodeUntilStop d cur stop).map fun (endPos, fin, syms) => (endPos, fin, syms, used)
      else if s ≤ cur ∨ s ≥ stop then
        runWithBoundedRetryAux d maxRetries used cur stop rest
      else
        match decodeUntilStop d cur s with
        | none => none
        | some (endPos, true, syms) => some (endPos, true, syms, used)
        | some (endPos, false, syms) =>
            let used' := if endPos = s then used else used + 1
            match runWithBoundedRetryAux d maxRetries used' endPos stop rest with
            | none => none
            | some (endFinal, fin, restSyms, finalUsed) =>
                some (endFinal, fin, syms ++ restSyms, finalUsed)

/-- Run speculative candidate starts `cands` starting from `p` toward `stop` with at most
    `maxRetries` false-positive retries, falling back deterministically to `decodeUntilStop`
    when retries or candidates are exhausted. Returns `(endPos, fin, syms, usedRetries)`. -/
def runWithBoundedRetry (d : BlockDecoder) (maxRetries p stop : Nat) (cands : List Nat) :
    Option (Nat × Bool × List LZ77Symbol × Nat) :=
  runWithBoundedRetryAux d maxRetries 0 p stop cands

/-- Auxiliary loop for `runWithBoundedRetryPartitions`, returning chunked symbol lists. -/
def runWithBoundedRetryPartitionsAux (d : BlockDecoder) (maxRetries used cur stop : Nat) :
    List Nat → Option (Nat × Bool × List (List LZ77Symbol) × Nat)
  | [] =>
      (decodeUntilStop d cur stop).map fun (endPos, fin, syms) => (endPos, fin, [syms], used)
  | s :: rest =>
      if used ≥ maxRetries then
        (decodeUntilStop d cur stop).map fun (endPos, fin, syms) => (endPos, fin, [syms], used)
      else if s ≤ cur ∨ s ≥ stop then
        runWithBoundedRetryPartitionsAux d maxRetries used cur stop rest
      else
        match decodeUntilStop d cur s with
        | none => none
        | some (endPos, true, syms) => some (endPos, true, [syms], used)
        | some (endPos, false, syms) =>
            let used' := if endPos = s then used else used + 1
            match runWithBoundedRetryPartitionsAux d maxRetries used' endPos stop rest with
            | none => none
            | some (endFinal, fin, chunks, finalUsed) =>
                some (endFinal, fin, syms :: chunks, finalUsed)

/-- Partitioned variant of `runWithBoundedRetry` preserving per-segment symbol chunks. -/
def runWithBoundedRetryPartitions (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) : Option (Nat × Bool × List (List LZ77Symbol) × Nat) :=
  runWithBoundedRetryPartitionsAux d maxRetries 0 p stop cands

private theorem runWithBoundedRetryAux_retries_le (d : BlockDecoder) (maxRetries : Nat) :
    ∀ (cands : List Nat) (used cur stop endPos : Nat) (fin : Bool)
      (syms : List LZ77Symbol) (retries : Nat),
      used ≤ maxRetries →
      runWithBoundedRetryAux d maxRetries used cur stop cands =
        some (endPos, fin, syms, retries) →
      retries ≤ maxRetries
  | [], used, cur, stop, endPos, fin, syms, retries, hused, hrun => by
      unfold runWithBoundedRetryAux at hrun
      cases hd : decodeUntilStop d cur stop with
      | none => simp [hd] at hrun
      | some r =>
          simp only [hd, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hrun
          obtain ⟨_, _, _, rfl⟩ := hrun
          exact hused
  | s :: rest, used, cur, stop, endPos, fin, syms, retries, hused, hrun => by
      unfold runWithBoundedRetryAux at hrun
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap] at hrun
        cases hd : decodeUntilStop d cur stop with
        | none => simp [hd] at hrun
        | some r =>
            simp only [hd, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hrun
            obtain ⟨_, _, _, rfl⟩ := hrun
            exact hused
      · rw [ite_eq_right hcap] at hrun
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip] at hrun
          exact runWithBoundedRetryAux_retries_le d maxRetries rest used cur stop
            endPos fin syms retries hused hrun
        · rw [ite_eq_right hskip] at hrun
          cases hd : decodeUntilStop d cur s with
          | none => simp [hd] at hrun
          | some r =>
              obtain ⟨ep, bf, bsyms⟩ := r
              cases bf with
              | true =>
                  simp only [hd, Option.some.injEq, Prod.mk.injEq] at hrun
                  obtain ⟨_, _, _, rfl⟩ := hrun
                  exact hused
              | false =>
                  simp only [hd] at hrun
                  have hused' : (if ep = s then used else used + 1) ≤ maxRetries := by
                    split <;> omega
                  cases hrec : runWithBoundedRetryAux d maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none => simp [hrec] at hrun
                  | some q =>
                      obtain ⟨eF, finF, symsF, rF⟩ := q
                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hrun
                      obtain ⟨_, _, _, rfl⟩ := hrun
                      exact runWithBoundedRetryAux_retries_le d maxRetries rest
                        (if ep = s then used else used + 1) ep stop eF finF symsF rF hused' hrec

/-- `runWithBoundedRetry` never reports more retries than `maxRetries`. -/
theorem runWithBoundedRetry_retries_le (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) (endPos : Nat) (fin : Bool) (syms : List LZ77Symbol) (retries : Nat)
    (h : runWithBoundedRetry d maxRetries p stop cands = some (endPos, fin, syms, retries)) :
    retries ≤ maxRetries :=
  runWithBoundedRetryAux_retries_le d maxRetries cands 0 p stop endPos fin syms retries
    (Nat.zero_le _) h

private theorem runWithBoundedRetryPartitionsAux_flatten (d : BlockDecoder) (maxRetries : Nat) :
    ∀ (cands : List Nat) (used cur stop : Nat),
      (runWithBoundedRetryPartitionsAux d maxRetries used cur stop cands).map
        (fun (e, f, chunks, r) => (e, f, chunks.flatten, r)) =
      runWithBoundedRetryAux d maxRetries used cur stop cands
  | [], used, cur, stop => by
      unfold runWithBoundedRetryPartitionsAux runWithBoundedRetryAux
      cases decodeUntilStop d cur stop <;> simp
  | s :: rest, used, cur, stop => by
      unfold runWithBoundedRetryPartitionsAux runWithBoundedRetryAux
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap, ite_eq_left hcap]
        cases decodeUntilStop d cur stop <;> simp
      · rw [ite_eq_right hcap, ite_eq_right hcap]
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip, ite_eq_left hskip]
          exact runWithBoundedRetryPartitionsAux_flatten d maxRetries rest used cur stop
        · rw [ite_eq_right hskip, ite_eq_right hskip]
          cases hd : decodeUntilStop d cur s with
          | none => simp
          | some r =>
              obtain ⟨ep, bf, bsyms⟩ := r
              cases bf with
              | true => simp
              | false =>
                  have ih := runWithBoundedRetryPartitionsAux_flatten d maxRetries rest
                    (if ep = s then used else used + 1) ep stop
                  cases hp : runWithBoundedRetryPartitionsAux d maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none =>
                      rw [hp] at ih
                      simp only [Option.map_none] at ih
                      dsimp only
                      rw [hp, ← ih]
                      rfl
                  | some q =>
                      obtain ⟨eF, finF, chunks, rF⟩ := q
                      rw [hp] at ih
                      simp only [Option.map_some] at ih
                      dsimp only
                      rw [hp, ← ih]
                      rfl

/-- Flattening the chunks returned by `runWithBoundedRetryPartitions` yields the exact result
    of `runWithBoundedRetry`. -/
theorem runWithBoundedRetryPartitions_flatten (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) :
    (runWithBoundedRetryPartitions d maxRetries p stop cands).map
      (fun (e, f, chunks, r) => (e, f, chunks.flatten, r)) =
    runWithBoundedRetry d maxRetries p stop cands :=
  runWithBoundedRetryPartitionsAux_flatten d maxRetries cands 0 p stop

/-! ## 3. Splitting, exact equivalence, suffix independence, and cursor exactness -/

/-- Exact splitting law for `decodeUntilStop` at any intermediate threshold `s ≤ stop`. -/
theorem decodeUntilStop_split_le (d : BlockDecoder) (p s stop : Nat) (hle : s ≤ stop) :
    match decodeUntilStop d p s with
    | none => decodeUntilStop d p stop = none
    | some (e₁, true, syms₁) => decodeUntilStop d p stop = some (e₁, true, syms₁)
    | some (e₁, false, syms₁) =>
        decodeUntilStop d p stop =
          (decodeUntilStop d e₁ stop).map (fun (e₂, f₂, syms₂) => (e₂, f₂, syms₁ ++ syms₂)) := by
  by_cases hge : p ≥ s
  · have heq : decodeUntilStop d p s = some (p, false, []) := by
      rw [decodeUntilStop, dite_eq_left hge]
    rw [heq]
    dsimp only
    cases decodeUntilStop d p stop <;> simp
  · have hstep_s := decodeUntilStop_step_eq d p s (by omega)
    have hstep_stop := decodeUntilStop_step_eq d p stop (by omega)
    cases hst : d.step p with
    | none =>
        rw [hstep_s, hstep_stop, hst]
    | some res =>
        obtain ⟨next, bf, bt, bsyms⟩ := res
        cases bf with
        | true =>
            rw [hstep_s, hstep_stop, hst]
        | false =>
            have ih := decodeUntilStop_split_le d next s stop hle
            rw [hstep_s, hstep_stop, hst]
            cases hrec : decodeUntilStop d next s with
            | none =>
                simp only [hrec, Option.map_none] at ih ⊢
                rw [ih]; rfl
            | some r =>
                obtain ⟨e₁, f₁, rest₁⟩ := r
                simp only [hrec, Option.map_some] at ih ⊢
                cases f₁ with
                | true =>
                    dsimp only at ih ⊢
                    rw [ih]; rfl
                | false =>
                    dsimp only at ih ⊢
                    rw [ih]
                    cases decodeUntilStop d e₁ stop with
                    | none => rfl
                    | some q => obtain ⟨e₂, f₂, syms₂⟩ := q; simp [List.append_assoc]
termination_by s - p
decreasing_by
  have := d.progress _ _ _ _ _ hst
  omega

private theorem runWithBoundedRetryAux_eq_decodeUntilStop (d : BlockDecoder) (maxRetries : Nat) :
    ∀ (cands : List Nat) (used cur stop : Nat),
      (runWithBoundedRetryAux d maxRetries used cur stop cands).map
        (fun (e, f, s, _) => (e, f, s)) =
      decodeUntilStop d cur stop
  | [], used, cur, stop => by
      unfold runWithBoundedRetryAux
      cases decodeUntilStop d cur stop <;> simp
  | s :: rest, used, cur, stop => by
      unfold runWithBoundedRetryAux
      by_cases hcap : used ≥ maxRetries
      · rw [ite_eq_left hcap]
        cases decodeUntilStop d cur stop <;> simp
      · rw [ite_eq_right hcap]
        by_cases hskip : s ≤ cur ∨ s ≥ stop
        · rw [ite_eq_left hskip]
          exact runWithBoundedRetryAux_eq_decodeUntilStop d maxRetries rest used cur stop
        · rw [ite_eq_right hskip]
          have hsplit := decodeUntilStop_split_le d cur s stop (by omega)
          cases hd : decodeUntilStop d cur s with
          | none =>
              rw [hd] at hsplit
              simp [hsplit]
          | some r =>
              obtain ⟨ep, bf, bsyms⟩ := r
              rw [hd] at hsplit
              cases bf with
              | true =>
                  simp [hsplit]
              | false =>
                  have ih := runWithBoundedRetryAux_eq_decodeUntilStop d maxRetries rest
                    (if ep = s then used else used + 1) ep stop
                  dsimp only at hsplit ⊢
                  rw [hsplit]
                  cases hrec : runWithBoundedRetryAux d maxRetries
                      (if ep = s then used else used + 1) ep stop rest with
                  | none =>
                      rw [hrec] at ih
                      simp only [Option.map_none] at ih
                      rw [← ih]
                      rfl
                  | some q =>
                      obtain ⟨eF, finF, restSyms, rF⟩ := q
                      rw [hrec] at ih
                      simp only [Option.map_some] at ih
                      rw [← ih]
                      rfl

/-- For ANY decoder, retry cap, start, stop, and arbitrary candidate list (including false
    positives and out-of-order entries), `runWithBoundedRetry` computes the exact same
    `(endPos, fin, syms)` (and `none`) as sequential `decodeUntilStop`. -/
theorem runWithBoundedRetry_eq_decodeUntilStop (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) :
    (runWithBoundedRetry d maxRetries p stop cands).map (fun (e, f, s, _) => (e, f, s)) =
      decodeUntilStop d p stop :=
  runWithBoundedRetryAux_eq_decodeUntilStop d maxRetries cands 0 p stop

/-- Exact `none` parity between `runWithBoundedRetry` and `decodeUntilStop`. -/
theorem runWithBoundedRetry_none_iff_decodeUntilStop (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) :
    runWithBoundedRetry d maxRetries p stop cands = none ↔ decodeUntilStop d p stop = none := by
  have h := runWithBoundedRetry_eq_decodeUntilStop d maxRetries p stop cands
  cases hrun : runWithBoundedRetry d maxRetries p stop cands <;> rw [hrun] at h <;> simp [← h]

/-- Full soundness of `runWithBoundedRetry` from any true boundary `p`: both `fin = false`
    and `fin = true` certify boundary validity and agree with direct sequential decoding to
    `endPos`. -/
theorem runWithBoundedRetry_sound_from (d : BlockDecoder) (start maxRetries p stop : Nat)
    (cands : List Nat) (endPos : Nat) (fin : Bool) (syms : List LZ77Symbol) (retries : Nat)
    (hp : isTrueBoundary d start p)
    (hrun : runWithBoundedRetry d maxRetries p stop cands = some (endPos, fin, syms, retries)) :
    decodeUntilStop d p endPos = some (endPos, fin, syms) ∧
      (if fin then isFinalBoundary d start endPos else isTrueBoundary d start endPos) := by
  have heq := runWithBoundedRetry_eq_decodeUntilStop d maxRetries p stop cands
  rw [hrun] at heq
  simp only [Option.map_some] at heq
  have hdec : decodeUntilStop d p stop = some (endPos, fin, syms) := heq.symm
  cases fin with
  | true =>
      exact ⟨decodeUntilStop_final_stop_ge d p stop endPos endPos syms hdec (Nat.le_refl _),
        decodeUntilStop_final_spec d start p stop endPos syms hp hdec⟩
  | false =>
      obtain ⟨hb, hstop⟩ := decodeUntilStop_boundary_spec d start p stop endPos syms hp hdec
      have hsplit := decodeUntilStop_split_le d p stop endPos hstop
      rw [hdec] at hsplit
      dsimp only at hsplit
      have hself : decodeUntilStop d endPos endPos = some (endPos, false, []) := by
        rw [decodeUntilStop, dite_eq_left (Nat.le_refl endPos)]
      rw [hself] at hsplit
      simp only [Option.map_some, List.append_nil] at hsplit
      exact ⟨hsplit, hb⟩

/-- Soundness of `runWithBoundedRetry` starting from `p` itself (`isTrueBoundary d p p`). -/
theorem runWithBoundedRetry_sound (d : BlockDecoder) (maxRetries p stop : Nat)
    (cands : List Nat) (endPos : Nat) (fin : Bool) (syms : List LZ77Symbol) (retries : Nat)
    (hrun : runWithBoundedRetry d maxRetries p stop cands = some (endPos, fin, syms, retries)) :
    decodeUntilStop d p endPos = some (endPos, fin, syms) ∧
      (if fin then isFinalBoundary d p endPos else isTrueBoundary d p endPos) :=
  runWithBoundedRetry_sound_from d p maxRetries p stop cands endPos fin syms retries
    isTrueBoundary.base hrun

/-- **Exact next-bit cursor at a genuine boundary.** Starting from a true boundary `p`, if
    `decodeUntilStop d p s` lands exactly on `s` (`endPos = s`) and continues to `s₂ ≥ s`,
    then `s` is certified as a true boundary, the exact next-bit cursor is `end₂`, and the
    concatenated symbol stream equals direct decoding from `p` to `s₂`. -/
theorem genuine_start_exact_cursor (d : BlockDecoder) (start p s endPos s₂ end₂ : Nat)
    (fin₂ : Bool) (syms₁ syms₂ : List LZ77Symbol)
    (hp : isTrueBoundary d start p)
    (h1 : decodeUntilStop d p s = some (endPos, false, syms₁))
    (hmatch : endPos = s)
    (hle : s ≤ s₂)
    (h2 : decodeUntilStop d s s₂ = some (end₂, fin₂, syms₂)) :
    isTrueBoundary d start s ∧
      decodeUntilStop d p s₂ = some (end₂, fin₂, syms₁ ++ syms₂) := by
  refine ⟨chaining_certifies_boundary d start p s endPos syms₁ hp h1 hmatch, ?_⟩
  subst hmatch
  exact fallback_merge_exact d p endPos endPos s₂ end₂ fin₂ syms₁ syms₂ h1 hle h2

/-! ### Bit-level suffix independence (`bitEqFrom`) -/

/-- `bs₁` and `bs₂` agree on every bit in the half-open interval `[lo, hi)`. -/
def bitEqFrom (bs₁ bs₂ : List UInt8) (lo hi : Nat) : Prop :=
  ∀ q, lo ≤ q → q < hi → readBit bs₁ q = readBit bs₂ q

private theorem bitEqFrom_mono {bs₁ bs₂ : List UInt8} {lo hi lo' hi' : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ lo') (hhi : hi' ≤ hi) :
    bitEqFrom bs₁ bs₂ lo' hi' :=
  fun q h1 h2 => heq q (by omega) (by omega)

private theorem bitEqFrom_len_bound {bs₁ bs₂ : List UInt8} {lo hi : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlt : lo < hi) (hbd : hi ≤ bs₁.length * 8) :
    hi ≤ bs₂.length * 8 := by
  cases h1 : bs₁[(hi - 1) / 8]? with
  | none =>
      have := List.getElem?_eq_none_iff.mp h1
      omega
  | some byte =>
      have hr1 : readBit bs₁ (hi - 1) = some (((byte.toNat >>> ((hi - 1) % 8)) &&& 1) == 1) := by
        simp [readBit, h1]
      have hr2 : readBit bs₂ (hi - 1) = some (((byte.toNat >>> ((hi - 1) % 8)) &&& 1) == 1) := by
        rw [← heq (hi - 1) (by omega) (by omega), hr1]
      have := readBit_some_bound hr2
      omega

private theorem getElem?_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} {lo hi i : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ i * 8) (hhi : (i + 1) * 8 ≤ hi) :
    bs₁[i]? = bs₂[i]? := by
  have hbit : ∀ k, k < 8 → readBit bs₁ (i * 8 + k) = readBit bs₂ (i * 8 + k) := fun k hk =>
    heq (i * 8 + k) (by omega) (by omega)
  have hdiv : ∀ k, k < 8 → (i * 8 + k) / 8 = i ∧ (i * 8 + k) % 8 = k := fun k hk => by omega
  cases h1 : bs₁[i]? with
  | none =>
      cases h2 : bs₂[i]? with
      | none => rfl
      | some b2 =>
          have hb := hbit 0 (by omega)
          unfold readBit at hb
          rw [(hdiv 0 (by omega)).1, h1, h2] at hb
          cases hb
  | some b1 =>
      cases h2 : bs₂[i]? with
      | none =>
          have hb := hbit 0 (by omega)
          unfold readBit at hb
          rw [(hdiv 0 (by omega)).1, h1, h2] at hb
          cases hb
      | some b2 =>
          congr 1
          apply UInt8.toNat_inj.mp
          apply Nat.eq_of_testBit_eq
          intro k
          by_cases hk : k < 8
          · have hb := hbit k hk
            unfold readBit at hb
            rw [(hdiv k hk).1, (hdiv k hk).2, h1, h2] at hb
            simp only [Option.some.injEq] at hb
            have h1' : ((b1.toNat >>> k) &&& 1) = ((b2.toNat >>> k) &&& 1) := by
              have hval := congrArg (fun x => if x then 1 else 0) hb
              have hlt1 : ((b1.toNat >>> k) &&& 1) < 2 := by rw [Nat.and_one_is_mod]; omega
              have hlt2 : ((b2.toNat >>> k) &&& 1) < 2 := by rw [Nat.and_one_is_mod]; omega
              split at hval <;> split at hval <;> simp_all
            rw [Nat.testBit_eq_decide_div_mod_eq, Nat.testBit_eq_decide_div_mod_eq]
            simp only [← Nat.shiftRight_eq_div_pow, ← Nat.and_one_is_mod, h1']
          · have hlt1 : b1.toNat < 2 ^ 8 := b1.toNat_lt
            have hlt2 : b2.toNat < 2 ^ 8 := b2.toNat_lt
            rw [Nat.testBit_lt_two_pow
                  (Nat.lt_of_lt_of_le hlt1 (Nat.pow_le_pow_right (by omega) (by omega))),
                Nat.testBit_lt_two_pow
                  (Nat.lt_of_lt_of_le hlt2 (Nat.pow_le_pow_right (by omega) (by omega)))]

private theorem readBit_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} {lo hi bitPos : Nat} {b : Bool}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : bitPos < hi)
    (h : readBit bs₁ bitPos = some b) :
    readBit bs₂ bitPos = some b := by
  rw [← heq bitPos hlo hhi, h]

private theorem readBitsLSB_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi bitPos k v next : Nat},
      bitEqFrom bs₁ bs₂ lo hi →
      lo ≤ bitPos → next ≤ hi →
      next ≤ bs₂.length * 8 →
      readBitsLSB bs₁ bitPos k = some (v, next) →
      readBitsLSB bs₂ bitPos k = some (v, next)
  | _, _, bitPos, 0, _, next, _, _, _, hlen, h => by
      unfold readBitsLSB at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        rw [ite_eq_left hlen]
      · cases h
  | _, _, bitPos, k + 1, _, next, heq, hlo, hhi, hlen, h => by
      unfold readBitsLSB at h ⊢
      cases hb : readBit bs₁ bitPos with
      | none => simp [hb] at h
      | some b =>
          cases hr : readBitsLSB bs₁ (bitPos + 1) k with
          | none => simp [hb, hr] at h
          | some p =>
              obtain ⟨hiV, nx⟩ := p
              simp only [hb, hr, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hnx, _⟩ := readBitsLSB_progress hr
              simp only [readBit_eq_of_bitEqFrom heq hlo (by omega) hb,
                readBitsLSB_eq_of_bitEqFrom heq (by omega) hhi hlen hr]

private theorem readBitsMSB_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi bitPos k v next : Nat},
      bitEqFrom bs₁ bs₂ lo hi →
      lo ≤ bitPos → next ≤ hi →
      next ≤ bs₂.length * 8 →
      readBitsMSB bs₁ bitPos k = some (v, next) →
      readBitsMSB bs₂ bitPos k = some (v, next)
  | _, _, bitPos, 0, _, next, _, _, _, hlen, h => by
      unfold readBitsMSB at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        rw [ite_eq_left hlen]
      · cases h
  | _, _, bitPos, k + 1, _, next, heq, hlo, hhi, hlen, h => by
      unfold readBitsMSB at h ⊢
      cases hr : readBitsMSB bs₁ bitPos k with
      | none => simp [hr] at h
      | some p =>
          obtain ⟨hiV, mid⟩ := p
          simp only [hr] at h
          cases hb : readBit bs₁ mid with
          | none => simp [hb] at h
          | some b =>
              simp only [hb, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hmid, _⟩ := readBitsMSB_progress hr
              simp only [readBitsMSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) hr,
                readBit_eq_of_bitEqFrom heq (by omega) (by omega) hb]

private theorem readU16LE_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} {lo hi pos v : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ pos * 8) (hhi : (pos + 2) * 8 ≤ hi)
    (h : readU16LE bs₁ pos = some v) :
    readU16LE bs₂ pos = some v := by
  unfold readU16LE at h ⊢
  rw [← getElem?_eq_of_bitEqFrom heq hlo (by omega),
      ← getElem?_eq_of_bitEqFrom heq (by omega) hhi]
  exact h

private theorem drop_take_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} {lo hi pos : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) :
    ∀ (len : Nat), lo ≤ pos * 8 → (pos + len) * 8 ≤ hi →
      (bs₁.drop pos).take len = (bs₂.drop pos).take len
  | len, hlo, hhi => by
      apply List.ext_getElem?
      intro i
      by_cases hi' : i < len
      · rw [List.getElem?_take_of_lt hi', List.getElem?_take_of_lt hi',
            List.getElem?_drop, List.getElem?_drop]
        exact getElem?_eq_of_bitEqFrom heq (by omega) (by omega)
      · rw [List.getElem?_take, List.getElem?_take,
            ite_eq_right (by omega : ¬ i < len), ite_eq_right (by omega : ¬ i < len)]

private theorem decodeHuff_eq_of_bitEqFrom {tbl : HuffTable} {bs₁ bs₂ : List UInt8}
    {lo hi bitPos sym next : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (h : decodeHuff tbl (readBit bs₁) bitPos = some (sym, next)) :
    decodeHuff tbl (readBit bs₂) bitPos = some (sym, next) :=
  decodeHuff_prefix_invariant (fun q hq1 hq2 => heq q (by omega) (by omega)) h

private theorem decodeStoredBlock_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next : Nat} {syms : List LZ77Symbol}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (h : decodeStoredBlock bs₁ bitPos = some (next, syms)) :
    decodeStoredBlock bs₂ bitPos = some (next, syms) := by
  unfold decodeStoredBlock at h ⊢
  dsimp only at h ⊢
  set bp := (bitPos + 7) / 8
  cases hlen : readU16LE bs₁ bp with
  | none => simp [hlen] at h
  | some len =>
      cases hnlen : readU16LE bs₁ (bp + 2) with
      | none => simp [hlen, hnlen] at h
      | some nlen =>
          simp only [hlen, hnlen] at h
          by_cases hsum : len + nlen = 65535
          · rw [ite_eq_left hsum] at h
            by_cases hbd : bp + 4 + len ≤ bs₁.length
            · rw [ite_eq_left hbd] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hlen2 := readU16LE_eq_of_bitEqFrom heq (by omega) (by omega) hlen
              have hnlen2 := readU16LE_eq_of_bitEqFrom heq (by omega) (by omega) hnlen
              have hbd2 : bp + 4 + len ≤ bs₂.length := by
                have := bitEqFrom_len_bound (lo := bp * 8) (hi := (bp + 4 + len) * 8)
                  (bitEqFrom_mono heq (by omega) hhi) (by omega) (by omega)
                omega
              simp only [hlen2, hnlen2]
              rw [ite_eq_left hsum, ite_eq_left hbd2,
                  drop_take_eq_of_bitEqFrom heq len (by omega) hhi]
            · rw [ite_eq_right hbd] at h; cases h
          · rw [ite_eq_right hsum] at h; cases h

private theorem decodeFixedLitLen_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next sym : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (hlen : next ≤ bs₂.length * 8)
    (h : decodeFixedLitLen bs₁ bitPos = some (next, sym)) :
    decodeFixedLitLen bs₂ bitPos = some (next, sym) := by
  unfold decodeFixedLitLen at h ⊢
  cases h7 : readBitsMSB bs₁ bitPos 7 with
  | none => simp [h7] at h
  | some p =>
      obtain ⟨c7, p7⟩ := p
      simp only [h7] at h
      have ⟨hp7, _⟩ := readBitsMSB_progress h7
      by_cases hc7 : c7 ≤ 23
      · rw [ite_eq_left hc7] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        simp only [readBitsMSB_eq_of_bitEqFrom heq hlo hhi hlen h7, hc7, ↓reduceIte]
      · rw [ite_eq_right hc7] at h
        cases hb8 : readBit bs₁ p7 with
        | none => simp [hb8] at h
        | some b8 =>
            simp only [hb8] at h
            set c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
            by_cases hc8a : (48 ≤ c8 && c8 ≤ 191) = true
            · rw [ite_eq_left hc8a] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              simp only [readBitsMSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) h7,
                hc7, ↓reduceIte, readBit_eq_of_bitEqFrom heq (by omega) (by omega) hb8]
              rw [ite_eq_left hc8a]
            · rw [ite_eq_right hc8a] at h
              by_cases hc8b : (192 ≤ c8 && c8 ≤ 197) = true
              · rw [ite_eq_left hc8b] at h
                simp only [Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                simp only [readBitsMSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) h7,
                  hc7, ↓reduceIte, readBit_eq_of_bitEqFrom heq (by omega) (by omega) hb8]
                rw [ite_eq_right hc8a, ite_eq_left hc8b]
              · rw [ite_eq_right hc8b] at h
                by_cases hc8c : (198 ≤ c8 && c8 ≤ 199) = true
                · rw [ite_eq_left hc8c] at h; cases h
                · rw [ite_eq_right hc8c] at h
                  cases hb9 : readBit bs₁ (p7 + 1) with
                  | none => simp [hb9] at h
                  | some b9 =>
                      simp only [hb9] at h
                      set c9 := (c8 <<< 1) ||| (if b9 then 1 else 0)
                      by_cases hc9 : (400 ≤ c9 && c9 ≤ 511) = true
                      · rw [ite_eq_left hc9] at h
                        simp only [Option.some.injEq, Prod.mk.injEq] at h
                        obtain ⟨rfl, rfl⟩ := h
                        simp only [readBitsMSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) h7,
                          hc7, ↓reduceIte, readBit_eq_of_bitEqFrom heq (by omega) (by omega) hb8]
                        rw [ite_eq_right hc8a, ite_eq_right hc8b, ite_eq_right hc8c]
                        simp only [readBit_eq_of_bitEqFrom heq (by omega) (by omega) hb9]
                        rw [ite_eq_left hc9]
                      · rw [ite_eq_right hc9] at h; cases h

private theorem decodeFixedDist_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next dist : Nat}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (hlen : next ≤ bs₂.length * 8)
    (h : decodeFixedDist bs₁ bitPos = some (next, dist)) :
    decodeFixedDist bs₂ bitPos = some (next, dist) := by
  unfold decodeFixedDist at h ⊢
  cases h5 : readBitsMSB bs₁ bitPos 5 with
  | none => simp [h5] at h
  | some p =>
      obtain ⟨code, p5⟩ := p
      simp only [h5] at h
      have ⟨hp5, _⟩ := readBitsMSB_progress h5
      cases hd : distBaseExtra code with
      | none => simp [hd] at h
      | some q =>
          obtain ⟨base, extraBits⟩ := q
          simp only [hd] at h
          cases hex : readBitsLSB bs₁ p5 extraBits with
          | none => simp [hex] at h
          | some r =>
              obtain ⟨extra, nx⟩ := r
              simp only [hex, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hnx, _⟩ := readBitsLSB_progress hex
              simp only [readBitsMSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) h5, hd,
                readBitsLSB_eq_of_bitEqFrom heq (by omega) hhi hlen hex]

private theorem decodeFixedBodyLoop_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi fuel bitPos next : Nat} {syms : List LZ77Symbol},
      bitEqFrom bs₁ bs₂ lo hi → lo ≤ bitPos → next ≤ hi → next ≤ bs₂.length * 8 →
      decodeFixedBodyLoop bs₁ fuel bitPos = some (next, syms) →
      decodeFixedBodyLoop bs₂ fuel bitPos = some (next, syms)
  | _, _, 0, _, _, _, _, _, _, _, h => by cases h
  | _, _, fuel + 1, bitPos, next, syms, heq, hlo, hhi, hlen, h => by
      unfold decodeFixedBodyLoop at h ⊢
      cases hll : decodeFixedLitLen bs₁ bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h
          have ⟨hbp1, _, _⟩ := decodeFixedLitLen_progress hll
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h
            cases hrec : decodeFixedBodyLoop bs₁ fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨ep, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ⟨hp1e, _, _, _⟩ := decodeFixedBodyLoop_spec bs₁ hrec
                simp only [decodeFixedLitLen_eq_of_bitEqFrom heq hlo (by omega) (by omega) hll,
                  hlt, ↓reduceIte,
                  decodeFixedBodyLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hrec]
          · rw [ite_eq_right hlt] at h
            by_cases he : (sym == 256) = true
            · rw [ite_eq_left he] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              simp only [decodeFixedLitLen_eq_of_bitEqFrom heq hlo hhi hlen hll,
                hlt, he, ↓reduceIte]
            · rw [ite_eq_right he] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs₁ p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeFixedDist bs₁ p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dval⟩ := u
                          simp only [hdist] at h
                          cases hrec : decodeFixedBodyLoop bs₁ fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              obtain ⟨ep, tail⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hex
                              have ⟨hp3, _⟩ := decodeFixedDist_progress hdist
                              have ⟨hp3e, _, _, _⟩ := decodeFixedBodyLoop_spec bs₁ hrec
                              simp only [decodeFixedLitLen_eq_of_bitEqFrom heq hlo (by omega) (by omega) hll,
                                hlt, he, Bool.false_eq_true, ↓reduceIte, hlbe,
                                readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hex,
                                decodeFixedDist_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hdist,
                                decodeFixedBodyLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hrec]

private theorem decodeFixedBodyLoop_exact_fuel' {bs : List UInt8} :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs fuel bitPos = some (next, syms) →
      decodeFixedBodyLoop bs (next - bitPos) bitPos = some (next, syms)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      have ⟨hlt, _, _, _⟩ := decodeFixedBodyLoop_spec bs h
      rw [show next - bitPos = (next - bitPos - 1) + 1 by omega]
      unfold decodeFixedBodyLoop at h ⊢
      cases hll : decodeFixedLitLen bs bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h ⊢
          have ⟨hp1, _, _⟩ := decodeFixedLitLen_progress hll
          by_cases hsym : sym < 256
          · rw [ite_eq_left hsym] at h ⊢
            cases hrec : decodeFixedBodyLoop bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨ep, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ih := decodeFixedBodyLoop_exact_fuel' hrec
                simp only [decodeFixedBodyLoop_fuel_mono bs (by omega : ep - p1 ≤ ep - bitPos - 1) ih]
          · rw [ite_eq_right hsym] at h ⊢
            by_cases he : (sym == 256) = true
            · rw [ite_eq_left he] at h ⊢; exact h
            · rw [ite_eq_right he] at h ⊢
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h ⊢
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h ⊢
                      cases hdist : decodeFixedDist bs p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dval⟩ := u
                          simp only [hdist] at h ⊢
                          cases hrec : decodeFixedBodyLoop bs fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              obtain ⟨ep, tail⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hex
                              have ⟨hp3, _⟩ := decodeFixedDist_progress hdist
                              have ih := decodeFixedBodyLoop_exact_fuel' hrec
                              simp only [decodeFixedBodyLoop_fuel_mono bs (by omega : ep - p3 ≤ ep - bitPos - 1) ih]

private theorem decodeFixedBody_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next : Nat} {syms : List LZ77Symbol}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (hlen : next ≤ bs₂.length * 8)
    (h : decodeFixedBody bs₁ bitPos = some (next, syms)) :
    decodeFixedBody bs₂ bitPos = some (next, syms) := by
  unfold decodeFixedBody at h ⊢
  have hex := decodeFixedBodyLoop_exact_fuel' h
  have h2 := decodeFixedBodyLoop_eq_of_bitEqFrom heq hlo hhi hlen hex
  exact decodeFixedBodyLoop_fuel_mono bs₂ (by omega) h2

private theorem readPrecodeLensLoop_progress_aux {bs : List UInt8} :
    ∀ {bitPos idx rem next : Nat} {acc lens : List Nat},
      readPrecodeLensLoop bs bitPos idx rem acc = some (next, lens) →
      next = bitPos + 3 * rem ∧ next ≤ bs.length * 8
  | bitPos, _, 0, next, _, _, h => by
      unfold readPrecodeLensLoop at h
      split at h
      · rename_i hle
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, _⟩ := h; exact ⟨by omega, hle⟩
      · cases h
  | bitPos, idx, rem' + 1, next, _, _, h => by
      unfold readPrecodeLensLoop at h
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨_, p1⟩ := p; simp only [hcl, hr] at h
              have ⟨hp1, _⟩ := readBitsLSB_progress hr
              have ⟨hn, hle⟩ := readPrecodeLensLoop_progress_aux h
              exact ⟨by omega, hle⟩

private theorem readPrecodeLensLoop_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi bitPos idx rem next : Nat} {acc lens : List Nat},
      bitEqFrom bs₁ bs₂ lo hi → lo ≤ bitPos → next ≤ hi → next ≤ bs₂.length * 8 →
      readPrecodeLensLoop bs₁ bitPos idx rem acc = some (next, lens) →
      readPrecodeLensLoop bs₂ bitPos idx rem acc = some (next, lens)
  | _, _, bitPos, _, 0, next, _, _, _, _, _, hlen, h => by
      unfold readPrecodeLensLoop at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        rw [ite_eq_left hlen]
      · cases h
  | _, _, bitPos, idx, rem' + 1, next, _, _, heq, hlo, hhi, hlen, h => by
      unfold readPrecodeLensLoop at h ⊢
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs₁ bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨val, p1⟩ := p
              simp only [hcl, hr] at h
              have ⟨hp1, _⟩ := readBitsLSB_progress hr
              have ⟨hn, _⟩ := readPrecodeLensLoop_progress_aux h
              simp only [readBitsLSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) hr,
                readPrecodeLensLoop_eq_of_bitEqFrom heq (by omega) hhi hlen h]

private theorem decodeCodeLengthsLoop_progress_aux {preTbl : HuffTable} {bs : List UInt8} :
    ∀ {fuel bitPos total next : Nat} {acc lens : List Nat},
      decodeCodeLengthsLoop preTbl bs fuel bitPos total acc = some (next, lens) →
      bitPos ≤ next ∧ next ≤ bs.length * 8
  | fuel, bitPos, total, next, acc, lens, h => by
      unfold decodeCodeLengthsLoop at h
      by_cases he : acc.length = total
      · rw [ite_eq_left he] at h
        split at h
        · rename_i hle
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, _⟩ := h; exact ⟨Nat.le_refl _, hle⟩
        · cases h
      · rw [ite_eq_right he] at h
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs) bitPos with
              | none => simp [hh] at h
              | some p =>
                  obtain ⟨sym, p1⟩ := p; simp only [hh] at h
                  have ⟨hbp1, _⟩ := decodeHuff_progress hh
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h
                    have ⟨a, b⟩ := decodeCodeLengthsLoop_progress_aux h
                    exact ⟨by omega, b⟩
                  · rw [ite_eq_right h16] at h
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h
                        cases hr : readBitsLSB bs p1 2 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨_, p2⟩ := q; simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · have ⟨a, b⟩ := decodeCodeLengthsLoop_progress_aux h
                              exact ⟨by omega, b⟩
                    · rw [ite_eq_right hs16] at h
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h
                        cases hr : readBitsLSB bs p1 3 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨_, p2⟩ := q; simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · have ⟨a, b⟩ := decodeCodeLengthsLoop_progress_aux h
                              exact ⟨by omega, b⟩
                      · rw [ite_eq_right hs17] at h
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h
                          cases hr : readBitsLSB bs p1 7 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨_, p2⟩ := q; simp only [hr] at h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              split at h
                              · cases h
                              · have ⟨a, b⟩ := decodeCodeLengthsLoop_progress_aux h
                                exact ⟨by omega, b⟩
                        · rw [ite_eq_right hs18] at h; cases h

private theorem decodeCodeLengthsLoop_eq_of_bitEqFrom {preTbl : HuffTable}
    {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi fuel bitPos total next : Nat} {acc lens : List Nat},
      bitEqFrom bs₁ bs₂ lo hi → lo ≤ bitPos → next ≤ hi → next ≤ bs₂.length * 8 →
      decodeCodeLengthsLoop preTbl bs₁ fuel bitPos total acc = some (next, lens) →
      decodeCodeLengthsLoop preTbl bs₂ fuel bitPos total acc = some (next, lens)
  | _, _, fuel, bitPos, total, next, acc, lens, heq, hlo, hhi, hlen, h => by
      unfold decodeCodeLengthsLoop at h ⊢
      by_cases he : acc.length = total
      · rw [ite_eq_left he] at h ⊢
        split at h
        · simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          rw [ite_eq_left hlen]
        · cases h
      · rw [ite_eq_right he] at h ⊢
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h ⊢
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs₁) bitPos with
              | none => simp [hh] at h
              | some p =>
                  obtain ⟨sym, p1⟩ := p
                  simp only [hh] at h
                  have ⟨hbp1, _⟩ := decodeHuff_progress hh
                  have hp1n : p1 ≤ next := by
                    by_cases h16 : sym < 16
                    · rw [ite_eq_left h16] at h
                      exact (decodeCodeLengthsLoop_progress_aux h).1
                    · rw [ite_eq_right h16] at h
                      by_cases hs16 : sym = 16
                      · rw [ite_eq_left hs16] at h
                        by_cases hemp : acc = []
                        · rw [ite_eq_left hemp] at h; cases h
                        · rw [ite_eq_right hemp] at h
                          cases hr : readBitsLSB bs₁ p1 2 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨_, p2⟩ := q; simp only [hr] at h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              split at h
                              · cases h
                              · have := (decodeCodeLengthsLoop_progress_aux h).1; omega
                      · rw [ite_eq_right hs16] at h
                        by_cases hs17 : sym = 17
                        · rw [ite_eq_left hs17] at h
                          cases hr : readBitsLSB bs₁ p1 3 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨_, p2⟩ := q; simp only [hr] at h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              split at h
                              · cases h
                              · have := (decodeCodeLengthsLoop_progress_aux h).1; omega
                        · rw [ite_eq_right hs17] at h
                          by_cases hs18 : sym = 18
                          · rw [ite_eq_left hs18] at h
                            cases hr : readBitsLSB bs₁ p1 7 with
                            | none => simp [hr] at h
                            | some q =>
                                obtain ⟨_, p2⟩ := q; simp only [hr] at h
                                have ⟨hp2, _⟩ := readBitsLSB_progress hr
                                split at h
                                · cases h
                                · have := (decodeCodeLengthsLoop_progress_aux h).1; omega
                          · rw [ite_eq_right hs18] at h; cases h
                  simp only [decodeHuff_eq_of_bitEqFrom heq hlo (by omega) hh]
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h ⊢
                    exact decodeCodeLengthsLoop_eq_of_bitEqFrom heq (by omega) hhi hlen h
                  · rw [ite_eq_right h16] at h ⊢
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h ⊢
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h ⊢
                        cases hr : readBitsLSB bs₁ p1 2 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨_, p2⟩ := q; simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · rename_i hok
                              have hp2n := (decodeCodeLengthsLoop_progress_aux h).1
                              simp only [readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hr]
                              rw [ite_eq_right hok]
                              exact decodeCodeLengthsLoop_eq_of_bitEqFrom heq (by omega) hhi hlen h
                    · rw [ite_eq_right hs16] at h ⊢
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h ⊢
                        cases hr : readBitsLSB bs₁ p1 3 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨_, p2⟩ := q; simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · rename_i hok
                              have hp2n := (decodeCodeLengthsLoop_progress_aux h).1
                              simp only [readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hr]
                              rw [ite_eq_right hok]
                              exact decodeCodeLengthsLoop_eq_of_bitEqFrom heq (by omega) hhi hlen h
                      · rw [ite_eq_right hs17] at h ⊢
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h ⊢
                          cases hr : readBitsLSB bs₁ p1 7 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨_, p2⟩ := q; simp only [hr] at h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              split at h
                              · cases h
                              · rename_i hok
                                have hp2n := (decodeCodeLengthsLoop_progress_aux h).1
                                simp only [readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hr]
                                rw [ite_eq_right hok]
                                exact decodeCodeLengthsLoop_eq_of_bitEqFrom heq (by omega) hhi hlen h
                        · rw [ite_eq_right hs18] at h; cases h

private theorem decodeDynamicHeader_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next : Nat} {litTbl distTbl : HuffTable}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (hlen : next ≤ bs₂.length * 8)
    (h : decodeDynamicHeader bs₁ bitPos = some (next, litTbl, distTbl)) :
    decodeDynamicHeader bs₂ bitPos = some (next, litTbl, distTbl) := by
  unfold decodeDynamicHeader at h ⊢
  cases h1 : readBitsLSB bs₁ bitPos 5 with
  | none => simp [h1] at h
  | some q1 =>
      obtain ⟨hlitRaw, p1⟩ := q1; simp only [h1] at h
      cases h2 : readBitsLSB bs₁ p1 5 with
      | none => simp [h2] at h
      | some q2 =>
          obtain ⟨hdistRaw, p2⟩ := q2; simp only [h2] at h
          cases h3 : readBitsLSB bs₁ p2 4 with
          | none => simp [h3] at h
          | some q3 =>
              obtain ⟨hclenRaw, p3⟩ := q3; simp only [h3] at h
              by_cases hbad : hlitRaw + 257 > 286 ∨ hdistRaw + 1 > 30
              · rw [ite_eq_left hbad] at h; cases h
              · rw [ite_eq_right hbad] at h
                cases hpre : readPrecodeLens bs₁ p3 (hclenRaw + 4) with
                | none => simp [hpre] at h
                | some q4 =>
                    obtain ⟨pPre, preLens⟩ := q4; simp only [hpre] at h
                    cases hpt : buildHuffTable .precode preLens with
                    | none => simp [hpt] at h
                    | some preTbl =>
                        simp only [hpt] at h
                        cases hcl : decodeCodeLengths preTbl bs₁ pPre
                            ((hlitRaw + 257) + (hdistRaw + 1)) with
                        | none => simp [hcl] at h
                        | some q5 =>
                            obtain ⟨pLens, allLens⟩ := q5; simp only [hcl] at h
                            cases hlt : buildHuffTable .litLen (allLens.take (hlitRaw + 257)) with
                            | none => simp [hlt] at h
                            | some lt =>
                                cases hdt : buildHuffTable .dist (allLens.drop (hlitRaw + 257)) with
                                | none => simp [hlt, hdt] at h
                                | some dt =>
                                    simp only [hlt, hdt, Option.some.injEq, Prod.mk.injEq] at h
                                    obtain ⟨rfl, rfl, rfl⟩ := h
                                    have ⟨hp1, _⟩ := readBitsLSB_progress h1
                                    have ⟨hp2, _⟩ := readBitsLSB_progress h2
                                    have ⟨hp3, _⟩ := readBitsLSB_progress h3
                                    have ⟨hpPre, _⟩ := readPrecodeLens_progress hpre
                                    have ⟨hpPren, _⟩ := decodeCodeLengths_progress hcl
                                    simp only [
                                      readBitsLSB_eq_of_bitEqFrom heq hlo (by omega) (by omega) h1,
                                      readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) h2,
                                      readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) h3,
                                      hbad, ↓reduceIte]
                                    change (match readPrecodeLens bs₂ p3 (hclenRaw + 4) with | _ => _) = _
                                    unfold readPrecodeLens
                                    simp only [
                                      readPrecodeLensLoop_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hpre,
                                      hpt]
                                    change (match decodeCodeLengths preTbl bs₂ pPre
                                      ((hlitRaw + 257) + (hdistRaw + 1)) with | _ => _) = _
                                    unfold decodeCodeLengths
                                    simp only [
                                      decodeCodeLengthsLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hcl,
                                      hlt, hdt]

private theorem decodeDynamicBodyLoop_eq_of_bitEqFrom {litTbl distTbl : HuffTable}
    {bs₁ bs₂ : List UInt8} :
    ∀ {lo hi fuel bitPos next : Nat} {syms : List LZ77Symbol},
      bitEqFrom bs₁ bs₂ lo hi → lo ≤ bitPos → next ≤ hi → next ≤ bs₂.length * 8 →
      decodeDynamicBodyLoop litTbl distTbl bs₁ fuel bitPos = some (next, syms) →
      decodeDynamicBodyLoop litTbl distTbl bs₂ fuel bitPos = some (next, syms)
  | _, _, 0, _, _, _, _, _, _, _, h => by cases h
  | _, _, fuel + 1, bitPos, next, syms, heq, hlo, hhi, hlen, h => by
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs₁) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p; simp only [hll] at h
          have ⟨hbp1, _⟩ := decodeHuff_progress hll
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs₁ fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨ep, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ⟨hp1e, _, _, _⟩ := decodeDynamicBodyLoop_spec litTbl distTbl bs₁ hrec
                simp only [decodeHuff_eq_of_bitEqFrom heq hlo (by omega) hll, hlt, ↓reduceIte,
                  decodeDynamicBodyLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hrec]
          · rw [ite_eq_right hlt] at h
            by_cases he : (sym == 256) = true
            · rw [ite_eq_left he] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              simp only [decodeHuff_eq_of_bitEqFrom heq hlo hhi hll, hlt, he, ↓reduceIte]
            · rw [ite_eq_right he] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q; simp only [hlbe] at h
                  cases hex : readBitsLSB bs₁ p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t; simp only [hex] at h
                      cases hdist : decodeHuff distTbl (readBit bs₁) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u; simp only [hdist] at h
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v; simp only [hdbe] at h
                              cases hdex : readBitsLSB bs₁ p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w; simp only [hdex] at h
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs₁ fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      obtain ⟨ep, tail⟩ := s
                                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl⟩ := h
                                      have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                      have ⟨hp3, _⟩ := decodeHuff_progress hdist
                                      have ⟨hp4, _⟩ := readBitsLSB_progress hdex
                                      have ⟨hp4e, _, _, _⟩ := decodeDynamicBodyLoop_spec litTbl distTbl bs₁ hrec
                                      simp only [decodeHuff_eq_of_bitEqFrom heq hlo (by omega) hll,
                                        hlt, he, Bool.false_eq_true, ↓reduceIte, hlbe,
                                        readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hex,
                                        decodeHuff_eq_of_bitEqFrom heq (by omega) (by omega) hdist,
                                        hdbe,
                                        readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) hdex,
                                        decodeDynamicBodyLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hrec]

private theorem decodeDynamicBodyLoop_exact_fuel' {litTbl distTbl : HuffTable} {bs : List UInt8} :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeDynamicBodyLoop litTbl distTbl bs fuel bitPos = some (next, syms) →
      decodeDynamicBodyLoop litTbl distTbl bs (next - bitPos) bitPos = some (next, syms)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      have ⟨hlt, _, _, _⟩ := decodeDynamicBodyLoop_spec litTbl distTbl bs h
      rw [show next - bitPos = (next - bitPos - 1) + 1 by omega]
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p; simp only [hll] at h ⊢
          have ⟨hp1, _⟩ := decodeHuff_progress hll
          by_cases hsym : sym < 256
          · rw [ite_eq_left hsym] at h ⊢
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨ep, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ih := decodeDynamicBodyLoop_exact_fuel' hrec
                simp only [decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                  (by omega : ep - p1 ≤ ep - bitPos - 1) ih]
          · rw [ite_eq_right hsym] at h ⊢
            by_cases he : (sym == 256) = true
            · rw [ite_eq_left he] at h ⊢; exact h
            · rw [ite_eq_right he] at h ⊢
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q; simp only [hlbe] at h ⊢
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t; simp only [hex] at h ⊢
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u; simp only [hdist] at h ⊢
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v; simp only [hdbe] at h ⊢
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w; simp only [hdex] at h ⊢
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      obtain ⟨ep, tail⟩ := s
                                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl⟩ := h
                                      have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                      have ⟨hp3, _⟩ := decodeHuff_progress hdist
                                      have ⟨hp4, _⟩ := readBitsLSB_progress hdex
                                      have ih := decodeDynamicBodyLoop_exact_fuel' hrec
                                      simp only [decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                                        (by omega : ep - p4 ≤ ep - bitPos - 1) ih]

private theorem decodeDynamicBlock_eq_of_bitEqFrom {bs₁ bs₂ : List UInt8}
    {lo hi bitPos next : Nat} {syms : List LZ77Symbol}
    (heq : bitEqFrom bs₁ bs₂ lo hi) (hlo : lo ≤ bitPos) (hhi : next ≤ hi)
    (hlen : next ≤ bs₂.length * 8)
    (h : decodeDynamicBlock bs₁ bitPos = some (next, syms)) :
    decodeDynamicBlock bs₂ bitPos = some (next, syms) := by
  unfold decodeDynamicBlock at h ⊢
  cases hh : decodeDynamicHeader bs₁ bitPos with
  | none => simp [hh] at h
  | some p =>
      obtain ⟨pBody, litTbl, distTbl⟩ := p; simp only [hh] at h
      have ⟨h1, _⟩ := decodeDynamicHeader_progress hh
      have ⟨h2, _⟩ := decodeDynamicBody_progress h
      simp only [decodeDynamicHeader_eq_of_bitEqFrom heq hlo (by omega) (by omega) hh]
      unfold decodeDynamicBody at h ⊢
      have hex := decodeDynamicBodyLoop_exact_fuel' h
      have h2' := decodeDynamicBodyLoop_eq_of_bitEqFrom heq (by omega) hhi hlen hex
      exact decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs₂ (by omega) h2'

/-- **Concrete bit-level suffix independence (single block).** If `bs₁` and `bs₂` agree on
    bits `[s, endPos)`, decoding a block at `s` produces the exact same result on `bs₂`
    regardless of any bytes before `s` or after `endPos`. -/
theorem decodeDeflateBlockStep_suffix_only {bs₁ bs₂ : List UInt8} {s endPos : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (heq : bitEqFrom bs₁ bs₂ s endPos)
    (h : decodeDeflateBlockStep bs₁ s = some (endPos, bf, bt, syms)) :
    decodeDeflateBlockStep bs₂ s = some (endPos, bf, bt, syms) := by
  have ⟨hlt, hbd⟩ := decodeDeflateBlockStep_progress h
  have hlen2 : endPos ≤ bs₂.length * 8 := bitEqFrom_len_bound heq hlt hbd
  unfold decodeDeflateBlockStep at h ⊢
  cases hb : readBit bs₁ s with
  | none => simp [hb] at h
  | some bfinal =>
      cases ht : readBitsLSB bs₁ (s + 1) 2 with
      | none => simp [hb, ht] at h
      | some p =>
          obtain ⟨btype, p3⟩ := p
          have ⟨hp3, _⟩ := readBitsLSB_progress ht
          match btype with
          | 0 =>
              simp only [hb, ht] at h
              cases hs : decodeStoredBlock bs₁ p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  have ⟨h1, _⟩ := decodeStoredBlock_progress hs
                  simp only [readBit_eq_of_bitEqFrom heq (Nat.le_refl _) (by omega) hb,
                    readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) ht,
                    decodeStoredBlock_eq_of_bitEqFrom heq (by omega) (Nat.le_refl _) hs,
                    Option.map_some]
          | 1 =>
              simp only [hb, ht] at h
              cases hs : decodeFixedBody bs₁ p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  have ⟨h1, _⟩ := decodeFixedBody_progress hs
                  simp only [readBit_eq_of_bitEqFrom heq (Nat.le_refl _) (by omega) hb,
                    readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) ht,
                    decodeFixedBody_eq_of_bitEqFrom heq (by omega) (Nat.le_refl _) hlen2 hs,
                    Option.map_some]
          | 2 =>
              simp only [hb, ht] at h
              cases hs : decodeDynamicBlock bs₁ p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  have ⟨h1, _⟩ := decodeDynamicBlock_progress hs
                  simp only [readBit_eq_of_bitEqFrom heq (Nat.le_refl _) (by omega) hb,
                    readBitsLSB_eq_of_bitEqFrom heq (by omega) (by omega) (by omega) ht,
                    decodeDynamicBlock_eq_of_bitEqFrom heq (by omega) (Nat.le_refl _) hlen2 hs,
                    Option.map_some]
          | _ + 3 => simp [hb, ht] at h

/-- **Concrete bit-level suffix independence (multi-block `decodeUntilStop`).** If `bs₁` and
    `bs₂` agree on `[s, endPos)`, `decodeUntilStop` over `rfc1951BlockDecoder` produces the
    exact same result on `bs₂`. -/
theorem decodeUntilStop_suffix_only {bs₁ bs₂ : List UInt8} {s stop endPos : Nat}
    {bf : Bool} {syms : List LZ77Symbol}
    (heq : bitEqFrom bs₁ bs₂ s endPos)
    (h : decodeUntilStop (rfc1951BlockDecoder bs₁).toBlockDecoder s stop =
      some (endPos, bf, syms)) :
    decodeUntilStop (rfc1951BlockDecoder bs₂).toBlockDecoder s stop =
      some (endPos, bf, syms) := by
  by_cases hge : s ≥ stop
  · rw [decodeUntilStop, dite_eq_left hge] at h ⊢
    exact h
  · have hstep1 := decodeUntilStop_step_eq (rfc1951BlockDecoder bs₁).toBlockDecoder s stop (by omega)
    have hstep2 := decodeUntilStop_step_eq (rfc1951BlockDecoder bs₂).toBlockDecoder s stop (by omega)
    rw [hstep1] at h
    rw [hstep2]
    cases hst : (rfc1951BlockDecoder bs₁).toBlockDecoder.step s with
    | none => simp [hst] at h
    | some res =>
        obtain ⟨next, bfin, bt, bsyms⟩ := res
        have hst_raw : decodeDeflateBlockStep bs₁ s = some (next, bfin, bt, bsyms) := hst
        have ⟨hlt, _⟩ := decodeDeflateBlockStep_progress hst_raw
        simp only [hst] at h
        cases bfin with
        | true =>
            simp only [Option.some.injEq, Prod.mk.injEq] at h
            obtain ⟨rfl, rfl, rfl⟩ := h
            have hst2 : (rfc1951BlockDecoder bs₂).toBlockDecoder.step s =
                some (next, true, bt, bsyms) :=
              decodeDeflateBlockStep_suffix_only heq hst_raw
            simp only [hst2]
        | false =>
            cases hrec : decodeUntilStop (rfc1951BlockDecoder bs₁).toBlockDecoder next stop with
            | none => simp [hrec] at h
            | some q =>
                obtain ⟨ep, f, rest⟩ := q
                simp only [hrec, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl, rfl⟩ := h
                have hmono := decodeUntilStop_mono (rfc1951BlockDecoder bs₁).toBlockDecoder
                  next stop ep f rest hrec
                have hst2 : (rfc1951BlockDecoder bs₂).toBlockDecoder.step s =
                    some (next, false, bt, bsyms) :=
                  decodeDeflateBlockStep_suffix_only
                    (bitEqFrom_mono heq (Nat.le_refl _) hmono) hst_raw
                have hrec2 := decodeUntilStop_suffix_only
                  (bitEqFrom_mono heq (Nat.le_of_lt hlt) (Nat.le_refl _)) hrec
                simp only [hst2, hrec2, Option.map_some]
termination_by stop - s
decreasing_by
  have := decodeDeflateBlockStep_progress hst_raw
  omega

/-! ### Equivalence with `decodeDeflateStream` -/

private theorem decodeDeflateStreamLoop_to_decodeUntilStop (bs : List UInt8) :
    ∀ {fuel p stop endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel p = some (endPos, syms) →
      endPos ≤ stop →
      decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop =
        some (endPos, true, syms)
  | 0, _, _, _, _, h, _ => by cases h
  | fuel + 1, p, stop, endPos, syms, h, hle => by
      have ⟨hplt, _⟩ := decodeDeflateStreamLoop_progress bs h
      unfold decodeDeflateStreamLoop at h
      rw [decodeUntilStop_step_eq (rfc1951BlockDecoder bs).toBlockDecoder p stop (by omega)]
      cases hs : (rfc1951BlockDecoder bs).step p with
      | none => simp [hs] at h
      | some res =>
          obtain ⟨next, bf, bt, bsyms⟩ := res
          simp only [hs] at h
          have hs' : (rfc1951BlockDecoder bs).toBlockDecoder.step p =
              some (next, bf, bt, bsyms) := hs
          cases bf with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              rfl
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, tail⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl⟩ := h
                  have ih := decodeDeflateStreamLoop_to_decodeUntilStop bs hrec hle
                  simp only [ih, Option.map_some]

private theorem decodeUntilStop_final_to_decodeDeflateStreamLoop (bs : List UInt8) :
    ∀ (p stop endPos : Nat) (syms : List LZ77Symbol),
      decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop =
        some (endPos, true, syms) →
      decodeDeflateStreamLoop bs (endPos - p) p = some (endPos, syms) ∧
        endPos ≤ bs.length * 8
  | p, stop, endPos, syms, hd => by
      by_cases hge : p ≥ stop
      · rw [decodeUntilStop, dite_eq_left hge] at hd; simp at hd
      · rw [decodeUntilStop_step_eq (rfc1951BlockDecoder bs).toBlockDecoder p stop (by omega)] at hd
        cases hs : (rfc1951BlockDecoder bs).step p with
        | none =>
            have hs' : (rfc1951BlockDecoder bs).toBlockDecoder.step p = none := hs
            simp [hs'] at hd
        | some res =>
            obtain ⟨next, bf, bt, bsyms⟩ := res
            have hs' : (rfc1951BlockDecoder bs).toBlockDecoder.step p =
                some (next, bf, bt, bsyms) := hs
            simp only [hs'] at hd
            have ⟨hlt, hbd⟩ := decodeDeflateBlockStep_progress hs
            cases bf with
            | true =>
                simp only [Option.some.injEq, Prod.mk.injEq] at hd
                obtain ⟨rfl, _, rfl⟩ := hd
                refine ⟨?_, hbd⟩
                rw [show next - p = (next - p - 1) + 1 by omega]
                unfold decodeDeflateStreamLoop
                simp only [hs]
            | false =>
                cases hrec : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder next stop with
                | none => simp [hrec] at hd
                | some q =>
                    obtain ⟨ep, f, tail⟩ := q
                    simp only [hrec, Option.map_some, Option.some.injEq, Prod.mk.injEq] at hd
                    obtain ⟨rfl, rfl, rfl⟩ := hd
                    have ⟨hloop, hbd'⟩ :=
                      decodeUntilStop_final_to_decodeDeflateStreamLoop bs next stop ep tail hrec
                    have hmono := decodeUntilStop_mono (rfc1951BlockDecoder bs).toBlockDecoder
                      next stop ep true tail hrec
                    refine ⟨?_, hbd'⟩
                    rw [show ep - p = (ep - p - 1) + 1 by omega]
                    unfold decodeDeflateStreamLoop
                    simp only [hs, decodeDeflateStreamLoop_fuel_mono bs
                      (by omega : ep - next ≤ ep - p - 1) hloop]
termination_by p stop _ _ _ => stop - p
decreasing_by
  have := decodeDeflateBlockStep_progress hs
  omega

/-- Exact agreement between `runWithBoundedRetry` (when `stop ≥ bs.length * 8`) and
    `decodeDeflateStream` on complete (`bfinal = true`) streams. -/
theorem runWithBoundedRetry_eq_decodeDeflateStream (bs : List UInt8)
    (maxRetries p stop endPos : Nat) (cands : List Nat) (syms : List LZ77Symbol)
    (hstop : bs.length * 8 ≤ stop) :
    decodeDeflateStream bs p = some (endPos, syms) ↔
      ∃ retries,
        runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder
          maxRetries p stop cands = some (endPos, true, syms, retries) := by
  have heq := runWithBoundedRetry_eq_decodeUntilStop
    (rfc1951BlockDecoder bs).toBlockDecoder maxRetries p stop cands
  constructor
  · intro hds
    have ⟨_, hbd⟩ := decodeDeflateStream_progress hds
    have hd : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop =
        some (endPos, true, syms) :=
      decodeDeflateStreamLoop_to_decodeUntilStop bs hds (by omega)
    rw [hd] at heq
    cases hrun : runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder
        maxRetries p stop cands with
    | none => rw [hrun] at heq; cases heq
    | some q =>
        obtain ⟨e, f, s, r⟩ := q
        rw [hrun] at heq
        simp only [Option.map_some, Option.some.injEq, Prod.mk.injEq] at heq
        obtain ⟨rfl, rfl, rfl⟩ := heq
        exact ⟨r, rfl⟩
  · rintro ⟨retries, hrun⟩
    rw [hrun] at heq
    simp only [Option.map_some] at heq
    have ⟨hloop, hbd⟩ :=
      decodeUntilStop_final_to_decodeDeflateStreamLoop bs p stop endPos syms heq.symm
    exact decodeDeflateStreamLoop_fuel_mono bs (by omega) hloop

/-- Exact malformed-input parity: when `stop ≥ bs.length * 8`, `runWithBoundedRetry` returns
    `none` if and only if `decodeUntilStop` returns `none`, and `decodeDeflateStream` returns
    `none` iff `runWithBoundedRetry` either fails (`none`) or hits EOF without `bfinal = true`. -/
theorem runWithBoundedRetry_none_iff (bs : List UInt8)
    (maxRetries p stop : Nat) (cands : List Nat)
    (hstop : bs.length * 8 ≤ stop) :
    (runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder maxRetries p stop cands = none ↔
      decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop = none) ∧
    (decodeDeflateStream bs p = none ↔
      runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder maxRetries p stop cands = none ∨
      ∃ endPos syms retries,
        runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder
          maxRetries p stop cands = some (endPos, false, syms, retries)) := by
  refine ⟨runWithBoundedRetry_none_iff_decodeUntilStop _ maxRetries p stop cands, ?_⟩
  constructor
  · intro hnone
    cases hrun : runWithBoundedRetry (rfc1951BlockDecoder bs).toBlockDecoder
        maxRetries p stop cands with
    | none => exact Or.inl rfl
    | some q =>
        obtain ⟨e, f, s, r⟩ := q
        cases f with
        | false => exact Or.inr ⟨e, s, r, rfl⟩
        | true =>
            have hds := (runWithBoundedRetry_eq_decodeDeflateStream bs maxRetries p stop e
              cands s hstop).mpr ⟨r, hrun⟩
            rw [hnone] at hds; cases hds
  · intro hcase
    cases hds : decodeDeflateStream bs p with
    | none => rfl
    | some q =>
        obtain ⟨e, s⟩ := q
        obtain ⟨r, hr⟩ := (runWithBoundedRetry_eq_decodeDeflateStream bs maxRetries p stop e
          cands s hstop).mp hds
        rcases hcase with hnone | ⟨_, _, _, hfalse⟩
        · rw [hr] at hnone; cases hnone
        · rw [hr] at hfalse; cases hfalse

/-! ## 4. Explicit Counterexamples -/

/-- Valid RFC 1951 stored block (`BFINAL = 1`, `BTYPE = 00`) carrying `"Hi"`. -/
def storedHiBytes : List UInt8 := encodeStoredBlock true [72, 105]

/-- **Incompleteness counterexample:** `prefilterDynamicBits` returns `false` on a valid RFC 1951
    stored block that `decodeDeflateBlockStep` decodes successfully. -/
theorem prefilter_not_complete_counterexample :
    prefilterDynamicBits storedHiBytes 0 = false ∧
    (decodeDeflateBlockStep storedHiBytes 0).isSome = true := by
  decide +kernel

/-- Valid 2-block RFC 1951 stored stream whose first block payload `[4, 0, 36, 9]` contains
    bits matching a non-final dynamic header (`BFINAL = 0`, `BTYPE = 10`, `HLIT = 0`, `HDIST = 0`,
    `HCLEN = 0`) followed by 4 length-2 precode lengths (Kraft sum = 1) at non-boundary offset
    `s = 40` (byte 5). -/
def storedWithFakeDynHeader : List UInt8 :=
  encodeStoredBlock false [4, 0, 36, 9] ++ encodeStoredBlock true []

/-- **False-positive counterexample:** `prefilterDynamicBits` returns `true` at bit offset `40`
    strictly inside a valid stored block's literal payload, where `40` is NOT a true block
    boundary. -/
theorem prefilter_false_positive_counterexample :
    prefilterDynamicBits storedWithFakeDynHeader 40 = true ∧
    ¬ isTrueBoundary (rfc1951BlockDecoder storedWithFakeDynHeader).toBlockDecoder 0 40 := by
  refine ⟨by decide +kernel, ?_⟩
  have hstep : decodeDeflateBlockStep storedWithFakeDynHeader 0 =
      some (72, false, .stored,
        [4, 0, 36, 9].map LZ77Symbol.literal) := by
    have hsb := decodeStoredBlock_prefix_invariant (rest := encodeStoredBlock true [])
      (decodeStoredBlock_encodeStoredBlock false [4, 0, 36, 9] (by decide))
    have hb : readBit storedWithFakeDynHeader 0 = some false := by decide +kernel
    have ht : readBitsLSB storedWithFakeDynHeader 1 2 = some (0, 3) := by decide +kernel
    unfold decodeDeflateBlockStep
    simp only [hb, ht]
    change (decodeStoredBlock (encodeStoredBlock false [4, 0, 36, 9] ++
      encodeStoredBlock true []) 3).map _ = _
    rw [hsb]
    rfl
  intro htb
  rcases trueBoundary_step_gap (rfc1951BlockDecoder storedWithFakeDynHeader).toBlockDecoder
    0 isTrueBoundary.base hstep htb with hle | hge <;> omega

/-- Concrete block decoder with fixed block stride `2` stopping with `bfinal = true` at
    `stopAt`. All true boundaries from `0` are even. -/
def strideTwoDecoder (stopAt : Nat) : BlockDecoder where
  step p :=
    if p < stopAt then
      some (p + 2, p + 2 ≥ stopAt, .stored, [.literal (UInt8.ofNat p)])
    else none
  progress p next bf bt syms h := by
    split at h
    · simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, _, _, _⟩ := h; omega
    · cases h

private theorem strideTwoDecoder_decode_odd (stopAt k : Nat) (h : k + 2 < stopAt) :
    decodeUntilStop (strideTwoDecoder stopAt) k (k + 1) =
      some (k + 2, false, [.literal (UInt8.ofNat k)]) := by
  rw [decodeUntilStop_step_eq (strideTwoDecoder stopAt) k (k + 1) (by omega)]
  have hst : (strideTwoDecoder stopAt).step k =
      some (k + 2, false, .stored, [.literal (UInt8.ofNat k)]) := by
    simp [strideTwoDecoder, show k < stopAt by omega, show ¬ (k + 2 ≥ stopAt) by omega]
  simp only [hst]
  rw [decodeUntilStop, dite_eq_left (by omega : k + 2 ≥ k + 1)]
  simp

private theorem retry_cap_exhaustion_aux (maxRetries : Nat) :
    ∀ (m used : Nat),
      used + m = maxRetries →
      let stopAt := 2 * maxRetries + 4
      let d := strideTwoDecoder stopAt
      let cands := (List.range (m + 1)).map (fun i => 2 * (used + i) + 1)
      ∃ endPos fin syms,
        runWithBoundedRetryAux d maxRetries used (2 * used) stopAt cands =
          some (endPos, fin, syms, maxRetries)
  | 0, used, hsum => by
      have hused : used = maxRetries := by omega
      subst hused
      intro stopAt d cands
      have h1 : d.step (2 * used) =
          some (2 * used + 2, false, .stored, [.literal (UInt8.ofNat (2 * used))]) := by
        simp [d, strideTwoDecoder, stopAt]
      have h2 : d.step (2 * used + 2) =
          some (2 * used + 4, true, .stored, [.literal (UInt8.ofNat (2 * used + 2))]) := by
        simp [d, strideTwoDecoder, stopAt]
      have hds : decodeUntilStop d (2 * used) stopAt =
          some (2 * used + 4, true,
            [.literal (UInt8.ofNat (2 * used)), .literal (UInt8.ofNat (2 * used + 2))]) := by
        rw [decodeUntilStop_step_eq d (2 * used) stopAt (by omega)]
        simp only [h1]
        rw [decodeUntilStop_step_eq d (2 * used + 2) stopAt (by omega)]
        simp only [h2, Option.map_some, List.cons_append, List.nil_append]
      exact ⟨2 * used + 4, true,
        [.literal (UInt8.ofNat (2 * used)), .literal (UInt8.ofNat (2 * used + 2))],
        by simp [cands, runWithBoundedRetryAux, hds]⟩
  | m + 1, used, hsum => by
      intro stopAt d cands
      have hcands : cands = (2 * used + 1) ::
          (List.range (m + 1)).map (fun i => 2 * ((used + 1) + i) + 1) := by
        have hrange : List.range (m + 2) = 0 :: (List.range (m + 1)).map Nat.succ :=
          List.range_succ_eq_map
        change List.map (fun i => 2 * (used + i) + 1) (List.range (m + 2)) = _
        rw [hrange, List.map_cons, List.map_map]
        have hhead : 2 * (used + 0) + 1 = 2 * used + 1 := by omega
        have htail : List.map ((fun i => 2 * (used + i) + 1) ∘ Nat.succ) (List.range (m + 1)) =
            List.map (fun i => 2 * (used + 1 + i) + 1) (List.range (m + 1)) := by
          apply List.map_congr_left; intro i _; dsimp; omega
        exact congrArg₂ List.cons hhead htail
      rw [hcands]
      unfold runWithBoundedRetryAux
      rw [ite_eq_right (by omega : ¬ used ≥ maxRetries),
          ite_eq_right (by omega : ¬ (2 * used + 1 ≤ 2 * used ∨ 2 * used + 1 ≥ stopAt))]
      have hstep' : decodeUntilStop d (2 * used) (2 * used + 1) =
          some (2 * used + 2, false, [.literal (UInt8.ofNat (2 * used))]) :=
        strideTwoDecoder_decode_odd stopAt (2 * used) (by omega)
      rw [hstep']
      have hne : ¬ (2 * used + 2 = 2 * used + 1) := by omega
      simp only [hne, ↓reduceIte]
      have hnext : 2 * used + 2 = 2 * (used + 1) := by omega
      rw [hnext]
      obtain ⟨e, f, s, hrec⟩ := retry_cap_exhaustion_aux maxRetries m (used + 1) (by omega)
      exact ⟨e, f, [.literal (UInt8.ofNat (2 * used))] ++ s, by simp [d, stopAt, hrec]⟩

/-- **Retry-cap exhaustion counterexample:** for ANY `maxRetries : Nat`, there is a concrete
    `BlockDecoder` and a list of `maxRetries + 1` odd false-positive candidate starts such that
    `runWithBoundedRetry` executes EXACTLY `maxRetries` retries and then falls back cleanly to
    exact sequential decoding (`retries = maxRetries` and identical output to `decodeUntilStop`). -/
theorem retry_cap_exhaustion_counterexample (maxRetries : Nat) :
    let stopAt := 2 * maxRetries + 4
    let d := strideTwoDecoder stopAt
    let cands := (List.range (maxRetries + 1)).map (fun i => 2 * i + 1)
    cands.length = maxRetries + 1 ∧
      ∃ endPos fin syms,
        runWithBoundedRetry d maxRetries 0 stopAt cands =
          some (endPos, fin, syms, maxRetries) ∧
        decodeUntilStop d 0 stopAt = some (endPos, fin, syms) := by
  intro stopAt d cands
  refine ⟨by simp [cands], ?_⟩
  obtain ⟨e, f, s, hrun⟩ := retry_cap_exhaustion_aux maxRetries maxRetries 0 (by omega)
  have hrun' : runWithBoundedRetry d maxRetries 0 stopAt cands = some (e, f, s, maxRetries) := by
    simpa [runWithBoundedRetry, d, stopAt, cands] using hrun
  have heq := runWithBoundedRetry_eq_decodeUntilStop d maxRetries 0 stopAt cands
  rw [hrun'] at heq
  exact ⟨e, f, s, hrun', heq.symm⟩

end Upigz.BoundaryDiscovery

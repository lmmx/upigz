import Upigz.BitDecoder

/-!
# Independent Declarative/Relational RFC 1951 & RFC 1952 Specification

Provides an independently structured, fuel-free, declarative/relational specification of
RFC 1951 (DEFLATE stored, fixed Huffman, and dynamic Huffman blocks) and RFC 1952 (gzip
header, `FHCRC`, trailer, and multi-member concatenation), together with bidirectional `↔`
equivalence proofs against the executable bit-level decoder in `Upigz.BitDecoder`.

## How this specification differs structurally from `Upigz.BitDecoder` / `Upigz.Huffman`
1. **Flat bit-stream slice semantics (`bytesToBits`, `TakesBits`, `lsbVal`, `msbVal`)**
   rather than byte-indexed bit-shift arithmetic in `readBit` / `readBitsLSB` / `readBitsMSB`.
2. **Direct weighted Kraft sum (`kraftWeightedSum`)** (`∑_{l > 0} 2^(maxBits - l)`) rather
   than the level-doubling loop `kraftCheckLoop`.
3. **Declarative Huffman prefix relation (`HuffCodeRel`)** rather than the stateful
   `decodeHuffLoop` accumulator search.
4. **Canonical RFC 1951 §3.2.6 fixed Huffman tables (`fixedLitLenEntries`, `fixedDistEntries`)**
   built from `fixedLitLenLens` / `fixedDistLens` via `buildCanonicalEntries`, proved
   equivalent to `BitDecoder`'s hardcoded 7/8/9-bit branches (`decodeFixedLitLen`,
   `decodeFixedDist`).
5. **Verbatim RFC 1951 §3.2.5 length/distance lookup tables (`rfcLengthTable`, `rfcDistTable`)**
   rather than pattern-matched functions (`lengthBaseExtra`, `distBaseExtra`).
6. **Fuel-free inductive grammar relations** (`HuffBodyRel`, `CodeLengthsRel`,
   `DeflateStreamRel`, `GzipStreamRel`) rather than fuel-bounded recursive loops.

## Scope note (honesty)
This module proves equivalence between `Upigz.BitDecoder` and an independent declarative
RFC 1951/1952 Lean specification written inside this repository. It does **not** prove
cross-equivalence to external `lean-zip`'s `Deflate.Spec.decode.go` (which is not part of
the vendored `lean/Zip/Spec/LZ77.lean` file).

Zero `sorry`, zero `admit`, zero `native_decide`, zero `bv_decide`, zero custom axioms.
-/

namespace Upigz.IndependentSpec

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.StreamIntegrity
open Upigz.Huffman
open Upigz.BitDecoder

/-! ## 1. Flat bit-stream model -/

/-- Expand a single byte into its 8 bits in RFC 1951 LSB-first order. -/
def byteToBitsLSB (b : UInt8) : List Bool :=
  [((b.toNat >>> 0) &&& 1) == 1,
   ((b.toNat >>> 1) &&& 1) == 1,
   ((b.toNat >>> 2) &&& 1) == 1,
   ((b.toNat >>> 3) &&& 1) == 1,
   ((b.toNat >>> 4) &&& 1) == 1,
   ((b.toNat >>> 5) &&& 1) == 1,
   ((b.toNat >>> 6) &&& 1) == 1,
   ((b.toNat >>> 7) &&& 1) == 1]

/-- Flatten a byte list into its complete sequence of bits in RFC 1951 stream order. -/
def bytesToBits (bs : List UInt8) : List Bool :=
  (bs.map byteToBitsLSB).flatten

/-- Interpret a bit list as an unsigned integer in LSB-first order. -/
def lsbVal : List Bool → Nat
  | [] => 0
  | b :: rest => (lsbVal rest <<< 1) ||| (if b then 1 else 0)

/-- Interpret a bit list as an unsigned integer in MSB-first order (Huffman codes). -/
def msbVal (bits : List Bool) : Nat :=
  bits.foldl (fun acc b => (acc <<< 1) ||| (if b then 1 else 0)) 0

/-- Slice relation asserting that `bits` are the `k` consecutive stream bits at `[pos, pos + k)`. -/
def TakesBits (bs : List UInt8) (pos k : Nat) (bits : List Bool) : Prop :=
  pos + k ≤ (bytesToBits bs).length ∧ bits = ((bytesToBits bs).drop pos).take k

theorem byteToBitsLSB_length (b : UInt8) : (byteToBitsLSB b).length = 8 := rfl

theorem byteToBitsLSB_getElem? (b : UInt8) (i : Nat) (hi : i < 8) :
    (byteToBitsLSB b)[i]? = some (((b.toNat >>> i) &&& 1) == 1) := by
  have : i = 0 ∨ i = 1 ∨ i = 2 ∨ i = 3 ∨ i = 4 ∨ i = 5 ∨ i = 6 ∨ i = 7 := by omega
  rcases this with rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl <;> rfl

theorem bytesToBits_length (bs : List UInt8) : (bytesToBits bs).length = bs.length * 8 := by
  induction bs with
  | nil => simp [bytesToBits]
  | cons b rest ih =>
      simp only [bytesToBits, List.map_cons, List.flatten_cons, List.length_append,
        byteToBitsLSB_length, List.length_cons] at ih ⊢
      omega

theorem bytesToBits_getElem? (bs : List UInt8) (pos : Nat) :
    (bytesToBits bs)[pos]? = readBit bs pos := by
  induction bs generalizing pos with
  | nil => simp [bytesToBits, readBit]
  | cons b rest ih =>
      simp only [bytesToBits, List.map_cons, List.flatten_cons]
      by_cases h8 : pos < 8
      · rw [List.getElem?_append_left (by rw [byteToBitsLSB_length]; exact h8)]
        rw [byteToBitsLSB_getElem? b pos h8]
        unfold readBit
        rw [show pos / 8 = 0 by omega, List.getElem?_cons_zero,
            show pos % 8 = pos by omega]
      · rw [List.getElem?_append_right (by rw [byteToBitsLSB_length]; omega)]
        rw [byteToBitsLSB_length]
        have hrec := ih (pos - 8)
        change (bytesToBits rest)[pos - 8]? = readBit (b :: rest) pos
        rw [hrec]
        unfold readBit
        rw [show pos / 8 = (pos - 8) / 8 + 1 by omega, List.getElem?_cons_succ,
            show pos % 8 = (pos - 8) % 8 by omega]

theorem takesBits_length {bs : List UInt8} {pos k : Nat} {bits : List Bool}
    (h : TakesBits bs pos k bits) : bits.length = k := by
  obtain ⟨hle, rfl⟩ := h
  simp only [List.length_take, List.length_drop]
  omega

theorem takesBits_zero {bs : List UInt8} {pos : Nat} :
    TakesBits bs pos 0 [] ↔ pos ≤ bs.length * 8 := by
  simp [TakesBits, bytesToBits_length]

theorem takesBits_one_iff {bs : List UInt8} {pos : Nat} {b : Bool} :
    TakesBits bs pos 1 [b] ↔ readBit bs pos = some b := by
  unfold TakesBits
  rw [← bytesToBits_getElem?]
  constructor
  · rintro ⟨hle, heq⟩
    have h0 : ((bytesToBits bs).drop pos).take 1 = [b] := heq.symm
    have hget := congrArg (fun l => l[0]?) h0
    simp only [List.getElem?_take_of_lt (by decide : 0 < 1), List.getElem?_drop,
      Nat.add_zero, List.getElem?_cons_zero] at hget
    exact hget
  · intro hget
    have hlt : pos < (bytesToBits bs).length := (List.getElem?_eq_some_iff.mp hget).1
    refine ⟨by omega, ?_⟩
    rw [List.drop_eq_getElem_cons hlt, List.take_succ_cons, List.take_zero]
    have hval := List.getElem?_eq_getElem hlt
    rw [hget] at hval
    rw [Option.some.inj hval.symm]

theorem takesBits_cons_iff {bs : List UInt8} {pos k : Nat} {b : Bool} {rest : List Bool} :
    TakesBits bs pos (k + 1) (b :: rest) ↔
      readBit bs pos = some b ∧ TakesBits bs (pos + 1) k rest := by
  unfold TakesBits
  rw [← bytesToBits_getElem?]
  constructor
  · rintro ⟨hle, heq⟩
    have hdrop : (bytesToBits bs).drop pos = (bytesToBits bs)[pos]'(by omega) :: (bytesToBits bs).drop (pos + 1) :=
      List.drop_eq_getElem_cons (by omega)
    rw [hdrop, List.take_succ_cons, List.cons.injEq] at heq
    refine ⟨by rw [List.getElem?_eq_getElem (by omega), heq.1], by omega, heq.2⟩
  · rintro ⟨hb, hle, hrest⟩
    have hlt : pos < (bytesToBits bs).length := (List.getElem?_eq_some_iff.mp hb).1
    have hget := List.getElem?_eq_getElem hlt
    rw [hb] at hget
    refine ⟨by omega, ?_⟩
    rw [List.drop_eq_getElem_cons hlt, List.take_succ_cons, Option.some.inj hget.symm, hrest]

theorem takesBits_snoc_iff {bs : List UInt8} {pos k : Nat} {init : List Bool} {b : Bool} :
    TakesBits bs pos (k + 1) (init ++ [b]) ↔
      TakesBits bs pos k init ∧ readBit bs (pos + k) = some b := by
  unfold TakesBits
  rw [← bytesToBits_getElem?]
  constructor
  · rintro ⟨hle, heq⟩
    have hlen_d : k < ((bytesToBits bs).drop pos).length := by rw [List.length_drop]; omega
    have hsplit : ((bytesToBits bs).drop pos).take (k + 1) =
        ((bytesToBits bs).drop pos).take k ++ [((bytesToBits bs).drop pos)[k]'hlen_d] := by
      rw [List.take_add_one, List.getElem?_eq_getElem hlen_d]
      rfl
    rw [hsplit] at heq
    have hlen_eq : init.length = (((bytesToBits bs).drop pos).take k).length := by
      have hlen := congrArg List.length heq
      simp only [List.length_append, List.length_singleton] at hlen
      omega
    have h1 := List.append_inj_left heq hlen_eq
    have hlast := List.append_inj_right heq hlen_eq
    simp only [List.cons.injEq, and_true] at hlast
    refine ⟨⟨by omega, h1⟩, ?_⟩
    rw [List.getElem?_eq_getElem (by omega)]
    rw [List.getElem_drop] at hlast
    exact congrArg some hlast.symm
  · rintro ⟨⟨hle, hinit⟩, hb⟩
    have hlt : pos + k < (bytesToBits bs).length := (List.getElem?_eq_some_iff.mp hb).1
    refine ⟨by omega, ?_⟩
    rw [List.take_add_one, ← hinit, List.getElem?_drop, hb]
    rfl

theorem readBit_iff_takesBit {bs : List UInt8} {pos : Nat} {b : Bool} :
    readBit bs pos = some b ↔ TakesBits bs pos 1 [b] :=
  takesBits_one_iff.symm

theorem readBitsLSB_iff_takesBits {bs : List UInt8} :
    ∀ {pos k v q : Nat},
      readBitsLSB bs pos k = some (v, q) ↔
        q = pos + k ∧ ∃ bits, TakesBits bs pos k bits ∧ lsbVal bits = v
  | pos, 0, v, q => by
      unfold readBitsLSB
      constructor
      · intro h
        split at h
        · rename_i hle
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          exact ⟨by omega, [], takesBits_zero.mpr hle, rfl⟩
        · cases h
      · rintro ⟨rfl, bits, htb, rfl⟩
        have hlen := takesBits_length htb
        cases bits with
        | nil =>
            have hle := takesBits_zero.mp htb
            simp [hle, lsbVal]
        | cons _ _ => simp at hlen
  | pos, k + 1, v, q => by
      unfold readBitsLSB
      constructor
      · intro h
        cases hb : readBit bs pos with
        | none => simp [hb] at h
        | some b =>
            cases hr : readBitsLSB bs (pos + 1) k with
            | none => simp [hb, hr] at h
            | some p =>
                obtain ⟨hi, nx⟩ := p
                simp only [hb, hr, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                obtain ⟨hnx, bits, htb, hval⟩ := (readBitsLSB_iff_takesBits (pos := pos + 1) (k := k)).mp hr
                exact ⟨by omega, b :: bits, takesBits_cons_iff.mpr ⟨hb, htb⟩, by simp [lsbVal, hval]⟩
      · rintro ⟨rfl, bits, htb, rfl⟩
        cases bits with
        | nil => have := takesBits_length htb; simp at this
        | cons b rest =>
            obtain ⟨hb, hrest⟩ := takesBits_cons_iff.mp htb
            have hr := (readBitsLSB_iff_takesBits (pos := pos + 1) (k := k)).mpr ⟨rfl, rest, hrest, rfl⟩
            simp only [hb, hr, lsbVal, Option.some.injEq, Prod.mk.injEq, true_and]
            omega

theorem msbVal_append_singleton (bits : List Bool) (b : Bool) :
    msbVal (bits ++ [b]) = (msbVal bits <<< 1) ||| (if b then 1 else 0) := by
  simp [msbVal, List.foldl_append]

theorem readBitsMSB_iff_takesBits {bs : List UInt8} :
    ∀ {pos k v q : Nat},
      readBitsMSB bs pos k = some (v, q) ↔
        q = pos + k ∧ ∃ bits, TakesBits bs pos k bits ∧ msbVal bits = v
  | pos, 0, v, q => by
      unfold readBitsMSB
      constructor
      · intro h
        split at h
        · rename_i hle
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          exact ⟨by omega, [], takesBits_zero.mpr hle, rfl⟩
        · cases h
      · rintro ⟨rfl, bits, htb, rfl⟩
        have hlen := takesBits_length htb
        cases bits with
        | nil =>
            have hle := takesBits_zero.mp htb
            simp [hle, msbVal]
        | cons _ _ => simp at hlen
  | pos, k + 1, v, q => by
      unfold readBitsMSB
      constructor
      · intro h
        cases hr : readBitsMSB bs pos k with
        | none => simp [hr] at h
        | some p =>
            obtain ⟨hi, mid⟩ := p
            simp only [hr] at h
            cases hb : readBit bs mid with
            | none => simp [hb] at h
            | some b =>
                simp only [hb, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                obtain ⟨hmid, bits, htb, hval⟩ := (readBitsMSB_iff_takesBits (pos := pos) (k := k)).mp hr
                refine ⟨by omega, bits ++ [b], takesBits_snoc_iff.mpr ⟨htb, hmid ▸ hb⟩, ?_⟩
                rw [msbVal_append_singleton, hval]
      · rintro ⟨rfl, bits, htb, rfl⟩
        have hlen : bits.length = k + 1 := takesBits_length htb
        have hne : bits ≠ [] := by intro h; simp [h] at hlen
        let init := bits.dropLast
        let b := bits.getLast hne
        have hsplit : bits = init ++ [b] := (List.dropLast_append_getLast hne).symm
        rw [hsplit] at htb ⊢
        obtain ⟨hinit, hb⟩ := takesBits_snoc_iff.mp htb
        have hr := (readBitsMSB_iff_takesBits (pos := pos) (k := k)).mpr ⟨rfl, init, hinit, rfl⟩
        simp only [hr, hb, msbVal_append_singleton, Option.some.injEq, Prod.mk.injEq, true_and]
        omega

theorem takesBits_unique {bs : List UInt8} {pos k : Nat} {b₁ b₂ : List Bool}
    (h₁ : TakesBits bs pos k b₁) (h₂ : TakesBits bs pos k b₂) : b₁ = b₂ :=
  h₁.2.trans h₂.2.symm

/-! ## 2. Direct weighted Kraft sum (independent of `kraftCheckLoop`) -/

/-- Direct Kraft weighted sum `∑_{l ∈ lens, l > 0} 2^(maxBits - l)`. -/
def kraftWeightedSum (lens : List Nat) (maxBits : Nat) : Nat :=
  (lens.filter (· > 0)).foldl (fun acc l => acc + 2 ^ (maxBits - l)) 0

private def kraftSumRange (lens : List Nat) (maxBits lo rem : Nat) : Nat :=
  match rem with
  | 0 => 0
  | rem' + 1 =>
      blCount lens lo * 2 ^ (maxBits - lo) + kraftSumRange lens maxBits (lo + 1) rem'

private theorem foldl_add_init (xs : List Nat) (f : Nat → Nat) (init : Nat) :
    xs.foldl (fun acc x => acc + f x) init = init + xs.foldl (fun acc x => acc + f x) 0 := by
  induction xs generalizing init with
  | nil => simp
  | cons x xs ih =>
      simp only [List.foldl_cons, Nat.zero_add]
      rw [ih (init + f x), ih (f x)]
      omega

private theorem kraftWeightedSum_eq_sum_levels (lens : List Nat) (maxBits : Nat)
    (hle : ∀ l ∈ lens, l ≤ maxBits) :
    kraftWeightedSum lens maxBits = kraftSumRange lens maxBits 1 maxBits := by
  have haux : ∀ (rem lo : Nat), 1 ≤ lo → lo + rem = maxBits + 1 →
      (lens.filter (fun l => lo ≤ l && l < lo + rem)).foldl
        (fun acc l => acc + 2 ^ (maxBits - l)) 0 =
      kraftSumRange lens maxBits lo rem := by
    intro rem
    induction rem with
    | zero =>
        intro lo _ _
        have hf : lens.filter (fun l => lo ≤ l && l < lo + 0) = [] := by
          apply List.filter_eq_nil_iff.mpr
          intro l _; simp
        rw [hf]; rfl
    | succ rem' ih =>
        intro lo hlo hsum
        have hpart : ∀ (xs : List Nat),
            (xs.filter (fun l => lo ≤ l && l < lo + (rem' + 1))).foldl
              (fun acc l => acc + 2 ^ (maxBits - l)) 0 =
            blCount xs lo * 2 ^ (maxBits - lo) +
            (xs.filter (fun l => lo + 1 ≤ l && l < (lo + 1) + rem')).foldl
              (fun acc l => acc + 2 ^ (maxBits - l)) 0 := by
          intro xs
          induction xs with
          | nil => simp [blCount]
          | cons x xs ihx =>
              unfold blCount
              by_cases hxeq : x = lo
              · subst hxeq
                have h1 : (x ≤ x && x < x + (rem' + 1)) = true := by
                  simp only [Bool.and_eq_true, decide_eq_true_eq]; omega
                have h2 : (x + 1 ≤ x && x < (x + 1) + rem') = false := by
                  simp only [Bool.and_eq_false_iff, decide_eq_false_iff_not]; left; omega
                have h3 : (x == x) = true := beq_self_eq_true x
                simp only [List.filter_cons, h1, h2, h3, ↓reduceIte, Bool.false_eq_true,
                  List.foldl_cons, Nat.zero_add]
                rw [foldl_add_init, ihx, Nat.add_mul, Nat.one_mul]
                omega
              · have h3 : (x == lo) = false := beq_false_of_ne hxeq
                by_cases hxr : lo + 1 ≤ x ∧ x < lo + 1 + rem'
                · have h1 : (lo ≤ x && x < lo + (rem' + 1)) = true := by
                    simp only [Bool.and_eq_true, decide_eq_true_eq]; omega
                  have h2 : (lo + 1 ≤ x && x < (lo + 1) + rem') = true := by
                    simp only [Bool.and_eq_true, decide_eq_true_eq]; exact hxr
                  simp only [List.filter_cons, h1, h2, h3, ↓reduceIte, Bool.false_eq_true,
                    List.foldl_cons, Nat.zero_add]
                  rw [foldl_add_init (xs.filter (fun l => lo ≤ l && l < lo + (rem' + 1))),
                      foldl_add_init (xs.filter (fun l => lo + 1 ≤ l && l < (lo + 1) + rem')),
                      ihx]
                  omega
                · have h1 : (lo ≤ x && x < lo + (rem' + 1)) = false := by
                    simp only [Bool.and_eq_false_iff, decide_eq_false_iff_not]; omega
                  have h2 : (lo + 1 ≤ x && x < (lo + 1) + rem') = false := by
                    simp only [Bool.and_eq_false_iff, decide_eq_false_iff_not]; omega
                  simp only [List.filter_cons, h1, h2, h3, Bool.false_eq_true, ↓reduceIte]
                  rw [ihx, Nat.zero_add]
        rw [hpart lens, kraftSumRange, ih (lo + 1) (by omega) (by omega)]
  have hfilt : lens.filter (· > 0) = lens.filter (fun l => 1 ≤ l && l < 1 + maxBits) := by
    apply List.filter_congr
    intro l hl
    have := hle l hl
    have : (decide (l > 0) = true) ↔ (decide (1 ≤ l) && decide (l < 1 + maxBits)) = true := by
      simp only [decide_eq_true_eq, Bool.and_eq_true]
      exact ⟨fun h => ⟨by omega, by omega⟩, fun h => by omega⟩
    exact Bool.eq_iff_iff.mpr this
  unfold kraftWeightedSum
  rw [hfilt]
  exact haux maxBits 1 (by omega) (by omega)

private theorem kraftCheckLoop_iff_kraftSumRange (lens : List Nat) (maxBits : Nat) :
    ∀ (rem lo avail : Nat),
      lo + rem = maxBits + 1 →
      ((∀ left, kraftCheckLoop lens rem lo avail = some left ↔
          kraftSumRange lens maxBits lo rem + left = avail * 2 ^ rem) ∧
       (kraftCheckLoop lens rem lo avail = none ↔
          avail * 2 ^ rem < kraftSumRange lens maxBits lo rem))
  | 0, lo, avail, _ => by
      simp [kraftCheckLoop, kraftSumRange]
      omega
  | rem' + 1, lo, avail, hsum => by
      have hpow : 2 ^ (maxBits - lo) = 2 ^ rem' := by congr 1; omega
      have hih := kraftCheckLoop_iff_kraftSumRange lens maxBits rem' (lo + 1)
        (2 * avail - blCount lens lo) (by omega)
      unfold kraftCheckLoop kraftSumRange
      rw [hpow]
      by_cases hc : blCount lens lo ≤ 2 * avail
      · rw [ite_eq_left hc]
        have hsub : (2 * avail - blCount lens lo) * 2 ^ rem' + blCount lens lo * 2 ^ rem' =
            avail * 2 ^ (rem' + 1) := by
          rw [← Nat.add_mul, Nat.sub_add_cancel hc, Nat.pow_succ]
          rw [Nat.mul_comm 2 avail, Nat.mul_assoc, Nat.mul_comm 2 (2 ^ rem')]
        constructor
        · intro left
          rw [hih.1 left]
          constructor <;> intro h <;> omega
        · rw [hih.2]
          omega
      · rw [ite_eq_right hc]
        have hmul : avail * 2 ^ (rem' + 1) < blCount lens lo * 2 ^ rem' := by
          rw [Nat.pow_succ]
          have hpos : 0 < 2 ^ rem' := Nat.pow_pos (by decide)
          have h1 : 2 * avail < blCount lens lo := by omega
          have h2 := Nat.mul_lt_mul_of_pos_right h1 hpos
          calc avail * (2 ^ rem' * 2) = (2 * avail) * 2 ^ rem' := by
                rw [Nat.mul_comm (2 ^ rem') 2, ← Nat.mul_assoc, Nat.mul_comm avail 2]
            _ < blCount lens lo * 2 ^ rem' := h2
        constructor
        · intro left
          constructor
          · intro h; cases h
          · intro h; omega
        · constructor
          · intro _; omega
          · intro _; rfl

/-- Exact equivalence between `Huffman.kraftCheck` and the direct weighted Kraft sum. -/
theorem kraftCheck_iff_kraftWeightedSum {lens : List Nat} {maxBits : Nat}
    (hle : ∀ l ∈ lens, l ≤ maxBits) :
    (∀ left, kraftCheck lens maxBits = some left ↔
      kraftWeightedSum lens maxBits + left = 2 ^ maxBits) ∧
    (kraftCheck lens maxBits = none ↔
      2 ^ maxBits < kraftWeightedSum lens maxBits) := by
  have h := kraftCheckLoop_iff_kraftSumRange lens maxBits maxBits 1 1 (by omega)
  rw [kraftWeightedSum_eq_sum_levels lens maxBits hle]
  simpa [kraftCheck] using h

/-! ## 3. Declarative Huffman prefix-match relation -/

/-- Declarative RFC 1951 MSB-first Huffman code match against `entries`. -/
def HuffCodeRel (entries : List HuffEntry) (bs : List UInt8) (p q sym : Nat) : Prop :=
  ∃ e ∈ entries,
    e.sym = sym ∧ 1 ≤ e.len ∧ q = p + e.len ∧
    ∃ bits, TakesBits bs p e.len bits ∧ msbVal bits = e.code

private theorem findExactEntry_mem_local {entries : List HuffEntry} {len code sym : Nat}
    (h : findExactEntry entries len code = some sym) :
    ⟨sym, len, code⟩ ∈ entries := by
  induction entries with
  | nil => simp [findExactEntry] at h
  | cons e rest ih =>
      unfold findExactEntry at h
      by_cases hm : (e.len == len && e.code == code) = true
      · rw [ite_eq_left hm] at h
        simp only [Bool.and_eq_true, beq_iff_eq] at hm
        have hsym : e.sym = sym := Option.some.inj h
        have : e = ⟨sym, len, code⟩ := by cases e; simp_all
        rw [← this]; exact List.mem_cons_self
      · rw [ite_eq_right hm] at h
        exact List.mem_cons_of_mem _ (ih h)

private theorem shift_or_bit_eq (a : Nat) (b : Bool) :
    (a <<< 1) ||| (if b then 1 else 0) = a * 2 + (if b then 1 else 0) := by
  rw [Nat.shiftLeft_eq, Nat.pow_one]
  cases b
  · simp
  · simp only [↓reduceIte]
    apply Nat.eq_of_testBit_eq
    intro i
    rw [Nat.testBit_or]
    cases i with
    | zero =>
        simp [Nat.testBit_eq_decide_div_mod_eq]
    | succ i' =>
        have h1 : (1 : Nat).testBit (i' + 1) = false := by
          rw [Nat.testBit_eq_decide_div_mod_eq]
          have hlt : 1 < 2 ^ (i' + 1) := by
            have := Nat.pow_le_pow_right (by decide : 0 < 2) (by omega : 1 ≤ i' + 1)
            omega
          simp [Nat.div_eq_of_lt hlt]
        have hdiv : (a * 2 + 1) / 2 ^ (i' + 1) = (a * 2) / 2 ^ (i' + 1) := by
          have hp : 2 ^ (i' + 1) = 2 * 2 ^ i' := by rw [Nat.pow_succ]; omega
          rw [hp, ← Nat.div_div_eq_div_mul, ← Nat.div_div_eq_div_mul]
          congr 1; omega
        rw [h1, Bool.or_false, Nat.testBit_eq_decide_div_mod_eq,
            Nat.testBit_eq_decide_div_mod_eq, hdiv]

private theorem decodeHuffLoop_to_msbVal {entries : List HuffEntry} {bs : List UInt8} :
    ∀ (rem len acc bitPos sym next : Nat) (pref : List Bool),
      msbVal pref = acc →
      pref.length = len →
      decodeHuffLoop entries (readBit bs) rem len acc bitPos = some (sym, next) →
      ∃ e ∈ entries, e.sym = sym ∧ len < e.len ∧ next = bitPos + (e.len - len) ∧
        ∃ suf, TakesBits bs bitPos (e.len - len) suf ∧ msbVal (pref ++ suf) = e.code
  | 0, _, _, _, _, _, _, _, _, h => by simp [decodeHuffLoop] at h
  | rem' + 1, len, acc, bitPos, sym, next, pref, hacc, hplen, h => by
      unfold decodeHuffLoop at h
      cases hb : readBit bs bitPos with
      | none => simp [hb] at h
      | some b =>
          simp only [hb] at h
          have hacc' : msbVal (pref ++ [b]) = acc * 2 + (if b then 1 else 0) := by
            rw [msbVal_append_singleton, hacc, shift_or_bit_eq]
          cases hf : findExactEntry entries (len + 1) (acc * 2 + (if b then 1 else 0)) with
          | some s =>
              simp only [hf, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hmem := findExactEntry_mem_local hf
              refine ⟨⟨s, len + 1, acc * 2 + (if b then 1 else 0)⟩, hmem, rfl, ?_, ?_,
                [b], ?_, hacc'⟩
              · dsimp only; omega
              · dsimp only; omega
              · simpa [Nat.add_sub_cancel_left] using takesBits_one_iff.mpr hb
          | none =>
              simp only [hf] at h
              obtain ⟨e, hm, hsym, hlen, hnx, suf, htb, hcode⟩ :=
                decodeHuffLoop_to_msbVal rem' (len + 1) (acc * 2 + (if b then 1 else 0))
                  (bitPos + 1) sym next (pref ++ [b]) hacc' (by simp [hplen]) h
              refine ⟨e, hm, hsym, by omega, by omega, b :: suf, ?_, by simpa [List.append_assoc] using hcode⟩
              rw [show e.len - len = (e.len - (len + 1)) + 1 by omega]
              exact takesBits_cons_iff.mpr ⟨hb, htb⟩

theorem msbBit_msbVal {bits : List Bool} {i : Nat} (hi : i < bits.length) :
    msbBit (msbVal bits) bits.length i = bits[i] := by
  have haux : ∀ (xs : List Bool) (acc : Nat) (j : Nat) (hj : j < xs.length),
      (((xs.foldl (fun a b => (a <<< 1) ||| (if b then 1 else 0)) acc) >>> (xs.length - 1 - j)) &&& 1 == 1) =
      xs[j]'hj := by
    intro xs
    induction xs with
    | nil => intro _ _ hj; simp at hj
    | cons x xs ih =>
        intro acc j hj
        cases j with
        | zero =>
            simp only [List.length_cons, Nat.add_sub_cancel, Nat.sub_zero, List.foldl_cons,
              List.getElem_cons_zero]
            have hshift : ∀ (ys : List Bool) (a : Nat),
                ((ys.foldl (fun u b => (u <<< 1) ||| (if b then 1 else 0)) a) >>> ys.length) = a := by
              intro ys
              induction ys with
              | nil => intro a; simp
              | cons y ys ihy =>
                  intro a
                  simp only [List.foldl_cons, List.length_cons]
                  rw [Nat.shiftRight_add, ihy, shift_or_bit_eq, Nat.shiftRight_eq_div_pow, Nat.pow_one]
                  cases y <;> simp
                  omega
            rw [hshift, shift_or_bit_eq]
            cases x <;> simp
        | succ j' =>
            simp only [List.length_cons, List.foldl_cons, List.getElem_cons_succ]
            have hj' : j' < xs.length := by simp [List.length_cons] at hj; omega
            rw [show xs.length + 1 - 1 - (j' + 1) = xs.length - 1 - j' by omega]
            exact ih ((acc <<< 1) ||| (if x then 1 else 0)) j' hj'
  unfold msbBit
  exact haux bits 0 i hi

/-- Exact equivalence between `Huffman.decodeHuff` and the declarative `HuffCodeRel`
    for every validated canonical table built by `buildHuffTable`. -/
theorem decodeHuff_iff_HuffCodeRel {kind : TreeKind} {lens : List Nat} {tbl : HuffTable}
    (htbl : buildHuffTable kind lens = some tbl) (bs : List UInt8) (p q sym : Nat) :
    decodeHuff tbl (readBit bs) p = some (sym, q) ↔ HuffCodeRel tbl.entries bs p q sym := by
  constructor
  · intro h
    obtain ⟨e, hm, hsym, hlen, hnx, suf, htb, hcode⟩ :=
      decodeHuffLoop_to_msbVal tbl.maxBits 0 0 p sym q [] rfl rfl h
    exact ⟨e, hm, hsym, by omega, by omega, suf, by simpa using htb, by simpa using hcode⟩
  · rintro ⟨e, hm, rfl, hlenPos, rfl, bits, htb, hcode⟩
    have hpf := buildHuffTable_prefix_free htbl
    have hval := buildHuffTable_entries_valid htbl
    have hlenMax := (hval e hm).2.1
    have hbitsLen := takesBits_length htb
    refine decodeHuff_encodeCode hpf (fun e' he' => (hval e' he').2.2.1) hm hlenPos hlenMax ?_
    intro i hi
    have hget : readBit bs (p + i) = some bits[i] := by
      rw [← bytesToBits_getElem?]
      have hdrop := congrArg (fun l => l[i]?) htb.2
      simp only [List.getElem?_take_of_lt (by omega : i < e.len), List.getElem?_drop] at hdrop
      have : bits[i]? = some bits[i] := List.getElem?_eq_getElem (by omega)
      rw [this] at hdrop
      exact hdrop.symm
    rw [hget, ← hcode]
    congr 1
    simpa [hbitsLen] using (msbBit_msbVal (bits := bits) (i := i) (by omega)).symm

/-! ## 4. Independent RFC 1951 §3.2.6 canonical fixed Huffman tables -/

/-- RFC 1951 §3.2.6 fixed distance code lengths (32 codes of length 5). -/
def fixedDistLens : List Nat := List.replicate 32 5

/-- Canonical fixed Huffman literal/length entries (`0..=285`, excluding reserved `286..=287`). -/
def fixedLitLenEntries : List HuffEntry :=
  (buildCanonicalEntries fixedLitLenLens 15).filter (fun e => decide (e.sym ≤ 285))

/-- Canonical fixed Huffman distance entries (`0..=29`, excluding reserved `30..=31`). -/
def fixedDistEntries : List HuffEntry :=
  (buildCanonicalEntries fixedDistLens 5).filter (fun e => decide (e.sym ≤ 29))

/-- Algebraic helper for `assignLevel` on a constant run matching `l`. -/
private theorem assignLevel_replicate_eq (l : Nat) :
    ∀ (n nextCode symIdx : Nat),
      assignLevel l nextCode symIdx (List.replicate n l) =
        (nextCode + n, List.ofFn fun (i : Fin n) => ⟨symIdx + i.val, l, nextCode + i.val⟩)
  | 0, nextCode, symIdx => by simp [assignLevel]
  | n + 1, nextCode, symIdx => by
      simp only [List.replicate_succ, assignLevel, beq_self_eq_true, ↓reduceIte]
      rw [assignLevel_replicate_eq l n (nextCode + 1) (symIdx + 1)]
      apply Prod.ext
      · omega
      · rw [List.ofFn_succ]
        simp only [Fin.val_zero, Nat.add_zero, List.cons.injEq, true_and]
        congr 1
        funext i
        simp only [Fin.val_succ]
        congr 1 <;> omega

private theorem assignLevel_replicate_ne' (n a l nextCode symIdx : Nat) (h : a ≠ l) :
    assignLevel l nextCode symIdx (List.replicate n a) = (nextCode, []) := by
  induction n generalizing symIdx with
  | zero => rfl
  | succ n ih =>
      simp [List.replicate_succ, assignLevel, beq_false_of_ne h, ih]

private theorem assignLevel_append' (l nextCode symIdx : Nat) (xs ys : List Nat) :
    assignLevel l nextCode symIdx (xs ++ ys) =
      let p₁ := assignLevel l nextCode symIdx xs
      let p₂ := assignLevel l p₁.1 (symIdx + xs.length) ys
      (p₂.1, p₁.2 ++ p₂.2) := by
  induction xs generalizing nextCode symIdx with
  | nil => simp [assignLevel]
  | cons x xs ih =>
      simp only [List.cons_append, List.length_cons]
      by_cases hx : (x == l) = true
      · simp only [assignLevel, hx, ↓reduceIte]
        have h := ih (nextCode + 1) (symIdx + 1)
        rw [show (symIdx + 1) + xs.length = symIdx + (xs.length + 1) by omega] at h
        rw [h]; simp
      · simp only [assignLevel, hx, Bool.false_eq_true, ↓reduceIte]
        have h := ih nextCode (symIdx + 1)
        rw [show (symIdx + 1) + xs.length = symIdx + (xs.length + 1) by omega] at h
        exact h

private theorem buildCanonicalEntriesLoop_succ (lens : List Nat) (rem l nc : Nat) :
    buildCanonicalEntriesLoop lens (rem + 1) l nc =
      let p := assignLevel l nc 0 lens
      p.2 ++ buildCanonicalEntriesLoop lens rem (l + 1) (p.1 * 2) := rfl

/-- Closed-form membership characterization of RFC 1951 §3.2.6 `fixedLitLenEntries`. -/
theorem mem_fixedLitLenEntries_iff (e : HuffEntry) :
    e ∈ fixedLitLenEntries ↔
      (e.len = 7 ∧ 256 ≤ e.sym ∧ e.sym ≤ 279 ∧ e.code = e.sym - 256) ∨
      (e.len = 8 ∧ e.sym ≤ 143 ∧ e.code = 48 + e.sym) ∨
      (e.len = 8 ∧ 280 ≤ e.sym ∧ e.sym ≤ 285 ∧ e.code = 192 + (e.sym - 280)) ∨
      (e.len = 9 ∧ 144 ≤ e.sym ∧ e.sym ≤ 255 ∧ e.code = 400 + (e.sym - 144)) := by
  have hassign_of : ∀ (l nextCode : Nat),
      l ≠ 7 → l ≠ 8 → l ≠ 9 →
      assignLevel l nextCode 0 fixedLitLenLens = (nextCode, []) := by
    intro l nc h7 h8 h9
    unfold fixedLitLenLens
    simp only [assignLevel_append',
      assignLevel_replicate_ne' 144 8 l _ _ (Ne.symm h8),
      assignLevel_replicate_ne' 112 9 l _ _ (Ne.symm h9),
      assignLevel_replicate_ne' 24 7 l _ _ (Ne.symm h7),
      assignLevel_replicate_ne' 8 8 l _ _ (Ne.symm h8), List.append_nil]
  have h7 : assignLevel 7 0 0 fixedLitLenLens =
      (24, List.ofFn fun (i : Fin 24) => ⟨256 + i.val, 7, i.val⟩) := by
    unfold fixedLitLenLens
    simp only [assignLevel_append', List.length_append, List.length_replicate,
      assignLevel_replicate_ne' 144 8 7 _ _ (by decide),
      assignLevel_replicate_ne' 112 9 7 _ _ (by decide),
      assignLevel_replicate_ne' 8 8 7 _ _ (by decide),
      assignLevel_replicate_eq 7 24,
      List.nil_append, List.append_nil, Nat.zero_add,
      show 144 + 112 = 256 by decide]
  have h8 : assignLevel 8 48 0 fixedLitLenLens =
      (200, (List.ofFn fun (i : Fin 144) => ⟨i.val, 8, 48 + i.val⟩) ++
            (List.ofFn fun (i : Fin 8) => ⟨280 + i.val, 8, 192 + i.val⟩)) := by
    unfold fixedLitLenLens
    simp only [assignLevel_append', List.length_append, List.length_replicate,
      assignLevel_replicate_ne' 112 9 8 _ _ (by decide),
      assignLevel_replicate_ne' 24 7 8 _ _ (by decide),
      assignLevel_replicate_eq 8 144,
      assignLevel_replicate_eq 8 8,
      List.append_nil, Nat.zero_add,
      show 48 + 144 = 192 by decide, show 192 + 8 = 200 by decide,
      show 144 + 112 + 24 = 280 by decide]
  have h9 : assignLevel 9 400 0 fixedLitLenLens =
      (512, List.ofFn fun (i : Fin 112) => ⟨144 + i.val, 9, 400 + i.val⟩) := by
    unfold fixedLitLenLens
    simp only [assignLevel_append', List.length_append, List.length_replicate,
      assignLevel_replicate_ne' 144 8 9 _ _ (by decide),
      assignLevel_replicate_ne' 24 7 9 _ _ (by decide),
      assignLevel_replicate_ne' 8 8 9 _ _ (by decide),
      assignLevel_replicate_eq 9 112,
      List.nil_append, List.append_nil, Nat.zero_add,
      show 400 + 112 = 512 by decide]
  have htail : ∀ (rem l nc : Nat), 10 ≤ l →
      buildCanonicalEntriesLoop fixedLitLenLens rem l nc = [] := by
    intro rem
    induction rem with
    | zero => intro _ _ _; rfl
    | succ rem' ih =>
        intro l nc hl
        rw [buildCanonicalEntriesLoop_succ, hassign_of l nc (by omega) (by omega) (by omega)]
        simp [ih (l + 1) (nc * 2) (by omega)]
  have hcanon : buildCanonicalEntries fixedLitLenLens 15 =
      (List.ofFn fun (i : Fin 24) => ⟨256 + i.val, 7, i.val⟩) ++
      (List.ofFn fun (i : Fin 144) => ⟨i.val, 8, 48 + i.val⟩) ++
      (List.ofFn fun (i : Fin 8) => ⟨280 + i.val, 8, 192 + i.val⟩) ++
      (List.ofFn fun (i : Fin 112) => ⟨144 + i.val, 9, 400 + i.val⟩) := by
    unfold buildCanonicalEntries
    rw [buildCanonicalEntriesLoop_succ, hassign_of 1 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, hassign_of 2 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, hassign_of 3 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, hassign_of 4 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, hassign_of 5 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, hassign_of 6 0 (by decide) (by decide) (by decide)]; dsimp only
    rw [Nat.zero_mul, buildCanonicalEntriesLoop_succ, h7]; dsimp only
    rw [show 24 * 2 = 48 by decide, buildCanonicalEntriesLoop_succ, h8]; dsimp only
    rw [show 200 * 2 = 400 by decide, buildCanonicalEntriesLoop_succ, h9]; dsimp only
    rw [htail 6 10 (512 * 2) (by decide)]
    simp only [List.nil_append, List.append_nil, List.append_assoc]
  unfold fixedLitLenEntries
  rw [hcanon]
  simp only [List.mem_filter, decide_eq_true_eq, List.mem_append, List.mem_ofFn]
  cases e with
  | mk sym len code =>
      simp only
      constructor
      · rintro ⟨(((⟨⟨i, hi⟩, heq⟩ | ⟨⟨i, hi⟩, heq⟩) | ⟨⟨i, hi⟩, heq⟩) | ⟨⟨i, hi⟩, heq⟩), hle⟩
        · cases heq; exact Or.inl ⟨rfl, by omega, by omega, by omega⟩
        · cases heq; exact Or.inr (Or.inl ⟨rfl, by omega, by omega⟩)
        · cases heq; exact Or.inr (Or.inr (Or.inl ⟨rfl, by omega, by omega, by omega⟩))
        · cases heq; exact Or.inr (Or.inr (Or.inr ⟨rfl, by omega, by omega, by omega⟩))
      · rintro (⟨hlen, h1, h2, hcode⟩ | ⟨hlen, h1, hcode⟩ | ⟨hlen, h1, h2, hcode⟩ | ⟨hlen, h1, h2, hcode⟩)
        · rw [hlen, hcode]
          refine ⟨Or.inl (Or.inl (Or.inl ⟨⟨sym - 256, by omega⟩, ?_⟩)), by omega⟩
          simp only [HuffEntry.mk.injEq, and_true]; omega
        · rw [hlen, hcode]
          exact ⟨Or.inl (Or.inl (Or.inr ⟨⟨sym, by omega⟩, rfl⟩)), by omega⟩
        · rw [hlen, hcode]
          refine ⟨Or.inl (Or.inr ⟨⟨sym - 280, by omega⟩, ?_⟩), by omega⟩
          simp only [HuffEntry.mk.injEq, and_true]; omega
        · rw [hlen, hcode]
          refine ⟨Or.inr ⟨⟨sym - 144, by omega⟩, ?_⟩, by omega⟩
          simp only [HuffEntry.mk.injEq, and_true]; omega

/-- Closed-form membership characterization of RFC 1951 §3.2.6 `fixedDistEntries`. -/
theorem mem_fixedDistEntries_iff (e : HuffEntry) :
    e ∈ fixedDistEntries ↔ e.len = 5 ∧ e.sym ≤ 29 ∧ e.code = e.sym := by
  have hcanon : buildCanonicalEntries fixedDistLens 5 =
      List.ofFn fun (i : Fin 32) => ⟨i.val, 5, i.val⟩ := by
    unfold buildCanonicalEntries fixedDistLens
    unfold buildCanonicalEntriesLoop
    rw [assignLevel_replicate_ne' 32 5 1 0 0 (by decide)]; dsimp only
    rw [Nat.zero_mul]
    unfold buildCanonicalEntriesLoop
    rw [assignLevel_replicate_ne' 32 5 2 0 0 (by decide)]; dsimp only
    rw [Nat.zero_mul]
    unfold buildCanonicalEntriesLoop
    rw [assignLevel_replicate_ne' 32 5 3 0 0 (by decide)]; dsimp only
    rw [Nat.zero_mul]
    unfold buildCanonicalEntriesLoop
    rw [assignLevel_replicate_ne' 32 5 4 0 0 (by decide)]; dsimp only
    rw [Nat.zero_mul]
    unfold buildCanonicalEntriesLoop
    rw [assignLevel_replicate_eq 5 32 0 0]; dsimp only
    simp only [buildCanonicalEntriesLoop, Nat.zero_add, List.nil_append, List.append_nil]
  unfold fixedDistEntries
  rw [hcanon]
  simp only [List.mem_filter, decide_eq_true_eq, List.mem_ofFn]
  cases e with
  | mk sym len code =>
      simp only
      constructor
      · rintro ⟨⟨⟨i, hi⟩, heq⟩, hle⟩
        cases heq; exact ⟨rfl, by omega, rfl⟩
      · rintro ⟨rfl, hsym, hcode⟩
        rw [hcode]
        exact ⟨⟨⟨sym, by omega⟩, rfl⟩, hsym⟩

private theorem msbVal_lt_pow2 (bits : List Bool) : msbVal bits < 2 ^ bits.length := by
  have hstep : ∀ (xs : List Bool) (acc k : Nat),
      acc < 2 ^ k →
      xs.foldl (fun a b => (a <<< 1) ||| (if b then 1 else 0)) acc < 2 ^ (k + xs.length) := by
    intro xs
    induction xs with
    | nil => intro acc k h; simpa using h
    | cons x xs ih =>
        intro acc k h
        simp only [List.foldl_cons, List.length_cons]
        have h1 : (acc <<< 1) ||| (if x then 1 else 0) < 2 ^ (k + 1) := by
          rw [shift_or_bit_eq, Nat.pow_succ]
          cases x <;> simp
          · omega
          · omega
        rw [show k + (xs.length + 1) = (k + 1) + xs.length by omega]
        exact ih _ (k + 1) h1
  unfold msbVal
  simpa using hstep bits 0 0 (by decide)

private theorem msbVal_eq_iff_parts {bits : List Bool} {b : Bool} :
    msbVal (bits ++ [b]) / 2 = msbVal bits ∧ msbVal (bits ++ [b]) % 2 = (if b then 1 else 0) := by
  rw [msbVal_append_singleton, shift_or_bit_eq]
  cases b <;> (simp; try omega)

/-- Equivalence between `BitDecoder.decodeFixedLitLen`'s hardcoded 7/8/9-bit branches
    and the canonical RFC 1951 §3.2.6 table `fixedLitLenEntries`. -/
theorem decodeFixedLitLen_iff_canonical (bs : List UInt8) (p q sym : Nat) :
    decodeFixedLitLen bs p = some (q, sym) ↔ HuffCodeRel fixedLitLenEntries bs p q sym := by
  constructor
  · intro h
    unfold decodeFixedLitLen at h
    cases h7 : readBitsMSB bs p 7 with
    | none => simp [h7] at h
    | some r7 =>
        obtain ⟨c7, p7⟩ := r7
        simp only [h7] at h
        obtain ⟨hp7, b7, htb7, hc7⟩ := (readBitsMSB_iff_takesBits (pos := p) (k := 7)).mp h7
        subst hp7
        by_cases hle23 : c7 ≤ 23
        · rw [ite_eq_left hle23] at h
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          exact ⟨⟨256 + c7, 7, c7⟩, (mem_fixedLitLenEntries_iff ⟨256 + c7, 7, c7⟩).mpr
            (Or.inl ⟨rfl, by dsimp; omega, by dsimp; omega, by dsimp; omega⟩),
            rfl, by dsimp; decide, rfl, b7, htb7, hc7⟩
        · rw [ite_eq_right hle23] at h
          cases hb8 : readBit bs (p + 7) with
          | none => simp [hb8] at h
          | some b8 =>
              simp only [hb8] at h
              set c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
              have htb8 : TakesBits bs p 8 (b7 ++ [b8]) := takesBits_snoc_iff.mpr ⟨htb7, hb8⟩
              have hc8 : msbVal (b7 ++ [b8]) = c8 := by rw [msbVal_append_singleton, hc7]
              by_cases hc8a : (48 ≤ c8 && c8 ≤ 191) = true
              · rw [ite_eq_left hc8a] at h
                simp only [Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                simp only [Bool.and_eq_true, decide_eq_true_eq] at hc8a
                exact ⟨⟨c8 - 48, 8, c8⟩, (mem_fixedLitLenEntries_iff ⟨c8 - 48, 8, c8⟩).mpr
                  (Or.inr (Or.inl ⟨rfl, by dsimp; omega, by dsimp; omega⟩)),
                  rfl, by dsimp; decide, rfl, b7 ++ [b8], htb8, hc8⟩
              · rw [ite_eq_right hc8a] at h
                by_cases hc8b : (192 ≤ c8 && c8 ≤ 197) = true
                · rw [ite_eq_left hc8b] at h
                  simp only [Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl⟩ := h
                  simp only [Bool.and_eq_true, decide_eq_true_eq] at hc8b
                  exact ⟨⟨280 + (c8 - 192), 8, c8⟩, (mem_fixedLitLenEntries_iff ⟨280 + (c8 - 192), 8, c8⟩).mpr
                    (Or.inr (Or.inr (Or.inl ⟨rfl, by dsimp; omega, by dsimp; omega, by dsimp; omega⟩))),
                    rfl, by dsimp; decide, rfl, b7 ++ [b8], htb8, hc8⟩
                · rw [ite_eq_right hc8b] at h
                  by_cases hc8c : (198 ≤ c8 && c8 ≤ 199) = true
                  · rw [ite_eq_left hc8c] at h; cases h
                  · rw [ite_eq_right hc8c] at h
                    cases hb9 : readBit bs (p + 7 + 1) with
                    | none => simp [hb9] at h
                    | some b9 =>
                        simp only [hb9] at h
                        set c9 := (c8 <<< 1) ||| (if b9 then 1 else 0)
                        have htb9 : TakesBits bs p 9 ((b7 ++ [b8]) ++ [b9]) :=
                          takesBits_snoc_iff.mpr ⟨htb8, by simpa [Nat.add_assoc] using hb9⟩
                        have hc9 : msbVal ((b7 ++ [b8]) ++ [b9]) = c9 := by
                          rw [msbVal_append_singleton, hc8]
                        by_cases hc9a : (400 ≤ c9 && c9 ≤ 511) = true
                        · rw [ite_eq_left hc9a] at h
                          simp only [Option.some.injEq, Prod.mk.injEq] at h
                          obtain ⟨rfl, rfl⟩ := h
                          simp only [Bool.and_eq_true, decide_eq_true_eq] at hc9a
                          exact ⟨⟨144 + (c9 - 400), 9, c9⟩, (mem_fixedLitLenEntries_iff ⟨144 + (c9 - 400), 9, c9⟩).mpr
                            (Or.inr (Or.inr (Or.inr ⟨rfl, by dsimp; omega, by dsimp; omega, by dsimp; omega⟩))),
                            rfl, by dsimp; decide, by dsimp, (b7 ++ [b8]) ++ [b9], htb9, hc9⟩
                        · rw [ite_eq_right hc9a] at h; cases h
  · rintro ⟨e, hm, rfl, _, rfl, bits, htb, hcode⟩
    have hmem := (mem_fixedLitLenEntries_iff e).mp hm
    rcases hmem with ⟨hlen, h1, h2, hc⟩ | ⟨hlen, h1, hc⟩ | ⟨hlen, h1, h2, hc⟩ | ⟨hlen, h1, h2, hc⟩
    · rw [hlen] at htb ⊢
      have h7 := (readBitsMSB_iff_takesBits (pos := p) (k := 7)).mpr ⟨rfl, bits, htb, hcode⟩
      unfold decodeFixedLitLen
      rw [h7]; dsimp only
      rw [ite_eq_left (by omega : e.code ≤ 23)]
      apply congrArg some; apply Prod.ext <;> omega
    · rw [hlen] at htb ⊢
      have hbl := takesBits_length htb
      have hne : bits ≠ [] := by intro h; simp [h] at hbl
      let b7 := bits.dropLast
      let b8 := bits.getLast hne
      have hsp : bits = b7 ++ [b8] := (List.dropLast_append_getLast hne).symm
      rw [hsp] at htb hcode
      obtain ⟨htb7, hb8⟩ := takesBits_snoc_iff.mp htb
      have h7 := (readBitsMSB_iff_takesBits (pos := p) (k := 7)).mpr ⟨rfl, b7, htb7, rfl⟩
      have hdiv := msbVal_eq_iff_parts (bits := b7) (b := b8)
      rw [hcode] at hdiv
      have hc8_eq : (msbVal b7 <<< 1) ||| (if b8 then 1 else 0) = e.code := by
        rw [← msbVal_append_singleton, hcode]
      unfold decodeFixedLitLen
      rw [h7]; dsimp only
      rw [ite_eq_right (by omega : ¬ msbVal b7 ≤ 23), hb8]
      dsimp only
      rw [hc8_eq, ite_eq_left (by simp; omega : (48 ≤ e.code && e.code ≤ 191) = true)]
      apply congrArg some; apply Prod.ext <;> omega
    · rw [hlen] at htb ⊢
      have hbl := takesBits_length htb
      have hne : bits ≠ [] := by intro h; simp [h] at hbl
      let b7 := bits.dropLast
      let b8 := bits.getLast hne
      have hsp : bits = b7 ++ [b8] := (List.dropLast_append_getLast hne).symm
      rw [hsp] at htb hcode
      obtain ⟨htb7, hb8⟩ := takesBits_snoc_iff.mp htb
      have h7 := (readBitsMSB_iff_takesBits (pos := p) (k := 7)).mpr ⟨rfl, b7, htb7, rfl⟩
      have hdiv := msbVal_eq_iff_parts (bits := b7) (b := b8)
      rw [hcode] at hdiv
      have hc8_eq : (msbVal b7 <<< 1) ||| (if b8 then 1 else 0) = e.code := by
        rw [← msbVal_append_singleton, hcode]
      unfold decodeFixedLitLen
      rw [h7]; dsimp only
      rw [ite_eq_right (by omega : ¬ msbVal b7 ≤ 23), hb8]
      dsimp only
      rw [hc8_eq, ite_eq_right (by simp; omega : ¬ (48 ≤ e.code && e.code ≤ 191) = true),
          ite_eq_left (by simp; omega : (192 ≤ e.code && e.code ≤ 197) = true)]
      apply congrArg some; apply Prod.ext <;> omega
    · rw [hlen] at htb ⊢
      have hbl := takesBits_length htb
      have hne9 : bits ≠ [] := by intro h; simp [h] at hbl
      let p8 := bits.dropLast
      let b9 := bits.getLast hne9
      have hsp9 : bits = p8 ++ [b9] := (List.dropLast_append_getLast hne9).symm
      rw [hsp9] at htb hcode
      obtain ⟨htb8, hb9⟩ := takesBits_snoc_iff.mp htb
      have hbl8 := takesBits_length htb8
      have hne8 : p8 ≠ [] := by intro h; simp [h] at hbl8
      let b7 := p8.dropLast
      let b8 := p8.getLast hne8
      have hsp8 : p8 = b7 ++ [b8] := (List.dropLast_append_getLast hne8).symm
      rw [hsp8] at htb8 hcode
      obtain ⟨htb7, hb8⟩ := takesBits_snoc_iff.mp htb8
      have h7 := (readBitsMSB_iff_takesBits (pos := p) (k := 7)).mpr ⟨rfl, b7, htb7, rfl⟩
      have hdiv9 := msbVal_eq_iff_parts (bits := b7 ++ [b8]) (b := b9)
      have hdiv8 := msbVal_eq_iff_parts (bits := b7) (b := b8)
      rw [hcode] at hdiv9
      have hc8_eq : (msbVal b7 <<< 1) ||| (if b8 then 1 else 0) = e.code / 2 := by
        rw [← msbVal_append_singleton, ← hdiv9.1]
      have hc9_eq : ((e.code / 2) <<< 1) ||| (if b9 then 1 else 0) = e.code := by
        rw [hdiv9.1, ← msbVal_append_singleton, hcode]
      unfold decodeFixedLitLen
      rw [h7]; dsimp only
      rw [ite_eq_right (by omega : ¬ msbVal b7 ≤ 23), hb8]
      dsimp only
      rw [hc8_eq,
          ite_eq_right (by simp; omega : ¬ (48 ≤ e.code / 2 && e.code / 2 ≤ 191) = true),
          ite_eq_right (by simp; omega : ¬ (192 ≤ e.code / 2 && e.code / 2 ≤ 197) = true),
          ite_eq_right (by simp; omega : ¬ (198 ≤ e.code / 2 && e.code / 2 ≤ 199) = true),
          hb9]
      dsimp only
      rw [hc9_eq, ite_eq_left (by simp; omega : (400 ≤ e.code && e.code ≤ 511) = true)]
      apply congrArg some; apply Prod.ext <;> omega

/-! ## 5. Verbatim RFC 1951 §3.2.5 length & distance lookup tables -/

/-- Verbatim RFC 1951 §3.2.5 length `(base, extraBits)` table for symbols `257..=285`. -/
def rfcLengthTable : List (Nat × Nat) :=
  [(3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0),
   (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2), (31, 2),
   (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4),
   (131, 5), (163, 5), (195, 5), (227, 5), (258, 0)]

/-- Verbatim RFC 1951 §3.2.5 distance `(base, extraBits)` table for codes `0..=29`. -/
def rfcDistTable : List (Nat × Nat) :=
  [(1, 0), (2, 0), (3, 0), (4, 0), (5, 1), (7, 1), (9, 2), (13, 2),
   (17, 3), (25, 3), (33, 4), (49, 4), (65, 5), (97, 5), (129, 6), (193, 6),
   (257, 7), (385, 7), (513, 8), (769, 8), (1025, 9), (1537, 9), (2049, 10), (3073, 10),
   (4097, 11), (6145, 11), (8193, 12), (12289, 12), (16385, 13), (24577, 13)]

theorem lengthBaseExtra_eq_rfcTable (sym : Nat) :
    lengthBaseExtra sym =
      if 257 ≤ sym then rfcLengthTable[sym - 257]? else none := by
  by_cases h1 : sym < 257
  · rw [ite_eq_right (by omega : ¬ 257 ≤ sym)]
    unfold lengthBaseExtra; split <;> first | rfl | omega
  · by_cases h2 : sym ≤ 285
    · rw [ite_eq_left (by omega : 257 ≤ sym)]
      have hcases : sym ∈ List.range' 257 29 := List.mem_range'.mpr ⟨sym - 257, by omega, by omega⟩
      have hall : ∀ s, s ∈ List.range' 257 29 → lengthBaseExtra s = rfcLengthTable[s - 257]? := by
        decide +kernel
      exact hall sym hcases
    · rw [ite_eq_left (by omega : 257 ≤ sym)]
      rw [List.getElem?_eq_none (by simp [rfcLengthTable]; omega)]
      unfold lengthBaseExtra; split <;> first | rfl | omega

theorem distBaseExtra_eq_rfcTable (code : Nat) :
    distBaseExtra code = rfcDistTable[code]? := by
  by_cases h : code < 30
  · have hcases : code ∈ List.range 30 := List.mem_range.mpr h
    have hall : ∀ c, c ∈ List.range 30 → distBaseExtra c = rfcDistTable[c]? := by
      decide +kernel
    exact hall code hcases
  · rw [List.getElem?_eq_none (by simp [rfcDistTable]; omega)]
    unfold distBaseExtra; split <;> first | rfl | omega

/-- Equivalence between `BitDecoder.decodeFixedDist` and canonical 5-bit `fixedDistEntries`
    with verbatim `rfcDistTable`. -/
theorem decodeFixedDist_iff_canonical (bs : List UInt8) (p q dist : Nat) :
    decodeFixedDist bs p = some (q, dist) ↔
      ∃ code p1 base extraBits extraVal ebits,
        HuffCodeRel fixedDistEntries bs p p1 code ∧
        rfcDistTable[code]? = some (base, extraBits) ∧
        q = p1 + extraBits ∧
        TakesBits bs p1 extraBits ebits ∧
        lsbVal ebits = extraVal ∧
        dist = base + extraVal := by
  unfold decodeFixedDist
  constructor
  · intro h
    cases h5 : readBitsMSB bs p 5 with
    | none => simp [h5] at h
    | some r =>
        obtain ⟨code, p5⟩ := r
        simp only [h5] at h
        cases hd : distBaseExtra code with
        | none => simp [hd] at h
        | some pair =>
            obtain ⟨base, extraBits⟩ := pair
            simp only [hd] at h
            cases hex : readBitsLSB bs p5 extraBits with
            | none => simp [hex] at h
            | some r2 =>
                obtain ⟨extraVal, nx⟩ := r2
                simp only [hex, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                rw [distBaseExtra_eq_rfcTable] at hd
                have hcode_le : code ≤ 29 := by
                  have hlt := (List.getElem?_eq_some_iff.mp hd).1
                  simp [rfcDistTable] at hlt; omega
                obtain ⟨hp5, b5, htb5, hc5⟩ := (readBitsMSB_iff_takesBits (pos := p) (k := 5)).mp h5
                obtain ⟨hnx, ebits, htbe, hve⟩ := (readBitsLSB_iff_takesBits (pos := p5) (k := extraBits)).mp hex
                exact ⟨code, p5, base, extraBits, extraVal, ebits,
                  ⟨⟨code, 5, code⟩, (mem_fixedDistEntries_iff ⟨code, 5, code⟩).mpr ⟨rfl, hcode_le, rfl⟩,
                    rfl, by dsimp; decide, hp5, b5, htb5, hc5⟩,
                  hd, hnx, htbe, hve, rfl⟩
  · rintro ⟨code, p1, base, extraBits, extraVal, ebits, hcode, hrt, rfl, htbe, hve, rfl⟩
    obtain ⟨e, hm, hsym, _, hp1, b5, htb5, hc5⟩ := hcode
    obtain ⟨hlen, hle, hec⟩ := (mem_fixedDistEntries_iff e).mp hm
    subst hsym
    rw [hlen] at htb5 hp1
    rw [hec] at hc5
    have h5 := (readBitsMSB_iff_takesBits (pos := p) (k := 5)).mpr ⟨hp1, b5, htb5, hc5⟩
    have hex := (readBitsLSB_iff_takesBits (pos := p1) (k := extraBits)).mpr ⟨rfl, ebits, htbe, hve⟩
    rw [h5]; dsimp only
    rw [distBaseExtra_eq_rfcTable, hrt]; dsimp only
    rw [hex]

/-! ## 6. Fuel-free inductive RFC 1951 & RFC 1952 grammar relations -/

/-- Declarative stored block (`BTYPE = 00`) relation. -/
def StoredBlockRel (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) : Prop :=
  ∃ len nlen,
    let bp := (p + 7) / 8
    readU16LE bs bp = some len ∧
    readU16LE bs (bp + 2) = some nlen ∧
    len + nlen = 65535 ∧
    bp + 4 + len ≤ bs.length ∧
    q = (bp + 4 + len) * 8 ∧
    syms = ((bs.drop (bp + 4)).take len).map LZ77Symbol.literal

/-- Fuel-free inductive RFC 1951 Huffman block body relation parameterized by canonical
    literal/length and distance entry lists. -/
inductive HuffBodyRel (litEntries distEntries : List HuffEntry) (bs : List UInt8) :
    Nat → Nat → List LZ77Symbol → Prop where
  | eob {p q : Nat} :
      HuffCodeRel litEntries bs p q 256 →
      HuffBodyRel litEntries distEntries bs p q []
  | lit {p p1 q sym : Nat} {rest : List LZ77Symbol} :
      sym < 256 →
      HuffCodeRel litEntries bs p p1 sym →
      HuffBodyRel litEntries distEntries bs p1 q rest →
      HuffBodyRel litEntries distEntries bs p q (LZ77Symbol.literal (UInt8.ofNat sym) :: rest)
  | ref {p p1 p2 p3 p4 q sym base extraBits extraVal dcode dbase dextraBits dextraVal : Nat}
        {ebits dbits : List Bool} {rest : List LZ77Symbol} :
      257 ≤ sym →
      HuffCodeRel litEntries bs p p1 sym →
      rfcLengthTable[sym - 257]? = some (base, extraBits) →
      p2 = p1 + extraBits →
      TakesBits bs p1 extraBits ebits →
      lsbVal ebits = extraVal →
      HuffCodeRel distEntries bs p2 p3 dcode →
      rfcDistTable[dcode]? = some (dbase, dextraBits) →
      p4 = p3 + dextraBits →
      TakesBits bs p3 dextraBits dbits →
      lsbVal dbits = dextraVal →
      HuffBodyRel litEntries distEntries bs p4 q rest →
      HuffBodyRel litEntries distEntries bs p q
        (LZ77Symbol.reference (base + extraVal) (dbase + dextraVal) :: rest)

/-- Declarative fixed Huffman block (`BTYPE = 01`) relation using canonical §3.2.6 tables. -/
def FixedBlockRel (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) : Prop :=
  HuffBodyRel fixedLitLenEntries fixedDistEntries bs p q syms

/-- Declarative RFC 1951 §3.2.7 precode length reader relation. -/
def ReadPrecodeLensRel (bs : List UInt8) (p hclen q : Nat) (lens : List Nat) : Prop :=
  readPrecodeLens bs p hclen = some (q, lens)

/-- Declarative RFC 1951 §3.2.7 code-length validation using the direct weighted Kraft sum. -/
def ValidLensRel (kind : TreeKind) (lens : List Nat) : Prop :=
  match kind with
  | .precode =>
      lens.length = 19 ∧ (∀ l ∈ lens, l ≤ 7) ∧ kraftWeightedSum lens 7 = 2 ^ 7
  | .litLen =>
      257 ≤ lens.length ∧ lens.length ≤ 286 ∧ (∀ l ∈ lens, l ≤ 15) ∧
      lens.getD 256 0 > 0 ∧
      (kraftWeightedSum lens 15 = 2 ^ 15 ∨
       (kraftWeightedSum lens 15 < 2 ^ 15 ∧ countNonZero lens = 1 ∧ blCount lens 1 = 1))
  | .dist =>
      1 ≤ lens.length ∧ lens.length ≤ 30 ∧ (∀ l ∈ lens, l ≤ 15) ∧
      (countNonZero lens = 0 ∨
       kraftWeightedSum lens 15 = 2 ^ 15 ∨
       (kraftWeightedSum lens 15 < 2 ^ 15 ∧ countNonZero lens = 1 ∧ blCount lens 1 = 1))

/-- Fuel-free inductive RFC 1951 §3.2.7 code-length RLE decoder relation. -/
inductive CodeLengthsRel (preEntries : List HuffEntry) (bs : List UInt8) (total : Nat) :
    Nat → List Nat → Nat → List Nat → Prop where
  | done {p : Nat} {acc : List Nat} :
      acc.length = total →
      p ≤ bs.length * 8 →
      CodeLengthsRel preEntries bs total p acc p acc
  | lit {p p1 q sym : Nat} {acc out : List Nat} :
      acc.length < total →
      sym < 16 →
      HuffCodeRel preEntries bs p p1 sym →
      CodeLengthsRel preEntries bs total p1 (acc ++ [sym]) q out →
      CodeLengthsRel preEntries bs total p acc q out
  | rep16 {p p1 p2 q extra : Nat} {ebits : List Bool} {acc out : List Nat} :
      acc.length < total →
      acc ≠ [] →
      HuffCodeRel preEntries bs p p1 16 →
      p2 = p1 + 2 →
      TakesBits bs p1 2 ebits →
      lsbVal ebits = extra →
      acc.length + (3 + extra) ≤ total →
      CodeLengthsRel preEntries bs total p2 (acc ++ List.replicate (3 + extra) acc.getLast!) q out →
      CodeLengthsRel preEntries bs total p acc q out
  | rep17 {p p1 p2 q extra : Nat} {ebits : List Bool} {acc out : List Nat} :
      acc.length < total →
      HuffCodeRel preEntries bs p p1 17 →
      p2 = p1 + 3 →
      TakesBits bs p1 3 ebits →
      lsbVal ebits = extra →
      acc.length + (3 + extra) ≤ total →
      CodeLengthsRel preEntries bs total p2 (acc ++ List.replicate (3 + extra) 0) q out →
      CodeLengthsRel preEntries bs total p acc q out
  | rep18 {p p1 p2 q extra : Nat} {ebits : List Bool} {acc out : List Nat} :
      acc.length < total →
      HuffCodeRel preEntries bs p p1 18 →
      p2 = p1 + 7 →
      TakesBits bs p1 7 ebits →
      lsbVal ebits = extra →
      acc.length + (11 + extra) ≤ total →
      CodeLengthsRel preEntries bs total p2 (acc ++ List.replicate (11 + extra) 0) q out →
      CodeLengthsRel preEntries bs total p acc q out

/-- Declarative dynamic Huffman block header relation (`BTYPE = 10`). -/
def DynamicHeaderRel (bs : List UInt8) (p q : Nat) (litTbl distTbl : HuffTable) : Prop :=
  ∃ hlitRaw hdistRaw hclenRaw b1 b2 b3 pPre preLens allLens,
    let hlit := hlitRaw + 257
    let hdist := hdistRaw + 1
    let hclen := hclenRaw + 4
    TakesBits bs p 5 b1 ∧ lsbVal b1 = hlitRaw ∧
    TakesBits bs (p + 5) 5 b2 ∧ lsbVal b2 = hdistRaw ∧
    TakesBits bs (p + 10) 4 b3 ∧ lsbVal b3 = hclenRaw ∧
    hlit ≤ 286 ∧ hdist ≤ 30 ∧
    ReadPrecodeLensRel bs (p + 14) hclen pPre preLens ∧
    ValidLensRel .precode preLens ∧
    CodeLengthsRel (buildCanonicalEntries preLens 7) bs (hlit + hdist) pPre [] q allLens ∧
    ValidLensRel .litLen (allLens.take hlit) ∧
    ValidLensRel .dist (allLens.drop hlit) ∧
    litTbl = ⟨15, buildCanonicalEntries (allLens.take hlit) 15⟩ ∧
    distTbl = ⟨15, buildCanonicalEntries (allLens.drop hlit) 15⟩

/-- Declarative dynamic Huffman block (`BTYPE = 10`) relation. -/
def DynamicBlockRel (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) : Prop :=
  ∃ pBody litTbl distTbl,
    DynamicHeaderRel bs p pBody litTbl distTbl ∧
    HuffBodyRel litTbl.entries distTbl.entries bs pBody q syms

/-- Declarative single RFC 1951 DEFLATE block relation (rejects reserved `BTYPE = 11`). -/
def DeflateBlockRel (bs : List UInt8) (p q : Nat) (bfinal : Bool) (bt : BlockType)
    (syms : List LZ77Symbol) : Prop :=
  ∃ tbits,
    readBit bs p = some bfinal ∧
    TakesBits bs (p + 1) 2 tbits ∧
    match lsbVal tbits, bt with
    | 0, .stored => StoredBlockRel bs (p + 3) q syms
    | 1, .fixed => FixedBlockRel bs (p + 3) q syms
    | 2, .dynamic => DynamicBlockRel bs (p + 3) q syms
    | _, _ => False

/-- Fuel-free inductive multi-block RFC 1951 DEFLATE stream relation ending on `BFINAL = 1`. -/
inductive DeflateStreamRel (bs : List UInt8) : Nat → Nat → List LZ77Symbol → Prop where
  | final {p q : Nat} {bt : BlockType} {syms : List LZ77Symbol} :
      DeflateBlockRel bs p q true bt syms →
      DeflateStreamRel bs p q syms
  | more {p mid q : Nat} {bt : BlockType} {syms rest : List LZ77Symbol} :
      DeflateBlockRel bs p mid false bt syms →
      DeflateStreamRel bs mid q rest →
      DeflateStreamRel bs p q (syms ++ rest)

/-- Declarative RFC 1952 §2.3.1 gzip header relation (including optional `FEXTRA`, `FNAME`,
    `FCOMMENT`, and `FHCRC` CRC-16). -/
def GzipHeaderRel (bs : List UInt8) (hdrEnd : Nat) : Prop :=
  ∃ b0 b1 b2 flg p0 p1 p2,
    10 ≤ bs.length ∧
    bs[0]? = some b0 ∧ bs[1]? = some b1 ∧ bs[2]? = some b2 ∧ bs[3]? = some flg ∧
    b0 = 0x1F ∧ b1 = 0x8B ∧ b2 = 0x08 ∧ (flg &&& 0xE0) = 0 ∧
    (if (flg &&& 0x04) != 0 then
       ∃ xlen, readU16LE bs 10 = some xlen ∧ 12 + xlen ≤ bs.length ∧ p0 = 12 + xlen
     else p0 = 10) ∧
    (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 = some p1 else p1 = p0) ∧
    (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 = some p2 else p2 = p1) ∧
    (if (flg.toNat &&& 2) != 0 then
       ∃ want, readU16LE bs p2 = some want ∧
         want = ((crc32 (bs.take p2)).toNat &&& 0xFFFF) ∧
         hdrEnd = p2 + 2
     else hdrEnd = p2)

/-- Declarative single-member RFC 1952 gzip relation (header + DEFLATE stream + LZ77 + trailer). -/
def GzipMemberRel (bs payload rem : List UInt8) : Prop :=
  ∃ hdrEnd endBit syms wantCrc wantSize,
    let tp := (endBit + 7) / 8
    GzipHeaderRel bs hdrEnd ∧
    DeflateStreamRel bs (hdrEnd * 8) endBit syms ∧
    resolveLZ77 syms [] = some payload ∧
    tp + 8 ≤ bs.length ∧
    parseTrailer ((bs.drop tp).take 8) = some (wantCrc, wantSize) ∧
    wantCrc = crc32 payload ∧
    wantSize = isize payload ∧
    rem = bs.drop (tp + 8)

/-- Fuel-free inductive multi-member RFC 1952 gzip stream relation requiring exact EOF. -/
inductive GzipStreamRel : List UInt8 → List UInt8 → Prop where
  | nil : GzipStreamRel [] []
  | cons {bs payload rem restOut : List UInt8} :
      bs ≠ [] →
      GzipMemberRel bs payload rem →
      GzipStreamRel rem restOut →
      GzipStreamRel bs (payload ++ restOut)

/-! ## 7. Full bidirectional equivalence proofs -/

/-- Exact equivalence between `Huffman.validateLens` and the direct Kraft-sum `ValidLensRel`. -/
theorem validateLens_iff_ValidLensRel (kind : TreeKind) (lens : List Nat) :
    validateLens kind lens = true ↔ ValidLensRel kind lens := by
  cases kind with
  | precode =>
      unfold validateLens ValidLensRel
      simp only [Bool.and_eq_true, beq_iff_eq, List.all_eq_true, decide_eq_true_eq]
      constructor
      · rintro ⟨⟨hlen, hbound⟩, hk⟩
        have hsum := ((kraftCheck_iff_kraftWeightedSum hbound).1 0).mp hk
        exact ⟨hlen, hbound, by omega⟩
      · rintro ⟨hlen, hbound, hsum⟩
        have hk := ((kraftCheck_iff_kraftWeightedSum hbound).1 0).mpr (by omega)
        exact ⟨⟨hlen, hbound⟩, hk⟩
  | litLen =>
      unfold validateLens ValidLensRel
      simp only [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true]
      constructor
      · rintro ⟨⟨⟨⟨h1, h2⟩, hbound⟩, heob⟩, hk⟩
        cases hkc : kraftCheck lens 15 with
        | none => simp [hkc] at hk
        | some left =>
            simp only [hkc, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq] at hk
            have hsum := ((kraftCheck_iff_kraftWeightedSum hbound).1 left).mp hkc
            refine ⟨h1, h2, hbound, heob, ?_⟩
            rcases hk with rfl | ⟨hnz, hbl1⟩
            · left; omega
            · by_cases hl0 : left = 0
              · left; omega
              · right; exact ⟨by omega, hnz, hbl1⟩
      · rintro ⟨h1, h2, hbound, heob, hcase⟩
        refine ⟨⟨⟨⟨h1, h2⟩, hbound⟩, heob⟩, ?_⟩
        rcases hcase with hsum | ⟨hlt, hnz, hbl1⟩
        · have hk := ((kraftCheck_iff_kraftWeightedSum hbound).1 0).mpr (by omega)
          simp [hk]
        · have hk := ((kraftCheck_iff_kraftWeightedSum hbound).1 (2 ^ 15 - kraftWeightedSum lens 15)).mpr (by omega)
          simp [hk, hnz, hbl1]
  | dist =>
      unfold validateLens ValidLensRel
      simp only [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true]
      constructor
      · rintro ⟨⟨⟨h1, h2⟩, hbound⟩, hk⟩
        cases hkc : kraftCheck lens 15 with
        | none => simp [hkc] at hk
        | some left =>
            simp only [hkc, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq] at hk
            have hsum := ((kraftCheck_iff_kraftWeightedSum hbound).1 left).mp hkc
            refine ⟨h1, h2, hbound, ?_⟩
            rcases hk with (hnz0 | rfl) | ⟨hnz, hbl1⟩
            · left; exact hnz0
            · right; left; omega
            · by_cases hl0 : left = 0
              · right; left; omega
              · right; right; exact ⟨by omega, hnz, hbl1⟩
      · rintro ⟨h1, h2, hbound, hcase⟩
        refine ⟨⟨⟨h1, h2⟩, hbound⟩, ?_⟩
        cases hkc : kraftCheck lens 15 with
        | none =>
            have hgt := (kraftCheck_iff_kraftWeightedSum hbound).2.mp hkc
            rcases hcase with hnz0 | hsum | ⟨hlt, _, _⟩
            · have hzero : kraftWeightedSum lens 15 = 0 := by
                have hf : lens.filter (· > 0) = [] := by
                  apply List.filter_eq_nil_iff.mpr
                  intro l hl
                  simp only [decide_eq_true_eq]
                  have : ∀ xs, countNonZero xs = 0 → ∀ x ∈ xs, x = 0 := by
                    intro xs
                    induction xs with
                    | nil => intro _ _ hx; cases hx
                    | cons x xs ih =>
                        intro h0 y hy
                        unfold countNonZero at h0
                        rcases List.mem_cons.mp hy with rfl | hy'
                        · by_cases hx : y > 0
                          · simp [hx] at h0
                          · omega
                        · exact ih (by by_cases hx : x > 0 <;> simp [hx] at h0; exact h0) y hy'
                  have := this lens hnz0 l hl
                  omega
                simp [kraftWeightedSum, hf]
              omega
            · omega
            · omega
        | some left =>
            have hsum_l := ((kraftCheck_iff_kraftWeightedSum hbound).1 left).mp hkc
            simp only [Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq]
            rcases hcase with hnz0 | hsum | ⟨_, hnz, hbl1⟩
            · left; left; exact hnz0
            · left; right; omega
            · right; exact ⟨hnz, hbl1⟩

theorem buildHuffTable_iff_ValidLensRel (kind : TreeKind) (lens : List Nat) (tbl : HuffTable) :
    buildHuffTable kind lens = some tbl ↔
      ValidLensRel kind lens ∧ tbl = ⟨maxBitsOf kind, buildCanonicalEntries lens (maxBitsOf kind)⟩ := by
  unfold buildHuffTable
  by_cases hv : validateLens kind lens = true
  · rw [ite_eq_left hv]
    constructor
    · intro h; exact ⟨(validateLens_iff_ValidLensRel kind lens).mp hv, (Option.some.inj h).symm⟩
    · rintro ⟨_, rfl⟩; rfl
  · rw [ite_eq_right hv]
    constructor
    · intro h; cases h
    · rintro ⟨hvalid, _⟩
      exact absurd ((validateLens_iff_ValidLensRel kind lens).mpr hvalid) hv

theorem decodeStoredBlock_iff_StoredBlockRel (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) :
    decodeStoredBlock bs p = some (q, syms) ↔ StoredBlockRel bs p q syms := by
  unfold decodeStoredBlock StoredBlockRel
  dsimp
  constructor
  · intro h
    cases hlen : readU16LE bs ((p + 7) / 8) with
    | none => simp [hlen] at h
    | some len =>
        cases hnlen : readU16LE bs ((p + 7) / 8 + 2) with
        | none => simp [hlen, hnlen] at h
        | some nlen =>
            simp only [hlen, hnlen] at h
            by_cases hsum : len + nlen = 65535
            · rw [ite_eq_left hsum] at h
              by_cases hbound : (p + 7) / 8 + 4 + len ≤ bs.length
              · rw [ite_eq_left hbound] at h
                simp only [Option.some.injEq, Prod.mk.injEq] at h
                exact ⟨len, nlen, rfl, rfl, hsum, hbound, h.1.symm, h.2.symm⟩
              · rw [ite_eq_right hbound] at h; cases h
            · rw [ite_eq_right hsum] at h; cases h
  · rintro ⟨len, nlen, hlen, hnlen, hsum, hbound, rfl, rfl⟩
    rw [hlen, hnlen]
    dsimp only
    rw [ite_eq_left hsum, ite_eq_left hbound]

private theorem fixedBody_to_rel (bs : List UInt8) :
    ∀ {fuel p q : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs fuel p = some (q, syms) →
      FixedBlockRel bs p q syms
  | 0, _, _, _, h => by cases h
  | fuel + 1, p, q, syms, h => by
      unfold decodeFixedBodyLoop at h
      cases hll : decodeFixedLitLen bs p with
      | none => simp [hll] at h
      | some r =>
          obtain ⟨p1, sym⟩ := r
          simp only [hll] at h
          have hrel := (decodeFixedLitLen_iff_canonical bs p p1 sym).mp hll
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h
            cases hrec : decodeFixedBodyLoop bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨ep, rest⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                exact HuffBodyRel.lit hlt hrel (fixedBody_to_rel bs hrec)
          · rw [ite_eq_right hlt] at h
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have : sym = 256 := eq_of_beq heq
              subst this
              exact HuffBodyRel.eob hrel
            · rw [ite_eq_right heq] at h
              have hge : 257 ≤ sym := by have := ne_of_beq_false (Bool.eq_false_iff.mpr heq); omega
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some pair =>
                  obtain ⟨base, extraBits⟩ := pair
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extraVal, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeFixedDist bs p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dist⟩ := u
                          simp only [hdist] at h
                          cases hrec : decodeFixedBodyLoop bs fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              obtain ⟨ep, rest⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              rw [lengthBaseExtra_eq_rfcTable, ite_eq_left hge] at hlbe
                              obtain ⟨hp2, ebits, htbe, hve⟩ := (readBitsLSB_iff_takesBits (pos := p1) (k := extraBits)).mp hex
                              obtain ⟨dcode, p3', dbase, dextraBits, dextraVal, dbits,
                                hdcode, hdt, hp3', htbd, hvd, rfl⟩ :=
                                (decodeFixedDist_iff_canonical bs p2 p3 dist).mp hdist
                              exact HuffBodyRel.ref hge hrel hlbe hp2 htbe hve
                                hdcode hdt hp3' htbd hvd (fixedBody_to_rel bs hrec)

private theorem rel_to_fixedBody (bs : List UInt8) {p q : Nat} {syms : List LZ77Symbol}
    (h : FixedBlockRel bs p q syms) :
    decodeFixedBody bs p = some (q, syms) := by
  have hloop : ∀ {p q : Nat} {syms : List LZ77Symbol},
      HuffBodyRel fixedLitLenEntries fixedDistEntries bs p q syms →
      ∃ fuel, decodeFixedBodyLoop bs fuel p = some (q, syms) := by
    intro p q syms hrel
    induction hrel with
    | @eob p q hc =>
        refine ⟨1, ?_⟩
        unfold decodeFixedBodyLoop
        rw [(decodeFixedLitLen_iff_canonical bs p q 256).mpr hc]
        simp
    | @lit p p1 q sym rest hlt hc _ ih =>
        obtain ⟨fuel, hf⟩ := ih
        refine ⟨fuel + 1, ?_⟩
        unfold decodeFixedBodyLoop
        rw [(decodeFixedLitLen_iff_canonical bs p p1 sym).mpr hc]
        simp [hlt, hf]
    | @ref p p1 p2 p3 p4 q sym base extraBits extraVal dcode dbase dextraBits dextraVal
           ebits dbits rest hge hc hrt hp2 htbe hve hdcode hdt hp4 htbd hvd _ ih =>
        obtain ⟨fuel, hf⟩ := ih
        refine ⟨fuel + 1, ?_⟩
        unfold decodeFixedBodyLoop
        rw [(decodeFixedLitLen_iff_canonical bs p p1 sym).mpr hc]
        have hlt : ¬ sym < 256 := by omega
        have heq : (sym == 256) = false := beq_false_of_ne (by omega)
        have hlbe : lengthBaseExtra sym = some (base, extraBits) := by
          rw [lengthBaseExtra_eq_rfcTable, ite_eq_left hge, hrt]
        have hex : readBitsLSB bs p1 extraBits = some (extraVal, p2) :=
          (readBitsLSB_iff_takesBits (pos := p1) (k := extraBits)).mpr ⟨hp2, ebits, htbe, hve⟩
        have hdist : decodeFixedDist bs p2 = some (p4, dbase + dextraVal) :=
          (decodeFixedDist_iff_canonical bs p2 p4 (dbase + dextraVal)).mpr
            ⟨dcode, p3, dbase, dextraBits, dextraVal, dbits, hdcode, hdt, hp4, htbd, hvd, rfl⟩
        simp [hlt, heq, hlbe, hex, hdist, hf]
  obtain ⟨fuel, hf⟩ := hloop h
  unfold decodeFixedBody
  have hle : p < q ∧ q ≤ bs.length * 8 :=
    let hs := decodeFixedBodyLoop_spec bs hf; ⟨hs.1, hs.2.1⟩
  have hmono : ∀ {f p q : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs f p = some (q, syms) →
      decodeFixedBodyLoop bs (q - p) p = some (q, syms) := by
    intro f
    induction f with
    | zero => intro _ _ _ hx; cases hx
    | succ f' ih =>
        intro p q syms hx
        unfold decodeFixedBodyLoop at hx
        cases hll : decodeFixedLitLen bs p with
        | none => simp [hll] at hx
        | some r =>
            obtain ⟨p1, sym⟩ := r
            simp only [hll] at hx
            have ⟨hp1, _⟩ := decodeFixedLitLen_progress hll
            by_cases hlt : sym < 256
            · rw [ite_eq_left hlt] at hx
              cases hr : decodeFixedBodyLoop bs f' p1 with
              | none => simp [hr] at hx
              | some s =>
                  obtain ⟨ep, rest⟩ := s
                  simp only [hr, Option.some.injEq, Prod.mk.injEq] at hx
                  obtain ⟨rfl, rfl⟩ := hx
                  have ⟨h1, _⟩ := decodeFixedBodyLoop_spec bs hr
                  have hsub := ih hr
                  have hgrow := decodeFixedBodyLoop_fuel_mono bs (by omega : ep - p1 ≤ ep - p - 1) hsub
                  have hpos : ep - p = (ep - p - 1) + 1 := by omega
                  rw [hpos]; unfold decodeFixedBodyLoop; simp [hll, hlt, hgrow]
            · rw [ite_eq_right hlt] at hx
              by_cases heq : (sym == 256) = true
              · rw [ite_eq_left heq] at hx
                simp only [Option.some.injEq, Prod.mk.injEq] at hx
                obtain ⟨rfl, rfl⟩ := hx
                have hpos : p1 - p = (p1 - p - 1) + 1 := by omega
                rw [hpos]; unfold decodeFixedBodyLoop; simp [hll, hlt, heq]
              · rw [ite_eq_right heq] at hx
                cases hlbe : lengthBaseExtra sym with
                | none => simp [hlbe] at hx
                | some pair =>
                    obtain ⟨base, extraBits⟩ := pair
                    simp only [hlbe] at hx
                    cases hex : readBitsLSB bs p1 extraBits with
                    | none => simp [hex] at hx
                    | some t =>
                        obtain ⟨ev, p2⟩ := t
                        simp only [hex] at hx
                        cases hd : decodeFixedDist bs p2 with
                        | none => simp [hd] at hx
                        | some u =>
                            obtain ⟨p3, dist⟩ := u
                            simp only [hd] at hx
                            cases hr : decodeFixedBodyLoop bs f' p3 with
                            | none => simp [hr] at hx
                            | some s =>
                                obtain ⟨ep, rest⟩ := s
                                simp only [hr, Option.some.injEq, Prod.mk.injEq] at hx
                                obtain ⟨rfl, rfl⟩ := hx
                                have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                have ⟨hp3, _⟩ := decodeFixedDist_progress hd
                                have ⟨h1, _⟩ := decodeFixedBodyLoop_spec bs hr
                                have hsub := ih hr
                                have hgrow := decodeFixedBodyLoop_fuel_mono bs (by omega : ep - p3 ≤ ep - p - 1) hsub
                                have hpos : ep - p = (ep - p - 1) + 1 := by omega
                                rw [hpos]; unfold decodeFixedBodyLoop
                                simp [hll, hlt, heq, hlbe, hex, hd, hgrow]
  exact decodeFixedBodyLoop_fuel_mono bs (by omega : q - p ≤ bs.length * 8 - p) (hmono hf)

theorem decodeFixedBody_iff_FixedBlockRel (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) :
    decodeFixedBody bs p = some (q, syms) ↔ FixedBlockRel bs p q syms :=
  ⟨fixedBody_to_rel bs, rel_to_fixedBody bs⟩

private theorem codeLengthsLoop_to_rel {preLens : List Nat} {preTbl : HuffTable}
    (hpt : buildHuffTable .precode preLens = some preTbl) (bs : List UInt8) (total : Nat) :
    ∀ {fuel p q : Nat} {acc out : List Nat},
      decodeCodeLengthsLoop preTbl bs fuel p total acc = some (q, out) →
      CodeLengthsRel (buildCanonicalEntries preLens 7) bs total p acc q out
  | fuel, p, q, acc, out, h => by
      have hent : preTbl.entries = buildCanonicalEntries preLens 7 := by
        rw [((buildHuffTable_iff_ValidLensRel .precode preLens preTbl).mp hpt).2]; rfl
      unfold decodeCodeLengthsLoop at h
      by_cases heq : acc.length = total
      · rw [ite_eq_left heq] at h
        split at h
        · rename_i hle
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          exact CodeLengthsRel.done heq hle
        · cases h
      · rw [ite_eq_right heq] at h
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h
          have hlt : acc.length < total := by omega
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs) p with
              | none => simp [hh] at h
              | some r =>
                  obtain ⟨sym, p1⟩ := r
                  simp only [hh] at h
                  have hcode := (decodeHuff_iff_HuffCodeRel hpt bs p p1 sym).mp hh
                  rw [hent] at hcode
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h
                    exact CodeLengthsRel.lit hlt h16 hcode (codeLengthsLoop_to_rel hpt bs total h)
                  · rw [ite_eq_right h16] at h
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h
                      subst hs16
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h
                        cases hr : readBitsLSB bs p1 2 with
                        | none => simp [hr] at h
                        | some t =>
                            obtain ⟨extra, p2⟩ := t
                            simp only [hr] at h
                            by_cases hov : acc.length + (3 + extra) > total
                            · rw [ite_eq_left hov] at h; cases h
                            · rw [ite_eq_right hov] at h
                              obtain ⟨hp2, ebits, htbe, hve⟩ := (readBitsLSB_iff_takesBits (pos := p1) (k := 2)).mp hr
                              exact CodeLengthsRel.rep16 hlt hemp hcode hp2 htbe hve (by omega)
                                (codeLengthsLoop_to_rel hpt bs total h)
                    · rw [ite_eq_right hs16] at h
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h
                        subst hs17
                        cases hr : readBitsLSB bs p1 3 with
                        | none => simp [hr] at h
                        | some t =>
                            obtain ⟨extra, p2⟩ := t
                            simp only [hr] at h
                            by_cases hov : acc.length + (3 + extra) > total
                            · rw [ite_eq_left hov] at h; cases h
                            · rw [ite_eq_right hov] at h
                              obtain ⟨hp2, ebits, htbe, hve⟩ := (readBitsLSB_iff_takesBits (pos := p1) (k := 3)).mp hr
                              exact CodeLengthsRel.rep17 hlt hcode hp2 htbe hve (by omega)
                                (codeLengthsLoop_to_rel hpt bs total h)
                      · rw [ite_eq_right hs17] at h
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h
                          subst hs18
                          cases hr : readBitsLSB bs p1 7 with
                          | none => simp [hr] at h
                          | some t =>
                              obtain ⟨extra, p2⟩ := t
                              simp only [hr] at h
                              by_cases hov : acc.length + (11 + extra) > total
                              · rw [ite_eq_left hov] at h; cases h
                              · rw [ite_eq_right hov] at h
                                obtain ⟨hp2, ebits, htbe, hve⟩ := (readBitsLSB_iff_takesBits (pos := p1) (k := 7)).mp hr
                                exact CodeLengthsRel.rep18 hlt hcode hp2 htbe hve (by omega)
                                  (codeLengthsLoop_to_rel hpt bs total h)
                        · rw [ite_eq_right hs18] at h; cases h

private theorem rel_to_codeLengthsLoop {preLens : List Nat} {preTbl : HuffTable}
    (hpt : buildHuffTable .precode preLens = some preTbl) (bs : List UInt8) (total : Nat)
    {p : Nat} {acc : List Nat} {q : Nat} {out : List Nat}
    (h : CodeLengthsRel (buildCanonicalEntries preLens 7) bs total p acc q out) :
    ∀ fuel, total - acc.length ≤ fuel →
      decodeCodeLengthsLoop preTbl bs fuel p total acc = some (q, out) := by
  have hent : preTbl.entries = buildCanonicalEntries preLens 7 := by
    rw [((buildHuffTable_iff_ValidLensRel .precode preLens preTbl).mp hpt).2]; rfl
  induction h with
  | @done p acc heq hle =>
      intro fuel _
      unfold decodeCodeLengthsLoop
      simp [heq, hle]
  | @lit p p1 q sym acc out hlt h16 hc _ ih =>
      intro fuel hfuel
      cases fuel with
      | zero => omega
      | succ fuel' =>
          have hh := (decodeHuff_iff_HuffCodeRel hpt bs p p1 sym).mpr (hent ▸ hc)
          unfold decodeCodeLengthsLoop
          simp [show acc.length ≠ total by omega, show ¬ acc.length > total by omega, hh, h16]
          exact ih fuel' (by simp; omega)
  | @rep16 p p1 p2 q extra ebits acc out hlt hne hc hp2 htbe hve hle _ ih =>
      intro fuel hfuel
      cases fuel with
      | zero => omega
      | succ fuel' =>
          have hh := (decodeHuff_iff_HuffCodeRel hpt bs p p1 16).mpr (hent ▸ hc)
          have hr := (readBitsLSB_iff_takesBits (pos := p1) (k := 2)).mpr ⟨hp2, ebits, htbe, hve⟩
          unfold decodeCodeLengthsLoop
          simp only [show acc.length ≠ total by omega, show ¬ acc.length > total by omega,
            hh, hne, hr, show ¬ acc.length + (3 + extra) > total by omega,
            ↓reduceIte, show ¬ (16 : Nat) < 16 by decide]
          exact ih fuel' (by rw [List.length_append, List.length_replicate]; omega)
  | @rep17 p p1 p2 q extra ebits acc out hlt hc hp2 htbe hve hle _ ih =>
      intro fuel hfuel
      cases fuel with
      | zero => omega
      | succ fuel' =>
          have hh := (decodeHuff_iff_HuffCodeRel hpt bs p p1 17).mpr (hent ▸ hc)
          have hr := (readBitsLSB_iff_takesBits (pos := p1) (k := 3)).mpr ⟨hp2, ebits, htbe, hve⟩
          unfold decodeCodeLengthsLoop
          simp [show acc.length ≠ total by omega, show ¬ acc.length > total by omega,
            hh, hr, show ¬ acc.length + (3 + extra) > total by omega]
          exact ih fuel' (by simp; omega)
  | @rep18 p p1 p2 q extra ebits acc out hlt hc hp2 htbe hve hle _ ih =>
      intro fuel hfuel
      cases fuel with
      | zero => omega
      | succ fuel' =>
          have hh := (decodeHuff_iff_HuffCodeRel hpt bs p p1 18).mpr (hent ▸ hc)
          have hr := (readBitsLSB_iff_takesBits (pos := p1) (k := 7)).mpr ⟨hp2, ebits, htbe, hve⟩
          unfold decodeCodeLengthsLoop
          simp [show acc.length ≠ total by omega, show ¬ acc.length > total by omega,
            hh, hr, show ¬ acc.length + (11 + extra) > total by omega]
          exact ih fuel' (by simp; omega)

theorem decodeDynamicHeader_iff_DynamicHeaderRel (bs : List UInt8) (p q : Nat)
    (litTbl distTbl : HuffTable) :
    decodeDynamicHeader bs p = some (q, litTbl, distTbl) ↔
      DynamicHeaderRel bs p q litTbl distTbl := by
  constructor
  · intro h
    unfold decodeDynamicHeader at h
    cases h1 : readBitsLSB bs p 5 with
    | none => simp [h1] at h
    | some r1 =>
        obtain ⟨hlitRaw, p1⟩ := r1; simp only [h1] at h
        cases h2 : readBitsLSB bs p1 5 with
        | none => simp [h2] at h
        | some r2 =>
            obtain ⟨hdistRaw, p2⟩ := r2; simp only [h2] at h
            cases h3 : readBitsLSB bs p2 4 with
            | none => simp [h3] at h
            | some r3 =>
                obtain ⟨hclenRaw, p3⟩ := r3; simp only [h3] at h
                by_cases hbad : hlitRaw + 257 > 286 ∨ hdistRaw + 1 > 30
                · rw [ite_eq_left hbad] at h; cases h
                · rw [ite_eq_right hbad] at h
                  cases hpre : readPrecodeLens bs p3 (hclenRaw + 4) with
                  | none => simp [hpre] at h
                  | some r4 =>
                      obtain ⟨pPre, preLens⟩ := r4; simp only [hpre] at h
                      cases hpt : buildHuffTable .precode preLens with
                      | none => simp [hpt] at h
                      | some preTbl =>
                          simp only [hpt] at h
                          cases hcl : decodeCodeLengths preTbl bs pPre
                              ((hlitRaw + 257) + (hdistRaw + 1)) with
                          | none => simp [hcl] at h
                          | some r5 =>
                              obtain ⟨pLens, allLens⟩ := r5; simp only [hcl] at h
                              cases hlt : buildHuffTable .litLen
                                  (allLens.take (hlitRaw + 257)) with
                              | none => simp [hlt] at h
                              | some lt =>
                                  cases hdt : buildHuffTable .dist
                                      (allLens.drop (hlitRaw + 257)) with
                                  | none => simp [hlt, hdt] at h
                                  | some dt =>
                                      simp only [hlt, hdt, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl, rfl⟩ := h
                                      obtain ⟨hp1, b1, htb1, hv1⟩ := (readBitsLSB_iff_takesBits (pos := p) (k := 5)).mp h1
                                      obtain ⟨hp2, b2, htb2, hv2⟩ := (readBitsLSB_iff_takesBits (pos := p1) (k := 5)).mp h2
                                      obtain ⟨hp3, b3, htb3, hv3⟩ := (readBitsLSB_iff_takesBits (pos := p2) (k := 4)).mp h3
                                      subst hp1; subst hp2; subst hp3
                                      have ⟨hvPre, _⟩ := (buildHuffTable_iff_ValidLensRel .precode preLens preTbl).mp hpt
                                      have ⟨hvLit, hltEq⟩ := (buildHuffTable_iff_ValidLensRel .litLen _ lt).mp hlt
                                      have ⟨hvDist, hdtEq⟩ := (buildHuffTable_iff_ValidLensRel .dist _ dt).mp hdt
                                      have hclRel := codeLengthsLoop_to_rel hpt bs _ hcl
                                      exact ⟨hlitRaw, hdistRaw, hclenRaw, b1, b2, b3, pPre, preLens, allLens,
                                        htb1, hv1, by simpa [Nat.add_assoc] using htb2, hv2,
                                        by simpa [Nat.add_assoc] using htb3, hv3,
                                        by omega, by omega,
                                        by simpa [ReadPrecodeLensRel, Nat.add_assoc] using hpre,
                                        hvPre, hclRel, hvLit, hvDist, hltEq, hdtEq⟩
  · rintro ⟨hlitRaw, hdistRaw, hclenRaw, b1, b2, b3, pPre, preLens, allLens,
      htb1, hv1, htb2, hv2, htb3, hv3, hlitLe, hdistLe,
      hpre, hvPre, hclRel, hvLit, hvDist, rfl, rfl⟩
    have h1 := (readBitsLSB_iff_takesBits (pos := p) (k := 5)).mpr ⟨rfl, b1, htb1, hv1⟩
    have h2 := (readBitsLSB_iff_takesBits (pos := p + 5) (k := 5)).mpr ⟨rfl, b2, htb2, hv2⟩
    have h3 := (readBitsLSB_iff_takesBits (pos := p + 10) (k := 4)).mpr ⟨rfl, b3, htb3, hv3⟩
    have hpt : buildHuffTable .precode preLens = some ⟨7, buildCanonicalEntries preLens 7⟩ :=
      (buildHuffTable_iff_ValidLensRel .precode preLens _).mpr ⟨hvPre, rfl⟩
    have hcl : decodeCodeLengths ⟨7, buildCanonicalEntries preLens 7⟩ bs pPre
        ((hlitRaw + 257) + (hdistRaw + 1)) = some (q, allLens) :=
      rel_to_codeLengthsLoop hpt bs _ hclRel _ (by simp)
    have hlt := (buildHuffTable_iff_ValidLensRel .litLen (allLens.take (hlitRaw + 257)) _).mpr ⟨hvLit, rfl⟩
    have hdt := (buildHuffTable_iff_ValidLensRel .dist (allLens.drop (hlitRaw + 257)) _).mpr ⟨hvDist, rfl⟩
    unfold decodeDynamicHeader
    rw [h1]; dsimp only
    rw [h2]; dsimp only
    rw [show p + 5 + 5 = p + 10 by omega, h3]; dsimp only
    rw [ite_eq_right (by omega : ¬ (hlitRaw + 257 > 286 ∨ hdistRaw + 1 > 30))]
    rw [show p + 10 + 4 = p + 14 by omega, hpre]; dsimp only
    rw [hpt]; dsimp only
    rw [hcl]; dsimp only
    rw [hlt, hdt]; rfl

private theorem dynamicBody_iff_rel {litKind distKind : TreeKind} {litLens distLens : List Nat}
    {litTbl distTbl : HuffTable}
    (hlt : buildHuffTable litKind litLens = some litTbl)
    (hdt : buildHuffTable distKind distLens = some distTbl)
    (bs : List UInt8) (p q : Nat) (syms : List LZ77Symbol) :
    decodeDynamicBody litTbl distTbl bs p = some (q, syms) ↔
      HuffBodyRel litTbl.entries distTbl.entries bs p q syms := by
  constructor
  · intro h
    have hto : ∀ {fuel p q : Nat} {syms : List LZ77Symbol},
        decodeDynamicBodyLoop litTbl distTbl bs fuel p = some (q, syms) →
        HuffBodyRel litTbl.entries distTbl.entries bs p q syms := by
      intro fuel
      induction fuel with
      | zero => intro _ _ _ hx; cases hx
      | succ fuel' ih =>
          intro p q syms hx
          unfold decodeDynamicBodyLoop at hx
          cases hll : decodeHuff litTbl (readBit bs) p with
          | none => simp [hll] at hx
          | some r =>
              obtain ⟨sym, p1⟩ := r
              simp only [hll] at hx
              have hrel := (decodeHuff_iff_HuffCodeRel hlt bs p p1 sym).mp hll
              by_cases hltS : sym < 256
              · rw [ite_eq_left hltS] at hx
                cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel' p1 with
                | none => simp [hrec] at hx
                | some s =>
                    obtain ⟨ep, rest⟩ := s
                    simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hx
                    obtain ⟨rfl, rfl⟩ := hx
                    exact HuffBodyRel.lit hltS hrel (ih hrec)
              · rw [ite_eq_right hltS] at hx
                by_cases heq : (sym == 256) = true
                · rw [ite_eq_left heq] at hx
                  simp only [Option.some.injEq, Prod.mk.injEq] at hx
                  obtain ⟨rfl, rfl⟩ := hx
                  have : sym = 256 := eq_of_beq heq
                  subst this
                  exact HuffBodyRel.eob hrel
                · rw [ite_eq_right heq] at hx
                  have hge : 257 ≤ sym := by have := ne_of_beq_false (Bool.eq_false_iff.mpr heq); omega
                  cases hlbe : lengthBaseExtra sym with
                  | none => simp [hlbe] at hx
                  | some pair =>
                      obtain ⟨base, extraBits⟩ := pair
                      simp only [hlbe] at hx
                      cases hex : readBitsLSB bs p1 extraBits with
                      | none => simp [hex] at hx
                      | some t =>
                          obtain ⟨extraVal, p2⟩ := t
                          simp only [hex] at hx
                          cases hdh : decodeHuff distTbl (readBit bs) p2 with
                          | none => simp [hdh] at hx
                          | some u =>
                              obtain ⟨dcode, p3⟩ := u
                              simp only [hdh] at hx
                              cases hdbe : distBaseExtra dcode with
                              | none => simp [hdbe] at hx
                              | some dpair =>
                                  obtain ⟨dbase, dextraBits⟩ := dpair
                                  simp only [hdbe] at hx
                                  cases hdex : readBitsLSB bs p3 dextraBits with
                                  | none => simp [hdex] at hx
                                  | some v =>
                                      obtain ⟨dextraVal, p4⟩ := v
                                      simp only [hdex] at hx
                                      cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel' p4 with
                                      | none => simp [hrec] at hx
                                      | some s =>
                                          obtain ⟨ep, rest⟩ := s
                                          simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hx
                                          obtain ⟨rfl, rfl⟩ := hx
                                          rw [lengthBaseExtra_eq_rfcTable, ite_eq_left hge] at hlbe
                                          rw [distBaseExtra_eq_rfcTable] at hdbe
                                          obtain ⟨hp2, ebits, htbe, hve⟩ :=
                                            (readBitsLSB_iff_takesBits (pos := p1) (k := extraBits)).mp hex
                                          have hdrel := (decodeHuff_iff_HuffCodeRel hdt bs p2 p3 dcode).mp hdh
                                          obtain ⟨hp4, dbits, htbd, hvd⟩ :=
                                            (readBitsLSB_iff_takesBits (pos := p3) (k := dextraBits)).mp hdex
                                          exact HuffBodyRel.ref hge hrel hlbe hp2 htbe hve
                                            hdrel hdbe hp4 htbd hvd (ih hrec)
    exact hto h
  · intro hrel
    have hloop : ∀ {p q : Nat} {syms : List LZ77Symbol},
        HuffBodyRel litTbl.entries distTbl.entries bs p q syms →
        ∃ fuel, decodeDynamicBodyLoop litTbl distTbl bs fuel p = some (q, syms) := by
      intro p q syms hr
      induction hr with
      | @eob p q hc =>
          refine ⟨1, ?_⟩
          unfold decodeDynamicBodyLoop
          rw [(decodeHuff_iff_HuffCodeRel hlt bs p q 256).mpr hc]
          simp
      | @lit p p1 q sym rest hltS hc _ ih =>
          obtain ⟨fuel, hf⟩ := ih
          refine ⟨fuel + 1, ?_⟩
          unfold decodeDynamicBodyLoop
          rw [(decodeHuff_iff_HuffCodeRel hlt bs p p1 sym).mpr hc]
          simp [hltS, hf]
      | @ref p p1 p2 p3 p4 q sym base extraBits extraVal dcode dbase dextraBits dextraVal
             ebits dbits rest hge hc hrt hp2 htbe hve hdcode hdt' hp4 htbd hvd _ ih =>
          obtain ⟨fuel, hf⟩ := ih
          refine ⟨fuel + 1, ?_⟩
          unfold decodeDynamicBodyLoop
          rw [(decodeHuff_iff_HuffCodeRel hlt bs p p1 sym).mpr hc]
          have hltS : ¬ sym < 256 := by omega
          have heq : (sym == 256) = false := beq_false_of_ne (by omega)
          have hlbe : lengthBaseExtra sym = some (base, extraBits) := by
            rw [lengthBaseExtra_eq_rfcTable, ite_eq_left hge, hrt]
          have hex : readBitsLSB bs p1 extraBits = some (extraVal, p2) :=
            (readBitsLSB_iff_takesBits (pos := p1) (k := extraBits)).mpr ⟨hp2, ebits, htbe, hve⟩
          have hdh := (decodeHuff_iff_HuffCodeRel hdt bs p2 p3 dcode).mpr hdcode
          have hdbe : distBaseExtra dcode = some (dbase, dextraBits) := by
            rw [distBaseExtra_eq_rfcTable, hdt']
          have hdex : readBitsLSB bs p3 dextraBits = some (dextraVal, p4) :=
            (readBitsLSB_iff_takesBits (pos := p3) (k := dextraBits)).mpr ⟨hp4, dbits, htbd, hvd⟩
          simp [hltS, heq, hlbe, hex, hdh, hdbe, hdex, hf]
    obtain ⟨fuel, hf⟩ := hloop hrel
    have hsp := decodeDynamicBodyLoop_spec litTbl distTbl bs hf
    have hmono : ∀ {f p q : Nat} {syms : List LZ77Symbol},
        decodeDynamicBodyLoop litTbl distTbl bs f p = some (q, syms) →
        decodeDynamicBodyLoop litTbl distTbl bs (q - p) p = some (q, syms) := by
      intro f
      induction f with
      | zero => intro _ _ _ hx; cases hx
      | succ f' ih =>
          intro p q syms hx
          unfold decodeDynamicBodyLoop at hx
          cases hll : decodeHuff litTbl (readBit bs) p with
          | none => simp [hll] at hx
          | some r =>
              obtain ⟨sym, p1⟩ := r
              simp only [hll] at hx
              have hp1 := (decodeHuff_progress hll).1
              by_cases hltS : sym < 256
              · rw [ite_eq_left hltS] at hx
                cases hr : decodeDynamicBodyLoop litTbl distTbl bs f' p1 with
                | none => simp [hr] at hx
                | some s =>
                    obtain ⟨ep, rest⟩ := s
                    simp only [hr, Option.some.injEq, Prod.mk.injEq] at hx
                    obtain ⟨rfl, rfl⟩ := hx
                    have h1 := (decodeDynamicBodyLoop_spec litTbl distTbl bs hr).1
                    have hgrow := decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                      (by omega : ep - p1 ≤ ep - p - 1) (ih hr)
                    rw [show ep - p = (ep - p - 1) + 1 by omega]
                    unfold decodeDynamicBodyLoop; simp [hll, hltS, hgrow]
              · rw [ite_eq_right hltS] at hx
                by_cases heq : (sym == 256) = true
                · rw [ite_eq_left heq] at hx
                  simp only [Option.some.injEq, Prod.mk.injEq] at hx
                  obtain ⟨rfl, rfl⟩ := hx
                  rw [show p1 - p = (p1 - p - 1) + 1 by omega]
                  unfold decodeDynamicBodyLoop; simp [hll, hltS, heq]
                · rw [ite_eq_right heq] at hx
                  cases hlbe : lengthBaseExtra sym with
                  | none => simp [hlbe] at hx
                  | some pair =>
                      obtain ⟨base, extraBits⟩ := pair
                      simp only [hlbe] at hx
                      cases hex : readBitsLSB bs p1 extraBits with
                      | none => simp [hex] at hx
                      | some t =>
                          obtain ⟨ev, p2⟩ := t
                          simp only [hex] at hx
                          cases hdh : decodeHuff distTbl (readBit bs) p2 with
                          | none => simp [hdh] at hx
                          | some u =>
                              obtain ⟨dcode, p3⟩ := u
                              simp only [hdh] at hx
                              cases hdbe : distBaseExtra dcode with
                              | none => simp [hdbe] at hx
                              | some dpair =>
                                  obtain ⟨dbase, dextraBits⟩ := dpair
                                  simp only [hdbe] at hx
                                  cases hdex : readBitsLSB bs p3 dextraBits with
                                  | none => simp [hdex] at hx
                                  | some v =>
                                      obtain ⟨dv, p4⟩ := v
                                      simp only [hdex] at hx
                                      cases hr : decodeDynamicBodyLoop litTbl distTbl bs f' p4 with
                                      | none => simp [hr] at hx
                                      | some s =>
                                          obtain ⟨ep, rest⟩ := s
                                          simp only [hr, Option.some.injEq, Prod.mk.injEq] at hx
                                          obtain ⟨rfl, rfl⟩ := hx
                                          have hp2 := (readBitsLSB_progress hex).1
                                          have hp3 := (decodeHuff_progress hdh).1
                                          have hp4 := (readBitsLSB_progress hdex).1
                                          have h1 := (decodeDynamicBodyLoop_spec litTbl distTbl bs hr).1
                                          have hgrow := decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                                            (by omega : ep - p4 ≤ ep - p - 1) (ih hr)
                                          rw [show ep - p = (ep - p - 1) + 1 by omega]
                                          unfold decodeDynamicBodyLoop
                                          simp [hll, hltS, heq, hlbe, hex, hdh, hdbe, hdex, hgrow]
    unfold decodeDynamicBody
    exact decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
      (by omega : q - p ≤ bs.length * 8 - p) (hmono hf)

theorem decodeDynamicBlock_iff_DynamicBlockRel (bs : List UInt8) (p q : Nat)
    (syms : List LZ77Symbol) :
    decodeDynamicBlock bs p = some (q, syms) ↔ DynamicBlockRel bs p q syms := by
  unfold decodeDynamicBlock DynamicBlockRel
  constructor
  · intro h
    cases hh : decodeDynamicHeader bs p with
    | none => simp [hh] at h
    | some r =>
        obtain ⟨pBody, litTbl, distTbl⟩ := r
        simp only [hh] at h
        have hrel := (decodeDynamicHeader_iff_DynamicHeaderRel bs p pBody litTbl distTbl).mp hh
        have hrel' := hrel
        obtain ⟨hlitRaw, _, _, _, _, _, _, _, allLens,
          _, _, _, _, _, _, _, _, _, _, _, hvLit, hvDist, hltEq, hdtEq⟩ := hrel'
        have hlt := (buildHuffTable_iff_ValidLensRel .litLen (allLens.take (hlitRaw + 257)) litTbl).mpr
          ⟨hvLit, hltEq⟩
        have hdt := (buildHuffTable_iff_ValidLensRel .dist (allLens.drop (hlitRaw + 257)) distTbl).mpr
          ⟨hvDist, hdtEq⟩
        exact ⟨pBody, litTbl, distTbl, hrel, (dynamicBody_iff_rel hlt hdt bs pBody q syms).mp h⟩
  · rintro ⟨pBody, litTbl, distTbl, hrel, hbody⟩
    have hh := (decodeDynamicHeader_iff_DynamicHeaderRel bs p pBody litTbl distTbl).mpr hrel
    rw [hh]; dsimp only
    obtain ⟨hlitRaw, _, _, _, _, _, _, _, allLens,
      _, _, _, _, _, _, _, _, _, _, _, hvLit, hvDist, hltEq, hdtEq⟩ := hrel
    have hlt := (buildHuffTable_iff_ValidLensRel .litLen (allLens.take (hlitRaw + 257)) litTbl).mpr
      ⟨hvLit, hltEq⟩
    have hdt := (buildHuffTable_iff_ValidLensRel .dist (allLens.drop (hlitRaw + 257)) distTbl).mpr
      ⟨hvDist, hdtEq⟩
    exact (dynamicBody_iff_rel hlt hdt bs pBody q syms).mpr hbody

/-- **Block-level equivalence:** `BitDecoder.decodeDeflateBlockStep` matches the declarative
    `DeflateBlockRel` across stored (`00`), fixed (`01`), dynamic (`10`), and rejects reserved (`11`). -/
theorem decodeDeflateBlockStep_iff_DeflateBlockRel (bs : List UInt8) (p q : Nat)
    (bfinal : Bool) (bt : BlockType) (syms : List LZ77Symbol) :
    decodeDeflateBlockStep bs p = some (q, bfinal, bt, syms) ↔
      DeflateBlockRel bs p q bfinal bt syms := by
  unfold decodeDeflateBlockStep DeflateBlockRel
  constructor
  · intro h
    cases hb : readBit bs p with
    | none => simp [hb] at h
    | some bf =>
        cases ht : readBitsLSB bs (p + 1) 2 with
        | none => simp [hb, ht] at h
        | some r =>
            obtain ⟨tval, p3⟩ := r
            obtain ⟨hp3, tbits, htbt, hv⟩ := (readBitsLSB_iff_takesBits (pos := p + 1) (k := 2)).mp ht
            have hp3' : p3 = p + 3 := by omega
            subst hp3'
            have hlt : tval < 4 := readBitsLSB_lt ht
            have hcases : tval = 0 ∨ tval = 1 ∨ tval = 2 ∨ tval = 3 := by omega
            rcases hcases with rfl | rfl | rfl | rfl
            · simp only [hb, ht, Option.map_eq_some_iff, Prod.mk.injEq] at h
              obtain ⟨⟨nx, sy⟩, hs, rfl, rfl, rfl, rfl⟩ := h
              exact ⟨tbits, rfl, htbt, by rw [hv]; exact (decodeStoredBlock_iff_StoredBlockRel bs (p + 3) nx sy).mp hs⟩
            · simp only [hb, ht, Option.map_eq_some_iff, Prod.mk.injEq] at h
              obtain ⟨⟨nx, sy⟩, hs, rfl, rfl, rfl, rfl⟩ := h
              exact ⟨tbits, rfl, htbt, by rw [hv]; exact (decodeFixedBody_iff_FixedBlockRel bs (p + 3) nx sy).mp hs⟩
            · simp only [hb, ht, Option.map_eq_some_iff, Prod.mk.injEq] at h
              obtain ⟨⟨nx, sy⟩, hs, rfl, rfl, rfl, rfl⟩ := h
              exact ⟨tbits, rfl, htbt, by rw [hv]; exact (decodeDynamicBlock_iff_DynamicBlockRel bs (p + 3) nx sy).mp hs⟩
            · simp [hb, ht] at h
  · rintro ⟨tbits, hb, htbt, hbody⟩
    have ht := (readBitsLSB_iff_takesBits (pos := p + 1) (k := 2) (q := p + 3)).mpr
      ⟨by omega, tbits, htbt, rfl⟩
    rw [hb, ht]
    have hlt : lsbVal tbits < 4 := readBitsLSB_lt ht
    have hcases : lsbVal tbits = 0 ∨ lsbVal tbits = 1 ∨ lsbVal tbits = 2 ∨ lsbVal tbits = 3 := by omega
    rcases hcases with h0 | h1 | h2 | h3
    · rw [h0] at hbody ⊢
      cases bt with
      | stored =>
          simp only [Option.map_eq_some_iff, Prod.mk.injEq]
          exact ⟨(q, syms), (decodeStoredBlock_iff_StoredBlockRel bs (p + 3) q syms).mpr hbody, rfl, trivial, trivial, rfl⟩
      | fixed => exact False.elim hbody
      | dynamic => exact False.elim hbody
    · rw [h1] at hbody ⊢
      cases bt with
      | stored => exact False.elim hbody
      | fixed =>
          simp only [Option.map_eq_some_iff, Prod.mk.injEq]
          exact ⟨(q, syms), (decodeFixedBody_iff_FixedBlockRel bs (p + 3) q syms).mpr hbody, rfl, trivial, trivial, rfl⟩
      | dynamic => exact False.elim hbody
    · rw [h2] at hbody ⊢
      cases bt with
      | stored => exact False.elim hbody
      | fixed => exact False.elim hbody
      | dynamic =>
          simp only [Option.map_eq_some_iff, Prod.mk.injEq]
          exact ⟨(q, syms), (decodeDynamicBlock_iff_DynamicBlockRel bs (p + 3) q syms).mpr hbody, rfl, trivial, trivial, rfl⟩
    · rw [h3] at hbody
      cases bt <;> exact False.elim hbody

/-- **Stream-level equivalence:** `BitDecoder.decodeDeflateStream` matches the fuel-free
    inductive `DeflateStreamRel`. -/
theorem decodeDeflateStream_iff_DeflateStreamRel (bs : List UInt8) (p q : Nat)
    (syms : List LZ77Symbol) :
    decodeDeflateStream bs p = some (q, syms) ↔ DeflateStreamRel bs p q syms := by
  constructor
  · intro h
    have hto : ∀ {fuel p q : Nat} {syms : List LZ77Symbol},
        decodeDeflateStreamLoop bs fuel p = some (q, syms) →
        DeflateStreamRel bs p q syms := by
      intro fuel
      induction fuel with
      | zero => intro _ _ _ hx; cases hx
      | succ fuel' ih =>
          intro p q syms hx
          unfold decodeDeflateStreamLoop at hx
          cases hs : (rfc1951BlockDecoder bs).step p with
          | none => simp [hs] at hx
          | some r =>
              obtain ⟨next, bf, bt, bsyms⟩ := r
              simp only [hs] at hx
              have hrel := (decodeDeflateBlockStep_iff_DeflateBlockRel bs p next bf bt bsyms).mp hs
              cases bf with
              | true =>
                  simp only [Option.some.injEq, Prod.mk.injEq] at hx
                  obtain ⟨rfl, rfl⟩ := hx
                  exact DeflateStreamRel.final hrel
              | false =>
                  cases hrec : decodeDeflateStreamLoop bs fuel' next with
                  | none => simp [hrec] at hx
                  | some s =>
                      obtain ⟨ep, rest⟩ := s
                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hx
                      obtain ⟨rfl, rfl⟩ := hx
                      exact DeflateStreamRel.more hrel (ih hrec)
    exact hto h
  · intro hrel
    have hloop : ∀ {p q : Nat} {syms : List LZ77Symbol},
        DeflateStreamRel bs p q syms →
        ∃ fuel, decodeDeflateStreamLoop bs fuel p = some (q, syms) := by
      intro p q syms hr
      induction hr with
      | @final p q bt syms hb =>
          refine ⟨1, ?_⟩
          unfold decodeDeflateStreamLoop
          have hs := (decodeDeflateBlockStep_iff_DeflateBlockRel bs p q true bt syms).mpr hb
          rw [show (rfc1951BlockDecoder bs).step p = decodeDeflateBlockStep bs p from rfl, hs]
      | @more p mid q bt syms rest hb _ ih =>
          obtain ⟨fuel, hf⟩ := ih
          refine ⟨fuel + 1, ?_⟩
          unfold decodeDeflateStreamLoop
          have hs := (decodeDeflateBlockStep_iff_DeflateBlockRel bs p mid false bt syms).mpr hb
          rw [show (rfc1951BlockDecoder bs).step p = decodeDeflateBlockStep bs p from rfl, hs]
          dsimp only
          rw [hf]
    obtain ⟨fuel, hf⟩ := hloop hrel
    have hmono : ∀ {f p q : Nat} {syms : List LZ77Symbol},
        decodeDeflateStreamLoop bs f p = some (q, syms) →
        decodeDeflateStreamLoop bs (q - p) p = some (q, syms) := by
      intro f
      induction f with
      | zero => intro _ _ _ hx; cases hx
      | succ f' ih =>
          intro p q syms hx
          unfold decodeDeflateStreamLoop at hx
          cases hs : (rfc1951BlockDecoder bs).step p with
          | none => simp [hs] at hx
          | some r =>
              obtain ⟨next, bf, bt, bsyms⟩ := r
              simp only [hs] at hx
              have hprog := (decodeDeflateBlockStep_progress hs).1
              cases bf with
              | true =>
                  simp only [Option.some.injEq, Prod.mk.injEq] at hx
                  obtain ⟨rfl, rfl⟩ := hx
                  rw [show next - p = (next - p - 1) + 1 by omega]
                  unfold decodeDeflateStreamLoop; simp [hs]
              | false =>
                  cases hrec : decodeDeflateStreamLoop bs f' next with
                  | none => simp [hrec] at hx
                  | some s =>
                      obtain ⟨ep, rest⟩ := s
                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at hx
                      obtain ⟨rfl, rfl⟩ := hx
                      have h1 := (decodeDeflateStreamLoop_progress bs hrec).1
                      have hgrow := decodeDeflateStreamLoop_fuel_mono bs
                        (by omega : ep - next ≤ ep - p - 1) (ih hrec)
                      rw [show ep - p = (ep - p - 1) + 1 by omega]
                      unfold decodeDeflateStreamLoop; simp [hs, hgrow]
    have hbd := (decodeDeflateStreamLoop_progress bs hf).2
    unfold decodeDeflateStream
    exact decodeDeflateStreamLoop_fuel_mono bs (by omega : q - p ≤ bs.length * 8 - p) (hmono hf)

/-- **Header-level equivalence:** `BitDecoder.parseGzipHeader` matches `GzipHeaderRel`. -/
theorem parseGzipHeader_iff_GzipHeaderRel (bs : List UInt8) (hdrEnd : Nat) :
    parseGzipHeader bs = some hdrEnd ↔ GzipHeaderRel bs hdrEnd := by
  unfold parseGzipHeader GzipHeaderRel
  constructor
  · intro h
    by_cases hshort : bs.length < 10
    · rw [ite_eq_left hshort] at h; cases h
    · rw [ite_eq_right hshort] at h
      cases h0 : bs[0]? with
      | none => simp [h0] at h
      | some b0 =>
          cases h1 : bs[1]? with
          | none => simp [h0, h1] at h
          | some b1 =>
              cases h2 : bs[2]? with
              | none => simp [h0, h1, h2] at h
              | some b2 =>
                  cases h3 : bs[3]? with
                  | none => simp [h0, h1, h2, h3] at h
                  | some flg =>
                      simp only [h0, h1, h2, h3] at h
                      by_cases hok : (b0 == 0x1F && b1 == 0x8B && b2 == 0x08 && (flg &&& 0xE0) == 0) = true
                      · rw [ite_eq_left hok] at h
                        simp only [Bool.and_eq_true, beq_iff_eq] at hok
                        cases hp0 : (if (flg &&& 0x04) != 0 then
                            match readU16LE bs 10 with
                            | some xlen => if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
                            | none => none
                          else some 10) with
                        | none =>
                            change (match (if (flg &&& 0x04) != 0 then
                              match readU16LE bs 10 with
                              | some xlen => if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
                              | none => none
                            else some 10) with | none => none | some p0 => _) = some hdrEnd at h
                            rw [hp0] at h; cases h
                        | some p0 =>
                            have hrest := h
                            change (match (if (flg &&& 0x04) != 0 then
                              match readU16LE bs 10 with
                              | some xlen => if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
                              | none => none
                            else some 10) with
                            | none => none
                            | some p0 =>
                              match (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 else some p0) with
                              | none => none
                              | some p1 =>
                                match (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 else some p1) with
                                | none => none
                                | some p2 => verifyGzipFHCRC bs flg.toNat p2) = some hdrEnd at hrest
                            rw [hp0] at hrest; dsimp only at hrest
                            have hp0_rel : (if (flg &&& 0x04) != 0 then
                                ∃ xlen, readU16LE bs 10 = some xlen ∧ 12 + xlen ≤ bs.length ∧ p0 = 12 + xlen
                              else p0 = 10) := by
                              by_cases hf : ((flg &&& 0x04) != 0) = true
                              · rw [ite_eq_left hf] at hp0 ⊢
                                cases hx : readU16LE bs 10 with
                                | none => simp [hx] at hp0
                                | some xlen =>
                                    simp only [hx] at hp0
                                    split at hp0
                                    · rename_i hle
                                      exact ⟨xlen, rfl, by omega, by simpa using (Option.some.inj hp0).symm⟩
                                    · cases hp0
                              · rw [ite_eq_right hf] at hp0 ⊢
                                exact (Option.some.inj hp0).symm
                            cases hp1 : (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 else some p0) with
                            | none => rw [hp1] at hrest; cases hrest
                            | some p1 =>
                                rw [hp1] at hrest; dsimp only at hrest
                                have hp1_rel : (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 = some p1 else p1 = p0) := by
                                  by_cases hf : ((flg &&& 0x08) != 0) = true
                                  · rw [ite_eq_left hf] at hp1 ⊢; exact hp1
                                  · rw [ite_eq_right hf] at hp1 ⊢; exact (Option.some.inj hp1).symm
                                cases hp2 : (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 else some p1) with
                                | none => rw [hp2] at hrest; cases hrest
                                | some p2 =>
                                    rw [hp2] at hrest; dsimp only at hrest
                                    have hp2_rel : (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 = some p2 else p2 = p1) := by
                                      by_cases hf : ((flg &&& 0x10) != 0) = true
                                      · rw [ite_eq_left hf] at hp2 ⊢; exact hp2
                                      · rw [ite_eq_right hf] at hp2 ⊢; exact (Option.some.inj hp2).symm
                                    have hp3_rel : (if (flg.toNat &&& 2) != 0 then
                                        ∃ want, readU16LE bs p2 = some want ∧
                                          want = ((crc32 (bs.take p2)).toNat &&& 0xFFFF) ∧
                                          hdrEnd = p2 + 2
                                      else hdrEnd = p2) := by
                                      unfold verifyGzipFHCRC at hrest
                                      by_cases hf : ((flg.toNat &&& 2) != 0) = true
                                      · rw [ite_eq_left hf] at hrest ⊢
                                        cases hr : readU16LE bs p2 with
                                        | none => simp [hr] at hrest
                                        | some want =>
                                            simp only [hr] at hrest
                                            split at hrest
                                            · rename_i hcrc
                                              exact ⟨want, rfl, eq_of_beq hcrc, (Option.some.inj hrest).symm⟩
                                            · cases hrest
                                      · rw [ite_eq_right hf] at hrest ⊢
                                        exact (Option.some.inj hrest).symm
                                    exact ⟨b0, b1, b2, flg, p0, p1, p2, by omega,
                                      rfl, rfl, rfl, rfl,
                                      hok.1.1.1, hok.1.1.2, hok.1.2, hok.2,
                                      hp0_rel, hp1_rel, hp2_rel, hp3_rel⟩
                      · rw [ite_eq_right hok] at h; cases h
  · rintro ⟨b0, b1, b2, flg, p0, p1, p2, hlen, h0, h1, h2, h3, rfl, rfl, rfl, hresv, hp0, hp1, hp2, hp3⟩
    rw [ite_eq_right (by omega : ¬ bs.length < 10), h0, h1, h2, h3]
    dsimp only
    rw [ite_eq_left (by simp [hresv])]
    have hs0 : (if (flg &&& 0x04) != 0 then
        match readU16LE bs 10 with
        | some xlen => if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
        | none => none
      else some 10) = some p0 := by
      by_cases hf : ((flg &&& 0x04) != 0) = true
      · rw [ite_eq_left hf] at hp0 ⊢
        obtain ⟨xlen, hx, hle, rfl⟩ := hp0
        rw [hx]; dsimp only
        rw [ite_eq_left (by omega : 10 + 2 + xlen ≤ bs.length)]
      · rw [ite_eq_right hf] at hp0 ⊢; rw [hp0]
    have hs1 : (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 else some p0) = some p1 := by
      by_cases hf : ((flg &&& 0x08) != 0) = true
      · rw [ite_eq_left hf] at hp1 ⊢; exact hp1
      · rw [ite_eq_right hf] at hp1 ⊢; rw [hp1]
    have hs2 : (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 else some p1) = some p2 := by
      by_cases hf : ((flg &&& 0x10) != 0) = true
      · rw [ite_eq_left hf] at hp2 ⊢; exact hp2
      · rw [ite_eq_right hf] at hp2 ⊢; rw [hp2]
    have hs3 : verifyGzipFHCRC bs flg.toNat p2 = some hdrEnd := by
      unfold verifyGzipFHCRC
      by_cases hf : ((flg.toNat &&& 2) != 0) = true
      · rw [ite_eq_left hf] at hp3 ⊢
        obtain ⟨want, hr, hcrc, rfl⟩ := hp3
        simp [hr, hcrc]
      · rw [ite_eq_right hf] at hp3 ⊢; rw [hp3]
    change (match (if (flg &&& 0x04) != 0 then
        match readU16LE bs 10 with
        | some xlen => if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
        | none => none
      else some 10) with
      | none => none
      | some p0 =>
        match (if (flg &&& 0x08) != 0 then skipNullTerminated bs p0 else some p0) with
        | none => none
        | some p1 =>
          match (if (flg &&& 0x10) != 0 then skipNullTerminated bs p1 else some p1) with
          | none => none
          | some p2 => verifyGzipFHCRC bs flg.toNat p2) = some hdrEnd
    rw [hs0]; dsimp only
    rw [hs1]; dsimp only
    rw [hs2]; dsimp only
    exact hs3

/-- **Single-member equivalence:** `BitDecoder.decodeGzipMemberOne` matches `GzipMemberRel`. -/
theorem decodeGzipMemberOne_iff_GzipMemberRel (bs payload rem : List UInt8) :
    decodeGzipMemberOne bs = some (payload, rem) ↔ GzipMemberRel bs payload rem := by
  unfold decodeGzipMemberOne GzipMemberRel
  constructor
  · intro h
    cases hh : parseGzipHeader bs with
    | none => simp [hh] at h
    | some hdrEnd =>
        simp only [hh] at h
        cases hd : decodeDeflateStream bs (hdrEnd * 8) with
        | none => simp [hd] at h
        | some r =>
            obtain ⟨endBit, syms⟩ := r
            simp only [hd] at h
            by_cases hle : (endBit + 7) / 8 + 8 ≤ bs.length
            · rw [ite_eq_left hle] at h
              cases ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
              | none => simp [ht] at h
              | some tr =>
                  obtain ⟨wc, ws⟩ := tr
                  cases hr : resolveLZ77 syms [] with
                  | none => simp [ht, hr] at h
                  | some pay =>
                      simp only [ht, hr] at h
                      by_cases hv : verifyTrailer pay (wc, ws) = true
                      · rw [ite_eq_left hv] at h
                        simp only [Option.some.injEq, Prod.mk.injEq] at h
                        obtain ⟨rfl, rfl⟩ := h
                        have ⟨hcrc, hsz⟩ := (verifyTrailer_eq_true_iff pay wc ws).mp hv
                        exact ⟨hdrEnd, endBit, syms, wc, ws,
                          (parseGzipHeader_iff_GzipHeaderRel bs hdrEnd).mp hh,
                          (decodeDeflateStream_iff_DeflateStreamRel bs _ _ _).mp hd,
                          hr, hle, ht, hcrc, hsz, rfl⟩
                      · rw [ite_eq_right hv] at h; cases h
            · rw [ite_eq_right hle] at h; cases h
  · rintro ⟨hdrEnd, endBit, syms, wc, ws, hhRel, hdRel, hr, hle, ht, hcrc, hsz, rfl⟩
    rw [(parseGzipHeader_iff_GzipHeaderRel bs hdrEnd).mpr hhRel]; dsimp only
    rw [(decodeDeflateStream_iff_DeflateStreamRel bs _ _ _).mpr hdRel]; dsimp only
    rw [ite_eq_left hle, ht, hr]
    simp [(verifyTrailer_eq_true_iff payload wc ws).mpr ⟨hcrc, hsz⟩]

private theorem decodeAllMembers_to_GzipStreamRel (bs out : List UInt8)
    (h : decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs = some out) :
    GzipStreamRel bs out := by
  cases bs with
  | nil =>
      rw [decodeAllMembers_nil] at h
      simp only [Option.some.injEq] at h
      subst h
      exact GzipStreamRel.nil
  | cons b rest =>
      rw [decodeAllMembers] at h
      split at h
      · cases h
      · rename_i pay rem hm
        simp only [Option.map_eq_some_iff] at h
        obtain ⟨restOut, hrec, rfl⟩ := h
        exact GzipStreamRel.cons (by simp)
          ((decodeGzipMemberOne_iff_GzipMemberRel _ _ _).mp hm)
          (decodeAllMembers_to_GzipStreamRel rem restOut hrec)
termination_by bs.length
decreasing_by
  have heq : bs = b :: rest := by assumption
  rw [heq]
  exact rfc1952MemberDecoder.progress (b :: rest) _ _ (by assumption)

private theorem GzipStreamRel_to_decodeAllMembers {bs out : List UInt8}
    (hrel : GzipStreamRel bs out) :
    decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs = some out := by
  induction hrel with
  | nil => exact decodeAllMembers_nil _
  | @cons bs pay rem restOut hne hm _ ih =>
      cases bs with
      | nil => exact absurd rfl hne
      | cons b rest =>
          have h1 : rfc1952MemberDecoder.decodeOne (b :: rest) = some (pay, rem) :=
            (decodeGzipMemberOne_iff_GzipMemberRel _ _ _).mpr hm
          rw [decodeAllMembers]
          split
          · rename_i hnone; rw [h1] at hnone; cases hnone
          · rename_i p r hsome
            rw [h1] at hsome
            simp only [Option.some.injEq, Prod.mk.injEq] at hsome
            obtain ⟨rfl, rfl⟩ := hsome
            rw [ih]; rfl

/-- **Multi-member equivalence:** `decodeAllMembers rfc1952MemberDecoder.toMemberDecoder`
    matches the fuel-free inductive `GzipStreamRel`. -/
theorem decodeAllMembers_iff_GzipStreamRel (bs out : List UInt8) :
    decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs = some out ↔
      GzipStreamRel bs out :=
  ⟨decodeAllMembers_to_GzipStreamRel bs out, GzipStreamRel_to_decodeAllMembers⟩

/-! ## 8. Determinism, exact consumption & multi-member composition corollaries -/

theorem GzipMemberRel_deterministic {bs p₁ r₁ p₂ r₂ : List UInt8}
    (h₁ : GzipMemberRel bs p₁ r₁) (h₂ : GzipMemberRel bs p₂ r₂) :
    p₁ = p₂ ∧ r₁ = r₂ := by
  have e₁ := (decodeGzipMemberOne_iff_GzipMemberRel bs p₁ r₁).mpr h₁
  have e₂ := (decodeGzipMemberOne_iff_GzipMemberRel bs p₂ r₂).mpr h₂
  rw [e₁] at e₂
  simpa only [Option.some.injEq, Prod.mk.injEq] using e₂

theorem GzipMemberRel_exact_consumption {bs payload rem : List UInt8}
    (h : GzipMemberRel bs payload rem) :
    ∃ raw, bs = raw ++ rem ∧ 18 ≤ raw.length ∧ GzipMemberRel raw payload [] := by
  have h1 := (decodeGzipMemberOne_iff_GzipMemberRel bs payload rem).mpr h
  obtain ⟨raw, hsplit, hlen, hraw⟩ := rfc1952MemberDecoder_exact_consumption h1
  exact ⟨raw, hsplit, hlen, (decodeGzipMemberOne_iff_GzipMemberRel raw payload []).mp hraw⟩

theorem GzipStreamRel_concat_members (members : List (List UInt8 × List UInt8))
    (hvalid : ∀ mp ∈ members, GzipMemberRel mp.1 mp.2 []) :
    GzipStreamRel (members.map Prod.fst).flatten (members.map Prod.snd).flatten := by
  have h1 := (rfc1952MemberDecoder_concat_exact members fun mp hm =>
    (decodeGzipMemberOne_iff_GzipMemberRel mp.1 mp.2 []).mpr (hvalid mp hm)).1
  exact (decodeAllMembers_iff_GzipStreamRel _ _).mp h1

end Upigz.IndependentSpec

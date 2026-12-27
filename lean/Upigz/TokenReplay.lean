import Zip.Spec.LZ77
import Upigz.Speculative

/-!
# Split-lane token summary: packing, sentinel expansion, and exact LZ77 replay

This file models the concrete Wave 1/2 split-lane token format used by M3a-lin and M3c:

* A chunk is stored as two lanes: `lits : List UInt8` (raw literals and stored-block bytes)
  and `cmds : List TokenCmd` (`matchCmd litRun len dist` or `litOnly litRun`).
* Each `TokenCmd` packs into a single 32-bit word with layout
  `lit_run : 9 bits | len - 3 : 8 bits | dist - 1 : 15 bits`:
  * `tag = cmd >>> 23 < 511`: emit `lit_run = tag` literals, then match
    `len = ((cmd >>> 15) &&& 0xFF) + 3` at `dist = (cmd &&& 0x7FFF) + 1`.
  * `tag = 511` (`litOnlyTag`): continuation sentinel emitting `lit_run = cmd &&& 0x7FFFFF`
    literals with no match.
* Runs longer than `maxLitRun = 510` flush into one or more `litOnly` commands (each capped
  at `maxLitOnly = 0x7FFFFF = 8388607`), preserving exact literal ordering.

Main theorems:
* `unpackCmd_packCmd` and `packCmd_unpackCmd`: exact bijection between valid `TokenCmd` values
  and 32-bit words (`UInt32`).
* `replayTokens_eq_resolveLZ77`: unconditional equality between `replayTokens` and
  `resolveLZ77` on `decodeCmds` (including overlapping copies `dist < len`, invalid
  `dist == 0` / `dist > acc.length`, and short `lits` truncation).
* `replayTokens_encodeSymbols`: encoding any `List LZ77Symbol` and replaying the resulting
  `(lits, cmds)` equals `resolveLZ77` from any history `W` — covering stored blocks,
  multi-sentinel runs (`510 / 511 / 512 / 1024 / maxLitOnly + 1`), and EOB.
* `replayTokens_short_lits_none`: short `lits` truncation always fails cleanly (`none`).
-/

namespace Upigz.TokenReplay

open Deflate.Spec
open Upigz.Speculative

/-- Maximum inline literal run in a `matchCmd` (9-bit tag `0..=510`). -/
abbrev maxLitRun : Nat := 510

/-- Reserved 9-bit tag marking a literal-only continuation command. -/
abbrev litOnlyTag : Nat := 511

/-- Maximum literal count in a single `litOnly` command (`2^23 - 1 = 8388607`). -/
abbrev maxLitOnly : Nat := 0x7FFFFF

/-- DEFLATE match length bounds. -/
abbrev minMatchLen : Nat := 3
abbrev maxMatchLen : Nat := 258

/-- DEFLATE match distance bounds. -/
abbrev minDist : Nat := 1
abbrev maxDist : Nat := 32768

/-- A single unpacked command from the Wave 1/2 split-lane command stream. -/
inductive TokenCmd where
  | matchCmd (litRun len dist : Nat)
  | litOnly (litRun : Nat)
  deriving Repr, DecidableEq, Inhabited

/-- Validity predicate for a `TokenCmd` to fit in the 32-bit word layout. -/
def TokenCmd.valid : TokenCmd → Prop
  | .matchCmd litRun len dist =>
      litRun ≤ maxLitRun ∧
      minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
      minDist ≤ dist ∧ dist ≤ maxDist
  | .litOnly litRun =>
      litRun ≤ maxLitOnly

/-- Pack a `TokenCmd` into a 32-bit word (`lit_run: 9b | len-3: 8b | dist-1: 15b`). -/
def packCmd : TokenCmd → Option UInt32
  | .matchCmd litRun len dist =>
      if litRun ≤ maxLitRun ∧
         minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
         minDist ≤ dist ∧ dist ≤ maxDist then
        some (UInt32.ofNat ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1)))
      else
        none
  | .litOnly litRun =>
      if litRun ≤ maxLitOnly then
        some (UInt32.ofNat ((litOnlyTag <<< 23) ||| litRun))
      else
        none

/-- Unpack a 32-bit word into a `TokenCmd`. -/
def unpackCmd (w : UInt32) : TokenCmd :=
  let n := w.toNat
  let tag := n >>> 23
  if tag == litOnlyTag then
    .litOnly (n &&& maxLitOnly)
  else
    .matchCmd tag (((n >>> 15) &&& 0xFF) + 3) ((n &&& 0x7FFF) + 1)

private theorem testBit_pack_match (lr lm dm i : Nat) :
    Nat.testBit ((lr <<< 23) ||| (lm <<< 15) ||| dm) i =
      ((if 23 ≤ i then lr.testBit (i - 23) else false) ||
       (if 15 ≤ i then lm.testBit (i - 15) else false) ||
       dm.testBit i) := by
  simp only [Nat.testBit_or, Nat.testBit_shiftLeft]
  by_cases h23 : 23 ≤ i <;> by_cases h15 : 15 ≤ i <;> simp [h23, h15]

private theorem testBit_pack_litOnly (lr i : Nat) :
    Nat.testBit ((litOnlyTag <<< 23) ||| lr) i =
      ((if 23 ≤ i then Nat.testBit litOnlyTag (i - 23) else false) || lr.testBit i) := by
  simp only [Nat.testBit_or, Nat.testBit_shiftLeft]
  by_cases h23 : 23 ≤ i <;> simp [h23]

private theorem testBit_lt_pow2 (x k i : Nat) (hx : x < 2 ^ k) (hi : k ≤ i) :
    x.testBit i = false := by
  apply Nat.testBit_lt_two_pow
  exact Nat.lt_of_lt_of_le hx (Nat.pow_le_pow_right (by decide) hi)

private theorem nat_pack_match_lt (lr lm dm : Nat)
    (hlr : lr < 512) (hlm : lm < 256) (hdm : dm < 32768) :
    ((lr <<< 23) ||| (lm <<< 15) ||| dm) < 2 ^ 32 := by
  have h1 : (lr <<< 23) < 2 ^ 32 := by
    rw [Nat.shiftLeft_eq]
    have : lr * 2 ^ 23 < 512 * 2 ^ 23 := Nat.mul_lt_mul_of_pos_right hlr (by decide)
    exact Nat.lt_of_lt_of_le this (by decide)
  have h2 : (lm <<< 15) < 2 ^ 32 := by
    rw [Nat.shiftLeft_eq]
    have : lm * 2 ^ 15 < 256 * 2 ^ 15 := Nat.mul_lt_mul_of_pos_right hlm (by decide)
    exact Nat.lt_of_lt_of_le this (by decide)
  have h3 : dm < 2 ^ 32 := Nat.lt_trans hdm (by decide)
  have h12 : ((lr <<< 23) ||| (lm <<< 15)) < 2 ^ 32 :=
    Nat.or_lt_two_pow h1 h2
  exact Nat.or_lt_two_pow h12 h3

private theorem nat_pack_litOnly_lt (lr : Nat) (hlr : lr ≤ maxLitOnly) :
    ((litOnlyTag <<< 23) ||| lr) < 2 ^ 32 := by
  have h1 : (litOnlyTag <<< 23) < 2 ^ 32 := by decide
  have h2 : lr < 2 ^ 32 := Nat.lt_of_le_of_lt hlr (by decide)
  exact Nat.or_lt_two_pow h1 h2

private theorem nat_pack_match_fields (lr lm dm : Nat)
    (_hlr : lr < 512) (hlm : lm < 256) (hdm : dm < 32768) :
    let v := (lr <<< 23) ||| (lm <<< 15) ||| dm
    v >>> 23 = lr ∧ ((v >>> 15) &&& 0xFF) = lm ∧ (v &&& 0x7FFF) = dm := by
  dsimp only
  refine ⟨?_, ?_, ?_⟩
  · apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_shiftRight, testBit_pack_match]
    have h23 : 23 ≤ 23 + i := by omega
    have h15 : 15 ≤ 23 + i := by omega
    have hlm0 : lm.testBit (23 + i - 15) = false :=
      testBit_lt_pow2 lm 8 (23 + i - 15) hlm (by omega)
    have hdm0 : dm.testBit (23 + i) = false :=
      testBit_lt_pow2 dm 15 (23 + i) hdm (by omega)
    have hsub : 23 + i - 23 = i := by omega
    simp [h23, h15, hlm0, hdm0, hsub]
  · apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_and, Nat.testBit_shiftRight, testBit_pack_match]
    by_cases hi : i < 8
    · have hmask : Nat.testBit 0xFF i = true := by
        rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true hi
      have h23 : ¬ (23 ≤ 15 + i) := by omega
      have h15 : 15 ≤ 15 + i := by omega
      have hdm0 : dm.testBit (15 + i) = false :=
        testBit_lt_pow2 dm 15 (15 + i) hdm (by omega)
      have hsub : 15 + i - 15 = i := by omega
      simp [hmask, h23, h15, hdm0, hsub]
    · have hmask : Nat.testBit 0xFF i = false := by
        rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_false hi
      have hlm0 : lm.testBit i = false := testBit_lt_pow2 lm 8 i hlm (by omega)
      simp [hmask, hlm0]
  · apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_and, testBit_pack_match]
    by_cases hi : i < 15
    · have hmask : Nat.testBit 0x7FFF i = true := by
        rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true hi
      have h23 : ¬ (23 ≤ i) := by omega
      have h15 : ¬ (15 ≤ i) := by omega
      simp [hmask, h23, h15]
    · have hmask : Nat.testBit 0x7FFF i = false := by
        rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_false hi
      have hdm0 : dm.testBit i = false := testBit_lt_pow2 dm 15 i hdm (by omega)
      simp [hmask, hdm0]

/-- Round-trip theorem for packing and unpacking a valid `matchCmd`. -/
theorem unpackCmd_packCmd_match (litRun len dist : Nat)
    (hlr : litRun ≤ maxLitRun) (hlm1 : minMatchLen ≤ len) (hlm2 : len ≤ maxMatchLen)
    (hdm1 : minDist ≤ dist) (hdm2 : dist ≤ maxDist) :
    (packCmd (.matchCmd litRun len dist)).map unpackCmd = some (.matchCmd litRun len dist) := by
  have hcond : litRun ≤ maxLitRun ∧ minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
      minDist ≤ dist ∧ dist ≤ maxDist := ⟨hlr, hlm1, hlm2, hdm1, hdm2⟩
  simp only [packCmd, ite_eq_left hcond, Option.map_some]
  congr 1
  have hlr' : litRun < 512 := Nat.lt_of_le_of_lt hlr (by decide)
  have hlm' : len - 3 < 256 := by dsimp [maxMatchLen] at hlm2; omega
  have hdm' : dist - 1 < 32768 := by dsimp [maxDist] at hdm2; omega
  have hlt := nat_pack_match_lt litRun (len - 3) (dist - 1) hlr' hlm' hdm'
  have hf := nat_pack_match_fields litRun (len - 3) (dist - 1) hlr' hlm' hdm'
  have htoNat : (UInt32.ofNat ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1))).toNat
      = ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1)) := by
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt hlt]
  simp only [unpackCmd, htoNat, hf.1, hf.2.1, hf.2.2]
  have hne : (litRun == litOnlyTag) = false := by
    apply beq_eq_false_iff_ne.mpr
    dsimp [maxLitRun, litOnlyTag] at hlr ⊢
    omega
  rw [hne]
  simp only [Bool.false_eq_true, ↓reduceIte]
  have hlen_eq : len - 3 + 3 = len := by dsimp [minMatchLen] at hlm1; omega
  have hdist_eq : dist - 1 + 1 = dist := by dsimp [minDist] at hdm1; omega
  rw [hlen_eq, hdist_eq]

/-- Round-trip theorem for packing and unpacking a valid `litOnly` command. -/
theorem unpackCmd_packCmd_litOnly (litRun : Nat) (hlr : litRun ≤ maxLitOnly) :
    (packCmd (.litOnly litRun)).map unpackCmd = some (.litOnly litRun) := by
  simp only [packCmd, ite_eq_left hlr, Option.map_some]
  congr 1
  have hlt := nat_pack_litOnly_lt litRun hlr
  have htoNat : (UInt32.ofNat ((litOnlyTag <<< 23) ||| litRun)).toNat
      = ((litOnlyTag <<< 23) ||| litRun) := by
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt hlt]
  have hlr_lt : litRun < 2 ^ 23 := Nat.lt_of_le_of_lt hlr (by decide)
  have htag : ((litOnlyTag <<< 23) ||| litRun) >>> 23 = litOnlyTag := by
    apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_shiftRight, testBit_pack_litOnly]
    have h23 : 23 ≤ 23 + i := by omega
    have hlr0 : litRun.testBit (23 + i) = false :=
      testBit_lt_pow2 litRun 23 (23 + i) hlr_lt (by omega)
    have hsub : 23 + i - 23 = i := by omega
    simp [h23, hlr0, hsub]
  have hlow : ((litOnlyTag <<< 23) ||| litRun) &&& maxLitOnly = litRun := by
    apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_and, testBit_pack_litOnly]
    by_cases hi : i < 23
    · have hmask : Nat.testBit maxLitOnly i = true := by
        rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true hi
      have h23 : ¬ (23 ≤ i) := by omega
      simp [hmask, h23]
    · have hmask : Nat.testBit maxLitOnly i = false := by
        rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_false hi
      have hlr0 : litRun.testBit i = false := testBit_lt_pow2 litRun 23 i hlr_lt (by omega)
      simp [hmask, hlr0]
  simp only [unpackCmd, htoNat, htag, hlow, beq_self_eq_true, ↓reduceIte]

/-- Unified round-trip theorem: every successfully packed `TokenCmd` unpacks identically. -/
theorem unpackCmd_packCmd (c : TokenCmd) (w : UInt32) (h : packCmd c = some w) :
    unpackCmd w = c := by
  cases c with
  | matchCmd lr len dist =>
      simp only [packCmd] at h
      split at h
      · rename_i hc
        have hmap := unpackCmd_packCmd_match lr len dist hc.1 hc.2.1 hc.2.2.1 hc.2.2.2.1 hc.2.2.2.2
        simp only [packCmd, ite_eq_left hc, Option.map_some, Option.some.injEq] at hmap
        cases h
        exact hmap
      · contradiction
  | litOnly lr =>
      simp only [packCmd] at h
      split at h
      · rename_i hc
        have hmap := unpackCmd_packCmd_litOnly lr hc
        simp only [packCmd, ite_eq_left hc, Option.map_some, Option.some.injEq] at hmap
        cases h
        exact hmap
      · contradiction

/-- Converse round-trip: every 32-bit word `UInt32` unpacks to a valid `TokenCmd` that packs
    right back to the exact same 32-bit word. -/
theorem packCmd_unpackCmd (w : UInt32) : packCmd (unpackCmd w) = some w := by
  have hw : w.toNat < 2 ^ 32 := w.toNat_lt
  simp only [unpackCmd]
  by_cases htag : (w.toNat >>> 23) = litOnlyTag
  · simp only [htag, beq_self_eq_true, ↓reduceIte, packCmd]
    have hlow_le : (w.toNat &&& maxLitOnly) ≤ maxLitOnly := by
      rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
      have : w.toNat % 2 ^ 23 < 2 ^ 23 := Nat.mod_lt _ (by decide)
      omega
    rw [ite_eq_left hlow_le]
    congr 1
    apply UInt32.toNat_inj.mp
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt (nat_pack_litOnly_lt _ hlow_le)]
    apply Nat.eq_of_testBit_eq; intro i
    rw [testBit_pack_litOnly, Nat.testBit_and]
    by_cases hi : i < 23
    · have hmask : Nat.testBit maxLitOnly i = true := by
        rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true hi
      have h23 : ¬ (23 ≤ i) := by omega
      simp [hmask, h23]
    · have hmask : Nat.testBit maxLitOnly i = false := by
        rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_false hi
      have h23 : 23 ≤ i := by omega
      have hbit : Nat.testBit litOnlyTag (i - 23) = Nat.testBit w.toNat i := by
        rw [← htag, Nat.testBit_shiftRight, show 23 + (i - 23) = i from by omega]
      simp [hmask, h23, hbit]
  · have hne : (w.toNat >>> 23 == litOnlyTag) = false := beq_eq_false_iff_ne.mpr htag
    rw [hne]
    simp only [Bool.false_eq_true, ↓reduceIte, packCmd]
    have hdiv_lt : w.toNat >>> 23 < 512 := by
      rw [Nat.shiftRight_eq_div_pow]
      exact Nat.div_lt_of_lt_mul (by exact Nat.lt_of_lt_of_le hw (by decide))
    have hlr_le : w.toNat >>> 23 ≤ maxLitRun := by
      dsimp [litOnlyTag] at htag
      dsimp [maxLitRun]
      omega
    have hlm_lt : ((w.toNat >>> 15) &&& 0xFF) < 256 := by
      rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
      exact Nat.mod_lt _ (by decide)
    have hdm_lt : (w.toNat &&& 0x7FFF) < 32768 := by
      rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
      exact Nat.mod_lt _ (by decide)
    have hc : w.toNat >>> 23 ≤ maxLitRun ∧
        minMatchLen ≤ ((w.toNat >>> 15) &&& 0xFF) + 3 ∧
        ((w.toNat >>> 15) &&& 0xFF) + 3 ≤ maxMatchLen ∧
        minDist ≤ (w.toNat &&& 0x7FFF) + 1 ∧
        (w.toNat &&& 0x7FFF) + 1 ≤ maxDist := by
      refine ⟨hlr_le, ?_, ?_, ?_, ?_⟩
      · dsimp [minMatchLen]; omega
      · dsimp [maxMatchLen]; omega
      · dsimp [minDist]; omega
      · dsimp [maxDist]; omega
    rw [ite_eq_left hc]
    congr 1
    apply UInt32.toNat_inj.mp
    have hadd1 : ((w.toNat >>> 15) &&& 0xFF) + 3 - 3 = (w.toNat >>> 15) &&& 0xFF := by omega
    have hadd2 : (w.toNat &&& 0x7FFF) + 1 - 1 = w.toNat &&& 0x7FFF := by omega
    rw [hadd1, hadd2]
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt (nat_pack_match_lt _ _ _ hdiv_lt hlm_lt hdm_lt)]
    apply Nat.eq_of_testBit_eq; intro i
    rw [testBit_pack_match, Nat.testBit_and, Nat.testBit_and, Nat.testBit_shiftRight,
      Nat.testBit_shiftRight]
    by_cases h15 : i < 15
    · have h23 : ¬ (23 ≤ i) := by omega
      have h15' : ¬ (15 ≤ i) := by omega
      have hmask : Nat.testBit 0x7FFF i = true := by
        rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true h15
      simp [h23, h15', hmask]
    · by_cases h23 : i < 23
      · have h23' : ¬ (23 ≤ i) := by omega
        have h15' : 15 ≤ i := by omega
        have hmask1 : Nat.testBit 0x7FFF i = false := by
          rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_false h15
        have hmask2 : Nat.testBit 0xFF (i - 15) = true := by
          rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_true (by omega)
        have hidx : 15 + (i - 15) = i := by omega
        simp [h23', h15', hmask1, hmask2, hidx]
      · have h23' : 23 ≤ i := by omega
        have h15' : 15 ≤ i := by omega
        have hmask1 : Nat.testBit 0x7FFF i = false := by
          rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_false h15
        have hmask2 : Nat.testBit 0xFF (i - 15) = false := by
          rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_false (by omega)
        have hidx : 23 + (i - 23) = i := by omega
        simp [h23', h15', hmask1, hmask2, hidx]

/-! ## Multi-sentinel `lit_run` flushing (exact mirror of `tokens.rs::flush_lits`) -/

/-- Number of literals consumed by a single `TokenCmd`. -/
def TokenCmd.litCount : TokenCmd → Nat
  | .matchCmd k _ _ => k
  | .litOnly k => k

/-- Total literals consumed by a command list. -/
def totalLitNeed : List TokenCmd → Nat
  | [] => 0
  | c :: rest => c.litCount + totalLitNeed rest

theorem totalLitNeed_append (a b : List TokenCmd) :
    totalLitNeed (a ++ b) = totalLitNeed a + totalLitNeed b := by
  induction a with
  | nil => simp [totalLitNeed]
  | cons x xs ih =>
      simp only [List.cons_append, totalLitNeed, ih]
      omega

/-- Exact mirror of `tokens.rs::flush_lits`: while `litRun > 510`, emits
    `.litOnly (min litRun maxLitOnly)` and subtracts it, returning `(emitted, remainder)`
    with `remainder ≤ 510`. -/
def flushLits : Nat → List TokenCmd × Nat
  | 0 => ([], 0)
  | n + 1 =>
      if n + 1 ≤ maxLitRun then
        ([], n + 1)
      else
        let chunk := min (n + 1) maxLitOnly
        let (rest, rem) := flushLits (n + 1 - chunk)
        (.litOnly chunk :: rest, rem)
termination_by n => n
decreasing_by
  have : 0 < min (n + 1) maxLitOnly := by
    dsimp [maxLitOnly]
    omega
  omega

/-- `flushLits` preserves the total literal count, leaves `rem ≤ 510`, and emits only valid cmds. -/
theorem flushLits_spec (n : Nat) :
    let (cmds, rem) := flushLits n
    totalLitNeed cmds + rem = n ∧ rem ≤ maxLitRun ∧ ∀ c ∈ cmds, c.valid := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
      cases n with
      | zero =>
          simp [flushLits, totalLitNeed, maxLitRun]
      | succ m =>
          unfold flushLits
          by_cases hle : m + 1 ≤ maxLitRun
          · simp [hle, totalLitNeed]
          · simp only [hle, ↓reduceIte]
            let chunk := min (m + 1) maxLitOnly
            have hchunk_pos : 0 < chunk := by dsimp [chunk, maxLitOnly]; omega
            have hchunk_le : chunk ≤ m + 1 := Nat.min_le_left _ _
            have hchunk_cap : chunk ≤ maxLitOnly := Nat.min_le_right _ _
            have hsub := ih (m + 1 - chunk) (by omega)
            rcases hrec : flushLits (m + 1 - chunk) with ⟨rest, rem⟩
            rw [hrec] at hsub
            dsimp only at hsub ⊢
            simp only [totalLitNeed, TokenCmd.litCount]
            refine ⟨?_, ?_, ?_⟩
            · omega
            · exact hsub.2.1
            · intro c hc
              rcases List.mem_cons.mp hc with rfl | hmem
              · exact hchunk_cap
              · exact hsub.2.2 c hmem

/-- Flush all remaining literals (including `1..=510`) at EOB / end-of-stream. -/
def flushAllLits (n : Nat) : List TokenCmd :=
  let (cmds, rem) := flushLits n
  if rem == 0 then cmds else cmds ++ [.litOnly rem]

theorem flushAllLits_spec (n : Nat) :
    totalLitNeed (flushAllLits n) = n ∧ ∀ c ∈ flushAllLits n, c.valid := by
  have h := flushLits_spec n
  simp only [flushAllLits]
  rcases hfl : flushLits n with ⟨cmds, rem⟩
  rw [hfl] at h
  dsimp only at h
  by_cases hrem : rem = 0
  · subst hrem
    simp only [beq_self_eq_true, ↓reduceIte]
    exact ⟨by omega, h.2.2⟩
  · have hne : (rem == 0) = false := beq_eq_false_iff_ne.mpr hrem
    rw [hne]
    simp only [Bool.false_eq_true, ↓reduceIte]
    refine ⟨?_, ?_⟩
    · rw [totalLitNeed_append]
      simp only [totalLitNeed, TokenCmd.litCount]
      have : totalLitNeed cmds + rem = n := h.1
      omega
    · intro c hc
      rcases List.mem_append.mp hc with h1 | h2
      · exact h.2.2 c h1
      · simp only [List.mem_singleton] at h2
        subst h2
        simp only [TokenCmd.valid]
        have : rem ≤ maxLitRun := h.2.1
        dsimp [maxLitRun, maxLitOnly] at this ⊢
        omega

/-- Sentinel boundary facts for `510`, `511`, `512`, `1024`, and `maxLitOnly + 1`. -/
private theorem flushLits_le_510 (n : Nat) (h1 : 0 < n) (h2 : n ≤ maxLitRun) :
    flushLits n = ([], n) := by
  cases n with
  | zero => omega
  | succ m =>
      unfold flushLits
      simp [h2]

private theorem flushLits_single_sentinel (n : Nat) (h1 : maxLitRun < n) (h2 : n ≤ maxLitOnly) :
    flushLits n = ([.litOnly n], 0) := by
  cases n with
  | zero => dsimp [maxLitRun] at h1; omega
  | succ m =>
      unfold flushLits
      have hnot : ¬ (m + 1 ≤ maxLitRun) := by omega
      simp only [hnot, ↓reduceIte]
      have hmin : min (m + 1) maxLitOnly = m + 1 := Nat.min_eq_left h2
      rw [hmin, Nat.sub_self]
      simp [flushLits]

theorem sentinel_510_inline : flushLits 510 = ([], 510) :=
  flushLits_le_510 510 (by decide) (by decide)

theorem sentinel_511_single : flushLits 511 = ([.litOnly 511], 0) :=
  flushLits_single_sentinel 511 (by decide) (by decide)

theorem sentinel_512_single : flushLits 512 = ([.litOnly 512], 0) :=
  flushLits_single_sentinel 512 (by decide) (by decide)

theorem sentinel_1024_single : flushLits 1024 = ([.litOnly 1024], 0) :=
  flushLits_single_sentinel 1024 (by decide) (by decide)

theorem sentinel_multi_overflow :
    flushLits (maxLitOnly + 1) = ([.litOnly maxLitOnly], 1) := by
  unfold flushLits
  have h1 : ¬ (maxLitOnly + 1 ≤ maxLitRun) := by decide
  simp only [h1, ↓reduceIte]
  have h2 : min (maxLitOnly + 1) maxLitOnly = maxLitOnly := by decide
  rw [h2, Nat.add_sub_cancel_left]
  rw [flushLits_le_510 1 (by decide) (by decide)]

/-! ## Encoding `List LZ77Symbol` ↔ `(lits, cmds)` and exact replay -/

/-- Auxiliary encoder carrying pending literals (`pending` in forward order). -/
def encodeSymbolsAux (pending : List UInt8) : List LZ77Symbol → List UInt8 × List TokenCmd
  | [] =>
      (pending, flushAllLits pending.length)
  | .endOfBlock :: _ =>
      (pending, flushAllLits pending.length)
  | .literal b :: rest =>
      encodeSymbolsAux (pending ++ [b]) rest
  | .reference len dist :: rest =>
      let (flushed, rem) := flushLits pending.length
      let (rlits, rcmds) := encodeSymbolsAux [] rest
      (pending ++ rlits, flushed ++ [.matchCmd rem len dist] ++ rcmds)

/-- Encode a `List LZ77Symbol` into the split-lane token format `(lits, cmds)`. -/
def encodeSymbols (syms : List LZ77Symbol) : List UInt8 × List TokenCmd :=
  encodeSymbolsAux [] syms

/-- Decode `(lits, cmds)` back into `List LZ77Symbol`, returning `none` on short `lits`. -/
def decodeCmds : List UInt8 → List TokenCmd → Option (List LZ77Symbol)
  | _, [] => some []
  | lits, .litOnly k :: rest =>
      if lits.length < k then none
      else
        (decodeCmds (lits.drop k) rest).map fun syms =>
          (lits.take k).map LZ77Symbol.literal ++ syms
  | lits, .matchCmd k len dist :: rest =>
      if lits.length < k then none
      else
        (decodeCmds (lits.drop k) rest).map fun syms =>
          (lits.take k).map LZ77Symbol.literal ++ [.reference len dist] ++ syms

/-- Direct split-lane token replay on a byte accumulator `acc` (exact modular overlap). -/
def replayTokens : List UInt8 → List TokenCmd → List UInt8 → Option (List UInt8)
  | _, [], acc => some acc
  | lits, .litOnly k :: rest, acc =>
      if lits.length < k then none
      else replayTokens (lits.drop k) rest (acc ++ lits.take k)
  | lits, .matchCmd k len dist :: rest, acc =>
      if lits.length < k then none
      else
        let acc' := acc ++ lits.take k
        if dist == 0 || dist > acc'.length then none
        else
          let start := acc'.length - dist
          let copied := List.ofFn fun (i : Fin len) => acc'[start + (i.val % dist)]!
          replayTokens (lits.drop k) rest (acc' ++ copied)

private theorem resolveLZ77_append_literals (bs : List UInt8) (rest : List LZ77Symbol)
    (acc : List UInt8) :
    resolveLZ77 (bs.map LZ77Symbol.literal ++ rest) acc = resolveLZ77 rest (acc ++ bs) := by
  induction bs generalizing acc with
  | nil => simp
  | cons b bs ih =>
      simp only [List.map_cons, List.cons_append, resolveLZ77]
      rw [ih (acc ++ [b])]
      simp [List.append_assoc]

/-- **Core Replay Equivalence Theorem (unconditional).**
    Replaying `(lits, cmds)` from any accumulator `acc` equals `resolveLZ77` on
    `decodeCmds lits cmds` — covering overlapping copies `dist < len`, invalid distances
    (`dist == 0` / `dist > acc.length`), stored-block literal runs, and short `lits` truncation. -/
theorem replayTokens_eq_resolveLZ77 :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8),
      replayTokens lits cmds acc = (decodeCmds lits cmds).bind (fun syms => resolveLZ77 syms acc)
  | _, [], acc => by simp [replayTokens, decodeCmds, resolveLZ77]
  | lits, .litOnly k :: rest, acc => by
      simp only [replayTokens, decodeCmds]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        rw [replayTokens_eq_resolveLZ77 (lits.drop k) rest (acc ++ lits.take k)]
        cases hdec : decodeCmds (lits.drop k) rest with
        | none => simp
        | some syms =>
            simp only [Option.map_some, Option.bind_some]
            rw [resolveLZ77_append_literals]
  | lits, .matchCmd k len dist :: rest, acc => by
      simp only [replayTokens, decodeCmds]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        by_cases hdist : (dist == 0 || dist > (acc ++ lits.take k).length) = true
        · simp only [hdist, ↓reduceIte]
          cases hdec : decodeCmds (lits.drop k) rest with
          | none => simp
          | some syms =>
              simp only [Option.map_some, Option.bind_some, List.append_assoc]
              rw [resolveLZ77_append_literals]
              simp only [List.singleton_append, resolveLZ77, hdist, ↓reduceIte]
        · simp only [hdist, Bool.false_eq_true, ↓reduceIte]
          rw [replayTokens_eq_resolveLZ77 (lits.drop k) rest _]
          cases hdec : decodeCmds (lits.drop k) rest with
          | none => simp
          | some syms =>
              simp only [Option.map_some, Option.bind_some, List.append_assoc]
              rw [resolveLZ77_append_literals]
              simp only [List.singleton_append, resolveLZ77, hdist, Bool.false_eq_true, ↓reduceIte,
                List.append_assoc]

/-- Short `lits` truncation always causes `replayTokens` to return `none`. -/
theorem replayTokens_short_lits_none :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8),
      lits.length < totalLitNeed cmds →
      replayTokens lits cmds acc = none
  | lits, [], acc, h => by simp [totalLitNeed] at h
  | lits, .litOnly k :: rest, acc, h => by
      simp only [totalLitNeed, TokenCmd.litCount] at h
      simp only [replayTokens]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        apply replayTokens_short_lits_none
        rw [List.length_drop]
        omega
  | lits, .matchCmd k len dist :: rest, acc, h => by
      simp only [totalLitNeed, TokenCmd.litCount] at h
      simp only [replayTokens]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        split
        · rfl
        · apply replayTokens_short_lits_none
          rw [List.length_drop]
          omega

private theorem replayTokens_litOnly_append (lits restLits : List UInt8)
    (cmds restCmds : List TokenCmd) (acc : List UInt8)
    (hlen : totalLitNeed cmds ≤ lits.length)
    (honly : ∀ c ∈ cmds, ∃ k, c = .litOnly k) :
    replayTokens (lits ++ restLits) (cmds ++ restCmds) acc
      = replayTokens (lits.drop (totalLitNeed cmds) ++ restLits) restCmds
          (acc ++ lits.take (totalLitNeed cmds)) := by
  induction cmds generalizing lits acc with
  | nil => simp [totalLitNeed]
  | cons c cs ih =>
      obtain ⟨k, rfl⟩ := honly c List.mem_cons_self
      simp only [totalLitNeed, TokenCmd.litCount] at hlen ⊢
      have hk : k ≤ lits.length := by omega
      have hnotlt : ¬ (lits ++ restLits).length < k := by rw [List.length_append]; omega
      simp only [List.cons_append, replayTokens, hnotlt, ↓reduceIte]
      rw [List.drop_append_of_le_length hk, List.take_append_of_le_length hk]
      have hsub : totalLitNeed cs ≤ (lits.drop k).length := by rw [List.length_drop]; omega
      have ih' := ih (lits.drop k) (acc ++ lits.take k) hsub
        (fun c' hc' => honly c' (List.mem_cons_of_mem _ hc'))
      rw [ih']
      rw [List.drop_drop, List.append_assoc]
      congr 2
      have htake_add : lits.take (k + totalLitNeed cs)
          = lits.take k ++ (lits.drop k).take (totalLitNeed cs) := by
        rw [← List.take_append_drop k (lits.take (k + totalLitNeed cs))]
        congr 1
        · rw [List.take_take, Nat.min_eq_left (by omega)]
        · rw [List.drop_take]
          congr 1
          omega
      rw [htake_add]

private theorem flushLits_all_litOnly (n : Nat) :
    ∀ c ∈ (flushLits n).1, ∃ k, c = .litOnly k := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
      cases n with
      | zero => simp [flushLits]
      | succ m =>
          unfold flushLits
          by_cases hle : m + 1 ≤ maxLitRun
          · simp [hle]
          · simp only [hle, ↓reduceIte]
            intro c hc
            rcases List.mem_cons.mp hc with rfl | hmem
            · exact ⟨_, rfl⟩
            · have hpos : 0 < min (m + 1) maxLitOnly := by dsimp [maxLitOnly]; omega
              exact ih _ (by omega) c hmem

private theorem flushAllLits_all_litOnly (n : Nat) :
    ∀ c ∈ flushAllLits n, ∃ k, c = .litOnly k := by
  simp only [flushAllLits]
  rcases hfl : flushLits n with ⟨cmds, rem⟩
  by_cases hrem : rem = 0
  · simp [hrem]
    have := flushLits_all_litOnly n
    rw [hfl] at this
    exact this
  · have hne : (rem == 0) = false := beq_eq_false_iff_ne.mpr hrem
    rw [hne]
    simp only [Bool.false_eq_true, ↓reduceIte]
    intro c hc
    rcases List.mem_append.mp hc with h1 | h2
    · have := flushLits_all_litOnly n
      rw [hfl] at this
      exact this c h1
    · simp only [List.mem_singleton] at h2
      exact ⟨rem, h2⟩

private theorem replayTokens_encodeSymbolsAux (pending : List UInt8) (syms : List LZ77Symbol)
    (acc : List UInt8) :
    let (lits, cmds) := encodeSymbolsAux pending syms
    replayTokens lits cmds acc = resolveLZ77 syms (acc ++ pending) := by
  induction syms generalizing pending acc with
  | nil =>
      simp only [encodeSymbolsAux]
      have hspec := flushAllLits_spec pending.length
      have honly := flushAllLits_all_litOnly pending.length
      have h := replayTokens_litOnly_append pending [] (flushAllLits pending.length) [] acc
        (by omega) honly
      simp only [List.append_nil, hspec.1, List.take_length, replayTokens] at h
      simpa [resolveLZ77] using h
  | cons s rest ih =>
      cases s with
      | endOfBlock =>
          simp only [encodeSymbolsAux]
          have hspec := flushAllLits_spec pending.length
          have honly := flushAllLits_all_litOnly pending.length
          have h := replayTokens_litOnly_append pending [] (flushAllLits pending.length) [] acc
            (by omega) honly
          simp only [List.append_nil, hspec.1, List.take_length, replayTokens] at h
          simpa [resolveLZ77] using h
      | literal b =>
          simp only [encodeSymbolsAux, resolveLZ77]
          have h := ih (pending ++ [b]) acc
          rwa [← List.append_assoc] at h
      | reference len dist =>
          simp only [encodeSymbolsAux]
          rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
          rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
          have hspec := flushLits_spec pending.length
          rw [hfl] at hspec
          dsimp only at hspec
          have honly := flushLits_all_litOnly pending.length
          rw [hfl] at honly
          dsimp only at honly
          rw [List.append_assoc]
          have hpre := replayTokens_litOnly_append pending rlits flushed
            ([.matchCmd rem len dist] ++ rcmds) acc (by omega) honly
          rw [hpre]
          have hrem_eq : (pending.drop (totalLitNeed flushed)).length = rem := by
            rw [List.length_drop]
            omega
          have hnotlt : ¬ (pending.drop (totalLitNeed flushed) ++ rlits).length < rem := by
            rw [List.length_append, hrem_eq]
            omega
          simp only [List.singleton_append, replayTokens, hnotlt, ↓reduceIte]
          rw [List.drop_append_of_le_length (by omega), List.take_append_of_le_length (by omega)]
          have hdrop_nil : (pending.drop (totalLitNeed flushed)).drop rem = [] := by
            rw [List.drop_drop, hspec.1, List.drop_length]
          have htake_all : (pending.drop (totalLitNeed flushed)).take rem
              = pending.drop (totalLitNeed flushed) := by
            apply List.take_of_length_le
            omega
          rw [hdrop_nil, htake_all, List.nil_append, List.append_assoc, List.take_append_drop]
          simp only [resolveLZ77]
          split
          · rfl
          · have ih' := ih [] (acc ++ pending ++
              List.ofFn fun (i : Fin len) =>
                (acc ++ pending)[(acc ++ pending).length - dist + i.val % dist]!)
            rw [henc] at ih'
            simpa using ih'

/-- **Round-Trip Soundness Theorem.**
    Encoding any `List LZ77Symbol` into the split-lane token format `(lits, cmds)` (including
    stored-block long literal runs, multi-sentinel flushes, overlapping matches `dist < len`,
    EOB termination, and invalid distances) and replaying it from any initial history `W`
    equals lean-zip's `resolveLZ77 syms W`. -/
theorem replayTokens_encodeSymbols (syms : List LZ77Symbol) (W : List UInt8) :
    let (lits, cmds) := encodeSymbols syms
    replayTokens lits cmds W = resolveLZ77 syms W := by
  simpa [encodeSymbols] using replayTokens_encodeSymbolsAux [] syms W

/-- Every command emitted by `encodeSymbols` is valid (fits in 32 bits) whenever all input
    references satisfy DEFLATE bounds (`3 ≤ len ≤ 258`, `1 ≤ dist ≤ 32768`). -/
theorem encodeSymbols_valid_cmds (syms : List LZ77Symbol)
    (hrefs : ∀ len dist, .reference len dist ∈ syms →
      minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧ minDist ≤ dist ∧ dist ≤ maxDist) :
    ∀ c ∈ (encodeSymbols syms).2, c.valid := by
  have aux : ∀ (pending : List UInt8) (ss : List LZ77Symbol),
      (∀ len dist, .reference len dist ∈ ss →
        minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧ minDist ≤ dist ∧ dist ≤ maxDist) →
      ∀ c ∈ (encodeSymbolsAux pending ss).2, c.valid := by
    intro pending ss
    induction ss generalizing pending with
    | nil =>
        intro _
        exact (flushAllLits_spec pending.length).2
    | cons s rest ih =>
        intro hr
        cases s with
        | endOfBlock =>
            exact (flushAllLits_spec pending.length).2
        | literal b =>
            exact ih (pending ++ [b]) (fun l d hm => hr l d (List.mem_cons_of_mem _ hm))
        | reference len dist =>
            simp only [encodeSymbolsAux]
            rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
            rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
            have hspec := flushLits_spec pending.length
            rw [hfl] at hspec
            dsimp only at hspec
            have htail := ih [] (fun l d hm => hr l d (List.mem_cons_of_mem _ hm))
            rw [henc] at htail
            dsimp only at htail
            intro c hc
            simp only [List.mem_append, List.mem_singleton] at hc
            rcases hc with (h1 | rfl) | h2
            · exact hspec.2.2 c h1
            · exact ⟨hspec.2.1, hr len dist List.mem_cons_self⟩
            · exact htail c h2
  exact aux [] syms hrefs

/-- Speculative replay over an arbitrary inhabited alphabet (e.g. `WindowSym n`). -/
def replayTokensSym {α : Type} [Inhabited α] :
    List α → List TokenCmd → List α → Option (List α)
  | _, [], acc => some acc
  | lits, .litOnly k :: rest, acc =>
      if lits.length < k then none
      else replayTokensSym (lits.drop k) rest (acc ++ lits.take k)
  | lits, .matchCmd k len dist :: rest, acc =>
      if lits.length < k then none
      else
        let acc' := acc ++ lits.take k
        if dist == 0 || dist > acc'.length then none
        else
          let start := acc'.length - dist
          let copied := List.ofFn fun (i : Fin len) => acc'[start + (i.val % dist)]!
          replayTokensSym (lits.drop k) rest (acc' ++ copied)

/-- Speculative replay commutes with any substitution function `f` (naturality). -/
theorem replayTokensSym_map {α β : Type} [Inhabited α] [Inhabited β] (f : α → β) :
    ∀ (lits : List α) (cmds : List TokenCmd) (acc : List α),
      (replayTokensSym lits cmds acc).map (List.map f)
        = replayTokensSym (lits.map f) cmds (acc.map f)
  | _, [], acc => rfl
  | lits, .litOnly k :: rest, acc => by
      simp only [replayTokensSym, List.length_map]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        rw [replayTokensSym_map f (lits.drop k) rest (acc ++ lits.take k)]
        simp [List.map_drop, List.map_take, List.map_append]
  | lits, .matchCmd k len dist :: rest, acc => by
      simp only [replayTokensSym, List.length_map]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        have hlen : (acc.map f ++ (lits.map f).take k).length = (acc ++ lits.take k).length := by
          simp [List.length_take]
        simp only [hlen]
        split
        · rfl
        · rename_i h
          rw [replayTokensSym_map f (lits.drop k) rest _]
          have hd : dist ≠ 0 ∧ dist ≤ (acc ++ lits.take k).length := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at h
            exact h
          simp only [List.map_drop, List.map_append, List.map_take, List.map_ofFn]
          congr 2
          apply congrArg List.ofFn
          funext i
          have hidx : (acc ++ lits.take k).length - dist + i.val % dist < (acc ++ lits.take k).length := by
            have := Nat.mod_lt i.val (Nat.pos_of_ne_zero hd.1)
            omega
          simp only [Function.comp]
          rw [← List.map_take, ← List.map_append]
          exact (getElem!_map f (acc ++ lits.take k) _ hidx).symm

end Upigz.TokenReplay

import Upigz.RingLinear
import Upigz.Wave5Composition
import Upigz.CostSemantics

/-!
# Wave 6 Discovery Mechanisms (`Upigz.Wave6Mechanisms`)

Formalises the five retained mechanisms composed in `upigz_w6_candidate`
(`research/w6_candidate/`, frozen at W6-CP2 `0e7f0464`):

1. **`W6-M4` (`swar_finder.rs`):** Exact 5-byte-per-`u64` SWAR zero-byte and stored-block
   (`LEN ^ NLEN = 0xffff`) zero-false-negative theorems over `BitVec 64` lanes, plus
   zero-gap coverage of the stride-5 loop.
2. **`W6-M1` (`tokens.rs`):** Exact `R192K` (`98_304 u16 = 196_608 B`) L2 residency
   (64 KiB headroom inside i9-10900K's 256 KiB L2, vs W5's accidental `393_216 B > 262_144 B`),
   margin safety (`322 >= 288`), exact stride `65_214`, and soundness/rewind links to
   `Upigz.RingLinear` and `Upigz.CostSemantics`.
3. **`W6-M2` (`pipeline.rs`):** Split-CV targeted `notify_one` wakeup bound
   (`min need idle ≤ idle`) and worker-spawn cap (`spawned = 0` when `nChunks ≤ 1`,
   `spawned + 1 ≤ max 1 nChunks` in general).
4. **`W6-M5` (`pipeline.rs`):** Zero-copy `DirectDecoder` Chunk 0 auxiliary-cost dominance
   (`0` token commands/literals/markers/replay copies) with exact CRC-32 chaining.
5. **`W6-M3a` (`dispatch.rs`):** Adjusted stream-agnostic `AdaptiveW6` chunk-sizing bounds
   (`fresh` always `FixedCaller`, saturated `n_caller ≥ t` always `FixedCaller`,
   floor `≥ min(512 KiB, caller)`, cap `≤ caller`).

Verified with Lean `v4.35.0-rc2` (`lake build Zip Upigz`), with zero `sorry`, zero `admit`,
zero `native_decide`, zero `ofReduceBool`, and zero custom `axiom` declarations.
-/

namespace Upigz.Wave6Mechanisms

open Upigz.Speculative
open Upigz.Composition
open Upigz.RingLinear
open Upigz.StreamIntegrity
open Upigz.Wave5Composition
open Upigz.CostSemantics

/-! ## 1. `W6-M4`: Exact 5-byte/u64 SWAR Zero-False-Negative Theorems -/

def loBits64 : BitVec 64 := 0x0101010101010101#64
def hiBits64 : BitVec 64 := 0x8080808080808080#64
def pairMask64 : BitVec 64 := 0x0000008080808080#64

/-- Exact mirror of `swar_finder.rs`: `x.wrapping_sub(LO_BITS) & !x & HI_BITS`. -/
def swarZeroByteMask (y : BitVec 64) : BitVec 64 :=
  (y - loBits64) &&& (~~~y) &&& hiBits64

/-- Exact mirror of `swar_finder.rs`: `find_stored_block_swar` pair detector. -/
def swarStoredPairMask (v : BitVec 64) : BitVec 64 :=
  let y := ~~~(v ^^^ (v >>> 16))
  let z := swarZeroByteMask y
  (z &&& (z >>> 8)) &&& pairMask64

/-- Byte lane `k` (`0 ≤ k < 8`) of a 64-bit word. -/
def byteLane (w : BitVec 64) (k : Nat) : Nat :=
  (w.toNat / 2 ^ (8 * k)) % 256

private theorem loBits64_byteLane (k : Nat) (hk : k < 8) :
    byteLane loBits64 k = 1 := by
  match k, hk with
  | 0, _ => decide | 1, _ => decide | 2, _ => decide | 3, _ => decide
  | 4, _ => decide | 5, _ => decide | 6, _ => decide | 7, _ => decide

private theorem hiBits64_byteLane (k : Nat) (hk : k < 8) :
    byteLane hiBits64 k = 128 := by
  match k, hk with
  | 0, _ => decide | 1, _ => decide | 2, _ => decide | 3, _ => decide
  | 4, _ => decide | 5, _ => decide | 6, _ => decide | 7, _ => decide

private theorem pairMask64_bit (k : Nat) (hk : k < 5) :
    pairMask64.getLsbD (8 * k + 7) = true := by
  match k, hk with
  | 0, _ => decide | 1, _ => decide | 2, _ => decide | 3, _ => decide | 4, _ => decide

private theorem pow64_div_pow8k_mod256 (k : Nat) (hk : k < 8) :
    (2 ^ 64 / 2 ^ (8 * k)) % 256 = 0 := by
  match k, hk with
  | 0, _ => decide | 1, _ => decide | 2, _ => decide | 3, _ => decide
  | 4, _ => decide | 5, _ => decide | 6, _ => decide | 7, _ => decide

private theorem max64_div_pow8k_mod256 (k : Nat) (hk : k < 8) :
    ((2 ^ 64 - 1) / 2 ^ (8 * k)) % 256 = 255 := by
  match k, hk with
  | 0, _ => decide | 1, _ => decide | 2, _ => decide | 3, _ => decide
  | 4, _ => decide | 5, _ => decide | 6, _ => decide | 7, _ => decide

private theorem nat_sub_div_borrow (a b d : Nat) (hd : 0 < d) (hba : b ≤ a) :
    (a - b) / d =
      a / d - b / d - (if a % d < b % d then 1 else 0) := by
  have ha : a = d * (a / d) + a % d := (Nat.div_add_mod a d).symm
  have hb : b = d * (b / d) + b % d := (Nat.div_add_mod b d).symm
  have hrm_a : a % d < d := Nat.mod_lt a hd
  have hrm_b : b % d < d := Nat.mod_lt b hd
  by_cases hlt : a % d < b % d
  · simp only [hlt, ↓reduceIte]
    have hq : b / d + 1 ≤ a / d := by
      by_cases hle : a / d ≤ b / d
      · have hm : d * (a / d) ≤ d * (b / d) := Nat.mul_le_mul_left d hle
        omega
      · omega
    have hmul : d * (b / d) + d + d * (a / d - b / d - 1) = d * (a / d) := by
      have h1 : d * (b / d) + d + d * (a / d - b / d - 1)
          = d * (b / d + 1 + (a / d - b / d - 1)) := by
        simp only [Nat.mul_add, Nat.mul_one]
      rw [h1, show b / d + 1 + (a / d - b / d - 1) = a / d by omega]
    have hdiff : a - b = (d + a % d - b % d) + d * (a / d - b / d - 1) := by
      omega
    rw [hdiff, Nat.add_mul_div_left _ _ hd, Nat.div_eq_of_lt (by omega), Nat.zero_add]
  · simp only [hlt, ↓reduceIte, Nat.sub_zero]
    have hq : b / d ≤ a / d := by
      by_cases hgt : a / d < b / d
      · have hm : d * (a / d + 1) ≤ d * (b / d) := Nat.mul_le_mul_left d hgt
        rw [Nat.mul_add, Nat.mul_one] at hm
        omega
      · omega
    have hmul : d * (b / d) + d * (a / d - b / d) = d * (a / d) := by
      rw [← Nat.mul_add, show b / d + (a / d - b / d) = a / d by omega]
    have hdiff : a - b = (a % d - b % d) + d * (a / d - b / d) := by
      omega
    rw [hdiff, Nat.add_mul_div_left _ _ hd, Nat.div_eq_of_lt (by omega), Nat.zero_add]

private theorem getLsbD_eq_byte_bit7 (w : BitVec 64) (k : Nat) :
    w.getLsbD (8 * k + 7) = decide (byteLane w k / 128 = 1) := by
  change w.toNat.testBit (8 * k + 7) = decide (byteLane w k / 128 = 1)
  rw [Nat.testBit_eq_decide_div_mod_eq]
  unfold byteLane
  have h1 : 2 ^ (8 * k + 7) = 2 ^ (8 * k) * 128 := by rw [Nat.pow_add]
  rw [h1, ← Nat.div_div_eq_div_mul]
  have hmod : ((w.toNat / 2 ^ (8 * k)) / 128) % 2 = ((w.toNat / 2 ^ (8 * k)) % 256) / 128 := by
    omega
  rw [hmod]

private theorem mod256_sub_one_or_two (q qlo borrow : Nat)
    (hq : q % 256 = 0) (hqlo : qlo % 256 = 1) (hb : borrow ≤ 1) (hge : qlo + borrow ≤ q) :
    (q - qlo - borrow) % 256 ≥ 254 := by
  omega

/-- **Theorem 1a (`W6-M4` SWAR Zero-Byte Zero-False-Negative):**
    For every byte lane `k < 8` of any `y : BitVec 64`, if byte `k` of `y` equals `0`,
    then bit `8 * k + 7` of `swarZeroByteMask y` is guaranteed `true` regardless of
    borrows propagated from lower byte lanes `0 .. k - 1`. -/
theorem swar_zero_byte_no_false_negative (y : BitVec 64) (k : Nat) (hk : k < 8)
    (hz : byteLane y k = 0) :
    (swarZeroByteMask y).getLsbD (8 * k + 7) = true := by
  unfold swarZeroByteMask
  simp only [BitVec.getLsbD_and]
  have h_hi : hiBits64.getLsbD (8 * k + 7) = true := by
    rw [getLsbD_eq_byte_bit7, hiBits64_byteLane k hk]
    decide
  have h_not : (~~~y).getLsbD (8 * k + 7) = true := by
    have hb := getLsbD_eq_byte_bit7 y k
    have hbit : y.getLsbD (8 * k + 7) = false := by
      rw [hb, hz]; decide
    have hlt64 : 8 * k + 7 < 64 := by omega
    rw [BitVec.getLsbD_not, hbit]
    simp [hlt64]
  have h_sub : (y - loBits64).getLsbD (8 * k + 7) = true := by
    rw [getLsbD_eq_byte_bit7]
    have hd_pos : 0 < 2 ^ (8 * k) := Nat.two_pow_pos _
    have hlo_lane : (loBits64.toNat / 2 ^ (8 * k)) % 256 = 1 := loBits64_byteLane k hk
    have hy_lane : (y.toNat / 2 ^ (8 * k)) % 256 = 0 := hz
    have hlane_ge : (y - loBits64).toNat / 2 ^ (8 * k) % 256 ≥ 254 := by
      have htoNat : (y - loBits64).toNat = (2 ^ 64 - loBits64.toNat + y.toNat) % 2 ^ 64 := by
        simp [BitVec.toNat_sub]
      rw [htoNat]
      have hlo_lt : loBits64.toNat < 2 ^ 64 := loBits64.isLt
      have hy_lt : y.toNat < 2 ^ 64 := y.isLt
      by_cases hge : loBits64.toNat ≤ y.toNat
      · have hmod : (2 ^ 64 - loBits64.toNat + y.toNat) % 2 ^ 64 = y.toNat - loBits64.toNat := by
          have : 2 ^ 64 - loBits64.toNat + y.toNat = 2 ^ 64 + (y.toNat - loBits64.toNat) := by omega
          rw [this, Nat.add_mod_left, Nat.mod_eq_of_lt (by omega)]
        rw [hmod, nat_sub_div_borrow y.toNat loBits64.toNat (2 ^ (8 * k)) hd_pos hge]
        have hqge : loBits64.toNat / 2 ^ (8 * k) + (if y.toNat % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k) then 1 else 0) ≤ y.toNat / 2 ^ (8 * k) := by
          by_cases hlt_r : y.toNat % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k)
          · simp only [hlt_r, ↓reduceIte]
            by_cases hle : y.toNat / 2 ^ (8 * k) ≤ loBits64.toNat / 2 ^ (8 * k)
            · have hm := Nat.mul_le_mul_left (2 ^ (8 * k)) hle
              have ha := Nat.div_add_mod y.toNat (2 ^ (8 * k))
              have hb := Nat.div_add_mod loBits64.toNat (2 ^ (8 * k))
              omega
            · omega
          · simp only [hlt_r, ↓reduceIte, Nat.add_zero]
            exact Nat.div_le_div_right hge
        exact mod256_sub_one_or_two (y.toNat / 2 ^ (8 * k)) (loBits64.toNat / 2 ^ (8 * k))
          (if y.toNat % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k) then 1 else 0)
          hy_lane hlo_lane (by split <;> omega) hqge
      · have hmod : (2 ^ 64 - loBits64.toNat + y.toNat) % 2 ^ 64 = 2 ^ 64 + y.toNat - loBits64.toNat := by
          have : 2 ^ 64 - loBits64.toNat + y.toNat = 2 ^ 64 + y.toNat - loBits64.toNat := by omega
          rw [this, Nat.mod_eq_of_lt (by omega)]
        rw [hmod, nat_sub_div_borrow (2 ^ 64 + y.toNat) loBits64.toNat (2 ^ (8 * k)) hd_pos (by omega)]
        have hpow_div : (2 ^ 64 + y.toNat) / 2 ^ (8 * k) = 2 ^ 64 / 2 ^ (8 * k) + y.toNat / 2 ^ (8 * k) := by
          have hdiv : 2 ^ (8 * k) ∣ 2 ^ 64 := Nat.pow_dvd_pow 2 (by omega)
          obtain ⟨m, hm⟩ := hdiv
          rw [hm, Nat.mul_add_div hd_pos, Nat.mul_div_cancel_left m hd_pos]
        have hpow_mod := pow64_div_pow8k_mod256 k hk
        have hsum_mod : (2 ^ 64 + y.toNat) / 2 ^ (8 * k) % 256 = 0 := by
          rw [hpow_div]; omega
        have hqge : loBits64.toNat / 2 ^ (8 * k) + (if (2 ^ 64 + y.toNat) % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k) then 1 else 0) ≤ (2 ^ 64 + y.toNat) / 2 ^ (8 * k) := by
          by_cases hlt_r : (2 ^ 64 + y.toNat) % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k)
          · simp only [hlt_r, ↓reduceIte]
            by_cases hle : (2 ^ 64 + y.toNat) / 2 ^ (8 * k) ≤ loBits64.toNat / 2 ^ (8 * k)
            · have hm := Nat.mul_le_mul_left (2 ^ (8 * k)) hle
              have ha := Nat.div_add_mod (2 ^ 64 + y.toNat) (2 ^ (8 * k))
              have hb := Nat.div_add_mod loBits64.toNat (2 ^ (8 * k))
              omega
            · omega
          · simp only [hlt_r, ↓reduceIte, Nat.add_zero]
            exact Nat.div_le_div_right (by omega)
        exact mod256_sub_one_or_two ((2 ^ 64 + y.toNat) / 2 ^ (8 * k)) (loBits64.toNat / 2 ^ (8 * k))
          (if (2 ^ 64 + y.toNat) % 2 ^ (8 * k) < loBits64.toNat % 2 ^ (8 * k) then 1 else 0)
          hsum_mod hlo_lane (by split <;> omega) hqge
    have hlt256 : byteLane (y - loBits64) k < 256 := Nat.mod_lt _ (by omega)
    have hdiv1 : byteLane (y - loBits64) k / 128 = 1 := by
      unfold byteLane at hlt256 ⊢
      omega
    simp [hdiv1]
  simp [h_sub, h_not, h_hi]

private theorem xor_not_byteLane_zero (v : BitVec 64) (k : Nat) (hk : k < 6)
    (heq : byteLane v k ^^^ byteLane v (k + 2) = 0xff) :
    byteLane (~~~(v ^^^ (v >>> 16))) k = 0 := by
  have hbyte_shift : byteLane (v >>> 16) k = byteLane v (k + 2) := by
    unfold byteLane
    rw [BitVec.toNat_ushiftRight, Nat.shiftRight_eq_div_pow, Nat.div_div_eq_div_mul]
    have hmul : 2 ^ 16 * 2 ^ (8 * k) = 2 ^ (8 * (k + 2)) := by
      rw [← Nat.pow_add]; congr 1; omega
    rw [hmul]
  have hbyte_xor : byteLane (v ^^^ (v >>> 16)) k = byteLane v k ^^^ byteLane v (k + 2) := by
    unfold byteLane
    apply Nat.eq_of_testBit_eq
    intro i
    by_cases hi : i < 8
    · have hdiv_xor : ∀ a b n : Nat, (a ^^^ b) / 2 ^ n = (a / 2 ^ n) ^^^ (b / 2 ^ n) := by
        intro a b n
        apply Nat.eq_of_testBit_eq
        intro j
        rw [Nat.testBit_div_two_pow, Nat.testBit_xor, Nat.testBit_xor,
            Nat.testBit_div_two_pow, Nat.testBit_div_two_pow]
      rw [show (256 : Nat) = 2 ^ 8 from rfl, Nat.testBit_mod_two_pow,
          show (v ^^^ (v >>> 16)).toNat = v.toNat ^^^ (v >>> 16).toNat from BitVec.toNat_xor _ _,
          hdiv_xor, Nat.testBit_xor, Nat.testBit_xor,
          Nat.testBit_mod_two_pow, Nat.testBit_mod_two_pow]
      simp only [hi, decide_true, Bool.true_and]
      congr 1
      rw [BitVec.toNat_ushiftRight, Nat.shiftRight_eq_div_pow, Nat.div_div_eq_div_mul]
      have hmul : 2 ^ 16 * 2 ^ (8 * k) = 2 ^ (8 * (k + 2)) := by
        rw [← Nat.pow_add]; congr 1; omega
      rw [hmul]
    · have hge : 2 ^ 8 ≤ 2 ^ i := Nat.pow_le_pow_right (by omega) (by omega)
      have hleft : ((v ^^^ (v >>> 16)).toNat / 2 ^ (8 * k) % 256).testBit i = false :=
        Nat.testBit_lt_two_pow (Nat.lt_of_lt_of_le (Nat.mod_lt _ (by omega)) hge)
      have hright_lt : (v.toNat / 2 ^ (8 * k) % 256) ^^^ (v.toNat / 2 ^ (8 * (k + 2)) % 256) < 2 ^ 8 :=
        Nat.xor_lt_two_pow (Nat.mod_lt _ (by omega)) (Nat.mod_lt _ (by omega))
      have hright : ((v.toNat / 2 ^ (8 * k) % 256) ^^^ (v.toNat / 2 ^ (8 * (k + 2)) % 256)).testBit i = false :=
        Nat.testBit_lt_two_pow (Nat.lt_of_lt_of_le hright_lt hge)
      rw [hleft, hright]
  have hbyte_not : byteLane (~~~(v ^^^ (v >>> 16))) k = 255 - byteLane (v ^^^ (v >>> 16)) k := by
    unfold byteLane
    have hlt : (v ^^^ (v >>> 16)).toNat < 2 ^ 64 := (v ^^^ (v >>> 16)).isLt
    rw [BitVec.toNat_not]
    rw [nat_sub_div_borrow (2 ^ 64 - 1) (v ^^^ (v >>> 16)).toNat (2 ^ (8 * k)) (Nat.two_pow_pos _) (by omega)]
    have hmax_mod : (2 ^ 64 - 1) % 2 ^ (8 * k) = 2 ^ (8 * k) - 1 := by
      have hd : 2 ^ (8 * k) ∣ 2 ^ 64 := Nat.pow_dvd_pow 2 (by omega)
      obtain ⟨m, hm⟩ := hd
      have hm_pos : 0 < m := by
        cases m with
        | zero => simp at hm
        | succ m' => omega
      have hrew : 2 ^ 64 - 1 = 2 ^ (8 * k) * (m - 1) + (2 ^ (8 * k) - 1) := by
        have h1 : 2 ^ (8 * k) * m = 2 ^ (8 * k) * (m - 1) + 2 ^ (8 * k) := by
          have hms : m = (m - 1) + 1 := by omega
          calc 2 ^ (8 * k) * m
              = 2 ^ (8 * k) * ((m - 1) + 1) := by rw [← hms]
            _ = 2 ^ (8 * k) * (m - 1) + 2 ^ (8 * k) * 1 := Nat.mul_add _ _ _
            _ = 2 ^ (8 * k) * (m - 1) + 2 ^ (8 * k) := by rw [Nat.mul_one]
        have hp := Nat.two_pow_pos (8 * k)
        omega
      rw [hrew, Nat.mul_add_mod, Nat.mod_eq_of_lt (by have := Nat.two_pow_pos (8 * k); omega)]
    have hnot_lt : ¬ (2 ^ 64 - 1) % 2 ^ (8 * k) < (v ^^^ (v >>> 16)).toNat % 2 ^ (8 * k) := by
      rw [hmax_mod]
      have := Nat.mod_lt (v ^^^ (v >>> 16)).toNat (Nat.two_pow_pos (8 * k))
      omega
    simp only [hnot_lt, ↓reduceIte, Nat.sub_zero]
    have hmax_div : ((2 ^ 64 - 1) / 2 ^ (8 * k)) % 256 = 255 := max64_div_pow8k_mod256 k (by omega)
    have hq_ge : (v ^^^ (v >>> 16)).toNat / 2 ^ (8 * k) ≤ (2 ^ 64 - 1) / 2 ^ (8 * k) :=
      Nat.div_le_div_right (by omega)
    omega
  rw [hbyte_not, hbyte_xor, heq]

/-- **Theorem 1b (`W6-M4` Stored-Block 5-Byte/u64 Zero-False-Negative):**
    Whenever a valid DEFLATE stored-block header (`LEN ^ NLEN = 0xffff`, i.e.
    `b_k ^ b_{k+2} = 0xff` and `b_{k+1} ^ b_{k+3} = 0xff`) begins at lane `k ∈ {0..4}`
    of a `u64` window `v`, bit `8 * k + 7` of `swarStoredPairMask v` is guaranteed `true`. -/
theorem swar_stored_pair_no_false_negative (v : BitVec 64) (k : Nat) (hk : k < 5)
    (h0 : byteLane v k ^^^ byteLane v (k + 2) = 0xff)
    (h1 : byteLane v (k + 1) ^^^ byteLane v (k + 3) = 0xff) :
    (swarStoredPairMask v).getLsbD (8 * k + 7) = true := by
  unfold swarStoredPairMask
  dsimp only
  simp only [BitVec.getLsbD_and]
  have hz0 : byteLane (~~~(v ^^^ (v >>> 16))) k = 0 :=
    xor_not_byteLane_zero v k (by omega) h0
  have hz1 : byteLane (~~~(v ^^^ (v >>> 16))) (k + 1) = 0 :=
    xor_not_byteLane_zero v (k + 1) (by omega) h1
  have hb0 : (swarZeroByteMask (~~~(v ^^^ (v >>> 16)))).getLsbD (8 * k + 7) = true :=
    swar_zero_byte_no_false_negative _ k (by omega) hz0
  have hb1 : (swarZeroByteMask (~~~(v ^^^ (v >>> 16))) >>> 8).getLsbD (8 * k + 7) = true := by
    rw [BitVec.getLsbD_ushiftRight]
    have hidx : 8 + (8 * k + 7) = 8 * (k + 1) + 7 := by omega
    rw [hidx]
    exact swar_zero_byte_no_false_negative _ (k + 1) (by omega) hz1
  have hp : pairMask64.getLsbD (8 * k + 7) = true := pairMask64_bit k hk
  simp [hb0, hb1, hp]

/-- Stride-5 coverage: stepping `q += 5` covers every offset `i ∈ [start, end)` with zero gaps. -/
theorem swar_stride5_covers_all_offsets (start i : Nat) (h : start ≤ i) :
    ∃ (step off : Nat), off < 5 ∧ i = start + 5 * step + off := by
  refine ⟨(i - start) / 5, (i - start) % 5, Nat.mod_lt _ (by omega), by omega⟩

/-! ## 2. `W6-M1`: Exact `R192K` L2 Residency, Margin Safety & Stride Bounds -/

def w6Window : Nat := 32768
def w6LinOutMargin : Nat := 322
def w6R192KCapU16 : Nat := 98304
def w6R384KCapU16 : Nat := 196608
def i9L2Bytes : Nat := 262144

def w6R192KRewindAt : Nat := w6R192KCapU16 - w6LinOutMargin
def w6R192KStride : Nat := w6R192KRewindAt - w6Window

/-- **Theorem 2a (`W6-M1` L2 Residency vs W5 Accidental `384 KiB` Ring):**
    Exact `R192K` fits inside i9-10900K's 256 KiB L2 with 64 KiB headroom; W5's accidental
    doubled ring (`393_216 B`) overflows L2 by 128 KiB. `LIN_OUT_MARGIN = 322 ≥ 288` covers
    max match `258` + AVX2 scratch `30`, with exact rewind stride `65_214` entries. -/
theorem w6_r192k_l2_resident :
    2 * w6R192KCapU16 = 196608 ∧
    2 * w6R192KCapU16 + 65536 = i9L2Bytes ∧
    2 * w6R384KCapU16 = 393216 ∧
    i9L2Bytes < 2 * w6R384KCapU16 ∧
    w6LinOutMargin ≥ 288 ∧
    w6R192KRewindAt = 97982 ∧
    w6R192KStride = 65214 := by
  decide

/-- Soundness link to `Upigz.RingLinear.runRing_extractWindow_eq` at exact `R192K` `rewindAt`. -/
theorem w6_r192k_ring_sound (syms : List Deflate.Spec.LZ77Symbol)
    (P W : List (WindowSym w6Window))
    (hW : W.length = w6Window) (hdist : distsWithinLZ77 w6Window syms) :
    (runRing w6Window w6R192KRewindAt (liftSyms w6Window syms) W).map (tailN w6Window) =
      (resolve (liftSyms w6Window syms) (P ++ W)).map (tailN w6Window) :=
  runRing_extractWindow_eq (n := w6Window) (rewindAt := w6R192KRewindAt) (by decide) syms P W hW hdist

/-- Rewind copy-byte upper bound linked to `Upigz.CostSemantics.ring_linear_rewind_bound`. -/
theorem w6_r192k_rewind_cost_bound (emitted : Nat) :
    rewindCount w6R192KStride emitted * w6R192KStride ≤ emitted ∧
    rewindCopyBytes w6Window w6R192KStride emitted ≤ 2 * w6Window * (emitted / w6R192KStride) :=
  ring_linear_rewind_bound w6Window w6R192KRewindAt emitted (by decide)

/-! ## 3. `W6-M2`: Split-CV Targeted `notify_one` Wakeup & Worker-Cap Bounds -/

def w6SpawnedWorkers (threads nChunks : Nat) : Nat :=
  if nChunks ≤ 1 then 0 else min (threads - 1) (nChunks - 1)

def w6TargetedWakes (need idle : Nat) : Nat :=
  min need idle

/-- **Theorem 3a (`W6-M2` Worker Cap & Single-Chunk/Small-Member Zero-Spawn):** -/
theorem w6_worker_cap_bounds (threads nChunks : Nat) (ht : 1 ≤ threads) :
    w6SpawnedWorkers threads nChunks + 1 ≤ max 1 nChunks ∧
    w6SpawnedWorkers threads nChunks ≤ threads - 1 ∧
    (nChunks ≤ 1 → w6SpawnedWorkers threads nChunks = 0) := by
  unfold w6SpawnedWorkers
  split
  · next hle => refine ⟨by omega, by omega, fun _ => rfl⟩
  · next hgt => refine ⟨by omega, by omega, fun h => absurd h hgt⟩

/-- **Theorem 3b (`W6-M2` Targeted Wakeup Strictly Dominates `notify_all` Broadcast):** -/
theorem w6_targeted_wakes_le_broadcast (need idle : Nat) :
    w6TargetedWakes need idle ≤ idle ∧
    (need < idle → w6TargetedWakes need idle < idle) := by
  unfold w6TargetedWakes
  exact ⟨Nat.min_le_right need idle, fun h => by omega⟩

/-! ## 4. `W6-M5`: Zero-Copy `DirectDecoder` Chunk 0 Cost Dominance & CRC Equivalence -/

def c0DirectCost (outBytes : Nat) : CostOps :=
  { outputBytes := outBytes, crcBytes := outBytes }

def c0TokenizedCost (outBytes tokenCmds tokenLitBytes replayMatchCopies : Nat) : CostOps :=
  { outputBytes := outBytes
    crcBytes := outBytes
    tokenCmds := tokenCmds
    tokenLitBytes := tokenLitBytes
    replayMatchCopies := replayMatchCopies }

/-- **Theorem 4 (`W6-M5` Zero-Copy Chunk 0 Cost Dominance & Exact CRC Chaining):** -/
theorem w6_m5_c0_zero_token_dominance
    (c0 rest : List UInt8)
    (tokenCmds tokenLitBytes replayMatchCopies : Nat) :
    let dc := c0DirectCost c0.length
    let tc := c0TokenizedCost c0.length tokenCmds tokenLitBytes replayMatchCopies
    dc.outputBytes = tc.outputBytes ∧
    dc.crcBytes = tc.crcBytes ∧
    dc.tokenCmds = 0 ∧
    dc.tokenLitBytes = 0 ∧
    dc.markerSubsts = 0 ∧
    dc.replayMatchCopies = 0 ∧
    dc.tokenCmds + dc.tokenLitBytes + dc.replayMatchCopies ≤
      tc.tokenCmds + tc.tokenLitBytes + tc.replayMatchCopies ∧
    ((0 < tokenCmds ∨ 0 < tokenLitBytes) →
      dc.tokenCmds + dc.tokenLitBytes + dc.replayMatchCopies <
      tc.tokenCmds + tc.tokenLitBytes + tc.replayMatchCopies) ∧
    crcCombine (crc32 c0) (crc32 rest) rest.length = crc32 (c0 ++ rest) := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, by simp [c0DirectCost, c0TokenizedCost], ?_,
    directAfterDeath_crc_combine c0 rest⟩
  intro hpos
  simp [c0DirectCost, c0TokenizedCost]
  omega

/-! ## 5. `W6-M3a`: Adjusted Stream-Agnostic `AdaptiveW6` Chunk-Sizing Bounds -/

def w6MinCallerCb : Nat := 65536
def w6HalfChunkBytes : Nat := 524288

/-- Exact mirror of `dispatch.rs:effective_chunk_bytes(ChunkPolicy::AdaptiveW6, ...)`. -/
def w6EffectiveChunkBytes (threads gzBytes callerCb : Nat) (isFresh : Bool) : Nat :=
  let t := max 1 threads
  let caller := max w6MinCallerCb callerCb
  if t < 3 then caller
  else if isFresh || gzBytes < caller * 2 then caller
  else
    let nCaller := (gzBytes + caller - 1) / caller
    if nCaller ≥ t then caller
    else
      let floor := min w6HalfChunkBytes caller
      let target := gzBytes / t
      min caller (max floor target)

/-- **Theorem 5a (`W6-M3a` Fresh Always Retains `FixedCaller`):** -/
theorem w6_adaptive_fresh_fixed (threads gzBytes callerCb : Nat) :
    w6EffectiveChunkBytes threads gzBytes callerCb true = max w6MinCallerCb callerCb := by
  unfold w6EffectiveChunkBytes
  simp only [Bool.true_or, ↓reduceIte]
  split <;> rfl

/-- **Theorem 5b (`W6-M3a` Saturated Streams Never Over-Split):** -/
theorem w6_adaptive_saturated_fixed (threads gzBytes callerCb : Nat)
    (hsat : (gzBytes + max w6MinCallerCb callerCb - 1) / max w6MinCallerCb callerCb ≥ max 1 threads) :
    w6EffectiveChunkBytes threads gzBytes callerCb false = max w6MinCallerCb callerCb := by
  unfold w6EffectiveChunkBytes
  dsimp only
  split
  · rfl
  · split
    · rfl
    · simp

/-- **Theorem 5c (`W6-M3a` Universal Floor & Cap Bounds):** -/
theorem w6_adaptive_floor_and_cap (threads gzBytes callerCb : Nat) (isFresh : Bool) :
    min w6HalfChunkBytes (max w6MinCallerCb callerCb) ≤
      w6EffectiveChunkBytes threads gzBytes callerCb isFresh ∧
    w6EffectiveChunkBytes threads gzBytes callerCb isFresh ≤
      max w6MinCallerCb callerCb := by
  unfold w6EffectiveChunkBytes
  dsimp only
  split
  · exact ⟨Nat.min_le_right _ _, Nat.le_refl _⟩
  · split
    · exact ⟨Nat.min_le_right _ _, Nat.le_refl _⟩
    · split
      · exact ⟨Nat.min_le_right _ _, Nat.le_refl _⟩
      · exact ⟨by omega, by omega⟩

end Upigz.Wave6Mechanisms

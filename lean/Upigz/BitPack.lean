/-!
# Shared Bitfield Packing Lemmas

Pure `Nat` bitfield lemmas for packing and unpacking non-overlapping unsigned fields
`(hi <<< k) ||| lo` with `lo < 2 ^ k`. Shared by `Upigz.TokenReplay` and `Upigz.StreamIntegrity`
to avoid duplicating per-field `Nat.testBit` case splits. Uses only standard Lean axioms
(zero `Classical.choice`, zero `bv_decide`/`native_decide`).
-/

namespace Upigz.BitPack

theorem testBit_lt_pow2 (x k i : Nat) (hx : x < 2 ^ k) (hi : k ≤ i) :
    x.testBit i = false :=
  Nat.testBit_lt_two_pow (Nat.lt_of_lt_of_le hx (Nat.pow_le_pow_right (by decide) hi))

theorem and_mask_lt (x k : Nat) : x &&& (2 ^ k - 1) < 2 ^ k := by
  rw [Nat.and_two_pow_sub_one_eq_mod]
  exact Nat.mod_lt _ (Nat.two_pow_pos k)

theorem testBit_mask (k i : Nat) : (2 ^ k - 1).testBit i = decide (i < k) :=
  Nat.testBit_two_pow_sub_one k i

theorem testBit_pack2 (hi lo k i : Nat) (hlo : lo < 2 ^ k) :
    ((hi <<< k) ||| lo).testBit i = if i < k then lo.testBit i else hi.testBit (i - k) := by
  rw [Nat.testBit_or, Nat.testBit_shiftLeft]
  by_cases h : i < k
  · simp [h, show ¬ (k ≤ i) by omega]
  · have hge : k ≤ i := Nat.le_of_not_lt h
    simp [h, hge, testBit_lt_pow2 lo k i hlo hge]

theorem pack2_shiftRight (hi lo k : Nat) (hlo : lo < 2 ^ k) :
    ((hi <<< k) ||| lo) >>> k = hi := by
  apply Nat.eq_of_testBit_eq; intro i
  rw [Nat.testBit_shiftRight, testBit_pack2 hi lo k (k + i) hlo]
  simp [show ¬ (k + i < k) by omega, Nat.add_sub_cancel_left]

theorem pack2_and_mask (hi lo k : Nat) (hlo : lo < 2 ^ k) :
    ((hi <<< k) ||| lo) &&& (2 ^ k - 1) = lo := by
  apply Nat.eq_of_testBit_eq; intro i
  rw [Nat.testBit_and, testBit_pack2 hi lo k i hlo, testBit_mask]
  by_cases h : i < k
  · simp [h]
  · simp [h, testBit_lt_pow2 lo k i hlo (Nat.le_of_not_lt h)]

theorem pack2_lt (hi lo w k : Nat) (hhi : hi < 2 ^ w) (hlo : lo < 2 ^ k) :
    (hi <<< k) ||| lo < 2 ^ (w + k) :=
  Nat.or_lt_two_pow
    (by rw [Nat.shiftLeft_eq, Nat.pow_add]; exact Nat.mul_lt_mul_of_pos_right hhi (Nat.two_pow_pos k))
    (Nat.lt_of_lt_of_le hlo (Nat.pow_le_pow_right (by decide) (Nat.le_add_left k w)))

theorem pack2_reconstruct (x k : Nat) :
    ((x >>> k) <<< k) ||| (x &&& (2 ^ k - 1)) = x := by
  apply Nat.eq_of_testBit_eq; intro i
  rw [testBit_pack2 (x >>> k) (x &&& (2 ^ k - 1)) k i (and_mask_lt x k),
    Nat.testBit_and, testBit_mask, Nat.testBit_shiftRight]
  by_cases h : i < k
  · simp [h]
  · simp [h, show k + (i - k) = i by omega]

end Upigz.BitPack

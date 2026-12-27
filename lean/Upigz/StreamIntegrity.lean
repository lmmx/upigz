import Mathlib.Algebra.Group.Defs
import Mathlib.Algebra.BigOperators.Group.List.Basic
import Mathlib.Logic.Function.Iterate
import Upigz.BitPack

/-!
# Multi-member concatenation, IEEE 802.3 CRC-32 combine, ISIZE, and trailer exactness

Formalizes end-to-end stream integrity guarantees for multi-member gzip decoding:
* **IEEE 802.3 CRC-32 (`0xEDB88320`)**: `crcBitSteps` and `crcZero` expressed via Mathlib's
  `Function.iterate`, deriving linearity and additivity from `Function.iterate_add_apply` and a
  single 4-line `iterate_xor` helper.
* **`CrcChunk` monoid**: registers the semidirect-product `Monoid` on `(crc32 bs, bs.length)`
  and connects `crc32_combine_fold` to Mathlib's `List.prod` / `List.prod_cons`.
* **Concrete IEEE 802.3 / RFC 1952 check vector**: `crc32_check_vector` (`"123456789" → 0xCBF43926#32`,
  kernel-checked via `decide +kernel`, zero custom axioms; addresses Pass A finding #5).
* **`ISIZE` mod `2^32`**: additivity, associativity, fold, and wraparound example.
* **Exact 8-byte little-endian trailer**: round-trip using shared `Upigz.BitPack` lemmas.
* **Multi-member concatenation & exact-EOF acceptance**.
-/

namespace Upigz.StreamIntegrity

open Upigz.BitPack

/-! ## 1. IEEE 802.3 CRC-32 algebraic model over `BitVec 32` -/

/-- Reflected IEEE 802.3 / zlib / gzip CRC-32 generator polynomial. -/
abbrev crcPoly : BitVec 32 := 0xEDB88320#32

/-- Single LSB-first polynomial division step. -/
def crcBitStep (c : BitVec 32) : BitVec 32 :=
  if c.getLsbD 0 then (c >>> 1) ^^^ crcPoly else c >>> 1

/-- `crcBitStep` is strictly linear over `GF(2)` (XOR). -/
theorem crcBitStep_xor (a b : BitVec 32) :
    crcBitStep (a ^^^ b) = crcBitStep a ^^^ crcBitStep b := by
  unfold crcBitStep
  rw [BitVec.getLsbD_xor, BitVec.ushiftRight_xor_distrib]
  apply BitVec.eq_of_getLsbD_eq; intro i _
  cases ha : a.getLsbD 0 <;> cases hb : b.getLsbD 0 <;>
    simp only [Bool.false_xor, Bool.true_xor, Bool.not_false, Bool.not_true,
      ↓reduceIte, Bool.false_eq_true, BitVec.getLsbD_xor] <;>
    cases (a >>> 1).getLsbD i <;> cases (b >>> 1).getLsbD i <;> cases crcPoly.getLsbD i <;> rfl

theorem crcBitStep_zero : crcBitStep 0#32 = 0#32 := by
  simp [crcBitStep]

/-- Generic `GF(2)`-linearity for `k`-fold iteration of an XOR-linear operator. -/
private theorem iterate_xor (f : BitVec 32 → BitVec 32)
    (hf : ∀ a b, f (a ^^^ b) = f a ^^^ f b) (k : Nat) (a b : BitVec 32) :
    f^[k] (a ^^^ b) = f^[k] a ^^^ f^[k] b := by
  induction k generalizing a b with
  | zero => rfl
  | succ k ih => simp only [Function.iterate_succ_apply, hf, ih]

private theorem iterate_zero (f : BitVec 32 → BitVec 32) (h0 : f 0#32 = 0#32) (k : Nat) :
    f^[k] 0#32 = 0#32 := by
  induction k with
  | zero => rfl
  | succ k ih => simp [Function.iterate_succ_apply', ih, h0]

/-- Iterate `crcBitStep` `k` times (defined via Mathlib's `Function.iterate`). -/
def crcBitSteps (k : Nat) (c : BitVec 32) : BitVec 32 :=
  crcBitStep^[k] c

theorem crcBitSteps_xor (k : Nat) (a b : BitVec 32) :
    crcBitSteps k (a ^^^ b) = crcBitSteps k a ^^^ crcBitSteps k b :=
  iterate_xor crcBitStep crcBitStep_xor k a b

theorem crcBitSteps_zero (k : Nat) : crcBitSteps k 0#32 = 0#32 :=
  iterate_zero crcBitStep crcBitStep_zero k

/-- Zero-extend an 8-bit byte to a 32-bit state vector. -/
def byteToBV (b : UInt8) : BitVec 32 :=
  b.toBitVec.zeroExtend 32

theorem byteToBV_zero : byteToBV 0 = 0#32 := rfl

/-- Process one byte through the reflected CRC-32 state machine. -/
def crcByteStep (c : BitVec 32) (b : UInt8) : BitVec 32 :=
  crcBitSteps 8 (c ^^^ byteToBV b)

/-- Advancing the CRC state by one zero byte (linear operator on `BitVec 32`). -/
def crcZeroByte (c : BitVec 32) : BitVec 32 :=
  crcByteStep c 0

theorem crcZeroByte_eq (c : BitVec 32) : crcZeroByte c = crcBitSteps 8 c := by
  simp [crcZeroByte, crcByteStep, byteToBV_zero]

theorem crcZeroByte_xor (a b : BitVec 32) :
    crcZeroByte (a ^^^ b) = crcZeroByte a ^^^ crcZeroByte b := by
  simp only [crcZeroByte_eq, crcBitSteps_xor]

theorem crcZeroByte_zero : crcZeroByte 0#32 = 0#32 := by
  simp [crcZeroByte_eq, crcBitSteps_zero]

/-- Affine decomposition: perturbing the input state by `a` adds `crcZeroByte a` to the output. -/
theorem crcByteStep_xor_state (a b : BitVec 32) (x : UInt8) :
    crcByteStep (a ^^^ b) x = crcZeroByte a ^^^ crcByteStep b x := by
  unfold crcByteStep
  rw [BitVec.xor_assoc, crcBitSteps_xor, crcZeroByte_eq]

/-- Advance a CRC state by `n` zero bytes (exact linear operator `M^n`, via `Function.iterate`). -/
def crcZero (n : Nat) (c : BitVec 32) : BitVec 32 :=
  crcZeroByte^[n] c

theorem crcZero_xor (n : Nat) (a b : BitVec 32) :
    crcZero n (a ^^^ b) = crcZero n a ^^^ crcZero n b :=
  iterate_xor crcZeroByte crcZeroByte_xor n a b

theorem crcZero_zero (n : Nat) : crcZero n 0#32 = 0#32 :=
  iterate_zero crcZeroByte crcZeroByte_zero n

theorem crcZero_add (m n : Nat) (c : BitVec 32) :
    crcZero (m + n) c = crcZero n (crcZero m c) := by
  unfold crcZero
  rw [Nat.add_comm, Function.iterate_add_apply]

/-- Unfinalized CRC-32 fold over a byte list. -/
def crcRaw (init : BitVec 32) (bs : List UInt8) : BitVec 32 :=
  bs.foldl crcByteStep init

theorem crcRaw_append (init : BitVec 32) (a b : List UInt8) :
    crcRaw init (a ++ b) = crcRaw (crcRaw init a) b := by
  simp [crcRaw, List.foldl_append]

/-- **Linear operator decomposition for `crcRaw`.** -/
theorem crcRaw_xor_decomp (a b : BitVec 32) (bs : List UInt8) :
    crcRaw (a ^^^ b) bs = crcZero bs.length a ^^^ crcRaw b bs := by
  induction bs generalizing a b with
  | nil => simp [crcRaw, crcZero]
  | cons x xs ih =>
      simp only [crcRaw, List.foldl_cons, List.length_cons, crcZero, Function.iterate_succ_apply]
      rw [crcByteStep_xor_state]
      exact ih (crcZeroByte a) (crcByteStep b x)

/-- Finalized IEEE 802.3 CRC-32 (pre- and post-inversion by `0xFFFFFFFF`). -/
def crc32 (bs : List UInt8) : BitVec 32 :=
  ~~~ (crcRaw (~~~ 0#32) bs)

theorem crc32_nil : crc32 [] = 0#32 := by
  simp [crc32, crcRaw]

/-- Standard IEEE 802.3 / RFC 1952 check vector: `CRC-32("123456789") = 0xCBF43926`
    (kernel-checked via step-by-step `decide`, zero custom axioms; addresses Pass A finding #5). -/
theorem crc32_check_vector :
    crc32 [49, 50, 51, 52, 53, 54, 55, 56, 57] = 0xCBF43926#32 := by
  decide +kernel

/-- Exact CRC-32 combine operator (`zlib::crc32_combine`, `crc32fast::Hasher::combine`). -/
def crcCombine (crcA crcB : BitVec 32) (lenB : Nat) : BitVec 32 :=
  crcZero lenB crcA ^^^ crcB

/-- **CRC-32 Homomorphism Theorem.** -/
theorem crc32_combine_eq_append (a b : List UInt8) :
    crcCombine (crc32 a) (crc32 b) b.length = crc32 (a ++ b) := by
  unfold crcCombine crc32
  have hinv : crcRaw (~~~ 0#32) a = ~~~ (crcRaw (~~~ 0#32) a) ^^^ (~~~ 0#32) := by
    apply BitVec.eq_of_getLsbD_eq; intro i hi
    have h1 : (~~~ 0#32).getLsbD i = true := by
      rw [BitVec.getLsbD_not, BitVec.getLsbD_zero]; simp [hi]
    rw [BitVec.getLsbD_xor, BitVec.getLsbD_not, h1]; simp [hi]
  rw [crcRaw_append,
      show crcRaw (crcRaw (~~~ 0#32) a) b = crcRaw (~~~ (crcRaw (~~~ 0#32) a) ^^^ (~~~ 0#32)) b
        from congrArg (fun x => crcRaw x b) hinv,
      crcRaw_xor_decomp]
  apply BitVec.eq_of_getLsbD_eq; intro i hi
  simp [hi]

/-- **Associativity of `crcCombine`** (supports parallel tree-reduction combine). -/
theorem crcCombine_assoc (cA cB cC : BitVec 32) (lenB lenC : Nat) :
    crcCombine (crcCombine cA cB lenB) cC lenC
      = crcCombine cA (crcCombine cB cC lenC) (lenB + lenC) := by
  unfold crcCombine
  rw [crcZero_xor, crcZero_add, BitVec.xor_assoc]

theorem crcCombine_empty_left (cB : BitVec 32) (lenB : Nat) :
    crcCombine (crc32 []) cB lenB = cB := by
  simp [crcCombine, crc32_nil, crcZero_zero]

theorem crcCombine_empty_right (cA : BitVec 32) :
    crcCombine cA (crc32 []) 0 = cA := by
  simp [crcCombine, crc32_nil, crcZero]

/-- Semidirect-product monoid packaging `(crc, len)` pairs under `crcCombine`. -/
@[ext]
structure CrcChunk where
  crc : BitVec 32
  len : Nat
  deriving DecidableEq, Repr

instance : Monoid CrcChunk where
  one := ⟨0#32, 0⟩
  mul a b := ⟨crcCombine a.crc b.crc b.len, a.len + b.len⟩
  mul_assoc a b c := by
    apply CrcChunk.ext
    · exact crcCombine_assoc a.crc b.crc c.crc b.len c.len
    · exact Nat.add_assoc a.len b.len c.len
  one_mul a := by
    apply CrcChunk.ext
    · exact crcCombine_empty_left a.crc a.len
    · exact Nat.zero_add a.len
  mul_one a := by
    apply CrcChunk.ext
    · exact crcCombine_empty_right a.crc
    · exact Nat.add_zero a.len

/-- `CrcChunk` summary of a byte list forms a `MonoidHom` from `List UInt8` (under append). -/
def crcChunkOf (bs : List UInt8) : CrcChunk := ⟨crc32 bs, bs.length⟩

theorem crcChunkOf_list_prod (chunks : List (List UInt8)) :
    (chunks.map crcChunkOf).prod = crcChunkOf chunks.flatten := by
  induction chunks with
  | nil => simp [crcChunkOf, crc32_nil]; rfl
  | cons c cs ih =>
      simp only [List.map_cons, List.prod_cons, List.flatten_cons, ih]
      apply CrcChunk.ext
      · exact crc32_combine_eq_append c cs.flatten
      · exact (List.length_append ..).symm

/-- Folding `(crc, len)` pairs with `crcCombine` over any list of chunks equals `crc32` of
    their concatenation. -/
theorem crc32_combine_fold (chunks : List (List UInt8)) :
    (chunks.foldl (fun (acc : BitVec 32 × Nat) c =>
        (crcCombine acc.1 (crc32 c) c.length, acc.2 + c.length)) (0#32, 0))
      = (crc32 chunks.flatten, chunks.flatten.length) := by
  have hfold : ∀ (init : CrcChunk) (cs : List (List UInt8)),
      cs.foldl (fun (acc : BitVec 32 × Nat) c =>
        (crcCombine acc.1 (crc32 c) c.length, acc.2 + c.length)) (init.crc, init.len)
      = ((init * (cs.map crcChunkOf).prod).crc, (init * (cs.map crcChunkOf).prod).len) := by
    intro init cs
    induction cs generalizing init with
    | nil => simp
    | cons c cs ih =>
        simp only [List.foldl_cons, List.map_cons, List.prod_cons]
        have := ih (init * crcChunkOf c)
        rw [mul_assoc] at this
        exact this
  have h := hfold 1 chunks
  rw [one_mul, crcChunkOf_list_prod] at h
  exact h

/-! ## 2. `ISIZE` mod `2^32` additivity -/

abbrev isizeMod : Nat := 2 ^ 32

/-- Gzip trailer `ISIZE`: uncompressed payload length modulo `2^32`. -/
def isize (bs : List UInt8) : Nat :=
  bs.length % isizeMod

/-- `ISIZE` is additive modulo `2^32` over concatenation. -/
theorem isize_append (a b : List UInt8) :
    isize (a ++ b) = (isize a + isize b) % isizeMod := by
  simp [isize, List.length_append, Nat.add_mod]

/-- Modular addition is associative modulo `2^32`. -/
theorem isize_add_assoc (a b c : Nat) :
    ((a + b) % isizeMod + c) % isizeMod = (a + (b + c) % isizeMod) % isizeMod := by
  rw [Nat.mod_add_mod, Nat.add_mod_mod, Nat.add_assoc]

/-- Folding `ISIZE` over any list of chunks equals `isize` of their concatenation. -/
theorem isize_fold (chunks : List (List UInt8)) :
    chunks.foldl (fun acc c => (acc + isize c) % isizeMod) 0 = isize chunks.flatten := by
  have hgen : ∀ (init : List UInt8) (cs : List (List UInt8)),
      cs.foldl (fun acc c => (acc + isize c) % isizeMod) (isize init)
        = isize (init ++ cs.flatten) := by
    intro init cs
    induction cs generalizing init with
    | nil => simp
    | cons c cs ih =>
        simp only [List.foldl_cons, List.flatten_cons]
        rw [← isize_append, ih (init ++ c)]; simp [List.append_assoc]
  simpa [isize] using hgen [] chunks

/-- Explicit wraparound past `2^32`: `(2^32 - 5) + 12 ≡ 7 (mod 2^32)`. -/
theorem isize_wraparound_example :
    ((isizeMod - 5) + 12) % isizeMod = 7 := rfl

/-! ## 3. Exact 8-byte little-endian trailer & verification -/

/-- Encode a 32-bit unsigned integer as 4 little-endian bytes. -/
def encodeU32LE (v : Nat) : List UInt8 :=
  [UInt8.ofNat (v &&& 0xFF),
   UInt8.ofNat ((v >>> 8) &&& 0xFF),
   UInt8.ofNat ((v >>> 16) &&& 0xFF),
   UInt8.ofNat ((v >>> 24) &&& 0xFF)]

/-- Decode 4 little-endian bytes into a natural number `< 2^32`. -/
def decodeU32LE : List UInt8 → Option Nat
  | [b0, b1, b2, b3] =>
      some (b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24))
  | _ => none

/-- Little-endian 4-byte packing round-trip using `Upigz.BitPack` (`and_mask_lt`, `testBit_mask`, `testBit_lt_pow2`). -/
theorem decodeU32LE_encodeU32LE (v : Nat) (hv : v < 2 ^ 32) :
    decodeU32LE (encodeU32LE v) = some v := by
  simp only [encodeU32LE, decodeU32LE, Option.some.injEq]
  have hmod : ∀ x, (UInt8.ofNat (x &&& 0xFF)).toNat = x &&& (2 ^ 8 - 1) := by
    intro x
    rw [UInt8.toNat_ofNat', Nat.mod_eq_of_lt (and_mask_lt x 8)]
  rw [hmod, hmod, hmod, hmod]
  have h24 : (v >>> 24) &&& (2 ^ 8 - 1) = v >>> 24 := by
    apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_and, testBit_mask]
    by_cases h : i < 8
    · simp [h]
    · simp [h, testBit_lt_pow2 (v >>> 24) 8 i
        (by rw [Nat.shiftRight_eq_div_pow]; exact Nat.div_lt_of_lt_mul (Nat.lt_of_lt_of_le hv (by decide)))
        (Nat.le_of_not_lt h)]
  rw [h24]
  apply Nat.eq_of_testBit_eq; intro i
  rw [Nat.testBit_or, Nat.testBit_or, Nat.testBit_or,
      Nat.testBit_shiftLeft, Nat.testBit_shiftLeft, Nat.testBit_shiftLeft,
      Nat.testBit_and, Nat.testBit_and, Nat.testBit_and,
      testBit_mask, testBit_mask, testBit_mask,
      Nat.testBit_shiftRight, Nat.testBit_shiftRight, Nat.testBit_shiftRight]
  by_cases h8 : i < 8
  · simp [h8, show ¬ 8 ≤ i by omega, show ¬ 16 ≤ i by omega, show ¬ 24 ≤ i by omega]
  · by_cases h16 : i < 16
    · simp [h8, show 8 ≤ i by omega, show i - 8 < 8 by omega,
        show ¬ 16 ≤ i by omega, show ¬ 24 ≤ i by omega, show 8 + (i - 8) = i by omega]
    · by_cases h24' : i < 24
      · simp [h8, show 8 ≤ i by omega, show ¬ i - 8 < 8 by omega,
          show 16 ≤ i by omega, show i - 16 < 8 by omega, show ¬ 24 ≤ i by omega,
          show 16 + (i - 16) = i by omega]
      · simp [h8, show 8 ≤ i by omega, show ¬ i - 8 < 8 by omega,
          show 16 ≤ i by omega, show ¬ i - 16 < 8 by omega, show 24 ≤ i by omega,
          show 24 + (i - 24) = i by omega]

/-- Converse round-trip: any 4-byte sequence accepted by `decodeU32LE` re-encodes identically
    and represents a value strictly below `2^32`. -/
theorem encodeU32LE_decodeU32LE (bs : List UInt8) (v : Nat)
    (h : decodeU32LE bs = some v) :
    encodeU32LE v = bs ∧ v < isizeMod := by
  match bs with
  | [b0, b1, b2, b3] =>
      simp only [decodeU32LE, Option.some.injEq] at h
      subst h
      have htb0 : ∀ i, 8 ≤ i → b0.toNat.testBit i = false := fun i hi =>
        testBit_lt_pow2 b0.toNat 8 i b0.toNat_lt hi
      have htb1 : ∀ i, 8 ≤ i → b1.toNat.testBit i = false := fun i hi =>
        testBit_lt_pow2 b1.toNat 8 i b1.toNat_lt hi
      have htb2 : ∀ i, 8 ≤ i → b2.toNat.testBit i = false := fun i hi =>
        testBit_lt_pow2 b2.toNat 8 i b2.toNat_lt hi
      have hbyte : ∀ (x : UInt8) (n : Nat), n = x.toNat → UInt8.ofNat n = x := by
        intro x n hn; subst hn; exact UInt8.ofNat_toNat
      have h0 : (b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24)) &&& 0xFF
          = b0.toNat := by
        apply Nat.eq_of_testBit_eq; intro i
        rw [Nat.testBit_and, show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, testBit_mask,
            Nat.testBit_or, Nat.testBit_or, Nat.testBit_or,
            Nat.testBit_shiftLeft, Nat.testBit_shiftLeft, Nat.testBit_shiftLeft]
        by_cases hi : i < 8
        · simp [hi, show ¬ 8 ≤ i by omega, show ¬ 16 ≤ i by omega, show ¬ 24 ≤ i by omega]
        · simp [hi, htb0 i (Nat.le_of_not_lt hi)]
      have h1 : ((b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24)) >>> 8) &&& 0xFF
          = b1.toNat := by
        apply Nat.eq_of_testBit_eq; intro i
        rw [Nat.testBit_and, show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, testBit_mask,
            Nat.testBit_shiftRight,
            Nat.testBit_or, Nat.testBit_or, Nat.testBit_or,
            Nat.testBit_shiftLeft, Nat.testBit_shiftLeft, Nat.testBit_shiftLeft]
        by_cases hi : i < 8
        · simp [hi, htb0 (8 + i) (by omega), show 8 ≤ 8 + i by omega,
            show ¬ 16 ≤ 8 + i by omega, show ¬ 24 ≤ 8 + i by omega,
            show 8 + i - 8 = i by omega]
        · simp [hi, htb1 i (Nat.le_of_not_lt hi)]
      have h2 : ((b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24)) >>> 16) &&& 0xFF
          = b2.toNat := by
        apply Nat.eq_of_testBit_eq; intro i
        rw [Nat.testBit_and, show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, testBit_mask,
            Nat.testBit_shiftRight,
            Nat.testBit_or, Nat.testBit_or, Nat.testBit_or,
            Nat.testBit_shiftLeft, Nat.testBit_shiftLeft, Nat.testBit_shiftLeft]
        by_cases hi : i < 8
        · simp [hi, htb0 (16 + i) (by omega), htb1 (16 + i - 8) (by omega),
            show 8 ≤ 16 + i by omega, show 16 ≤ 16 + i by omega,
            show ¬ 24 ≤ 16 + i by omega, show 16 + i - 16 = i by omega]
        · simp [hi, htb2 i (Nat.le_of_not_lt hi)]
      have h3 : ((b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24)) >>> 24) &&& 0xFF
          = b3.toNat := by
        apply Nat.eq_of_testBit_eq; intro i
        rw [Nat.testBit_and, show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, testBit_mask,
            Nat.testBit_shiftRight,
            Nat.testBit_or, Nat.testBit_or, Nat.testBit_or,
            Nat.testBit_shiftLeft, Nat.testBit_shiftLeft, Nat.testBit_shiftLeft]
        by_cases hi : i < 8
        · simp [hi, htb0 (24 + i) (by omega), htb1 (24 + i - 8) (by omega),
            htb2 (24 + i - 16) (by omega),
            show 8 ≤ 24 + i by omega, show 16 ≤ 24 + i by omega,
            show 24 ≤ 24 + i by omega, show 24 + i - 24 = i by omega]
        · simp [hi, testBit_lt_pow2 b3.toNat 8 i b3.toNat_lt (Nat.le_of_not_lt hi)]
      have hlt : b0.toNat ||| (b1.toNat <<< 8) ||| (b2.toNat <<< 16) ||| (b3.toNat <<< 24) < isizeMod := by
        have hb0 : b0.toNat < 2 ^ 32 := Nat.lt_of_lt_of_le b0.toNat_lt (by decide)
        have hb1 : b1.toNat <<< 8 < 2 ^ 32 := by
          rw [Nat.shiftLeft_eq]
          exact Nat.lt_of_lt_of_le (Nat.mul_lt_mul_of_pos_right b1.toNat_lt (by decide)) (by decide)
        have hb2 : b2.toNat <<< 16 < 2 ^ 32 := by
          rw [Nat.shiftLeft_eq]
          exact Nat.lt_of_lt_of_le (Nat.mul_lt_mul_of_pos_right b2.toNat_lt (by decide)) (by decide)
        have hb3 : b3.toNat <<< 24 < 2 ^ 32 := by
          rw [Nat.shiftLeft_eq]
          exact Nat.mul_lt_mul_of_pos_right b3.toNat_lt (by decide)
        exact Nat.or_lt_two_pow (Nat.or_lt_two_pow (Nat.or_lt_two_pow hb0 hb1) hb2) hb3
      refine ⟨?_, hlt⟩
      simp only [encodeU32LE, hbyte b0 _ h0, hbyte b1 _ h1, hbyte b2 _ h2, hbyte b3 _ h3]
  | [] | [_] | [_, _] | [_, _, _] | _ :: _ :: _ :: _ :: _ :: _ =>
      simp [decodeU32LE] at h

/-- Encode an 8-byte gzip trailer (`CRC32_LE ++ ISIZE_LE`). -/
def encodeTrailer (crc : BitVec 32) (sz : Nat) : List UInt8 :=
  encodeU32LE crc.toNat ++ encodeU32LE sz

/-- Parse an exact 8-byte gzip trailer (`CRC32_LE ++ ISIZE_LE`). -/
def parseTrailer (bs : List UInt8) : Option (BitVec 32 × Nat) :=
  if bs.length = 8 then
    match decodeU32LE (bs.take 4), decodeU32LE (bs.drop 4) with
    | some c, some s => some (BitVec.ofNat 32 c, s)
    | _, _ => none
  else
    none

/-- Exact round-trip for `parseTrailer ∘ encodeTrailer`. -/
theorem parseTrailer_encodeTrailer (crc : BitVec 32) (sz : Nat) (hsz : sz < isizeMod) :
    parseTrailer (encodeTrailer crc sz) = some (crc, sz) := by
  have hlen4 : (encodeU32LE crc.toNat).length = 4 := rfl
  unfold parseTrailer encodeTrailer
  rw [ite_eq_left (by simp [encodeU32LE] : (encodeU32LE crc.toNat ++ encodeU32LE sz).length = 8),
      List.take_left' hlen4, List.drop_left' hlen4,
      decodeU32LE_encodeU32LE crc.toNat crc.isLt, decodeU32LE_encodeU32LE sz hsz]
  simp [BitVec.ofNat_toNat]

/-- Converse round-trip: any 8-byte sequence accepted by `parseTrailer` re-encodes identically
    and yields a size strictly below `2^32`. -/
theorem encodeTrailer_parseTrailer (bs : List UInt8) (crc : BitVec 32) (sz : Nat)
    (h : parseTrailer bs = some (crc, sz)) :
    encodeTrailer crc sz = bs ∧ sz < isizeMod := by
  unfold parseTrailer at h
  split at h
  · match hc : decodeU32LE (bs.take 4), hs : decodeU32LE (bs.drop 4) with
    | some c, some s =>
        rw [hc, hs] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨hcrc, hsz⟩ := h
        obtain ⟨henc_c, hlt_c⟩ := encodeU32LE_decodeU32LE (bs.take 4) c hc
        obtain ⟨henc_s, hlt_s⟩ := encodeU32LE_decodeU32LE (bs.drop 4) s hs
        have hcrc_nat : crc.toNat = c := by
          rw [← hcrc, BitVec.toNat_ofNat, Nat.mod_eq_of_lt hlt_c]
        refine ⟨?_, hsz ▸ hlt_s⟩
        unfold encodeTrailer
        rw [hcrc_nat, ← hsz, henc_c, henc_s, List.take_append_drop]
    | some _, none => rw [hc, hs] at h; simp at h
    | none, _ => rw [hc] at h; simp at h
  · simp at h

/-- Any truncated trailer (`< 8` bytes) is rejected. -/
theorem parseTrailer_short_none (bs : List UInt8) (hshort : bs.length < 8) :
    parseTrailer bs = none := by
  unfold parseTrailer; simp [show bs.length ≠ 8 by omega]

/-- Verify a decoded member payload against its parsed trailer `(crc, sz)`. -/
def verifyTrailer (payload : List UInt8) (trailer : BitVec 32 × Nat) : Bool :=
  (trailer.1 == crc32 payload) && (trailer.2 == isize payload)

theorem verifyTrailer_eq_true_iff (payload : List UInt8) (crc : BitVec 32) (sz : Nat) :
    verifyTrailer payload (crc, sz) = true ↔ crc = crc32 payload ∧ sz = isize payload := by
  simp [verifyTrailer]

theorem verifyTrailer_rejects_bad_crc (payload : List UInt8) (crc : BitVec 32) (sz : Nat)
    (hbad : crc ≠ crc32 payload) :
    verifyTrailer payload (crc, sz) = false := by
  simp [verifyTrailer, hbad]

theorem verifyTrailer_rejects_bad_isize (payload : List UInt8) (crc : BitVec 32) (sz : Nat)
    (hbad : sz ≠ isize payload) :
    verifyTrailer payload (crc, sz) = false := by
  simp [verifyTrailer, hbad]

/-! ## 4. Multi-member concatenation & exact-EOF acceptance -/

/-- Abstract single-member decoder specification returning `(payload, remainingBytes)`. -/
structure MemberDecoder where
  decodeOne : List UInt8 → Option (List UInt8 × List UInt8)
  progress : ∀ bs payload rem, decodeOne bs = some (payload, rem) → rem.length < bs.length

/-- Decode a stream of concatenated gzip members requiring exact member boundaries and exact EOF. -/
def decodeAllMembers (md : MemberDecoder) (bs : List UInt8) : Option (List UInt8) :=
  match bs with
  | [] => some []
  | b :: rest =>
      match _h : md.decodeOne (b :: rest) with
      | none => none
      | some (payload, rem) => (decodeAllMembers md rem).map (payload ++ ·)
termination_by bs.length
decreasing_by exact md.progress (b :: rest) payload rem _h

theorem decodeAllMembers_nil (md : MemberDecoder) :
    decodeAllMembers md [] = some [] := by
  simp [decodeAllMembers]

theorem decodeAllMembers_cons (md : MemberDecoder) (m rest p : List UInt8)
    (h : md.decodeOne (m ++ rest) = some (p, rest)) :
    decodeAllMembers md (m ++ rest) = (decodeAllMembers md rest).map (p ++ ·) := by
  have hm_ne : m ++ rest ≠ [] := by
    intro he; have := md.progress (m ++ rest) p rest h; rw [he] at this; simp at this
  cases hm : m ++ rest with
  | nil => exact absurd hm hm_ne
  | cons b bs =>
      have h' : md.decodeOne (b :: bs) = some (p, rest) := hm ▸ h
      rw [decodeAllMembers]; split
      · simp_all
      · rename_i payload rem hdec
        rw [h'] at hdec; simp only [Option.some.injEq, Prod.mk.injEq] at hdec
        obtain ⟨rfl, rfl⟩ := hdec; rfl

theorem decodeAllMembers_append_exact (md : MemberDecoder)
    (m₁ m₂ p₁ p₂ : List UInt8)
    (h₁ : md.decodeOne (m₁ ++ m₂) = some (p₁, m₂))
    (h₂ : md.decodeOne m₂ = some (p₂, [])) :
    decodeAllMembers md (m₁ ++ m₂) = some (p₁ ++ p₂) ∧
    crcCombine (crc32 p₁) (crc32 p₂) p₂.length = crc32 (p₁ ++ p₂) ∧
    (isize p₁ + isize p₂) % isizeMod = isize (p₁ ++ p₂) := by
  have hd2 : decodeAllMembers md m₂ = some p₂ := by
    have := decodeAllMembers_cons md m₂ [] p₂ (by simpa using h₂)
    rw [decodeAllMembers_nil] at this; simpa using this
  have hd1 := decodeAllMembers_cons md m₁ m₂ p₁ h₁
  rw [hd2] at hd1
  exact ⟨by simpa using hd1, crc32_combine_eq_append p₁ p₂, (isize_append p₁ p₂).symm⟩

theorem decodeAllMembers_list_exact (md : MemberDecoder)
    (members : List (List UInt8 × List UInt8))
    (hstep : ∀ pre post m p,
      members = pre ++ (m, p) :: post →
      md.decodeOne (m ++ (post.map Prod.fst).flatten) = some (p, (post.map Prod.fst).flatten)) :
    decodeAllMembers md (members.map Prod.fst).flatten = some (members.map Prod.snd).flatten ∧
    (members.foldl (fun (acc : BitVec 32 × Nat) mp =>
        (crcCombine acc.1 (crc32 mp.2) mp.2.length, acc.2 + mp.2.length)) (0#32, 0)).1
      = crc32 (members.map Prod.snd).flatten ∧
    members.foldl (fun acc mp => (acc + isize mp.2) % isizeMod) 0
      = isize (members.map Prod.snd).flatten := by
  have hdec : ∀ (ms : List (List UInt8 × List UInt8)),
      (∀ pre' post' m p,
        ms = pre' ++ (m, p) :: post' →
        md.decodeOne (m ++ (post'.map Prod.fst).flatten) = some (p, (post'.map Prod.fst).flatten)) →
      decodeAllMembers md (ms.map Prod.fst).flatten = some (ms.map Prod.snd).flatten := by
    intro ms
    induction ms with
    | nil => intro _; exact decodeAllMembers_nil md
    | cons mp rest ih =>
        intro hs; obtain ⟨m, p⟩ := mp
        simp only [List.map_cons, List.flatten_cons]
        rw [decodeAllMembers_cons md m _ p (hs [] rest m p rfl),
            ih (fun pre' post' m' p' heq => hs ((m, p) :: pre') post' m' p' (by simp [heq]))]
        simp
  refine ⟨hdec members hstep, ?_, ?_⟩
  · have hcf := crc32_combine_fold (members.map Prod.snd)
    rw [List.foldl_map] at hcf; exact congrArg Prod.fst hcf
  · have hif := isize_fold (members.map Prod.snd)
    rw [List.foldl_map] at hif; exact hif

theorem decodeAllMembers_rejects_truncated (md : MemberDecoder) (bs : List UInt8)
    (hne : bs ≠ []) (hbad : md.decodeOne bs = none) :
    decodeAllMembers md bs = none := by
  cases bs with
  | nil => exact absurd rfl hne
  | cons _ _ => rw [decodeAllMembers]; split <;> simp_all

theorem decodeAllMembers_rejects_trailing_garbage (md : MemberDecoder)
    (members : List (List UInt8 × List UInt8)) (garbage : List UInt8)
    (hgarbage_ne : garbage ≠ [])
    (hgarbage_bad : md.decodeOne garbage = none)
    (hstep : ∀ pre post m p,
      members = pre ++ (m, p) :: post →
      md.decodeOne (m ++ (post.map Prod.fst).flatten ++ garbage)
        = some (p, (post.map Prod.fst).flatten ++ garbage)) :
    decodeAllMembers md ((members.map Prod.fst).flatten ++ garbage) = none := by
  induction members with
  | nil =>
      simpa using decodeAllMembers_rejects_truncated md garbage hgarbage_ne hgarbage_bad
  | cons mp rest ih =>
      obtain ⟨m, p⟩ := mp
      simp only [List.map_cons, List.flatten_cons, List.append_assoc]
      have h1 := hstep [] rest m p rfl
      simp only [List.append_assoc] at h1
      rw [decodeAllMembers_cons md m _ p h1,
          ih (fun pre' post' m' p' heq => hstep ((m, p) :: pre') post' m' p' (by simp [heq]))]
      simp

/-- A single-member decoder whose framing is self-delimiting: decoding a complete member `m`
    produces the same payload and leaves any appended bytes `rest` untouched. -/
structure SelfDelimitingMemberDecoder extends MemberDecoder where
  selfDelimiting : ∀ m p rest,
    decodeOne m = some (p, []) → decodeOne (m ++ rest) = some (p, rest)

/-- Multi-member exact decoding, CRC-32 combine, and `ISIZE` fold derived purely from
    per-member validity via `SelfDelimitingMemberDecoder.selfDelimiting`. -/
theorem decodeAllMembers_list_exact_sd (md : SelfDelimitingMemberDecoder)
    (members : List (List UInt8 × List UInt8))
    (hvalid : ∀ mp ∈ members, md.decodeOne mp.1 = some (mp.2, [])) :
    decodeAllMembers md.toMemberDecoder (members.map Prod.fst).flatten
        = some (members.map Prod.snd).flatten ∧
      (members.foldl (fun (acc : BitVec 32 × Nat) mp =>
          (crcCombine acc.1 (crc32 mp.2) mp.2.length, acc.2 + mp.2.length)) (0#32, 0)).1
        = crc32 (members.map Prod.snd).flatten ∧
      members.foldl (fun acc mp => (acc + isize mp.2) % isizeMod) 0
        = isize (members.map Prod.snd).flatten :=
  decodeAllMembers_list_exact md.toMemberDecoder members fun _ post m p heq =>
    md.selfDelimiting m p (post.map Prod.fst).flatten
      (hvalid (m, p) (by rw [heq]; simp))

/-- Any trailing non-empty garbage rejected by a self-delimiting member decoder causes
    `decodeAllMembers` to reject the entire stream. -/
theorem decodeAllMembers_rejects_trailing_garbage_sd (md : SelfDelimitingMemberDecoder)
    (members : List (List UInt8 × List UInt8)) (garbage : List UInt8)
    (hgarbage_ne : garbage ≠ [])
    (hgarbage_bad : md.decodeOne garbage = none)
    (hvalid : ∀ mp ∈ members, md.decodeOne mp.1 = some (mp.2, [])) :
    decodeAllMembers md.toMemberDecoder ((members.map Prod.fst).flatten ++ garbage) = none :=
  decodeAllMembers_rejects_trailing_garbage md.toMemberDecoder members garbage
    hgarbage_ne hgarbage_bad fun _ post m p heq => by
      rw [List.append_assoc]
      exact md.selfDelimiting m p ((post.map Prod.fst).flatten ++ garbage)
        (hvalid (m, p) (by rw [heq]; simp))

/-- A self-delimiting member decoder that additionally guarantees every accepted member ends
    with an 8-byte RFC 1952 trailer verified against the emitted payload. -/
structure VerifiedMemberDecoder extends SelfDelimitingMemberDecoder where
  trailerSound : ∀ bs payload rem,
    decodeOne bs = some (payload, rem) →
    ∃ raw trailer,
      bs = raw ++ rem ∧
      8 ≤ raw.length ∧
      parseTrailer (raw.drop (raw.length - 8)) = some trailer ∧
      verifyTrailer payload trailer = true

/-- Every member accepted by a `VerifiedMemberDecoder` carries a parsed 8-byte trailer whose
    `CRC32` and `ISIZE` fields exactly match the emitted payload. -/
theorem VerifiedMemberDecoder.trailer_matches (md : VerifiedMemberDecoder)
    (bs payload rem : List UInt8)
    (h : md.decodeOne bs = some (payload, rem)) :
    ∃ raw trailer,
      bs = raw ++ rem ∧
      8 ≤ raw.length ∧
      parseTrailer (raw.drop (raw.length - 8)) = some trailer ∧
      trailer.1 = crc32 payload ∧
      trailer.2 = isize payload := by
  obtain ⟨raw, ⟨crc, sz⟩, hsplit, hlen, hparse, hverify⟩ := md.trailerSound bs payload rem h
  exact ⟨raw, (crc, sz), hsplit, hlen, hparse,
    (verifyTrailer_eq_true_iff payload crc sz).mp hverify⟩

end Upigz.StreamIntegrity

/-!
# Multi-member concatenation, IEEE 802.3 CRC-32 combine, ISIZE, and trailer exactness

This file formalizes the end-to-end stream integrity guarantees for multi-member gzip
decoding:

* **IEEE 802.3 CRC-32 (`0xEDB88320`)**: modeled directly over `BitVec 32` without `native_decide`
  or `sorry`. We prove linearity of `crcBitStep` and `crcByteStep` over XOR (`^^^`), derive the
  exact `crcCombine` operator `crcZero lenB crcA ^^^ crcB`, and prove:
  * `crc32_combine_eq_append`: `crcCombine (crc32 A) (crc32 B) B.length = crc32 (A ++ B)`.
  * `crcCombine_assoc`: associativity of `crcCombine` (enabling parallel tree combine!).
  * `crc32_combine_fold`: folding `crcCombine` over any list of chunks equals `crc32 cs.flatten`.
* **`ISIZE` mod `2^32`**: proved additive and associative over concatenation, including
  wraparound past `2^32`.
* **Exact 8-byte trailer & multi-member concatenation**:
  * `decodeU32LE_encodeU32LE` and `parseTrailer_encodeTrailer`: exact byte-level round-trip.
  * `verifyTrailer_iff`: accepts iff CRC-32 and ISIZE both match; rejects bad CRC and bad ISIZE.
  * `decodeAllMembers_append_exact` & `decodeAllMembers_list_exact`: concatenating valid
    members accepts exact member boundaries + exact EOF and yields the exact concatenated
    payload with combined CRC-32 and ISIZE.
  * `decodeAllMembers_rejects_trailing_garbage` & `parseTrailer_short_none`: rejects trailing
    garbage and truncated trailers/streams.
-/

namespace Upigz.StreamIntegrity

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
  apply BitVec.eq_of_getLsbD_eq
  intro i hi
  cases ha : a.getLsbD 0 <;> cases hb : b.getLsbD 0 <;>
    simp only [Bool.false_xor, Bool.true_xor, Bool.not_false, Bool.not_true,
      ↓reduceIte, Bool.false_eq_true, BitVec.getLsbD_xor] <;>
    cases (a >>> 1).getLsbD i <;> cases (b >>> 1).getLsbD i <;> cases crcPoly.getLsbD i <;> rfl

theorem crcBitStep_zero : crcBitStep 0#32 = 0#32 := by
  simp [crcBitStep]

/-- Iterate `crcBitStep` `k` times. -/
def crcBitSteps : Nat → BitVec 32 → BitVec 32
  | 0, c => c
  | k + 1, c => crcBitSteps k (crcBitStep c)

theorem crcBitSteps_xor (k : Nat) (a b : BitVec 32) :
    crcBitSteps k (a ^^^ b) = crcBitSteps k a ^^^ crcBitSteps k b := by
  induction k generalizing a b with
  | zero => rfl
  | succ k ih =>
      simp only [crcBitSteps, crcBitStep_xor]
      exact ih (crcBitStep a) (crcBitStep b)

theorem crcBitSteps_zero (k : Nat) : crcBitSteps k 0#32 = 0#32 := by
  induction k with
  | zero => rfl
  | succ k ih => simp [crcBitSteps, crcBitStep_zero, ih]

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

/-- Advance a CRC state by `n` zero bytes (exact linear operator `M^n`). -/
def crcZero : Nat → BitVec 32 → BitVec 32
  | 0, c => c
  | n + 1, c => crcZero n (crcZeroByte c)

theorem crcZero_xor (n : Nat) (a b : BitVec 32) :
    crcZero n (a ^^^ b) = crcZero n a ^^^ crcZero n b := by
  induction n generalizing a b with
  | zero => rfl
  | succ n ih =>
      simp only [crcZero, crcZeroByte_xor]
      exact ih (crcZeroByte a) (crcZeroByte b)

theorem crcZero_zero (n : Nat) : crcZero n 0#32 = 0#32 := by
  induction n with
  | zero => rfl
  | succ n ih => simp [crcZero, crcZeroByte_zero, ih]

theorem crcZero_add (m n : Nat) (c : BitVec 32) :
    crcZero (m + n) c = crcZero n (crcZero m c) := by
  induction m generalizing c with
  | zero => simp [crcZero]
  | succ m ih =>
      rw [Nat.succ_add]
      simp only [crcZero]
      exact ih (crcZeroByte c)

/-- Unfinalized CRC-32 fold over a byte list. -/
def crcRaw (init : BitVec 32) (bs : List UInt8) : BitVec 32 :=
  bs.foldl crcByteStep init

theorem crcRaw_append (init : BitVec 32) (a b : List UInt8) :
    crcRaw init (a ++ b) = crcRaw (crcRaw init a) b := by
  simp [crcRaw, List.foldl_append]

/-- **Linear operator decomposition for `crcRaw`:**
    XORing the initial state with `a` shifts the final state by `crcZero bs.length a`. -/
theorem crcRaw_xor_decomp (a b : BitVec 32) (bs : List UInt8) :
    crcRaw (a ^^^ b) bs = crcZero bs.length a ^^^ crcRaw b bs := by
  induction bs generalizing a b with
  | nil => simp [crcRaw, crcZero]
  | cons x xs ih =>
      simp only [crcRaw, List.foldl_cons, List.length_cons, crcZero]
      rw [crcByteStep_xor_state]
      exact ih (crcZeroByte a) (crcByteStep b x)

/-- Finalized IEEE 802.3 CRC-32 (pre- and post-inversion by `0xFFFFFFFF`). -/
def crc32 (bs : List UInt8) : BitVec 32 :=
  ~~~ (crcRaw (~~~ 0#32) bs)

theorem crc32_nil : crc32 [] = 0#32 := by
  simp [crc32, crcRaw]

/-- Exact CRC-32 combine operator (`zlib::crc32_combine`, `crc32fast::Hasher::combine`). -/
def crcCombine (crcA crcB : BitVec 32) (lenB : Nat) : BitVec 32 :=
  crcZero lenB crcA ^^^ crcB

/-- **CRC-32 Homomorphism Theorem.**
    Combining `crc32 A` and `crc32 B` with `B.length` equals `crc32 (A ++ B)`. -/
theorem crc32_combine_eq_append (a b : List UInt8) :
    crcCombine (crc32 a) (crc32 b) b.length = crc32 (a ++ b) := by
  unfold crcCombine crc32
  have hinv : crcRaw (~~~ 0#32) a = ~~~ (crcRaw (~~~ 0#32) a) ^^^ (~~~ 0#32) := by
    apply BitVec.eq_of_getLsbD_eq
    intro i hi
    have h1 : (~~~ 0#32).getLsbD i = true := by
      rw [BitVec.getLsbD_not, BitVec.getLsbD_zero]
      simp [hi]
    rw [BitVec.getLsbD_xor, BitVec.getLsbD_not, h1]
    simp [hi]
  rw [crcRaw_append, show crcRaw (crcRaw (~~~ 0#32) a) b
        = crcRaw (~~~ (crcRaw (~~~ 0#32) a) ^^^ (~~~ 0#32)) b
        from congrArg (fun x => crcRaw x b) hinv, crcRaw_xor_decomp]
  apply BitVec.eq_of_getLsbD_eq
  intro i hi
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

/-- Folding `(crc, len)` pairs with `crcCombine` over any list of chunks equals `crc32` of
    their concatenation. -/
theorem crc32_combine_fold (chunks : List (List UInt8)) :
    (chunks.foldl (fun (acc : BitVec 32 × Nat) c =>
        (crcCombine acc.1 (crc32 c) c.length, acc.2 + c.length)) (0#32, 0))
      = (crc32 chunks.flatten, chunks.flatten.length) := by
  have hgen : ∀ (init : List UInt8) (cs : List (List UInt8)),
      cs.foldl (fun (acc : BitVec 32 × Nat) c =>
        (crcCombine acc.1 (crc32 c) c.length, acc.2 + c.length)) (crc32 init, init.length)
      = (crc32 (init ++ cs.flatten), (init ++ cs.flatten).length) := by
    intro init cs
    induction cs generalizing init with
    | nil => simp
    | cons c cs ih =>
        simp only [List.foldl_cons, List.flatten_cons]
        rw [crc32_combine_eq_append, ← List.length_append, ih (init ++ c)]
        simp [List.append_assoc]
  simpa [crc32_nil] using hgen [] chunks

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
        rw [← isize_append, ih (init ++ c)]
        simp [List.append_assoc]
  simpa [isize] using hgen [] chunks

/-- Explicit wraparound past `2^32`: `(2^32 - 5) + 12 ≡ 7 (mod 2^32)`. -/
theorem isize_wraparound_example :
    ((isizeMod - 5) + 12) % isizeMod = 7 := by
  decide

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

private theorem testBit_le_pack (v i : Nat) (hv : v < 2 ^ 32) :
    Nat.testBit ((v &&& 0xFF) ||| (((v >>> 8) &&& 0xFF) <<< 8) |||
      (((v >>> 16) &&& 0xFF) <<< 16) ||| (((v >>> 24) &&& 0xFF) <<< 24)) i = v.testBit i := by
  simp only [Nat.testBit_or, Nat.testBit_shiftLeft, Nat.testBit_and, Nat.testBit_shiftRight]
  by_cases h8 : i < 8
  · have hmask : Nat.testBit 0xFF i = true := by
      rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
      exact decide_eq_true h8
    simp [hmask, show ¬ (8 ≤ i) from by omega, show ¬ (16 ≤ i) from by omega,
      show ¬ (24 ≤ i) from by omega]
  · by_cases h16 : i < 16
    · have hmask1 : Nat.testBit 0xFF i = false := by
        rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_false h8
      have hmask2 : Nat.testBit 0xFF (i - 8) = true := by
        rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
        exact decide_eq_true (by omega)
      simp [hmask1, hmask2, show 8 ≤ i from by omega, show ¬ (16 ≤ i) from by omega,
        show ¬ (24 ≤ i) from by omega, show 8 + (i - 8) = i from by omega]
    · by_cases h24 : i < 24
      · have hmask1 : Nat.testBit 0xFF i = false := by
          rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_false h8
        have hmask2 : Nat.testBit 0xFF (i - 8) = false := by
          rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_false (by omega)
        have hmask3 : Nat.testBit 0xFF (i - 16) = true := by
          rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
          exact decide_eq_true (by omega)
        simp [hmask1, hmask2, hmask3, show 8 ≤ i from by omega, show 16 ≤ i from by omega,
          show ¬ (24 ≤ i) from by omega, show 16 + (i - 16) = i from by omega]
      · by_cases h32 : i < 32
        · have hmask1 : Nat.testBit 0xFF i = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false h8
          have hmask2 : Nat.testBit 0xFF (i - 8) = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false (by omega)
          have hmask3 : Nat.testBit 0xFF (i - 16) = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false (by omega)
          have hmask4 : Nat.testBit 0xFF (i - 24) = true := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_true (by omega)
          simp [hmask1, hmask2, hmask3, hmask4, show 8 ≤ i from by omega,
            show 16 ≤ i from by omega, show 24 ≤ i from by omega,
            show 24 + (i - 24) = i from by omega]
        · have hmask1 : Nat.testBit 0xFF i = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false h8
          have hmask2 : Nat.testBit 0xFF (i - 8) = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false (by omega)
          have hmask3 : Nat.testBit 0xFF (i - 16) = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false (by omega)
          have hmask4 : Nat.testBit 0xFF (i - 24) = false := by
            rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.testBit_two_pow_sub_one]
            exact decide_eq_false (by omega)
          have hv0 : v.testBit i = false := Nat.testBit_lt_two_pow (by
            have : 2 ^ 32 ≤ 2 ^ i := Nat.pow_le_pow_right (by decide) (by omega)
            omega)
          simp [hmask1, hmask2, hmask3, hmask4, hv0]

/-- Round-trip theorem for 32-bit little-endian encoding/decoding. -/
theorem decodeU32LE_encodeU32LE (v : Nat) (hv : v < 2 ^ 32) :
    decodeU32LE (encodeU32LE v) = some v := by
  simp only [encodeU32LE, decodeU32LE, Option.some.injEq]
  have hmod : ∀ x, (UInt8.ofNat (x &&& 0xFF)).toNat = x &&& 0xFF := by
    intro x
    rw [UInt8.toNat_ofNat', Nat.mod_eq_of_lt]
    rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
    exact Nat.mod_lt _ (by decide)
  rw [hmod, hmod, hmod, hmod]
  apply Nat.eq_of_testBit_eq
  intro i
  exact testBit_le_pack v i hv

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
  have hlen4s : (encodeU32LE sz).length = 4 := rfl
  have hlen8 : (encodeTrailer crc sz).length = 8 := by
    simp [encodeTrailer, hlen4, hlen4s]
  unfold parseTrailer
  rw [ite_eq_left hlen8]
  unfold encodeTrailer
  have ht : (encodeU32LE crc.toNat ++ encodeU32LE sz).take 4 = encodeU32LE crc.toNat := by
    rw [List.take_append_of_le_length (by omega), List.take_of_length_le (by omega)]
  have hd : (encodeU32LE crc.toNat ++ encodeU32LE sz).drop 4 = encodeU32LE sz := by
    rw [List.drop_append, hlen4, List.drop_eq_nil_iff.mpr (by omega),
      List.nil_append, Nat.sub_self, List.drop_zero]
  rw [ht, hd, decodeU32LE_encodeU32LE crc.toNat crc.isLt, decodeU32LE_encodeU32LE sz hsz]
  simp [BitVec.ofNat_toNat]

/-- Any truncated trailer (`< 8` bytes) is rejected. -/
theorem parseTrailer_short_none (bs : List UInt8) (hshort : bs.length < 8) :
    parseTrailer bs = none := by
  unfold parseTrailer
  have hne : bs.length ≠ 8 := by omega
  simp [hne]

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

/-- Abstract single-member decoder specification returning `(payload, remainingBytes)`
    on a valid member (including verified header, DEFLATE body, and exact 8-byte trailer),
    with strict consumption progress (`remaining.length < input.length`). -/
structure MemberDecoder where
  decodeOne : List UInt8 → Option (List UInt8 × List UInt8)
  progress : ∀ bs payload rem, decodeOne bs = some (payload, rem) → rem.length < bs.length

/-- Decode a stream of concatenated gzip members requiring exact member boundaries and exact
    EOF (`remaining = []`). Any trailing garbage or truncated member yields `none`. -/
def decodeAllMembers (md : MemberDecoder) (bs : List UInt8) : Option (List UInt8) :=
  match bs with
  | [] => some []
  | b :: rest =>
      match _h : md.decodeOne (b :: rest) with
      | none => none
      | some (payload, rem) =>
          (decodeAllMembers md rem).map (payload ++ ·)
termination_by bs.length
decreasing_by
  exact md.progress (b :: rest) payload rem _h

theorem decodeAllMembers_nil (md : MemberDecoder) :
    decodeAllMembers md [] = some [] := by
  simp [decodeAllMembers]

/-- **Single-member exactness with trailing stream.**
    If `md.decodeOne (m ++ rest) = some (p, rest)`, then `decodeAllMembers` decodes `m ++ rest`
    to `p` concatenated with `decodeAllMembers md rest`. -/
theorem decodeAllMembers_cons (md : MemberDecoder) (m rest p : List UInt8)
    (h : md.decodeOne (m ++ rest) = some (p, rest)) :
    decodeAllMembers md (m ++ rest) = (decodeAllMembers md rest).map (p ++ ·) := by
  have hm_ne : m ++ rest ≠ [] := by
    intro he
    have hprog := md.progress (m ++ rest) p rest h
    rw [he] at hprog
    simp at hprog
  cases hm : m ++ rest with
  | nil => exact absurd hm hm_ne
  | cons b bs =>
      have h' : md.decodeOne (b :: bs) = some (p, rest) := hm ▸ h
      rw [decodeAllMembers]
      split
      · simp_all
      · rename_i payload rem hdec
        rw [h'] at hdec
        simp only [Option.some.injEq, Prod.mk.injEq] at hdec
        obtain ⟨rfl, rfl⟩ := hdec
        rfl

/-- **Two-member concatenation exactness (with combined CRC-32 and ISIZE).** -/
theorem decodeAllMembers_append_exact (md : MemberDecoder)
    (m₁ m₂ p₁ p₂ : List UInt8)
    (h₁ : md.decodeOne (m₁ ++ m₂) = some (p₁, m₂))
    (h₂ : md.decodeOne m₂ = some (p₂, [])) :
    decodeAllMembers md (m₁ ++ m₂) = some (p₁ ++ p₂) ∧
    crcCombine (crc32 p₁) (crc32 p₂) p₂.length = crc32 (p₁ ++ p₂) ∧
    (isize p₁ + isize p₂) % isizeMod = isize (p₁ ++ p₂) := by
  have hd2 : decodeAllMembers md m₂ = some p₂ := by
    have := decodeAllMembers_cons md m₂ [] p₂ (by simpa using h₂)
    rw [decodeAllMembers_nil] at this
    simpa using this
  have hd1 := decodeAllMembers_cons md m₁ m₂ p₁ h₁
  rw [hd2] at hd1
  exact ⟨by simpa using hd1, crc32_combine_eq_append p₁ p₂, (isize_append p₁ p₂).symm⟩

/-- **Multi-member list exactness** (covers arbitrary chains including 2-byte members like `"[\n"`). -/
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
  have hdec : ∀ (pre ms : List (List UInt8 × List UInt8)),
      (∀ pre' post' m p,
        ms = pre' ++ (m, p) :: post' →
        md.decodeOne (m ++ (post'.map Prod.fst).flatten) = some (p, (post'.map Prod.fst).flatten)) →
      decodeAllMembers md (ms.map Prod.fst).flatten = some (ms.map Prod.snd).flatten := by
    intro _ ms
    induction ms with
    | nil =>
        intro _
        exact decodeAllMembers_nil md
    | cons mp rest ih =>
        intro hs
        obtain ⟨m, p⟩ := mp
        simp only [List.map_cons, List.flatten_cons]
        have h1 := hs [] rest m p rfl
        rw [decodeAllMembers_cons md m _ p h1]
        have hrest := ih (fun pre' post' m' p' heq => by
          have := hs ((m, p) :: pre') post' m' p' (by simp [heq])
          exact this)
        simp [hrest]
  refine ⟨hdec [] members hstep, ?_, ?_⟩
  · have hcf := crc32_combine_fold (members.map Prod.snd)
    rw [List.foldl_map] at hcf
    exact congrArg Prod.fst hcf
  · have hif := isize_fold (members.map Prod.snd)
    rw [List.foldl_map] at hif
    exact hif

/-- **Trailing garbage rejection.**
    If `validMembers` parses cleanly down to `garbage` (where `garbage ≠ []` and
    `md.decodeOne garbage = none`), then `decodeAllMembers` rejects the entire stream. -/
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
      simp only [List.map_nil, List.flatten_nil, List.nil_append]
      cases garbage with
      | nil => exact absurd rfl hgarbage_ne
      | cons b bs =>
          rw [decodeAllMembers]
          split
          · rfl
          · simp_all
  | cons mp rest ih =>
      obtain ⟨m, p⟩ := mp
      simp only [List.map_cons, List.flatten_cons, List.append_assoc]
      have h1 := hstep [] rest m p rfl
      simp only [List.append_assoc] at h1
      rw [decodeAllMembers_cons md m _ p h1]
      have hrest := ih (fun pre' post' m' p' heq => by
        exact hstep ((m, p) :: pre') post' m' p' (by simp [heq]))
      simp [hrest]

/-- **Truncated-stream rejection.**
    Any non-empty stream that fails `md.decodeOne` (e.g., truncated header, block, or trailer)
    is rejected cleanly with `none`. -/
theorem decodeAllMembers_rejects_truncated (md : MemberDecoder) (bs : List UInt8)
    (hne : bs ≠ []) (hbad : md.decodeOne bs = none) :
    decodeAllMembers md bs = none := by
  cases bs with
  | nil => exact absurd rfl hne
  | cons b rest =>
      rw [decodeAllMembers]
      split
      · rfl
      · simp_all

end Upigz.StreamIntegrity

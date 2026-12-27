import Upigz.Composition
import Upigz.StreamIntegrity
import Upigz.Huffman

/-!
# Concrete RFC 1951 (Stored + Fixed + Dynamic Huffman) and RFC 1952 Bit-Level Decoder

Instantiates the abstract interfaces from `Upigz.Composition` and `Upigz.StreamIntegrity`
with a pure, structurally terminating bit-level decoder:

* **Bit reader primitives** (`readBit`, `readBitsLSB`, `readBitsMSB`, `alignByte`, `readBytes`,
  `readU16LE`) with bounds, progress, prefix invariance, and truncation (`take`) invariance.
* **RFC 1951 §3.2.4 stored blocks (`BTYPE = 00`)** (`decodeStoredBlock`, `encodeStoredBlock`),
  including progress, prefix invariance, symbol well-formedness, and round-trip exactness.
* **RFC 1951 §3.2.5–3.2.6 fixed Huffman blocks (`BTYPE = 01`)** (`decodeFixedLitLen`,
  `lengthBaseExtra`, `distBaseExtra`, `decodeFixedDist`, `decodeFixedBody`), with exact
  7/8/9-bit MSB canonical code partitioning, rejection of reserved codes `286`/`287` and
  distance codes `30`/`31`, progress, prefix invariance, and symbol well-formedness.
* **RFC 1951 §3.2.7 dynamic Huffman blocks (`BTYPE = 10`)** (`clOrder`, `readPrecodeLens`,
  `decodeCodeLengths`, `decodeDynamicHeader`, `decodeDynamicBody`, `decodeDynamicBlock`),
  backed by `Upigz.Huffman`'s verified canonical table builder and MSB-first prefix decoder,
  handling cross-boundary `HLIT | HDIST` repeats and rejecting `HLIT > 286`, `HDIST > 30`,
  leading repeat-16, repeat overflow, oversubscribed trees, and incomplete trees.
* **`WellFormedBlockDecoder` instance** (`rfc1951BlockDecoder`) supporting all three valid
  RFC 1951 block types (`00`, `01`, `10`) and rejecting reserved `BTYPE = 11`.
* **RFC 1952 gzip header + stream + member decoder** (`verifyGzipFHCRC`, `parseGzipHeader`,
  `decodeDeflateStream`, `decodeGzipMemberOne`, `rfc1952MemberDecoder : VerifiedMemberDecoder`),
  with optional `FHCRC` CRC-16 validation, exact consumption, multi-member concatenation, and
  rejection corollaries for bad `FHCRC`, bad CRC-32, bad ISIZE, and truncated trailers.
* **Concrete kernel-checked vectors**: 3-member gzip decode (`three_member_gzip_vector`)
  combining stored (`00`), fixed Huffman (`01`), and dynamic Huffman + `FHCRC` (`10`) members,
  plus negative rejection vectors, all checked by pure kernel reduction (`decide +kernel`).

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.BitDecoder

open Deflate.Spec
open Upigz.BitPack
open Upigz.Speculative
open Upigz.Composition
open Upigz.StreamIntegrity
open Upigz.Huffman

/-! ## 1. Bit reader primitives -/

/-- Read a single bit LSB-first within its byte at bit offset `bitPos`. -/
def readBit (bs : List UInt8) (bitPos : Nat) : Option Bool :=
  match bs[bitPos / 8]? with
  | some byte => some (((byte.toNat >>> (bitPos % 8)) &&& 1) == 1)
  | none => none

theorem readBit_some_bound {bs : List UInt8} {bitPos : Nat} {b : Bool}
    (h : readBit bs bitPos = some b) :
    bitPos < bs.length * 8 := by
  unfold readBit at h
  cases hget : bs[bitPos / 8]? with
  | none => simp [hget] at h
  | some byte =>
      have hlt : bitPos / 8 < bs.length := (List.getElem?_eq_some_iff.mp hget).1
      omega

theorem readBit_prefix_invariant {bs rest : List UInt8} {bitPos : Nat} {b : Bool}
    (h : readBit bs bitPos = some b) :
    readBit (bs ++ rest) bitPos = some b := by
  unfold readBit at h ⊢
  cases hget : bs[bitPos / 8]? with
  | none => simp [hget] at h
  | some byte =>
      have hlt : bitPos / 8 < bs.length := (List.getElem?_eq_some_iff.mp hget).1
      simp only [hget] at h
      simp only [List.getElem?_append_left hlt, hget]
      exact h

/-- Read `k` bits LSB-first starting at `bitPos`, returning `(value, bitPos + k)`. -/
def readBitsLSB (bs : List UInt8) (bitPos : Nat) : Nat → Option (Nat × Nat)
  | 0 => if bitPos ≤ bs.length * 8 then some (0, bitPos) else none
  | k + 1 =>
      match readBit bs bitPos, readBitsLSB bs (bitPos + 1) k with
      | some b, some (hi, next) =>
          some ((hi <<< 1) ||| (if b then 1 else 0), next)
      | _, _ => none

theorem readBitsLSB_progress {bs : List UInt8} :
    ∀ {bitPos k v next : Nat},
      readBitsLSB bs bitPos k = some (v, next) →
      next = bitPos + k ∧ next ≤ bs.length * 8
  | bitPos, 0, _, next, h => by
      unfold readBitsLSB at h
      split at h
      · rename_i hle
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨_, rfl⟩ := h
        exact ⟨by omega, hle⟩
      · cases h
  | bitPos, k + 1, _, next, h => by
      unfold readBitsLSB at h
      cases hb : readBit bs bitPos with
      | none => simp [hb] at h
      | some b =>
          cases hr : readBitsLSB bs (bitPos + 1) k with
          | none => simp [hb, hr] at h
          | some p =>
              obtain ⟨hi, nx⟩ := p
              simp only [hb, hr, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, rfl⟩ := h
              have ⟨hnx, hle⟩ := readBitsLSB_progress hr
              exact ⟨by omega, hle⟩

theorem readBitsLSB_lt {bs : List UInt8} :
    ∀ {bitPos k v next : Nat},
      readBitsLSB bs bitPos k = some (v, next) →
      v < 2 ^ k
  | _, 0, _, _, h => by
      unfold readBitsLSB at h
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, _⟩ := h; decide
      · cases h
  | bitPos, k + 1, _, _, h => by
      unfold readBitsLSB at h
      cases hb : readBit bs bitPos with
      | none => simp [hb] at h
      | some b =>
          cases hr : readBitsLSB bs (bitPos + 1) k with
          | none => simp [hb, hr] at h
          | some p =>
              obtain ⟨hi, nx⟩ := p
              simp only [hb, hr, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, _⟩ := h
              have hhi : hi < 2 ^ k := readBitsLSB_lt hr
              have hlo : (if b then 1 else 0) < 2 ^ 1 := by cases b <;> decide
              exact pack2_lt hi (if b then 1 else 0) k 1 hhi hlo

theorem readBitsLSB_prefix_invariant {bs rest : List UInt8} :
    ∀ {bitPos k : Nat} {r : Nat × Nat},
      readBitsLSB bs bitPos k = some r →
      readBitsLSB (bs ++ rest) bitPos k = some r
  | bitPos, 0, r, h => by
      unfold readBitsLSB at h ⊢
      split at h
      · rename_i hle
        rw [ite_eq_left (by simp only [List.length_append]; omega)]
        exact h
      · cases h
  | bitPos, k + 1, r, h => by
      unfold readBitsLSB at h ⊢
      cases hb : readBit bs bitPos with
      | none => simp [hb] at h
      | some b =>
          cases hr : readBitsLSB bs (bitPos + 1) k with
          | none => simp [hb, hr] at h
          | some p =>
              simp only [hb, hr] at h
              simp only [readBit_prefix_invariant hb, readBitsLSB_prefix_invariant hr]
              exact h

/-- Read `k` bits MSB-first starting at `bitPos` (RFC 1951 Huffman code order),
    returning `(value, bitPos + k)`. -/
def readBitsMSB (bs : List UInt8) (bitPos : Nat) : Nat → Option (Nat × Nat)
  | 0 => if bitPos ≤ bs.length * 8 then some (0, bitPos) else none
  | k + 1 =>
      match readBitsMSB bs bitPos k with
      | some (hi, mid) =>
          match readBit bs mid with
          | some b => some ((hi <<< 1) ||| (if b then 1 else 0), mid + 1)
          | none => none
      | none => none

theorem readBitsMSB_progress {bs : List UInt8} :
    ∀ {bitPos k v next : Nat},
      readBitsMSB bs bitPos k = some (v, next) →
      next = bitPos + k ∧ next ≤ bs.length * 8
  | bitPos, 0, _, next, h => by
      unfold readBitsMSB at h
      split at h
      · rename_i hle
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨_, rfl⟩ := h
        exact ⟨by omega, hle⟩
      · cases h
  | bitPos, k + 1, _, next, h => by
      unfold readBitsMSB at h
      cases hr : readBitsMSB bs bitPos k with
      | none => simp [hr] at h
      | some p =>
          obtain ⟨hi, mid⟩ := p
          simp only [hr] at h
          cases hb : readBit bs mid with
          | none => simp [hb] at h
          | some b =>
              simp only [hb, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨_, rfl⟩ := h
              have ⟨hmid, _⟩ := readBitsMSB_progress hr
              have hlt := readBit_some_bound hb
              exact ⟨by omega, by omega⟩

theorem readBitsMSB_lt {bs : List UInt8} :
    ∀ {bitPos k v next : Nat},
      readBitsMSB bs bitPos k = some (v, next) →
      v < 2 ^ k
  | _, 0, _, _, h => by
      unfold readBitsMSB at h
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, _⟩ := h; decide
      · cases h
  | bitPos, k + 1, _, _, h => by
      unfold readBitsMSB at h
      cases hr : readBitsMSB bs bitPos k with
      | none => simp [hr] at h
      | some p =>
          obtain ⟨hi, mid⟩ := p
          simp only [hr] at h
          cases hb : readBit bs mid with
          | none => simp [hb] at h
          | some b =>
              simp only [hb, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, _⟩ := h
              have hhi : hi < 2 ^ k := readBitsMSB_lt hr
              have hlo : (if b then 1 else 0) < 2 ^ 1 := by cases b <;> decide
              exact pack2_lt hi (if b then 1 else 0) k 1 hhi hlo

theorem readBitsMSB_prefix_invariant {bs rest : List UInt8} :
    ∀ {bitPos k : Nat} {r : Nat × Nat},
      readBitsMSB bs bitPos k = some r →
      readBitsMSB (bs ++ rest) bitPos k = some r
  | bitPos, 0, r, h => by
      unfold readBitsMSB at h ⊢
      split at h
      · rename_i hle
        rw [ite_eq_left (by simp only [List.length_append]; omega)]
        exact h
      · cases h
  | bitPos, k + 1, r, h => by
      unfold readBitsMSB at h ⊢
      cases hr : readBitsMSB bs bitPos k with
      | none => simp [hr] at h
      | some p =>
          obtain ⟨hi, mid⟩ := p
          simp only [hr] at h
          simp only [readBitsMSB_prefix_invariant hr]
          cases hb : readBit bs mid with
          | none => simp [hb] at h
          | some b =>
              simp only [hb] at h
              simp only [readBit_prefix_invariant hb]
              exact h

/-- Round a bit offset up to the next byte boundary. -/
def alignByte (bitPos : Nat) : Nat :=
  ((bitPos + 7) / 8) * 8

theorem alignByte_ge (bitPos : Nat) : bitPos ≤ alignByte bitPos := by
  unfold alignByte; omega

/-- Read `len` consecutive bytes starting at byte index `pos`. -/
def readBytes (bs : List UInt8) (pos len : Nat) : Option (List UInt8) :=
  if pos + len ≤ bs.length then some ((bs.drop pos).take len) else none

theorem readBytes_length {bs : List UInt8} {pos len : Nat} {out : List UInt8}
    (h : readBytes bs pos len = some out) :
    out.length = len := by
  unfold readBytes at h
  split at h
  · rename_i hle
    simp only [Option.some.injEq] at h
    subst h
    simp only [List.length_take, List.length_drop]
    omega
  · cases h

private theorem drop_take_append_left {α : Type} (bs rest : List α) (pos len : Nat)
    (hle : pos + len ≤ bs.length) :
    ((bs ++ rest).drop pos).take len = (bs.drop pos).take len := by
  rw [List.drop_append_of_le_length (by omega : pos ≤ bs.length),
      List.take_append_of_le_length (by simp only [List.length_drop]; omega)]

theorem readBytes_prefix_invariant {bs rest : List UInt8} {pos len : Nat} {out : List UInt8}
    (h : readBytes bs pos len = some out) :
    readBytes (bs ++ rest) pos len = some out := by
  unfold readBytes at h ⊢
  split at h
  · rename_i hle
    rw [ite_eq_left (by simp only [List.length_append]; omega),
        drop_take_append_left bs rest pos len hle]
    exact h
  · cases h

/-- Read a 16-bit little-endian unsigned integer at byte index `pos`. -/
def readU16LE (bs : List UInt8) (pos : Nat) : Option Nat :=
  match bs[pos]?, bs[pos + 1]? with
  | some b0, some b1 => some (b0.toNat ||| (b1.toNat <<< 8))
  | _, _ => none

theorem readU16LE_bound {bs : List UInt8} {pos v : Nat}
    (h : readU16LE bs pos = some v) :
    pos + 2 ≤ bs.length := by
  unfold readU16LE at h
  cases h0 : bs[pos]? with
  | none => simp [h0] at h
  | some b0 =>
      cases h1 : bs[pos + 1]? with
      | none => simp [h0, h1] at h
      | some b1 =>
          have hlt := (List.getElem?_eq_some_iff.mp h1).1
          omega

theorem readU16LE_prefix_invariant {bs rest : List UInt8} {pos v : Nat}
    (h : readU16LE bs pos = some v) :
    readU16LE (bs ++ rest) pos = some v := by
  unfold readU16LE at h ⊢
  cases h0 : bs[pos]? with
  | none => simp [h0] at h
  | some b0 =>
      cases h1 : bs[pos + 1]? with
      | none => simp [h0, h1] at h
      | some b1 =>
          have hlt0 := (List.getElem?_eq_some_iff.mp h0).1
          have hlt1 := (List.getElem?_eq_some_iff.mp h1).1
          simp only [h0, h1] at h
          simp only [List.getElem?_append_left hlt0, List.getElem?_append_left hlt1, h0, h1]
          exact h

/-! ## 2. RFC 1951 §3.2.4 Stored Block (`BTYPE = 00`) -/

/-- Decode an RFC 1951 stored block body starting immediately after the 3-bit block header. -/
def decodeStoredBlock (bs : List UInt8) (bitPos : Nat) : Option (Nat × List LZ77Symbol) :=
  let bp := (bitPos + 7) / 8
  match readU16LE bs bp, readU16LE bs (bp + 2) with
  | some len, some nlen =>
      if len + nlen = 65535 then
        if bp + 4 + len ≤ bs.length then
          some ((bp + 4 + len) * 8, ((bs.drop (bp + 4)).take len).map LZ77Symbol.literal)
        else none
      else none
  | _, _ => none

private theorem decodeStoredBlock_spec {bs : List UInt8} {bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    let bp := (bitPos + 7) / 8
    ∃ len nlen,
      readU16LE bs bp = some len ∧
      readU16LE bs (bp + 2) = some nlen ∧
      len + nlen = 65535 ∧
      bp + 4 + len ≤ bs.length ∧
      next = (bp + 4 + len) * 8 ∧
      syms = ((bs.drop (bp + 4)).take len).map LZ77Symbol.literal := by
  unfold decodeStoredBlock at h
  dsimp only at h
  cases hlen : readU16LE bs ((bitPos + 7) / 8) with
  | none => simp [hlen] at h
  | some len =>
      cases hnlen : readU16LE bs ((bitPos + 7) / 8 + 2) with
      | none => simp [hlen, hnlen] at h
      | some nlen =>
          simp only [hlen, hnlen] at h
          by_cases hsum : len + nlen = 65535
          · rw [ite_eq_left hsum] at h
            by_cases hbound : (bitPos + 7) / 8 + 4 + len ≤ bs.length
            · rw [ite_eq_left hbound] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              exact ⟨len, nlen, hlen, hnlen, hsum, hbound, h.1.symm, h.2.symm⟩
            · rw [ite_eq_right hbound] at h; cases h
          · rw [ite_eq_right hsum] at h; cases h

theorem decodeStoredBlock_progress {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    bitPos < next ∧ next ≤ bs.length * 8 := by
  obtain ⟨len, _, _, _, _, hbound, rfl, _⟩ := decodeStoredBlock_spec h
  exact ⟨by omega, by omega⟩

theorem decodeStoredBlock_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some r) :
    decodeStoredBlock (bs ++ rest) bitPos = some r := by
  obtain ⟨next, syms⟩ := r
  obtain ⟨len, nlen, hlen, hnlen, hsum, hbound, rfl, rfl⟩ := decodeStoredBlock_spec h
  unfold decodeStoredBlock
  dsimp only
  simp only [readU16LE_prefix_invariant hlen, readU16LE_prefix_invariant hnlen]
  rw [ite_eq_left hsum, ite_eq_left (by simp only [List.length_append]; omega),
      drop_take_append_left bs rest ((bitPos + 7) / 8 + 4) len hbound]

theorem decodeStoredBlock_eobFree {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock := by
  obtain ⟨_, _, _, _, _, _, _, rfl⟩ := decodeStoredBlock_spec h
  intro x hx
  obtain ⟨_, _, rfl⟩ := List.mem_map.mp hx
  intro heq; cases heq

theorem decodeStoredBlock_nonEmpty {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    nonEmptyRefs syms := by
  obtain ⟨_, _, _, _, _, _, _, rfl⟩ := decodeStoredBlock_spec h
  intro _ _ hm
  obtain ⟨_, _, heq⟩ := List.mem_map.mp hm
  cases heq

theorem decodeStoredBlock_distsValid {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms)) :
    distsWithinLZ77 window syms := by
  obtain ⟨_, _, _, _, _, _, _, rfl⟩ := decodeStoredBlock_spec h
  intro _ _ hm
  obtain ⟨_, _, heq⟩ := List.mem_map.mp hm
  cases heq

/-- Encode a 16-bit unsigned integer as 2 little-endian bytes. -/
def encodeU16LE (v : Nat) : List UInt8 :=
  [UInt8.ofNat (v &&& 0xFF), UInt8.ofNat ((v >>> 8) &&& 0xFF)]

private theorem readU16LE_encodeU16LE_prefix (v : Nat) (hv : v ≤ 65535) (pre post : List UInt8) :
    readU16LE (pre ++ encodeU16LE v ++ post) pre.length = some v := by
  have h1 : (pre ++ encodeU16LE v ++ post)[pre.length]? = some (UInt8.ofNat (v &&& 0xFF)) := by
    rw [List.append_assoc, List.getElem?_append_right (Nat.le_refl _)]
    simp [encodeU16LE]
  have h2 : (pre ++ encodeU16LE v ++ post)[pre.length + 1]? = some (UInt8.ofNat ((v >>> 8) &&& 0xFF)) := by
    rw [List.append_assoc, List.getElem?_append_right (by omega : pre.length ≤ pre.length + 1)]
    simp [encodeU16LE]
  unfold readU16LE
  simp only [h1, h2, Option.some.injEq]
  have hlo : (UInt8.ofNat (v &&& 0xFF)).toNat = v &&& (2 ^ 8 - 1) := by
    rw [UInt8.toNat_ofNat', Nat.mod_eq_of_lt (and_mask_lt v 8)]
  have hhi : (UInt8.ofNat ((v >>> 8) &&& 0xFF)).toNat = v >>> 8 := by
    rw [UInt8.toNat_ofNat', Nat.mod_eq_of_lt (and_mask_lt (v >>> 8) 8)]
    apply Nat.eq_of_testBit_eq; intro i
    rw [Nat.testBit_and, testBit_mask]
    by_cases hi : i < 8
    · simp [hi]
    · simp [hi, testBit_lt_pow2 (v >>> 8) 8 i
        (by rw [Nat.shiftRight_eq_div_pow]; exact Nat.div_lt_of_lt_mul (by omega))
        (Nat.le_of_not_lt hi)]
  rw [hlo, hhi, Nat.or_comm]
  exact pack2_reconstruct v 8

/-- Encode an RFC 1951 stored block (`BTYPE = 00`) for `data` with `data.length ≤ 65535`. -/
def encodeStoredBlock (bfinal : Bool) (data : List UInt8) : List UInt8 :=
  let len := data.length
  let hdr : UInt8 := if bfinal then 1 else 0
  [hdr] ++ encodeU16LE len ++ encodeU16LE (65535 - len) ++ data

/-- Round-trip theorem for `decodeStoredBlock` on `encodeStoredBlock`. -/
theorem decodeStoredBlock_encodeStoredBlock (bfinal : Bool) (data : List UInt8)
    (hlen : data.length ≤ 65535) :
    decodeStoredBlock (encodeStoredBlock bfinal data) 3 =
      some ((5 + data.length) * 8, data.map LZ77Symbol.literal) := by
  let hdr : UInt8 := if bfinal then 1 else 0
  have hlen_read : readU16LE (encodeStoredBlock bfinal data) 1 = some data.length := by
    have heq : encodeStoredBlock bfinal data =
        [hdr] ++ encodeU16LE data.length ++ (encodeU16LE (65535 - data.length) ++ data) := by
      simp [encodeStoredBlock, hdr, List.append_assoc]
    rw [heq]
    exact readU16LE_encodeU16LE_prefix data.length hlen [hdr] _
  have hnlen_read : readU16LE (encodeStoredBlock bfinal data) 3 = some (65535 - data.length) := by
    have heq : encodeStoredBlock bfinal data =
        ([hdr] ++ encodeU16LE data.length) ++ encodeU16LE (65535 - data.length) ++ data := by
      simp [encodeStoredBlock, hdr, List.append_assoc]
    rw [heq]
    have hpre : ([hdr] ++ encodeU16LE data.length).length = 3 := rfl
    rw [← hpre]
    exact readU16LE_encodeU16LE_prefix (65535 - data.length) (by omega) _ data
  have hbs_len : (encodeStoredBlock bfinal data).length = 5 + data.length := by
    simp [encodeStoredBlock, encodeU16LE]; omega
  have hdrop : ((encodeStoredBlock bfinal data).drop 5).take data.length = data := by
    have heq : encodeStoredBlock bfinal data =
        ([hdr] ++ encodeU16LE data.length ++ encodeU16LE (65535 - data.length)) ++ data := rfl
    rw [heq, List.drop_left' (by simp [encodeU16LE]), List.take_of_length_le (Nat.le_refl _)]
  unfold decodeStoredBlock
  simp only [show (3 + 7) / 8 = 1 from rfl, hlen_read, hnlen_read]
  rw [ite_eq_left (by omega : data.length + (65535 - data.length) = 65535),
      ite_eq_left (by omega : 1 + 4 + data.length ≤ (encodeStoredBlock bfinal data).length),
      hdrop]

/-! ## 3. RFC 1951 §3.2.5–3.2.6 Fixed Huffman Block (`BTYPE = 01`) -/

/-- Decode a single literal/length symbol using RFC 1951 §3.2.6 fixed Huffman codes.
    * `0..=143`: 8-bit MSB codes `00110000..=10111111` (`48..=191`)
    * `144..=255`: 9-bit MSB codes `110010000..=111111111` (`400..=511`)
    * `256..=279`: 7-bit MSB codes `0000000..=0010111` (`0..=23`)
    * `280..=285`: 8-bit MSB codes `11000000..=11000101` (`192..=197`)
    * Reserved codes `286..=287` (`198..=199`) are rejected (`none`). -/
def decodeFixedLitLen (bs : List UInt8) (bitPos : Nat) : Option (Nat × Nat) :=
  match readBitsMSB bs bitPos 7 with
  | none => none
  | some (c7, p7) =>
      if c7 ≤ 23 then
        some (p7, 256 + c7)
      else
        match readBit bs p7 with
        | none => none
        | some b8 =>
            let c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
            if 48 ≤ c8 && c8 ≤ 191 then
              some (p7 + 1, c8 - 48)
            else if 192 ≤ c8 && c8 ≤ 197 then
              some (p7 + 1, 280 + (c8 - 192))
            else if 198 ≤ c8 && c8 ≤ 199 then
              none
            else
              match readBit bs (p7 + 1) with
              | none => none
              | some b9 =>
                  let c9 := (c8 <<< 1) ||| (if b9 then 1 else 0)
                  if 400 ≤ c9 && c9 ≤ 511 then
                    some (p7 + 2, 144 + (c9 - 400))
                  else
                    none

theorem decodeFixedLitLen_progress {bs : List UInt8} {bitPos next sym : Nat}
    (h : decodeFixedLitLen bs bitPos = some (next, sym)) :
    bitPos < next ∧ next ≤ bs.length * 8 ∧ sym ≤ 285 := by
  unfold decodeFixedLitLen at h
  cases h7 : readBitsMSB bs bitPos 7 with
  | none => simp [h7] at h
  | some p =>
      obtain ⟨c7, p7⟩ := p
      simp only [h7] at h
      have ⟨hp7, hp7le⟩ := readBitsMSB_progress h7
      by_cases hc7 : c7 ≤ 23
      · rw [ite_eq_left hc7] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        exact ⟨by omega, hp7le, by omega⟩
      · rw [ite_eq_right hc7] at h
        cases hb8 : readBit bs p7 with
        | none => simp [hb8] at h
        | some b8 =>
            simp only [hb8] at h
            have hp7lt := readBit_some_bound hb8
            set c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
            by_cases hc8a : (48 ≤ c8 && c8 ≤ 191) = true
            · rw [ite_eq_left hc8a] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              simp only [Bool.and_eq_true, decide_eq_true_eq] at hc8a
              exact ⟨by omega, by omega, by omega⟩
            · rw [ite_eq_right hc8a] at h
              by_cases hc8b : (192 ≤ c8 && c8 ≤ 197) = true
              · rw [ite_eq_left hc8b] at h
                simp only [Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                simp only [Bool.and_eq_true, decide_eq_true_eq] at hc8b
                exact ⟨by omega, by omega, by omega⟩
              · rw [ite_eq_right hc8b] at h
                by_cases hc8c : (198 ≤ c8 && c8 ≤ 199) = true
                · rw [ite_eq_left hc8c] at h; cases h
                · rw [ite_eq_right hc8c] at h
                  cases hb9 : readBit bs (p7 + 1) with
                  | none => simp [hb9] at h
                  | some b9 =>
                      simp only [hb9] at h
                      have hp8lt := readBit_some_bound hb9
                      set c9 := (c8 <<< 1) ||| (if b9 then 1 else 0)
                      by_cases hc9 : (400 ≤ c9 && c9 ≤ 511) = true
                      · rw [ite_eq_left hc9] at h
                        simp only [Option.some.injEq, Prod.mk.injEq] at h
                        obtain ⟨rfl, rfl⟩ := h
                        simp only [Bool.and_eq_true, decide_eq_true_eq] at hc9
                        exact ⟨by omega, by omega, by omega⟩
                      · rw [ite_eq_right hc9] at h; cases h

theorem decodeFixedLitLen_prefix_invariant {bs rest : List UInt8} {bitPos : Nat} {r : Nat × Nat}
    (h : decodeFixedLitLen bs bitPos = some r) :
    decodeFixedLitLen (bs ++ rest) bitPos = some r := by
  unfold decodeFixedLitLen at h ⊢
  cases h7 : readBitsMSB bs bitPos 7 with
  | none => simp [h7] at h
  | some p =>
      obtain ⟨c7, p7⟩ := p
      simp only [h7] at h
      simp only [readBitsMSB_prefix_invariant h7]
      by_cases hc7 : c7 ≤ 23
      · rw [ite_eq_left hc7] at h ⊢; exact h
      · rw [ite_eq_right hc7] at h ⊢
        cases hb8 : readBit bs p7 with
        | none => simp [hb8] at h
        | some b8 =>
            simp only [hb8] at h
            simp only [readBit_prefix_invariant hb8]
            set c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
            by_cases hc8a : (48 ≤ c8 && c8 ≤ 191) = true
            · rw [ite_eq_left hc8a] at h ⊢; exact h
            · rw [ite_eq_right hc8a] at h ⊢
              by_cases hc8b : (192 ≤ c8 && c8 ≤ 197) = true
              · rw [ite_eq_left hc8b] at h ⊢; exact h
              · rw [ite_eq_right hc8b] at h ⊢
                by_cases hc8c : (198 ≤ c8 && c8 ≤ 199) = true
                · rw [ite_eq_left hc8c] at h; cases h
                · rw [ite_eq_right hc8c] at h ⊢
                  cases hb9 : readBit bs (p7 + 1) with
                  | none => simp [hb9] at h
                  | some b9 =>
                      simp only [hb9] at h
                      simp only [readBit_prefix_invariant hb9]
                      exact h

/-- RFC 1951 §3.2.5 length base value and extra bit count for codes `257..=285`. -/
def lengthBaseExtra : Nat → Option (Nat × Nat)
  | 257 => some (3, 0)
  | 258 => some (4, 0)
  | 259 => some (5, 0)
  | 260 => some (6, 0)
  | 261 => some (7, 0)
  | 262 => some (8, 0)
  | 263 => some (9, 0)
  | 264 => some (10, 0)
  | 265 => some (11, 1)
  | 266 => some (13, 1)
  | 267 => some (15, 1)
  | 268 => some (17, 1)
  | 269 => some (19, 2)
  | 270 => some (23, 2)
  | 271 => some (27, 2)
  | 272 => some (31, 2)
  | 273 => some (35, 3)
  | 274 => some (43, 3)
  | 275 => some (51, 3)
  | 276 => some (59, 3)
  | 277 => some (67, 4)
  | 278 => some (83, 4)
  | 279 => some (99, 4)
  | 280 => some (115, 4)
  | 281 => some (131, 5)
  | 282 => some (163, 5)
  | 283 => some (195, 5)
  | 284 => some (227, 5)
  | 285 => some (258, 0)
  | _ => none

theorem lengthBaseExtra_bounds {sym base extraBits extraVal : Nat}
    (h : lengthBaseExtra sym = some (base, extraBits))
    (hex : extraVal < 2 ^ extraBits) :
    3 ≤ base + extraVal ∧ base + extraVal ≤ 258 := by
  have hcheck : 3 ≤ base ∧ base + (2 ^ extraBits - 1) ≤ 258 := by
    unfold lengthBaseExtra at h
    split at h <;> cases h <;> decide
  omega

/-- RFC 1951 §3.2.5 distance base value and extra bit count for codes `0..=29`. -/
def distBaseExtra : Nat → Option (Nat × Nat)
  | 0  => some (1, 0)
  | 1  => some (2, 0)
  | 2  => some (3, 0)
  | 3  => some (4, 0)
  | 4  => some (5, 1)
  | 5  => some (7, 1)
  | 6  => some (9, 2)
  | 7  => some (13, 2)
  | 8  => some (17, 3)
  | 9  => some (25, 3)
  | 10 => some (33, 4)
  | 11 => some (49, 4)
  | 12 => some (65, 5)
  | 13 => some (97, 5)
  | 14 => some (129, 6)
  | 15 => some (193, 6)
  | 16 => some (257, 7)
  | 17 => some (385, 7)
  | 18 => some (513, 8)
  | 19 => some (769, 8)
  | 20 => some (1025, 9)
  | 21 => some (1537, 9)
  | 22 => some (2049, 10)
  | 23 => some (3073, 10)
  | 24 => some (4097, 11)
  | 25 => some (6145, 11)
  | 26 => some (8193, 12)
  | 27 => some (12289, 12)
  | 28 => some (16385, 13)
  | 29 => some (24577, 13)
  | _  => none

theorem distBaseExtra_bounds {code base extraBits extraVal : Nat}
    (h : distBaseExtra code = some (base, extraBits))
    (hex : extraVal < 2 ^ extraBits) :
    1 ≤ base + extraVal ∧ base + extraVal ≤ window := by
  have hcheck : 1 ≤ base ∧ base + (2 ^ extraBits - 1) ≤ 32768 := by
    unfold distBaseExtra at h
    split at h <;> cases h <;> decide
  change 1 ≤ base + extraVal ∧ base + extraVal ≤ 32768
  omega

/-- Decode a 5-bit MSB fixed Huffman distance code (`0..=29`) and its LSB-first extra bits.
    Codes `30` and `31` are rejected (`none`). -/
def decodeFixedDist (bs : List UInt8) (bitPos : Nat) : Option (Nat × Nat) :=
  match readBitsMSB bs bitPos 5 with
  | none => none
  | some (code, p5) =>
      match distBaseExtra code with
      | none => none
      | some (base, extraBits) =>
          match readBitsLSB bs p5 extraBits with
          | none => none
          | some (extra, next) => some (next, base + extra)

theorem decodeFixedDist_bounds {bs : List UInt8} {bitPos next dist : Nat}
    (h : decodeFixedDist bs bitPos = some (next, dist)) :
    bitPos < next ∧ next ≤ bs.length * 8 ∧ 1 ≤ dist ∧ dist ≤ window := by
  unfold decodeFixedDist at h
  cases h5 : readBitsMSB bs bitPos 5 with
  | none => simp [h5] at h
  | some p =>
      obtain ⟨code, p5⟩ := p
      simp only [h5] at h
      cases hd : distBaseExtra code with
      | none => simp [hd] at h
      | some q =>
          obtain ⟨base, extraBits⟩ := q
          simp only [hd] at h
          cases hex : readBitsLSB bs p5 extraBits with
          | none => simp [hex] at h
          | some r =>
              obtain ⟨extra, nx⟩ := r
              simp only [hex, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hp5, _⟩ := readBitsMSB_progress h5
              have ⟨hnx, hle⟩ := readBitsLSB_progress hex
              have hdb := distBaseExtra_bounds hd (readBitsLSB_lt hex)
              exact ⟨by omega, hle, hdb.1, hdb.2⟩

theorem decodeFixedDist_progress {bs : List UInt8} {bitPos next dist : Nat}
    (h : decodeFixedDist bs bitPos = some (next, dist)) :
    bitPos < next ∧ next ≤ bs.length * 8 :=
  let hb := decodeFixedDist_bounds h
  ⟨hb.1, hb.2.1⟩

theorem decodeFixedDist_prefix_invariant {bs rest : List UInt8} {bitPos : Nat} {r : Nat × Nat}
    (h : decodeFixedDist bs bitPos = some r) :
    decodeFixedDist (bs ++ rest) bitPos = some r := by
  unfold decodeFixedDist at h ⊢
  cases h5 : readBitsMSB bs bitPos 5 with
  | none => simp [h5] at h
  | some p =>
      obtain ⟨code, p5⟩ := p
      simp only [h5] at h
      simp only [readBitsMSB_prefix_invariant h5]
      cases hd : distBaseExtra code with
      | none => simp [hd] at h
      | some q =>
          obtain ⟨base, extraBits⟩ := q
          simp only [hd] at h
          cases hex : readBitsLSB bs p5 extraBits with
          | none => simp [hex] at h
          | some s =>
              simp only [hex] at h
              simp only [readBitsLSB_prefix_invariant hex]
              exact h

/-- Fuel-bounded fixed Huffman block body decoder; stops at symbol `256` without emitting
    `LZ77Symbol.endOfBlock`. -/
def decodeFixedBodyLoop (bs : List UInt8) : Nat → Nat → Option (Nat × List LZ77Symbol)
  | 0, _ => none
  | fuel + 1, bitPos =>
      match decodeFixedLitLen bs bitPos with
      | none => none
      | some (p1, sym) =>
          if sym < 256 then
            match decodeFixedBodyLoop bs fuel p1 with
            | none => none
            | some (endPos, rest) => some (endPos, LZ77Symbol.literal (UInt8.ofNat sym) :: rest)
          else if sym == 256 then
            some (p1, [])
          else
            match lengthBaseExtra sym with
            | none => none
            | some (base, extraBits) =>
                match readBitsLSB bs p1 extraBits with
                | none => none
                | some (extra, p2) =>
                    match decodeFixedDist bs p2 with
                    | none => none
                    | some (p3, dist) =>
                        match decodeFixedBodyLoop bs fuel p3 with
                        | none => none
                        | some (endPos, rest) =>
                            some (endPos, LZ77Symbol.reference (base + extra) dist :: rest)

theorem decodeFixedBodyLoop_fuel_mono (bs : List UInt8) :
    ∀ {f1 f2 bitPos : Nat} {r : Nat × List LZ77Symbol},
      f1 ≤ f2 →
      decodeFixedBodyLoop bs f1 bitPos = some r →
      decodeFixedBodyLoop bs f2 bitPos = some r
  | 0, _, _, _, _, h => by cases h
  | f1 + 1, 0, _, _, hle, _ => by omega
  | f1 + 1, f2 + 1, bitPos, r, hle, h => by
      unfold decodeFixedBodyLoop at h ⊢
      cases hll : decodeFixedLitLen bs bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h ⊢
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h ⊢
            cases hrec : decodeFixedBodyLoop bs f1 p1 with
            | none => simp [hrec] at h
            | some s =>
                simp only [hrec] at h
                simp only [decodeFixedBodyLoop_fuel_mono bs (by omega : f1 ≤ f2) hrec]
                exact h
          · rw [ite_eq_right hlt] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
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
                          obtain ⟨p3, dist⟩ := u
                          simp only [hdist] at h ⊢
                          cases hrec : decodeFixedBodyLoop bs f1 p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              simp only [hrec] at h
                              simp only [decodeFixedBodyLoop_fuel_mono bs (by omega : f1 ≤ f2) hrec]
                              exact h

theorem decodeFixedBodyLoop_prefix_invariant {bs rest : List UInt8} :
    ∀ {fuel bitPos : Nat} {r : Nat × List LZ77Symbol},
      decodeFixedBodyLoop bs fuel bitPos = some r →
      decodeFixedBodyLoop (bs ++ rest) fuel bitPos = some r
  | 0, _, _, h => by cases h
  | fuel + 1, bitPos, r, h => by
      unfold decodeFixedBodyLoop at h ⊢
      cases hll : decodeFixedLitLen bs bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h
          simp only [decodeFixedLitLen_prefix_invariant hll]
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h ⊢
            cases hrec : decodeFixedBodyLoop bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                simp only [hrec] at h
                simp only [decodeFixedBodyLoop_prefix_invariant hrec]
                exact h
          · rw [ite_eq_right hlt] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h ⊢
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      simp only [readBitsLSB_prefix_invariant hex]
                      cases hdist : decodeFixedDist bs p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dist⟩ := u
                          simp only [hdist] at h
                          simp only [decodeFixedDist_prefix_invariant hdist]
                          cases hrec : decodeFixedBodyLoop bs fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              simp only [hrec] at h
                              simp only [decodeFixedBodyLoop_prefix_invariant hrec]
                              exact h

theorem decodeFixedBodyLoop_spec (bs : List UInt8) :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs fuel bitPos = some (next, syms) →
      bitPos < next ∧
      next ≤ bs.length * 8 ∧
      (∀ x ∈ syms, x ≠ .endOfBlock) ∧
      (∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      unfold decodeFixedBodyLoop at h
      cases hll : decodeFixedLitLen bs bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h
          have ⟨hbp1, hp1le, _⟩ := decodeFixedLitLen_progress hll
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h
            cases hrec : decodeFixedBodyLoop bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                obtain ⟨hp1e, hle, heob, hrefs⟩ := decodeFixedBodyLoop_spec bs hrec
                refine ⟨by omega, hle, ?_, ?_⟩
                · intro x hx
                  rcases List.mem_cons.mp hx with rfl | hx'
                  · intro hc; cases hc
                  · exact heob x hx'
                · intro len dist hm
                  rcases List.mem_cons.mp hm with hc | hm'
                  · cases hc
                  · exact hrefs len dist hm'
          · rw [ite_eq_right hlt] at h
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              exact ⟨hbp1, hp1le, (fun _ hx => nomatch hx), (fun _ _ hm => nomatch hm)⟩
            · rw [ite_eq_right heq] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeFixedDist bs p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dval⟩ := u
                          simp only [hdist] at h
                          cases hrec : decodeFixedBodyLoop bs fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              obtain ⟨endPos, tail⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hex
                              have ⟨hp3, _, hd1, hdw⟩ := decodeFixedDist_bounds hdist
                              have hlenb := lengthBaseExtra_bounds hlbe (readBitsLSB_lt hex)
                              obtain ⟨hp3e, hle, heob, hrefs⟩ := decodeFixedBodyLoop_spec bs hrec
                              refine ⟨by omega, hle, ?_, ?_⟩
                              · intro x hx
                                rcases List.mem_cons.mp hx with rfl | hx'
                                · intro hc; cases hc
                                · exact heob x hx'
                              · intro len dist hm
                                rcases List.mem_cons.mp hm with hc | hm'
                                · simp only [LZ77Symbol.reference.injEq] at hc
                                  obtain ⟨rfl, rfl⟩ := hc
                                  exact ⟨hlenb.1, hlenb.2, hd1, hdw⟩
                                · exact hrefs len dist hm'

/-- Decode an RFC 1951 fixed Huffman block body starting immediately after the 3-bit header. -/
def decodeFixedBody (bs : List UInt8) (bitPos : Nat) : Option (Nat × List LZ77Symbol) :=
  decodeFixedBodyLoop bs (bs.length * 8 - bitPos) bitPos

theorem decodeFixedBody_progress {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms)) :
    bitPos < next ∧ next ≤ bs.length * 8 :=
  let hs := decodeFixedBodyLoop_spec bs h
  ⟨hs.1, hs.2.1⟩

theorem decodeFixedBody_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some r) :
    decodeFixedBody (bs ++ rest) bitPos = some r := by
  unfold decodeFixedBody at h ⊢
  refine decodeFixedBodyLoop_fuel_mono (bs ++ rest) ?_ (decodeFixedBodyLoop_prefix_invariant h)
  rw [List.length_append, Nat.add_mul]
  omega

theorem decodeFixedBody_eobFree {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock :=
  (decodeFixedBodyLoop_spec bs h).2.2.1

theorem decodeFixedBody_refBounds {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window :=
  (decodeFixedBodyLoop_spec bs h).2.2.2

theorem decodeFixedBody_nonEmpty {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms)) :
    nonEmptyRefs syms :=
  fun len dist hm => by have := decodeFixedBody_refBounds h len dist hm; omega

theorem decodeFixedBody_distsValid {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms)) :
    distsWithinLZ77 window syms :=
  fun len dist hm => (decodeFixedBody_refBounds h len dist hm).2.2.2

/-! ## 3.5. RFC 1951 §3.2.7 Dynamic Huffman Block (`BTYPE = 10`) -/

private theorem decodeHuff_readBit_bound {tbl : HuffTable} {bs : List UInt8}
    {bitPos sym next : Nat}
    (h : decodeHuff tbl (readBit bs) bitPos = some (sym, next)) :
    bitPos < next ∧ next ≤ bs.length * 8 := by
  have hprog := decodeHuff_progress h
  have hlast := hprog.2.2 (next - 1) (by omega) (by omega)
  cases hb : readBit bs (next - 1) with
  | none => simp [hb] at hlast
  | some b =>
      have hlt := readBit_some_bound hb
      exact ⟨hprog.1, by omega⟩

private theorem decodeHuff_readBit_prefix_invariant {tbl : HuffTable} {bs rest : List UInt8}
    {bitPos sym next : Nat}
    (h : decodeHuff tbl (readBit bs) bitPos = some (sym, next)) :
    decodeHuff tbl (readBit (bs ++ rest)) bitPos = some (sym, next) := by
  have hprog := decodeHuff_progress h
  refine decodeHuff_prefix_invariant (fun q hlo hhi => ?_) h
  have hsome := hprog.2.2 q hlo hhi
  cases hb : readBit bs q with
  | none => simp [hb] at hsome
  | some b => exact (readBit_prefix_invariant hb).symm

/-- RFC 1951 §3.2.7 permutation order for code-length alphabet code lengths (`hclen`). -/
def clOrder : List Nat :=
  [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]

/-- Read `rem` 3-bit LSB precode code lengths starting at `clOrder` index `idx`,
    storing them into `acc`. -/
def readPrecodeLensLoop (bs : List UInt8) (bitPos idx rem : Nat) (acc : List Nat) :
    Option (Nat × List Nat) :=
  match rem with
  | 0 => if bitPos ≤ bs.length * 8 then some (bitPos, acc) else none
  | rem' + 1 =>
      match clOrder[idx]?, readBitsLSB bs bitPos 3 with
      | some sym, some (val, next) =>
          readPrecodeLensLoop bs next (idx + 1) rem' (acc.set sym val)
      | _, _ => none

/-- Read `hclen` 3-bit LSB precode code lengths in RFC 1951 §3.2.7 `clOrder` into a
    19-element list initialized to `0`. -/
def readPrecodeLens (bs : List UInt8) (bitPos hclen : Nat) : Option (Nat × List Nat) :=
  readPrecodeLensLoop bs bitPos 0 hclen (List.replicate 19 0)

private theorem readPrecodeLensLoop_length {bs : List UInt8} :
    ∀ {bitPos idx rem next : Nat} {acc lens : List Nat},
      readPrecodeLensLoop bs bitPos idx rem acc = some (next, lens) →
      lens.length = acc.length
  | bitPos, idx, 0, next, acc, lens, h => by
      unfold readPrecodeLensLoop at h
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨_, rfl⟩ := h; rfl
      · cases h
  | bitPos, idx, rem' + 1, next, acc, lens, h => by
      unfold readPrecodeLensLoop at h
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨val, p1⟩ := p
              simp only [hcl, hr] at h
              rw [readPrecodeLensLoop_length h, List.length_set]

theorem readPrecodeLens_length {bs : List UInt8} {bitPos hclen next : Nat} {lens : List Nat}
    (h : readPrecodeLens bs bitPos hclen = some (next, lens)) :
    lens.length = 19 := by
  rw [readPrecodeLensLoop_length h, List.length_replicate]

private theorem readPrecodeLensLoop_progress {bs : List UInt8} :
    ∀ {bitPos idx rem next : Nat} {acc lens : List Nat},
      readPrecodeLensLoop bs bitPos idx rem acc = some (next, lens) →
      next = bitPos + 3 * rem ∧ next ≤ bs.length * 8
  | bitPos, idx, 0, next, acc, lens, h => by
      unfold readPrecodeLensLoop at h
      split at h
      · rename_i hle
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, _⟩ := h
        exact ⟨by omega, hle⟩
      · cases h
  | bitPos, idx, rem' + 1, next, acc, lens, h => by
      unfold readPrecodeLensLoop at h
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨val, p1⟩ := p
              simp only [hcl, hr] at h
              have ⟨hp1, _⟩ := readBitsLSB_progress hr
              have ⟨hn, hle⟩ := readPrecodeLensLoop_progress h
              exact ⟨by omega, hle⟩

theorem readPrecodeLens_progress {bs : List UInt8} {bitPos hclen next : Nat} {lens : List Nat}
    (h : readPrecodeLens bs bitPos hclen = some (next, lens)) :
    next = bitPos + 3 * hclen ∧ next ≤ bs.length * 8 :=
  readPrecodeLensLoop_progress h

private theorem readPrecodeLensLoop_prefix_invariant {bs rest : List UInt8} :
    ∀ {bitPos idx rem : Nat} {acc : List Nat} {r : Nat × List Nat},
      readPrecodeLensLoop bs bitPos idx rem acc = some r →
      readPrecodeLensLoop (bs ++ rest) bitPos idx rem acc = some r
  | bitPos, idx, 0, acc, r, h => by
      unfold readPrecodeLensLoop at h ⊢
      split at h
      · rename_i hle
        rw [ite_eq_left (by simp only [List.length_append]; omega)]
        exact h
      · cases h
  | bitPos, idx, rem' + 1, acc, r, h => by
      unfold readPrecodeLensLoop at h ⊢
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨val, p1⟩ := p
              simp only [hcl, hr] at h
              simp only [readBitsLSB_prefix_invariant hr]
              exact readPrecodeLensLoop_prefix_invariant h

theorem readPrecodeLens_prefix_invariant {bs rest : List UInt8} {bitPos hclen : Nat}
    {r : Nat × List Nat}
    (h : readPrecodeLens bs bitPos hclen = some r) :
    readPrecodeLens (bs ++ rest) bitPos hclen = some r :=
  readPrecodeLensLoop_prefix_invariant h

/-- Fuel-bounded RFC 1951 §3.2.7 code-length decoder producing `total` combined
    literal/length and distance code lengths (handling cross-boundary `HLIT | HDIST` repeats). -/
def decodeCodeLengthsLoop (preTbl : HuffTable) (bs : List UInt8)
    (fuel bitPos total : Nat) (acc : List Nat) : Option (Nat × List Nat) :=
  if acc.length = total then
    if bitPos ≤ bs.length * 8 then some (bitPos, acc) else none
  else if acc.length > total then
    none
  else
    match fuel with
    | 0 => none
    | fuel' + 1 =>
        match decodeHuff preTbl (readBit bs) bitPos with
        | none => none
        | some (sym, p1) =>
            if sym < 16 then
              decodeCodeLengthsLoop preTbl bs fuel' p1 total (acc ++ [sym])
            else if sym = 16 then
              if acc = [] then none
              else
                match readBitsLSB bs p1 2 with
                | none => none
                | some (extra, p2) =>
                    let rep := 3 + extra
                    if acc.length + rep > total then none
                    else
                      decodeCodeLengthsLoop preTbl bs fuel' p2 total
                        (acc ++ List.replicate rep acc.getLast!)
            else if sym = 17 then
              match readBitsLSB bs p1 3 with
              | none => none
              | some (extra, p2) =>
                  let rep := 3 + extra
                  if acc.length + rep > total then none
                  else
                    decodeCodeLengthsLoop preTbl bs fuel' p2 total
                      (acc ++ List.replicate rep 0)
            else if sym = 18 then
              match readBitsLSB bs p1 7 with
              | none => none
              | some (extra, p2) =>
                  let rep := 11 + extra
                  if acc.length + rep > total then none
                  else
                    decodeCodeLengthsLoop preTbl bs fuel' p2 total
                      (acc ++ List.replicate rep 0)
            else
              none

/-- Decode `total` combined literal/length and distance code lengths using `preTbl`. -/
def decodeCodeLengths (preTbl : HuffTable) (bs : List UInt8) (bitPos total : Nat) :
    Option (Nat × List Nat) :=
  decodeCodeLengthsLoop preTbl bs total bitPos total []

private theorem decodeCodeLengthsLoop_spec {preTbl : HuffTable} {bs : List UInt8} :
    ∀ {fuel bitPos total next : Nat} {acc lens : List Nat},
      decodeCodeLengthsLoop preTbl bs fuel bitPos total acc = some (next, lens) →
      lens.length = total ∧ bitPos ≤ next ∧ next ≤ bs.length * 8
  | fuel, bitPos, total, next, acc, lens, h => by
      unfold decodeCodeLengthsLoop at h
      by_cases heq : acc.length = total
      · rw [ite_eq_left heq] at h
        split at h
        · rename_i hle
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          exact ⟨heq, Nat.le_refl _, hle⟩
        · cases h
      · rw [ite_eq_right heq] at h
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs) bitPos with
              | none => simp [hh] at h
              | some p =>
                  obtain ⟨sym, p1⟩ := p
                  simp only [hh] at h
                  have ⟨hbp1, _⟩ := decodeHuff_readBit_bound hh
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h
                    obtain ⟨hl, hp, hle⟩ := decodeCodeLengthsLoop_spec h
                    exact ⟨hl, by omega, hle⟩
                  · rw [ite_eq_right h16] at h
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h
                        cases hr : readBitsLSB bs p1 2 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨extra, p2⟩ := q
                            simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · obtain ⟨hl, hp, hle⟩ := decodeCodeLengthsLoop_spec h
                              exact ⟨hl, by omega, hle⟩
                    · rw [ite_eq_right hs16] at h
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h
                        cases hr : readBitsLSB bs p1 3 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨extra, p2⟩ := q
                            simp only [hr] at h
                            have ⟨hp2, _⟩ := readBitsLSB_progress hr
                            split at h
                            · cases h
                            · obtain ⟨hl, hp, hle⟩ := decodeCodeLengthsLoop_spec h
                              exact ⟨hl, by omega, hle⟩
                      · rw [ite_eq_right hs17] at h
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h
                          cases hr : readBitsLSB bs p1 7 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨extra, p2⟩ := q
                              simp only [hr] at h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              split at h
                              · cases h
                              · obtain ⟨hl, hp, hle⟩ := decodeCodeLengthsLoop_spec h
                                exact ⟨hl, by omega, hle⟩
                        · rw [ite_eq_right hs18] at h; cases h

theorem decodeCodeLengths_length {preTbl : HuffTable} {bs : List UInt8}
    {bitPos total next : Nat} {lens : List Nat}
    (h : decodeCodeLengths preTbl bs bitPos total = some (next, lens)) :
    lens.length = total :=
  (decodeCodeLengthsLoop_spec h).1

theorem decodeCodeLengths_progress {preTbl : HuffTable} {bs : List UInt8}
    {bitPos total next : Nat} {lens : List Nat}
    (h : decodeCodeLengths preTbl bs bitPos total = some (next, lens)) :
    bitPos ≤ next ∧ next ≤ bs.length * 8 :=
  (decodeCodeLengthsLoop_spec h).2

private theorem decodeCodeLengthsLoop_prefix_invariant {preTbl : HuffTable}
    {bs rest : List UInt8} :
    ∀ {fuel bitPos total : Nat} {acc : List Nat} {r : Nat × List Nat},
      decodeCodeLengthsLoop preTbl bs fuel bitPos total acc = some r →
      decodeCodeLengthsLoop preTbl (bs ++ rest) fuel bitPos total acc = some r
  | fuel, bitPos, total, acc, r, h => by
      unfold decodeCodeLengthsLoop at h ⊢
      by_cases heq : acc.length = total
      · rw [ite_eq_left heq] at h ⊢
        split at h
        · rename_i hle
          rw [ite_eq_left (by simp only [List.length_append]; omega)]
          exact h
        · cases h
      · rw [ite_eq_right heq] at h ⊢
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h ⊢
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs) bitPos with
              | none => simp [hh] at h
              | some p =>
                  obtain ⟨sym, p1⟩ := p
                  simp only [hh] at h
                  simp only [decodeHuff_readBit_prefix_invariant hh]
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h ⊢
                    exact decodeCodeLengthsLoop_prefix_invariant h
                  · rw [ite_eq_right h16] at h ⊢
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h ⊢
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h ⊢
                        cases hr : readBitsLSB bs p1 2 with
                        | none => simp [hr] at h
                        | some q =>
                            simp only [hr] at h
                            simp only [readBitsLSB_prefix_invariant hr]
                            split at h
                            · cases h
                            · rename_i hok
                              rw [ite_eq_right hok]
                              exact decodeCodeLengthsLoop_prefix_invariant h
                    · rw [ite_eq_right hs16] at h ⊢
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h ⊢
                        cases hr : readBitsLSB bs p1 3 with
                        | none => simp [hr] at h
                        | some q =>
                            simp only [hr] at h
                            simp only [readBitsLSB_prefix_invariant hr]
                            split at h
                            · cases h
                            · rename_i hok
                              rw [ite_eq_right hok]
                              exact decodeCodeLengthsLoop_prefix_invariant h
                      · rw [ite_eq_right hs17] at h ⊢
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h ⊢
                          cases hr : readBitsLSB bs p1 7 with
                          | none => simp [hr] at h
                          | some q =>
                              simp only [hr] at h
                              simp only [readBitsLSB_prefix_invariant hr]
                              split at h
                              · cases h
                              · rename_i hok
                                rw [ite_eq_right hok]
                                exact decodeCodeLengthsLoop_prefix_invariant h
                        · rw [ite_eq_right hs18] at h; cases h

theorem decodeCodeLengths_prefix_invariant {preTbl : HuffTable} {bs rest : List UInt8}
    {bitPos total : Nat} {r : Nat × List Nat}
    (h : decodeCodeLengths preTbl bs bitPos total = some r) :
    decodeCodeLengths preTbl (bs ++ rest) bitPos total = some r :=
  decodeCodeLengthsLoop_prefix_invariant h

/-- Repeat symbol `16` is rejected when no prior code length has been decoded (`acc = []`). -/
theorem decodeCodeLengths_rejects_rep16_at_start {preTbl : HuffTable} {bs : List UInt8}
    {fuel' bitPos total p1 : Nat}
    (htot : 0 < total)
    (hh : decodeHuff preTbl (readBit bs) bitPos = some (16, p1)) :
    decodeCodeLengthsLoop preTbl bs (fuel' + 1) bitPos total [] = none := by
  unfold decodeCodeLengthsLoop
  have hne : ([] : List Nat).length ≠ total := by simp; omega
  have hngt : ¬ ([] : List Nat).length > total := by simp
  rw [ite_eq_right hne, ite_eq_right hngt]
  simp [hh]

/-- Repeat symbols `16`, `17`, and `18` are rejected whenever the repeat count would exceed
    `total`. -/
theorem decodeCodeLengths_rejects_overflow {preTbl : HuffTable} {bs : List UInt8}
    {fuel' bitPos total sym p1 extra p2 : Nat} {acc : List Nat}
    (hlt : acc.length < total)
    (hh : decodeHuff preTbl (readBit bs) bitPos = some (sym, p1))
    (hcase :
      (sym = 16 ∧ acc ≠ [] ∧ readBitsLSB bs p1 2 = some (extra, p2) ∧
        acc.length + (3 + extra) > total) ∨
      (sym = 17 ∧ readBitsLSB bs p1 3 = some (extra, p2) ∧
        acc.length + (3 + extra) > total) ∨
      (sym = 18 ∧ readBitsLSB bs p1 7 = some (extra, p2) ∧
        acc.length + (11 + extra) > total)) :
    decodeCodeLengthsLoop preTbl bs (fuel' + 1) bitPos total acc = none := by
  unfold decodeCodeLengthsLoop
  rw [ite_eq_right (by omega : acc.length ≠ total),
      ite_eq_right (by omega : ¬ acc.length > total)]
  simp only [hh]
  rcases hcase with ⟨rfl, hne, hr, hov⟩ | ⟨rfl, hr, hov⟩ | ⟨rfl, hr, hov⟩
  · simp [hne, hr, hov]
  · simp [hr, hov]
  · simp [hr, hov]

/-- Decode an RFC 1951 §3.2.7 dynamic Huffman block header starting immediately after the
    3-bit block header (`BFINAL`, `BTYPE = 10`). -/
def decodeDynamicHeader (bs : List UInt8) (bitPos : Nat) :
    Option (Nat × HuffTable × HuffTable) :=
  match readBitsLSB bs bitPos 5 with
  | none => none
  | some (hlitRaw, p1) =>
      match readBitsLSB bs p1 5 with
      | none => none
      | some (hdistRaw, p2) =>
          match readBitsLSB bs p2 4 with
          | none => none
          | some (hclenRaw, p3) =>
              let hlit := hlitRaw + 257
              let hdist := hdistRaw + 1
              let hclen := hclenRaw + 4
              if hlit > 286 ∨ hdist > 30 then none
              else
                match readPrecodeLens bs p3 hclen with
                | none => none
                | some (pPre, preLens) =>
                    match buildHuffTable .precode preLens with
                    | none => none
                    | some preTbl =>
                        match decodeCodeLengths preTbl bs pPre (hlit + hdist) with
                        | none => none
                        | some (pLens, allLens) =>
                            let litLens := allLens.take hlit
                            let distLens := allLens.drop hlit
                            match buildHuffTable .litLen litLens,
                                  buildHuffTable .dist distLens with
                            | some litTbl, some distTbl => some (pLens, litTbl, distTbl)
                            | _, _ => none

private theorem decodeDynamicHeader_spec {bs : List UInt8} {bitPos next : Nat}
    {litTbl distTbl : HuffTable}
    (h : decodeDynamicHeader bs bitPos = some (next, litTbl, distTbl)) :
    ∃ hlitRaw p1 hdistRaw p2 hclenRaw p3 pPre preLens preTbl allLens,
      let hlit := hlitRaw + 257
      let hdist := hdistRaw + 1
      let hclen := hclenRaw + 4
      readBitsLSB bs bitPos 5 = some (hlitRaw, p1) ∧
      readBitsLSB bs p1 5 = some (hdistRaw, p2) ∧
      readBitsLSB bs p2 4 = some (hclenRaw, p3) ∧
      ¬(hlit > 286 ∨ hdist > 30) ∧
      readPrecodeLens bs p3 hclen = some (pPre, preLens) ∧
      buildHuffTable .precode preLens = some preTbl ∧
      decodeCodeLengths preTbl bs pPre (hlit + hdist) = some (next, allLens) ∧
      buildHuffTable .litLen (allLens.take hlit) = some litTbl ∧
      buildHuffTable .dist (allLens.drop hlit) = some distTbl := by
  unfold decodeDynamicHeader at h
  cases h1 : readBitsLSB bs bitPos 5 with
  | none => simp [h1] at h
  | some q1 =>
      obtain ⟨hlitRaw, p1⟩ := q1; simp only [h1] at h
      cases h2 : readBitsLSB bs p1 5 with
      | none => simp [h2] at h
      | some q2 =>
          obtain ⟨hdistRaw, p2⟩ := q2; simp only [h2] at h
          cases h3 : readBitsLSB bs p2 4 with
          | none => simp [h3] at h
          | some q3 =>
              obtain ⟨hclenRaw, p3⟩ := q3; simp only [h3] at h
              by_cases hbad : hlitRaw + 257 > 286 ∨ hdistRaw + 1 > 30
              · rw [ite_eq_left hbad] at h; cases h
              · rw [ite_eq_right hbad] at h
                cases hpre : readPrecodeLens bs p3 (hclenRaw + 4) with
                | none => simp [hpre] at h
                | some q4 =>
                    obtain ⟨pPre, preLens⟩ := q4; simp only [hpre] at h
                    cases hpt : buildHuffTable .precode preLens with
                    | none => simp [hpt] at h
                    | some preTbl =>
                        simp only [hpt] at h
                        cases hcl : decodeCodeLengths preTbl bs pPre
                            ((hlitRaw + 257) + (hdistRaw + 1)) with
                        | none => simp [hcl] at h
                        | some q5 =>
                            obtain ⟨pLens, allLens⟩ := q5; simp only [hcl] at h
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
                                    exact ⟨hlitRaw, p1, hdistRaw, p2, hclenRaw, p3,
                                      pPre, preLens, preTbl, allLens,
                                      rfl, h2, h3, hbad, hpre, hpt, hcl, hlt, hdt⟩

theorem decodeDynamicHeader_progress {bs : List UInt8} {bitPos next : Nat}
    {litTbl distTbl : HuffTable}
    (h : decodeDynamicHeader bs bitPos = some (next, litTbl, distTbl)) :
    bitPos < next ∧ next ≤ bs.length * 8 := by
  obtain ⟨_, p1, _, p2, _, p3, pPre, _, _, _, h1, h2, h3, _, hpre, _, hcl, _, _⟩ :=
    decodeDynamicHeader_spec h
  have ⟨hp1, _⟩ := readBitsLSB_progress h1
  have ⟨hp2, _⟩ := readBitsLSB_progress h2
  have ⟨hp3, _⟩ := readBitsLSB_progress h3
  have ⟨hpPre, _⟩ := readPrecodeLens_progress hpre
  have ⟨hnext, hle⟩ := decodeCodeLengths_progress hcl
  exact ⟨by omega, hle⟩

theorem decodeDynamicHeader_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × HuffTable × HuffTable}
    (h : decodeDynamicHeader bs bitPos = some r) :
    decodeDynamicHeader (bs ++ rest) bitPos = some r := by
  obtain ⟨next, litTbl, distTbl⟩ := r
  obtain ⟨hlitRaw, p1, hdistRaw, p2, hclenRaw, p3, pPre, preLens, preTbl, allLens,
    h1, h2, h3, hbad, hpre, hpt, hcl, hlt, hdt⟩ := decodeDynamicHeader_spec h
  unfold decodeDynamicHeader
  simp only [readBitsLSB_prefix_invariant h1, readBitsLSB_prefix_invariant h2,
    readBitsLSB_prefix_invariant h3]
  rw [ite_eq_right hbad]
  simp only [readPrecodeLens_prefix_invariant hpre, hpt,
    decodeCodeLengths_prefix_invariant hcl, hlt, hdt]

theorem decodeDynamicHeader_rejects_hlit_gt_286 {bs : List UInt8}
    {bitPos hlitRaw p1 hdistRaw p2 hclenRaw p3 : Nat}
    (h1 : readBitsLSB bs bitPos 5 = some (hlitRaw, p1))
    (h2 : readBitsLSB bs p1 5 = some (hdistRaw, p2))
    (h3 : readBitsLSB bs p2 4 = some (hclenRaw, p3))
    (hbad : 286 < hlitRaw + 257) :
    decodeDynamicHeader bs bitPos = none := by
  unfold decodeDynamicHeader
  simp only [h1, h2, h3]
  rw [ite_eq_left (Or.inl hbad)]

theorem decodeDynamicHeader_rejects_hdist_gt_30 {bs : List UInt8}
    {bitPos hlitRaw p1 hdistRaw p2 hclenRaw p3 : Nat}
    (h1 : readBitsLSB bs bitPos 5 = some (hlitRaw, p1))
    (h2 : readBitsLSB bs p1 5 = some (hdistRaw, p2))
    (h3 : readBitsLSB bs p2 4 = some (hclenRaw, p3))
    (hbad : 30 < hdistRaw + 1) :
    decodeDynamicHeader bs bitPos = none := by
  unfold decodeDynamicHeader
  simp only [h1, h2, h3]
  rw [ite_eq_left (Or.inr hbad)]

/-- Every symbol in a decoded dynamic literal/length table is `< 286`, and every symbol in a
    decoded dynamic distance table is `< 30`. -/
theorem decodeDynamicHeader_sym_bounds {bs : List UInt8} {bitPos next : Nat}
    {litTbl distTbl : HuffTable}
    (h : decodeDynamicHeader bs bitPos = some (next, litTbl, distTbl)) :
    (∀ e ∈ litTbl.entries, e.sym < 286) ∧ (∀ e ∈ distTbl.entries, e.sym < 30) := by
  obtain ⟨hlitRaw, _, hdistRaw, _, _, _, _, _, _, allLens,
    _, _, _, hok, _, _, hcl, hlt, hdt⟩ := decodeDynamicHeader_spec h
  have hlen : allLens.length = (hlitRaw + 257) + (hdistRaw + 1) :=
    decodeCodeLengths_length hcl
  constructor
  · intro e he
    have hsym := (buildHuffTable_entries_valid hlt e he).2.2.2.1
    rw [List.length_take] at hsym
    omega
  · intro e he
    have hsym := (buildHuffTable_entries_valid hdt e he).2.2.2.1
    rw [List.length_drop] at hsym
    omega

/-- Fuel-bounded RFC 1951 §3.2.7 dynamic Huffman block body decoder; stops at EOB (`256`)
    without emitting `LZ77Symbol.endOfBlock`. -/
def decodeDynamicBodyLoop (litTbl distTbl : HuffTable) (bs : List UInt8) :
    Nat → Nat → Option (Nat × List LZ77Symbol)
  | 0, _ => none
  | fuel + 1, bitPos =>
      match decodeHuff litTbl (readBit bs) bitPos with
      | none => none
      | some (sym, p1) =>
          if sym < 256 then
            match decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => none
            | some (endPos, rest) =>
                some (endPos, LZ77Symbol.literal (UInt8.ofNat sym) :: rest)
          else if sym == 256 then
            some (p1, [])
          else
            match lengthBaseExtra sym with
            | none => none
            | some (base, extraBits) =>
                match readBitsLSB bs p1 extraBits with
                | none => none
                | some (extra, p2) =>
                    match decodeHuff distTbl (readBit bs) p2 with
                    | none => none
                    | some (dcode, p3) =>
                        match distBaseExtra dcode with
                        | none => none
                        | some (dbase, dextraBits) =>
                            match readBitsLSB bs p3 dextraBits with
                            | none => none
                            | some (dextra, p4) =>
                                match decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                | none => none
                                | some (endPos, rest) =>
                                    some (endPos,
                                      LZ77Symbol.reference (base + extra) (dbase + dextra) :: rest)

theorem decodeDynamicBodyLoop_fuel_mono (litTbl distTbl : HuffTable) (bs : List UInt8) :
    ∀ {f1 f2 bitPos : Nat} {r : Nat × List LZ77Symbol},
      f1 ≤ f2 →
      decodeDynamicBodyLoop litTbl distTbl bs f1 bitPos = some r →
      decodeDynamicBodyLoop litTbl distTbl bs f2 bitPos = some r
  | 0, _, _, _, _, h => by cases h
  | f1 + 1, 0, _, _, hle, _ => by omega
  | f1 + 1, f2 + 1, bitPos, r, hle, h => by
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p
          simp only [hll] at h ⊢
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h ⊢
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs f1 p1 with
            | none => simp [hrec] at h
            | some s =>
                simp only [hrec] at h
                simp only [decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs (by omega : f1 ≤ f2) hrec]
                exact h
          · rw [ite_eq_right hlt] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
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
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u
                          simp only [hdist] at h ⊢
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v
                              simp only [hdbe] at h ⊢
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w
                                  simp only [hdex] at h ⊢
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs f1 p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      simp only [hrec] at h
                                      simp only [decodeDynamicBodyLoop_fuel_mono
                                        litTbl distTbl bs (by omega : f1 ≤ f2) hrec]
                                      exact h

theorem decodeDynamicBodyLoop_prefix_invariant {litTbl distTbl : HuffTable} {bs rest : List UInt8} :
    ∀ {fuel bitPos : Nat} {r : Nat × List LZ77Symbol},
      decodeDynamicBodyLoop litTbl distTbl bs fuel bitPos = some r →
      decodeDynamicBodyLoop litTbl distTbl (bs ++ rest) fuel bitPos = some r
  | 0, _, _, h => by cases h
  | fuel + 1, bitPos, r, h => by
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p
          simp only [hll] at h
          simp only [decodeHuff_readBit_prefix_invariant hll]
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h ⊢
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                simp only [hrec] at h
                simp only [decodeDynamicBodyLoop_prefix_invariant hrec]
                exact h
          · rw [ite_eq_right hlt] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h ⊢
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      simp only [readBitsLSB_prefix_invariant hex]
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u
                          simp only [hdist] at h
                          simp only [decodeHuff_readBit_prefix_invariant hdist]
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v
                              simp only [hdbe] at h ⊢
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w
                                  simp only [hdex] at h
                                  simp only [readBitsLSB_prefix_invariant hdex]
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      simp only [hrec] at h
                                      simp only [decodeDynamicBodyLoop_prefix_invariant hrec]
                                      exact h

theorem decodeDynamicBodyLoop_spec (litTbl distTbl : HuffTable) (bs : List UInt8) :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeDynamicBodyLoop litTbl distTbl bs fuel bitPos = some (next, syms) →
      bitPos < next ∧
      next ≤ bs.length * 8 ∧
      (∀ x ∈ syms, x ≠ .endOfBlock) ∧
      (∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      unfold decodeDynamicBodyLoop at h
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p
          simp only [hll] at h
          have ⟨hbp1, hp1le⟩ := decodeHuff_readBit_bound hll
          by_cases hlt : sym < 256
          · rw [ite_eq_left hlt] at h
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                obtain ⟨hp1e, hle, heob, hrefs⟩ :=
                  decodeDynamicBodyLoop_spec litTbl distTbl bs hrec
                refine ⟨by omega, hle, ?_, ?_⟩
                · intro x hx
                  rcases List.mem_cons.mp hx with rfl | hx'
                  · intro hc; cases hc
                  · exact heob x hx'
                · intro len dist hm
                  rcases List.mem_cons.mp hm with hc | hm'
                  · cases hc
                  · exact hrefs len dist hm'
          · rw [ite_eq_right hlt] at h
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              exact ⟨hbp1, hp1le, (fun _ hx => nomatch hx), (fun _ _ hm => nomatch hm)⟩
            · rw [ite_eq_right heq] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u
                          simp only [hdist] at h
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v
                              simp only [hdbe] at h
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w
                                  simp only [hdex] at h
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      obtain ⟨endPos, tail⟩ := s
                                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl⟩ := h
                                      have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                      have ⟨hp3, _⟩ := decodeHuff_readBit_bound hdist
                                      have ⟨hp4, _⟩ := readBitsLSB_progress hdex
                                      have hlenb := lengthBaseExtra_bounds hlbe (readBitsLSB_lt hex)
                                      have hdb := distBaseExtra_bounds hdbe (readBitsLSB_lt hdex)
                                      obtain ⟨hp4e, hle, heob, hrefs⟩ :=
                                        decodeDynamicBodyLoop_spec litTbl distTbl bs hrec
                                      refine ⟨by omega, hle, ?_, ?_⟩
                                      · intro x hx
                                        rcases List.mem_cons.mp hx with rfl | hx'
                                        · intro hc; cases hc
                                        · exact heob x hx'
                                      · intro len dist hm
                                        rcases List.mem_cons.mp hm with hc | hm'
                                        · simp only [LZ77Symbol.reference.injEq] at hc
                                          obtain ⟨rfl, rfl⟩ := hc
                                          exact ⟨hlenb.1, hlenb.2, hdb.1, hdb.2⟩
                                        · exact hrefs len dist hm'

/-- Decode an RFC 1951 dynamic Huffman block body using `litTbl` and `distTbl`. -/
def decodeDynamicBody (litTbl distTbl : HuffTable) (bs : List UInt8) (bitPos : Nat) :
    Option (Nat × List LZ77Symbol) :=
  decodeDynamicBodyLoop litTbl distTbl bs (bs.length * 8 - bitPos) bitPos

theorem decodeDynamicBody_progress {litTbl distTbl : HuffTable} {bs : List UInt8}
    {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some (next, syms)) :
    bitPos < next ∧ next ≤ bs.length * 8 :=
  let hs := decodeDynamicBodyLoop_spec litTbl distTbl bs h
  ⟨hs.1, hs.2.1⟩

theorem decodeDynamicBody_prefix_invariant {litTbl distTbl : HuffTable} {bs rest : List UInt8}
    {bitPos : Nat} {r : Nat × List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some r) :
    decodeDynamicBody litTbl distTbl (bs ++ rest) bitPos = some r := by
  unfold decodeDynamicBody at h ⊢
  refine decodeDynamicBodyLoop_fuel_mono litTbl distTbl (bs ++ rest) ?_
    (decodeDynamicBodyLoop_prefix_invariant h)
  rw [List.length_append, Nat.add_mul]
  omega

theorem decodeDynamicBody_eobFree {litTbl distTbl : HuffTable} {bs : List UInt8}
    {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some (next, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock :=
  (decodeDynamicBodyLoop_spec litTbl distTbl bs h).2.2.1

theorem decodeDynamicBody_refBounds {litTbl distTbl : HuffTable} {bs : List UInt8}
    {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some (next, syms)) :
    ∀ len dist, .reference len dist ∈ syms → 3 ≤ len ∧ len ≤ 258 ∧ 1 ≤ dist ∧ dist ≤ window :=
  (decodeDynamicBodyLoop_spec litTbl distTbl bs h).2.2.2

theorem decodeDynamicBody_nonEmpty {litTbl distTbl : HuffTable} {bs : List UInt8}
    {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some (next, syms)) :
    nonEmptyRefs syms :=
  fun len dist hm => by have := decodeDynamicBody_refBounds h len dist hm; omega

theorem decodeDynamicBody_distsValid {litTbl distTbl : HuffTable} {bs : List UInt8}
    {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBody litTbl distTbl bs bitPos = some (next, syms)) :
    distsWithinLZ77 window syms :=
  fun len dist hm => (decodeDynamicBody_refBounds h len dist hm).2.2.2

/-- Decode an RFC 1951 §3.2.7 dynamic Huffman block (`BTYPE = 10`) starting immediately after
    the 3-bit block header. -/
def decodeDynamicBlock (bs : List UInt8) (bitPos : Nat) : Option (Nat × List LZ77Symbol) :=
  match decodeDynamicHeader bs bitPos with
  | none => none
  | some (pBody, litTbl, distTbl) => decodeDynamicBody litTbl distTbl bs pBody

theorem decodeDynamicBlock_progress {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some (next, syms)) :
    bitPos < next ∧ next ≤ bs.length * 8 := by
  unfold decodeDynamicBlock at h
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      obtain ⟨pBody, litTbl, distTbl⟩ := p
      simp only [hh] at h
      have ⟨h1, _⟩ := decodeDynamicHeader_progress hh
      have ⟨h2, h3⟩ := decodeDynamicBody_progress h
      exact ⟨by omega, h3⟩

theorem decodeDynamicBlock_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some r) :
    decodeDynamicBlock (bs ++ rest) bitPos = some r := by
  unfold decodeDynamicBlock at h ⊢
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      obtain ⟨pBody, litTbl, distTbl⟩ := p
      simp only [hh] at h
      simp only [decodeDynamicHeader_prefix_invariant hh]
      exact decodeDynamicBody_prefix_invariant h

theorem decodeDynamicBlock_eobFree {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some (next, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock := by
  unfold decodeDynamicBlock at h
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      simp only [hh] at h
      exact decodeDynamicBody_eobFree h

theorem decodeDynamicBlock_nonEmpty {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some (next, syms)) :
    nonEmptyRefs syms := by
  unfold decodeDynamicBlock at h
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      simp only [hh] at h
      exact decodeDynamicBody_nonEmpty h

theorem decodeDynamicBlock_distsValid {bs : List UInt8} {bitPos next : Nat} {syms : List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some (next, syms)) :
    distsWithinLZ77 window syms := by
  unfold decodeDynamicBlock at h
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      simp only [hh] at h
      exact decodeDynamicBody_distsValid h

/-! ## 4. `WellFormedBlockDecoder` instance (RFC 1951 stored + fixed + dynamic Huffman) -/

/-- Decode a single DEFLATE block at `bitPos`.
    * `BTYPE = 00` (`0`): stored block (`decodeStoredBlock`)
    * `BTYPE = 01` (`1`): fixed Huffman block (`decodeFixedBody`)
    * `BTYPE = 10` (`2`): dynamic Huffman block (`decodeDynamicBlock`)
    * `BTYPE = 11` (`3`): reserved, returns `none`. -/
def decodeDeflateBlockStep (bs : List UInt8) (bitPos : Nat) :
    Option (Nat × Bool × BlockType × List LZ77Symbol) :=
  match readBit bs bitPos, readBitsLSB bs (bitPos + 1) 2 with
  | some bfinal, some (0, p3) =>
      (decodeStoredBlock bs p3).map fun (next, syms) => (next, bfinal, .stored, syms)
  | some bfinal, some (1, p3) =>
      (decodeFixedBody bs p3).map fun (next, syms) => (next, bfinal, .fixed, syms)
  | some bfinal, some (2, p3) =>
      (decodeDynamicBlock bs p3).map fun (next, syms) => (next, bfinal, .dynamic, syms)
  | _, _ => none

/-- `decodeDeflateBlockStep` rejects reserved `BTYPE = 11` (`3`). -/
theorem decodeDeflateBlockStep_rejects_btype3 {bs : List UInt8} {bitPos p3 : Nat}
    (ht : readBitsLSB bs (bitPos + 1) 2 = some (3, p3)) :
    decodeDeflateBlockStep bs bitPos = none := by
  unfold decodeDeflateBlockStep
  cases readBit bs bitPos <;> simp [ht]

private theorem decodeDeflateBlockStep_cases {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    ∃ p3,
      readBit bs bitPos = some bf ∧
      ((readBitsLSB bs (bitPos + 1) 2 = some (0, p3) ∧ bt = .stored ∧
          decodeStoredBlock bs p3 = some (next, syms)) ∨
       (readBitsLSB bs (bitPos + 1) 2 = some (1, p3) ∧ bt = .fixed ∧
          decodeFixedBody bs p3 = some (next, syms)) ∨
       (readBitsLSB bs (bitPos + 1) 2 = some (2, p3) ∧ bt = .dynamic ∧
          decodeDynamicBlock bs p3 = some (next, syms))) := by
  unfold decodeDeflateBlockStep at h
  cases hb : readBit bs bitPos with
  | none => simp [hb] at h
  | some bfinal =>
      cases ht : readBitsLSB bs (bitPos + 1) 2 with
      | none => simp [hb, ht] at h
      | some p =>
          obtain ⟨btype, p3⟩ := p
          match btype with
          | 0 =>
              simp only [hb, ht] at h
              cases hs : decodeStoredBlock bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact ⟨p3, rfl, Or.inl ⟨rfl, rfl, hs⟩⟩
          | 1 =>
              simp only [hb, ht] at h
              cases hs : decodeFixedBody bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact ⟨p3, rfl, Or.inr (Or.inl ⟨rfl, rfl, hs⟩)⟩
          | 2 =>
              simp only [hb, ht] at h
              cases hs : decodeDynamicBlock bs p3 with
              | none => simp [hs] at h
              | some r =>
                  simp only [hs, Option.map_some, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl, rfl, rfl⟩ := h
                  exact ⟨p3, rfl, Or.inr (Or.inr ⟨rfl, rfl, hs⟩)⟩
          | _ + 3 => simp [hb, ht] at h

theorem decodeDeflateBlockStep_progress {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    bitPos < next ∧ next ≤ bs.length * 8 := by
  obtain ⟨p3, _, hc⟩ := decodeDeflateBlockStep_cases h
  rcases hc with ⟨ht, _, hs⟩ | ⟨ht, _, hs⟩ | ⟨ht, _, hs⟩
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, h2⟩ := decodeStoredBlock_progress hs
    exact ⟨by omega, h2⟩
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, h2⟩ := decodeFixedBody_progress hs
    exact ⟨by omega, h2⟩
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, h2⟩ := decodeDynamicBlock_progress hs
    exact ⟨by omega, h2⟩

theorem decodeDeflateBlockStep_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × Bool × BlockType × List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some r) :
    decodeDeflateBlockStep (bs ++ rest) bitPos = some r := by
  obtain ⟨next, bf, bt, syms⟩ := r
  obtain ⟨p3, hb, hc⟩ := decodeDeflateBlockStep_cases h
  unfold decodeDeflateBlockStep
  rcases hc with ⟨ht, rfl, hs⟩ | ⟨ht, rfl, hs⟩ | ⟨ht, rfl, hs⟩
  · simp only [readBit_prefix_invariant hb, readBitsLSB_prefix_invariant ht,
      decodeStoredBlock_prefix_invariant hs, Option.map_some]
  · simp only [readBit_prefix_invariant hb, readBitsLSB_prefix_invariant ht,
      decodeFixedBody_prefix_invariant hs, Option.map_some]
  · simp only [readBit_prefix_invariant hb, readBitsLSB_prefix_invariant ht,
      decodeDynamicBlock_prefix_invariant hs, Option.map_some]

theorem decodeDeflateBlockStep_eobFree {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    ∀ x ∈ syms, x ≠ .endOfBlock := by
  obtain ⟨_, _, hc⟩ := decodeDeflateBlockStep_cases h
  rcases hc with ⟨_, _, hs⟩ | ⟨_, _, hs⟩ | ⟨_, _, hs⟩
  · exact decodeStoredBlock_eobFree hs
  · exact decodeFixedBody_eobFree hs
  · exact decodeDynamicBlock_eobFree hs

theorem decodeDeflateBlockStep_nonEmpty {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    nonEmptyRefs syms := by
  obtain ⟨_, _, hc⟩ := decodeDeflateBlockStep_cases h
  rcases hc with ⟨_, _, hs⟩ | ⟨_, _, hs⟩ | ⟨_, _, hs⟩
  · exact decodeStoredBlock_nonEmpty hs
  · exact decodeFixedBody_nonEmpty hs
  · exact decodeDynamicBlock_nonEmpty hs

theorem decodeDeflateBlockStep_distsValid {bs : List UInt8} {bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms)) :
    distsWithinLZ77 window syms := by
  obtain ⟨_, _, hc⟩ := decodeDeflateBlockStep_cases h
  rcases hc with ⟨_, _, hs⟩ | ⟨_, _, hs⟩ | ⟨_, _, hs⟩
  · exact decodeStoredBlock_distsValid hs
  · exact decodeFixedBody_distsValid hs
  · exact decodeDynamicBlock_distsValid hs

/-- Concrete `WellFormedBlockDecoder` for RFC 1951 stored (`00`), fixed Huffman (`01`), and
    dynamic Huffman (`10`) blocks. Reserved (`11`) block headers are rejected (`none`). -/
def rfc1951BlockDecoder (bs : List UInt8) : WellFormedBlockDecoder where
  step := decodeDeflateBlockStep bs
  progress _ _ _ _ _ h := (decodeDeflateBlockStep_progress h).1
  eobFree _ _ _ _ _ h := decodeDeflateBlockStep_eobFree h
  nonEmpty _ _ _ _ _ h := decodeDeflateBlockStep_nonEmpty h
  distsValid _ _ _ _ _ h := decodeDeflateBlockStep_distsValid h

theorem rfc1951BlockDecoder_prefix_invariant (bs rest : List UInt8) (p : Nat)
    (r : Nat × Bool × BlockType × List LZ77Symbol)
    (h : (rfc1951BlockDecoder bs).step p = some r) :
    (rfc1951BlockDecoder (bs ++ rest)).step p = some r :=
  decodeDeflateBlockStep_prefix_invariant h

/-! ## 5. RFC 1952 gzip header, stream, member decoder, and `VerifiedMemberDecoder` -/

/-- Fuel-bounded scan past a null-terminated byte string starting at `pos`. -/
def skipNullTerminatedLoop (bs : List UInt8) : Nat → Nat → Option Nat
  | 0, _ => none
  | fuel + 1, pos =>
      match bs[pos]? with
      | none => none
      | some b => if b == 0 then some (pos + 1) else skipNullTerminatedLoop bs fuel (pos + 1)

theorem skipNullTerminatedLoop_fuel_mono (bs : List UInt8) :
    ∀ {f1 f2 pos next : Nat},
      f1 ≤ f2 →
      skipNullTerminatedLoop bs f1 pos = some next →
      skipNullTerminatedLoop bs f2 pos = some next
  | 0, _, _, _, _, h => by cases h
  | f1 + 1, 0, _, _, hle, _ => by omega
  | f1 + 1, f2 + 1, pos, next, hle, h => by
      unfold skipNullTerminatedLoop at h ⊢
      cases hb : bs[pos]? with
      | none => simp [hb] at h
      | some b =>
          simp only [hb] at h ⊢
          by_cases hz : (b == 0) = true
          · rw [ite_eq_left hz] at h ⊢; exact h
          · rw [ite_eq_right hz] at h ⊢
            exact skipNullTerminatedLoop_fuel_mono bs (by omega : f1 ≤ f2) h

theorem skipNullTerminatedLoop_prefix_invariant {bs rest : List UInt8} :
    ∀ {fuel pos next : Nat},
      skipNullTerminatedLoop bs fuel pos = some next →
      skipNullTerminatedLoop (bs ++ rest) fuel pos = some next
  | 0, _, _, h => by cases h
  | fuel + 1, pos, next, h => by
      unfold skipNullTerminatedLoop at h ⊢
      cases hb : bs[pos]? with
      | none => simp [hb] at h
      | some b =>
          have hlt := (List.getElem?_eq_some_iff.mp hb).1
          simp only [hb] at h
          simp only [List.getElem?_append_left hlt, hb]
          by_cases hz : (b == 0) = true
          · rw [ite_eq_left hz] at h ⊢; exact h
          · rw [ite_eq_right hz] at h ⊢
            exact skipNullTerminatedLoop_prefix_invariant h

theorem skipNullTerminatedLoop_bounds (bs : List UInt8) :
    ∀ {fuel pos next : Nat},
      skipNullTerminatedLoop bs fuel pos = some next →
      pos < next ∧ next ≤ bs.length
  | 0, _, _, h => by cases h
  | fuel + 1, pos, next, h => by
      unfold skipNullTerminatedLoop at h
      cases hb : bs[pos]? with
      | none => simp [hb] at h
      | some b =>
          have hlt := (List.getElem?_eq_some_iff.mp hb).1
          simp only [hb] at h
          by_cases hz : (b == 0) = true
          · rw [ite_eq_left hz] at h
            simp only [Option.some.injEq] at h
            subst h
            exact ⟨by omega, by omega⟩
          · rw [ite_eq_right hz] at h
            have ⟨h1, h2⟩ := skipNullTerminatedLoop_bounds bs h
            exact ⟨by omega, h2⟩

/-- Scan past a null-terminated byte string (e.g. RFC 1952 `FNAME`/`FCOMMENT`). -/
def skipNullTerminated (bs : List UInt8) (pos : Nat) : Option Nat :=
  skipNullTerminatedLoop bs (bs.length - pos) pos

theorem skipNullTerminated_bounds {bs : List UInt8} {pos next : Nat}
    (h : skipNullTerminated bs pos = some next) :
    pos < next ∧ next ≤ bs.length :=
  skipNullTerminatedLoop_bounds bs h

theorem skipNullTerminated_prefix_invariant {bs rest : List UInt8} {pos next : Nat}
    (h : skipNullTerminated bs pos = some next) :
    skipNullTerminated (bs ++ rest) pos = some next := by
  unfold skipNullTerminated at h ⊢
  refine skipNullTerminatedLoop_fuel_mono (bs ++ rest) ?_ (skipNullTerminatedLoop_prefix_invariant h)
  rw [List.length_append]
  omega

/-- Helper: advance past optional RFC 1952 `FEXTRA` field. -/
private def skipGzipExtra (bs : List UInt8) (flg : UInt8) : Option Nat :=
  if (flg &&& 0x04) != 0 then
    match readU16LE bs 10 with
    | some xlen =>
        if 10 + 2 + xlen ≤ bs.length then some (10 + 2 + xlen) else none
    | none => none
  else some 10

/-- Helper: advance past an optional null-terminated RFC 1952 header field. -/
private def skipGzipCStr (bs : List UInt8) (flg mask : UInt8) (pos : Nat) : Option Nat :=
  if (flg &&& mask) != 0 then skipNullTerminated bs pos else some pos

/-- Validate optional 2-byte RFC 1952 `FHCRC` field (low 16 bits of `crc32` over preceding
    header bytes). -/
def verifyGzipFHCRC (bs : List UInt8) (flg pos : Nat) : Option Nat :=
  if flg &&& 2 != 0 then
    match readU16LE bs pos with
    | some want =>
        if want == ((crc32 (bs.take pos)).toNat &&& 0xFFFF) then
          some (pos + 2)
        else none
    | none => none
  else some pos

/-- Parse an RFC 1952 gzip header, returning the byte offset where the DEFLATE stream begins. -/
def parseGzipHeader (bs : List UInt8) : Option Nat :=
  if bs.length < 10 then none
  else
    match bs[0]?, bs[1]?, bs[2]?, bs[3]? with
    | some b0, some b1, some b2, some flg =>
        if b0 == 0x1F && b1 == 0x8B && b2 == 0x08 && (flg &&& 0xE0) == 0 then
          match skipGzipExtra bs flg with
          | none => none
          | some p0 =>
              match skipGzipCStr bs flg 0x08 p0 with
              | none => none
              | some p1 =>
                  match skipGzipCStr bs flg 0x10 p1 with
                  | none => none
                  | some p2 => verifyGzipFHCRC bs flg.toNat p2
        else none
    | _, _, _, _ => none

private theorem skipGzipExtra_bounds {bs : List UInt8} {flg : UInt8} {pos : Nat}
    (hlen : 10 ≤ bs.length) (h : skipGzipExtra bs flg = some pos) :
    10 ≤ pos ∧ pos ≤ bs.length := by
  unfold skipGzipExtra at h
  by_cases hf : ((flg &&& 0x04) != 0) = true
  · rw [ite_eq_left hf] at h
    cases hx : readU16LE bs 10 with
    | none => simp [hx] at h
    | some xlen =>
        simp only [hx] at h
        split at h
        · rename_i hle
          simp only [Option.some.injEq] at h
          subst h; exact ⟨by omega, hle⟩
        · cases h
  · rw [ite_eq_right hf] at h
    simp only [Option.some.injEq] at h
    subst h; exact ⟨Nat.le_refl _, hlen⟩

private theorem skipGzipExtra_prefix {bs rest : List UInt8} {flg : UInt8} {pos : Nat}
    (h : skipGzipExtra bs flg = some pos) :
    skipGzipExtra (bs ++ rest) flg = some pos := by
  unfold skipGzipExtra at h ⊢
  by_cases hf : ((flg &&& 0x04) != 0) = true
  · rw [ite_eq_left hf] at h ⊢
    cases hx : readU16LE bs 10 with
    | none => simp [hx] at h
    | some xlen =>
        simp only [hx] at h
        simp only [readU16LE_prefix_invariant hx]
        split at h
        · rename_i hle
          rw [ite_eq_left (by simp only [List.length_append]; omega)]
          exact h
        · cases h
  · rw [ite_eq_right hf] at h ⊢; exact h

private theorem skipGzipCStr_bounds {bs : List UInt8} {flg mask : UInt8} {pos next : Nat}
    (hpos : pos ≤ bs.length) (h : skipGzipCStr bs flg mask pos = some next) :
    pos ≤ next ∧ next ≤ bs.length := by
  unfold skipGzipCStr at h
  by_cases hf : ((flg &&& mask) != 0) = true
  · rw [ite_eq_left hf] at h
    have ⟨h1, h2⟩ := skipNullTerminated_bounds h
    exact ⟨by omega, h2⟩
  · rw [ite_eq_right hf] at h
    simp only [Option.some.injEq] at h
    subst h; exact ⟨Nat.le_refl _, hpos⟩

private theorem skipGzipCStr_prefix {bs rest : List UInt8} {flg mask : UInt8} {pos next : Nat}
    (h : skipGzipCStr bs flg mask pos = some next) :
    skipGzipCStr (bs ++ rest) flg mask pos = some next := by
  unfold skipGzipCStr at h ⊢
  by_cases hf : ((flg &&& mask) != 0) = true
  · rw [ite_eq_left hf] at h ⊢
    exact skipNullTerminated_prefix_invariant h
  · rw [ite_eq_right hf] at h ⊢; exact h

private theorem verifyGzipFHCRC_bounds {bs : List UInt8} {flg pos next : Nat}
    (hpos : pos ≤ bs.length) (h : verifyGzipFHCRC bs flg pos = some next) :
    pos ≤ next ∧ next ≤ bs.length := by
  unfold verifyGzipFHCRC at h
  by_cases hf : ((flg &&& 2) != 0) = true
  · rw [ite_eq_left hf] at h
    cases hr : readU16LE bs pos with
    | none => simp [hr] at h
    | some want =>
        simp only [hr] at h
        have hbd := readU16LE_bound hr
        split at h
        · simp only [Option.some.injEq] at h
          subst h; exact ⟨by omega, hbd⟩
        · cases h
  · rw [ite_eq_right hf] at h
    simp only [Option.some.injEq] at h
    subst h; exact ⟨Nat.le_refl _, hpos⟩

private theorem verifyGzipFHCRC_prefix {bs rest : List UInt8} {flg pos next : Nat}
    (hpos : pos ≤ bs.length) (h : verifyGzipFHCRC bs flg pos = some next) :
    verifyGzipFHCRC (bs ++ rest) flg pos = some next := by
  unfold verifyGzipFHCRC at h ⊢
  by_cases hf : ((flg &&& 2) != 0) = true
  · rw [ite_eq_left hf] at h ⊢
    cases hr : readU16LE bs pos with
    | none => simp [hr] at h
    | some want =>
        simp only [hr] at h
        simp only [readU16LE_prefix_invariant hr, List.take_append_of_le_length hpos]
        exact h
  · rw [ite_eq_right hf] at h ⊢; exact h

theorem parseGzipHeader_bounds {bs : List UInt8} {hdrEnd : Nat}
    (h : parseGzipHeader bs = some hdrEnd) :
    10 ≤ hdrEnd ∧ hdrEnd ≤ bs.length := by
  unfold parseGzipHeader at h
  by_cases hshort : bs.length < 10
  · rw [ite_eq_left hshort] at h; cases h
  · rw [ite_eq_right hshort] at h
    have hlen : 10 ≤ bs.length := by omega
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
                      cases hp0 : skipGzipExtra bs flg with
                      | none => simp [hp0] at h
                      | some p0 =>
                          simp only [hp0] at h
                          have ⟨a0, b0'⟩ := skipGzipExtra_bounds hlen hp0
                          cases hp1 : skipGzipCStr bs flg 0x08 p0 with
                          | none => simp [hp1] at h
                          | some p1 =>
                              simp only [hp1] at h
                              have ⟨a1, b1'⟩ := skipGzipCStr_bounds b0' hp1
                              cases hp2 : skipGzipCStr bs flg 0x10 p1 with
                              | none => simp [hp2] at h
                              | some p2 =>
                                  simp only [hp2] at h
                                  have ⟨a2, b2'⟩ := skipGzipCStr_bounds b1' hp2
                                  have ⟨a3, b3'⟩ := verifyGzipFHCRC_bounds b2' h
                                  exact ⟨by omega, b3'⟩
                    · rw [ite_eq_right hok] at h; cases h

theorem parseGzipHeader_prefix_invariant {bs rest : List UInt8} {hdrEnd : Nat}
    (h : parseGzipHeader bs = some hdrEnd) :
    parseGzipHeader (bs ++ rest) = some hdrEnd := by
  unfold parseGzipHeader at h ⊢
  by_cases hshort : bs.length < 10
  · rw [ite_eq_left hshort] at h; cases h
  · rw [ite_eq_right hshort] at h
    have hlen : 10 ≤ bs.length := by omega
    rw [ite_eq_right (by simp only [List.length_append]; omega)]
    rw [List.getElem?_append_left (by omega : 0 < bs.length),
        List.getElem?_append_left (by omega : 1 < bs.length),
        List.getElem?_append_left (by omega : 2 < bs.length),
        List.getElem?_append_left (by omega : 3 < bs.length)]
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
                    simp only [h0, h1, h2, h3] at h ⊢
                    by_cases hok : (b0 == 0x1F && b1 == 0x8B && b2 == 0x08 && (flg &&& 0xE0) == 0) = true
                    · rw [ite_eq_left hok] at h ⊢
                      cases hp0 : skipGzipExtra bs flg with
                      | none => simp [hp0] at h
                      | some p0 =>
                          simp only [hp0] at h
                          simp only [skipGzipExtra_prefix hp0]
                          have ⟨_, b0'⟩ := skipGzipExtra_bounds hlen hp0
                          cases hp1 : skipGzipCStr bs flg 0x08 p0 with
                          | none => simp [hp1] at h
                          | some p1 =>
                              simp only [hp1] at h
                              simp only [skipGzipCStr_prefix hp1]
                              have ⟨_, b1'⟩ := skipGzipCStr_bounds b0' hp1
                              cases hp2 : skipGzipCStr bs flg 0x10 p1 with
                              | none => simp [hp2] at h
                              | some p2 =>
                                  simp only [hp2] at h
                                  simp only [skipGzipCStr_prefix hp2]
                                  have ⟨_, b2'⟩ := skipGzipCStr_bounds b1' hp2
                                  exact verifyGzipFHCRC_prefix b2' h
                    · rw [ite_eq_right hok] at h; cases h

/-- Fuel-bounded multi-block DEFLATE stream decoder using `rfc1951BlockDecoder`. -/
def decodeDeflateStreamLoop (bs : List UInt8) : Nat → Nat → Option (Nat × List LZ77Symbol)
  | 0, _ => none
  | fuel + 1, bitPos =>
      match (rfc1951BlockDecoder bs).step bitPos with
      | none => none
      | some (next, true, _, syms) => some (next, syms)
      | some (next, false, _, syms) =>
          match decodeDeflateStreamLoop bs fuel next with
          | none => none
          | some (endPos, rest) => some (endPos, syms ++ rest)

theorem decodeDeflateStreamLoop_fuel_mono (bs : List UInt8) :
    ∀ {f1 f2 bitPos : Nat} {r : Nat × List LZ77Symbol},
      f1 ≤ f2 →
      decodeDeflateStreamLoop bs f1 bitPos = some r →
      decodeDeflateStreamLoop bs f2 bitPos = some r
  | 0, _, _, _, _, h => by cases h
  | f1 + 1, 0, _, _, hle, _ => by omega
  | f1 + 1, f2 + 1, bitPos, r, hle, h => by
      unfold decodeDeflateStreamLoop at h ⊢
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, syms⟩ := p
          simp only [hs] at h ⊢
          cases bf with
          | true => exact h
          | false =>
              cases hrec : decodeDeflateStreamLoop bs f1 next with
              | none => simp [hrec] at h
              | some q =>
                  simp only [hrec] at h
                  simp only [decodeDeflateStreamLoop_fuel_mono bs (by omega : f1 ≤ f2) hrec]
                  exact h

theorem decodeDeflateStreamLoop_prefix_invariant {bs rest : List UInt8} :
    ∀ {fuel bitPos : Nat} {r : Nat × List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some r →
      decodeDeflateStreamLoop (bs ++ rest) fuel bitPos = some r
  | 0, _, _, h => by cases h
  | fuel + 1, bitPos, r, h => by
      unfold decodeDeflateStreamLoop at h ⊢
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, syms⟩ := p
          simp only [hs] at h
          simp only [rfc1951BlockDecoder_prefix_invariant bs rest bitPos (next, bf, bt, syms) hs]
          cases bf with
          | true => exact h
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  simp only [hrec] at h
                  simp only [decodeDeflateStreamLoop_prefix_invariant hrec]
                  exact h

theorem decodeDeflateStreamLoop_progress (bs : List UInt8) :
    ∀ {fuel bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some (endPos, syms) →
      bitPos < endPos ∧ endPos ≤ bs.length * 8
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, endPos, syms, h => by
      unfold decodeDeflateStreamLoop at h
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, bsyms⟩ := p
          simp only [hs] at h
          have ⟨h1, h2⟩ := decodeDeflateBlockStep_progress hs
          cases bf with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, _⟩ := h
              exact ⟨h1, h2⟩
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, tail⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, _⟩ := h
                  have ⟨h3, h4⟩ := decodeDeflateStreamLoop_progress bs hrec
                  exact ⟨by omega, h4⟩

/-- Decode a complete DEFLATE stream starting at `bitPos` until a `bfinal = true` block ends. -/
def decodeDeflateStream (bs : List UInt8) (bitPos : Nat) : Option (Nat × List LZ77Symbol) :=
  decodeDeflateStreamLoop bs (bs.length * 8 - bitPos) bitPos

theorem decodeDeflateStream_progress {bs : List UInt8} {bitPos endPos : Nat} {syms : List LZ77Symbol}
    (h : decodeDeflateStream bs bitPos = some (endPos, syms)) :
    bitPos < endPos ∧ endPos ≤ bs.length * 8 :=
  decodeDeflateStreamLoop_progress bs h

theorem decodeDeflateStream_prefix_invariant {bs rest : List UInt8} {bitPos : Nat}
    {r : Nat × List LZ77Symbol}
    (h : decodeDeflateStream bs bitPos = some r) :
    decodeDeflateStream (bs ++ rest) bitPos = some r := by
  unfold decodeDeflateStream at h ⊢
  refine decodeDeflateStreamLoop_fuel_mono (bs ++ rest) ?_ (decodeDeflateStreamLoop_prefix_invariant h)
  rw [List.length_append, Nat.add_mul]
  omega

/-- Decode one RFC 1952 gzip member from the front of `bs`, verifying its 8-byte trailer
    (`CRC32` and `ISIZE`) and returning `(payload, remainingBytes)`. -/
def decodeGzipMemberOne (bs : List UInt8) : Option (List UInt8 × List UInt8) :=
  match parseGzipHeader bs with
  | none => none
  | some hdrEnd =>
      match decodeDeflateStream bs (hdrEnd * 8) with
      | none => none
      | some (endBit, syms) =>
          let trailerPos := (endBit + 7) / 8
          if trailerPos + 8 ≤ bs.length then
            match parseTrailer ((bs.drop trailerPos).take 8), resolveLZ77 syms [] with
            | some trailer, some payload =>
                if verifyTrailer payload trailer then
                  some (payload, bs.drop (trailerPos + 8))
                else none
            | _, _ => none
          else none

private theorem decodeGzipMemberOne_spec {bs payload rem : List UInt8}
    (h : decodeGzipMemberOne bs = some (payload, rem)) :
    ∃ hdrEnd endBit syms trailer,
      let trailerPos := (endBit + 7) / 8
      parseGzipHeader bs = some hdrEnd ∧
      10 ≤ hdrEnd ∧
      decodeDeflateStream bs (hdrEnd * 8) = some (endBit, syms) ∧
      hdrEnd * 8 < endBit ∧
      trailerPos + 8 ≤ bs.length ∧
      parseTrailer ((bs.drop trailerPos).take 8) = some trailer ∧
      resolveLZ77 syms [] = some payload ∧
      verifyTrailer payload trailer = true ∧
      rem = bs.drop (trailerPos + 8) := by
  unfold decodeGzipMemberOne at h
  cases hh : parseGzipHeader bs with
  | none => simp [hh] at h
  | some hdrEnd =>
      simp only [hh] at h
      have ⟨hh10, _⟩ := parseGzipHeader_bounds hh
      cases hd : decodeDeflateStream bs (hdrEnd * 8) with
      | none => simp [hd] at h
      | some p =>
          obtain ⟨endBit, syms⟩ := p
          simp only [hd] at h
          have ⟨hegt, _⟩ := decodeDeflateStream_progress hd
          by_cases hle : (endBit + 7) / 8 + 8 ≤ bs.length
          · rw [ite_eq_left hle] at h
            cases ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) with
            | none => simp [ht] at h
            | some trailer =>
                cases hr : resolveLZ77 syms [] with
                | none => simp [ht, hr] at h
                | some pay =>
                    simp only [ht, hr] at h
                    by_cases hver : verifyTrailer pay trailer = true
                    · rw [ite_eq_left hver] at h
                      simp only [Option.some.injEq, Prod.mk.injEq] at h
                      obtain ⟨rfl, rfl⟩ := h
                      exact ⟨hdrEnd, endBit, syms, trailer,
                        rfl, hh10, hd, hegt, hle, ht, hr, hver, rfl⟩
                    · rw [ite_eq_right hver] at h; cases h
          · rw [ite_eq_right hle] at h; cases h

/-- Concrete `VerifiedMemberDecoder` for RFC 1952 gzip streams over RFC 1951 stored (`00`),
    fixed Huffman (`01`), and dynamic Huffman (`10`) blocks, with optional `FHCRC` validation. -/
def rfc1952MemberDecoder : VerifiedMemberDecoder where
  decodeOne := decodeGzipMemberOne
  progress bs payload rem h := by
    obtain ⟨hdrEnd, endBit, _, _, _, hh10, _, hegt, hle, _, _, _, rfl⟩ :=
      decodeGzipMemberOne_spec h
    simp only [List.length_drop]
    omega
  selfDelimiting m p rest h := by
    obtain ⟨hdrEnd, endBit, syms, trailer, hh, _, hd, _, hle, ht, hr, hver, hrem⟩ :=
      decodeGzipMemberOne_spec h
    have hlen_eq : (endBit + 7) / 8 + 8 = m.length := by
      have hdrop0 : (m.drop ((endBit + 7) / 8 + 8)).length = 0 := by rw [← hrem]; rfl
      simp only [List.length_drop] at hdrop0
      omega
    unfold decodeGzipMemberOne
    simp only [parseGzipHeader_prefix_invariant hh, decodeDeflateStream_prefix_invariant hd]
    rw [ite_eq_left (by simp only [List.length_append]; omega),
        drop_take_append_left m rest ((endBit + 7) / 8) 8 hle,
        ht, hr]
    simp only [hver, ↓reduceIte, hlen_eq, List.drop_left]
  trailerSound bs payload rem h := by
    obtain ⟨_, endBit, _, trailer, _, _, _, _, hle, ht, _, hver, rfl⟩ :=
      decodeGzipMemberOne_spec h
    let tp := (endBit + 7) / 8
    refine ⟨bs.take (tp + 8), trailer, (List.take_append_drop (tp + 8) bs).symm, ?_, ?_, hver⟩
    · simp only [List.length_take]; omega
    · have hlen_take : (bs.take (tp + 8)).length = tp + 8 := by
        simp only [List.length_take]; omega
      rw [hlen_take, show tp + 8 - 8 = tp by omega, List.drop_take,
          show tp + 8 - tp = 8 by omega]
      exact ht

/-- `decodeGzipMemberOne` rejects any member with `FHCRC` enabled whose stored 16-bit LE header
    CRC disagrees with the low 16 bits of `crc32` over the preceding header bytes. -/
theorem rfc1952MemberDecoder_rejects_bad_fhcrc (bs : List UInt8)
    (b0 b1 b2 flg : UInt8) (p0 p1 crcPos want : Nat)
    (hlen : 10 ≤ bs.length)
    (hb0 : bs[0]? = some b0) (hb1 : bs[1]? = some b1)
    (hb2 : bs[2]? = some b2) (hb3 : bs[3]? = some flg)
    (hhdr : (b0 == 0x1F && b1 == 0x8B && b2 == 0x08 && (flg &&& 0xE0) == 0) = true)
    (hp0 : skipGzipExtra bs flg = some p0)
    (hp1 : skipGzipCStr bs flg 0x08 p0 = some p1)
    (hp2 : skipGzipCStr bs flg 0x10 p1 = some crcPos)
    (hfhcrc : flg.toNat &&& 2 ≠ 0)
    (hread : readU16LE bs crcPos = some want)
    (hbad : want ≠ (crc32 (bs.take crcPos)).toNat &&& 0xFFFF) :
    rfc1952MemberDecoder.decodeOne bs = none := by
  have hh : parseGzipHeader bs = none := by
    unfold parseGzipHeader
    rw [ite_eq_right (by omega : ¬ bs.length < 10)]
    simp only [hb0, hb1, hb2, hb3, hhdr, ↓reduceIte, hp0, hp1, hp2]
    unfold verifyGzipFHCRC
    have hf : ((flg.toNat &&& 2) != 0) = true := by
      simp [hfhcrc]
    rw [ite_eq_left hf, hread]
    have hne : (want == ((crc32 (bs.take crcPos)).toNat &&& 0xFFFF)) = false :=
      beq_false_of_ne hbad
    simp [hne]
  change decodeGzipMemberOne bs = none
  unfold decodeGzipMemberOne
  simp [hh]

/-- `decodeGzipMemberOne` rejects any member whose trailer CRC-32 disagrees with the payload. -/
theorem rfc1952MemberDecoder_rejects_bad_crc (bs : List UInt8) (hdrEnd endBit : Nat)
    (s : List LZ77Symbol) (payload : List UInt8) (crc : BitVec 32) (sz : Nat)
    (hh : parseGzipHeader bs = some hdrEnd)
    (hd : decodeDeflateStream bs (hdrEnd * 8) = some (endBit, s))
    (hle : (endBit + 7) / 8 + 8 ≤ bs.length)
    (ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) = some (crc, sz))
    (hr : resolveLZ77 s [] = some payload)
    (hbad : crc ≠ crc32 payload) :
    rfc1952MemberDecoder.decodeOne bs = none := by
  change decodeGzipMemberOne bs = none
  unfold decodeGzipMemberOne
  simp only [hh, hd]
  rw [ite_eq_left hle, ht, hr]
  simp only [verifyTrailer_rejects_bad_crc payload crc sz hbad, Bool.false_eq_true, ↓reduceIte]

/-- `decodeGzipMemberOne` rejects any member whose trailer ISIZE disagrees with the payload. -/
theorem rfc1952MemberDecoder_rejects_bad_isize (bs : List UInt8) (hdrEnd endBit : Nat)
    (s : List LZ77Symbol) (payload : List UInt8) (crc : BitVec 32) (sz : Nat)
    (hh : parseGzipHeader bs = some hdrEnd)
    (hd : decodeDeflateStream bs (hdrEnd * 8) = some (endBit, s))
    (hle : (endBit + 7) / 8 + 8 ≤ bs.length)
    (ht : parseTrailer ((bs.drop ((endBit + 7) / 8)).take 8) = some (crc, sz))
    (hr : resolveLZ77 s [] = some payload)
    (hbad : sz ≠ isize payload) :
    rfc1952MemberDecoder.decodeOne bs = none := by
  change decodeGzipMemberOne bs = none
  unfold decodeGzipMemberOne
  simp only [hh, hd]
  rw [ite_eq_left hle, ht, hr]
  simp only [verifyTrailer_rejects_bad_isize payload crc sz hbad, Bool.false_eq_true, ↓reduceIte]

/-- `decodeGzipMemberOne` rejects any member whose trailing 8-byte trailer is truncated. -/
theorem rfc1952MemberDecoder_rejects_truncated_trailer (bs : List UInt8) (hdrEnd endBit : Nat)
    (s : List LZ77Symbol)
    (hh : parseGzipHeader bs = some hdrEnd)
    (hd : decodeDeflateStream bs (hdrEnd * 8) = some (endBit, s))
    (hshort : bs.length < (endBit + 7) / 8 + 8) :
    rfc1952MemberDecoder.decodeOne bs = none := by
  change decodeGzipMemberOne bs = none
  unfold decodeGzipMemberOne
  simp only [hh, hd]
  rw [ite_eq_right (by omega : ¬ (endBit + 7) / 8 + 8 ≤ bs.length)]

/-! ### Truncation (`take`) invariance and exact member consumption -/

private theorem getElem?_take_left {α : Type} (bs : List α) {k i : Nat} (hi : i < k) :
    (bs.take k)[i]? = bs[i]? := by
  rw [List.getElem?_take, ite_eq_left hi]

private theorem readBit_take {bs : List UInt8} {k bitPos : Nat} {b : Bool}
    (h : readBit bs bitPos = some b) (hlt : bitPos < k * 8) :
    readBit (bs.take k) bitPos = some b := by
  unfold readBit at h ⊢
  rw [getElem?_take_left bs (by omega : bitPos / 8 < k)]
  exact h

private theorem readBitsLSB_take {bs : List UInt8} :
    ∀ {k bitPos n v next : Nat},
      readBitsLSB bs bitPos n = some (v, next) →
      next ≤ k * 8 →
      k ≤ bs.length →
      readBitsLSB (bs.take k) bitPos n = some (v, next)
  | k, bitPos, 0, _, next, h, hle, hkl => by
      unfold readBitsLSB at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        have htl : (bs.take k).length = k := by simp [List.length_take]; omega
        rw [ite_eq_left (by omega : bitPos ≤ (bs.take k).length * 8)]
      · cases h
  | k, bitPos, n + 1, v, next, h, hle, hkl => by
      unfold readBitsLSB at h ⊢
      cases hb : readBit bs bitPos with
      | none => simp [hb] at h
      | some b =>
          cases hr : readBitsLSB bs (bitPos + 1) n with
          | none => simp [hb, hr] at h
          | some p =>
              obtain ⟨hi, nx⟩ := p
              simp only [hb, hr, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hnx, _⟩ := readBitsLSB_progress hr
              have hb' := readBit_take (k := k) hb (by omega)
              have hr' := readBitsLSB_take hr hle hkl
              simp only [hb', hr']

private theorem readBitsMSB_take {bs : List UInt8} :
    ∀ {k bitPos n v next : Nat},
      readBitsMSB bs bitPos n = some (v, next) →
      next ≤ k * 8 →
      k ≤ bs.length →
      readBitsMSB (bs.take k) bitPos n = some (v, next)
  | k, bitPos, 0, _, next, h, hle, hkl => by
      unfold readBitsMSB at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        have htl : (bs.take k).length = k := by simp [List.length_take]; omega
        rw [ite_eq_left (by omega : bitPos ≤ (bs.take k).length * 8)]
      · cases h
  | k, bitPos, n + 1, v, next, h, hle, hkl => by
      unfold readBitsMSB at h ⊢
      cases hr : readBitsMSB bs bitPos n with
      | none => simp [hr] at h
      | some p =>
          obtain ⟨hi, mid⟩ := p
          simp only [hr] at h
          cases hb : readBit bs mid with
          | none => simp [hb] at h
          | some b =>
              simp only [hb, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hr' := readBitsMSB_take (k := k) hr (by omega) hkl
              have hb' := readBit_take (k := k) hb (by omega)
              simp only [hr', hb']

private theorem readU16LE_take {bs : List UInt8} {k pos v : Nat}
    (h : readU16LE bs pos = some v) (hle : pos + 2 ≤ k) :
    readU16LE (bs.take k) pos = some v := by
  unfold readU16LE at h ⊢
  rw [getElem?_take_left bs (by omega : pos < k),
      getElem?_take_left bs (by omega : pos + 1 < k)]
  exact h

private theorem decodeHuff_readBit_take {tbl : HuffTable} {bs : List UInt8}
    {k bitPos sym next : Nat}
    (h : decodeHuff tbl (readBit bs) bitPos = some (sym, next))
    (hle : next ≤ k * 8) :
    decodeHuff tbl (readBit (bs.take k)) bitPos = some (sym, next) := by
  have hprog := decodeHuff_progress h
  refine decodeHuff_prefix_invariant (fun q hlo hhi => ?_) h
  have hsome := hprog.2.2 q hlo hhi
  cases hb : readBit bs q with
  | none => simp [hb] at hsome
  | some b => exact (readBit_take (k := k) hb (by omega)).symm

private theorem decodeStoredBlock_take {bs : List UInt8} {k bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeStoredBlock bs bitPos = some (next, syms))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeStoredBlock (bs.take k) bitPos = some (next, syms) := by
  obtain ⟨len, nlen, hlen, hnlen, hsum, _, rfl, rfl⟩ := decodeStoredBlock_spec h
  have htl : (bs.take k).length = k := by simp [List.length_take]; omega
  have hlen' := readU16LE_take (k := k) hlen (by omega)
  have hnlen' := readU16LE_take (k := k) hnlen (by omega)
  unfold decodeStoredBlock
  simp only [hlen', hnlen']
  rw [ite_eq_left hsum, ite_eq_left (by omega : (bitPos + 7) / 8 + 4 + len ≤ (bs.take k).length)]
  have hdt : ((bs.take k).drop ((bitPos + 7) / 8 + 4)).take len =
      (bs.drop ((bitPos + 7) / 8 + 4)).take len := by
    rw [List.drop_take, List.take_take, Nat.min_eq_left (by omega)]
  rw [hdt]

private theorem decodeFixedLitLen_take {bs : List UInt8} {k bitPos next sym : Nat}
    (h : decodeFixedLitLen bs bitPos = some (next, sym))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeFixedLitLen (bs.take k) bitPos = some (next, sym) := by
  unfold decodeFixedLitLen at h ⊢
  cases h7 : readBitsMSB bs bitPos 7 with
  | none => simp [h7] at h
  | some p =>
      obtain ⟨c7, p7⟩ := p
      simp only [h7] at h
      have ⟨hp7, _⟩ := readBitsMSB_progress h7
      by_cases hc7 : c7 ≤ 23
      · rw [ite_eq_left hc7] at h
        simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        have h7' := readBitsMSB_take (k := k) h7 hle hkl
        simp only [h7', hc7, ↓reduceIte]
      · rw [ite_eq_right hc7] at h
        cases hb8 : readBit bs p7 with
        | none => simp [hb8] at h
        | some b8 =>
            simp only [hb8] at h
            set c8 := (c7 <<< 1) ||| (if b8 then 1 else 0)
            by_cases hc8a : (48 ≤ c8 && c8 ≤ 191) = true
            · rw [ite_eq_left hc8a] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have h7' := readBitsMSB_take (k := k) h7 (by omega) hkl
              have hb8' := readBit_take (k := k) hb8 (by omega)
              simp only [h7', hc7, ↓reduceIte, hb8']
              rw [ite_eq_left hc8a]
            · rw [ite_eq_right hc8a] at h
              by_cases hc8b : (192 ≤ c8 && c8 ≤ 197) = true
              · rw [ite_eq_left hc8b] at h
                simp only [Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have h7' := readBitsMSB_take (k := k) h7 (by omega) hkl
                have hb8' := readBit_take (k := k) hb8 (by omega)
                simp only [h7', hc7, ↓reduceIte, hb8']
                rw [ite_eq_right hc8a, ite_eq_left hc8b]
              · rw [ite_eq_right hc8b] at h
                by_cases hc8c : (198 ≤ c8 && c8 ≤ 199) = true
                · rw [ite_eq_left hc8c] at h; cases h
                · rw [ite_eq_right hc8c] at h
                  cases hb9 : readBit bs (p7 + 1) with
                  | none => simp [hb9] at h
                  | some b9 =>
                      simp only [hb9] at h
                      set c9 := (c8 <<< 1) ||| (if b9 then 1 else 0)
                      by_cases hc9 : (400 ≤ c9 && c9 ≤ 511) = true
                      · rw [ite_eq_left hc9] at h
                        simp only [Option.some.injEq, Prod.mk.injEq] at h
                        obtain ⟨rfl, rfl⟩ := h
                        have h7' := readBitsMSB_take (k := k) h7 (by omega) hkl
                        have hb8' := readBit_take (k := k) hb8 (by omega)
                        have hb9' := readBit_take (k := k) hb9 (by omega)
                        simp only [h7', hc7, ↓reduceIte, hb8']
                        rw [ite_eq_right hc8a, ite_eq_right hc8b, ite_eq_right hc8c]
                        simp only [hb9']
                        rw [ite_eq_left hc9]
                      · rw [ite_eq_right hc9] at h; cases h

private theorem decodeFixedDist_take {bs : List UInt8} {k bitPos next dist : Nat}
    (h : decodeFixedDist bs bitPos = some (next, dist))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeFixedDist (bs.take k) bitPos = some (next, dist) := by
  unfold decodeFixedDist at h ⊢
  cases h5 : readBitsMSB bs bitPos 5 with
  | none => simp [h5] at h
  | some p =>
      obtain ⟨code, p5⟩ := p
      simp only [h5] at h
      cases hd : distBaseExtra code with
      | none => simp [hd] at h
      | some q =>
          obtain ⟨base, extraBits⟩ := q
          simp only [hd] at h
          cases hex : readBitsLSB bs p5 extraBits with
          | none => simp [hex] at h
          | some r =>
              obtain ⟨extra, nx⟩ := r
              simp only [hex, Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have ⟨hnx, _⟩ := readBitsLSB_progress hex
              have h5' := readBitsMSB_take (k := k) h5 (by omega) hkl
              have hex' := readBitsLSB_take (k := k) hex hle hkl
              simp only [h5', hd, hex']

private theorem decodeFixedBodyLoop_exact_fuel {bs : List UInt8} :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs fuel bitPos = some (next, syms) →
      decodeFixedBodyLoop bs (next - bitPos) bitPos = some (next, syms)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      have ⟨hlt, _, _, _⟩ := decodeFixedBodyLoop_spec bs h
      have hsub : next - bitPos = (next - bitPos - 1) + 1 := by omega
      rw [hsub]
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
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ih := decodeFixedBodyLoop_exact_fuel hrec
                have ih' := decodeFixedBodyLoop_fuel_mono bs
                  (by omega : endPos - p1 ≤ endPos - bitPos - 1) ih
                simp only [ih']
          · rw [ite_eq_right hsym] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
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
                              obtain ⟨endPos, tail⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hex
                              have ⟨hp3, _⟩ := decodeFixedDist_progress hdist
                              have ih := decodeFixedBodyLoop_exact_fuel hrec
                              have ih' := decodeFixedBodyLoop_fuel_mono bs
                                (by omega : endPos - p3 ≤ endPos - bitPos - 1) ih
                              simp only [ih']

private theorem decodeFixedBodyLoop_take {bs : List UInt8} :
    ∀ {k fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeFixedBodyLoop bs fuel bitPos = some (next, syms) →
      next ≤ k * 8 → k ≤ bs.length →
      decodeFixedBodyLoop (bs.take k) fuel bitPos = some (next, syms)
  | _, 0, _, _, _, h, _, _ => by cases h
  | k, fuel + 1, bitPos, next, syms, h, hle, hkl => by
      unfold decodeFixedBodyLoop at h ⊢
      cases hll : decodeFixedLitLen bs bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨p1, sym⟩ := p
          simp only [hll] at h
          have ⟨hp1, _, _⟩ := decodeFixedLitLen_progress hll
          by_cases hsym : sym < 256
          · rw [ite_eq_left hsym] at h
            cases hrec : decodeFixedBodyLoop bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ⟨hp1e, _, _, _⟩ := decodeFixedBodyLoop_spec bs hrec
                have hll' := decodeFixedLitLen_take (k := k) hll (by omega) hkl
                have hrec' := decodeFixedBodyLoop_take hrec hle hkl
                simp only [hll', hsym, ↓reduceIte, hrec']
          · rw [ite_eq_right hsym] at h
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hll' := decodeFixedLitLen_take (k := k) hll hle hkl
              simp only [hll', hsym, heq, ↓reduceIte]
            · rw [ite_eq_right heq] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeFixedDist bs p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨p3, dval⟩ := u
                          simp only [hdist] at h
                          cases hrec : decodeFixedBodyLoop bs fuel p3 with
                          | none => simp [hrec] at h
                          | some s =>
                              obtain ⟨endPos, tail⟩ := s
                              simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                              obtain ⟨rfl, rfl⟩ := h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hex
                              have ⟨hp3, _⟩ := decodeFixedDist_progress hdist
                              have ⟨hp3e, _, _, _⟩ := decodeFixedBodyLoop_spec bs hrec
                              have hll' := decodeFixedLitLen_take (k := k) hll (by omega) hkl
                              have hex' := readBitsLSB_take (k := k) hex (by omega) hkl
                              have hdist' := decodeFixedDist_take (k := k) hdist (by omega) hkl
                              have hrec' := decodeFixedBodyLoop_take hrec hle hkl
                              simp only [hll', hsym, heq, Bool.false_eq_true, ↓reduceIte, hlbe,
                                hex', hdist', hrec']

private theorem decodeFixedBody_take {bs : List UInt8} {k bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeFixedBody bs bitPos = some (next, syms))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeFixedBody (bs.take k) bitPos = some (next, syms) := by
  have htl : (bs.take k).length = k := by simp [List.length_take]; omega
  unfold decodeFixedBody at h ⊢
  have hex := decodeFixedBodyLoop_exact_fuel h
  have htk := decodeFixedBodyLoop_take hex hle hkl
  exact decodeFixedBodyLoop_fuel_mono (bs.take k) (by omega) htk

private theorem readPrecodeLensLoop_take {bs : List UInt8} :
    ∀ {k bitPos idx rem next : Nat} {acc lens : List Nat},
      readPrecodeLensLoop bs bitPos idx rem acc = some (next, lens) →
      next ≤ k * 8 → k ≤ bs.length →
      readPrecodeLensLoop (bs.take k) bitPos idx rem acc = some (next, lens)
  | k, bitPos, idx, 0, next, acc, lens, h, hle, hkl => by
      have htl : (bs.take k).length = k := by simp [List.length_take]; omega
      unfold readPrecodeLensLoop at h ⊢
      split at h
      · simp only [Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        rw [ite_eq_left (by omega : bitPos ≤ (bs.take k).length * 8)]
      · cases h
  | k, bitPos, idx, rem' + 1, next, acc, lens, h, hle, hkl => by
      unfold readPrecodeLensLoop at h ⊢
      cases hcl : clOrder[idx]? with
      | none => simp [hcl] at h
      | some sym =>
          cases hr : readBitsLSB bs bitPos 3 with
          | none => simp [hcl, hr] at h
          | some p =>
              obtain ⟨val, p1⟩ := p
              simp only [hcl, hr] at h
              have ⟨hn, _⟩ := readPrecodeLensLoop_progress h
              have hr' := readBitsLSB_take (k := k) hr (by omega) hkl
              simp only [hr', readPrecodeLensLoop_take h hle hkl]

private theorem decodeCodeLengthsLoop_take {preTbl : HuffTable} {bs : List UInt8} :
    ∀ {k fuel bitPos total next : Nat} {acc lens : List Nat},
      decodeCodeLengthsLoop preTbl bs fuel bitPos total acc = some (next, lens) →
      next ≤ k * 8 → k ≤ bs.length →
      decodeCodeLengthsLoop preTbl (bs.take k) fuel bitPos total acc = some (next, lens)
  | k, fuel, bitPos, total, next, acc, lens, h, hle, hkl => by
      unfold decodeCodeLengthsLoop at h ⊢
      by_cases heq : acc.length = total
      · rw [ite_eq_left heq] at h ⊢
        split at h
        · simp only [Option.some.injEq, Prod.mk.injEq] at h
          obtain ⟨rfl, rfl⟩ := h
          have htl : (bs.take k).length = k := by simp [List.length_take]; omega
          rw [ite_eq_left (by omega : bitPos ≤ (bs.take k).length * 8)]
        · cases h
      · rw [ite_eq_right heq] at h ⊢
        by_cases hgt : acc.length > total
        · rw [ite_eq_left hgt] at h; cases h
        · rw [ite_eq_right hgt] at h ⊢
          cases fuel with
          | zero => cases h
          | succ fuel' =>
              cases hh : decodeHuff preTbl (readBit bs) bitPos with
              | none => simp [hh] at h
              | some p =>
                  obtain ⟨sym, p1⟩ := p
                  simp only [hh] at h
                  have ⟨hbp1, _⟩ := decodeHuff_readBit_bound hh
                  by_cases h16 : sym < 16
                  · rw [ite_eq_left h16] at h
                    have ⟨_, hp1n, _⟩ := decodeCodeLengthsLoop_spec h
                    have hh' := decodeHuff_readBit_take (k := k) hh (by omega)
                    simp only [hh', h16, ↓reduceIte, decodeCodeLengthsLoop_take h hle hkl]
                  · rw [ite_eq_right h16] at h
                    by_cases hs16 : sym = 16
                    · rw [ite_eq_left hs16] at h
                      by_cases hemp : acc = []
                      · rw [ite_eq_left hemp] at h; cases h
                      · rw [ite_eq_right hemp] at h
                        cases hr : readBitsLSB bs p1 2 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨extra, p2⟩ := q
                            simp only [hr] at h
                            split at h
                            · cases h
                            · rename_i hok
                              have ⟨_, hp2n, _⟩ := decodeCodeLengthsLoop_spec h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              have hh' := decodeHuff_readBit_take (k := k) hh (by omega)
                              have hr' := readBitsLSB_take (k := k) hr (by omega) hkl
                              simp only [hh']
                              rw [ite_eq_right h16, ite_eq_left hs16, ite_eq_right hemp]
                              simp only [hr', hok, ↓reduceIte,
                                decodeCodeLengthsLoop_take h hle hkl]
                    · rw [ite_eq_right hs16] at h
                      by_cases hs17 : sym = 17
                      · rw [ite_eq_left hs17] at h
                        cases hr : readBitsLSB bs p1 3 with
                        | none => simp [hr] at h
                        | some q =>
                            obtain ⟨extra, p2⟩ := q
                            simp only [hr] at h
                            split at h
                            · cases h
                            · rename_i hok
                              have ⟨_, hp2n, _⟩ := decodeCodeLengthsLoop_spec h
                              have ⟨hp2, _⟩ := readBitsLSB_progress hr
                              have hh' := decodeHuff_readBit_take (k := k) hh (by omega)
                              have hr' := readBitsLSB_take (k := k) hr (by omega) hkl
                              simp only [hh']
                              rw [ite_eq_right h16, ite_eq_right hs16, ite_eq_left hs17]
                              simp only [hr', hok, ↓reduceIte,
                                decodeCodeLengthsLoop_take h hle hkl]
                      · rw [ite_eq_right hs17] at h
                        by_cases hs18 : sym = 18
                        · rw [ite_eq_left hs18] at h
                          cases hr : readBitsLSB bs p1 7 with
                          | none => simp [hr] at h
                          | some q =>
                              obtain ⟨extra, p2⟩ := q
                              simp only [hr] at h
                              split at h
                              · cases h
                              · rename_i hok
                                have ⟨_, hp2n, _⟩ := decodeCodeLengthsLoop_spec h
                                have ⟨hp2, _⟩ := readBitsLSB_progress hr
                                have hh' := decodeHuff_readBit_take (k := k) hh (by omega)
                                have hr' := readBitsLSB_take (k := k) hr (by omega) hkl
                                simp only [hh']
                                rw [ite_eq_right h16, ite_eq_right hs16, ite_eq_right hs17,
                                  ite_eq_left hs18]
                                simp only [hr', hok, ↓reduceIte,
                                  decodeCodeLengthsLoop_take h hle hkl]
                        · rw [ite_eq_right hs18] at h; cases h

private theorem decodeDynamicHeader_take {bs : List UInt8} {k bitPos next : Nat}
    {litTbl distTbl : HuffTable}
    (h : decodeDynamicHeader bs bitPos = some (next, litTbl, distTbl))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeDynamicHeader (bs.take k) bitPos = some (next, litTbl, distTbl) := by
  obtain ⟨hlitRaw, p1, hdistRaw, p2, hclenRaw, p3, pPre, preLens, preTbl, allLens,
    h1, h2, h3, hbad, hpre, hpt, hcl, hlt, hdt⟩ := decodeDynamicHeader_spec h
  have ⟨hp1, _⟩ := readBitsLSB_progress h1
  have ⟨hp2, _⟩ := readBitsLSB_progress h2
  have ⟨hp3, _⟩ := readBitsLSB_progress h3
  have ⟨hpPre, _⟩ := readPrecodeLens_progress hpre
  have ⟨hpPren, _⟩ := decodeCodeLengths_progress hcl
  have h1' := readBitsLSB_take (k := k) h1 (by omega) hkl
  have h2' := readBitsLSB_take (k := k) h2 (by omega) hkl
  have h3' := readBitsLSB_take (k := k) h3 (by omega) hkl
  have hpre' := readPrecodeLensLoop_take (k := k) hpre (by omega) hkl
  have hcl' : decodeCodeLengths preTbl (bs.take k) pPre ((hlitRaw + 257) + (hdistRaw + 1)) =
      some (next, allLens) :=
    decodeCodeLengthsLoop_take hcl hle hkl
  unfold decodeDynamicHeader
  simp only [h1', h2', h3', hbad, ↓reduceIte]
  change (match readPrecodeLens (bs.take k) p3 (hclenRaw + 4) with | _ => _) = _
  unfold readPrecodeLens
  simp only [hpre', hpt, hcl', hlt, hdt]

private theorem decodeDynamicBodyLoop_exact_fuel {litTbl distTbl : HuffTable} {bs : List UInt8} :
    ∀ {fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeDynamicBodyLoop litTbl distTbl bs fuel bitPos = some (next, syms) →
      decodeDynamicBodyLoop litTbl distTbl bs (next - bitPos) bitPos = some (next, syms)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, next, syms, h => by
      have ⟨hlt, _, _, _⟩ := decodeDynamicBodyLoop_spec litTbl distTbl bs h
      have hsub : next - bitPos = (next - bitPos - 1) + 1 := by omega
      rw [hsub]
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p
          simp only [hll] at h ⊢
          have ⟨hp1, _⟩ := decodeHuff_readBit_bound hll
          by_cases hsym : sym < 256
          · rw [ite_eq_left hsym] at h ⊢
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ih := decodeDynamicBodyLoop_exact_fuel hrec
                have ih' := decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                  (by omega : endPos - p1 ≤ endPos - bitPos - 1) ih
                simp only [ih']
          · rw [ite_eq_right hsym] at h ⊢
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h ⊢; exact h
            · rw [ite_eq_right heq] at h ⊢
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
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u
                          simp only [hdist] at h ⊢
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v
                              simp only [hdbe] at h ⊢
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w
                                  simp only [hdex] at h ⊢
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      obtain ⟨endPos, tail⟩ := s
                                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl⟩ := h
                                      have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                      have ⟨hp3, _⟩ := decodeHuff_readBit_bound hdist
                                      have ⟨hp4, _⟩ := readBitsLSB_progress hdex
                                      have ih := decodeDynamicBodyLoop_exact_fuel hrec
                                      have ih' := decodeDynamicBodyLoop_fuel_mono litTbl distTbl bs
                                        (by omega : endPos - p4 ≤ endPos - bitPos - 1) ih
                                      simp only [ih']

private theorem decodeDynamicBodyLoop_take {litTbl distTbl : HuffTable} {bs : List UInt8} :
    ∀ {k fuel bitPos next : Nat} {syms : List LZ77Symbol},
      decodeDynamicBodyLoop litTbl distTbl bs fuel bitPos = some (next, syms) →
      next ≤ k * 8 → k ≤ bs.length →
      decodeDynamicBodyLoop litTbl distTbl (bs.take k) fuel bitPos = some (next, syms)
  | _, 0, _, _, _, h, _, _ => by cases h
  | k, fuel + 1, bitPos, next, syms, h, hle, hkl => by
      unfold decodeDynamicBodyLoop at h ⊢
      cases hll : decodeHuff litTbl (readBit bs) bitPos with
      | none => simp [hll] at h
      | some p =>
          obtain ⟨sym, p1⟩ := p
          simp only [hll] at h
          have ⟨hp1, _⟩ := decodeHuff_readBit_bound hll
          by_cases hsym : sym < 256
          · rw [ite_eq_left hsym] at h
            cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p1 with
            | none => simp [hrec] at h
            | some s =>
                obtain ⟨endPos, tail⟩ := s
                simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                obtain ⟨rfl, rfl⟩ := h
                have ⟨hp1e, _, _, _⟩ := decodeDynamicBodyLoop_spec litTbl distTbl bs hrec
                have hll' := decodeHuff_readBit_take (k := k) hll (by omega)
                have hrec' := decodeDynamicBodyLoop_take hrec hle hkl
                simp only [hll', hsym, ↓reduceIte, hrec']
          · rw [ite_eq_right hsym] at h
            by_cases heq : (sym == 256) = true
            · rw [ite_eq_left heq] at h
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hll' := decodeHuff_readBit_take (k := k) hll hle
              simp only [hll', hsym, heq, ↓reduceIte]
            · rw [ite_eq_right heq] at h
              cases hlbe : lengthBaseExtra sym with
              | none => simp [hlbe] at h
              | some q =>
                  obtain ⟨base, extraBits⟩ := q
                  simp only [hlbe] at h
                  cases hex : readBitsLSB bs p1 extraBits with
                  | none => simp [hex] at h
                  | some t =>
                      obtain ⟨extra, p2⟩ := t
                      simp only [hex] at h
                      cases hdist : decodeHuff distTbl (readBit bs) p2 with
                      | none => simp [hdist] at h
                      | some u =>
                          obtain ⟨dcode, p3⟩ := u
                          simp only [hdist] at h
                          cases hdbe : distBaseExtra dcode with
                          | none => simp [hdbe] at h
                          | some v =>
                              obtain ⟨dbase, dextraBits⟩ := v
                              simp only [hdbe] at h
                              cases hdex : readBitsLSB bs p3 dextraBits with
                              | none => simp [hdex] at h
                              | some w =>
                                  obtain ⟨dextra, p4⟩ := w
                                  simp only [hdex] at h
                                  cases hrec : decodeDynamicBodyLoop litTbl distTbl bs fuel p4 with
                                  | none => simp [hrec] at h
                                  | some s =>
                                      obtain ⟨endPos, tail⟩ := s
                                      simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                                      obtain ⟨rfl, rfl⟩ := h
                                      have ⟨hp2, _⟩ := readBitsLSB_progress hex
                                      have ⟨hp3, _⟩ := decodeHuff_readBit_bound hdist
                                      have ⟨hp4, _⟩ := readBitsLSB_progress hdex
                                      have ⟨hp4e, _, _, _⟩ :=
                                        decodeDynamicBodyLoop_spec litTbl distTbl bs hrec
                                      have hll' := decodeHuff_readBit_take (k := k) hll (by omega)
                                      have hex' := readBitsLSB_take (k := k) hex (by omega) hkl
                                      have hdist' := decodeHuff_readBit_take (k := k) hdist (by omega)
                                      have hdex' := readBitsLSB_take (k := k) hdex (by omega) hkl
                                      have hrec' := decodeDynamicBodyLoop_take hrec hle hkl
                                      simp only [hll', hsym, heq, Bool.false_eq_true, ↓reduceIte,
                                        hlbe, hex', hdist', hdbe, hdex', hrec']

private theorem decodeDynamicBlock_take {bs : List UInt8} {k bitPos next : Nat}
    {syms : List LZ77Symbol}
    (h : decodeDynamicBlock bs bitPos = some (next, syms))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeDynamicBlock (bs.take k) bitPos = some (next, syms) := by
  unfold decodeDynamicBlock at h ⊢
  cases hh : decodeDynamicHeader bs bitPos with
  | none => simp [hh] at h
  | some p =>
      obtain ⟨pBody, litTbl, distTbl⟩ := p
      simp only [hh] at h
      have ⟨h1, _⟩ := decodeDynamicHeader_progress hh
      have ⟨h2, _⟩ := decodeDynamicBody_progress h
      have htl : (bs.take k).length = k := by simp [List.length_take]; omega
      simp only [decodeDynamicHeader_take hh (by omega) hkl]
      unfold decodeDynamicBody at h ⊢
      have hex := decodeDynamicBodyLoop_exact_fuel h
      have htk := decodeDynamicBodyLoop_take hex hle hkl
      exact decodeDynamicBodyLoop_fuel_mono litTbl distTbl (bs.take k) (by omega) htk

private theorem decodeDeflateBlockStep_take {bs : List UInt8} {k bitPos next : Nat}
    {bf : Bool} {bt : BlockType} {syms : List LZ77Symbol}
    (h : decodeDeflateBlockStep bs bitPos = some (next, bf, bt, syms))
    (hle : next ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeDeflateBlockStep (bs.take k) bitPos = some (next, bf, bt, syms) := by
  obtain ⟨p3, hb, hc⟩ := decodeDeflateBlockStep_cases h
  unfold decodeDeflateBlockStep
  rcases hc with ⟨ht, rfl, hs⟩ | ⟨ht, rfl, hs⟩ | ⟨ht, rfl, hs⟩
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, _⟩ := decodeStoredBlock_progress hs
    have hb' := readBit_take (k := k) hb (by omega)
    have ht' := readBitsLSB_take (k := k) ht (by omega) hkl
    have hs' := decodeStoredBlock_take (k := k) hs hle hkl
    simp only [hb', ht', hs', Option.map_some]
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, _⟩ := decodeFixedBody_progress hs
    have hb' := readBit_take (k := k) hb (by omega)
    have ht' := readBitsLSB_take (k := k) ht (by omega) hkl
    have hs' := decodeFixedBody_take (k := k) hs hle hkl
    simp only [hb', ht', hs', Option.map_some]
  · have ⟨hp3, _⟩ := readBitsLSB_progress ht
    have ⟨h1, _⟩ := decodeDynamicBlock_progress hs
    have hb' := readBit_take (k := k) hb (by omega)
    have ht' := readBitsLSB_take (k := k) ht (by omega) hkl
    have hs' := decodeDynamicBlock_take (k := k) hs hle hkl
    simp only [hb', ht', hs', Option.map_some]

private theorem decodeDeflateStreamLoop_exact_fuel {bs : List UInt8} :
    ∀ {fuel bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some (endPos, syms) →
      decodeDeflateStreamLoop bs (endPos - bitPos) bitPos = some (endPos, syms)
  | 0, _, _, _, h => by cases h
  | fuel + 1, bitPos, endPos, syms, h => by
      have ⟨hlt, _⟩ := decodeDeflateStreamLoop_progress bs h
      have hsub : endPos - bitPos = (endPos - bitPos - 1) + 1 := by omega
      rw [hsub]
      unfold decodeDeflateStreamLoop at h ⊢
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, bsyms⟩ := p
          simp only [hs] at h ⊢
          have ⟨h1, _⟩ := decodeDeflateBlockStep_progress hs
          cases bf with
          | true => exact h
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, tail⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl⟩ := h
                  have ih := decodeDeflateStreamLoop_exact_fuel hrec
                  have ih' := decodeDeflateStreamLoop_fuel_mono bs
                    (by omega : ep - next ≤ ep - bitPos - 1) ih
                  simp only [ih']

private theorem decodeDeflateStreamLoop_take {bs : List UInt8} :
    ∀ {k fuel bitPos endPos : Nat} {syms : List LZ77Symbol},
      decodeDeflateStreamLoop bs fuel bitPos = some (endPos, syms) →
      endPos ≤ k * 8 → k ≤ bs.length →
      decodeDeflateStreamLoop (bs.take k) fuel bitPos = some (endPos, syms)
  | _, 0, _, _, _, h, _, _ => by cases h
  | k, fuel + 1, bitPos, endPos, syms, h, hle, hkl => by
      unfold decodeDeflateStreamLoop at h ⊢
      cases hs : (rfc1951BlockDecoder bs).step bitPos with
      | none => simp [hs] at h
      | some p =>
          obtain ⟨next, bf, bt, bsyms⟩ := p
          simp only [hs] at h
          cases bf with
          | true =>
              simp only [Option.some.injEq, Prod.mk.injEq] at h
              obtain ⟨rfl, rfl⟩ := h
              have hs' : decodeDeflateBlockStep (bs.take k) bitPos =
                  some (next, true, bt, bsyms) :=
                decodeDeflateBlockStep_take hs hle hkl
              change (rfc1951BlockDecoder (bs.take k)).step bitPos =
                some (next, true, bt, bsyms) at hs'
              simp only [hs']
          | false =>
              cases hrec : decodeDeflateStreamLoop bs fuel next with
              | none => simp [hrec] at h
              | some q =>
                  obtain ⟨ep, tail⟩ := q
                  simp only [hrec, Option.some.injEq, Prod.mk.injEq] at h
                  obtain ⟨rfl, rfl⟩ := h
                  have ⟨hnp, _⟩ := decodeDeflateStreamLoop_progress bs hrec
                  have hs' : decodeDeflateBlockStep (bs.take k) bitPos =
                      some (next, false, bt, bsyms) :=
                    decodeDeflateBlockStep_take hs (by omega) hkl
                  change (rfc1951BlockDecoder (bs.take k)).step bitPos =
                    some (next, false, bt, bsyms) at hs'
                  simp only [hs', decodeDeflateStreamLoop_take hrec hle hkl]

private theorem decodeDeflateStream_take {bs : List UInt8} {k bitPos endPos : Nat}
    {syms : List LZ77Symbol}
    (h : decodeDeflateStream bs bitPos = some (endPos, syms))
    (hle : endPos ≤ k * 8) (hkl : k ≤ bs.length) :
    decodeDeflateStream (bs.take k) bitPos = some (endPos, syms) := by
  have htl : (bs.take k).length = k := by simp [List.length_take]; omega
  unfold decodeDeflateStream at h ⊢
  have hex := decodeDeflateStreamLoop_exact_fuel h
  have htk := decodeDeflateStreamLoop_take hex hle hkl
  exact decodeDeflateStreamLoop_fuel_mono (bs.take k) (by omega) htk

private theorem skipNullTerminatedLoop_exact_fuel {bs : List UInt8} :
    ∀ {fuel pos next : Nat},
      skipNullTerminatedLoop bs fuel pos = some next →
      skipNullTerminatedLoop bs (next - pos) pos = some next
  | 0, _, _, h => by cases h
  | fuel + 1, pos, next, h => by
      have ⟨hlt, _⟩ := skipNullTerminatedLoop_bounds bs h
      rw [show next - pos = (next - pos - 1) + 1 by omega]
      unfold skipNullTerminatedLoop at h ⊢
      cases hb : bs[pos]? with
      | none => simp [hb] at h
      | some b =>
          simp only [hb] at h ⊢
          by_cases hz : (b == 0) = true
          · rw [ite_eq_left hz] at h ⊢; exact h
          · rw [ite_eq_right hz] at h ⊢
            have ih := skipNullTerminatedLoop_exact_fuel h
            exact skipNullTerminatedLoop_fuel_mono bs
              (by omega : next - (pos + 1) ≤ next - pos - 1) ih

private theorem skipNullTerminatedLoop_take {bs : List UInt8} :
    ∀ {k fuel pos next : Nat},
      skipNullTerminatedLoop bs fuel pos = some next →
      next ≤ k →
      skipNullTerminatedLoop (bs.take k) fuel pos = some next
  | _, 0, _, _, h, _ => by cases h
  | k, fuel + 1, pos, next, h, hle => by
      have ⟨hlt, _⟩ := skipNullTerminatedLoop_bounds bs h
      unfold skipNullTerminatedLoop at h ⊢
      rw [getElem?_take_left bs (by omega : pos < k)]
      cases hb : bs[pos]? with
      | none => simp [hb] at h
      | some b =>
          simp only [hb] at h ⊢
          by_cases hz : (b == 0) = true
          · rw [ite_eq_left hz] at h ⊢; exact h
          · rw [ite_eq_right hz] at h ⊢
            exact skipNullTerminatedLoop_take h hle

private theorem skipNullTerminated_take {bs : List UInt8} {k pos next : Nat}
    (h : skipNullTerminated bs pos = some next)
    (hle : next ≤ k) (hkl : k ≤ bs.length) :
    skipNullTerminated (bs.take k) pos = some next := by
  have htl : (bs.take k).length = k := by simp [List.length_take]; omega
  unfold skipNullTerminated at h ⊢
  have hex := skipNullTerminatedLoop_exact_fuel h
  have htk := skipNullTerminatedLoop_take hex hle
  exact skipNullTerminatedLoop_fuel_mono (bs.take k) (by omega) htk

private theorem parseGzipHeader_take {bs : List UInt8} {k hdrEnd : Nat}
    (h : parseGzipHeader bs = some hdrEnd)
    (hle : hdrEnd ≤ k) (hkl : k ≤ bs.length) :
    parseGzipHeader (bs.take k) = some hdrEnd := by
  have ⟨hh10, _⟩ := parseGzipHeader_bounds h
  have htl : (bs.take k).length = k := by simp [List.length_take]; omega
  unfold parseGzipHeader at h ⊢
  by_cases hshort : bs.length < 10
  · rw [ite_eq_left hshort] at h; cases h
  · rw [ite_eq_right hshort] at h
    have hlen : 10 ≤ bs.length := by omega
    rw [ite_eq_right (by omega : ¬ (bs.take k).length < 10),
        getElem?_take_left bs (by omega : 0 < k),
        getElem?_take_left bs (by omega : 1 < k),
        getElem?_take_left bs (by omega : 2 < k),
        getElem?_take_left bs (by omega : 3 < k)]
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
                    simp only [h0, h1, h2, h3] at h ⊢
                    by_cases hok : (b0 == 0x1F && b1 == 0x8B && b2 == 0x08 && (flg &&& 0xE0) == 0) = true
                    · rw [ite_eq_left hok] at h ⊢
                      cases hp0 : skipGzipExtra bs flg with
                      | none => simp [hp0] at h
                      | some p0 =>
                          simp only [hp0] at h
                          have ⟨_, b0'⟩ := skipGzipExtra_bounds hlen hp0
                          cases hp1 : skipGzipCStr bs flg 0x08 p0 with
                          | none => simp [hp1] at h
                          | some p1 =>
                              simp only [hp1] at h
                              have ⟨a1, b1'⟩ := skipGzipCStr_bounds b0' hp1
                              cases hp2 : skipGzipCStr bs flg 0x10 p1 with
                              | none => simp [hp2] at h
                              | some p2 =>
                                  simp only [hp2] at h
                                  have ⟨a2, b2'⟩ := skipGzipCStr_bounds b1' hp2
                                  have ⟨a3, _⟩ := verifyGzipFHCRC_bounds b2' h
                                  have hp0' : skipGzipExtra (bs.take k) flg = some p0 := by
                                    unfold skipGzipExtra at hp0 ⊢
                                    by_cases hf : ((flg &&& 0x04) != 0) = true
                                    · rw [ite_eq_left hf] at hp0 ⊢
                                      cases hx : readU16LE bs 10 with
                                      | none => simp [hx] at hp0
                                      | some xlen =>
                                          simp only [hx] at hp0
                                          split at hp0
                                          · simp only [Option.some.injEq] at hp0
                                            subst hp0
                                            have hx' := readU16LE_take (k := k) hx (by omega)
                                            simp only [hx']
                                            rw [ite_eq_left (by omega : 10 + 2 + xlen ≤ (bs.take k).length)]
                                          · cases hp0
                                    · rw [ite_eq_right hf] at hp0 ⊢; exact hp0
                                  have hp1' : skipGzipCStr (bs.take k) flg 0x08 p0 = some p1 := by
                                    unfold skipGzipCStr at hp1 ⊢
                                    by_cases hf : ((flg &&& 0x08) != 0) = true
                                    · rw [ite_eq_left hf] at hp1 ⊢
                                      exact skipNullTerminated_take hp1 (by omega) hkl
                                    · rw [ite_eq_right hf] at hp1 ⊢; exact hp1
                                  have hp2' : skipGzipCStr (bs.take k) flg 0x10 p1 = some p2 := by
                                    unfold skipGzipCStr at hp2 ⊢
                                    by_cases hf : ((flg &&& 0x10) != 0) = true
                                    · rw [ite_eq_left hf] at hp2 ⊢
                                      exact skipNullTerminated_take hp2 (by omega) hkl
                                    · rw [ite_eq_right hf] at hp2 ⊢; exact hp2
                                  have hfhcrc' : verifyGzipFHCRC (bs.take k) flg.toNat p2 = some hdrEnd := by
                                    unfold verifyGzipFHCRC at h ⊢
                                    by_cases hf : ((flg.toNat &&& 2) != 0) = true
                                    · rw [ite_eq_left hf] at h ⊢
                                      cases hr : readU16LE bs p2 with
                                      | none => simp [hr] at h
                                      | some want =>
                                          simp only [hr] at h
                                          split at h
                                          · rename_i hcrc
                                            simp only [Option.some.injEq] at h
                                            subst h
                                            have hr' := readU16LE_take (k := k) hr (by omega)
                                            simp only [hr', List.take_take,
                                              Nat.min_eq_left (by omega : p2 ≤ k), hcrc, ↓reduceIte]
                                          · cases h
                                    · rw [ite_eq_right hf] at h ⊢; exact h
                                  simp only [hp0', hp1', hp2', hfhcrc']
                    · rw [ite_eq_right hok] at h; cases h

/-- Exact consumption: every accepted gzip member splits `bs = raw ++ rem` where `raw` has
    at least 18 bytes and `decodeGzipMemberOne raw = some (payload, [])`. -/
theorem rfc1952MemberDecoder_exact_consumption {bs payload rem : List UInt8}
    (h : decodeGzipMemberOne bs = some (payload, rem)) :
    ∃ raw, bs = raw ++ rem ∧ 18 ≤ raw.length ∧ decodeGzipMemberOne raw = some (payload, []) := by
  obtain ⟨hdrEnd, endBit, syms, trailer, hh, hh10, hd, hegt, hle, ht, hr, hver, rfl⟩ :=
    decodeGzipMemberOne_spec h
  let tp := (endBit + 7) / 8
  let raw := bs.take (tp + 8)
  have hraw_len : raw.length = tp + 8 := by simp [raw, List.length_take]; omega
  refine ⟨raw, (List.take_append_drop (tp + 8) bs).symm, by omega, ?_⟩
  unfold decodeGzipMemberOne
  have hh' : parseGzipHeader raw = some hdrEnd :=
    parseGzipHeader_take hh (by omega) hle
  have hd' : decodeDeflateStream raw (hdrEnd * 8) = some (endBit, syms) :=
    decodeDeflateStream_take hd (by omega) hle
  have htr : (raw.drop tp).take 8 = (bs.drop tp).take 8 := by
    simp only [raw, List.drop_take, List.take_take, Nat.min_eq_left (by omega : 8 ≤ tp + 8 - tp)]
  simp only [hh', hd']
  rw [ite_eq_left (by omega : (endBit + 7) / 8 + 8 ≤ raw.length), htr, ht, hr]
  simp only [hver, ↓reduceIte]
  rw [show (endBit + 7) / 8 + 8 = raw.length from hraw_len.symm, List.drop_length]

/-- Multi-member exact concatenation, CRC-32 combine, and `ISIZE` fold for `rfc1952MemberDecoder`,
    delegating directly to `decodeAllMembers_list_exact_sd`. -/
theorem rfc1952MemberDecoder_concat_exact (members : List (List UInt8 × List UInt8))
    (hvalid : ∀ mp ∈ members, rfc1952MemberDecoder.decodeOne mp.1 = some (mp.2, [])) :
    decodeAllMembers rfc1952MemberDecoder.toMemberDecoder (members.map Prod.fst).flatten
        = some (members.map Prod.snd).flatten ∧
      (members.foldl (fun (acc : BitVec 32 × Nat) mp =>
          (crcCombine acc.1 (crc32 mp.2) mp.2.length, acc.2 + mp.2.length)) (0#32, 0)).1
        = crc32 (members.map Prod.snd).flatten ∧
      members.foldl (fun acc mp => (acc + isize mp.2) % isizeMod) 0
        = isize (members.map Prod.snd).flatten :=
  decodeAllMembers_list_exact_sd rfc1952MemberDecoder.toSelfDelimitingMemberDecoder
    members hvalid

/-! ## 6. Concrete kernel-checked gzip vectors (positive and negative) -/

/-- Member 1: gzip member carrying `"Hi"` via a stored DEFLATE block (`BTYPE = 00`). -/
def vectorMember1 : List UInt8 :=
  [31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
   1, 2, 0, 253, 255, 72, 105,
   14, 14, 23, 77, 2, 0, 0, 0]

/-- Member 2: gzip member carrying `"ababa"` via a fixed Huffman DEFLATE block (`BTYPE = 01`)
    encoding literals `'a'`, `'b'` followed by overlapping back-reference `(len = 3, dist = 2)`. -/
def vectorMember2 : List UInt8 :=
  [31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
   75, 76, 2, 66, 0,
   148, 111, 52, 215, 5, 0, 0, 0]

/-- Member 3: gzip member with `FHCRC` enabled (`FLG = 0x02`, `FHCRC = 0xC990`) carrying
    `"cdcdc"` via a dynamic Huffman DEFLATE block (`BTYPE = 10`) encoding literals `'c'`, `'d'`
    followed by overlapping back-reference `(len = 3, dist = 2)`. -/
def vectorMember3 : List UInt8 :=
  [31, 139, 8, 2, 0, 0, 0, 0, 0, 255,
   144, 201,
   13, 193, 1, 9, 0, 0, 0, 128, 160, 177, 245, 127, 67, 33, 46,
   236, 113, 79, 51, 5, 0, 0, 0]

/-- Expected uncompressed payload of member 1 (`"Hi"`). -/
def vectorPayload1 : List UInt8 := [72, 105]

/-- Expected uncompressed payload of member 2 (`"ababa"`). -/
def vectorPayload2 : List UInt8 := [97, 98, 97, 98, 97]

/-- Expected uncompressed payload of member 3 (`"cdcdc"`). -/
def vectorPayload3 : List UInt8 := [99, 100, 99, 100, 99]

theorem vectorMember1_valid :
    rfc1952MemberDecoder.decodeOne vectorMember1 = some (vectorPayload1, []) := by
  decide +kernel

theorem vectorMember2_valid :
    rfc1952MemberDecoder.decodeOne vectorMember2 = some (vectorPayload2, []) := by
  decide +kernel

theorem vectorMember3_valid :
    rfc1952MemberDecoder.decodeOne vectorMember3 = some (vectorPayload3, []) := by
  decide +kernel

/-- Kernel-checked end-to-end 2-member gzip decode combining a stored block (`BTYPE = 00`)
    and a fixed Huffman block with an overlapping match (`BTYPE = 01`). -/
theorem two_member_gzip_vector :
    decodeAllMembers rfc1952MemberDecoder.toMemberDecoder (vectorMember1 ++ vectorMember2) =
      some (vectorPayload1 ++ vectorPayload2) :=
  (decodeAllMembers_append_exact rfc1952MemberDecoder.toMemberDecoder
    vectorMember1 vectorMember2 vectorPayload1 vectorPayload2
    (rfc1952MemberDecoder.selfDelimiting vectorMember1 vectorPayload1 vectorMember2
      vectorMember1_valid)
    vectorMember2_valid).1

/-- Kernel-checked end-to-end 3-member gzip decode combining stored (`BTYPE = 00`), fixed Huffman
    (`BTYPE = 01`), and dynamic Huffman with `FHCRC` (`BTYPE = 10`) members. -/
theorem three_member_gzip_vector :
    decodeAllMembers rfc1952MemberDecoder.toMemberDecoder
      (vectorMember1 ++ vectorMember2 ++ vectorMember3) =
      some (vectorPayload1 ++ vectorPayload2 ++ vectorPayload3) := by
  have h := (rfc1952MemberDecoder_concat_exact
    [(vectorMember1, vectorPayload1),
     (vectorMember2, vectorPayload2),
     (vectorMember3, vectorPayload3)]
    (fun mp hm => by
      simp only [List.mem_cons, List.not_mem_nil, or_false] at hm
      rcases hm with rfl | rfl | rfl
      · exact vectorMember1_valid
      · exact vectorMember2_valid
      · exact vectorMember3_valid)).1
  simpa [List.append_assoc] using h

/-- Flipping 1 bit in the `FHCRC` field of `vectorMember3` causes rejection. -/
theorem vectorMember3_bad_fhcrc_rejected :
    rfc1952MemberDecoder.decodeOne (vectorMember3.set 10 145) = none := by
  decide +kernel

/-- Reserved `BTYPE = 11` block header (`BFINAL = 1, BTYPE = 11`) is rejected. -/
theorem dynamic_btype3_rejected :
    decodeDeflateBlockStep [7] 0 = none := by
  decide +kernel

/-- Dynamic block emitting repeat symbol `16` with no preceding code length is rejected. -/
theorem dynamic_rep16_start_rejected :
    decodeDeflateBlockStep [5, 0, 2, 36] 0 = none := by
  decide +kernel

/-- Dynamic block with an oversubscribed precode tree (`3` symbols of length `1`) is rejected. -/
theorem dynamic_oversubscribed_rejected :
    decodeDeflateBlockStep [5, 0, 146, 0] 0 = none := by
  decide +kernel

/-- Dynamic block with an incomplete precode tree (`1` symbol of length `1`) is rejected. -/
theorem dynamic_incomplete_rejected :
    decodeDeflateBlockStep [5, 0, 2, 0] 0 = none := by
  decide +kernel

end Upigz.BitDecoder

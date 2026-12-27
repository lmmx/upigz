import Zip.Spec.LZ77
import Upigz.BitPack
import Upigz.Speculative

/-!
# Split-lane token replay (`TokenCmd`), multi-sentinel `lit_run`, and exactness against `resolveLZ77`

Formalizes the 32-bit packed split-lane token format:
* Bit layout: `[31..23]` = `lit_run` (9 bits, `0..=510` inline, `511` = `litOnly` sentinel);
  for `matchCmd`, `[22..15]` = `len - 3` (8 bits), `[14..0]` = `dist - 1` (15 bits);
  for `litOnly`, `[22..0]` = `lit_run` (23 bits, max `0x7FFFFF`).
* Exact `packCmd`/`unpackCmd` bijection, using shared `Upigz.BitPack` lemmas.
* Multi-sentinel `flushLits` / `flushAllLits` correctness and boundary vectors.
* `replayTokens` unified with `replayTokensSym`, exact equivalence to `resolveLZ77`
  (reusing `Zip.Spec.LZ77`'s `resolveLZ77_append_eobFree`, `resolveLZ77_eobFree_eob`,
  `resolveLZ77_literals`), and naturality `replayTokensSym_map` derived directly from
  `Upigz.Speculative.resolve_map`.

All proofs use standard Lean axioms only, with zero `sorry`.
-/

namespace Upigz.TokenReplay

open Deflate.Spec
open Upigz.BitPack
open Upigz.Speculative

/-- Maximum inline literal count inside a `matchCmd` (9 bits minus sentinel `511`). -/
abbrev maxLitRun : Nat := 510

/-- Reserved 9-bit tag indicating a literal-only sentinel command (`0x1FF`). -/
abbrev litOnlyTag : Nat := 511

/-- Maximum literal count in a single `litOnly` command (23 bits). -/
abbrev maxLitOnly : Nat := 0x7FFFFF

/-- DEFLATE match length bounds. -/
abbrev minMatchLen : Nat := 3
abbrev maxMatchLen : Nat := 258

/-- DEFLATE back-reference distance bounds. -/
abbrev minDist : Nat := 1
abbrev maxDist : Nat := 32768

/-- Decoded split-lane token command. -/
inductive TokenCmd where
  | matchCmd (litRun len dist : Nat)
  | litOnly (litRun : Nat)
deriving DecidableEq, Repr, Inhabited

/-- Well-formedness predicate for a `TokenCmd` to fit in the 32-bit packed representation.
    Note: permits `.litOnly 0` although `flushLits`/`flushAllLits` never emit it. -/
def TokenCmd.valid : TokenCmd → Prop
  | .matchCmd litRun len dist =>
      litRun ≤ maxLitRun ∧ minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
      minDist ≤ dist ∧ dist ≤ maxDist
  | .litOnly litRun =>
      litRun ≤ maxLitOnly

/-- Canonical `TokenCmd`: valid AND excludes zero-length `.litOnly 0` sentinels. -/
def TokenCmd.canonical : TokenCmd → Prop
  | .matchCmd litRun len dist => (TokenCmd.matchCmd litRun len dist).valid
  | .litOnly litRun => 0 < litRun ∧ litRun ≤ maxLitOnly

theorem TokenCmd.canonical_implies_valid (c : TokenCmd) (h : c.canonical) : c.valid := by
  cases c with
  | matchCmd _ _ _ => exact h
  | litOnly _ => exact h.2

/-- Pack a valid `TokenCmd` into a 32-bit word (`none` if any field is out of range). -/
def packCmd : TokenCmd → Option UInt32
  | .matchCmd litRun len dist =>
      if litRun ≤ maxLitRun ∧ minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
         minDist ≤ dist ∧ dist ≤ maxDist then
        some (UInt32.ofNat ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1)))
      else
        none
  | .litOnly litRun =>
      if litRun ≤ maxLitOnly then
        some (UInt32.ofNat ((litOnlyTag <<< 23) ||| litRun))
      else
        none

/-- Unpack any 32-bit word into a `TokenCmd`. -/
def unpackCmd (w : UInt32) : TokenCmd :=
  let v := w.toNat
  let tag := v >>> 23
  if tag == litOnlyTag then
    .litOnly (v &&& maxLitOnly)
  else
    .matchCmd tag (((v >>> 15) &&& 0xFF) + 3) ((v &&& 0x7FFF) + 1)

/-- Express the 3-field match packing as two nested `pack2` operations. -/
private theorem pack_match_eq_nested (lr lm dm : Nat) :
    (lr <<< 23) ||| (lm <<< 15) ||| dm = (((lr <<< 8) ||| lm) <<< 15) ||| dm := by
  apply Nat.eq_of_testBit_eq; intro i
  simp only [Nat.testBit_or, Nat.testBit_shiftLeft]
  by_cases h15 : 15 ≤ i
  · by_cases h23 : 23 ≤ i
    · simp [h15, h23, show 8 ≤ i - 15 by omega, show i - 15 - 8 = i - 23 by omega]
    · simp [h15, h23, show ¬ 8 ≤ i - 15 by omega]
  · simp [h15, show ¬ 23 ≤ i by omega]

private theorem nat_pack_match_lt (lr lm dm : Nat)
    (hlr : lr < 2 ^ 9) (hlm : lm < 2 ^ 8) (hdm : dm < 2 ^ 15) :
    (lr <<< 23) ||| (lm <<< 15) ||| dm < 2 ^ 32 := by
  rw [pack_match_eq_nested]
  exact pack2_lt ((lr <<< 8) ||| lm) dm 17 15 (pack2_lt lr lm 9 8 hlr hlm) hdm

private theorem nat_pack_litOnly_lt (lr : Nat) (hlr : lr ≤ maxLitOnly) :
    (litOnlyTag <<< 23) ||| lr < 2 ^ 32 :=
  pack2_lt litOnlyTag lr 9 23 (by decide) (Nat.lt_of_le_of_lt hlr (by decide))

private theorem nat_pack_match_fields (lr lm dm : Nat)
    (hlm : lm < 2 ^ 8) (hdm : dm < 2 ^ 15) :
    let v := (lr <<< 23) ||| (lm <<< 15) ||| dm
    v >>> 23 = lr ∧ ((v >>> 15) &&& 0xFF) = lm ∧ (v &&& 0x7FFF) = dm := by
  dsimp only
  rw [pack_match_eq_nested]
  have hsh : ((((lr <<< 8) ||| lm) <<< 15) ||| dm) >>> 15 = (lr <<< 8) ||| lm :=
    pack2_shiftRight _ dm 15 hdm
  refine ⟨?_, ?_, ?_⟩
  · rw [show (23 : Nat) = 15 + 8 by rfl, Nat.shiftRight_add, hsh]
    exact pack2_shiftRight lr lm 8 hlm
  · rw [hsh]; exact pack2_and_mask lr lm 8 hlm
  · exact pack2_and_mask _ dm 15 hdm

/-- Round-trip theorem for packing and unpacking a valid `matchCmd`. -/
theorem unpackCmd_packCmd_match (litRun len dist : Nat)
    (hlr : litRun ≤ maxLitRun) (hlm1 : minMatchLen ≤ len) (hlm2 : len ≤ maxMatchLen)
    (hdm1 : minDist ≤ dist) (hdm2 : dist ≤ maxDist) :
    (packCmd (.matchCmd litRun len dist)).map unpackCmd = some (.matchCmd litRun len dist) := by
  have hcond : litRun ≤ maxLitRun ∧ minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧
      minDist ≤ dist ∧ dist ≤ maxDist := ⟨hlr, hlm1, hlm2, hdm1, hdm2⟩
  simp only [packCmd, ite_eq_left hcond, Option.map_some]
  congr 1
  have hlr' : litRun < 2 ^ 9 := Nat.lt_of_le_of_lt hlr (by decide)
  have hlm' : len - 3 < 2 ^ 8 := by dsimp [maxMatchLen] at hlm2; omega
  have hdm' : dist - 1 < 2 ^ 15 := by dsimp [maxDist] at hdm2; omega
  have hlt := nat_pack_match_lt litRun (len - 3) (dist - 1) hlr' hlm' hdm'
  have hf := nat_pack_match_fields litRun (len - 3) (dist - 1) hlm' hdm'
  have htoNat : (UInt32.ofNat ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1))).toNat
      = ((litRun <<< 23) ||| ((len - 3) <<< 15) ||| (dist - 1)) := by
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt hlt]
  have hne : (litRun == litOnlyTag) = false :=
    beq_eq_false_iff_ne.mpr (by dsimp [maxLitRun, litOnlyTag] at hlr ⊢; omega)
  simp only [unpackCmd, htoNat, hf.1, hf.2.1, hf.2.2, hne, Bool.false_eq_true, ↓reduceIte]
  rw [show len - 3 + 3 = len by dsimp [minMatchLen] at hlm1; omega,
      show dist - 1 + 1 = dist by dsimp [minDist] at hdm1; omega]

/-- Round-trip theorem for packing and unpacking a valid `litOnly` command. -/
theorem unpackCmd_packCmd_litOnly (litRun : Nat) (hlr : litRun ≤ maxLitOnly) :
    (packCmd (.litOnly litRun)).map unpackCmd = some (.litOnly litRun) := by
  simp only [packCmd, ite_eq_left hlr, Option.map_some]
  congr 1
  have hlr_lt : litRun < 2 ^ 23 := Nat.lt_of_le_of_lt hlr (by decide)
  have htoNat : (UInt32.ofNat ((litOnlyTag <<< 23) ||| litRun)).toNat
      = ((litOnlyTag <<< 23) ||| litRun) := by
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt (nat_pack_litOnly_lt litRun hlr)]
  have htag := pack2_shiftRight litOnlyTag litRun 23 hlr_lt
  have hlow := pack2_and_mask litOnlyTag litRun 23 hlr_lt
  simp only [unpackCmd, htoNat, htag, show maxLitOnly = 2 ^ 23 - 1 from rfl, hlow,
    beq_self_eq_true, ↓reduceIte]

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
        cases h; exact hmap
      · contradiction
  | litOnly lr =>
      simp only [packCmd] at h
      split at h
      · rename_i hc
        have hmap := unpackCmd_packCmd_litOnly lr hc
        simp only [packCmd, ite_eq_left hc, Option.map_some, Option.some.injEq] at hmap
        cases h; exact hmap
      · contradiction

/-- Converse round-trip: every 32-bit word `UInt32` unpacks to a valid `TokenCmd` that packs
    right back to the exact same 32-bit word. -/
theorem packCmd_unpackCmd (w : UInt32) : packCmd (unpackCmd w) = some w := by
  have hw : w.toNat < 2 ^ 32 := w.toNat_lt
  simp only [unpackCmd]
  by_cases htag : (w.toNat >>> 23) = litOnlyTag
  · simp only [htag, beq_self_eq_true, ↓reduceIte, packCmd]
    have hlow_lt : w.toNat &&& maxLitOnly < 2 ^ 23 := and_mask_lt w.toNat 23
    have hlow_le : (w.toNat &&& maxLitOnly) ≤ maxLitOnly := by
      dsimp [maxLitOnly] at hlow_lt ⊢; omega
    rw [ite_eq_left hlow_le]; congr 1
    apply UInt32.toNat_inj.mp
    rw [UInt32.toNat_ofNat', Nat.mod_eq_of_lt (nat_pack_litOnly_lt _ hlow_le), ← htag]
    exact pack2_reconstruct w.toNat 23
  · have hne : (w.toNat >>> 23 == litOnlyTag) = false := beq_eq_false_iff_ne.mpr htag
    rw [hne]
    simp only [Bool.false_eq_true, ↓reduceIte, packCmd]
    have hdiv_lt : w.toNat >>> 23 < 2 ^ 9 := by
      rw [Nat.shiftRight_eq_div_pow]
      exact Nat.div_lt_of_lt_mul (Nat.lt_of_lt_of_le hw (by decide))
    have hlm_lt : ((w.toNat >>> 15) &&& 0xFF) < 2 ^ 8 := and_mask_lt (w.toNat >>> 15) 8
    have hdm_lt : (w.toNat &&& 0x7FFF) < 2 ^ 15 := and_mask_lt w.toNat 15
    have hc : w.toNat >>> 23 ≤ maxLitRun ∧
        minMatchLen ≤ ((w.toNat >>> 15) &&& 0xFF) + 3 ∧
        ((w.toNat >>> 15) &&& 0xFF) + 3 ≤ maxMatchLen ∧
        minDist ≤ (w.toNat &&& 0x7FFF) + 1 ∧
        (w.toNat &&& 0x7FFF) + 1 ≤ maxDist := by
      dsimp [litOnlyTag, maxLitRun, minMatchLen, maxMatchLen, minDist, maxDist] at htag ⊢
      omega
    rw [ite_eq_left hc]; congr 1
    apply UInt32.toNat_inj.mp
    rw [show ((w.toNat >>> 15) &&& 0xFF) + 3 - 3 = (w.toNat >>> 15) &&& 0xFF by omega,
        show (w.toNat &&& 0x7FFF) + 1 - 1 = w.toNat &&& 0x7FFF by omega,
        UInt32.toNat_ofNat', Nat.mod_eq_of_lt (nat_pack_match_lt _ _ _ hdiv_lt hlm_lt hdm_lt),
        pack_match_eq_nested]
    have hhi : (w.toNat >>> 23 <<< 8) ||| ((w.toNat >>> 15) &&& 0xFF) = w.toNat >>> 15 := by
      rw [show (23 : Nat) = 15 + 8 by rfl, Nat.shiftRight_add]
      exact pack2_reconstruct (w.toNat >>> 15) 8
    rw [hhi]
    exact pack2_reconstruct w.toNat 15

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
  | cons _ _ ih => simp only [List.cons_append, totalLitNeed, ih]; omega

/-- Exact mirror of `tokens.rs::flush_lits`. -/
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
  have : 0 < min (n + 1) maxLitOnly := by dsimp [maxLitOnly]; omega
  omega

/-- Combined specification for `flushLits`: literal count conservation, remainder bound,
    command canonicality (which implies validity), and `litOnly`-only emission. -/
private theorem flushLits_spec_full (n : Nat) :
    let (cmds, rem) := flushLits n
    totalLitNeed cmds + rem = n ∧
    rem ≤ maxLitRun ∧
    (∀ c ∈ cmds, c.canonical) ∧
    (∀ c ∈ cmds, ∃ k, c = .litOnly k) := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
      cases n with
      | zero => simp [flushLits, totalLitNeed, maxLitRun]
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
            refine ⟨by omega, hsub.2.1, ?_, ?_⟩
            · intro c hc
              rcases List.mem_cons.mp hc with rfl | hmem
              · exact ⟨hchunk_pos, hchunk_cap⟩
              · exact hsub.2.2.1 c hmem
            · intro c hc
              rcases List.mem_cons.mp hc with rfl | hmem
              · exact ⟨chunk, rfl⟩
              · exact hsub.2.2.2 c hmem

/-- `flushLits` emits only canonical commands (valid and excluding `.litOnly 0`). -/
theorem flushLits_canonical (n : Nat) :
    ∀ c ∈ (flushLits n).1, c.canonical :=
  (flushLits_spec_full n).2.2.1

/-- `flushLits` preserves the total literal count, leaves `rem ≤ 510`, and emits only valid cmds. -/
theorem flushLits_spec (n : Nat) :
    let (cmds, rem) := flushLits n
    totalLitNeed cmds + rem = n ∧ rem ≤ maxLitRun ∧ ∀ c ∈ cmds, c.valid := by
  have h := flushLits_spec_full n
  exact ⟨h.1, h.2.1, fun c hc => TokenCmd.canonical_implies_valid c (h.2.2.1 c hc)⟩

private theorem flushLits_all_litOnly (n : Nat) :
    ∀ c ∈ (flushLits n).1, ∃ k, c = .litOnly k :=
  (flushLits_spec_full n).2.2.2

/-- Flush all remaining literals (including `1..=510`) at EOB / end-of-stream. -/
def flushAllLits (n : Nat) : List TokenCmd :=
  let (cmds, rem) := flushLits n
  if rem == 0 then cmds else cmds ++ [.litOnly rem]

theorem flushAllLits_canonical (n : Nat) :
    ∀ c ∈ flushAllLits n, c.canonical := by
  have h := flushLits_spec_full n
  simp only [flushAllLits]
  rcases hfl : flushLits n with ⟨cmds, rem⟩
  rw [hfl] at h; dsimp only at h
  by_cases hrem : rem = 0
  · subst hrem; simp only [beq_self_eq_true, ↓reduceIte]; exact h.2.2.1
  · rw [beq_eq_false_iff_ne.mpr hrem]; simp only [Bool.false_eq_true, ↓reduceIte]
    intro c hc
    rcases List.mem_append.mp hc with h1 | h2
    · exact h.2.2.1 c h1
    · simp only [List.mem_singleton] at h2; subst h2
      dsimp [TokenCmd.canonical, maxLitRun, maxLitOnly] at *; omega

theorem flushAllLits_spec (n : Nat) :
    totalLitNeed (flushAllLits n) = n ∧ ∀ c ∈ flushAllLits n, c.valid := by
  have h := flushLits_spec n
  have hcan := flushAllLits_canonical n
  refine ⟨?_, fun c hc => TokenCmd.canonical_implies_valid c (hcan c hc)⟩
  simp only [flushAllLits]
  rcases hfl : flushLits n with ⟨cmds, rem⟩
  rw [hfl] at h; dsimp only at h
  by_cases hrem : rem = 0
  · subst hrem; simp only [beq_self_eq_true, ↓reduceIte]; omega
  · rw [beq_eq_false_iff_ne.mpr hrem]; simp only [Bool.false_eq_true, ↓reduceIte]
    rw [totalLitNeed_append]; simp [totalLitNeed, TokenCmd.litCount]; omega

private theorem flushLits_le_510 (n : Nat) (h1 : 0 < n) (h2 : n ≤ maxLitRun) :
    flushLits n = ([], n) := by
  cases n with | zero => omega | succ _ => unfold flushLits; simp [h2]

private theorem flushLits_single_sentinel (n : Nat) (h1 : maxLitRun < n) (h2 : n ≤ maxLitOnly) :
    flushLits n = ([.litOnly n], 0) := by
  cases n with
  | zero => dsimp [maxLitRun] at h1; omega
  | succ m =>
      unfold flushLits
      have hnot : ¬ (m + 1 ≤ maxLitRun) := by omega
      simp only [hnot, ↓reduceIte, Nat.min_eq_left h2, Nat.sub_self, flushLits]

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
  have h2 : min (maxLitOnly + 1) maxLitOnly = maxLitOnly := by decide
  simp only [h1, ↓reduceIte, h2, Nat.add_sub_cancel_left]
  exact congrArg (fun p => (TokenCmd.litOnly maxLitOnly :: p.1, p.2))
    (flushLits_le_510 1 (by decide) (by decide))

/-! ## Encoding `List LZ77Symbol` ↔ `(lits, cmds)` and exact replay -/

/-- Auxiliary encoder carrying pending literals (`pending` in forward order). -/
def encodeSymbolsAux (pending : List UInt8) : List LZ77Symbol → List UInt8 × List TokenCmd
  | [] => (pending, flushAllLits pending.length)
  | .endOfBlock :: _ => (pending, flushAllLits pending.length)
  | .literal b :: rest => encodeSymbolsAux (pending ++ [b]) rest
  | .reference len dist :: rest =>
      let (flushed, rem) := flushLits pending.length
      let (rlits, rcmds) := encodeSymbolsAux [] rest
      (pending ++ rlits, flushed ++ [.matchCmd rem len dist] ++ rcmds)

/-- Encode a `List LZ77Symbol` into the split-lane token format `(lits, cmds)`. -/
def encodeSymbols (syms : List LZ77Symbol) : List UInt8 × List TokenCmd :=
  encodeSymbolsAux [] syms

/-- Generic symbol decoder from `(lits, cmds)` to `List (Sym α)`, returning `none` on short `lits`.
    Note: excess trailing bytes in `lits` are ignored (matches the 8-byte zero-padding convention). -/
def decodeCmdsSym {α : Type} : List α → List TokenCmd → Option (List (Sym α))
  | _, [] => some []
  | lits, .litOnly k :: rest =>
      if lits.length < k then none
      else (decodeCmdsSym (lits.drop k) rest).map fun syms =>
        (lits.take k).map Sym.literal ++ syms
  | lits, .matchCmd k len dist :: rest =>
      if lits.length < k then none
      else (decodeCmdsSym (lits.drop k) rest).map fun syms =>
        (lits.take k).map Sym.literal ++ [.reference len dist] ++ syms

/-- Decode `(lits, cmds)` back into `List LZ77Symbol`, returning `none` on short `lits`. -/
def decodeCmds : List UInt8 → List TokenCmd → Option (List LZ77Symbol)
  | _, [] => some []
  | lits, .litOnly k :: rest =>
      if lits.length < k then none
      else (decodeCmds (lits.drop k) rest).map fun syms =>
        (lits.take k).map LZ77Symbol.literal ++ syms
  | lits, .matchCmd k len dist :: rest =>
      if lits.length < k then none
      else (decodeCmds (lits.drop k) rest).map fun syms =>
        (lits.take k).map LZ77Symbol.literal ++ [.reference len dist] ++ syms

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

/-- Direct split-lane token replay on a byte accumulator `acc` (unified with `replayTokensSym`). -/
def replayTokens : List UInt8 → List TokenCmd → List UInt8 → Option (List UInt8) :=
  replayTokensSym

private theorem resolve_append_literals {α : Type} [Inhabited α]
    (bs : List α) (rest : List (Sym α)) (acc : List α) :
    resolve (bs.map Sym.literal ++ rest) acc = resolve rest (acc ++ bs) := by
  induction bs generalizing acc with
  | nil => simp
  | cons b bs ih =>
      simp only [List.map_cons, List.cons_append, resolve]
      rw [ih (acc ++ [b])]; simp [List.append_assoc]

/-- Reuses vendored `Zip.Spec.LZ77` (`resolveLZ77_append_eobFree`, `resolveLZ77_eobFree_eob`,
    `resolveLZ77_literals`) directly rather than repeating induction. -/
private theorem resolveLZ77_append_literals (bs : List UInt8) (rest : List LZ77Symbol)
    (acc : List UInt8) :
    resolveLZ77 (bs.map LZ77Symbol.literal ++ rest) acc = resolveLZ77 rest (acc ++ bs) := by
  have heob : ∀ s ∈ bs.map LZ77Symbol.literal, s ≠ .endOfBlock := by
    intro s hs; obtain ⟨_, _, rfl⟩ := List.mem_map.mp hs; simp
  rw [resolveLZ77_append_eobFree _ _ _ heob,
      ← resolveLZ77_eobFree_eob _ _ heob,
      resolveLZ77_literals]
  rfl

private theorem decodeCmdsSym_ofLZ77 :
    ∀ (lits : List UInt8) (cmds : List TokenCmd),
      decodeCmdsSym lits cmds = (decodeCmds lits cmds).map (List.map ofLZ77)
  | _, [] => rfl
  | lits, .litOnly k :: rest => by
      simp only [decodeCmdsSym, decodeCmds]
      split
      · rfl
      · rw [decodeCmdsSym_ofLZ77 (lits.drop k) rest]
        cases decodeCmds (lits.drop k) rest with
        | none => rfl
        | some syms => simp [List.map_map, Function.comp_def, ofLZ77]
  | lits, .matchCmd k len dist :: rest => by
      simp only [decodeCmdsSym, decodeCmds]
      split
      · rfl
      · rw [decodeCmdsSym_ofLZ77 (lits.drop k) rest]
        cases decodeCmds (lits.drop k) rest with
        | none => rfl
        | some syms => simp [List.map_map, Function.comp_def, ofLZ77]

private theorem decodeCmdsSym_map {α β : Type} (f : α → β) :
    ∀ (lits : List α) (cmds : List TokenCmd),
      decodeCmdsSym (lits.map f) cmds = (decodeCmdsSym lits cmds).map (List.map (Sym.map f))
  | _, [] => rfl
  | lits, .litOnly k :: rest => by
      simp only [decodeCmdsSym, List.length_map]
      split
      · rfl
      · rw [← List.map_drop, decodeCmdsSym_map f (lits.drop k) rest]
        cases decodeCmdsSym (lits.drop k) rest with
        | none => rfl
        | some syms => simp [List.map_take, List.map_map, Function.comp_def, Sym.map]
  | lits, .matchCmd k len dist :: rest => by
      simp only [decodeCmdsSym, List.length_map]
      split
      · rfl
      · rw [← List.map_drop, decodeCmdsSym_map f (lits.drop k) rest]
        cases decodeCmdsSym (lits.drop k) rest with
        | none => rfl
        | some syms => simp [List.map_take, List.map_map, Function.comp_def, Sym.map]

private theorem replayTokensSym_eq_resolve {α : Type} [Inhabited α] :
    ∀ (lits : List α) (cmds : List TokenCmd) (acc : List α),
      replayTokensSym lits cmds acc = (decodeCmdsSym lits cmds).bind (fun syms => resolve syms acc)
  | _, [], acc => by simp [replayTokensSym, decodeCmdsSym, resolve]
  | lits, .litOnly k :: rest, acc => by
      simp only [replayTokensSym, decodeCmdsSym]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte, replayTokensSym_eq_resolve (lits.drop k) rest]
        cases decodeCmdsSym (lits.drop k) rest with
        | none => simp
        | some syms =>
            simp only [Option.map_some, Option.bind_some]
            rw [resolve_append_literals]
  | lits, .matchCmd k len dist :: rest, acc => by
      simp only [replayTokensSym, decodeCmdsSym]
      by_cases hlt : lits.length < k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        by_cases hdist : (dist == 0 || dist > (acc ++ lits.take k).length) = true
        · simp only [hdist, ↓reduceIte]
          cases decodeCmdsSym (lits.drop k) rest with
          | none => simp
          | some syms =>
              simp only [Option.map_some, Option.bind_some, List.append_assoc, List.singleton_append]
              rw [resolve_append_literals]
              simp only [resolve, hdist, ↓reduceIte]
        · simp only [hdist, Bool.false_eq_true, ↓reduceIte,
            replayTokensSym_eq_resolve (lits.drop k) rest]
          cases decodeCmdsSym (lits.drop k) rest with
          | none => simp
          | some syms =>
              simp only [Option.map_some, Option.bind_some, List.append_assoc, List.singleton_append]
              rw [resolve_append_literals, resolve_reference_valid len dist syms (acc ++ lits.take k)
                (by rw [ref_invalid_iff] at hdist; exact fun h => hdist (Or.inl h))
                (by rw [ref_invalid_iff] at hdist; omega), List.append_assoc]

/-- **Core Replay Equivalence Theorem (unconditional).** -/
theorem replayTokens_eq_resolveLZ77 (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8) :
    replayTokens lits cmds acc = (decodeCmds lits cmds).bind (fun syms => resolveLZ77 syms acc) := by
  change replayTokensSym lits cmds acc = _
  rw [replayTokensSym_eq_resolve, decodeCmdsSym_ofLZ77]
  cases decodeCmds lits cmds with
  | none => rfl
  | some syms => simp [resolve_byte]

/-- **Short-literals truncation rejection.** -/
theorem replayTokens_short_lits_none (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8)
    (hshort : lits.length < totalLitNeed cmds) :
    replayTokens lits cmds acc = none := by
  change replayTokensSym lits cmds acc = none
  induction cmds generalizing lits acc with
  | nil => simp [totalLitNeed] at hshort
  | cons c rest ih =>
      simp only [totalLitNeed] at hshort
      cases c with
      | litOnly k =>
          simp only [replayTokensSym, TokenCmd.litCount] at hshort ⊢
          by_cases hlt : lits.length < k
          · simp [hlt]
          · simp only [hlt, ↓reduceIte]
            exact ih (lits.drop k) (acc ++ lits.take k) (by rw [List.length_drop]; omega)
      | matchCmd k len dist =>
          simp only [replayTokensSym, TokenCmd.litCount] at hshort ⊢
          by_cases hlt : lits.length < k
          · simp [hlt]
          · simp only [hlt, ↓reduceIte]
            split
            · rfl
            · exact ih (lits.drop k) _ (by rw [List.length_drop]; omega)

private theorem take_append_drop_take {α : Type} (l : List α) (k m : Nat) :
    l.take k ++ (l.drop k).take m = l.take (k + m) := by
  have h1 := (List.take_append_drop k (l.take (k + m))).symm
  rw [List.take_take, Nat.min_eq_left (Nat.le_add_right k m), List.drop_take] at h1
  simpa [show k + m - k = m by omega] using h1.symm

private theorem replayTokens_litOnly_append (lits restLits : List UInt8)
    (cmds : List TokenCmd) (tail : List TokenCmd) (acc : List UInt8)
    (hlen : totalLitNeed cmds ≤ lits.length)
    (honly : ∀ c ∈ cmds, ∃ k, c = .litOnly k) :
    replayTokens (lits ++ restLits) (cmds ++ tail) acc =
      replayTokens (lits.drop (totalLitNeed cmds) ++ restLits) tail
        (acc ++ lits.take (totalLitNeed cmds)) := by
  change replayTokensSym (lits ++ restLits) (cmds ++ tail) acc =
    replayTokensSym (lits.drop (totalLitNeed cmds) ++ restLits) tail
      (acc ++ lits.take (totalLitNeed cmds))
  induction cmds generalizing lits acc with
  | nil => simp [totalLitNeed]
  | cons c cs ih =>
      obtain ⟨k, rfl⟩ := honly c List.mem_cons_self
      simp only [totalLitNeed, TokenCmd.litCount] at hlen ⊢
      have hnotlt : ¬ (lits ++ restLits).length < k := by rw [List.length_append]; omega
      simp only [List.cons_append, replayTokensSym, hnotlt, ↓reduceIte]
      rw [List.drop_append_of_le_length (by omega),
          List.take_append_of_le_length (by omega),
          ih (lits.drop k) (acc ++ lits.take k) (by rw [List.length_drop]; omega)
            (fun c' hc' => honly c' (List.mem_cons_of_mem _ hc'))]
      rw [List.drop_drop, List.append_assoc, take_append_drop_take]

private theorem replayTokens_flushAllLits (pending acc : List UInt8) :
    replayTokens pending (flushAllLits pending.length) acc = some (acc ++ pending) := by
  have hspec := flushAllLits_spec pending.length
  have honly : ∀ c ∈ flushAllLits pending.length, ∃ k, c = .litOnly k := by
    intro c hc
    simp only [flushAllLits] at hc
    rcases hfl : flushLits pending.length with ⟨fl, rem⟩
    have hfl_only := flushLits_all_litOnly pending.length
    rw [hfl] at hc hfl_only; dsimp only at hfl_only
    by_cases hrem : rem = 0
    · subst hrem; simp at hc; exact hfl_only c hc
    · rw [beq_eq_false_iff_ne.mpr hrem] at hc
      simp only [Bool.false_eq_true, ↓reduceIte, List.mem_append, List.mem_singleton] at hc
      exact hc.elim (hfl_only c) (fun h => ⟨rem, h⟩)
  have h := replayTokens_litOnly_append pending [] (flushAllLits pending.length) [] acc
    (by omega) honly
  simpa [hspec.1, replayTokens, replayTokensSym] using h

private theorem replayTokens_encodeSymbolsAux (pending : List UInt8) (syms : List LZ77Symbol)
    (acc : List UInt8) :
    let (lits, cmds) := encodeSymbolsAux pending syms
    replayTokens lits cmds acc = resolveLZ77 syms (acc ++ pending) := by
  induction syms generalizing pending acc with
  | nil => exact replayTokens_flushAllLits pending acc
  | cons s rest ih =>
      cases s with
      | endOfBlock => exact replayTokens_flushAllLits pending acc
      | literal b =>
          simp only [encodeSymbolsAux, resolveLZ77]
          simpa [List.append_assoc] using ih (pending ++ [b]) acc
      | reference len dist =>
          simp only [encodeSymbolsAux]
          rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
          rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
          have hspec := flushLits_spec pending.length
          have honly := flushLits_all_litOnly pending.length
          rw [hfl] at hspec honly; dsimp only at hspec honly
          have hpre := replayTokens_litOnly_append pending rlits flushed
            (.matchCmd rem len dist :: rcmds) acc (by omega) honly
          rw [show (flushed, rem).1 ++ [TokenCmd.matchCmd (flushed, rem).2 len dist] ++ (rlits, rcmds).2
                = flushed ++ (.matchCmd rem len dist :: rcmds) from by simp]
          change replayTokens (pending ++ rlits) (flushed ++ (.matchCmd rem len dist :: rcmds)) acc = _
          rw [hpre]
          have hrem_eq : (pending.drop (totalLitNeed flushed)).length = rem := by
            rw [List.length_drop]; omega
          have hnotlt : ¬ (pending.drop (totalLitNeed flushed) ++ rlits).length < rem := by
            rw [List.length_append, hrem_eq]; omega
          change replayTokensSym _ _ _ = _
          simp only [replayTokensSym, hnotlt, ↓reduceIte]
          rw [List.drop_append_of_le_length (Nat.le_of_eq hrem_eq.symm),
              List.take_append_of_le_length (Nat.le_of_eq hrem_eq.symm),
              List.drop_drop, hspec.1, List.drop_length, List.nil_append,
              show (pending.drop (totalLitNeed flushed)).take rem = pending.drop (totalLitNeed flushed)
                from List.take_of_length_le (Nat.le_of_eq hrem_eq),
              List.append_assoc acc, List.take_append_drop]
          simp only [resolveLZ77]
          split
          · rfl
          · have ih' := ih [] (acc ++ pending ++
              List.ofFn fun (i : Fin len) =>
                (acc ++ pending)[(acc ++ pending).length - dist + i.val % dist]!)
            rw [henc] at ih'
            simpa [replayTokens] using ih'

/-- **Round-Trip Soundness Theorem.** -/
theorem replayTokens_encodeSymbols (syms : List LZ77Symbol) (W : List UInt8) :
    let (lits, cmds) := encodeSymbols syms
    replayTokens lits cmds W = resolveLZ77 syms W := by
  simpa [encodeSymbols] using replayTokens_encodeSymbolsAux [] syms W

/-- Every command emitted by `encodeSymbols` is canonical (valid and excludes `.litOnly 0`)
    whenever all input references satisfy DEFLATE bounds (`3 ≤ len ≤ 258`, `1 ≤ dist ≤ 32768`). -/
theorem encodeSymbols_canonical_cmds (syms : List LZ77Symbol)
    (hrefs : ∀ len dist, .reference len dist ∈ syms →
      minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧ minDist ≤ dist ∧ dist ≤ maxDist) :
    ∀ c ∈ (encodeSymbols syms).2, c.canonical := by
  have aux : ∀ (pending : List UInt8) (ss : List LZ77Symbol),
      (∀ len dist, .reference len dist ∈ ss →
        minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧ minDist ≤ dist ∧ dist ≤ maxDist) →
      ∀ c ∈ (encodeSymbolsAux pending ss).2, c.canonical := by
    intro pending ss
    induction ss generalizing pending with
    | nil => intro _; exact flushAllLits_canonical pending.length
    | cons s rest ih =>
        intro hr
        cases s with
        | endOfBlock => exact flushAllLits_canonical pending.length
        | literal b => exact ih (pending ++ [b]) (fun l d hm => hr l d (List.mem_cons_of_mem _ hm))
        | reference len dist =>
            simp only [encodeSymbolsAux]
            rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
            rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
            have hspec := flushLits_spec pending.length
            have hcan := flushLits_canonical pending.length
            rw [hfl] at hspec hcan; dsimp only at hspec hcan
            have htail := ih [] (fun l d hm => hr l d (List.mem_cons_of_mem _ hm))
            rw [henc] at htail; dsimp only at htail
            intro c hc
            simp only [List.mem_append, List.mem_singleton] at hc
            rcases hc with (h1 | rfl) | h2
            · exact hcan c h1
            · exact ⟨hspec.2.1, hr len dist List.mem_cons_self⟩
            · exact htail c h2
  exact aux [] syms hrefs

/-- Every command emitted by `encodeSymbols` is valid (fits in 32 bits) whenever all input
    references satisfy DEFLATE bounds (`3 ≤ len ≤ 258`, `1 ≤ dist ≤ 32768`). -/
theorem encodeSymbols_valid_cmds (syms : List LZ77Symbol)
    (hrefs : ∀ len dist, .reference len dist ∈ syms →
      minMatchLen ≤ len ∧ len ≤ maxMatchLen ∧ minDist ≤ dist ∧ dist ≤ maxDist) :
    ∀ c ∈ (encodeSymbols syms).2, c.valid :=
  fun c hc => TokenCmd.canonical_implies_valid c (encodeSymbols_canonical_cmds syms hrefs c hc)

/-- A zero-length `.litOnly 0` sentinel command is a semantic no-op during replay. -/
theorem replayTokens_litOnly_zero_noop {α : Type} [Inhabited α]
    (lits : List α) (rest : List TokenCmd) (acc : List α) :
    replayTokensSym lits (.litOnly 0 :: rest) acc = replayTokensSym lits rest acc := by
  simp [replayTokensSym]

/-- Speculative replay commutes with any substitution function `f` (naturality),
    derived directly from `Upigz.Speculative.resolve_map` and `decodeCmdsSym_map`. -/
theorem replayTokensSym_map {α β : Type} [Inhabited α] [Inhabited β] (f : α → β)
    (lits : List α) (cmds : List TokenCmd) (acc : List α) :
    (replayTokensSym lits cmds acc).map (List.map f)
      = replayTokensSym (lits.map f) cmds (acc.map f) := by
  rw [replayTokensSym_eq_resolve, replayTokensSym_eq_resolve, decodeCmdsSym_map]
  cases decodeCmdsSym lits cmds with
  | none => rfl
  | some syms => exact resolve_map f syms acc

/-! ## Exact literal consumption and trailing-padding invariance -/

/-- `encodeSymbols` consumes every literal byte in its output lane with zero slack. -/
theorem encodeSymbols_exact_litNeed (syms : List LZ77Symbol) :
    let (lits, cmds) := encodeSymbols syms
    totalLitNeed cmds = lits.length := by
  have aux : ∀ (pending : List UInt8) (ss : List LZ77Symbol),
      let (lits, cmds) := encodeSymbolsAux pending ss
      totalLitNeed cmds = lits.length := by
    intro pending ss
    induction ss generalizing pending with
    | nil => exact (flushAllLits_spec pending.length).1
    | cons s rest ih =>
        cases s with
        | endOfBlock => exact (flushAllLits_spec pending.length).1
        | literal b => exact ih (pending ++ [b])
        | reference len dist =>
            simp only [encodeSymbolsAux]
            rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
            rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
            have hspec := flushLits_spec pending.length
            rw [hfl] at hspec; dsimp only at hspec
            have htail := ih []
            rw [henc] at htail; dsimp only at htail
            simp only [totalLitNeed_append, totalLitNeed, TokenCmd.litCount, List.length_append]
            omega
  exact aux [] syms

/-- Trailing bytes beyond `totalLitNeed cmds` do not affect `decodeCmdsSym`. -/
theorem decodeCmdsSym_append_pad {α : Type} (lits pad : List α) (cmds : List TokenCmd)
    (h : totalLitNeed cmds ≤ lits.length) :
    decodeCmdsSym (lits ++ pad) cmds = decodeCmdsSym lits cmds := by
  induction cmds generalizing lits with
  | nil => rfl
  | cons c rest ih =>
      cases c with
      | litOnly k =>
          simp only [totalLitNeed, TokenCmd.litCount] at h
          have hnot1 : ¬ (lits ++ pad).length < k := by rw [List.length_append]; omega
          have hnot2 : ¬ lits.length < k := by omega
          simp only [decodeCmdsSym, hnot1, hnot2, ↓reduceIte]
          rw [List.drop_append_of_le_length (by omega),
              List.take_append_of_le_length (by omega),
              ih (lits.drop k) (by rw [List.length_drop]; omega)]
      | matchCmd k len dist =>
          simp only [totalLitNeed, TokenCmd.litCount] at h
          have hnot1 : ¬ (lits ++ pad).length < k := by rw [List.length_append]; omega
          have hnot2 : ¬ lits.length < k := by omega
          simp only [decodeCmdsSym, hnot1, hnot2, ↓reduceIte]
          rw [List.drop_append_of_le_length (by omega),
              List.take_append_of_le_length (by omega),
              ih (lits.drop k) (by rw [List.length_drop]; omega)]

/-- Trailing bytes beyond `totalLitNeed cmds` do not affect `replayTokensSym`. -/
theorem replayTokensSym_append_pad {α : Type} [Inhabited α]
    (lits pad : List α) (cmds : List TokenCmd) (acc : List α)
    (h : totalLitNeed cmds ≤ lits.length) :
    replayTokensSym (lits ++ pad) cmds acc = replayTokensSym lits cmds acc := by
  rw [replayTokensSym_eq_resolve, replayTokensSym_eq_resolve, decodeCmdsSym_append_pad lits pad cmds h]

/-- Appending the 8-byte zero-padding trailer does not affect `replayTokens`. -/
theorem replayTokens_zero_pad_invariance (lits : List UInt8) (cmds : List TokenCmd)
    (acc : List UInt8) (h : totalLitNeed cmds ≤ lits.length) :
    replayTokens (lits ++ List.replicate 8 0) cmds acc = replayTokens lits cmds acc :=
  replayTokensSym_append_pad lits (List.replicate 8 0) cmds acc h

/-- `decodeCmdsSym` succeeds if and only if enough literals are available. -/
theorem decodeCmdsSym_isSome_iff {α : Type} (lits : List α) (cmds : List TokenCmd) :
    (decodeCmdsSym lits cmds).isSome ↔ totalLitNeed cmds ≤ lits.length := by
  induction cmds generalizing lits with
  | nil => simp [decodeCmdsSym, totalLitNeed]
  | cons c rest ih =>
      cases c with
      | litOnly k =>
          simp only [decodeCmdsSym, totalLitNeed, TokenCmd.litCount]
          by_cases hlt : lits.length < k
          · simp only [hlt, ↓reduceIte, Option.isSome_none, Bool.false_eq_true, false_iff]
            omega
          · simp only [hlt, ↓reduceIte, Option.isSome_map]
            rw [ih (lits.drop k), List.length_drop]
            omega
      | matchCmd k len dist =>
          simp only [decodeCmdsSym, totalLitNeed, TokenCmd.litCount]
          by_cases hlt : lits.length < k
          · simp only [hlt, ↓reduceIte, Option.isSome_none, Bool.false_eq_true, false_iff]
            omega
          · simp only [hlt, ↓reduceIte, Option.isSome_map]
            rw [ih (lits.drop k), List.length_drop]
            omega

/-- Short-literals truncation causes `decodeCmdsSym` to return `none`. -/
theorem decodeCmdsSym_short_lits_none {α : Type} (lits : List α) (cmds : List TokenCmd)
    (hshort : lits.length < totalLitNeed cmds) :
    decodeCmdsSym lits cmds = none := by
  cases hdec : decodeCmdsSym lits cmds with
  | none => rfl
  | some _ =>
      have hle := (decodeCmdsSym_isSome_iff lits cmds).mp (by simp [hdec])
      omega

/-- Prefix of an LZ77 symbol stream strictly before the first `.endOfBlock`. -/
def takeBeforeEob : List LZ77Symbol → List LZ77Symbol
  | [] => []
  | .endOfBlock :: _ => []
  | s :: rest => s :: takeBeforeEob rest

/-- Strict decoder that requires `lits.length = totalLitNeed cmds` (rejecting trailing bytes). -/
def decodeCmdsExact (lits : List UInt8) (cmds : List TokenCmd) : Option (List LZ77Symbol) :=
  if lits.length == totalLitNeed cmds then decodeCmds lits cmds else none

/-- Strict replay that requires `lits.length = totalLitNeed cmds` (rejecting trailing bytes). -/
def replayTokensExact (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8) :
    Option (List UInt8) :=
  if lits.length == totalLitNeed cmds then replayTokens lits cmds acc else none

private theorem decodeCmds_litOnly_append (lits restLits : List UInt8)
    (cmds tail : List TokenCmd)
    (hlen : totalLitNeed cmds ≤ lits.length)
    (honly : ∀ c ∈ cmds, ∃ k, c = .litOnly k) :
    decodeCmds (lits ++ restLits) (cmds ++ tail) =
      (decodeCmds (lits.drop (totalLitNeed cmds) ++ restLits) tail).map fun syms =>
        (lits.take (totalLitNeed cmds)).map LZ77Symbol.literal ++ syms := by
  induction cmds generalizing lits with
  | nil => simp [totalLitNeed]
  | cons c cs ih =>
      obtain ⟨k, rfl⟩ := honly c List.mem_cons_self
      simp only [totalLitNeed, TokenCmd.litCount] at hlen ⊢
      have hnotlt : ¬ (lits ++ restLits).length < k := by rw [List.length_append]; omega
      simp only [List.cons_append, decodeCmds, hnotlt, ↓reduceIte]
      rw [List.drop_append_of_le_length (by omega),
          List.take_append_of_le_length (by omega),
          ih (lits.drop k) (by rw [List.length_drop]; omega)
            (fun c' hc' => honly c' (List.mem_cons_of_mem _ hc')),
          List.drop_drop]
      cases decodeCmds (lits.drop (k + totalLitNeed cs) ++ restLits) tail with
      | none => rfl
      | some syms =>
          simp only [Option.map_some, ← List.append_assoc,
            ← List.map_append, take_append_drop_take]

private theorem decodeCmds_flushAllLits (pending : List UInt8) :
    decodeCmds pending (flushAllLits pending.length) = some (pending.map LZ77Symbol.literal) := by
  have hspec := flushAllLits_spec pending.length
  have honly : ∀ c ∈ flushAllLits pending.length, ∃ k, c = .litOnly k := by
    intro c hc
    simp only [flushAllLits] at hc
    rcases hfl : flushLits pending.length with ⟨fl, rem⟩
    have hfl_only := flushLits_all_litOnly pending.length
    rw [hfl] at hc hfl_only; dsimp only at hfl_only
    by_cases hrem : rem = 0
    · subst hrem; simp at hc; exact hfl_only c hc
    · rw [beq_eq_false_iff_ne.mpr hrem] at hc
      simp only [Bool.false_eq_true, ↓reduceIte, List.mem_append, List.mem_singleton] at hc
      exact hc.elim (hfl_only c) (fun h => ⟨rem, h⟩)
  have h := decodeCmds_litOnly_append pending [] (flushAllLits pending.length) [] (by omega) honly
  simpa [hspec.1, decodeCmds] using h

private theorem decodeCmds_encodeSymbolsAux (pending : List UInt8) (syms : List LZ77Symbol) :
    let (lits, cmds) := encodeSymbolsAux pending syms
    decodeCmds lits cmds = some (pending.map LZ77Symbol.literal ++ takeBeforeEob syms) := by
  induction syms generalizing pending with
  | nil => simpa [encodeSymbolsAux, takeBeforeEob] using decodeCmds_flushAllLits pending
  | cons s rest ih =>
      cases s with
      | endOfBlock => simpa [encodeSymbolsAux, takeBeforeEob] using decodeCmds_flushAllLits pending
      | literal b =>
          simp only [encodeSymbolsAux, takeBeforeEob]
          simpa [List.append_assoc] using ih (pending ++ [b])
      | reference len dist =>
          simp only [encodeSymbolsAux, takeBeforeEob]
          rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
          rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
          have hspec := flushLits_spec pending.length
          have honly := flushLits_all_litOnly pending.length
          rw [hfl] at hspec honly; dsimp only at hspec honly
          rw [show flushed ++ [TokenCmd.matchCmd rem len dist] ++ rcmds
                = flushed ++ (.matchCmd rem len dist :: rcmds) from by simp]
          rw [decodeCmds_litOnly_append pending rlits flushed (.matchCmd rem len dist :: rcmds)
                (by omega) honly]
          have hrem_eq : (pending.drop (totalLitNeed flushed)).length = rem := by
            rw [List.length_drop]; omega
          have hnotlt : ¬ (pending.drop (totalLitNeed flushed) ++ rlits).length < rem := by
            rw [List.length_append, hrem_eq]; omega
          simp only [decodeCmds, hnotlt, ↓reduceIte]
          rw [List.drop_append_of_le_length (Nat.le_of_eq hrem_eq.symm),
              List.take_append_of_le_length (Nat.le_of_eq hrem_eq.symm),
              List.drop_drop, hspec.1, List.drop_length, List.nil_append,
              show (pending.drop (totalLitNeed flushed)).take rem = pending.drop (totalLitNeed flushed)
                from List.take_of_length_le (Nat.le_of_eq hrem_eq)]
          have ih' := ih []
          rw [henc] at ih'
          dsimp only at ih'
          simp only [List.map_nil, List.nil_append] at ih'
          rw [ih']
          simp only [Option.map_some, ← List.append_assoc, ← List.map_append,
            List.take_append_drop]
          simp only [List.append_assoc, List.singleton_append]

/-- Decoding the output of `encodeSymbols` recovers the symbol stream before the first EOB. -/
theorem decodeCmds_encodeSymbols (syms : List LZ77Symbol) :
    let (lits, cmds) := encodeSymbols syms
    decodeCmds lits cmds = some (takeBeforeEob syms) := by
  simpa [encodeSymbols] using decodeCmds_encodeSymbolsAux [] syms

/-- Exact decoding of `encodeSymbols` recovers the symbol stream before the first EOB. -/
theorem decodeCmdsExact_encodeSymbols (syms : List LZ77Symbol) :
    let (lits, cmds) := encodeSymbols syms
    decodeCmdsExact lits cmds = some (takeBeforeEob syms) := by
  have hneed := encodeSymbols_exact_litNeed syms
  have hdec := decodeCmds_encodeSymbols syms
  rcases henc : encodeSymbols syms with ⟨lits, cmds⟩
  rw [henc] at hneed hdec
  dsimp only at hneed hdec ⊢
  simp [decodeCmdsExact, hneed, hdec]

/-- Exact replay of `encodeSymbols` agrees identically with `resolveLZ77`. -/
theorem replayTokensExact_encodeSymbols (syms : List LZ77Symbol) (W : List UInt8) :
    let (lits, cmds) := encodeSymbols syms
    replayTokensExact lits cmds W = resolveLZ77 syms W := by
  have hneed := encodeSymbols_exact_litNeed syms
  have hrep := replayTokens_encodeSymbols syms W
  rcases henc : encodeSymbols syms with ⟨lits, cmds⟩
  rw [henc] at hneed hrep
  dsimp only at hneed hrep ⊢
  simp [replayTokensExact, hneed, hrep]

/-- `decodeCmdsExact` rejects any non-empty trailing literal bytes. -/
theorem decodeCmdsExact_rejects_extra_lits (lits pad : List UInt8) (cmds : List TokenCmd)
    (hneed : totalLitNeed cmds ≤ lits.length) (hpad : pad ≠ []) :
    decodeCmdsExact (lits ++ pad) cmds = none := by
  cases pad with
  | nil => exact absurd rfl hpad
  | cons _ _ => simp [decodeCmdsExact]; omega

/-- `replayTokensExact` rejects any non-empty trailing literal bytes. -/
theorem replayTokensExact_rejects_extra_lits (lits pad : List UInt8) (cmds : List TokenCmd)
    (acc : List UInt8) (hneed : totalLitNeed cmds ≤ lits.length) (hpad : pad ≠ []) :
    replayTokensExact (lits ++ pad) cmds acc = none := by
  cases pad with
  | nil => exact absurd rfl hpad
  | cons _ _ => simp [replayTokensExact]; omega

end Upigz.TokenReplay

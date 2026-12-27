/-
  RFC 1951 canonical Huffman table validation, construction, prefix-freeness,
  and MSB-first prefix decoding.
-/

namespace Upigz.Huffman

/-- A single entry in a canonical Huffman table. -/
structure HuffEntry where
  sym : Nat
  len : Nat
  code : Nat
  deriving Repr, DecidableEq, Inhabited

/-- A validated canonical Huffman table paired with its maximum bit length. -/
structure HuffTable where
  maxBits : Nat
  entries : List HuffEntry
  deriving Repr, DecidableEq

/-- The three Huffman tree kinds defined by RFC 1951 §3.2.7. -/
inductive TreeKind where
  | precode
  | litLen
  | dist
  deriving Repr, DecidableEq

/-- Count how many symbols in `lens` have code length equal to `l`. -/
def blCount (lens : List Nat) (l : Nat) : Nat :=
  match lens with
  | [] => 0
  | x :: xs => (if x == l then 1 else 0) + blCount xs l

/-- Count how many symbols in `lens` have non-zero code length. -/
def countNonZero (lens : List Nat) : Nat :=
  match lens with
  | [] => 0
  | x :: xs => (if x > 0 then 1 else 0) + countNonZero xs

/-- Maximum allowed code length for each RFC 1951 tree kind. -/
def maxBitsOf : TreeKind → Nat
  | .precode => 7
  | .litLen => 15
  | .dist => 15

/--
  Pure `Nat` Kraft-inequality checker across `curMax` levels starting at length `l`
  with `avail` free slots at length `l - 1`.
  Returns `none` if oversubscribed, `some 0` if Kraft-complete, or `some left`
  (`left > 0`) if undersubscribed.
-/
def kraftCheckLoop (lens : List Nat) (curMax l avail : Nat) : Option Nat :=
  match curMax with
  | 0 => some avail
  | rem + 1 =>
    let c := blCount lens l
    if c ≤ 2 * avail then
      kraftCheckLoop lens rem (l + 1) (2 * avail - c)
    else
      none

/-- Check the Kraft inequality for code lengths `lens` up to `maxBits`. -/
def kraftCheck (lens : List Nat) (maxBits : Nat) : Option Nat :=
  kraftCheckLoop lens maxBits 1 1

/-- Validate code lengths according to RFC 1951 §3.2.7 and single-symbol/empty rules. -/
def validateLens (kind : TreeKind) (lens : List Nat) : Bool :=
  match kind with
  | .precode =>
    (lens.length == 19) &&
    lens.all (fun l => decide (l ≤ 7)) &&
    (kraftCheck lens 7 == some 0)
  | .litLen =>
    decide (257 ≤ lens.length) &&
    decide (lens.length ≤ 286) &&
    lens.all (fun l => decide (l ≤ 15)) &&
    decide (lens.getD 256 0 > 0) &&
    match kraftCheck lens 15 with
    | none => false
    | some left =>
      (left == 0) || ((countNonZero lens == 1) && (blCount lens 1 == 1))
  | .dist =>
    decide (1 ≤ lens.length) &&
    decide (lens.length ≤ 30) &&
    lens.all (fun l => decide (l ≤ 15)) &&
    match kraftCheck lens 15 with
    | none => false
    | some left =>
      (countNonZero lens == 0) || (left == 0) ||
      ((countNonZero lens == 1) && (blCount lens 1 == 1))

/-- Assign consecutive canonical codes at bit length `l` across a slice of code lengths. -/
def assignLevel (l nextCode symIdx : Nat) : List Nat → Nat × List HuffEntry
  | [] => (nextCode, [])
  | len :: rest =>
    if len == l then
      let (nc', es) := assignLevel l (nextCode + 1) (symIdx + 1) rest
      (nc', ⟨symIdx, l, nextCode⟩ :: es)
    else
      assignLevel l nextCode (symIdx + 1) rest

/-- Build canonical entries across `rem` bit lengths starting at length `l` and code `nextCode`. -/
def buildCanonicalEntriesLoop (lens : List Nat) (rem l nextCode : Nat) : List HuffEntry :=
  match rem with
  | 0 => []
  | rem' + 1 =>
    let (nc', levelEntries) := assignLevel l nextCode 0 lens
    levelEntries ++ buildCanonicalEntriesLoop lens rem' (l + 1) (nc' * 2)

/-- Build canonical Huffman entries for bit lengths `1..maxBits` per RFC 1951 §3.2.2. -/
def buildCanonicalEntries (lens : List Nat) (maxBits : Nat) : List HuffEntry :=
  buildCanonicalEntriesLoop lens maxBits 1 0

/-- Validate `lens` for `kind` and construct its canonical Huffman table. -/
def buildHuffTable (kind : TreeKind) (lens : List Nat) : Option HuffTable :=
  if validateLens kind lens then
    some ⟨maxBitsOf kind, buildCanonicalEntries lens (maxBitsOf kind)⟩
  else
    none

/-- The starting canonical code assigned at bit length `l` (with `nextCodeAt lens 1 = 0`). -/
def nextCodeAt (lens : List Nat) : Nat → Nat
  | 0 => 0
  | 1 => 0
  | l + 1 => (nextCodeAt lens l + blCount lens l) * 2

/-- Bit `i` (MSB-first, `0 ≤ i < len`) of a `len`-bit code `code`. -/
def msbBit (code len i : Nat) : Bool :=
  ((code >>> (len - 1 - i)) &&& 1) == 1

/-- Two distinct entries never share a shorter entry's code as a prefix. -/
def PrefixFree (entries : List HuffEntry) : Prop :=
  ∀ e₁ ∈ entries, ∀ e₂ ∈ entries, e₁ ≠ e₂ → e₁.len ≤ e₂.len →
    e₂.code / 2 ^ (e₂.len - e₁.len) ≠ e₁.code

/-! ### Kraft bound and canonical construction invariants -/

private theorem kraftCheckLoop_step_bound
    {lens : List Nat} :
    ∀ (rem l avail left : Nat),
      1 ≤ l →
      kraftCheckLoop lens rem l avail = some left →
      nextCodeAt lens l + 2 * avail = 2 ^ l →
      ∀ k, l ≤ k → k < l + rem →
        nextCodeAt lens k + blCount lens k ≤ 2 ^ k
  | 0, l, _, _, _, _, _, k, hlk, hlt => by omega
  | rem + 1, l, avail, left, hl, hk, hinv, k, hlk, hlt => by
    unfold kraftCheckLoop at hk
    by_cases hc : blCount lens l ≤ 2 * avail
    · rw [ite_eq_left hc] at hk
      by_cases heq : k = l
      · subst heq
        omega
      · have hlk' : l + 1 ≤ k := by omega
        have hlt' : k < (l + 1) + rem := by omega
        have hnext : nextCodeAt lens (l + 1) = (nextCodeAt lens l + blCount lens l) * 2 := by
          cases l with
          | zero => omega
          | succ n => rfl
        have hinv' : nextCodeAt lens (l + 1) + 2 * (2 * avail - blCount lens l) = 2 ^ (l + 1) := by
          rw [hnext, Nat.pow_succ]
          omega
        exact kraftCheckLoop_step_bound rem (l + 1) (2 * avail - blCount lens l) left
          (by omega) hk hinv' k hlk' hlt'
    · rw [ite_eq_right hc] at hk
      cases hk

/-- If `kraftCheck` succeeds, every level `1 ≤ l ≤ maxBits` fits within `[0, 2^l)`. -/
theorem kraftCheck_nextCode_bound {lens : List Nat} {maxBits left : Nat}
    (h : kraftCheck lens maxBits = some left) :
    ∀ l, 1 ≤ l → l ≤ maxBits → nextCodeAt lens l + blCount lens l ≤ 2 ^ l := by
  intro l h1 h2
  exact kraftCheckLoop_step_bound maxBits 1 1 left (Nat.le_refl 1) h
    (by simp [nextCodeAt]) l h1 (by omega)

private theorem assignLevel_fst (l nextCode symIdx : Nat) :
    ∀ (xs : List Nat),
      (assignLevel l nextCode symIdx xs).1 = nextCode + blCount xs l
  | [] => by simp [assignLevel, blCount]
  | x :: xs => by
    unfold assignLevel blCount
    by_cases hx : (x == l) = true
    · rw [ite_eq_left hx, ite_eq_left hx]
      simp only [assignLevel_fst l (nextCode + 1) (symIdx + 1) xs]
      omega
    · rw [ite_eq_right hx, ite_eq_right hx]
      simp only [assignLevel_fst l nextCode (symIdx + 1) xs]
      omega

private theorem assignLevel_mem_props {l : Nat} :
    ∀ (xs : List Nat) (nextCode symIdx : Nat) (e : HuffEntry),
      e ∈ (assignLevel l nextCode symIdx xs).2 →
      e.len = l ∧
      nextCode ≤ e.code ∧
      e.code < nextCode + blCount xs l ∧
      symIdx ≤ e.sym ∧
      e.sym < symIdx + xs.length ∧
      xs[e.sym - symIdx]? = some l
  | [], _, _, _, h => by simp [assignLevel] at h
  | x :: xs, nextCode, symIdx, e, h => by
    unfold assignLevel at h
    unfold blCount
    by_cases hx : (x == l) = true
    · rw [ite_eq_left hx] at h
      rw [ite_eq_left hx]
      simp only [List.mem_cons] at h
      have hxl : x = l := eq_of_beq hx
      rcases h with rfl | htail
      · simp only [Nat.sub_self, List.getElem?_cons_zero, hxl, List.length_cons]
        exact ⟨trivial, Nat.le_refl _, by omega, Nat.le_refl _, by omega, trivial⟩
      · obtain ⟨hlen, hlo, hhi, hslo, hshi, hget⟩ :=
          assignLevel_mem_props xs (nextCode + 1) (symIdx + 1) e htail
        have hsub : e.sym - symIdx = (e.sym - (symIdx + 1)) + 1 := by omega
        refine ⟨hlen, by omega, by omega, by omega, ?_, ?_⟩
        · simp only [List.length_cons]; omega
        · rw [hsub, List.getElem?_cons_succ]; exact hget
    · rw [ite_eq_right hx] at h
      rw [ite_eq_right hx]
      obtain ⟨hlen, hlo, hhi, hslo, hshi, hget⟩ :=
        assignLevel_mem_props xs nextCode (symIdx + 1) e h
      have hsub : e.sym - symIdx = (e.sym - (symIdx + 1)) + 1 := by omega
      refine ⟨hlen, hlo, by omega, by omega, ?_, ?_⟩
      · simp only [List.length_cons]; omega
      · rw [hsub, List.getElem?_cons_succ]; exact hget

private theorem assignLevel_code_nodup {l : Nat} :
    ∀ (xs : List Nat) (nextCode symIdx : Nat) (e₁ e₂ : HuffEntry),
      e₁ ∈ (assignLevel l nextCode symIdx xs).2 →
      e₂ ∈ (assignLevel l nextCode symIdx xs).2 →
      e₁.code = e₂.code →
      e₁ = e₂
  | [], _, _, _, _, h₁, _, _ => by simp [assignLevel] at h₁
  | x :: xs, nextCode, symIdx, e₁, e₂, h₁, h₂, hcode => by
    unfold assignLevel at h₁ h₂
    by_cases hx : (x == l) = true
    · rw [ite_eq_left hx] at h₁ h₂
      simp only [List.mem_cons] at h₁ h₂
      rcases h₁ with rfl | h₁t <;> rcases h₂ with rfl | h₂t
      · rfl
      · have hlo := (assignLevel_mem_props xs (nextCode + 1) (symIdx + 1) e₂ h₂t).2.1
        simp only at hcode
        omega
      · have hlo := (assignLevel_mem_props xs (nextCode + 1) (symIdx + 1) e₁ h₁t).2.1
        simp only at hcode
        omega
      · exact assignLevel_code_nodup xs (nextCode + 1) (symIdx + 1) e₁ e₂ h₁t h₂t hcode
    · rw [ite_eq_right hx] at h₁ h₂
      exact assignLevel_code_nodup xs nextCode (symIdx + 1) e₁ e₂ h₁ h₂ hcode

private theorem mul_pow_le_imp_le_div {a b k : Nat} (h : a * 2 ^ k ≤ b) :
    a ≤ b / 2 ^ k := by
  exact (Nat.le_div_iff_mul_le (Nat.pow_pos (by decide : 0 < 2))).2 h

private theorem buildCanonicalEntriesLoop_mem_props
    {lens : List Nat} :
    ∀ (rem l avail nextCode left : Nat),
      kraftCheckLoop lens rem l avail = some left →
      nextCode + 2 * avail = 2 ^ l →
      ∀ e ∈ buildCanonicalEntriesLoop lens rem l nextCode,
        l ≤ e.len ∧ e.len < l + rem ∧
        e.code < 2 ^ e.len ∧
        nextCode * 2 ^ (e.len - l) ≤ e.code ∧
        e.sym < lens.length ∧
        lens[e.sym]? = some e.len
  | 0, _, _, _, _, _, _, _, h => by simp [buildCanonicalEntriesLoop] at h
  | rem' + 1, l, avail, nextCode, left, hk, hinv, e, he => by
    unfold kraftCheckLoop at hk
    by_cases hc : blCount lens l ≤ 2 * avail
    · rw [ite_eq_left hc] at hk
      unfold buildCanonicalEntriesLoop at he
      simp only [List.mem_append] at he
      rcases he with hlev | htail
      · obtain ⟨hlen, hlo, hhi, _, hshi, hget⟩ :=
          assignLevel_mem_props lens nextCode 0 e hlev
        refine ⟨by omega, by omega, ?_, ?_, by omega, ?_⟩
        · rw [hlen]; omega
        · rw [hlen, Nat.sub_self, Nat.pow_zero, Nat.mul_one]; exact hlo
        · rw [hlen]; simpa using hget
      · have hnc : (assignLevel l nextCode 0 lens).1 = nextCode + blCount lens l :=
          assignLevel_fst l nextCode 0 lens
        rw [hnc] at htail
        have hinv' : (nextCode + blCount lens l) * 2 + 2 * (2 * avail - blCount lens l) =
            2 ^ (l + 1) := by
          rw [Nat.pow_succ]; omega
        obtain ⟨hlo, hhi, hlt, hprefix, hsym, hget⟩ :=
          buildCanonicalEntriesLoop_mem_props rem' (l + 1) (2 * avail - blCount lens l)
            ((nextCode + blCount lens l) * 2) left hk hinv' e htail
        refine ⟨by omega, by omega, hlt, ?_, hsym, hget⟩
        have hpow : 2 ^ (e.len - l) = 2 * 2 ^ (e.len - (l + 1)) := by
          have : e.len - l = (e.len - (l + 1)) + 1 := by omega
          rw [this, Nat.pow_succ, Nat.mul_comm]
        calc nextCode * 2 ^ (e.len - l)
            = (nextCode * 2) * 2 ^ (e.len - (l + 1)) := by
                rw [hpow, Nat.mul_assoc]
          _ ≤ ((nextCode + blCount lens l) * 2) * 2 ^ (e.len - (l + 1)) := by
                exact Nat.mul_le_mul_right _ (Nat.mul_le_mul_right _ (Nat.le_add_right _ _))
          _ ≤ e.code := hprefix
    · rw [ite_eq_right hc] at hk
      cases hk

private theorem buildCanonicalEntriesLoop_prefix_free
    {lens : List Nat} :
    ∀ (rem l avail nextCode left : Nat),
      kraftCheckLoop lens rem l avail = some left →
      nextCode + 2 * avail = 2 ^ l →
      PrefixFree (buildCanonicalEntriesLoop lens rem l nextCode)
  | 0, _, _, _, _, _, _ => fun _ h₁ => by simp [buildCanonicalEntriesLoop] at h₁
  | rem' + 1, l, avail, nextCode, left, hk, hinv => by
    unfold kraftCheckLoop at hk
    by_cases hc : blCount lens l ≤ 2 * avail
    · rw [ite_eq_left hc] at hk
      intro e₁ he₁ e₂ he₂ hne hle
      unfold buildCanonicalEntriesLoop at he₁ he₂
      simp only [List.mem_append] at he₁ he₂
      have hnc : (assignLevel l nextCode 0 lens).1 = nextCode + blCount lens l :=
        assignLevel_fst l nextCode 0 lens
      rw [hnc] at he₁ he₂
      have hinv' : (nextCode + blCount lens l) * 2 + 2 * (2 * avail - blCount lens l) =
          2 ^ (l + 1) := by
        rw [Nat.pow_succ]; omega
      rcases he₁ with h₁l | h₁t <;> rcases he₂ with h₂l | h₂t
      · have hl₁ := (assignLevel_mem_props lens nextCode 0 e₁ h₁l).1
        have hl₂ := (assignLevel_mem_props lens nextCode 0 e₂ h₂l).1
        rw [hl₁, hl₂, Nat.sub_self, Nat.pow_zero, Nat.div_one]
        intro hcode
        exact hne (assignLevel_code_nodup lens nextCode 0 e₁ e₂ h₁l h₂l hcode.symm)
      · obtain ⟨hl₁, _, hhi₁, _, _, _⟩ := assignLevel_mem_props lens nextCode 0 e₁ h₁l
        obtain ⟨hl₂lo, _, _, hpre₂, _, _⟩ :=
          buildCanonicalEntriesLoop_mem_props rem' (l + 1) (2 * avail - blCount lens l)
            ((nextCode + blCount lens l) * 2) left hk hinv' e₂ h₂t
        have hpow : 2 ^ (e₂.len - l) = 2 * 2 ^ (e₂.len - (l + 1)) := by
          have : e₂.len - l = (e₂.len - (l + 1)) + 1 := by omega
          rw [this, Nat.pow_succ, Nat.mul_comm]
        have hmul : (nextCode + blCount lens l) * 2 ^ (e₂.len - e₁.len) ≤ e₂.code := by
          rw [hl₁]
          calc (nextCode + blCount lens l) * 2 ^ (e₂.len - l)
              = ((nextCode + blCount lens l) * 2) * 2 ^ (e₂.len - (l + 1)) := by
                  rw [hpow, Nat.mul_assoc]
            _ ≤ e₂.code := hpre₂
        have hdiv : nextCode + blCount lens l ≤ e₂.code / 2 ^ (e₂.len - e₁.len) :=
          mul_pow_le_imp_le_div hmul
        omega
      · obtain ⟨hl₁lo, _, _, _, _, _⟩ :=
          buildCanonicalEntriesLoop_mem_props rem' (l + 1) (2 * avail - blCount lens l)
            ((nextCode + blCount lens l) * 2) left hk hinv' e₁ h₁t
        have hl₂ := (assignLevel_mem_props lens nextCode 0 e₂ h₂l).1
        omega
      · exact buildCanonicalEntriesLoop_prefix_free rem' (l + 1)
          (2 * avail - blCount lens l) ((nextCode + blCount lens l) * 2) left
          hk hinv' e₁ h₁t e₂ h₂t hne hle
    · rw [ite_eq_right hc] at hk
      cases hk

private theorem validateLens_kraft_isSome {kind : TreeKind} {lens : List Nat}
    (hv : validateLens kind lens = true) :
    ∃ left, kraftCheck lens (maxBitsOf kind) = some left := by
  cases kind with
  | precode =>
    unfold validateLens at hv
    unfold maxBitsOf
    simp only [Bool.and_eq_true, beq_iff_eq] at hv
    exact ⟨0, hv.2⟩
  | litLen =>
    unfold validateLens at hv
    unfold maxBitsOf
    simp only [Bool.and_eq_true] at hv
    cases hk : kraftCheck lens 15 with
    | none => simp [hk] at hv
    | some left => exact ⟨left, rfl⟩
  | dist =>
    unfold validateLens at hv
    unfold maxBitsOf
    simp only [Bool.and_eq_true] at hv
    cases hk : kraftCheck lens 15 with
    | none => simp [hk] at hv
    | some left => exact ⟨left, rfl⟩

/-- Every entry produced by `buildHuffTable` has valid length, code range, and symbol index. -/
theorem buildHuffTable_entries_valid {kind : TreeKind} {lens : List Nat} {tbl : HuffTable}
    (h : buildHuffTable kind lens = some tbl) :
    ∀ e ∈ tbl.entries,
      1 ≤ e.len ∧ e.len ≤ tbl.maxBits ∧ e.code < 2 ^ e.len ∧
      e.sym < lens.length ∧ lens[e.sym]! = e.len := by
  unfold buildHuffTable at h
  by_cases hv : validateLens kind lens = true
  · rw [ite_eq_left hv] at h
    injection h with htbl
    subst htbl
    obtain ⟨left, hk⟩ := validateLens_kraft_isSome hv
    intro e he
    obtain ⟨hlo, hhi, hcode, _, hsym, hget⟩ :=
      buildCanonicalEntriesLoop_mem_props (maxBitsOf kind) 1 1 0 left hk
        (by decide : 0 + 2 * 1 = 2 ^ 1) e he
    have hbang : lens[e.sym]! = e.len := by
      rw [getElem!_pos lens e.sym hsym]
      have : lens[e.sym]? = some lens[e.sym] := List.getElem?_eq_getElem hsym
      rw [this] at hget
      exact Option.some.inj hget
    exact ⟨hlo, by dsimp; omega, hcode, hsym, hbang⟩
  · rw [ite_eq_right hv] at h
    cases h

/-- Every table constructed by `buildHuffTable` is prefix-free. -/
theorem buildHuffTable_prefix_free {kind : TreeKind} {lens : List Nat} {tbl : HuffTable}
    (h : buildHuffTable kind lens = some tbl) :
    PrefixFree tbl.entries := by
  unfold buildHuffTable at h
  by_cases hv : validateLens kind lens = true
  · rw [ite_eq_left hv] at h
    injection h with htbl
    subst htbl
    obtain ⟨left, hk⟩ := validateLens_kraft_isSome hv
    exact buildCanonicalEntriesLoop_prefix_free (maxBitsOf kind) 1 1 0 left hk (by decide)
  · rw [ite_eq_right hv] at h
    cases h

/-! ### Prefix-free decoding -/

/-- Return the symbol of the first entry matching `(len, code)`, if any. -/
def findExactEntry (entries : List HuffEntry) (len code : Nat) : Option Nat :=
  match entries with
  | [] => none
  | e :: rest =>
    if e.len == len && e.code == code then
      some e.sym
    else
      findExactEntry rest len code

private theorem findExactEntry_mem {entries : List HuffEntry} {len code sym : Nat}
    (h : findExactEntry entries len code = some sym) :
    ⟨sym, len, code⟩ ∈ entries := by
  induction entries with
  | nil => simp [findExactEntry] at h
  | cons e rest ih =>
    unfold findExactEntry at h
    by_cases he : (e.len == len && e.code == code) = true
    · rw [ite_eq_left he] at h
      injection h with hsym
      simp only [Bool.and_eq_true, beq_iff_eq] at he
      cases e with
      | mk es el ec =>
        simp only at he hsym
        rcases he with ⟨hl, hc⟩
        subst hsym; subst hl; subst hc
        exact List.mem_cons_self
    · rw [ite_eq_right he] at h
      exact List.mem_cons_of_mem e (ih h)

private theorem findExactEntry_eq_none_of_forall {entries : List HuffEntry} {len code : Nat}
    (h : ∀ e ∈ entries, ¬(e.len = len ∧ e.code = code)) :
    findExactEntry entries len code = none := by
  induction entries with
  | nil => rfl
  | cons e rest ih =>
    unfold findExactEntry
    have he : ¬((e.len == len && e.code == code) = true) := by
      simp only [Bool.and_eq_true, beq_iff_eq]
      exact h e List.mem_cons_self
    rw [ite_eq_right he]
    exact ih (fun e' he' => h e' (List.mem_cons_of_mem e he'))

private theorem findExactEntry_eq_some_of_unique {entries : List HuffEntry}
    {target : HuffEntry}
    (hmem : target ∈ entries)
    (huniq : ∀ e ∈ entries, e.len = target.len → e.code = target.code → e.sym = target.sym) :
    findExactEntry entries target.len target.code = some target.sym := by
  cases hf : findExactEntry entries target.len target.code with
  | some sym =>
    have hm := findExactEntry_mem hf
    exact congrArg some (huniq ⟨sym, target.len, target.code⟩ hm rfl rfl)
  | none =>
    exfalso
    induction entries with
    | nil => cases hmem
    | cons e rest ih =>
      unfold findExactEntry at hf
      simp only [List.mem_cons] at hmem
      by_cases he : (e.len == target.len && e.code == target.code) = true
      · rw [ite_eq_left he] at hf
        cases hf
      · rw [ite_eq_right he] at hf
        rcases hmem with rfl | hrest
        · simp only [Bool.and_eq_true, beq_iff_eq, and_self] at he
          exact he trivial
        · exact ih hrest (fun e' he' => huniq e' (List.mem_cons_of_mem e he')) hf

/-- MSB-first Huffman decoder loop reading at most `rem` bits starting at `bitPos`. -/
def decodeHuffLoop (entries : List HuffEntry) (bitAt : Nat → Option Bool)
    (rem len acc bitPos : Nat) : Option (Nat × Nat) :=
  match rem with
  | 0 => none
  | rem' + 1 =>
    match bitAt bitPos with
    | none => none
    | some b =>
      let acc' := acc * 2 + (if b then 1 else 0)
      let len' := len + 1
      match findExactEntry entries len' acc' with
      | some sym => some (sym, bitPos + 1)
      | none => decodeHuffLoop entries bitAt rem' len' acc' (bitPos + 1)

/-- Decode one canonical Huffman symbol from `bitAt` starting at `bitPos`. -/
def decodeHuff (tbl : HuffTable) (bitAt : Nat → Option Bool) (bitPos : Nat) :
    Option (Nat × Nat) :=
  decodeHuffLoop tbl.entries bitAt tbl.maxBits 0 0 bitPos

private theorem decodeHuffLoop_progress {entries : List HuffEntry} {bitAt : Nat → Option Bool} :
    ∀ (rem len acc bitPos sym next : Nat),
      decodeHuffLoop entries bitAt rem len acc bitPos = some (sym, next) →
      bitPos < next ∧ next ≤ bitPos + rem ∧
      (∀ q, bitPos ≤ q → q < next → (bitAt q).isSome)
  | 0, _, _, _, _, _, h => by simp [decodeHuffLoop] at h
  | rem' + 1, len, acc, bitPos, sym, next, h => by
    unfold decodeHuffLoop at h
    cases hb : bitAt bitPos with
    | none => simp [hb] at h
    | some b =>
      simp only [hb] at h
      cases hf : findExactEntry entries (len + 1) (acc * 2 + (if b then 1 else 0)) with
      | some s =>
        simp only [hf, Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨_, rfl⟩ := h
        refine ⟨by omega, by omega, ?_⟩
        intro q hlo hhi
        have hq : q = bitPos := by omega
        subst hq
        simp [hb]
      | none =>
        simp only [hf] at h
        obtain ⟨h1, h2, h3⟩ :=
          decodeHuffLoop_progress rem' (len + 1) (acc * 2 + (if b then 1 else 0))
            (bitPos + 1) sym next h
        refine ⟨by omega, by omega, ?_⟩
        intro q hlo hhi
        by_cases hq : q = bitPos
        · subst hq; simp [hb]
        · exact h3 q (by omega) hhi

/-- A successful decode advances strictly by `1..tbl.maxBits` defined bits. -/
theorem decodeHuff_progress {tbl : HuffTable} {bitAt : Nat → Option Bool}
    {bitPos sym next : Nat}
    (h : decodeHuff tbl bitAt bitPos = some (sym, next)) :
    bitPos < next ∧ next ≤ bitPos + tbl.maxBits ∧
    (∀ q, bitPos ≤ q → q < next → (bitAt q).isSome) :=
  decodeHuffLoop_progress tbl.maxBits 0 0 bitPos sym next h

private theorem decodeHuffLoop_prefix_invariant
    {entries : List HuffEntry} {bitAt₁ bitAt₂ : Nat → Option Bool} :
    ∀ (rem len acc bitPos sym next : Nat),
      (∀ q, bitPos ≤ q → q < next → bitAt₁ q = bitAt₂ q) →
      decodeHuffLoop entries bitAt₁ rem len acc bitPos = some (sym, next) →
      decodeHuffLoop entries bitAt₂ rem len acc bitPos = some (sym, next)
  | 0, _, _, _, _, _, _, h => by simp [decodeHuffLoop] at h
  | rem' + 1, len, acc, bitPos, sym, next, hagree, h => by
    have hprog := decodeHuffLoop_progress (rem' + 1) len acc bitPos sym next h
    unfold decodeHuffLoop at h ⊢
    have hbit : bitAt₁ bitPos = bitAt₂ bitPos := hagree bitPos (Nat.le_refl _) hprog.1
    rw [← hbit]
    cases hb : bitAt₁ bitPos with
    | none => simp [hb] at h
    | some b =>
      simp only [hb] at h ⊢
      cases hf : findExactEntry entries (len + 1) (acc * 2 + (if b then 1 else 0)) with
      | some s =>
        simp only [hf] at h ⊢
        exact h
      | none =>
        simp only [hf] at h ⊢
        exact decodeHuffLoop_prefix_invariant rem' (len + 1)
          (acc * 2 + (if b then 1 else 0)) (bitPos + 1) sym next
          (fun q hlo hhi => hagree q (by omega) hhi) h

/-- Decoding depends only on the bits in `[bitPos, next)`. -/
theorem decodeHuff_prefix_invariant {tbl : HuffTable} {bitAt₁ bitAt₂ : Nat → Option Bool}
    {bitPos sym next : Nat}
    (hagree : ∀ q, bitPos ≤ q → q < next → bitAt₁ q = bitAt₂ q)
    (h : decodeHuff tbl bitAt₁ bitPos = some (sym, next)) :
    decodeHuff tbl bitAt₂ bitPos = some (sym, next) :=
  decodeHuffLoop_prefix_invariant tbl.maxBits 0 0 bitPos sym next hagree h

private theorem decodeHuffLoop_mem {entries : List HuffEntry} {bitAt : Nat → Option Bool} :
    ∀ (rem len acc bitPos sym next : Nat),
      decodeHuffLoop entries bitAt rem len acc bitPos = some (sym, next) →
      ∃ code, ⟨sym, len + (next - bitPos), code⟩ ∈ entries ∧ bitPos < next
  | 0, _, _, _, _, _, h => by simp [decodeHuffLoop] at h
  | rem' + 1, len, acc, bitPos, sym, next, h => by
    unfold decodeHuffLoop at h
    cases hb : bitAt bitPos with
    | none => simp [hb] at h
    | some b =>
      simp only [hb] at h
      cases hf : findExactEntry entries (len + 1) (acc * 2 + (if b then 1 else 0)) with
      | some s =>
        simp only [hf, Option.some.injEq, Prod.mk.injEq] at h
        obtain ⟨rfl, rfl⟩ := h
        refine ⟨acc * 2 + (if b then 1 else 0), ?_, by omega⟩
        simpa [Nat.add_sub_cancel_left] using findExactEntry_mem hf
      | none =>
        simp only [hf] at h
        obtain ⟨code, hm, hlt⟩ :=
          decodeHuffLoop_mem rem' (len + 1) (acc * 2 + (if b then 1 else 0))
            (bitPos + 1) sym next h
        refine ⟨code, ?_, by omega⟩
        have heq : (len + 1) + (next - (bitPos + 1)) = len + (next - bitPos) := by omega
        rw [heq] at hm
        exact hm

/-- Every decoded `(sym, next)` corresponds to an actual table entry of length `next - bitPos`. -/
theorem decodeHuff_mem {tbl : HuffTable} {bitAt : Nat → Option Bool}
    {bitPos sym next : Nat}
    (h : decodeHuff tbl bitAt bitPos = some (sym, next)) :
    ∃ len code, ⟨sym, len, code⟩ ∈ tbl.entries ∧ next = bitPos + len := by
  obtain ⟨code, hm, hlt⟩ := decodeHuffLoop_mem tbl.maxBits 0 0 bitPos sym next h
  refine ⟨next - bitPos, code, ?_, by omega⟩
  simpa using hm

private theorem acc_step_msbBit (code len k : Nat) (hk : k < len) :
    (code / 2 ^ (len - k)) * 2 + (if msbBit code len k then 1 else 0) =
    code / 2 ^ (len - (k + 1)) := by
  have hd : len - k = (len - (k + 1)) + 1 := by omega
  have hpow : 2 ^ (len - k) = 2 ^ (len - (k + 1)) * 2 := by
    rw [hd, Nat.pow_succ]
  have hdiv : code / 2 ^ (len - k) = (code / 2 ^ (len - (k + 1))) / 2 := by
    rw [hpow, Nat.div_div_eq_div_mul]
  have hbit : msbBit code len k = ((code / 2 ^ (len - (k + 1))) % 2 == 1) := by
    unfold msbBit
    have hidx : len - 1 - k = len - (k + 1) := by omega
    rw [hidx, Nat.shiftRight_eq_div_pow, Nat.and_one_is_mod]
  rw [hdiv, hbit]
  have hmod := Nat.mod_two_eq_zero_or_one (code / 2 ^ (len - (k + 1)))
  rcases hmod with hm0 | hm1
  · simp only [hm0, beq_false_of_ne (by decide : 0 ≠ 1), Bool.false_eq_true, ↓reduceIte]
    omega
  · simp only [hm1, beq_self_eq_true, ↓reduceIte]
    omega

private theorem decodeHuffLoop_encodeCode
    {entries : List HuffEntry} {bitAt : Nat → Option Bool} {target : HuffEntry}
    (hpf : PrefixFree entries)
    (hmem : target ∈ entries) :
    ∀ (rem k bitPos : Nat),
      k < target.len →
      target.len - k ≤ rem →
      (∀ i, i < target.len - k →
        bitAt (bitPos + i) = some (msbBit target.code target.len (k + i))) →
      decodeHuffLoop entries bitAt rem k (target.code / 2 ^ (target.len - k)) bitPos =
        some (target.sym, bitPos + (target.len - k))
  | 0, k, _, hk, hrem, _ => by omega
  | rem' + 1, k, bitPos, hk, hrem, hbits => by
    unfold decodeHuffLoop
    have h0 : bitAt bitPos = some (msbBit target.code target.len k) := by
      simpa using hbits 0 (by omega)
    rw [h0]
    simp only [acc_step_msbBit target.code target.len k hk]
    by_cases hlast : k + 1 = target.len
    · have hsub0 : target.len - (k + 1) = 0 := by omega
      rw [hsub0, Nat.pow_zero, Nat.div_one, hlast]
      have huniq : ∀ e ∈ entries, e.len = target.len → e.code = target.code →
          e.sym = target.sym := by
        intro e he hel hec
        by_cases hsym : e.sym = target.sym
        · exact hsym
        · exfalso
          have hne : e ≠ target := fun hEq => hsym (by rw [hEq])
          have hno := hpf e he target hmem hne (by omega)
          rw [hel, Nat.sub_self, Nat.pow_zero, Nat.div_one, hec] at hno
          exact hno rfl
      simp only [findExactEntry_eq_some_of_unique hmem huniq]
      have : bitPos + (target.len - k) = bitPos + 1 := by omega
      rw [this]
    · have hlt' : k + 1 < target.len := by omega
      have hnone : findExactEntry entries (k + 1) (target.code / 2 ^ (target.len - (k + 1))) =
          none := by
        apply findExactEntry_eq_none_of_forall
        intro e he ⟨hel, hec⟩
        have hne : e ≠ target := by
          intro hEq; subst hEq; omega
        have hno := hpf e he target hmem hne (by omega)
        rw [hel] at hno
        exact hno hec.symm
      simp only [hnone]
      have hbits' : ∀ i, i < target.len - (k + 1) →
          bitAt ((bitPos + 1) + i) = some (msbBit target.code target.len ((k + 1) + i)) := by
        intro i hi
        have h := hbits (i + 1) (by omega)
        have ha : (bitPos + 1) + i = bitPos + (i + 1) := by omega
        have hb : (k + 1) + i = k + (i + 1) := by omega
        rw [ha, hb]; exact h
      have ih := decodeHuffLoop_encodeCode hpf hmem rem' (k + 1) (bitPos + 1)
        hlt' (by omega) hbits'
      have hend : (bitPos + 1) + (target.len - (k + 1)) = bitPos + (target.len - k) := by omega
      rw [hend] at ih
      exact ih

/-- Decoding the MSB-first bits of any entry in a prefix-free table recovers its symbol. -/
theorem decodeHuff_encodeCode {tbl : HuffTable} {bitAt : Nat → Option Bool}
    {e : HuffEntry} {bitPos : Nat}
    (hpf : PrefixFree tbl.entries)
    (hrange : ∀ e' ∈ tbl.entries, e'.code < 2 ^ e'.len)
    (hmem : e ∈ tbl.entries)
    (hlenPos : 1 ≤ e.len)
    (hlenMax : e.len ≤ tbl.maxBits)
    (hbits : ∀ i, i < e.len → bitAt (bitPos + i) = some (msbBit e.code e.len i)) :
    decodeHuff tbl bitAt bitPos = some (e.sym, bitPos + e.len) := by
  unfold decodeHuff
  have hzero : e.code / 2 ^ (e.len - 0) = 0 := by
    rw [Nat.sub_zero]
    exact Nat.div_eq_of_lt (hrange e hmem)
  have h := decodeHuffLoop_encodeCode hpf hmem tbl.maxBits 0 bitPos
    (by omega) (by omega) (by intro i hi; simpa using hbits i (by omega))
  rw [hzero, Nat.sub_zero] at h
  exact h

/-! ### Boundary and malformed-tree rejection theorems -/

theorem buildHuffTable_rejects_oversubscribed {kind : TreeKind} {lens : List Nat}
    (h : kraftCheck lens (maxBitsOf kind) = none) :
    buildHuffTable kind lens = none := by
  unfold buildHuffTable
  cases kind <;> simp [validateLens, maxBitsOf] at h ⊢ <;> simp [h]

theorem buildHuffTable_rejects_incomplete_precode {lens : List Nat}
    (h : kraftCheck lens 7 ≠ some 0) :
    buildHuffTable .precode lens = none := by
  unfold buildHuffTable validateLens
  simp [h]

theorem buildHuffTable_rejects_incomplete_litLen {lens : List Nat} {left : Nat}
    (hk : kraftCheck lens 15 = some left)
    (hleft : left ≠ 0)
    (hsingle : ¬(countNonZero lens = 1 ∧ blCount lens 1 = 1)) :
    buildHuffTable .litLen lens = none := by
  unfold buildHuffTable validateLens
  have hfalse : ((left == 0) || ((countNonZero lens == 1) && (blCount lens 1 == 1))) = false := by
    simp only [Bool.or_eq_false_iff, Bool.and_eq_false_iff, beq_eq_false_iff_ne]
    exact ⟨hleft, by
      by_cases hc : countNonZero lens = 1
      · right; intro hb; exact hsingle ⟨hc, hb⟩
      · left; exact hc⟩
  simp [hk, hfalse]

theorem buildHuffTable_rejects_missing_eob {lens : List Nat}
    (h : lens.getD 256 0 = 0) :
    buildHuffTable .litLen lens = none := by
  unfold buildHuffTable validateLens
  have hgt : decide (lens.getD 256 0 > 0) = false := decide_eq_false (by omega)
  simp only [hgt, Bool.and_false, Bool.false_and, Bool.false_eq_true, ↓reduceIte]

theorem buildHuffTable_rejects_incomplete_dist {lens : List Nat} {left : Nat}
    (hk : kraftCheck lens 15 = some left)
    (hnz : countNonZero lens ≠ 0)
    (hleft : left ≠ 0)
    (hsingle : ¬(countNonZero lens = 1 ∧ blCount lens 1 = 1)) :
    buildHuffTable .dist lens = none := by
  unfold buildHuffTable validateLens
  have hfalse : ((countNonZero lens == 0) || (left == 0) ||
      ((countNonZero lens == 1) && (blCount lens 1 == 1))) = false := by
    simp only [Bool.or_eq_false_iff, Bool.and_eq_false_iff, beq_eq_false_iff_ne]
    refine ⟨⟨hnz, hleft⟩, ?_⟩
    by_cases hc : countNonZero lens = 1
    · right; intro hb; exact hsingle ⟨hc, hb⟩
    · left; exact hc
  simp [hk, hfalse]

theorem buildHuffTable_rejects_bad_len {kind : TreeKind} {lens : List Nat} {l : Nat}
    (hmem : l ∈ lens) (hbad : maxBitsOf kind < l) :
    buildHuffTable kind lens = none := by
  unfold buildHuffTable validateLens
  cases kind with
  | precode =>
    have hall : lens.all (fun x => decide (x ≤ 7)) = false := by
      simp only [List.all_eq_false]
      exact ⟨l, hmem, by simp [maxBitsOf] at hbad ⊢; omega⟩
    simp [hall]
  | litLen =>
    have hall : lens.all (fun x => decide (x ≤ 15)) = false := by
      simp only [List.all_eq_false]
      exact ⟨l, hmem, by simp [maxBitsOf] at hbad ⊢; omega⟩
    simp [hall]
  | dist =>
    have hall : lens.all (fun x => decide (x ≤ 15)) = false := by
      simp only [List.all_eq_false]
      exact ⟨l, hmem, by simp [maxBitsOf] at hbad ⊢; omega⟩
    simp [hall]

theorem buildHuffTable_rejects_hlit_range {lens : List Nat}
    (h : lens.length < 257 ∨ 286 < lens.length) :
    buildHuffTable .litLen lens = none := by
  unfold buildHuffTable validateLens
  rcases h with hlo | hhi
  · have : decide (257 ≤ lens.length) = false := decide_eq_false (by omega)
    simp [this]
  · have : decide (lens.length ≤ 286) = false := decide_eq_false (by omega)
    simp [this]

theorem buildHuffTable_rejects_hdist_range {lens : List Nat}
    (h : lens.length < 1 ∨ 30 < lens.length) :
    buildHuffTable .dist lens = none := by
  unfold buildHuffTable validateLens
  rcases h with hlo | hhi
  · have : decide (1 ≤ lens.length) = false := decide_eq_false (by omega)
    simp [this]
  · have : decide (lens.length ≤ 30) = false := decide_eq_false (by omega)
    simp [this]

private theorem blCount_replicate_ne (n a l : Nat) (h : a ≠ l) :
    blCount (List.replicate n a) l = 0 := by
  induction n with
  | zero => rfl
  | succ n ih =>
    simp [List.replicate_succ, blCount, h, ih]

private theorem assignLevel_replicate_ne (n a l nextCode symIdx : Nat) (h : a ≠ l) :
    assignLevel l nextCode symIdx (List.replicate n a) = (nextCode, []) := by
  induction n generalizing symIdx with
  | zero => rfl
  | succ n ih =>
    simp [List.replicate_succ, assignLevel, h, ih]

private theorem assignLevel_append (l nextCode symIdx : Nat) (xs ys : List Nat) :
    assignLevel l nextCode symIdx (xs ++ ys) =
      let p₁ := assignLevel l nextCode symIdx xs
      let p₂ := assignLevel l p₁.1 (symIdx + xs.length) ys
      (p₂.1, p₁.2 ++ p₂.2) := by
  induction xs generalizing nextCode symIdx with
  | nil =>
    simp only [List.nil_append, List.length_nil, Nat.add_zero, assignLevel]
  | cons x xs ih =>
    simp only [List.cons_append, List.length_cons]
    by_cases hx : (x == l) = true
    · have hlhs : assignLevel l nextCode symIdx (x :: (xs ++ ys)) =
          let p := assignLevel l (nextCode + 1) (symIdx + 1) (xs ++ ys)
          (p.1, ⟨symIdx, l, nextCode⟩ :: p.2) := by
        simp [assignLevel, hx]
      have hrhs : assignLevel l nextCode symIdx (x :: xs) =
          let p := assignLevel l (nextCode + 1) (symIdx + 1) xs
          (p.1, ⟨symIdx, l, nextCode⟩ :: p.2) := by
        simp [assignLevel, hx]
      rw [hlhs, hrhs]
      have h := ih (nextCode + 1) (symIdx + 1)
      have ha : (symIdx + 1) + xs.length = symIdx + (xs.length + 1) := by omega
      rw [ha] at h
      rw [h]
      simp only [List.cons_append]
    · have hlhs : assignLevel l nextCode symIdx (x :: (xs ++ ys)) =
          assignLevel l nextCode (symIdx + 1) (xs ++ ys) := by
        simp [assignLevel, hx]
      have hrhs : assignLevel l nextCode symIdx (x :: xs) =
          assignLevel l nextCode (symIdx + 1) xs := by
        simp [assignLevel, hx]
      rw [hlhs, hrhs]
      have h := ih nextCode (symIdx + 1)
      have ha : (symIdx + 1) + xs.length = symIdx + (xs.length + 1) := by omega
      rw [ha] at h
      exact h

private theorem blCount_append (xs ys : List Nat) (l : Nat) :
    blCount (xs ++ ys) l = blCount xs l + blCount ys l := by
  induction xs with
  | nil => simp [blCount]
  | cons x xs ih => simp [blCount, ih, Nat.add_assoc]

private theorem countNonZero_append (xs ys : List Nat) :
    countNonZero (xs ++ ys) = countNonZero xs + countNonZero ys := by
  induction xs with
  | nil => simp [countNonZero]
  | cons x xs ih => simp [countNonZero, ih, Nat.add_assoc]

private theorem countNonZero_replicate_zero (n : Nat) :
    countNonZero (List.replicate n 0) = 0 := by
  induction n with
  | zero => rfl
  | succ n ih => simp [List.replicate_succ, countNonZero, ih]

private theorem buildCanonicalEntriesLoop_eq_nil_of_zero
    {lens : List Nat} {l' : Nat} (hzero : ∀ l, l' ≤ l → blCount lens l = 0) :
    ∀ (rem l nextCode : Nat),
      l' ≤ l →
      buildCanonicalEntriesLoop lens rem l nextCode = [] := by
  intro rem
  induction rem with
  | zero => intro _ _ _; rfl
  | succ rem ih =>
    intro l nextCode hll
    unfold buildCanonicalEntriesLoop
    have hbl : blCount lens l = 0 := hzero l hll
    have hempty : (assignLevel l nextCode 0 lens).2 = [] := by
      cases he : (assignLevel l nextCode 0 lens).2 with
      | nil => rfl
      | cons e rest =>
        have hmem : e ∈ (assignLevel l nextCode 0 lens).2 := by rw [he]; exact List.mem_cons_self
        have ⟨_, hlo, hhi, _, _, _⟩ := assignLevel_mem_props lens nextCode 0 e hmem
        omega
    simp [hempty, ih (l + 1) ((assignLevel l nextCode 0 lens).1 * 2) (by omega)]

theorem buildHuffTable_allows_empty_dist :
    buildHuffTable .dist [0] = some ⟨15, []⟩ := by
  decide

theorem decodeHuff_empty_none {maxBits : Nat} {bitAt : Nat → Option Bool} {bitPos : Nat} :
    decodeHuff ⟨maxBits, []⟩ bitAt bitPos = none := by
  unfold decodeHuff
  have hloop : ∀ (rem len acc bitPos : Nat),
      decodeHuffLoop [] bitAt rem len acc bitPos = none := by
    intro rem
    induction rem with
    | zero => intro _ _ _; rfl
    | succ rem' ih =>
      intro len acc bitPos
      unfold decodeHuffLoop
      cases bitAt bitPos with
      | none => rfl
      | some b => simp [findExactEntry, ih]
  exact hloop maxBits 0 0 bitPos

theorem buildHuffTable_allows_single_symbol_dist :
    buildHuffTable .dist [1] = some ⟨15, [⟨0, 1, 0⟩]⟩ := by
  decide

theorem decodeHuff_single_symbol_dist_zero {bitAt : Nat → Option Bool} {bitPos : Nat}
    (hb : bitAt bitPos = some false) :
    decodeHuff ⟨15, [⟨0, 1, 0⟩]⟩ bitAt bitPos = some (0, bitPos + 1) := by
  simp [decodeHuff, decodeHuffLoop, hb, findExactEntry]

theorem decodeHuff_single_symbol_dist_one {bitAt : Nat → Option Bool} {bitPos : Nat}
    (hb : bitAt bitPos = some true) :
    decodeHuff ⟨15, [⟨0, 1, 0⟩]⟩ bitAt bitPos = none := by
  have hno : ∀ (rem len acc bp : Nat), 1 ≤ len →
      decodeHuffLoop [⟨0, 1, 0⟩] bitAt rem len acc bp = none := by
    intro rem
    induction rem with
    | zero => intro _ _ _ _; rfl
    | succ rem' ih =>
      intro len acc bp hl
      unfold decodeHuffLoop
      cases bitAt bp with
      | none => rfl
      | some b =>
        have hlen : (1 == len + 1) = false := beq_false_of_ne (by omega)
        simp only [findExactEntry, hlen, Bool.false_and, Bool.false_eq_true, ↓reduceIte]
        exact ih (len + 1) (acc * 2 + (if b then 1 else 0)) (bp + 1) (by omega)
  unfold decodeHuff
  unfold decodeHuffLoop
  rw [hb]
  simp only [findExactEntry]
  exact hno 14 1 1 (bitPos + 1) (Nat.le_refl 1)

theorem buildHuffTable_allows_single_symbol_eob :
    buildHuffTable .litLen (List.replicate 256 0 ++ [1]) = some ⟨15, [⟨256, 1, 0⟩]⟩ := by
  have hlen : (List.replicate 256 0 ++ [1]).length = 257 := by
    rw [List.length_append, List.length_replicate, List.length_singleton]
  have hall : (List.replicate 256 0 ++ [1]).all (fun l => decide (l ≤ 15)) = true := by
    rw [List.all_eq_true]
    intro l hl
    rw [List.mem_append, List.mem_replicate, List.mem_singleton] at hl
    rcases hl with ⟨_, rfl⟩ | rfl <;> decide
  have hget : (List.replicate 256 0 ++ [1]).getD 256 0 = 1 := by
    rw [List.getD_eq_getElem?_getD, List.getElem?_append_right]
    · simp only [List.length_replicate, Nat.sub_self, List.getElem?_cons_zero, Option.getD_some]
    · rw [List.length_replicate]; exact Nat.le_refl 256
  have hnz : countNonZero (List.replicate 256 0 ++ [1]) = 1 := by
    rw [countNonZero_append, countNonZero_replicate_zero]
    rfl
  have hbl1 : blCount (List.replicate 256 0 ++ [1]) 1 = 1 := by
    rw [blCount_append, blCount_replicate_ne 256 0 1 (by decide)]
    rfl
  have hbl_ge2 : ∀ l, 2 ≤ l → blCount (List.replicate 256 0 ++ [1]) l = 0 := by
    intro l hl
    rw [blCount_append, blCount_replicate_ne 256 0 l (by omega)]
    unfold blCount
    have h1l : (1 == l) = false := beq_false_of_ne (by omega)
    rw [h1l]
    rfl
  have hkraft_tail : ∀ (rem l avail : Nat),
      2 ≤ l →
      kraftCheckLoop (List.replicate 256 0 ++ [1]) rem l avail = some (avail * 2 ^ rem) := by
    intro rem
    induction rem with
    | zero =>
      intro l avail _
      simp only [kraftCheckLoop, Nat.pow_zero, Nat.mul_one]
    | succ rem' ih =>
      intro l avail hl
      unfold kraftCheckLoop
      rw [hbl_ge2 l hl]
      rw [ite_eq_left (Nat.zero_le _), Nat.sub_zero]
      rw [ih (l + 1) (2 * avail) (by omega)]
      have harith : 2 * avail * 2 ^ rem' = avail * 2 ^ (rem' + 1) := by
        calc 2 * avail * 2 ^ rem'
            = avail * 2 * 2 ^ rem' := by rw [Nat.mul_comm 2 avail]
          _ = avail * (2 * 2 ^ rem') := by rw [Nat.mul_assoc]
          _ = avail * (2 ^ rem' * 2) := by rw [Nat.mul_comm 2 (2 ^ rem')]
          _ = avail * 2 ^ (rem' + 1) := by rw [← Nat.pow_succ]
      rw [harith]
  have hkraft : kraftCheck (List.replicate 256 0 ++ [1]) 15 = some 16384 := by
    unfold kraftCheck kraftCheckLoop
    rw [hbl1, ite_eq_left (by decide : 1 ≤ 2 * 1)]
    rw [hkraft_tail 14 2 (2 * 1 - 1) (by decide)]
  have hval : validateLens .litLen (List.replicate 256 0 ++ [1]) = true := by
    unfold validateLens
    rw [hlen, hall, hget, hkraft, hnz, hbl1]
    decide
  have hassign1 : assignLevel 1 0 0 (List.replicate 256 0 ++ [1]) = (1, [⟨256, 1, 0⟩]) := by
    rw [assignLevel_append, assignLevel_replicate_ne 256 0 1 0 0 (by decide)]
    rw [List.length_replicate]
    rfl
  have hentries : buildCanonicalEntries (List.replicate 256 0 ++ [1]) 15 = [⟨256, 1, 0⟩] := by
    unfold buildCanonicalEntries buildCanonicalEntriesLoop
    rw [hassign1]
    dsimp only
    rw [buildCanonicalEntriesLoop_eq_nil_of_zero hbl_ge2 14 2 2 (by decide)]
    rfl
  unfold buildHuffTable
  rw [ite_eq_left hval]
  rw [maxBitsOf, hentries]

theorem decodeHuff_single_symbol_eob_zero {bitAt : Nat → Option Bool} {bitPos : Nat}
    (hb : bitAt bitPos = some false) :
    decodeHuff ⟨15, [⟨256, 1, 0⟩]⟩ bitAt bitPos = some (256, bitPos + 1) := by
  simp [decodeHuff, decodeHuffLoop, hb, findExactEntry]

theorem decodeHuff_single_symbol_eob_one {bitAt : Nat → Option Bool} {bitPos : Nat}
    (hb : bitAt bitPos = some true) :
    decodeHuff ⟨15, [⟨256, 1, 0⟩]⟩ bitAt bitPos = none := by
  have hno : ∀ (rem len acc bp : Nat), 1 ≤ len →
      decodeHuffLoop [⟨256, 1, 0⟩] bitAt rem len acc bp = none := by
    intro rem
    induction rem with
    | zero => intro _ _ _ _; rfl
    | succ rem' ih =>
      intro len acc bp hl
      unfold decodeHuffLoop
      cases bitAt bp with
      | none => rfl
      | some b =>
        have hlen : (1 == len + 1) = false := beq_false_of_ne (by omega)
        simp only [findExactEntry, hlen, Bool.false_and, Bool.false_eq_true, ↓reduceIte]
        exact ih (len + 1) (acc * 2 + (if b then 1 else 0)) (bp + 1) (by omega)
  unfold decodeHuff
  unfold decodeHuffLoop
  rw [hb]
  simp only [findExactEntry]
  exact hno 14 1 1 (bitPos + 1) (Nat.le_refl 1)

/-- RFC 1951 §3.2.6 fixed Huffman literal/length code lengths (288 symbols). -/
def fixedLitLenLens : List Nat :=
  List.replicate 144 8 ++ List.replicate 112 9 ++ List.replicate 24 7 ++ List.replicate 8 8

/-- The RFC 1951 fixed literal/length code lengths are strictly Kraft-complete. -/
theorem fixedLitLenLens_kraft_complete : kraftCheck fixedLitLenLens 15 = some 0 := by
  decide +kernel

end Upigz.Huffman

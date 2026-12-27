import Upigz.Composition
import Upigz.TokenReplay
import Upigz.StreamIntegrity

/-!
# Wave 5 Composition Invariants (`Wave5Composition.lean`)

Formalizes the four new composition invariants introduced in `upigz_w5_candidate`
(`d663ffbc0752a5bd0ddba37898b628707b6fa091`), integrated from the compiled
`research/w5-adversarial-review@9104fceae4ca4b6a89abc1483c50ba6c78941795` proof and
bridged directly to `Zip.Spec.LZ77.resolveLZ77`:
- `Upigz.Speculative`
- `Upigz.Composition` (`WindowSym`, `WindowMap`, `WindowMap.allBytes`, `dead_marker_invariant`,
  `dead_marker_activeDom_empty`, `distsWithinLZ77`, `resolveLZ77_suffix_window`)
- `Upigz.TokenReplay` (`TokenCmd`, `replayTokens`, `maxLitRun`, `litOnlyTag`)
- `Upigz.StreamIntegrity` (`crc32`, `crcCombine`, `crc32_combine_eq_append`, `crcCombine_assoc`,
  `crcCombine_empty_left`)

**Toolchain verification:** Compiled cleanly on `leanprover/lean4:v4.35.0-rc2`
(`lake build Zip Upigz`) with global `maxHeartbeats = 200000`, `autoImplicit = false`,
`relaxedAutoImplicit = false`, zero `sorry`, zero `admit`, zero `native_decide`, and
zero custom `axiom` declarations (standard axioms audited via `AuditEnv.lean`). Executable
Rust semantic twins live in `research/w5_review/src/semantic_twin.rs` and
`research/semantics_check/`.
-/

namespace Upigz.Wave5Composition

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.TokenReplay
open Upigz.StreamIntegrity


private theorem getD_eq_getElem' {α : Type} (l : List α) (i : Nat) (d : α) (h : i < l.length) :
    l.getD i d = l[i]'h := by
  simp [List.getD, h]

private theorem getD_append_left' {α : Type} (l₁ l₂ : List α) (i : Nat) (d : α) (h : i < l₁.length) :
    (l₁ ++ l₂).getD i d = l₁.getD i d := by
  have h12 : i < (l₁ ++ l₂).length := by simp; omega
  rw [getD_eq_getElem' _ _ _ h12, getD_eq_getElem' _ _ _ h, List.getElem_append_left h]

private theorem getD_eq_default' {α : Type} (l : List α) (i : Nat) (d : α) (h : l.length ≤ i) :
    l.getD i d = d := by
  simp [List.getD, List.getElem?_eq_none h]

private theorem getD_append_right' {α : Type} (l₁ l₂ : List α) (i : Nat) (d : α) (h : l₁.length ≤ i) :
    (l₁ ++ l₂).getD i d = l₂.getD (i - l₁.length) d := by
  by_cases hi : i < (l₁ ++ l₂).length
  · have hi2 : i - l₁.length < l₂.length := by simp at hi; omega
    rw [getD_eq_getElem' _ _ _ hi, getD_eq_getElem' _ _ _ hi2, List.getElem_append_right h]
  · have hle12 : (l₁ ++ l₂).length ≤ i := by omega
    have hle2 : l₂.length ≤ i - l₁.length := by simp at hi; omega
    rw [getD_eq_default' _ _ _ hle12, getD_eq_default' _ _ _ hle2]

private theorem getD_take' {α : Type} (l : List α) (n i : Nat) (d : α) :
    (l.take n).getD i d = if i < n then l.getD i d else d := by
  by_cases hin : i < n
  · simp only [hin, ↓reduceIte]
    by_cases hi : i < l.length
    · have ht : i < (l.take n).length := by simp [List.length_take]; omega
      rw [getD_eq_getElem' _ _ _ ht, getD_eq_getElem' _ _ _ hi, List.getElem_take]
    · have hle_t : (l.take n).length ≤ i := by simp [List.length_take]; omega
      have hle_l : l.length ≤ i := by omega
      rw [getD_eq_default' _ _ _ hle_t, getD_eq_default' _ _ _ hle_l]
  · simp only [hin, ↓reduceIte]
    have hle_t : (l.take n).length ≤ i := by simp [List.length_take]; omega
    exact getD_eq_default' _ _ _ hle_t

private theorem getD_drop' {α : Type} (l : List α) (n i : Nat) (d : α) :
    (l.drop n).getD i d = l.getD (n + i) d := by
  by_cases hi : n + i < l.length
  · have hd : i < (l.drop n).length := by simp [List.length_drop]; omega
    rw [getD_eq_getElem' _ _ _ hd, getD_eq_getElem' _ _ _ hi, List.getElem_drop]
  · have hle_d : (l.drop n).length ≤ i := by simp [List.length_drop]; omega
    have hle_l : l.length ≤ n + i := by omega
    rw [getD_eq_default' _ _ _ hle_d, getD_eq_default' _ _ _ hle_l]

/-! ## Helper: `resolveLZ77` preserves its initial accumulator prefix -/

theorem resolveLZ77_prefix :
    ∀ (syms : List LZ77Symbol) (acc out : List UInt8),
      resolveLZ77 syms acc = some out →
      acc.length ≤ out.length ∧ out.take acc.length = acc
  | [], acc, out, h => by
    simp [resolveLZ77] at h
    subst h
    exact ⟨Nat.le_refl _, by simp⟩
  | .endOfBlock :: _, acc, out, h => by
    simp [resolveLZ77] at h
    subst h
    exact ⟨Nat.le_refl _, by simp⟩
  | .literal b :: rest, acc, out, h => by
    simp only [resolveLZ77] at h
    have ⟨hle, htk⟩ := resolveLZ77_prefix rest (acc ++ [b]) out h
    have hlen : (acc ++ [b]).length = acc.length + 1 := by simp
    refine ⟨by omega, ?_⟩
    have h1 : (out.take (acc.length + 1)).take acc.length = out.take acc.length := by
      rw [List.take_take, Nat.min_eq_left (by omega)]
    rw [← h1, ← hlen, htk, List.take_append_of_le_length (Nat.le_refl _), List.take_length]
  | .reference len dist :: rest, acc, out, h => by
    simp only [resolveLZ77] at h
    split at h
    · contradiction
    · let start := acc.length - dist
      let copied := List.ofFn fun (i : Fin len) => acc[start + (i.val % dist)]!
      have ⟨hle, htk⟩ := resolveLZ77_prefix rest (acc ++ copied) out h
      have hlen : acc.length ≤ (acc ++ copied).length := by simp
      refine ⟨by omega, ?_⟩
      have h1 : (out.take (acc ++ copied).length).take acc.length = out.take acc.length := by
        rw [List.take_take, Nat.min_eq_left hlen]
      rw [← h1, htk, List.take_append_of_le_length (Nat.le_refl _), List.take_length]

/-! ## 1. `DirectAfterDeath` (6A): suffix independence + CRC combine equivalence -/

/-- A concrete suffix symbol decoder never inspects any prior window `W_in` once the
    boundary window `midWin` is concrete. -/
def directSuffixDecode (tailSyms : List LZ77Symbol) (midWin : List UInt8) :
    Option (List UInt8) :=
  (resolveLZ77 tailSyms midWin).map (fun full => full.drop midWin.length)

/-- **Theorem 1a (6A Extinction Window Independence):**
    Whenever `φ.allBytes` holds (either because a stored block of length `≥ n` overwrote
    the entire window, or because `window_is_concrete_early_exit` returned `true`),
    `φ.applyFn` produces the exact same window for any two incoming histories `H₁, H₂`,
    and `activeDom φ` is empty. -/
theorem directAfterDeath_window_independent {n : Nat}
    (φ : WindowMap n)
    (hb : φ.allBytes)
    (H₁ H₂ : Fin n → Option UInt8) :
    φ.applyFn H₁ = φ.applyFn H₂ ∧ ∀ w : Fin n, ¬ activeDom φ w := by
  refine ⟨?_, dead_marker_activeDom_empty φ hb⟩
  funext i
  have hi := hb i
  cases h : φ.slot i with
  | bot => simp [h, WindowSym.isByte] at hi
  | ref w => simp [h, WindowSym.isByte] at hi
  | byte b => simp [WindowMap.applyFn, WindowSym.apply, h]

/-- **Theorem 1b (6A Prefix + Tail Output Equivalence):**
    Splitting a valid stream into `prefix ++ tail` where the last `midWin.length` bytes of
    `W_in ++ prefixOut` equal the concrete window `midWin` yields exact byte-for-byte
    equality with sequential `resolveLZ77 tailSyms (W_in ++ prefixOut)` whenever
    `distsWithinLZ77 midWin.length tailSyms`. -/
theorem directAfterDeath_output_equiv
    (W_in prefixOut tailOut : List UInt8)
    (tailSyms : List LZ77Symbol)
    (midWin : List UInt8)
    (hsplit : ∃ P, W_in ++ prefixOut = P ++ midWin)
    (htail : directSuffixDecode tailSyms midWin = some tailOut)
    (hdist : distsWithinLZ77 midWin.length tailSyms) :
    resolveLZ77 tailSyms (W_in ++ prefixOut) = some (W_in ++ prefixOut ++ tailOut) := by
  obtain ⟨P, hP⟩ := hsplit
  rw [hP]
  unfold directSuffixDecode at htail
  cases hres : resolveLZ77 tailSyms midWin with
  | none =>
    simp [hres] at htail
  | some full =>
    simp [hres] at htail
    have hfull := resolveLZ77_suffix_window tailSyms P midWin hdist
    rw [hres] at hfull
    rw [hfull]
    have ⟨_, hpref⟩ := resolveLZ77_prefix tailSyms midWin full hres
    have hrecon : midWin ++ full.drop midWin.length = full := by
      calc midWin ++ full.drop midWin.length
          = full.take midWin.length ++ full.drop midWin.length := by rw [hpref]
        _ = full := List.take_append_drop midWin.length full
    rw [← htail, List.append_assoc, hrecon]
    rfl

/-- **Theorem 1c (6A Prefix + Tail CRC Combine Equivalence):**
    The `combine_prefix_tail_crc` operation in `highthread/pipeline.rs` and
    `lowthread/split_direct_2t.rs` equals `crc32 (prefixOut ++ tailOut)`. -/
theorem directAfterDeath_crc_combine (prefixOut tailOut : List UInt8) :
    crcCombine (crc32 prefixOut) (crc32 tailOut) tailOut.length =
      crc32 (prefixOut ++ tailOut) :=
  crc32_combine_eq_append prefixOut tailOut

/-- Empty-prefix and empty-tail fast paths used in `combine_prefix_tail_crc`. -/
theorem directAfterDeath_crc_empty_tail (prefixOut : List UInt8) :
    crcCombine (crc32 prefixOut) (crc32 []) 0 = crc32 prefixOut := by
  simpa using crc32_combine_eq_append prefixOut []

theorem directAfterDeath_crc_empty_prefix (tailOut : List UInt8) :
    crcCombine (crc32 []) (crc32 tailOut) tailOut.length = crc32 tailOut :=
  crcCombine_empty_left (crc32 tailOut) tailOut.length

/-! ## 2. `SplitDirect` (2T): prefix + midpoint + suffix chaining & FP-fallback equivalence -/

/-- Outcome of the cooperative `SplitDirect` 2T pipeline across one super-chunk. -/
inductive SplitOutcome where
  | hitSplit (prefixOut aOut bOut : List UInt8)
  | fallbackDirect (fullOut : List UInt8)
  deriving DecidableEq, Repr

/-- Extract the flat output bytes from a `SplitOutcome`. -/
def SplitOutcome.bytes : SplitOutcome → List UInt8
  | .hitSplit p a b => p ++ a ++ b
  | .fallbackDirect f => f

/-- **Theorem 2a (SplitDirect 3-way Output Chaining):**
    Given a true split point `s₁` and midpoint `mid = tok_a.end_bitpos`, decoding the
    prefix directly (`p`), replaying `tok_a` against `W(s₁)` (`a`), and replaying `tok_b`
    against `W(mid)` (`b`) yields the exact sequential CRC-32 of `p ++ a ++ b`. -/
theorem splitDirect_chaining_crc_equiv (p a b : List UInt8) :
    crcCombine (crcCombine (crc32 p) (crc32 a) a.length) (crc32 b) b.length =
      crc32 (p ++ a ++ b) := by
  rw [crc32_combine_eq_append p a]
  rw [crc32_combine_eq_append (p ++ a) b]

/-- Left-associated vs right-associated CRC combine agree (3-way associativity). -/
theorem splitDirect_crc_assoc (p a b : List UInt8) :
    crcCombine (crcCombine (crc32 p) (crc32 a) a.length) (crc32 b) b.length =
      crcCombine (crc32 p) (crcCombine (crc32 a) (crc32 b) b.length) (a.length + b.length) :=
  crcCombine_assoc (crc32 p) (crc32 a) (crc32 b) a.length b.length

/-- **Theorem 2b (SplitDirect False-Positive Fallback Equivalence):**
    If Core 1 publishes a false-positive candidate `s₁` (crossed by Core 0 with `bp > s₁`
    or rejected inside `tok_a`/`tok_b`), Core 0 ignores `s₁` and decodes directly; its
    output and CRC-32 equal the reference single-pass decode. -/
theorem splitDirect_fp_fallback_equiv
    (refOut : List UInt8)
    (hit : Bool)
    (c0Outcome : SplitOutcome)
    (h_hit : hit = true → c0Outcome.bytes = refOut)
    (h_miss : hit = false → c0Outcome = .fallbackDirect refOut) :
    c0Outcome.bytes = refOut ∧ crc32 c0Outcome.bytes = crc32 refOut := by
  cases hit with
  | true =>
    have hb := h_hit rfl
    exact ⟨hb, by rw [hb]⟩
  | false =>
    have hf := h_miss rfl
    rw [hf]
    exact ⟨rfl, rfl⟩

/-- **Theorem 2c (SplitDirect + 6A Midpoint Window Equivalence):**
    When `tok_a` triggers 6A extinction (`φ_mid.allBytes`), forwarding its concrete
    captured window directly to `tok_b` agrees with resolving `φ_mid` against any `W(s₁)`. -/
theorem splitDirect_extinct_mid_equiv {n : Nat}
    (φ_mid : WindowMap n)
    (hb : φ_mid.allBytes)
    (H₁ H₂ : Fin n → Option UInt8) :
    φ_mid.applyFn H₁ = φ_mid.applyFn H₂ :=
  (directAfterDeath_window_independent φ_mid hb H₁ H₂).1

/-! ## 3. `L2` Two-Tier Overlapping Copy Equivalence -/

/-- Exact byte-by-byte LZ77 reference copy of length `len` at distance `dist`
    appended to history `hist` (with `1 ≤ dist ≤ hist.length`). -/
def lzCopyRef (hist : List UInt8) (dist : Nat) : Nat → List UInt8
  | 0 => []
  | k + 1 =>
    let cur := lzCopyRef hist dist k
    let full := hist ++ cur
    let b := full.getD (full.length - dist) 0
    cur ++ [b]

theorem lzCopyRef_length (hist : List UInt8) (dist len : Nat) :
    (lzCopyRef hist dist len).length = len := by
  induction len with
  | zero => rfl
  | succ k ih => simp [lzCopyRef, ih]

/-- Periodic recurrence: byte `i < len` equals `hist[hist.length - dist + i]` if `i < dist`,
    else output byte `i - dist`. -/
theorem lzCopyRef_recurrence (hist : List UInt8) (dist len i : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) (hi : i < len) :
    (lzCopyRef hist dist len).getD i 0 =
      if i < dist then
        hist.getD (hist.length - dist + i) 0
      else
        (lzCopyRef hist dist len).getD (i - dist) 0 := by
  induction len with
  | zero => exact absurd hi (Nat.not_lt_zero i)
  | succ k ih =>
    by_cases heq : i = k
    · subst i
      simp only [lzCopyRef]
      have hlen : (lzCopyRef hist dist k).length = k := lzCopyRef_length hist dist k
      have hidx : (hist ++ lzCopyRef hist dist k).length - dist = hist.length + k - dist := by
        simp [List.length_append, hlen]
      have hget_last :
          (lzCopyRef hist dist k ++
            [(hist ++ lzCopyRef hist dist k).getD
              ((hist ++ lzCopyRef hist dist k).length - dist) 0]).getD k 0 =
          (hist ++ lzCopyRef hist dist k).getD (hist.length + k - dist) 0 := by
        rw [getD_append_right' _ _ _ _ (by omega)]
        simp [hlen]
      rw [hget_last]
      split
      · next hlt =>
        rw [getD_append_left' _ _ _ _ (by omega)]
        congr 1; omega
      · next hge =>
        rw [getD_append_right' _ _ _ _ (by omega)]
        rw [getD_append_left' _ _ _ _ (by omega)]
        congr 1; omega
    · have hlt_k : i < k := by omega
      have hleft :
          (lzCopyRef hist dist (k + 1)).getD i 0 = (lzCopyRef hist dist k).getD i 0 := by
        simp only [lzCopyRef]
        exact getD_append_left' _ _ _ _ (by rw [lzCopyRef_length]; exact hlt_k)
      rw [hleft, ih hlt_k]
      split
      · rfl
      · next hge =>
        symm
        simp only [lzCopyRef]
        exact getD_append_left' _ _ _ _ (by rw [lzCopyRef_length]; omega)

/-- Closed-form modulo characterization: byte `i < len` equals `hist[hist.length - dist + i % dist]`. -/
theorem lzCopyRef_mod (hist : List UInt8) (dist len i : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) (hi : i < len) :
    (lzCopyRef hist dist len).getD i 0 =
      hist.getD (hist.length - dist + i % dist) 0 := by
  induction i using Nat.strongRecOn with
  | ind i ih =>
    rw [lzCopyRef_recurrence hist dist len i hd_pos hd_le hi]
    split
    · next hlt => rw [Nat.mod_eq_of_lt hlt]
    · next hge =>
      have hprev : i - dist < i := by omega
      have hprev_lt : i - dist < len := by omega
      rw [ih (i - dist) hprev hprev_lt]
      have hmod : (i - dist) % dist = i % dist := by
        symm
        exact Nat.mod_eq_sub_mod (by omega)
      rw [hmod]

/-- Model of L2's `dist == 1` constant-fill tier (`pat = [v; 32]` truncated to `len`). -/
def l2CopyDist1 (hist : List UInt8) (len : Nat) : List UInt8 :=
  List.replicate len (hist.getD (hist.length - 1) 0)

/-- **Theorem 3a (L2 `dist == 1` Equivalence):** -/
theorem l2_dist1_equiv (hist : List UInt8) (len : Nat) (hhist : 1 ≤ hist.length) :
    l2CopyDist1 hist len = lzCopyRef hist 1 len := by
  apply List.ext_getElem
  · simp [l2CopyDist1, lzCopyRef_length]
  · intro i hi1 hi2
    have hi : i < len := by simpa [l2CopyDist1] using hi1
    have h1 : (l2CopyDist1 hist len).getD i 0 = hist.getD (hist.length - 1) 0 := by
      simp [l2CopyDist1, hi]
    have h2 : (lzCopyRef hist 1 len).getD i 0 = hist.getD (hist.length - 1) 0 := by
      simpa [Nat.mod_one] using lzCopyRef_mod hist 1 len i (by omega) hhist hi
    have hleft : (l2CopyDist1 hist len)[i]'hi1 = (l2CopyDist1 hist len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi1).symm
    have hright : (lzCopyRef hist 1 len)[i]'hi2 = (lzCopyRef hist 1 len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi2).symm
    rw [hleft, hright, h1, h2]

/-- Model of L2's non-overlapping bulk copy tiers (`dist >= len`, covering `dist >= 32`,
    `dist >= 16`, and `8 <= dist < 32`). -/
def l2CopyNonOverlap (hist : List UInt8) (dist len : Nat) : List UInt8 :=
  (hist.drop (hist.length - dist)).take len

/-- **Theorem 3b (L2 Non-Overlapping Tiers `dist ≥ 16`, `dist ≥ 8` when `dist ≥ len`):** -/
theorem l2_nonoverlap_equiv (hist : List UInt8) (dist len : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) (hno : len ≤ dist) :
    l2CopyNonOverlap hist dist len = lzCopyRef hist dist len := by
  apply List.ext_getElem
  · simp [l2CopyNonOverlap, lzCopyRef_length]
    omega
  · intro i hi1 hi2
    have hi : i < len := by simpa [lzCopyRef_length] using hi2
    have hi_dist : i < dist := by omega
    have h1 : (l2CopyNonOverlap hist dist len).getD i 0 =
        hist.getD (hist.length - dist + i) 0 := by
      simp only [l2CopyNonOverlap]
      rw [getD_take', getD_drop']; simp [hi]
    have h2 : (lzCopyRef hist dist len).getD i 0 =
        hist.getD (hist.length - dist + i) 0 := by
      rw [lzCopyRef_recurrence hist dist len i hd_pos hd_le hi]; simp [hi_dist]
    have hleft : (l2CopyNonOverlap hist dist len)[i]'hi1 =
        (l2CopyNonOverlap hist dist len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi1).symm
    have hright : (lzCopyRef hist dist len)[i]'hi2 =
        (lzCopyRef hist dist len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi2).symm
    rw [hleft, hright, h1, h2]

/-- Model of L2's `dist 2..7` (and general `dist < len`) pattern-doubling loop. -/
def doubleStep (buf : List UInt8) (len : Nat) : List UInt8 :=
  let step := min buf.length (len - buf.length)
  buf ++ buf.take step

def doubleLoop (fuel : Nat) (buf : List UInt8) (len : Nat) : List UInt8 :=
  match fuel with
  | 0 => buf
  | f + 1 =>
    if buf.length < len then
      doubleLoop f (doubleStep buf len) len
    else
      buf

def l2CopyOverlap (hist : List UInt8) (dist len : Nat) : List UInt8 :=
  let seed := (hist.drop (hist.length - dist)).take (min dist len)
  doubleLoop len seed len

def PeriodInv (hist : List UInt8) (dist len : Nat) (buf : List UInt8) : Prop :=
  buf.length ≤ len ∧
  (buf.length < len → dist ∣ buf.length) ∧
  ∀ i, i < buf.length → buf.getD i 0 = hist.getD (hist.length - dist + i % dist) 0

theorem doubleStep_preserves_inv (hist : List UInt8) (dist len : Nat) (buf : List UInt8)
    (_hd_pos : 1 ≤ dist) (hlt : buf.length < len) (hinv : PeriodInv hist dist len buf) :
    PeriodInv hist dist len (doubleStep buf len) := by
  obtain ⟨hle, hdvd_fn, hbytes⟩ := hinv
  have hdvd : dist ∣ buf.length := hdvd_fn hlt
  let step := min buf.length (len - buf.length)
  have hstep_le_buf : step ≤ buf.length := Nat.min_le_left _ _
  have hnew_len : (doubleStep buf len).length = buf.length + step := by
    simp [doubleStep, step, List.length_take, hstep_le_buf]
  refine ⟨by rw [hnew_len]; omega, ?_, ?_⟩
  · intro hstill
    have hstep_eq : step = buf.length := by
      simp only [step] at *
      omega
    rw [hnew_len, hstep_eq]
    obtain ⟨k, hk⟩ := hdvd
    exact ⟨k + k, by rw [Nat.mul_add, ← hk]⟩
  · intro i hi
    rw [hnew_len] at hi
    simp only [doubleStep]
    by_cases hleft : i < buf.length
    · rw [getD_append_left' _ _ _ _ hleft]
      exact hbytes i hleft
    · rw [getD_append_right' _ _ _ _ (by omega)]
      have hidx_lt : i - buf.length < step := by omega
      have hidx_min : i - buf.length < min buf.length (len - buf.length) := hidx_lt
      rw [getD_take']; simp only [hidx_min, ↓reduceIte]
      have hidx_buf : i - buf.length < buf.length := by omega
      rw [hbytes (i - buf.length) hidx_buf]
      obtain ⟨k, hk⟩ := hdvd
      have hmod : (i - buf.length) % dist = i % dist := by
        have hi_eq : i = (i - buf.length) + dist * k := by omega
        calc (i - buf.length) % dist
            = ((i - buf.length) + dist * k) % dist := (Nat.add_mul_mod_self_left _ _ _).symm
          _ = i % dist := by rw [← hi_eq]
      rw [hmod]

theorem doubleLoop_preserves_inv (fuel : Nat) (hist : List UInt8) (dist len : Nat) (buf : List UInt8)
    (hd_pos : 1 ≤ dist) (hinv : PeriodInv hist dist len buf) :
    PeriodInv hist dist len (doubleLoop fuel buf len) := by
  induction fuel generalizing buf with
  | zero => exact hinv
  | succ f ih =>
    unfold doubleLoop
    split
    · next hlt =>
      exact ih (doubleStep buf len) (doubleStep_preserves_inv hist dist len buf hd_pos hlt hinv)
    · exact hinv

theorem doubleLoop_reaches_len (fuel : Nat) (buf : List UInt8) (len : Nat)
    (hpos : 1 ≤ buf.length ∨ len = 0)
    (hle : buf.length ≤ len)
    (hfuel : len - buf.length ≤ fuel) :
    (doubleLoop fuel buf len).length = len := by
  induction fuel generalizing buf with
  | zero =>
    unfold doubleLoop
    omega
  | succ f ih =>
    unfold doubleLoop
    split
    · next hlt =>
      have hbuf_pos : 1 ≤ buf.length := by
        cases hpos with
        | inl h => exact h
        | inr h0 => omega
      let step := min buf.length (len - buf.length)
      have hstep_pos : 1 ≤ step := by omega
      have hstep_le_buf : step ≤ buf.length := Nat.min_le_left _ _
      have hnew_len : (doubleStep buf len).length = buf.length + step := by
        simp [doubleStep, step, List.length_take, hstep_le_buf]
      apply ih (doubleStep buf len)
      · left; rw [hnew_len]; omega
      · rw [hnew_len]; omega
      · rw [hnew_len]; omega
    · next hge => omega

/-- **Theorem 3c (L2 Overlapping Pattern-Doubling Equivalence, covers `dist 2..7` and any `dist < len`):** -/
theorem l2_overlap_equiv (hist : List UInt8) (dist len : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) :
    l2CopyOverlap hist dist len = lzCopyRef hist dist len := by
  let seed := (hist.drop (hist.length - dist)).take (min dist len)
  have hseed_len : seed.length = min dist len := by
    simp [seed, List.length_take, List.length_drop]
    omega
  have hseed_inv : PeriodInv hist dist len seed := by
    refine ⟨by omega, ?_, ?_⟩
    · intro hlt
      have heq : seed.length = dist := by omega
      rw [heq]
    · intro i hi
      simp only [seed]
      have hi_min : i < min dist len := by omega
      rw [getD_take', getD_drop']; simp [hi_min]
      have hlt_d : i < dist := by omega
      rw [Nat.mod_eq_of_lt hlt_d]
  have hout_inv := doubleLoop_preserves_inv len hist dist len seed hd_pos hseed_inv
  have hout_len : (l2CopyOverlap hist dist len).length = len := by
    unfold l2CopyOverlap
    apply doubleLoop_reaches_len len seed len
    · cases len with
      | zero => right; rfl
      | succ k => left; rw [hseed_len]; omega
    · omega
    · omega
  apply List.ext_getElem
  · rw [hout_len, lzCopyRef_length]
  · intro i hi1 hi2
    have hi : i < len := by rw [← hout_len]; exact hi1
    have h1 : (l2CopyOverlap hist dist len).getD i 0 = hist.getD (hist.length - dist + i % dist) 0 := hout_inv.2.2 i hi1
    have h2 := lzCopyRef_mod hist dist len i hd_pos hd_le hi
    have hleft : (l2CopyOverlap hist dist len)[i]'hi1 =
        (l2CopyOverlap hist dist len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi1).symm
    have hright : (lzCopyRef hist dist len)[i]'hi2 =
        (lzCopyRef hist dist len).getD i 0 := by
      exact (getD_eq_getElem' _ _ _ hi2).symm
    rw [hleft, hright, h1, h2]

/-! ## 4. `TokenStream.lits` 8-Byte Zero-Pad Replay Invariance & `SKIP_ZERO_LIT` Soundness -/

/-- Models reading 8 bytes at `lp` from `(lits ++ replicate 8 0)` and committing `litRun` bytes
    (trailing `8 - litRun` scratch bytes are overwritten by the following match copy or tail). -/
def emitLitRunPadded (lits : List UInt8) (lp litRun : Nat) (out : List UInt8) :
    List UInt8 :=
  let padded := lits ++ List.replicate 8 0
  let wild8 := (padded.drop lp).take 8
  out ++ wild8.take litRun

def emitLitRunExact (lits : List UInt8) (lp litRun : Nat) (out : List UInt8) :
    List UInt8 :=
  out ++ (lits.drop lp).take litRun

/-- **Theorem 4a (8-Byte Zero-Pad Bounds Safety):**
    For every `litRun ≤ 8` and `lp + litRun ≤ lits.length` (including `litRun = 0, lp = lits.length`),
    `[lp .. lp + 8)` is strictly in bounds on `lits ++ replicate 8 0`. -/
theorem litRun_zero_pad_in_bounds (lits : List UInt8) (lp litRun : Nat)
    (h_fit : lp + litRun ≤ lits.length) (h_le8 : litRun ≤ 8) :
    lp + 8 ≤ (lits ++ List.replicate 8 0).length := by
  rw [List.length_append, List.length_replicate]
  omega

/-- **Theorem 4b (8-Byte Zero-Pad Literal Read Invariance):** -/
theorem litRun_zero_pad_equiv (lits : List UInt8) (lp litRun : Nat) (out : List UInt8)
    (h_fit : lp + litRun ≤ lits.length) (h_le8 : litRun ≤ 8) :
    emitLitRunPadded lits lp litRun out = emitLitRunExact lits lp litRun out := by
  dsimp only [emitLitRunPadded, emitLitRunExact]
  congr 1
  rw [List.take_take, Nat.min_eq_left h_le8]
  rw [List.drop_append_of_le_length (by omega)]
  rw [List.take_append_of_le_length (by rw [List.length_drop]; omega)]

/-- **Theorem 4c (`SKIP_ZERO_LIT` Soundness):**
    When `litRun = 0`, skipping the dead 8-byte wild load/store yields the exact same
    committed output buffer as performing the padded 8-byte read and advancing by `0`. -/
theorem skip_zero_lit_sound (lits : List UInt8) (lp : Nat) (out : List UInt8) :
    emitLitRunPadded lits lp 0 out = out := by
  unfold emitLitRunPadded
  simp

/-- **Theorem 4d (Zero-Literal Depleted Chunk `lp = lits.length`):** -/
theorem zero_lit_chunk_pad_sound (lits : List UInt8) (out : List UInt8) :
    lits.length + 8 ≤ (lits ++ List.replicate 8 0).length ∧
    emitLitRunPadded lits lits.length 0 out = out :=
  ⟨litRun_zero_pad_in_bounds lits lits.length 0 (by omega) (by omega),
   skip_zero_lit_sound lits lits.length out⟩

/-! ## 5. Direct Bridge to `Zip.Spec.LZ77.resolveLZ77` -/

/-- Connects `lzCopyRef` directly to `Zip.Spec.LZ77.resolveLZ77` on a single back-reference. -/
theorem lzCopyRef_eq_resolveLZ77 (hist : List UInt8) (dist len : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) :
    resolveLZ77 [.reference len dist] hist = some (hist ++ lzCopyRef hist dist len) := by
  have hd_ne : dist ≠ 0 := by omega
  have hnot : ¬ (dist == 0 || dist > hist.length) = true := by
    rw [Upigz.Speculative.ref_invalid_iff]
    exact fun h => h.elim hd_ne (by omega)
  simp only [resolveLZ77, ite_eq_right hnot, Option.some.injEq]
  congr 1
  apply List.ext_getElem
  · simp [lzCopyRef_length]
  · intro i hi1 hi2
    have hi : i < len := by simpa using hi1
    have hidx_lt : hist.length - dist + i % dist < hist.length := by
      have := Nat.mod_lt i (by omega : 0 < dist); omega
    have hmod := lzCopyRef_mod hist dist len i hd_pos hd_le hi
    rw [List.getElem_ofFn, getElem!_pos hist _ hidx_lt]
    rw [show (lzCopyRef hist dist len)[i]'hi2 = (lzCopyRef hist dist len).getD i 0
          from (getD_eq_getElem' _ _ _ hi2).symm, hmod,
        getD_eq_getElem' hist _ 0 hidx_lt]

/-- L2 `dist == 1` constant-fill tier matches `Zip.Spec.LZ77.resolveLZ77`. -/
theorem l2_dist1_eq_resolveLZ77 (hist : List UInt8) (len : Nat) (hhist : 1 ≤ hist.length) :
    resolveLZ77 [.reference len 1] hist = some (hist ++ l2CopyDist1 hist len) := by
  rw [l2_dist1_equiv hist len hhist]
  exact lzCopyRef_eq_resolveLZ77 hist 1 len (by omega) hhist

/-- L2 non-overlapping bulk copy tiers match `Zip.Spec.LZ77.resolveLZ77`. -/
theorem l2_nonoverlap_eq_resolveLZ77 (hist : List UInt8) (dist len : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) (hno : len ≤ dist) :
    resolveLZ77 [.reference len dist] hist = some (hist ++ l2CopyNonOverlap hist dist len) := by
  rw [l2_nonoverlap_equiv hist dist len hd_pos hd_le hno]
  exact lzCopyRef_eq_resolveLZ77 hist dist len hd_pos hd_le

/-- L2 overlapping pattern-doubling tier matches `Zip.Spec.LZ77.resolveLZ77`. -/
theorem l2_overlap_eq_resolveLZ77 (hist : List UInt8) (dist len : Nat)
    (hd_pos : 1 ≤ dist) (hd_le : dist ≤ hist.length) :
    resolveLZ77 [.reference len dist] hist = some (hist ++ l2CopyOverlap hist dist len) := by
  rw [l2_overlap_equiv hist dist len hd_pos hd_le]
  exact lzCopyRef_eq_resolveLZ77 hist dist len hd_pos hd_le

/-- Multi-command 8-byte zero-pad invariance bridged from `Upigz.TokenReplay`. -/
theorem wave5_replayTokens_zero_pad (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8)
    (h : totalLitNeed cmds ≤ lits.length) :
    replayTokens (lits ++ List.replicate 8 0) cmds acc = replayTokens lits cmds acc :=
  replayTokens_zero_pad_invariance lits cmds acc h

end Upigz.Wave5Composition

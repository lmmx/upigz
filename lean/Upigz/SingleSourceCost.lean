import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.TokenReplay

/-!
# Single-Source Cost Semantics for `upigz` (`Upigz.SingleSourceCost`)

Implements the single-source cost-semantics proposal from
`docs/journal/2026-12-29-performance-theory-gaps/implications.md` §4, combining:

1. **Decalf-style effectful cost monad (`CostRes`)**: cost ticks are emitted inside each
   primitive operational step and short-circuit on failure, so prefix costs are exact and
   phase erasure (`CostRes.erase`) is a monad morphism proved by structural induction
   (not `rfl` on a decoupled pair).
2. **Tagless-final operation vocabularies (`Lz77Alg`, `ReplayAlg`)**:
   - `runLZ77` is written once over `Lz77Alg M St` and instantiated with both the reference
     byte interpreter (`Option`) and the coupled Decalf counting interpreter
     (`CostRes ReplayCost`).
   - `runReplay` is written once over `ReplayAlg M St` and instantiated with **all three**
     interpreters:
     (a) reference byte interpreter (`M = Option`, `St = List UInt8 × List UInt8`),
     (b) coupled Decalf byte+cost interpreter (`M = CostRes ReplayCost`,
         `St = List UInt8 × List UInt8`), and
     (c) byte-free abstract distillate interpreter (`M = CostRes ReplayCost`,
         `St = Nat × Nat`, tracking only `(litsLen, accLen)` without reading/allocating bytes).
3. **Relational cost analysis**:
   - Cross-representation cost law relating `runLZ77` on `syms` to `runReplay` on
     `encodeSymbols syms` (identical erased output, exact byte/match cost agreement, exact
     command overhead `tokenCmds = matchCopies + sentinelCmds = cmds.length`).
   - Direct-After-Death (6A) concrete-suffix relational cost saving (for a concrete suffix
     already independent of incoming markers, comparing direct `runLZ77` vs tokenized
     `runReplay`).
4. **Checked semantic refinement of the 3-zone staged fast path (`runReplayZonedPacked`)**:
   - Operates on packed 32-bit command words (`List UInt32`) unpacked via
     `TokenReplay.unpackCmd`, proving `unpackCmd_valid` (`1 ≤ dist ≤ 32768`, `3 ≤ len ≤ 258`).
   - Mirrors the **sequential 3-loop topology** of safe Rust
     `replay_prefix_bce_crc_stripe`:
     - **Zone 1** (`zone1Loop`, `out.length < 32768`): window-straddling copy
       `copyMatchWithWindowSeq` using an explicit sequential wrap-around loop matching
       `tokens.rs:1509-1511` (`for i in 0..rem { out[o + from_win + i] = out[i]; }`).
     - **Zone 2** (`zone2Loop`, `out.length ≥ 32768`, `out.length ≤ outSafe`, `lp ≤ litsSafe`):
       uses **checked 8-byte padded literal reads** (`readExact8 (lits ++ pad) lp`, where
       `8 ≤ pad.length` is genuinely required to avoid `none`!), breaks out to Zone 3 on
       `litRun > 8` margin overrun or `litOnly` past `outSafe`, and executes **real L2
       two-tier match copy** (`l2MatchCopy` with `dist ≥ 32` 32B-head+tail split,
       `8 ≤ dist < 32` overlapping 8B/16B head+tail writes, `dist == 1` RLE, and genuine
       **exponential doubling** `copyOverlapDouble` for `1 < dist < len`) with **NO**
       `dist == 0 || dist > out'.length` check and **NO** `copyMatchWithWindow` fallback!
     - **Zone 3** (`zone3Loop`): exact tail for remaining commands.
   - Includes exact final-state acceptance (`runReplayExact` / `runReplayZonedExact`) checking
     `lp == lits.length ∧ out.length == expectedOutLen` (rejecting trailing literals and
     output-length mismatch, matching `tokens.rs:1685-1687`).

## Checked Semantic Refinement vs Empirical Correspondence

What Lean checks here:
- Erasure of the counted computations recovers `resolveLZ77` and `replayTokens`.
- Ticks emitted during execution agree identically with `lz77Distillate` and
  `tokenReplayDistillate` on every successful execution, and with the byte-free
  `ReplayAlg` abstract interpreter on both succeeding and failing executions.
- The 3-zone staged fast-path algorithm (`runReplayZonedPacked`, with unchecked `dist` in
  Zone 2 justified by `unpackCmd_valid` + `out.length ≥ 32768`, checked 8-byte `readExact8`
  justified by `8 ≤ pad.length`, sequential window wrap-around, and exponential-doubling
  `l2MatchCopy`) refines `runReplay` in BOTH erased bytes and `ReplayCost` ticks.

What remains outside the Lean proof (established empirically or intentionally abstracted):
- Rust's `STRIPE = 65536` incremental CRC-32 hashing (on valid completed chunks, CRC covers
  all `outputBytes`; on mid-stream failure, striped CRC hashes only completed stripes).
- Rust's `PAD_LITS = true` optimization that defers the `lp > lits_len` check to the end of
  Zone 2 (agrees on all valid streams; can inspect later commands before rejecting on
  corrupted streams with short `lits`).
- Rust's fixed `[u8; 32768]` right-aligned window buffer representation (`window[32768 - hist_len..]`).
- That `rustc 1.99.1` + LLVM compiles the safe Rust `FastInterp` faithfully without codegen
  bugs or fast-path performance loss (verified via differential testing, `objdump`,
  Cachegrind, and local wall-clock timing).
- How `ReplayCost` counts map to hardware wall-clock time on the i9-10900K.

Zero `sorry`, zero `admit`, zero `native_decide`, zero `bv_decide`, and zero custom axioms.
-/

namespace Upigz.SingleSourceCost

open Deflate.Spec
open Upigz.Speculative
open Upigz.TokenReplay

/-! ## 1. Commutative Resource Monoid (`CostMonoid` & `ReplayCost`) -/

/-- Commutative monoid of abstract execution costs (Decalf cost algebra). -/
class CostMonoid (C : Type) where
  zero      : C
  add       : C → C → C
  add_assoc : ∀ a b c : C, add (add a b) c = add a (add b c)
  zero_add  : ∀ a : C, add zero a = a
  add_zero  : ∀ a : C, add a zero = a
  add_comm  : ∀ a b : C, add a b = add b a

/-- Exact integer resource counters for LZ77 resolution and split-lane token replay.

    Mapping to `distillate/src/decoder.rs::CostOps`:
    - `litBytes`        ↔ `token_lit_bytes` (or `lit_syms` for LZ77)
    - `matchCopies`     ↔ `replay_match_copies` (or `match_syms` for LZ77)
    - `matchBytes`      ↔ `match_bytes`
    - `longMatchCopies` ↔ `replay_long_copies` (`32 ≤ len`, matching `decoder.rs:1939`;
                          note `l2_copy.rs:129` branches on `len > 32`)
    - `overlapMatchCopies`: additional structural observable (`dist < len`, absent in `decoder.rs`)
    - `tokenCmds`       ↔ `token_cmds`
    - `sentinelCmds`    ↔ `sentinel_cmds`
    - `outputBytes`     ↔ `output_bytes` (equals `crc_bytes` on every completed valid chunk) -/
@[ext]
structure ReplayCost where
  litBytes           : Nat := 0
  matchCopies        : Nat := 0
  matchBytes         : Nat := 0
  longMatchCopies    : Nat := 0
  overlapMatchCopies : Nat := 0
  tokenCmds          : Nat := 0
  sentinelCmds       : Nat := 0
  outputBytes        : Nat := 0
  deriving Repr, DecidableEq, Inhabited

def ReplayCost.zero : ReplayCost := {}

def ReplayCost.add (a b : ReplayCost) : ReplayCost where
  litBytes           := a.litBytes + b.litBytes
  matchCopies        := a.matchCopies + b.matchCopies
  matchBytes         := a.matchBytes + b.matchBytes
  longMatchCopies    := a.longMatchCopies + b.longMatchCopies
  overlapMatchCopies := a.overlapMatchCopies + b.overlapMatchCopies
  tokenCmds          := a.tokenCmds + b.tokenCmds
  sentinelCmds       := a.sentinelCmds + b.sentinelCmds
  outputBytes        := a.outputBytes + b.outputBytes

theorem replayCost_add_assoc (a b c : ReplayCost) :
    ReplayCost.add (ReplayCost.add a b) c = ReplayCost.add a (ReplayCost.add b c) := by
  cases a; cases b; cases c
  simp [ReplayCost.add, Nat.add_assoc]

theorem replayCost_zero_add (a : ReplayCost) :
    ReplayCost.add ReplayCost.zero a = a := by
  cases a
  simp [ReplayCost.add, ReplayCost.zero]

theorem replayCost_add_zero (a : ReplayCost) :
    ReplayCost.add a ReplayCost.zero = a := by
  cases a
  simp [ReplayCost.add, ReplayCost.zero]

theorem replayCost_add_comm (a b : ReplayCost) :
    ReplayCost.add a b = ReplayCost.add b a := by
  cases a; cases b
  simp [ReplayCost.add, Nat.add_comm]

instance : CostMonoid ReplayCost where
  zero      := ReplayCost.zero
  add       := ReplayCost.add
  add_assoc := replayCost_add_assoc
  zero_add  := replayCost_zero_add
  add_zero  := replayCost_add_zero
  add_comm  := replayCost_add_comm

/-- Primitive cost tick for a single LZ77 literal byte. -/
def ReplayCost.tickLiteral : ReplayCost :=
  { litBytes := 1, outputBytes := 1 }

/-- Primitive cost tick for a run of `k` literal bytes (also used as prefix tick when a
    `matchCmd`'s literals succeed before an invalid back-reference distance fails). -/
def ReplayCost.tickLitRun (k : Nat) : ReplayCost :=
  { litBytes := k, outputBytes := k }

/-- Primitive cost tick for a `litOnly k` token sentinel command. -/
def ReplayCost.tickLitOnlyCmd (k : Nat) : ReplayCost :=
  { litBytes := k, tokenCmds := 1, sentinelCmds := 1, outputBytes := k }

/-- Primitive cost tick for an LZ77 back-reference match `(len, dist)`. -/
def ReplayCost.tickMatch (len dist : Nat) : ReplayCost :=
  { matchCopies        := 1
    matchBytes         := len
    longMatchCopies    := if 32 ≤ len then 1 else 0
    overlapMatchCopies := if dist < len then 1 else 0
    outputBytes        := len }

/-- Primitive cost tick for a `matchCmd k len dist` token command. -/
def ReplayCost.tickMatchCmd (k len dist : Nat) : ReplayCost :=
  { litBytes           := k
    matchCopies        := 1
    matchBytes         := len
    longMatchCopies    := if 32 ≤ len then 1 else 0
    overlapMatchCopies := if dist < len then 1 else 0
    tokenCmds          := 1
    sentinelCmds       := 0
    outputBytes        := k + len }

/-- `tickMatchCmd` decomposes cleanly into literal run + 1 command header + match copy. -/
theorem tickMatchCmd_decomp (k len dist : Nat) :
    ReplayCost.tickMatchCmd k len dist =
      ReplayCost.add (ReplayCost.tickLitRun k)
        (ReplayCost.add { tokenCmds := 1 } (ReplayCost.tickMatch len dist)) := by
  simp [ReplayCost.tickMatchCmd, ReplayCost.tickLitRun, ReplayCost.tickMatch, ReplayCost.add]

/-! ## 2. Decalf-Style Cost-Effect Monad (`CostRes`) & Phase Erasure -/

/-- Partial cost-bearing computation result: either succeeds with `(val, cost)` or fails
    after incurring the exact prefix `cost` of operations completed before failure. -/
inductive CostRes (C α : Type) where
  | ok   (val : α) (cost : C)
  | fail (cost : C)
  deriving Repr, DecidableEq

namespace CostRes

def pure {C α : Type} [CostMonoid C] (a : α) : CostRes C α :=
  .ok a CostMonoid.zero

def failWith {C α : Type} [CostMonoid C] (c : C := CostMonoid.zero) : CostRes C α :=
  .fail c

def step {C : Type} (c : C) : CostRes C Unit :=
  .ok () c

def bind {C α β : Type} [CostMonoid C] (m : CostRes C α) (f : α → CostRes C β) : CostRes C β :=
  match m with
  | .fail c => .fail c
  | .ok a c1 =>
    match f a with
    | .ok b c2 => .ok b (CostMonoid.add c1 c2)
    | .fail c2 => .fail (CostMonoid.add c1 c2)

/-- Extensional phase (Decalf erasure): drops all cost annotations, leaving pure behavior. -/
def erase {C α : Type} : CostRes C α → Option α
  | .ok a _ => some a
  | .fail _ => none

/-- Cost projection: extracts the accumulated cost (total on success, prefix on failure). -/
def cost {C α : Type} : CostRes C α → C
  | .ok _ c => c
  | .fail c => c

/-- Map the value carried by a `CostRes`, preserving exact cost on both `ok` and `fail`. -/
def mapVal {C α β : Type} (f : α → β) : CostRes C α → CostRes C β
  | .ok a c => .ok (f a) c
  | .fail c => .fail c

theorem pure_bind {C α β : Type} [CostMonoid C] (a : α) (f : α → CostRes C β) :
    bind (pure a) f = f a := by
  unfold bind pure
  cases h : f a with
  | ok b c => simp [h, CostMonoid.zero_add]
  | fail c => simp [h, CostMonoid.zero_add]

theorem bind_pure {C α : Type} [CostMonoid C] (m : CostRes C α) :
    bind m pure = m := by
  unfold bind pure
  cases m with
  | ok a c => simp [CostMonoid.add_zero]
  | fail c => rfl

theorem bind_assoc {C α β γ : Type} [CostMonoid C]
    (m : CostRes C α) (f : α → CostRes C β) (g : β → CostRes C γ) :
    bind (bind m f) g = bind m (fun a => bind (f a) g) := by
  unfold bind
  cases m with
  | fail c1 => rfl
  | ok a c1 =>
    cases hf : f a with
    | fail c2 => simp [hf]
    | ok b c2 =>
      cases hg : g b with
      | fail c3 => simp [hf, hg, CostMonoid.add_assoc]
      | ok d c3 => simp [hf, hg, CostMonoid.add_assoc]

theorem step_add {C : Type} [CostMonoid C] (c1 c2 : C) :
    bind (step c1) (fun _ => step c2) = step (CostMonoid.add c1 c2) := rfl

@[simp] theorem erase_pure {C α : Type} [CostMonoid C] (a : α) :
    (pure (C := C) a).erase = some a := rfl

@[simp] theorem erase_step {C : Type} (c : C) :
    (step c).erase = some () := rfl

@[simp] theorem erase_fail {C α : Type} (c : C) :
    (CostRes.fail (α := α) c).erase = none := rfl

/-- Erasure is a monad morphism from `CostRes C` to `Option`. -/
theorem erase_bind {C α β : Type} [CostMonoid C] (m : CostRes C α) (f : α → CostRes C β) :
    (bind m f).erase = Option.bind m.erase (fun a => (f a).erase) := by
  cases m with
  | fail _ => rfl
  | ok a _ =>
    unfold bind erase
    cases hf : f a <;> simp [hf]

theorem mapVal_bind {C α β γ : Type} [CostMonoid C] (g : β → γ)
    (m : CostRes C α) (f : α → CostRes C β) :
    (bind m f).mapVal g = bind m (fun a => (f a).mapVal g) := by
  cases m with
  | fail _ => rfl
  | ok a _ =>
    unfold bind mapVal
    cases hf : f a <;> simp [hf]

theorem bind_ok_iff {C α β : Type} [CostMonoid C] (m : CostRes C α) (f : α → CostRes C β)
    (b : β) (c : C) :
    bind m f = .ok b c ↔
      ∃ a c1 c2, m = .ok a c1 ∧ f a = .ok b c2 ∧ c = CostMonoid.add c1 c2 := by
  constructor
  · intro h
    cases hm : m with
    | fail c1 => simp [bind, hm] at h
    | ok a c1 =>
      simp only [bind, hm] at h
      cases hf : f a with
      | fail c2 => simp [hf] at h
      | ok b' c2 =>
        simp only [hf, ok.injEq] at h
        obtain ⟨hb, hc⟩ := h
        exact ⟨a, c1, c2, rfl, hb ▸ hf, hc.symm⟩
  · rintro ⟨a, c1, c2, rfl, hf, rfl⟩
    simp [bind, hf]

theorem bind_ok_congr {C α β : Type} [CostMonoid C]
    (a : α) (c : C) (f g : α → CostRes C β) (h : f a = g a) :
    bind (.ok a c) f = bind (.ok a c) g := by
  simp [bind, h]

end CostRes

/-! ## 3. Tagless-Final LZ77 Vocabulary (`Lz77Alg`) & Non-Vacuous Erasure -/

/-- Shared modular-copy helper matching `Deflate.Spec.resolveLZ77`. -/
def lzCopy (acc : List UInt8) (len dist : Nat) : List UInt8 :=
  let start := acc.length - dist
  List.ofFn fun (i : Fin len) => acc[start + (i.val % dist)]!

/-- Tagless-final operation algebra for LZ77 resolution. -/
class Lz77Alg (M : Type → Type) where
  pureM       : {α : Type} → α → M α
  bindM       : {α β : Type} → M α → (α → M β) → M β
  emitLiteral : UInt8 → List UInt8 → M (List UInt8)
  emitMatch   : (len dist : Nat) → List UInt8 → M (List UInt8)

/-- Single-source generic LZ77 resolver written once over `Lz77Alg`. -/
def runLZ77 {M : Type → Type} [Lz77Alg M] : List LZ77Symbol → List UInt8 → M (List UInt8)
  | [], acc => Lz77Alg.pureM acc
  | .endOfBlock :: _, acc => Lz77Alg.pureM acc
  | .literal b :: rest, acc =>
      Lz77Alg.bindM (Lz77Alg.emitLiteral b acc) (fun acc' => runLZ77 rest acc')
  | .reference len dist :: rest, acc =>
      Lz77Alg.bindM (Lz77Alg.emitMatch len dist acc) (fun acc' => runLZ77 rest acc')

/-- Reference byte interpreter for `Lz77Alg` (no cost tracking). -/
instance instLz77AlgRef : Lz77Alg Option where
  pureM a := some a
  bindM m f := Option.bind m f
  emitLiteral b acc := some (acc ++ [b])
  emitMatch len dist acc :=
    if dist == 0 || dist > acc.length then none
    else some (acc ++ lzCopy acc len dist)

/-- Coupled Decalf resource-counting interpreter for `Lz77Alg`: each operation validates
    bounds, updates bytes, and ticks `ReplayCost` in the same transition. -/
instance instLz77AlgCost : Lz77Alg (CostRes ReplayCost) where
  pureM a := CostRes.pure a
  bindM m f := CostRes.bind m f
  emitLiteral b acc := .ok (acc ++ [b]) ReplayCost.tickLiteral
  emitMatch len dist acc :=
    if dist == 0 || dist > acc.length then .fail ReplayCost.zero
    else .ok (acc ++ lzCopy acc len dist) (ReplayCost.tickMatch len dist)

/-- Static resource distillate for an LZ77 symbol list. -/
def lz77Distillate : List LZ77Symbol → ReplayCost
  | [] => ReplayCost.zero
  | .endOfBlock :: _ => ReplayCost.zero
  | .literal _ :: rest =>
      ReplayCost.add ReplayCost.tickLiteral (lz77Distillate rest)
  | .reference len dist :: rest =>
      ReplayCost.add (ReplayCost.tickMatch len dist) (lz77Distillate rest)

/-- Reference instantiation of `runLZ77` equals lean-zip's `resolveLZ77`. -/
theorem runLZ77_ref_eq_resolveLZ77 :
    ∀ (syms : List LZ77Symbol) (acc : List UInt8),
      runLZ77 (M := Option) syms acc = resolveLZ77 syms acc
  | [], _ => rfl
  | .endOfBlock :: _, _ => rfl
  | .literal b :: rest, acc => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitLiteral, Option.bind_some, resolveLZ77]
      exact runLZ77_ref_eq_resolveLZ77 rest (acc ++ [b])
  | .reference len dist :: rest, acc => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitMatch, resolveLZ77, lzCopy]
      split
      · rfl
      · simp only [Option.bind_some]
        exact runLZ77_ref_eq_resolveLZ77 rest _

/-- **LZ77 Erasure Theorem (genuine structural induction, not `rfl`):**
    Erasing the Decalf cost annotations from `runLZ77 (M := CostRes ReplayCost)` recovers
    lean-zip's `resolveLZ77` identically, on both valid and failing symbol streams. -/
theorem runLZ77_cost_erase :
    ∀ (syms : List LZ77Symbol) (acc : List UInt8),
      (runLZ77 (M := CostRes ReplayCost) syms acc).erase = resolveLZ77 syms acc
  | [], _ => rfl
  | .endOfBlock :: _, _ => rfl
  | .literal b :: rest, acc => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitLiteral, resolveLZ77]
      rw [CostRes.erase_bind]
      exact runLZ77_cost_erase rest (acc ++ [b])
  | .reference len dist :: rest, acc => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitMatch, resolveLZ77, lzCopy]
      rw [CostRes.erase_bind]
      split
      · rfl
      · exact runLZ77_cost_erase rest _

/-- **LZ77 Cost-Distillate Agreement Theorem:**
    Whenever the single-source counted LZ77 computation succeeds, its accumulated ticks equal
    `lz77Distillate syms`, and exact byte conservation holds. -/
theorem runLZ77_cost_eq_distillate_of_ok :
    ∀ (syms : List LZ77Symbol) (acc out : List UInt8) (c : ReplayCost),
      runLZ77 (M := CostRes ReplayCost) syms acc = .ok out c →
      c = lz77Distillate syms ∧
      out.length = acc.length + c.outputBytes ∧
      c.litBytes + c.matchBytes = c.outputBytes
  | [], acc, out, c, h => by
      simp only [runLZ77, Lz77Alg.pureM, CostRes.pure, CostRes.ok.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      simp [lz77Distillate, CostMonoid.zero, ReplayCost.zero]
  | .endOfBlock :: _, acc, out, c, h => by
      simp only [runLZ77, Lz77Alg.pureM, CostRes.pure, CostRes.ok.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      simp [lz77Distillate, CostMonoid.zero, ReplayCost.zero]
  | .literal b :: rest, acc, out, c, h => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitLiteral] at h
      rw [CostRes.bind_ok_iff] at h
      obtain ⟨acc', c1, c2, h1, h2, rfl⟩ := h
      simp only [CostRes.ok.injEq] at h1
      obtain ⟨rfl, rfl⟩ := h1
      obtain ⟨hc2, hlen, hcons⟩ := runLZ77_cost_eq_distillate_of_ok rest (acc ++ [b]) out c2 h2
      subst hc2
      simp only [List.length_append, List.length_singleton] at hlen
      refine ⟨rfl, ?_, ?_⟩ <;>
      simp [CostMonoid.add, ReplayCost.add, ReplayCost.tickLiteral] <;> omega
  | .reference len dist :: rest, acc, out, c, h => by
      simp only [runLZ77, Lz77Alg.bindM, Lz77Alg.emitMatch] at h
      rw [CostRes.bind_ok_iff] at h
      obtain ⟨acc', c1, c2, h1, h2, rfl⟩ := h
      split at h1
      · contradiction
      · simp only [CostRes.ok.injEq] at h1
        obtain ⟨rfl, rfl⟩ := h1
        obtain ⟨hc2, hlen, hcons⟩ :=
          runLZ77_cost_eq_distillate_of_ok rest (acc ++ lzCopy acc len dist) out c2 h2
        subst hc2
        simp only [List.length_append, lzCopy, List.length_ofFn] at hlen
        refine ⟨rfl, ?_, ?_⟩ <;>
        simp [CostMonoid.add, ReplayCost.add, ReplayCost.tickMatch] <;> omega

/-- **Non-vacuity / Failure-Prefix Separation Witness:**
    The old decoupled pair `(resolveLZ77 syms acc, lz77Distillate syms)` counts symbols after
    an invalid back-reference that never executed. The Decalf ticking interpreter stops at
    the exact failing instruction and records only the executed prefix cost. -/
theorem decoupled_vs_decalf_failure_separation :
    let badPrefix : List LZ77Symbol := [.literal 65, .reference 5 10, .literal 66]
    resolveLZ77 badPrefix [] = none ∧
    (lz77Distillate badPrefix).outputBytes = 7 ∧
    runLZ77 (M := CostRes ReplayCost) badPrefix [] = .fail ReplayCost.tickLiteral ∧
    (runLZ77 (M := CostRes ReplayCost) badPrefix []).cost.outputBytes = 1 := by
  decide

/-! ## 4. Tagless-Final Split-Lane Token Replay (`ReplayAlg`)

Parameterizing `ReplayAlg` by both the effect `M` and the state representation `St` allows
**all three** interpreters — reference bytes, coupled Decalf bytes+cost, and byte-free
length-only abstract distillate — to run the **exact same** generic `runReplay` program! -/

/-- Shared tagless-final operation algebra for split-lane token replay.
    Directly parallels `ReplayOps` in `research/single_source_cost`. -/
class ReplayAlg (M : Type → Type) (St : Type) where
  pureM      : St → M St
  bindM      : M St → (St → M St) → M St
  onLitOnly  : (k : Nat) → St → M St
  onMatchCmd : (k len dist : Nat) → St → M St

/-- Single-source generic token replay program written once over `ReplayAlg M St`. -/
def runReplay {M : Type → Type} {St : Type} [ReplayAlg M St] :
    List TokenCmd → St → M St
  | [], st => ReplayAlg.pureM st
  | .litOnly k :: rest, st =>
      ReplayAlg.bindM (ReplayAlg.onLitOnly k st) (fun st' => runReplay rest st')
  | .matchCmd k len dist :: rest, st =>
      ReplayAlg.bindM (ReplayAlg.onMatchCmd k len dist st) (fun st' => runReplay rest st')

/-- Concrete byte-level replay state: remaining literal stream and accumulated output bytes. -/
abbrev ByteReplayState := List UInt8 × List UInt8

/-- Byte-free abstract replay state: remaining literal length and accumulated output length. -/
abbrev AbstractReplayState := Nat × Nat

/-- Interpreter 1: Reference byte interpreter (`Option`, no cost tracking). -/
instance instReplayAlgRef : ReplayAlg Option ByteReplayState where
  pureM a := some a
  bindM m f := Option.bind m f
  onLitOnly k st :=
    if st.1.length < k then none
    else some (st.1.drop k, st.2 ++ st.1.take k)
  onMatchCmd k len dist st :=
    if st.1.length < k then none
    else
      let acc' := st.2 ++ st.1.take k
      if dist == 0 || dist > acc'.length then none
      else some (st.1.drop k, acc' ++ lzCopy acc' len dist)

/-- Interpreter 2: Coupled Decalf byte+cost interpreter (`CostRes ReplayCost`).
    Note: on `onMatchCmd`, if `lits.length < k` fails before copying literals, zero cost is
    ticked; if literals succeed (`k ≤ lits.length`) and `dist` is invalid, `tickLitRun k`
    is recorded before failing (zero match copy, zero `tokenCmds` completion tick). -/
instance instReplayAlgCost : ReplayAlg (CostRes ReplayCost) ByteReplayState where
  pureM a := CostRes.pure a
  bindM m f := CostRes.bind m f
  onLitOnly k st :=
    if st.1.length < k then .fail ReplayCost.zero
    else .ok (st.1.drop k, st.2 ++ st.1.take k) (ReplayCost.tickLitOnlyCmd k)
  onMatchCmd k len dist st :=
    if st.1.length < k then .fail ReplayCost.zero
    else
      let acc' := st.2 ++ st.1.take k
      if dist == 0 || dist > acc'.length then
        .fail (ReplayCost.tickLitRun k)
      else
        .ok (st.1.drop k, acc' ++ lzCopy acc' len dist) (ReplayCost.tickMatchCmd k len dist)

/-- Interpreter 3: Byte-free abstract distillate interpreter (`CostRes ReplayCost`,
    `AbstractReplayState`), tracking ONLY `(litsLen, accLen)` without reading/allocating
    any bytes — instantiating the exact same `ReplayAlg` and `runReplay`! -/
instance instReplayAlgAbstract : ReplayAlg (CostRes ReplayCost) AbstractReplayState where
  pureM a := CostRes.pure a
  bindM m f := CostRes.bind m f
  onLitOnly k st :=
    if st.1 < k then .fail ReplayCost.zero
    else .ok (st.1 - k, st.2 + k) (ReplayCost.tickLitOnlyCmd k)
  onMatchCmd k len dist st :=
    if st.1 < k then .fail ReplayCost.zero
    else
      let accLen' := st.2 + k
      if dist == 0 || dist > accLen' then
        .fail (ReplayCost.tickLitRun k)
      else
        .ok (st.1 - k, accLen' + len) (ReplayCost.tickMatchCmd k len dist)

/-- Static resource distillate for a split-lane `TokenCmd` list. -/
def tokenReplayDistillate : List TokenCmd → ReplayCost
  | [] => ReplayCost.zero
  | .litOnly k :: rest =>
      ReplayCost.add (ReplayCost.tickLitOnlyCmd k) (tokenReplayDistillate rest)
  | .matchCmd k len dist :: rest =>
      ReplayCost.add (ReplayCost.tickMatchCmd k len dist) (tokenReplayDistillate rest)

/-- Sentinel command counter (matches `CostSemantics.countSentinelCmds`). -/
def countSentinels : List TokenCmd → Nat
  | [] => 0
  | .matchCmd _ _ _ :: rest => countSentinels rest
  | .litOnly _ :: rest => 1 + countSentinels rest

/-- Convenience wrapper running `runReplay` with the reference interpreter and projecting output. -/
def replayRef (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8) :
    Option (List UInt8) :=
  (runReplay (M := Option) (St := ByteReplayState) cmds (lits, acc)).map Prod.snd

/-- Convenience wrapper running `runReplay` with the coupled Decalf interpreter and projecting output. -/
def replayCounted (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8) :
    CostRes ReplayCost (List UInt8) :=
  (runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits, acc)).mapVal Prod.snd

/-- Exact-acceptance wrapper requiring all literals consumed (`remLits == []`) and exact
    output length `acc.length + expectedChunkLen` (mirrors `tokens.rs:1685-1687`). -/
def replayCountedExact (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8)
    (expectedChunkLen : Nat) : CostRes ReplayCost (List UInt8) :=
  CostRes.bind (runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits, acc))
    (fun st =>
      if st.1.isEmpty && st.2.length == acc.length + expectedChunkLen then
        CostRes.pure st.2
      else
        .fail ReplayCost.zero)

/-- Reference instantiation of `runReplay` equals `Upigz.TokenReplay.replayTokens`. -/
theorem replayRef_eq_replayTokens :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8),
      replayRef lits cmds acc = replayTokens lits cmds acc
  | _, [], _ => rfl
  | lits, .litOnly k :: rest, acc => by
      simp only [replayRef, runReplay, ReplayAlg.bindM, ReplayAlg.onLitOnly, replayTokens]
      split
      · rfl
      · simp only [Option.bind_some]
        exact replayRef_eq_replayTokens (lits.drop k) rest (acc ++ lits.take k)
  | lits, .matchCmd k len dist :: rest, acc => by
      simp only [replayRef, runReplay, ReplayAlg.bindM, ReplayAlg.onMatchCmd, replayTokens, lzCopy]
      split
      · rfl
      · split
        · rfl
        · simp only [Option.bind_some]
          exact replayRef_eq_replayTokens (lits.drop k) rest _

/-- **Token Replay Erasure Theorem (genuine structural induction, not `rfl`):**
    Erasing Decalf cost annotations from `replayCounted` recovers `replayTokens` identically,
    on all inputs (valid and invalid). -/
theorem replayCounted_erase :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8),
      (replayCounted lits cmds acc).erase = replayTokens lits cmds acc
  | _, [], _ => rfl
  | lits, .litOnly k :: rest, acc => by
      unfold replayCounted
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onLitOnly, replayTokens]
      rw [CostRes.mapVal_bind, CostRes.erase_bind]
      split
      · rfl
      · exact replayCounted_erase (lits.drop k) rest (acc ++ lits.take k)
  | lits, .matchCmd k len dist :: rest, acc => by
      unfold replayCounted
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onMatchCmd, replayTokens, lzCopy]
      rw [CostRes.mapVal_bind, CostRes.erase_bind]
      split
      · rfl
      · split
        · rfl
        · exact replayCounted_erase (lits.drop k) rest _

/-- **Token Replay Cost-Distillate Agreement Theorem (on `runReplay`):**
    Whenever `runReplay (M := CostRes ReplayCost) cmds (lits, acc)` succeeds with final state
    `(remLits, out)` and cost `c`, its dynamic ticks equal `tokenReplayDistillate cmds`
    across all 8 resource counters, and exact length/literal conservation holds. -/
theorem runReplay_cost_eq_distillate_of_ok :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc remLits out : List UInt8) (c : ReplayCost),
      runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits, acc) =
        .ok (remLits, out) c →
      c = tokenReplayDistillate cmds ∧
      out.length = acc.length + c.outputBytes ∧
      remLits.length + c.litBytes = lits.length ∧
      c.litBytes + c.matchBytes = c.outputBytes ∧
      c.tokenCmds = c.matchCopies + c.sentinelCmds ∧
      c.tokenCmds = cmds.length ∧
      c.sentinelCmds = countSentinels cmds ∧
      c.litBytes = totalLitNeed cmds
  | lits, [], acc, remLits, out, c, h => by
      simp only [runReplay, ReplayAlg.pureM, CostRes.pure, CostRes.ok.injEq, Prod.mk.injEq] at h
      obtain ⟨⟨rfl, rfl⟩, rfl⟩ := h
      simp [tokenReplayDistillate, countSentinels, totalLitNeed, CostMonoid.zero, ReplayCost.zero]
  | lits, .litOnly k :: rest, acc, remLits, out, c, h => by
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onLitOnly] at h
      rw [CostRes.bind_ok_iff] at h
      obtain ⟨⟨lits', acc'⟩, c1, c2, h1, h2, rfl⟩ := h
      by_cases hlt : lits.length < k
      · simp [hlt] at h1
      · simp only [hlt, ↓reduceIte, CostRes.ok.injEq, Prod.mk.injEq] at h1
        obtain ⟨⟨rfl, rfl⟩, rfl⟩ := h1
        obtain ⟨hc2, hlen, hrem, hcons, hcmds, hclen, hsent, hneed⟩ :=
          runReplay_cost_eq_distillate_of_ok (lits.drop k) rest (acc ++ lits.take k) remLits out c2 h2
        subst hc2
        have htake : (lits.take k).length = k := List.length_take_of_le (by omega)
        have hdrop : (lits.drop k).length = lits.length - k := List.length_drop
        simp only [List.length_append, htake] at hlen
        rw [hdrop] at hrem
        refine ⟨rfl, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;>
        simp [CostMonoid.add, ReplayCost.add, ReplayCost.tickLitOnlyCmd,
          countSentinels, totalLitNeed, TokenCmd.litCount] <;> omega
  | lits, .matchCmd k len dist :: rest, acc, remLits, out, c, h => by
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onMatchCmd] at h
      rw [CostRes.bind_ok_iff] at h
      obtain ⟨⟨lits', acc'⟩, c1, c2, h1, h2, rfl⟩ := h
      by_cases hlt : lits.length < k
      · simp [hlt] at h1
      · simp only [hlt, ↓reduceIte] at h1
        split at h1
        · contradiction
        · simp only [CostRes.ok.injEq, Prod.mk.injEq] at h1
          obtain ⟨⟨rfl, rfl⟩, rfl⟩ := h1
          obtain ⟨hc2, hlen, hrem, hcons, hcmds, hclen, hsent, hneed⟩ :=
            runReplay_cost_eq_distillate_of_ok (lits.drop k) rest _ remLits out c2 h2
          subst hc2
          have htake : (lits.take k).length = k := List.length_take_of_le (by omega)
          have hdrop : (lits.drop k).length = lits.length - k := List.length_drop
          simp only [List.length_append, htake, lzCopy, List.length_ofFn] at hlen
          rw [hdrop] at hrem
          refine ⟨rfl, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;>
          simp [CostMonoid.add, ReplayCost.add, ReplayCost.tickMatchCmd,
            countSentinels, totalLitNeed, TokenCmd.litCount] <;> omega

/-- Corollary for `replayCounted`: ticks equal `tokenReplayDistillate cmds` on success. -/
theorem replayCounted_cost_eq_distillate_of_ok (lits : List UInt8) (cmds : List TokenCmd)
    (acc out : List UInt8) (c : ReplayCost)
    (h : replayCounted lits cmds acc = .ok out c) :
    c = tokenReplayDistillate cmds ∧
    out.length = acc.length + c.outputBytes ∧
    c.litBytes + c.matchBytes = c.outputBytes ∧
    c.tokenCmds = c.matchCopies + c.sentinelCmds ∧
    c.tokenCmds = cmds.length ∧
    c.sentinelCmds = countSentinels cmds ∧
    c.litBytes = totalLitNeed cmds := by
  unfold replayCounted at h
  cases hrun : runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits, acc) with
  | fail c' => simp [hrun, CostRes.mapVal] at h
  | ok st c' =>
    simp only [hrun, CostRes.mapVal, CostRes.ok.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    obtain ⟨h1, h2, _, h4, h5, h6, h7, h8⟩ :=
      runReplay_cost_eq_distillate_of_ok lits cmds acc st.1 st.2 c' hrun
    exact ⟨h1, h2, h4, h5, h6, h7, h8⟩

/-- **Exact Soundness of the Byte-Free `ReplayAlg` Distillate Interpreter (Success AND Failure):**
    Running the **same** generic `runReplay` with `instReplayAlgAbstract` (zero output bytes
    allocated or read) produces the exact same success/failure verdict, remaining literal
    length, output length, and `ReplayCost` ticks (including prefix cost on failure!) as
    full byte-level `runReplay` with `instReplayAlgCost`. -/
theorem runReplay_abstract_exact :
    ∀ (lits : List UInt8) (cmds : List TokenCmd) (acc : List UInt8),
      (runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits, acc)).mapVal
          (fun p => (p.1.length, p.2.length)) =
        runReplay (M := CostRes ReplayCost) (St := AbstractReplayState) cmds
          (lits.length, acc.length)
  | _, [], _ => rfl
  | lits, .litOnly k :: rest, acc => by
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onLitOnly]
      rw [CostRes.mapVal_bind]
      by_cases hlt : lits.length < k
      · simp [hlt, CostRes.bind]
      · simp only [hlt, ↓reduceIte]
        have htake : (lits.take k).length = k := List.length_take_of_le (by omega)
        have hdrop : (lits.drop k).length = lits.length - k := List.length_drop
        have hacc : (acc ++ lits.take k).length = acc.length + k := by
          simp [List.length_append, htake]
        have ih := runReplay_abstract_exact (lits.drop k) rest (acc ++ lits.take k)
        rw [hdrop, hacc] at ih
        simp only [CostRes.bind]
        rw [ih]
  | lits, .matchCmd k len dist :: rest, acc => by
      simp only [runReplay, ReplayAlg.bindM, ReplayAlg.onMatchCmd]
      rw [CostRes.mapVal_bind]
      by_cases hlt : lits.length < k
      · simp [hlt, CostRes.bind]
      · simp only [hlt, ↓reduceIte]
        have htake : (lits.take k).length = k := List.length_take_of_le (by omega)
        have hdrop : (lits.drop k).length = lits.length - k := List.length_drop
        have hacc : (acc ++ lits.take k).length = acc.length + k := by
          simp [List.length_append, htake]
        rw [hacc]
        split
        · simp [CostRes.bind]
        · have hacc2 : (acc ++ lits.take k ++ lzCopy (acc ++ lits.take k) len dist).length =
              acc.length + k + len := by
            simp only [List.length_append, htake, lzCopy, List.length_ofFn]
          have ih := runReplay_abstract_exact (lits.drop k) rest
            (acc ++ lits.take k ++ lzCopy (acc ++ lits.take k) len dist)
          rw [hdrop, hacc2] at ih
          simp only [CostRes.bind]
          rw [ih]

/-! ## 5. Relational Cost Analysis (Cross-Representation & 6A Concrete Suffix) -/

private theorem tokenReplayDistillate_append (a b : List TokenCmd) :
    tokenReplayDistillate (a ++ b) =
      ReplayCost.add (tokenReplayDistillate a) (tokenReplayDistillate b) := by
  induction a with
  | nil => simp [tokenReplayDistillate, replayCost_zero_add]
  | cons c cs ih =>
    cases c with
    | litOnly k =>
      simp only [List.cons_append, tokenReplayDistillate, ih, replayCost_add_assoc]
    | matchCmd k len dist =>
      simp only [List.cons_append, tokenReplayDistillate, ih, replayCost_add_assoc]

private theorem tokenReplayDistillate_all_litOnly (cmds : List TokenCmd)
    (honly : ∀ c ∈ cmds, ∃ k, c = .litOnly k) :
    let d := tokenReplayDistillate cmds
    d.litBytes = totalLitNeed cmds ∧
    d.matchCopies = 0 ∧
    d.matchBytes = 0 ∧
    d.longMatchCopies = 0 ∧
    d.overlapMatchCopies = 0 ∧
    d.tokenCmds = cmds.length ∧
    d.sentinelCmds = cmds.length ∧
    d.outputBytes = totalLitNeed cmds := by
  induction cmds with
  | nil =>
      simp [tokenReplayDistillate, totalLitNeed, ReplayCost.zero]
  | cons c cs ih =>
      obtain ⟨k, rfl⟩ := honly c List.mem_cons_self
      have ih' := ih (fun c' hc' => honly c' (List.mem_cons_of_mem _ hc'))
      dsimp only at ih' ⊢
      obtain ⟨h1, h2, h3, h4, h5, h6, h7, h8⟩ := ih'
      refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;>
      simp [tokenReplayDistillate, ReplayCost.add, ReplayCost.tickLitOnlyCmd,
        totalLitNeed, TokenCmd.litCount] <;> omega

private theorem countSentinels_all_litOnly (cs : List TokenCmd)
    (hc : ∀ c ∈ cs, ∃ k, c = .litOnly k) :
    countSentinels cs = cs.length := by
  induction cs with
  | nil => rfl
  | cons c rest ih =>
    obtain ⟨k, rfl⟩ := hc c List.mem_cons_self
    have ih' := ih (fun c' h' => hc c' (List.mem_cons_of_mem _ h'))
    simp only [countSentinels, List.length_cons]
    omega

private theorem flushLits_all_litOnly :
    ∀ n : Nat, ∀ c ∈ (flushLits n).1, ∃ k, c = .litOnly k := by
  intro n
  refine Nat.strongRecOn n ?_
  intro m ih
  cases m with
  | zero => simp [flushLits]
  | succ k =>
      unfold flushLits
      by_cases hle : k + 1 ≤ maxLitRun
      · simp [hle]
      · simp only [hle, ↓reduceIte]
        have hlt : k + 1 - min (k + 1) maxLitOnly < k + 1 := by
          dsimp [maxLitOnly]; omega
        intro c hc
        simp only [List.mem_cons] at hc
        rcases hc with rfl | hrest
        · exact ⟨min (k + 1) maxLitOnly, rfl⟩
        · exact ih (k + 1 - min (k + 1) maxLitOnly) hlt c hrest

private theorem flushAllLits_all_litOnly (n : Nat) :
    ∀ c ∈ flushAllLits n, ∃ k, c = .litOnly k := by
  unfold flushAllLits
  have hfl := flushLits_all_litOnly n
  rcases h : flushLits n with ⟨flushed, rem⟩
  rw [h] at hfl
  dsimp only at hfl ⊢
  split
  · exact hfl
  · intro c hc
    simp only [List.mem_append, List.mem_singleton] at hc
    rcases hc with h1 | rfl
    · exact hfl c h1
    · exact ⟨rem, rfl⟩

private theorem encodeSymbolsAux_distillate_rel (pending : List UInt8) (syms : List LZ77Symbol) :
    let (_, cmds) := encodeSymbolsAux pending syms
    let dTok := tokenReplayDistillate cmds
    let dLZ  := lz77Distillate syms
    dTok.litBytes           = pending.length + dLZ.litBytes ∧
    dTok.matchCopies        = dLZ.matchCopies ∧
    dTok.matchBytes         = dLZ.matchBytes ∧
    dTok.longMatchCopies    = dLZ.longMatchCopies ∧
    dTok.overlapMatchCopies = dLZ.overlapMatchCopies ∧
    dTok.outputBytes        = pending.length + dLZ.outputBytes ∧
    dTok.tokenCmds          = dLZ.matchCopies + countSentinels cmds ∧
    dTok.tokenCmds          = cmds.length ∧
    dTok.sentinelCmds       = countSentinels cmds := by
  induction syms generalizing pending with
  | nil =>
      simp only [encodeSymbolsAux, lz77Distillate, ReplayCost.zero]
      have hspec := flushAllLits_spec pending.length
      have honly := flushAllLits_all_litOnly pending.length
      have hd := tokenReplayDistillate_all_litOnly (flushAllLits pending.length) honly
      dsimp only at hd ⊢
      have hsent := countSentinels_all_litOnly _ honly
      refine ⟨by omega, hd.2.1, hd.2.2.1, hd.2.2.2.1, hd.2.2.2.2.1,
              by omega, by omega, hd.2.2.2.2.2.1, by omega⟩
  | cons s rest ih =>
      cases s with
      | endOfBlock =>
          simp only [encodeSymbolsAux, lz77Distillate, ReplayCost.zero]
          have hspec := flushAllLits_spec pending.length
          have honly := flushAllLits_all_litOnly pending.length
          have hd := tokenReplayDistillate_all_litOnly (flushAllLits pending.length) honly
          dsimp only at hd ⊢
          have hsent := countSentinels_all_litOnly _ honly
          refine ⟨by omega, hd.2.1, hd.2.2.1, hd.2.2.2.1, hd.2.2.2.2.1,
                  by omega, by omega, hd.2.2.2.2.2.1, by omega⟩
      | literal b =>
          simp only [encodeSymbolsAux, lz77Distillate]
          have ih' := ih (pending ++ [b])
          dsimp only at ih' ⊢
          simp only [List.length_append, List.length_singleton] at ih'
          obtain ⟨h1, h2, h3, h4, h5, h6, h7, h8, h9⟩ := ih'
          refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, h8, h9⟩ <;>
          simp only [ReplayCost.add, ReplayCost.tickLiteral] <;> omega
      | reference len dist =>
          simp only [encodeSymbolsAux, lz77Distillate]
          rcases hfl : flushLits pending.length with ⟨flushed, rem⟩
          rcases henc : encodeSymbolsAux [] rest with ⟨rlits, rcmds⟩
          have hspec := flushLits_spec pending.length
          have honly := flushLits_all_litOnly pending.length
          rw [hfl] at hspec honly
          dsimp only at hspec honly
          have hfd := tokenReplayDistillate_all_litOnly flushed honly
          dsimp only at hfd
          have ih' := ih []
          rw [henc] at ih'
          dsimp only at ih'
          simp only [List.length_nil, Nat.zero_add] at ih'
          have hsent_app : ∀ a b : List TokenCmd,
              countSentinels (a ++ b) = countSentinels a + countSentinels b := by
            intro a b
            induction a with
            | nil => simp [countSentinels]
            | cons c cs ihc => cases c <;> simp [countSentinels, ihc] <;> omega
          have hsent_fl := countSentinels_all_litOnly flushed honly
          rw [tokenReplayDistillate_append, tokenReplayDistillate_append]
          simp only [tokenReplayDistillate, List.length_append, List.length_singleton,
            hsent_app, countSentinels, hsent_fl, replayCost_add_zero]
          obtain ⟨i1, i2, i3, i4, i5, i6, i7, i8, i9⟩ := ih'
          obtain ⟨f1, f2, f3, f4, f5, f6, f7, f8⟩ := hfd
          refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;>
          simp [ReplayCost.add, ReplayCost.tickMatchCmd, ReplayCost.tickMatch] <;> omega

/-- **Relational Cost Equivalence Theorem (`encodeSymbols_relational_cost`):**
    Comparing single-source counted LZ77 execution on `syms` against single-source counted
    token-replay execution on `(lits, cmds) = encodeSymbols syms` from any window `W`:
    1. Both computations have identical erased semantics (succeed with identical bytes, or
       both fail).
    2. Whenever execution succeeds, their dynamic `ReplayCost` ticks agree identically on
       all byte/match observables, while token replay incurs exactly
       `tokenCmds = matchCopies + sentinelCmds = cmds.length` command ticks. -/
theorem encodeSymbols_relational_cost (syms : List LZ77Symbol) (W : List UInt8) :
    let (lits, cmds) := encodeSymbols syms
    let rLZ  := runLZ77 (M := CostRes ReplayCost) syms W
    let rTok := replayCounted lits cmds W
    rTok.erase = rLZ.erase ∧
    (∀ out cLZ, rLZ = .ok out cLZ →
      ∃ cTok, rTok = .ok out cTok ∧
        cTok.litBytes           = cLZ.litBytes ∧
        cTok.matchCopies        = cLZ.matchCopies ∧
        cTok.matchBytes         = cLZ.matchBytes ∧
        cTok.longMatchCopies    = cLZ.longMatchCopies ∧
        cTok.overlapMatchCopies = cLZ.overlapMatchCopies ∧
        cTok.outputBytes        = cLZ.outputBytes ∧
        cTok.tokenCmds          = cLZ.matchCopies + cTok.sentinelCmds ∧
        cTok.tokenCmds          = cmds.length ∧
        cTok.sentinelCmds       = countSentinels cmds) := by
  dsimp only
  have herase :
      (replayCounted (encodeSymbols syms).1 (encodeSymbols syms).2 W).erase =
        (runLZ77 (M := CostRes ReplayCost) syms W).erase := by
    rw [replayCounted_erase, runLZ77_cost_erase]
    simpa [encodeSymbols] using replayTokens_encodeSymbols syms W
  refine ⟨herase, ?_⟩
  intro out cLZ hLZ
  have hTokErase :
      (replayCounted (encodeSymbols syms).1 (encodeSymbols syms).2 W).erase = some out := by
    rw [herase, hLZ]; rfl
  cases hTok : replayCounted (encodeSymbols syms).1 (encodeSymbols syms).2 W with
  | fail c => simp [hTok, CostRes.erase] at hTokErase
  | ok out' cTok =>
    simp only [hTok, CostRes.erase, Option.some.injEq] at hTokErase
    cases hTokErase
    have hLZd := (runLZ77_cost_eq_distillate_of_ok syms W out cLZ hLZ).1
    have hTokd := replayCounted_cost_eq_distillate_of_ok (encodeSymbols syms).1 (encodeSymbols syms).2 W out cTok hTok
    have hrel := encodeSymbolsAux_distillate_rel [] syms
    dsimp only [encodeSymbols] at hTokd hrel ⊢
    simp only [List.length_nil, Nat.zero_add] at hrel
    refine ⟨cTok, rfl, ?_⟩
    rw [hLZd, hTokd.1]
    exact ⟨hrel.1, hrel.2.1, hrel.2.2.1, hrel.2.2.2.1, hrel.2.2.2.2.1,
           hrel.2.2.2.2.2.1, by omega, hrel.2.2.2.2.2.2.2.1, hrel.2.2.2.2.2.2.2.2⟩

/-- **Relational Cost Saving for a Concrete Direct Suffix (6A):**
    Given a concrete history `W` (once marker extinction has been established upstream),
    executing `suffix` directly via `runLZ77` produces the same bytes as token-replaying
    `encodeSymbols suffix`, saving all `cmds.length` token commands (`countSentinels cmds`
    sentinels) and all Pass-2 `replayMatchCopies` (since the direct pass executes the match
    once without a second token-replay pass). -/
theorem directSuffix_relational_saving (suffix : List LZ77Symbol) (W out : List UInt8)
    (cDirect : ReplayCost)
    (hDirect : runLZ77 (M := CostRes ReplayCost) suffix W = .ok out cDirect) :
    let (lits, cmds) := encodeSymbols suffix
    ∃ cTok, replayCounted lits cmds W = .ok out cTok ∧
      cDirect.tokenCmds = 0 ∧
      cDirect.sentinelCmds = 0 ∧
      cTok.tokenCmds = cmds.length ∧
      cTok.sentinelCmds = countSentinels cmds ∧
      cDirect.outputBytes = cTok.outputBytes ∧
      cDirect.matchBytes = cTok.matchBytes := by
  have hrel := encodeSymbols_relational_cost suffix W
  dsimp only at hrel ⊢
  obtain ⟨cTok, hTok, _, _, hmb, _, _, hob, _, htc, hsc⟩ := hrel.2 out cDirect hDirect
  have hLZd := (runLZ77_cost_eq_distillate_of_ok suffix W out cDirect hDirect).1
  have hzeroCmds : ∀ ss : List LZ77Symbol,
      (lz77Distillate ss).tokenCmds = 0 ∧ (lz77Distillate ss).sentinelCmds = 0 := by
    intro ss
    induction ss with
    | nil => simp [lz77Distillate, ReplayCost.zero]
    | cons s rest ih =>
      cases s with
      | endOfBlock => simp [lz77Distillate, ReplayCost.zero]
      | literal _ => simp [lz77Distillate, ReplayCost.add, ReplayCost.tickLiteral, ih]
      | reference _ _ => simp [lz77Distillate, ReplayCost.add, ReplayCost.tickMatch, ih]
  have hz := hzeroCmds suffix
  rw [← hLZd] at hz
  exact ⟨cTok, hTok, hz.1, hz.2, htc, hsc, hob.symm, hmb.symm⟩

/-! ## 6. Checked Semantic Refinement of the 3-Zone Staged Fast Path

Closes every realism gap in the 3-zone fast-path model:
1. **32-bit packed commands (`unpackCmd_valid`)**: every unpacked `UInt32` satisfies
   `TokenCmd.valid` (`litRun ≤ 510`, `3 ≤ len ≤ 258`, `1 ≤ dist ≤ 32768`, or
   `litRun ≤ maxLitOnly`), which genuinely justifies omitting `dist == 0 || dist > o` in
   Zone 2 once `o ≥ 32768`!
2. **Checked 8-byte padded literal read (`readExact8`)**: fails (`none`) if `lp + 8 > buf.length`;
   `8 ≤ pad.length` is genuinely load-bearing to prove `readExact8 (lits ++ pad) lp` succeeds.
3. **Real L2 two-tier match copy (`l2MatchCopy`)** with **genuine exponential doubling**
   (`copyOverlapDouble`), `dist ≥ 32` 32B-head + tail split (`l2_copy.rs:103-131`),
   `8 ≤ dist < 32` overlapping 8B/16B head/tail writes (`l2_copy.rs:51-96`), and `dist == 1` RLE.
4. **Sequential wrap-around window copy (`copyMatchWithWindowSeq`)** matching
   `tokens.rs:1504-1512` (`for i in 0..rem { out[o + from_win + i] = out[i]; }`).
5. **Sequential 3-loop topology (`zone1Loop` → `zone2Loop` → `zone3Loop`)** + exact final
   acceptance (`lp == lits.length ∧ out.length == expectedOutLen`).
-/

/-! ### 6.1 Unpacked 32-bit Command Validity -/

/-- Every 32-bit packed command word unpacks to a `TokenCmd` satisfying `TokenCmd.valid`
    (in particular, every `matchCmd` has `1 ≤ dist ≤ 32768` and `3 ≤ len ≤ 258`). -/
theorem unpackCmd_valid (w : UInt32) : (unpackCmd w).valid := by
  unfold unpackCmd
  dsimp only
  have hlt : w.toNat < 2 ^ 32 := w.toNat_lt
  have htag : w.toNat >>> 23 < 512 := by
    rw [Nat.shiftRight_eq_div_pow]
    omega
  split
  · simp only [TokenCmd.valid]
    rw [show maxLitOnly = 2 ^ 23 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
    have : w.toNat % 2 ^ 23 < 2 ^ 23 := Nat.mod_lt _ (by decide)
    omega
  · rename_i hne
    simp only [TokenCmd.valid]
    have htag_le : w.toNat >>> 23 ≤ maxLitRun := by
      have hne' : ¬ (w.toNat >>> 23 = litOnlyTag) := by simpa [beq_iff_eq] using hne
      dsimp [maxLitRun, litOnlyTag] at hne' ⊢
      omega
    have hlen_mask : (w.toNat >>> 15) &&& 0xFF < 256 := by
      rw [show (0xFF : Nat) = 2 ^ 8 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
      exact Nat.mod_lt _ (by decide)
    have hdist_mask : w.toNat &&& 0x7FFF < 32768 := by
      rw [show (0x7FFF : Nat) = 2 ^ 15 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod]
      exact Nat.mod_lt _ (by decide)
    dsimp [minMatchLen, maxMatchLen, minDist, maxDist]
    omega

/-! ### 6.2 Checked 8-Byte Padded Literal Read (`readExact8`) -/

/-- Checked 8-byte slice read modeling safe Rust `lits[lp..lp + 8].try_into().unwrap()`:
    returns `none` if `lp + 8 > buf.length` (unlike `List.take 8`, never silently truncates). -/
def readExact8 (buf : List UInt8) (lp : Nat) : Option (List UInt8) :=
  if lp + 8 ≤ buf.length then
    some ((buf.drop lp).take 8)
  else
    none

/-- **Genuine Load-Bearing Padding Theorem (`readExact8_padded_eq_exact`):**
    Requires `8 ≤ pad.length` (if `pad = []` and `lp = lits.length`, `readExact8` returns
    `none`!). Under `8 ≤ pad.length`, `lp + k ≤ lits.length`, and `k ≤ 8`, `readExact8`
    succeeds and taking its first `k` bytes equals `(lits.drop lp).take k`. -/
theorem readExact8_padded_eq_exact (lits pad : List UInt8) (lp k : Nat)
    (hpad : 8 ≤ pad.length) (hlp : lp + k ≤ lits.length) (hk : k ≤ 8) :
    readExact8 (lits ++ pad) lp = some (((lits ++ pad).drop lp).take 8) ∧
    (((lits ++ pad).drop lp).take 8).take k = (lits.drop lp).take k := by
  have hlen : lp + 8 ≤ (lits ++ pad).length := by
    simp only [List.length_append]
    omega
  refine ⟨by unfold readExact8; simp only [hlen, ↓reduceIte], ?_⟩
  rw [List.take_take, Nat.min_eq_left hk]
  apply List.ext_getElem
  · simp only [List.length_take, List.length_drop, List.length_append]; omega
  · intro i h1 h2
    simp only [List.length_take, List.length_drop] at h2
    simp only [List.getElem_take, List.getElem_drop]
    rw [List.getElem_append_left (by omega)]

/-- Non-vacuity witness showing `hpad : 8 ≤ pad.length` is genuinely required: with empty
    `pad = []` at `lp = lits.length` (`k = 0`), `readExact8` fails (`none`), whereas with
    an 8-byte pad it succeeds. -/
theorem readExact8_requires_pad_witness :
    readExact8 ([] ++ []) 0 = none ∧
    readExact8 ([] ++ List.replicate 8 0) 0 = some (List.replicate 8 0) := by
  decide

/-! ### 6.3 Genuine Exponential Doubling & L2 Two-Tier Match Copy (`l2MatchCopy`) -/

/-- Sequential exponential-doubling overlap loop directly mirroring `l2_copy.rs:41-48`:
    while `dest.length < len`, append `step = min dest.length (len - dest.length)` bytes
    copied from `dest[0..step]`. -/
def doubleFill (len : Nat) (dest : List UInt8) : List UInt8 :=
  if _h : dest.length == 0 || dest.length ≥ len then
    dest
  else
    let step := min dest.length (len - dest.length)
    doubleFill len (dest ++ dest.take step)
termination_by len - dest.length
decreasing_by
  have hpos : dest.length ≠ 0 ∧ dest.length < len := by
    simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_le] at _h
    exact _h
  have htake : (dest.take (min dest.length (len - dest.length))).length =
      min dest.length (len - dest.length) := List.length_take_of_le (by omega)
  simp only [List.length_append, htake]
  omega

/-- Exponential-doubling overlap match copy mirroring `l2_copy.rs::copy_overlap_u8_l2`. -/
def copyOverlapDouble (out : List UInt8) (len dist : Nat) : List UInt8 :=
  if len == 0 then []
  else
    let s := out.length - dist
    let dInit := min dist len
    let seed := (out.drop s).take dInit
    doubleFill len seed

/-- Invariant for `doubleFill`: if `dest` is non-empty, `dest.length ≤ len`, and every
    index `i < dest.length` satisfies `dest[i] = out[s + i % dist]!` with `dist ∣ dest.length`
    (or `dest.length = len`), then `doubleFill len dest` has length `len` and matches
    `lzCopy out len dist` at every index. -/
private theorem doubleFill_correct (out : List UInt8) (len dist : Nat) :
    ∀ (dest : List UInt8),
      0 < dest.length →
      dest.length ≤ len →
      (dest.length = len ∨ dist ∣ dest.length) →
      (∀ (i : Nat) (hi : i < dest.length),
        dest[i] = out[out.length - dist + i % dist]!) →
      doubleFill len dest = lzCopy out len dist := by
  intro dest
  refine Nat.strongRecOn (len - dest.length) (motive := fun m =>
    ∀ (d : List UInt8), len - d.length = m →
      0 < d.length → d.length ≤ len →
      (d.length = len ∨ dist ∣ d.length) →
      (∀ (i : Nat) (hi : i < d.length),
        d[i] = out[out.length - dist + i % dist]!) →
      doubleFill len d = lzCopy out len dist) ?_ dest rfl
  intro m ih d hm hpos hle hdiv hinv
  unfold doubleFill
  by_cases hdone : d.length == 0 || d.length ≥ len
  · simp only [hdone, ↓reduceDIte]
    have heq : d.length = len := by
      simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq] at hdone
      omega
    unfold lzCopy
    apply List.ext_getElem
    · simp [heq]
    · intro i h1 h2
      simp only [List.getElem_ofFn]
      exact hinv i h1
  · simp only [hdone]
    have hlt : d.length < len := by
      simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_le] at hdone
      exact hdone.2
    have hdiv_d : dist ∣ d.length := by
      rcases hdiv with heq | hdvd
      · omega
      · exact hdvd
    let step := min d.length (len - d.length)
    let d' := d ++ d.take step
    have hstep_pos : 0 < step := by dsimp [step]; omega
    have hstep_le : step ≤ d.length := Nat.min_le_left _ _
    have htake_len : (d.take step).length = step := List.length_take_of_le hstep_le
    have hd'_len : d'.length = d.length + step := by
      simp only [d', List.length_append, htake_len]
    have hm' : len - d'.length < m := by omega
    have hd'_div : d'.length = len ∨ dist ∣ d'.length := by
      by_cases hcap : d.length ≤ len - d.length
      · right
        have hstep_eq : step = d.length := Nat.min_eq_left hcap
        obtain ⟨q, hq⟩ := hdiv_d
        refine ⟨q + q, ?_⟩
        rw [hd'_len, hstep_eq, hq, Nat.mul_add]
      · left
        have hstep_eq : step = len - d.length := Nat.min_eq_right (by omega)
        omega
    refine ih (len - d'.length) hm' d' rfl (by omega) (by dsimp [step] at hd'_len; omega) hd'_div ?_
    intro i hi
    by_cases hi_left : i < d.length
    · simp only [d']
      rw [List.getElem_append_left hi_left]
      exact hinv i hi_left
    · simp only [d']
      rw [List.getElem_append_right (by omega), List.getElem_take]
      have hsub_lt : i - d.length < d.length := by omega
      rw [hinv (i - d.length) hsub_lt]
      obtain ⟨q, hq⟩ := hdiv_d
      have hmod_eq : i % dist = (i - d.length) % dist := by
        have hrewrite : i = dist * q + (i - d.length) := by omega
        calc i % dist
            = (dist * q + (i - d.length)) % dist := congrArg (· % dist) hrewrite
          _ = (i - d.length) % dist := Nat.mul_add_mod _ _ _
      rw [hmod_eq]

/-- **Exponential-Doubling Overlap Copy Equivalence (`copyOverlapDouble_eq_lzCopy`):**
    The exponential-doubling copy loop produces the exact same bytes as `lzCopy`. -/
theorem copyOverlapDouble_eq_lzCopy (out : List UInt8) (len dist : Nat)
    (hd0 : dist ≠ 0) (hdle : dist ≤ out.length) :
    copyOverlapDouble out len dist = lzCopy out len dist := by
  unfold copyOverlapDouble
  by_cases hlen0 : len = 0
  · subst hlen0; simp [lzCopy]
  · simp only [beq_iff_eq, hlen0, ↓reduceIte]
    let seed := (out.drop (out.length - dist)).take (min dist len)
    have hseed_len : seed.length = min dist len := by
      simp only [seed, List.length_take, List.length_drop]; omega
    have hseed_pos : 0 < seed.length := by rw [hseed_len]; omega
    have hseed_le : seed.length ≤ len := by rw [hseed_len]; exact Nat.min_le_right _ _
    have hseed_div : seed.length = len ∨ dist ∣ seed.length := by
      by_cases hdl : dist ≤ len
      · right; rw [hseed_len, Nat.min_eq_left hdl]; exact Nat.dvd_refl dist
      · left; rw [hseed_len, Nat.min_eq_right (by omega)]
    refine doubleFill_correct out len dist seed hseed_pos hseed_le hseed_div ?_
    intro i hi
    simp only [seed, List.getElem_take, List.getElem_drop]
    have hi_lt_dist : i < dist := by rw [hseed_len] at hi; omega
    rw [Nat.mod_eq_of_lt hi_lt_dist, getElem!_pos out _ (by omega)]

/-- Overlapping head + tail non-overlapping copy helper modeling `l2_copy.rs:64-85`:
    writes `w` bytes from `s` into `[0..w]`, then overwrites `[len-w..len]` with `w` bytes
    from `s + len - w` (for `w ≤ len ≤ 2 * w`, i.e., `len ≤ 16` with `w = 8` and
    `len ≤ 32` with `w = 16`). -/
def copyHeadTailOverlap (out : List UInt8) (s len w : Nat) : List UInt8 :=
  let head := (out.drop s).take (len - w)
  let tail := (out.drop (s + (len - w))).take w
  head ++ tail

private theorem copyHeadTailOverlap_eq_slice (out : List UInt8) (s len w : Nat)
    (hw : w ≤ len) (hbounds : s + len ≤ out.length) :
    copyHeadTailOverlap out s len w = (out.drop s).take len := by
  unfold copyHeadTailOverlap
  apply List.ext_getElem
  · simp only [List.length_append, List.length_take, List.length_drop]; omega
  · intro i h1 h2
    simp only [List.length_take, List.length_drop] at h2
    have hhead_len : ((out.drop s).take (len - w)).length = len - w := by
      simp only [List.length_take, List.length_drop]; omega
    by_cases hi : i < len - w
    · rw [List.getElem_append_left (by omega)]
      simp only [List.getElem_take, List.getElem_drop]
    · rw [List.getElem_append_right (by omega)]
      simp only [hhead_len, List.getElem_take, List.getElem_drop]
      congr 1; omega

/-- **Real L2 Two-Tier Match Copy (`l2MatchCopy`):**
    Directly mirrors every tier of safe Rust `l2_copy.rs::match_copy_u8_l2`:
    - Tier 1 (`dist ≥ 32`): 32-byte head slice copy, plus tail `(out.drop (s+32)).take (len-32)`
      when `len > 32 ∧ dist ≥ len` (`l2_copy.rs:103-131`), or `copyOverlapDouble` if `dist < len`.
    - Tier 2 (`8 ≤ dist < 32`): if `dist ≥ len`, `len ≤ 8` direct, `len ≤ 16` 8B head+tail
      overlap, `len ≤ 32` 16B head+tail overlap (`l2_copy.rs:51-96`); else `copyOverlapDouble`.
    - Tier 3 (`dist == 1`): RLE single-byte fill (`l2_copy.rs:18-28`).
    - Tier 4 (`1 < dist < 8`): exponential doubling `copyOverlapDouble` (`l2_copy.rs:30-48`). -/
def l2MatchCopy (out : List UInt8) (len dist : Nat) : List UInt8 :=
  let s := out.length - dist
  if dist ≥ 32 then
    if len ≤ 32 then
      (out.drop s).take len
    else if dist ≥ len then
      (out.drop s).take 32 ++ (out.drop (s + 32)).take (len - 32)
    else
      copyOverlapDouble out len dist
  else if dist ≥ 8 then
    if dist ≥ len then
      if len ≤ 8 then
        (out.drop s).take len
      else if len ≤ 16 then
        copyHeadTailOverlap out s len 8
      else
        copyHeadTailOverlap out s len 16
    else
      copyOverlapDouble out len dist
  else if dist == 1 then
    List.replicate len out[s]!
  else
    copyOverlapDouble out len dist

private theorem slice_eq_lzCopy_of_ge (out : List UInt8) (len dist : Nat)
    (hdle : dist ≤ out.length) (hge : dist ≥ len) :
    (out.drop (out.length - dist)).take len = lzCopy out len dist := by
  unfold lzCopy
  apply List.ext_getElem
  · simp only [List.length_take, List.length_drop, List.length_ofFn]; omega
  · intro i h1 h2
    simp only [List.length_ofFn] at h2
    simp only [List.getElem_take, List.getElem_drop, List.getElem_ofFn]
    have hmod : i % dist = i := Nat.mod_eq_of_lt (by omega)
    rw [hmod, getElem!_pos out _ (by omega)]

/-- **L2 Two-Tier Match Copy Equivalence (`l2MatchCopy_eq_lzCopy`):**
    Every branch of `l2MatchCopy` — including 32B-head+tail split, 8B/16B overlapping
    head+tail writes, RLE `dist == 1`, and exponential doubling `copyOverlapDouble` —
    produces the exact same bytes as `lzCopy`. -/
theorem l2MatchCopy_eq_lzCopy (out : List UInt8) (len dist : Nat)
    (hd0 : dist ≠ 0) (hdle : dist ≤ out.length) :
    l2MatchCopy out len dist = lzCopy out len dist := by
  unfold l2MatchCopy
  by_cases h32 : dist ≥ 32
  · simp only [h32, ↓reduceIte]
    by_cases hl32 : len ≤ 32
    · simp only [hl32, ↓reduceIte]
      exact slice_eq_lzCopy_of_ge out len dist hdle (by omega)
    · simp only [hl32, ↓reduceIte]
      by_cases hge : dist ≥ len
      · simp only [hge, ↓reduceIte]
        have hcat : (out.drop (out.length - dist)).take 32 ++
            (out.drop (out.length - dist + 32)).take (len - 32) =
            (out.drop (out.length - dist)).take len := by
          apply List.ext_getElem
          · simp only [List.length_append, List.length_take, List.length_drop]; omega
          · intro i h1 h2
            have h32_len : ((out.drop (out.length - dist)).take 32).length = 32 := by
              simp only [List.length_take, List.length_drop]; omega
            by_cases hi : i < 32
            · rw [List.getElem_append_left (by omega)]
              simp only [List.getElem_take, List.getElem_drop]
            · rw [List.getElem_append_right (by omega)]
              simp only [h32_len, List.getElem_take, List.getElem_drop]
              congr 1; omega
        rw [hcat]
        exact slice_eq_lzCopy_of_ge out len dist hdle hge
      · simp only [hge, ↓reduceIte]
        exact copyOverlapDouble_eq_lzCopy out len dist hd0 hdle
  · simp only [h32, ↓reduceIte]
    by_cases h8 : dist ≥ 8
    · simp only [h8, ↓reduceIte]
      by_cases hge : dist ≥ len
      · simp only [hge, ↓reduceIte]
        by_cases hl8 : len ≤ 8
        · simp only [hl8, ↓reduceIte]
          exact slice_eq_lzCopy_of_ge out len dist hdle hge
        · simp only [hl8, ↓reduceIte]
          by_cases hl16 : len ≤ 16
          · simp only [hl16, ↓reduceIte]
            rw [copyHeadTailOverlap_eq_slice out (out.length - dist) len 8 (by omega) (by omega)]
            exact slice_eq_lzCopy_of_ge out len dist hdle hge
          · simp only [hl16, ↓reduceIte]
            rw [copyHeadTailOverlap_eq_slice out (out.length - dist) len 16 (by omega) (by omega)]
            exact slice_eq_lzCopy_of_ge out len dist hdle hge
      · simp only [hge, ↓reduceIte]
        exact copyOverlapDouble_eq_lzCopy out len dist hd0 hdle
    · simp only [h8, ↓reduceIte]
      by_cases h1 : dist == 1
      · simp only [h1, ↓reduceIte]
        have hd1 : dist = 1 := by simpa using h1
        subst hd1
        unfold lzCopy
        apply List.ext_getElem (by simp)
        intro i h1' h2'
        simp only [List.getElem_replicate, List.getElem_ofFn, Nat.mod_one, Nat.add_zero]
      · simp only [h1]
        exact copyOverlapDouble_eq_lzCopy out len dist hd0 hdle

/-! ### 6.4 Sequential Window-Straddling Wrap-Around Copy (`copyMatchWithWindowSeq`) -/

/-- Sequential byte-by-byte wrap-around loop directly mirroring `tokens.rs:1509-1511`:
    `for i in 0..rem { out[o + from_win + i] = out[i]; }` (reading from `buf[i]` and
    appending to `buf` one byte at a time!). -/
def wrapCopyLoop (buf : List UInt8) (i rem : Nat) : List UInt8 :=
  match rem with
  | 0 => buf
  | r + 1 => wrapCopyLoop (buf ++ [buf[i]!]) (i + 1) r

/-- Window-straddling match copy directly mirroring safe Rust `copy_match_with_window`
    (`tokens.rs:1489-1514`):
    - if `dist ≤ out.length`, copies from `out` alone;
    - otherwise copies `fromWin = min(dist - out.length, len)` bytes from the tail of
      `window`, then appends `len - fromWin` bytes sequentially via `wrapCopyLoop` starting
      at index `0` of `out ++ prefixFromWin`! -/
def copyMatchWithWindowSeq (window out : List UInt8) (len dist : Nat) : List UInt8 :=
  if dist ≤ out.length then
    out ++ lzCopy out len dist
  else
    let needFromWin := dist - out.length
    let fromWin := min needFromWin len
    let winStart := window.length - needFromWin
    let prefixFromWin := (window.drop winStart).take fromWin
    let rem := len - fromWin
    wrapCopyLoop (out ++ prefixFromWin) 0 rem

private theorem getElem!_append_right_exact (a b : List UInt8) (k : Nat) (hk : k < b.length) :
    (a ++ b)[a.length + k]! = b[k]! := by
  rw [getElem!_pos (a ++ b) (a.length + k) (by simp; omega),
      getElem!_pos b k hk,
      List.getElem_append_right (by omega)]
  simp

private theorem getElem!_append_left_exact (a b : List UInt8) (k : Nat) (hk : k < a.length) :
    (a ++ b)[k]! = a[k]! := by
  rw [getElem!_pos (a ++ b) k (by simp; omega),
      getElem!_pos a k hk,
      List.getElem_append_left hk]

/-- Invariant for `wrapCopyLoop`: starting from a buffer `buf = seed ++ extra` where
    `seed.length = dist > 0` and every `extra[k]` equals `seed[k % dist]!`, iterating
    `wrapCopyLoop buf i rem` with `i = extra.length` yields `seed ++ List.ofFn (seed[· % dist]!)`. -/
private theorem wrapCopyLoop_eq_mod (seed : List UInt8) (hd0 : seed.length ≠ 0) :
    ∀ (rem i : Nat) (buf : List UInt8),
      buf.length = seed.length + i →
      (∀ (k : Nat), k < seed.length → buf[k]! = seed[k]!) →
      (∀ (k : Nat), k < i → buf[seed.length + k]! = seed[k % seed.length]!) →
      wrapCopyLoop buf i rem =
        seed ++ List.ofFn fun (j : Fin (i + rem)) => seed[j.val % seed.length]!
  | 0, i, buf, hlen, hseed, hextra => by
      simp only [wrapCopyLoop, Nat.add_zero]
      apply List.ext_getElem
      · simp [hlen]
      · intro k h1 h2
        rw [← getElem!_pos buf k h1]
        by_cases hk : k < seed.length
        · rw [List.getElem_append_left hk, hseed k hk, getElem!_pos seed k hk]
        · rw [List.getElem_append_right (by omega), List.getElem_ofFn]
          have hsub : k = seed.length + (k - seed.length) := by omega
          rw [congrArg (buf[·]!) hsub, hextra (k - seed.length) (by omega),
              getElem!_pos seed _ (Nat.mod_lt _ (Nat.pos_of_ne_zero hd0))]
  | r + 1, i, buf, hlen, hseed, hextra => by
      simp only [wrapCopyLoop]
      have hi_lt : i < buf.length := by omega
      have hbuf_i : buf[i]! = seed[i % seed.length]! := by
        by_cases hi_s : i < seed.length
        · rw [hseed i hi_s, Nat.mod_eq_of_lt hi_s]
        · have hsub : i = seed.length + (i - seed.length) := by omega
          have hlt_i : i - seed.length < i := by omega
          have hmod_eq : i % seed.length = (i - seed.length) % seed.length := by
            have hrewrite : i = seed.length * 1 + (i - seed.length) := by omega
            calc i % seed.length
                = (seed.length * 1 + (i - seed.length)) % seed.length :=
                  congrArg (· % seed.length) hrewrite
              _ = (i - seed.length) % seed.length := Nat.mul_add_mod _ _ _
          rw [congrArg (buf[·]!) hsub, hextra (i - seed.length) hlt_i, hmod_eq]
      have ih := wrapCopyLoop_eq_mod seed hd0 r (i + 1) (buf ++ [buf[i]!])
        (by simp [hlen]; omega)
        (fun k hk => by rw [getElem!_append_left_exact buf _ k (by omega)]; exact hseed k hk)
        (fun k hk => by
          by_cases hki : k < i
          · rw [getElem!_append_left_exact buf _ (seed.length + k) (by omega)]
            exact hextra k hki
          · have hkeq : k = i := by omega
            rw [hkeq, show seed.length + i = buf.length + 0 by omega,
                getElem!_append_right_exact buf [buf[i]!] 0 (by simp)]
            simpa using hbuf_i)
      have hadd : i + 1 + r = i + (r + 1) := by omega
      rw [hadd] at ih
      exact ih

/-- **Sequential Window-Split Copy Equivalence (`copyMatchWithWindowSeq_eq_lzCopy`):**
    The sequential loop `copyMatchWithWindowSeq window out len dist` (directly mirroring
    safe Rust `tokens.rs:1489-1514`) equals `out ++ lzCopy (window ++ out) len dist`
    whenever `0 < dist ≤ window.length + out.length`. -/
theorem copyMatchWithWindowSeq_eq_lzCopy (window out : List UInt8) (len dist : Nat)
    (hd0 : dist ≠ 0) (hdle : dist ≤ window.length + out.length) :
    copyMatchWithWindowSeq window out len dist = out ++ lzCopy (window ++ out) len dist := by
  unfold copyMatchWithWindowSeq
  by_cases hle : dist ≤ out.length
  · simp only [hle, ↓reduceIte]
    congr 1
    unfold lzCopy
    apply List.ext_getElem (by simp)
    intro i h1 h2
    simp only [List.length_ofFn] at h1 h2
    simp only [List.getElem_ofFn, List.length_append]
    have hmod : i % dist < dist := Nat.mod_lt i (Nat.pos_of_ne_zero hd0)
    have hshift : window.length + out.length - dist + i % dist =
        window.length + (out.length - dist + i % dist) := by omega
    rw [hshift, getElem!_append_right_exact window out _ (by omega)]
  · simp only [hle, ↓reduceIte]
    have hgt : out.length < dist := by omega
    have hneed_le_w : dist - out.length ≤ window.length := by omega
    let pre := (window.drop (window.length - (dist - out.length))).take (min (dist - out.length) len)
    have hpre_len : pre.length = min (dist - out.length) len := by
      simp only [pre, List.length_take, List.length_drop]; omega
    by_cases hrem0 : len ≤ dist - out.length
    · have hsub0 : len - min (dist - out.length) len = 0 := by omega
      rw [hsub0]
      simp only [wrapCopyLoop]
      congr 1
      unfold lzCopy
      apply List.ext_getElem
      · simp only [List.length_take, List.length_drop, List.length_ofFn]; omega
      · intro i h1 h2
        simp only [List.length_ofFn] at h2
        simp only [List.getElem_take, List.getElem_drop, List.getElem_ofFn, List.length_append]
        have hmod : i % dist = i := Nat.mod_eq_of_lt (by omega)
        have hidx : window.length + out.length - dist + i % dist =
            window.length - (dist - out.length) + i := by omega
        rw [hidx, getElem!_append_left_exact window out _ (by omega),
            getElem!_pos window _ (by omega)]
    · have hmin : min (dist - out.length) len = dist - out.length := by omega
      have hseed_len : (out ++ pre).length = dist := by
        simp only [List.length_append, hpre_len, hmin]; omega
      have hloop := wrapCopyLoop_eq_mod (out ++ pre) (by omega) (len - min (dist - out.length) len)
        0 (out ++ pre) (by simp) (fun k _ => rfl) (fun k hk => by omega)
      change wrapCopyLoop (out ++ pre) 0 (len - min (dist - out.length) len) = _
      rw [hloop]
      simp only [List.append_assoc]
      congr 1
      unfold lzCopy
      apply List.ext_getElem
      · simp only [List.length_append, hpre_len, List.length_ofFn]; omega
      · intro i h1 h2
        simp only [List.length_ofFn] at h2
        simp only [List.getElem_ofFn, List.length_append]
        by_cases hi : i < dist - out.length
        · rw [List.getElem_append_left (by omega)]
          simp only [pre, List.getElem_take, List.getElem_drop]
          have hmod : i % dist = i := Nat.mod_eq_of_lt (by omega)
          have hidx : window.length + out.length - dist + i % dist =
              window.length - (dist - out.length) + i := by omega
          rw [hidx, getElem!_append_left_exact window out _ (by omega),
              getElem!_pos window _ (by omega)]
        · rw [List.getElem_append_right (by omega)]
          simp only [hpre_len, hmin, List.getElem_ofFn]
          rw [show out.length + (dist - out.length) = dist by omega]
          have hjmod_lt : (i - (dist - out.length)) % dist < dist :=
            Nat.mod_lt _ (Nat.pos_of_ne_zero hd0)
          have hdiv := Nat.div_add_mod (i - (dist - out.length)) dist
          by_cases hj_out : (i - (dist - out.length)) % dist < out.length
          · rw [getElem!_append_left_exact out pre _ hj_out]
            have himod : i % dist = (dist - out.length) + (i - (dist - out.length)) % dist := by
              have hrewrite : i = dist * ((i - (dist - out.length)) / dist) +
                  ((dist - out.length) + (i - (dist - out.length)) % dist) := by omega
              calc i % dist
                  = (dist * ((i - (dist - out.length)) / dist) +
                      ((dist - out.length) + (i - (dist - out.length)) % dist)) % dist :=
                    congrArg (· % dist) hrewrite
                _ = ((dist - out.length) + (i - (dist - out.length)) % dist) % dist :=
                    Nat.mul_add_mod _ _ _
                _ = (dist - out.length) + (i - (dist - out.length)) % dist :=
                    Nat.mod_eq_of_lt (by omega)
            have hidx : window.length + out.length - dist + i % dist =
                window.length + ((i - (dist - out.length)) % dist) := by omega
            rw [hidx, getElem!_append_right_exact window out _ hj_out]
          · have hsplit_j : (i - (dist - out.length)) % dist =
                out.length + ((i - (dist - out.length)) % dist - out.length) := by omega
            rw [hsplit_j, getElem!_append_right_exact out pre _ (by omega),
                getElem!_pos pre _ (by omega)]
            simp only [pre, List.getElem_take, List.getElem_drop]
            have himod : i % dist = (i - (dist - out.length)) % dist - out.length := by
              have hrewrite : i = dist * ((i - (dist - out.length)) / dist + 1) +
                  ((i - (dist - out.length)) % dist - out.length) := by
                rw [Nat.mul_add, Nat.mul_one]; omega
              calc i % dist
                  = (dist * ((i - (dist - out.length)) / dist + 1) +
                      ((i - (dist - out.length)) % dist - out.length)) % dist :=
                    congrArg (· % dist) hrewrite
                _ = ((i - (dist - out.length)) % dist - out.length) % dist :=
                    Nat.mul_add_mod _ _ _
                _ = (i - (dist - out.length)) % dist - out.length :=
                    Nat.mod_eq_of_lt (by omega)
            have hidx : window.length + out.length - dist + i % dist =
                window.length - (dist - out.length) +
                  ((i - (dist - out.length)) % dist - out.length) := by omega
            rw [hidx, getElem!_append_left_exact window out _ (by omega),
                getElem!_pos window _ (by omega)]

/-! ### 6.5 Sequential 3-Loop Staged Fast Path (`zone1Loop` → `zone2Loop` → `zone3Loop`) -/

/-- Zoned replay state: literal cursor `lp` and chunk-local output buffer `out`. -/
structure ZonedState where
  lp  : Nat
  out : List UInt8
  deriving Repr, DecidableEq

/-- Zone 1 / Zone 3 step: handles `litOnly` and `matchCmd` with `copyMatchWithWindowSeq`
    and explicit `dist == 0 || dist > window.length + out'.length` bounds check. -/
def stepSafe (window lits : List UInt8) (cmd : TokenCmd) (st : ZonedState) :
    CostRes ReplayCost ZonedState :=
  match cmd with
  | .litOnly k =>
      if lits.length < st.lp + k then .fail ReplayCost.zero
      else
        let litSlice := (lits.drop st.lp).take k
        .ok ⟨st.lp + k, st.out ++ litSlice⟩ (ReplayCost.tickLitOnlyCmd k)
  | .matchCmd k len dist =>
      if lits.length < st.lp + k then .fail ReplayCost.zero
      else
        let litSlice := (lits.drop st.lp).take k
        let out' := st.out ++ litSlice
        if dist == 0 || dist > window.length + out'.length then
          .fail (ReplayCost.tickLitRun k)
        else
          .ok ⟨st.lp + k, copyMatchWithWindowSeq window out' len dist⟩
            (ReplayCost.tickMatchCmd k len dist)

/-- **Zone 2 Hot Step (`stepZone2Hot`):**
    Genuinely omits BOTH the `dist == 0 || dist > o` check AND `copyMatchWithWindowSeq`!
    - For `k ≤ 8`: performs checked 8-byte slice read `readExact8 (lits ++ pad) st.lp` (which
      fails if `pad.length < 8` near the end of `lits`!), then takes `k` bytes.
    - For matches: calls `l2MatchCopy out' len dist` **directly** on `out'` with zero
      window fallback and zero distance check — sound ONLY because `out.length ≥ 32768`
      and `cmd` came from `unpackCmd` (`1 ≤ dist ≤ 32768`). -/
def stepZone2Hot (lits pad : List UInt8) (cmd : TokenCmd) (st : ZonedState) :
    CostRes ReplayCost ZonedState :=
  match cmd with
  | .litOnly k =>
      if lits.length < st.lp + k then .fail ReplayCost.zero
      else
        let litSlice := (lits.drop st.lp).take k
        .ok ⟨st.lp + k, st.out ++ litSlice⟩ (ReplayCost.tickLitOnlyCmd k)
  | .matchCmd k len dist =>
      if lits.length < st.lp + k then .fail ReplayCost.zero
      else if k ≤ 8 then
        match readExact8 (lits ++ pad) st.lp with
        | none => .fail ReplayCost.zero
        | some w8 =>
            let out' := st.out ++ w8.take k
            .ok ⟨st.lp + k, out' ++ l2MatchCopy out' len dist⟩
              (ReplayCost.tickMatchCmd k len dist)
      else
        let out' := st.out ++ (lits.drop st.lp).take k
        .ok ⟨st.lp + k, out' ++ l2MatchCopy out' len dist⟩
          (ReplayCost.tickMatchCmd k len dist)

/-- **Phase 1 Loop (`zone1Loop`):**
    Runs while `cmds ≠ [] ∧ st.out.length < 32768` (mirroring `tokens.rs:1545-1580`),
    returning `(remainingCmds, st1)`. -/
def zone1Loop (window lits : List UInt8) :
    List TokenCmd → ZonedState → CostRes ReplayCost (List TokenCmd × ZonedState)
  | [], st => CostRes.pure ([], st)
  | cmd :: rest, st =>
      if st.out.length < maxDist then
        CostRes.bind (stepSafe window lits cmd st)
          (fun st' => zone1Loop window lits rest st')
      else
        CostRes.pure (cmd :: rest, st)

/-- **Phase 2 Hot Loop (`zone2Loop`):**
    Entered ONLY once `st.out.length ≥ 32768`, runs while `st.out.length ≤ outSafe ∧ st.lp ≤ litsSafe`.
    Mirrors `tokens.rs:1586-1636`:
    - `matchCmd k len dist` with `k > 8` and `st.out.length + k > outSafe`: breaks permanently
      to Phase 3 WITHOUT consuming `cmd` (`ci -= 1; break;`)!
    - `litOnly k` pushing `st'.out.length > outSafe`: breaks to Phase 3 after applying `litOnly`.
    - Otherwise executes `stepZone2Hot` (unchecked `dist`, checked `readExact8`, real `l2MatchCopy`). -/
def zone2Loop (outSafe litsSafe : Nat) (lits pad : List UInt8) :
    List TokenCmd → ZonedState → CostRes ReplayCost (List TokenCmd × ZonedState)
  | [], st => CostRes.pure ([], st)
  | cmd :: rest, st =>
      if st.out.length ≤ outSafe && st.lp ≤ litsSafe then
        match cmd with
        | .matchCmd k len dist =>
            if k > 8 && st.out.length + k > outSafe then
              -- `ci -= 1; break;` — hand command back to Zone 3 tail!
              CostRes.pure (.matchCmd k len dist :: rest, st)
            else
              CostRes.bind (stepZone2Hot lits pad (.matchCmd k len dist) st)
                (fun st' => zone2Loop outSafe litsSafe lits pad rest st')
        | .litOnly k =>
            CostRes.bind (stepZone2Hot lits pad (.litOnly k) st)
              (fun st' =>
                if st'.out.length > outSafe then
                  CostRes.pure (rest, st')
                else
                  zone2Loop outSafe litsSafe lits pad rest st')
      else
        CostRes.pure (cmd :: rest, st)

/-- **Phase 3 Tail Loop (`zone3Loop`):**
    Drains all remaining commands after Phase 2 exits (`tokens.rs:1643-1683`). -/
def zone3Loop (window lits : List UInt8) :
    List TokenCmd → ZonedState → CostRes ReplayCost ZonedState
  | [], st => CostRes.pure st
  | cmd :: rest, st =>
      CostRes.bind (stepSafe window lits cmd st)
        (fun st' => zone3Loop window lits rest st')

/-- **Complete Sequential 3-Zone Packed Fast-Path Replay (`runReplayZonedPacked`):**
    Unpacks 32-bit words via `unpackCmd`, runs `zone1Loop` → `zone2Loop` → `zone3Loop`,
    and returns `window ++ finalState.out`. -/
def runReplayZonedPacked (outSafe litsSafe : Nat)
    (window lits pad : List UInt8) (words : List UInt32) :
    CostRes ReplayCost (List UInt8) :=
  let cmds := words.map unpackCmd
  CostRes.bind (zone1Loop window lits cmds ⟨0, []⟩) fun p1 =>
    CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2) fun p2 =>
      CostRes.bind (zone3Loop window lits p2.1 p2.2) fun stFinal =>
        CostRes.pure (window ++ stFinal.out)

/-- Exact-acceptance version of `runReplayZonedPacked` checking `stFinal.lp == lits.length`
    and `stFinal.out.length == expectedChunkLen` (mirrors `tokens.rs:1685-1687`). -/
def runReplayZonedPackedExact (outSafe litsSafe expectedChunkLen : Nat)
    (window lits pad : List UInt8) (words : List UInt32) :
    CostRes ReplayCost (List UInt8) :=
  let cmds := words.map unpackCmd
  CostRes.bind (zone1Loop window lits cmds ⟨0, []⟩) fun p1 =>
    CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2) fun p2 =>
      CostRes.bind (zone3Loop window lits p2.1 p2.2) fun stFinal =>
        if stFinal.lp == lits.length && stFinal.out.length == expectedChunkLen then
          CostRes.pure (window ++ stFinal.out)
        else
          .fail ReplayCost.zero

private theorem stepSafe_invariants (window lits : List UInt8) (cmd : TokenCmd)
    (st st' : ZonedState) (c : ReplayCost)
    (h : stepSafe window lits cmd st = .ok st' c) :
    st'.lp ≤ lits.length ∧ st.out.length ≤ st'.out.length := by
  cases cmd with
  | litOnly k =>
      simp only [stepSafe] at h
      split at h
      · contradiction
      · rename_i hle
        simp only [CostRes.ok.injEq] at h
        obtain ⟨rfl, _⟩ := h
        dsimp only
        refine ⟨by omega, by simp [List.length_append]⟩
  | matchCmd k len dist =>
      simp only [stepSafe] at h
      split at h
      · contradiction
      · rename_i hle
        split at h
        · contradiction
        · rename_i hok
          simp only [CostRes.ok.injEq] at h
          obtain ⟨rfl, _⟩ := h
          dsimp only
          have hd : dist ≠ 0 ∧ dist ≤ window.length + (st.out ++ (lits.drop st.lp).take k).length := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at hok
            exact hok
          rw [copyMatchWithWindowSeq_eq_lzCopy window _ len dist hd.1 hd.2]
          refine ⟨by omega, by simp [List.length_append]⟩

/-- `stepSafe` refines `instReplayAlgCost` on `(lits.drop st.lp, window ++ st.out)`. -/
private theorem stepSafe_refines (window lits : List UInt8) (cmd : TokenCmd) (st : ZonedState)
    (hlp : st.lp ≤ lits.length) :
    (stepSafe window lits cmd st).mapVal (fun st' => (lits.drop st'.lp, window ++ st'.out)) =
      match cmd with
      | .litOnly k =>
          ReplayAlg.onLitOnly (M := CostRes ReplayCost) (St := ByteReplayState) k (lits.drop st.lp, window ++ st.out)
      | .matchCmd k len dist =>
          ReplayAlg.onMatchCmd (M := CostRes ReplayCost) (St := ByteReplayState) k len dist (lits.drop st.lp, window ++ st.out) := by
  cases cmd with
  | litOnly k =>
      simp only [stepSafe, ReplayAlg.onLitOnly, List.length_drop]
      by_cases hlt : lits.length < st.lp + k
      · have hlt' : lits.length - st.lp < k := by omega
        simp [hlt, hlt', CostRes.mapVal]
      · have hlt' : ¬ (lits.length - st.lp < k) := by omega
        simp only [hlt, hlt', ↓reduceIte, CostRes.mapVal, List.drop_drop, List.append_assoc]
  | matchCmd k len dist =>
      simp only [stepSafe, ReplayAlg.onMatchCmd, List.length_drop]
      by_cases hlt : lits.length < st.lp + k
      · have hlt' : lits.length - st.lp < k := by omega
        simp [hlt, hlt', CostRes.mapVal]
      · have hlt' : ¬ (lits.length - st.lp < k) := by omega
        simp only [hlt, hlt', ↓reduceIte]
        have hlen_eq : (window ++ st.out ++ (lits.drop st.lp).take k).length =
            window.length + (st.out ++ (lits.drop st.lp).take k).length := by
          simp [List.length_append]
        rw [hlen_eq]
        split
        · simp [CostRes.mapVal]
        · rename_i hok
          have hd : dist ≠ 0 ∧ dist ≤ window.length + (st.out ++ (lits.drop st.lp).take k).length := by
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or, Nat.not_lt] at hok
            exact hok
          simp only [CostRes.mapVal, List.drop_drop]
          rw [copyMatchWithWindowSeq_eq_lzCopy window _ len dist hd.1 hd.2,
              ← List.append_assoc, ← List.append_assoc]

/-- **Genuine Load-Bearing Zone 2 Equivalence (`stepZone2Hot_eq_stepSafe`):**
    Requires BOTH:
    - `hpad : 8 ≤ pad.length` (so `readExact8` succeeds on `lits ++ pad`),
    - `hvalid : cmd.valid` (so `1 ≤ dist ≤ 32768`), AND
    - `hwin : maxDist ≤ st.out.length` (so `dist ≤ out'.length`, justifying the omitted
      bounds check and omitted window fallback in Zone 2!). -/
private theorem stepZone2Hot_eq_stepSafe (window lits pad : List UInt8)
    (hpad : 8 ≤ pad.length) (cmd : TokenCmd) (hvalid : cmd.valid) (st : ZonedState)
    (hwin : maxDist ≤ st.out.length) :
    stepZone2Hot lits pad cmd st = stepSafe window lits cmd st := by
  cases cmd with
  | litOnly k => rfl
  | matchCmd k len dist =>
      simp only [TokenCmd.valid, minDist, maxDist] at hvalid
      obtain ⟨_, _, _, hd_min, hd_max⟩ := hvalid
      simp only [stepZone2Hot, stepSafe]
      by_cases hlt : lits.length < st.lp + k
      · simp [hlt]
      · simp only [hlt, ↓reduceIte]
        have hd0 : dist ≠ 0 := by omega
        have hle_out : dist ≤ (st.out ++ (lits.drop st.lp).take k).length := by
          simp only [List.length_append]
          dsimp [maxDist] at hwin
          omega
        have hnotbad : (dist == 0 || decide (dist > window.length +
            (st.out ++ (lits.drop st.lp).take k).length)) = false := by
          simp only [Bool.or_eq_false_iff, beq_eq_false_iff_ne, decide_eq_false_iff_not, Nat.not_lt]
          exact ⟨hd0, by omega⟩
        simp only [hnotbad, Bool.false_eq_true, ↓reduceIte]
        have hcmw : copyMatchWithWindowSeq window (st.out ++ (lits.drop st.lp).take k) len dist =
            (st.out ++ (lits.drop st.lp).take k) ++
              lzCopy (st.out ++ (lits.drop st.lp).take k) len dist := by
          unfold copyMatchWithWindowSeq
          simp only [hle_out, ↓reduceIte]
        have hl2 := l2MatchCopy_eq_lzCopy (st.out ++ (lits.drop st.lp).take k) len dist hd0 hle_out
        by_cases hk8 : k ≤ 8
        · simp only [hk8, ↓reduceIte]
          have ⟨hread, hslice⟩ := readExact8_padded_eq_exact lits pad st.lp k hpad (by omega) hk8
          rw [hread]
          simp only [hslice, hl2, hcmw]
        · simp only [hk8, ↓reduceIte, hl2, hcmw]

/-- Phase 3 loop (`zone3Loop`) refines `runReplay (M := CostRes ReplayCost)`. -/
private theorem zone3Loop_refines (window lits : List UInt8) :
    ∀ (cmds : List TokenCmd) (st : ZonedState),
      st.lp ≤ lits.length →
      (zone3Loop window lits cmds st).mapVal (fun st' => (lits.drop st'.lp, window ++ st'.out)) =
        runReplay (M := CostRes ReplayCost) (St := ByteReplayState) cmds (lits.drop st.lp, window ++ st.out)
  | [], st, _ => rfl
  | cmd :: rest, st, hlp => by
      simp only [zone3Loop]
      rw [CostRes.mapVal_bind]
      have href := stepSafe_refines window lits cmd st hlp
      cases cmd with
      | litOnly k =>
          dsimp only at href
          simp only [runReplay, ReplayAlg.bindM]
          rw [← href]
          cases hs : stepSafe window lits (.litOnly k) st with
          | fail c => rfl
          | ok st' c =>
              have hinv := stepSafe_invariants window lits (.litOnly k) st st' c hs
              dsimp only [CostRes.mapVal]
              exact CostRes.bind_ok_congr st' c
                (fun s => (zone3Loop window lits rest s).mapVal (fun s' => (lits.drop s'.lp, window ++ s'.out)))
                (fun s => runReplay (M := CostRes ReplayCost) (St := ByteReplayState) rest (lits.drop s.lp, window ++ s.out))
                (zone3Loop_refines window lits rest st' hinv.1)
      | matchCmd k len dist =>
          dsimp only at href
          simp only [runReplay, ReplayAlg.bindM]
          rw [← href]
          cases hs : stepSafe window lits (.matchCmd k len dist) st with
          | fail c => rfl
          | ok st' c =>
              have hinv := stepSafe_invariants window lits (.matchCmd k len dist) st st' c hs
              dsimp only [CostRes.mapVal]
              exact CostRes.bind_ok_congr st' c
                (fun s => (zone3Loop window lits rest s).mapVal (fun s' => (lits.drop s'.lp, window ++ s'.out)))
                (fun s => runReplay (M := CostRes ReplayCost) (St := ByteReplayState) rest (lits.drop s.lp, window ++ s.out))
                (zone3Loop_refines window lits rest st' hinv.1)

/-- Phase 3 loop preserves `st.lp ≤ lits.length`. -/
private theorem zone3Loop_lp_le (window lits : List UInt8) :
    ∀ (cs : List TokenCmd) (s0 s1 : ZonedState) (c : ReplayCost),
      s0.lp ≤ lits.length →
      zone3Loop window lits cs s0 = .ok s1 c →
      s1.lp ≤ lits.length
  | [], s0, s1, c, h0, h => by
      simp only [zone3Loop, CostRes.pure, CostRes.ok.injEq] at h
      obtain ⟨rfl, _⟩ := h; exact h0
  | cm :: rest, s0, s1, c, h0, h => by
      simp only [zone3Loop] at h
      rw [CostRes.bind_ok_iff] at h
      obtain ⟨sm, c1, c2, h1, h2, _⟩ := h
      exact zone3Loop_lp_le window lits rest sm s1 c2 (stepSafe_invariants window lits cm s0 sm c1 h1).1 h2

/-- Phase 2 followed by Phase 3 equals Phase 3 directly, PROVIDED `maxDist ≤ st.out.length`,
    `8 ≤ pad.length`, and every command satisfies `TokenCmd.valid`! -/
private theorem zone2_then_zone3_eq_zone3 (outSafe litsSafe : Nat)
    (window lits pad : List UInt8) (hpad : 8 ≤ pad.length) :
    ∀ (cmds : List TokenCmd) (st : ZonedState),
      (∀ c ∈ cmds, c.valid) →
      maxDist ≤ st.out.length →
      CostRes.bind (zone2Loop outSafe litsSafe lits pad cmds st)
        (fun p2 => zone3Loop window lits p2.1 p2.2) =
      zone3Loop window lits cmds st
  | [], st, _, _ => by
      simp only [zone2Loop, CostRes.pure_bind, zone3Loop]
  | cmd :: rest, st, hvalid, hwin => by
      have hvc : cmd.valid := hvalid cmd List.mem_cons_self
      have hvr : ∀ c ∈ rest, c.valid := fun c hc => hvalid c (List.mem_cons_of_mem _ hc)
      simp only [zone2Loop]
      by_cases hcond : (st.out.length ≤ outSafe && st.lp ≤ litsSafe) = true
      · simp only [hcond, ↓reduceIte]
        cases cmd with
        | matchCmd k len dist =>
            dsimp only
            by_cases hbrk : (k > 8 && st.out.length + k > outSafe) = true
            · simp only [hbrk, ↓reduceIte, CostRes.pure_bind]
            · simp only [hbrk, Bool.false_eq_true, ↓reduceIte]
              rw [stepZone2Hot_eq_stepSafe window lits pad hpad (.matchCmd k len dist) hvc st hwin,
                  CostRes.bind_assoc]
              simp only [zone3Loop]
              cases hs : stepSafe window lits (.matchCmd k len dist) st with
              | fail c => rfl
              | ok st' c =>
                  have hinv := stepSafe_invariants window lits (.matchCmd k len dist) st st' c hs
                  exact CostRes.bind_ok_congr st' c _ _
                    (zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad rest st'
                      hvr (Nat.le_trans hwin hinv.2))
        | litOnly k =>
            dsimp only
            rw [stepZone2Hot_eq_stepSafe window lits pad hpad (.litOnly k) hvc st hwin,
                CostRes.bind_assoc]
            simp only [zone3Loop]
            cases hs : stepSafe window lits (.litOnly k) st with
            | fail c => rfl
            | ok st' c =>
                have hinv := stepSafe_invariants window lits (.litOnly k) st st' c hs
                refine CostRes.bind_ok_congr st' c _ _ ?_
                by_cases hover : st'.out.length > outSafe
                · simp only [hover, ↓reduceIte, CostRes.pure_bind]
                · simp only [hover, ↓reduceIte]
                  exact zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad rest st'
                    hvr (Nat.le_trans hwin hinv.2)
      · simp only [hcond, Bool.false_eq_true, ↓reduceIte, CostRes.pure_bind]

/-- Phase 1 followed by Phase 2 followed by Phase 3 equals Phase 3 directly!
    Note how Phase 1 guarantees `maxDist ≤ st.out.length` upon exiting into Phase 2
    (when `remCmds ≠ []`), discharging the exact precondition of `zone2_then_zone3_eq_zone3`. -/
private theorem zone1_then_zone2_then_zone3_eq_zone3 (outSafe litsSafe : Nat)
    (window lits pad : List UInt8) (hpad : 8 ≤ pad.length) :
    ∀ (cmds : List TokenCmd) (st : ZonedState),
      (∀ c ∈ cmds, c.valid) →
      CostRes.bind (zone1Loop window lits cmds st)
        (fun p1 =>
          CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2)
            (fun p2 => zone3Loop window lits p2.1 p2.2)) =
      zone3Loop window lits cmds st
  | [], st, _ => by
      simp only [zone1Loop, CostRes.pure_bind, zone2Loop, zone3Loop]
  | cmd :: rest, st, hvalid => by
      have hvr : ∀ c ∈ rest, c.valid := fun c hc => hvalid c (List.mem_cons_of_mem _ hc)
      simp only [zone1Loop]
      by_cases hlt : st.out.length < maxDist
      · simp only [hlt, ↓reduceIte, CostRes.bind_assoc]
        simp only [zone3Loop]
        cases hs : stepSafe window lits cmd st with
        | fail c => rfl
        | ok st' c =>
            exact CostRes.bind_ok_congr st' c _ _
              (zone1_then_zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad
                rest st' hvr)
      · simp only [hlt, ↓reduceIte, CostRes.pure_bind]
        exact zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad (cmd :: rest) st
          hvalid (Nat.le_of_not_lt hlt)

/-- **Checked Semantic Refinement & Cost Preservation of Sequential 3-Zone Packed Replay:**
    For any packed 32-bit command stream `words : List UInt32`, window `window`, literals
    `lits`, 8-byte pad `pad` (`8 ≤ pad.length`), and arbitrary Zone-2 thresholds
    `(outSafe, litsSafe)`, running the sequential 3-loop fast path (`zone1Loop` → `zone2Loop`
    with unchecked `dist`, checked `readExact8`, and real exponential-doubling `l2MatchCopy`
    → `zone3Loop`) equals `replayCounted lits (words.map unpackCmd) window` in BOTH output
    bytes AND exact `ReplayCost` ticks (including prefix cost on failure!). -/
theorem runReplayZonedPacked_refines_replayCounted (outSafe litsSafe : Nat)
    (window lits pad : List UInt8) (hpad : 8 ≤ pad.length) (words : List UInt32) :
    runReplayZonedPacked outSafe litsSafe window lits pad words =
      replayCounted lits (words.map unpackCmd) window := by
  unfold runReplayZonedPacked replayCounted
  have hvalid : ∀ c ∈ words.map unpackCmd, c.valid := by
    intro c hc
    simp only [List.mem_map] at hc
    obtain ⟨w, _, rfl⟩ := hc
    exact unpackCmd_valid w
  have hchain :
      CostRes.bind (zone1Loop window lits (words.map unpackCmd) ⟨0, []⟩)
        (fun p1 =>
          CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2)
            (fun p2 =>
              CostRes.bind (zone3Loop window lits p2.1 p2.2)
                (fun stFinal => CostRes.pure (window ++ stFinal.out)))) =
      CostRes.bind
        (CostRes.bind (zone1Loop window lits (words.map unpackCmd) ⟨0, []⟩)
          (fun p1 =>
            CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2)
              (fun p2 => zone3Loop window lits p2.1 p2.2)))
        (fun stFinal => CostRes.pure (window ++ stFinal.out)) := by
    simp only [CostRes.bind_assoc]
  rw [hchain, zone1_then_zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad
        (words.map unpackCmd) ⟨0, []⟩ hvalid]
  have href := zone3Loop_refines window lits (words.map unpackCmd) ⟨0, []⟩ (Nat.zero_le _)
  simp only [List.drop_zero, List.append_nil] at href
  rw [← href]
  cases h3 : zone3Loop window lits (words.map unpackCmd) ⟨0, []⟩ with
  | fail c => rfl
  | ok st c =>
      simp only [CostRes.bind, CostRes.pure, CostRes.mapVal, CostMonoid.add_zero]

/-- Corollary: erasing `runReplayZonedPacked` recovers `replayTokens`, and on success its
    ticks equal `tokenReplayDistillate (words.map unpackCmd)`. -/
theorem runReplayZonedPacked_erase_and_distillate (outSafe litsSafe : Nat)
    (window lits pad : List UInt8) (hpad : 8 ≤ pad.length) (words : List UInt32) :
    (runReplayZonedPacked outSafe litsSafe window lits pad words).erase =
      replayTokens lits (words.map unpackCmd) window ∧
    (∀ out c,
      runReplayZonedPacked outSafe litsSafe window lits pad words = .ok out c →
      c = tokenReplayDistillate (words.map unpackCmd)) := by
  rw [runReplayZonedPacked_refines_replayCounted outSafe litsSafe window lits pad hpad words]
  exact ⟨replayCounted_erase lits (words.map unpackCmd) window,
         fun out c h => (replayCounted_cost_eq_distillate_of_ok lits (words.map unpackCmd) window out c h).1⟩

/-- **Exact-Acceptance Refinement (`runReplayZonedPackedExact_refines`):**
    Adding the final `lp == lits.length ∧ out.length == expectedChunkLen` check (matching
    `tokens.rs:1685-1687`, rejecting trailing unconsumed literals and output-length mismatch)
    agrees identically with `replayCountedExact`. -/
theorem runReplayZonedPackedExact_refines (outSafe litsSafe expectedChunkLen : Nat)
    (window lits pad : List UInt8) (hpad : 8 ≤ pad.length) (words : List UInt32) :
    runReplayZonedPackedExact outSafe litsSafe expectedChunkLen window lits pad words =
      replayCountedExact lits (words.map unpackCmd) window expectedChunkLen := by
  unfold runReplayZonedPackedExact replayCountedExact
  have hvalid : ∀ c ∈ words.map unpackCmd, c.valid := by
    intro c hc
    simp only [List.mem_map] at hc
    obtain ⟨w, _, rfl⟩ := hc
    exact unpackCmd_valid w
  have hchain :
      CostRes.bind (zone1Loop window lits (words.map unpackCmd) ⟨0, []⟩)
        (fun p1 =>
          CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2)
            (fun p2 =>
              CostRes.bind (zone3Loop window lits p2.1 p2.2)
                (fun stFinal =>
                  if stFinal.lp == lits.length && stFinal.out.length == expectedChunkLen then
                    CostRes.pure (window ++ stFinal.out)
                  else .fail ReplayCost.zero))) =
      CostRes.bind
        (CostRes.bind (zone1Loop window lits (words.map unpackCmd) ⟨0, []⟩)
          (fun p1 =>
            CostRes.bind (zone2Loop outSafe litsSafe lits pad p1.1 p1.2)
              (fun p2 => zone3Loop window lits p2.1 p2.2)))
        (fun stFinal =>
          if stFinal.lp == lits.length && stFinal.out.length == expectedChunkLen then
            CostRes.pure (window ++ stFinal.out)
          else .fail ReplayCost.zero) := by
    simp only [CostRes.bind_assoc]
  rw [hchain, zone1_then_zone2_then_zone3_eq_zone3 outSafe litsSafe window lits pad hpad
        (words.map unpackCmd) ⟨0, []⟩ hvalid]
  have href := zone3Loop_refines window lits (words.map unpackCmd) ⟨0, []⟩ (Nat.zero_le _)
  simp only [List.drop_zero, List.append_nil] at href
  rw [← href]
  cases h3 : zone3Loop window lits (words.map unpackCmd) ⟨0, []⟩ with
  | fail c => rfl
  | ok st c =>
      have hle := zone3Loop_lp_le window lits (words.map unpackCmd) ⟨0, []⟩ st c (Nat.zero_le _) h3
      have hempty : (lits.drop st.lp).isEmpty = (st.lp == lits.length) := by
        cases hdrop : lits.drop st.lp with
        | nil =>
            have hlen : (lits.drop st.lp).length = 0 := by simp [hdrop]
            rw [List.length_drop] at hlen
            have heq : st.lp = lits.length := by omega
            simp [heq]
        | cons _ _ =>
            have hlen : (lits.drop st.lp).length ≥ 1 := by simp [hdrop]
            rw [List.length_drop] at hlen
            have hne : st.lp ≠ lits.length := by omega
            simp [hne]
      have hlen_eq : ((window ++ st.out).length == window.length + expectedChunkLen) =
          (st.out.length == expectedChunkLen) := by
        simp only [List.length_append]
        by_cases h : st.out.length = expectedChunkLen
        · simp [h]
        · have h' : window.length + st.out.length ≠ window.length + expectedChunkLen := by omega
          rw [beq_eq_false_iff_ne.mpr h, beq_eq_false_iff_ne.mpr h']
      dsimp only [CostRes.mapVal]
      unfold CostRes.bind
      dsimp only
      rw [hempty, hlen_eq]

/-- Non-vacuity witness showing `replayCountedExact` rejects trailing unconsumed literals
    (unlike unguarded `replayCounted`). -/
theorem replayCountedExact_rejects_trailing_lits :
    replayCounted [65, 66, 67] [.litOnly 1] [] = .ok [65] (ReplayCost.tickLitOnlyCmd 1) ∧
    replayCountedExact [65, 66, 67] [.litOnly 1] [] 1 = .fail (ReplayCost.tickLitOnlyCmd 1) := by
  constructor <;> rfl

end Upigz.SingleSourceCost

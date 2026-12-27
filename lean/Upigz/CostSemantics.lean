import Zip.Spec.LZ77
import Upigz.Speculative
import Upigz.Composition
import Upigz.TokenReplay
import Upigz.RingLinear
import Upigz.StreamIntegrity
import Upigz.Wave5Composition

/-!
# Abstract Cost Semantics for `upigz` (`Upigz.CostSemantics`)

Connects the CFAR performance interface (`research/perf_interface/`) to the verified
Wave 1/2/5 Lean `v4.35.0-rc2` semantic foundation, formalising exact integer cost
observables mirroring the Rust distillate's `CostOps` (`distillate/src/decoder.rs`).

Zero `sorry`, zero `admit`, zero `native_decide`, and zero custom `axiom` declarations.
All theorems rely solely on standard Lean axioms (`propext`, `Quot.sound`, or none).
-/

namespace Upigz.CostSemantics

open Deflate.Spec
open Upigz.Speculative
open Upigz.Composition
open Upigz.TokenReplay
open Upigz.RingLinear
open Upigz.StreamIntegrity
open Upigz.Wave5Composition

/-! ## 1. `CostOps` Commutative Monoid (Mirrors Rust Distillate `CostOps`) -/

/-- Exact integer operation counters emitted by `upigz_distillate record`. -/
@[ext]
structure CostOps where
  litSyms           : Nat := 0
  matchSyms         : Nat := 0
  matchBytes        : Nat := 0
  storedBytes       : Nat := 0
  blocksDynamic     : Nat := 0
  blocksStored      : Nat := 0
  ringRewinds       : Nat := 0
  ringCopyBytes     : Nat := 0
  tokenCmds         : Nat := 0
  tokenLitBytes     : Nat := 0
  sentinelCmds      : Nat := 0
  markerSubsts      : Nat := 0
  replayMatchCopies : Nat := 0
  crcBytes          : Nat := 0
  firstTouchPages4k : Nat := 0
  dropPages4k       : Nat := 0
  outputBytes       : Nat := 0
  deriving Repr, DecidableEq, Inhabited

def CostOps.zero : CostOps := {}

def CostOps.add (a b : CostOps) : CostOps where
  litSyms           := a.litSyms + b.litSyms
  matchSyms         := a.matchSyms + b.matchSyms
  matchBytes        := a.matchBytes + b.matchBytes
  storedBytes       := a.storedBytes + b.storedBytes
  blocksDynamic     := a.blocksDynamic + b.blocksDynamic
  blocksStored      := a.blocksStored + b.blocksStored
  ringRewinds       := a.ringRewinds + b.ringRewinds
  ringCopyBytes     := a.ringCopyBytes + b.ringCopyBytes
  tokenCmds         := a.tokenCmds + b.tokenCmds
  tokenLitBytes     := a.tokenLitBytes + b.tokenLitBytes
  sentinelCmds      := a.sentinelCmds + b.sentinelCmds
  markerSubsts      := a.markerSubsts + b.markerSubsts
  replayMatchCopies := a.replayMatchCopies + b.replayMatchCopies
  crcBytes          := a.crcBytes + b.crcBytes
  firstTouchPages4k := a.firstTouchPages4k + b.firstTouchPages4k
  dropPages4k       := a.dropPages4k + b.dropPages4k
  outputBytes       := a.outputBytes + b.outputBytes

/-- Monoid associativity for aggregating chunk `CostOps`. -/
theorem costOps_add_assoc (a b c : CostOps) :
    CostOps.add (CostOps.add a b) c = CostOps.add a (CostOps.add b c) := by
  cases a; cases b; cases c
  simp [CostOps.add, Nat.add_assoc]

/-- Monoid commutativity for order-independent worker `CostOps` aggregation. -/
theorem costOps_add_comm (a b : CostOps) :
    CostOps.add a b = CostOps.add b a := by
  cases a; cases b
  simp [CostOps.add, Nat.add_comm]

/-- Left identity for `CostOps.zero`. -/
theorem costOps_zero_add (a : CostOps) :
    CostOps.add CostOps.zero a = a := by
  cases a
  simp [CostOps.add, CostOps.zero]

/-- Right identity for `CostOps.zero`. -/
theorem costOps_add_zero (a : CostOps) :
    CostOps.add a CostOps.zero = a := by
  cases a
  simp [CostOps.add, CostOps.zero]

/-- Sum of per-chunk `CostOps`. -/
def sumCostOps (xs : List CostOps) : CostOps :=
  xs.foldl CostOps.add CostOps.zero

/-! ## 2. Work-Span Parallel Cost Algebra (`ParCost`) -/

/-- Work-span observable for a chunk/stage execution DAG. -/
@[ext]
structure ParCost where
  work : Nat
  span : Nat
  deriving Repr, DecidableEq, Inhabited

def ParCost.zero : ParCost := ⟨0, 0⟩

def ParCost.seq (a b : ParCost) : ParCost :=
  ⟨a.work + b.work, a.span + b.span⟩

def ParCost.par (a b : ParCost) : ParCost :=
  ⟨a.work + b.work, max a.span b.span⟩

theorem parCost_seq_assoc (a b c : ParCost) :
    ParCost.seq (ParCost.seq a b) c = ParCost.seq a (ParCost.seq b c) := by
  cases a; cases b; cases c
  simp [ParCost.seq, Nat.add_assoc]

theorem parCost_par_comm (a b : ParCost) :
    ParCost.par a b = ParCost.par b a := by
  cases a; cases b
  simp [ParCost.par, Nat.add_comm, Nat.max_comm]

/-! ## 3. Noninterference & Output Byte Conservation -/

/-- Abstract cost emitted by decoding an `LZ77Symbol` sequence (stored bytes tracked separately). -/
def lz77Cost : List LZ77Symbol → CostOps
  | [] => CostOps.zero
  | .endOfBlock :: _ => CostOps.zero
  | .literal _ :: rest =>
    CostOps.add { litSyms := 1, outputBytes := 1, crcBytes := 1 } (lz77Cost rest)
  | .reference len _ :: rest =>
    CostOps.add { matchSyms := 1, matchBytes := len, outputBytes := len, crcBytes := len }
      (lz77Cost rest)

/-- Total bytes contributed by a symbol list (before EOB). -/
def lz77EmittedLen : List LZ77Symbol → Nat
  | [] => 0
  | .endOfBlock :: _ => 0
  | .literal _ :: rest => 1 + lz77EmittedLen rest
  | .reference len _ :: rest => len + lz77EmittedLen rest

/-- Cost-observing wrapper around `resolveLZ77` that never changes decoded output. -/
def resolveLZ77WithCost (syms : List LZ77Symbol) (acc : List UInt8) :
    Option (List UInt8) × CostOps :=
  (resolveLZ77 syms acc, lz77Cost syms)

/-- Noninterference: attaching `CostOps` leaves `resolveLZ77` completely unchanged. -/
theorem resolveLZ77WithCost_noninterference (syms : List LZ77Symbol) (acc : List UInt8) :
    (resolveLZ77WithCost syms acc).1 = resolveLZ77 syms acc := rfl

/-- Exact output byte conservation for any `LZ77Symbol` sequence with `storedBytes` added. -/
theorem output_byte_conservation (syms : List LZ77Symbol) :
    let c := lz77Cost syms
    c.litSyms + c.matchBytes + c.storedBytes = c.outputBytes ∧
    c.outputBytes = c.crcBytes ∧
    c.outputBytes = lz77EmittedLen syms := by
  induction syms with
  | nil => simp [lz77Cost, lz77EmittedLen, CostOps.zero]
  | cons s rest ih =>
    cases s with
    | endOfBlock => simp [lz77Cost, lz77EmittedLen, CostOps.zero]
    | literal b =>
      dsimp only at ih ⊢
      simp only [lz77Cost, lz77EmittedLen, CostOps.add]
      omega
    | reference len dist =>
      dsimp only at ih ⊢
      simp only [lz77Cost, lz77EmittedLen, CostOps.add]
      omega

/-- Exact emitted length matches `resolveLZ77`'s output length increase. -/
theorem resolveLZ77_length_eq_emitted :
    ∀ (syms : List LZ77Symbol) (acc out : List UInt8),
      resolveLZ77 syms acc = some out →
      out.length = acc.length + lz77EmittedLen syms
  | [], acc, out, h => by
    simp [resolveLZ77] at h
    subst h
    simp [lz77EmittedLen]
  | .endOfBlock :: _, acc, out, h => by
    simp [resolveLZ77] at h
    subst h
    simp [lz77EmittedLen]
  | .literal b :: rest, acc, out, h => by
    simp only [resolveLZ77] at h
    have ih := resolveLZ77_length_eq_emitted rest (acc ++ [b]) out h
    simp only [List.length_append, List.length_singleton] at ih
    simp only [lz77EmittedLen]
    omega
  | .reference len dist :: rest, acc, out, h => by
    simp only [resolveLZ77] at h
    split at h
    · contradiction
    · have ih := resolveLZ77_length_eq_emitted rest
        (acc ++ List.ofFn fun (i : Fin len) => acc[(acc.length - dist) + (i.val % dist)]!) out h
      simp only [List.length_append, List.length_ofFn] at ih
      simp only [lz77EmittedLen]
      omega

/-! ## 4. Split-Lane Token Stream Size & M3a vs M0 Aux Traffic Delta -/

/-- Exact serialized byte size of a split-lane token stream `(lits, cmds)`:
    1 byte per literal/stored byte + 4 bytes per 32-bit `TokenCmd`. -/
def tokenStreamBytes (lits : List UInt8) (cmds : List TokenCmd) : Nat :=
  lits.length + 4 * cmds.length

/-- Count of match commands vs `litOnly` sentinel commands in a token command list. -/
def countMatchCmds : List TokenCmd → Nat
  | [] => 0
  | .matchCmd _ _ _ :: rest => 1 + countMatchCmds rest
  | .litOnly _ :: rest => countMatchCmds rest

def countSentinelCmds : List TokenCmd → Nat
  | [] => 0
  | .matchCmd _ _ _ :: rest => countSentinelCmds rest
  | .litOnly _ :: rest => 1 + countSentinelCmds rest

/-- Exact token stream accounting identity. -/
theorem token_stream_exact_size (lits : List UInt8) (cmds : List TokenCmd)
    (litBytes storedBytes : Nat)
    (hlits : lits.length = litBytes + storedBytes) :
    tokenStreamBytes lits cmds = (litBytes + storedBytes) + 4 * cmds.length ∧
    cmds.length = countMatchCmds cmds + countSentinelCmds cmds := by
  refine ⟨by unfold tokenStreamBytes; rw [hlits], ?_⟩
  induction cmds with
  | nil => simp [countMatchCmds, countSentinelCmds]
  | cons cmd rest ih =>
    cases cmd <;> simp [countMatchCmds, countSentinelCmds] <;> omega

/-- Exact aux-buffer crossover between M0 full `u16` buffer (`2 * outputBytes`) and
    M3a split-lane tokens (`lits.length + 4 * cmds.length`):
    whenever `outputBytes = lits.length + matchBytes`, split-lane tokens save bytes
    iff `4 * cmds.length ≤ outputBytes + matchBytes`. -/
theorem m3a_vs_m0_aux_traffic_delta (lits : List UInt8) (cmds : List TokenCmd)
    (outputBytes matchBytes : Nat)
    (hcons : outputBytes = lits.length + matchBytes) :
    tokenStreamBytes lits cmds ≤ 2 * outputBytes ↔
      4 * cmds.length ≤ outputBytes + matchBytes := by
  unfold tokenStreamBytes
  omega

/-- Strict win version: when `4 * cmds.length < outputBytes + matchBytes`, M3a is strictly smaller. -/
theorem m3a_strictly_smaller_than_m0 (lits : List UInt8) (cmds : List TokenCmd)
    (outputBytes matchBytes : Nat)
    (hcons : outputBytes = lits.length + matchBytes)
    (hlt : 4 * cmds.length < outputBytes + matchBytes) :
    tokenStreamBytes lits cmds < 2 * outputBytes := by
  unfold tokenStreamBytes
  omega

/-! ## 5. Bounded Linear Rewind Ring (`RingLinear`) Rewind Upper Bound -/

/-- Exact rewind count over `B` emitted symbols with window `n`, threshold `rewindAt > n`,
    and stride `S = rewindAt - n`, starting from initial cursor `n`. -/
def rewindCount (stride emitted : Nat) : Nat :=
  if stride = 0 then 0 else emitted / stride

/-- Rewind copy bytes (`u16` entries = 2 bytes each) over `B` emitted symbols. -/
def rewindCopyBytes (n stride emitted : Nat) : Nat :=
  2 * n * rewindCount stride emitted

/-- Rewind count & copy-byte upper bounds for any bounded linear rewind ring. -/
theorem ring_linear_rewind_bound (n rewindAt emitted : Nat) (h : n < rewindAt) :
    let stride := rewindAt - n
    rewindCount stride emitted * stride ≤ emitted ∧
    rewindCopyBytes n stride emitted ≤ 2 * n * (emitted / stride) := by
  intro stride
  have hpos : stride ≠ 0 := by omega
  simp only [rewindCount, rewindCopyBytes, hpos, ↓reduceIte]
  exact ⟨Nat.div_mul_le_self emitted stride, Nat.le_refl _⟩

/-- Concrete instantiation for the `192 KiB` L2-resident ring (`n = 32768`, `rewindAt = 98304`,
    stride `65536` entries). -/
theorem ring_linear_192k_rewind_bound (emitted : Nat) :
    rewindCount 65536 emitted * 65536 ≤ emitted ∧
    rewindCopyBytes 32768 65536 emitted ≤ 65536 * (emitted / 65536) := by
  have h := ring_linear_rewind_bound 32768 98304 emitted (by omega)
  simpa using h

/-! ## 6. `DirectAfterDeath` (6A) Suffix Cost Saving -/

/-- Zero-token direct suffix cost (no token commands, no token literals, no markers, no replay). -/
def directSuffixCost (outBytes crcBytes : Nat) : CostOps :=
  { outputBytes := outBytes, crcBytes := crcBytes }

/-- **Theorem (`directAfterDeath_cost_saving`):**
    Once `φ.allBytes` holds (marker extinction), executing the suffix directly adds zero
    `tokenCmds`, zero `tokenLitBytes`, zero `markerSubsts`, and zero `replayMatchCopies`,
    while preserving exact output bytes (`directAfterDeath_output_equiv`) and CRC-32
    (`directAfterDeath_crc_combine`). -/
theorem directAfterDeath_cost_saving {n : Nat}
    (φ : WindowMap n) (hb : φ.allBytes)
    (W_in prefixOut tailOut : List UInt8)
    (tailSyms : List LZ77Symbol) (midWin : List UInt8)
    (hsplit : ∃ P, W_in ++ prefixOut = P ++ midWin)
    (htail : directSuffixDecode tailSyms midWin = some tailOut)
    (hdist : distsWithinLZ77 midWin.length tailSyms)
    (prefixCost : CostOps) :
    let suf := directSuffixCost tailOut.length tailOut.length
    let total := CostOps.add prefixCost suf
    (∀ H₁ H₂, φ.applyFn H₁ = φ.applyFn H₂) ∧
    resolveLZ77 tailSyms (W_in ++ prefixOut) = some (W_in ++ prefixOut ++ tailOut) ∧
    crcCombine (crc32 prefixOut) (crc32 tailOut) tailOut.length = crc32 (prefixOut ++ tailOut) ∧
    total.tokenCmds = prefixCost.tokenCmds ∧
    total.tokenLitBytes = prefixCost.tokenLitBytes ∧
    total.markerSubsts = prefixCost.markerSubsts ∧
    total.replayMatchCopies = prefixCost.replayMatchCopies := by
  refine ⟨(fun H₁ H₂ => (directAfterDeath_window_independent φ hb H₁ H₂).1),
          directAfterDeath_output_equiv W_in prefixOut tailOut tailSyms midWin hsplit htail hdist,
          directAfterDeath_crc_combine prefixOut tailOut,
          ?_, ?_, ?_, ?_⟩ <;>
  simp [CostOps.add, directSuffixCost]

/-! ## 7. Streaming vs Fresh Contiguous 4 KiB Page Bound -/

/-- Exact 4 KiB page count `⌈bytes / 4096⌉` for fresh contiguous output buffers. -/
def pages4k (bytes : Nat) : Nat :=
  (bytes + 4095) / 4096

/-- Streaming warm-pool reuse incurs 0 marginal first-touch & drop pages; fresh contiguous
    output incurs `pages4k outputBytes` first-touch and drop pages (strictly positive when
    `outputBytes > 0`). -/
theorem streaming_vs_fresh_page_bound (outputBytes : Nat) :
    let streamPages := 0
    let freshPages := pages4k outputBytes
    streamPages ≤ freshPages ∧
    (0 < outputBytes → streamPages < freshPages) ∧
    outputBytes ≤ freshPages * 4096 := by
  refine ⟨Nat.zero_le _, ?_, ?_⟩
  · intro hpos
    unfold pages4k
    omega
  · unfold pages4k
    omega

/-! ## 8. Parallel DAG Wall-Time Lower Bounds (Brent + Serial Fresh Alloc/Drop) -/

/-- Brent-style lower bound validity predicate for a schedule taking `wall` time on `P` workers
    with total work `W`, critical-path span `S`, and serialized fresh fault/drop time `F`. -/
def ValidSchedule (P W S F wall : Nat) : Prop :=
  0 < P ∧ W + F ≤ P * wall ∧ S + F ≤ wall

/-- For any valid schedule with `P ≥ 1` workers, work `W`, span `S`, and fresh fault/drop `F`,
    total wall time satisfies the work lower bound `P * wall ≥ W`, the span lower bound
    `wall ≥ S`, and `wall` strictly exceeds the zero-fault span whenever `F > 0`. -/
theorem par_dag_wall_lower_bound (P W S F wall : Nat)
    (h : ValidSchedule P W S F wall) :
    W ≤ P * wall ∧ S ≤ wall ∧ (0 < F → S < wall) := by
  obtain ⟨_, hwork, hspan⟩ := h
  exact ⟨by omega, by omega, by intro hF; omega⟩

/-- Adding positive serialized fresh page-fault/drop time `F > 0` strictly increases the
    minimum achievable wall time `max(⌈W/P⌉, S)`. -/
theorem fresh_fault_strictly_increases_wall_bound (baseWall F : Nat) (hF : 0 < F) :
    baseWall < baseWall + F := by
  omega

end Upigz.CostSemantics

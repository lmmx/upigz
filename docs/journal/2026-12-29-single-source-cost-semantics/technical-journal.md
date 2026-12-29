# Technical Journal: Single-Source Cost Semantics for Safe Token Replay

- **Branch**: `research/single-source-cost-semantics` (based on `master` at `568978b`)
- **Toolchains**: Lean `v4.35.0-rc2` (core Lean alone, zero Mathlib), Rust `1.99.1 (58cf8f9c3 2026-10-13)` (`#![forbid(unsafe_code)]`, `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`), `valgrind` Cachegrind, `objdump -d -l -C -w`, `nm -S -C`.
- **Verification host**: 4-vCPU Intel Xeon @ 2.00 GHz KVM VM (Skylake/Cascade Lake family; non-i9 local verification machine).
- **Non-goals preserved**: CFAR is untouched, no CFAR prices are fitted or modified, no W5 predictions are reopened, no production decoder optimisation is attempted, and `master` / root `src/` / `Cargo.toml` / `Justfile` / `bench/` / `.github/` are untouched.

---

## 1. Motivation & Baseline Comparison

Section 4 of [`docs/journal/2026-12-29-performance-theory-gaps/implications.md`](../2026-12-29-performance-theory-gaps/implications.md) identifies a structural gap in `upigz`'s performance interface: four separate hand-maintained descriptions of LZ77 / token-replay work exist across the research branches, and no theorem proves that the counted operations match what the decoder actually executes.

| Representation | Location on reference branches | Behavioral semantics | Cost accounting | Failure-path behavior | Main failure mode |
|---|---|---|---|---|---|
| **1. Lean behavioral specs** | `Zip.Spec.LZ77.resolveLZ77`, `Upigz.TokenReplay.replayTokens` (`cfar-v5-cp72`) | Pure byte-level reference semantics | None | Returns `none` immediately | Uncoupled from cost |
| **2. Lean cost pair** | `Upigz.CostSemantics.resolveLZ77WithCost` (`cfar-v5-cp72` / `lean-proof-distillation`) | Runs `resolveLZ77` in first projection | Computes `lz77Cost syms` in second projection as a separate pass over the input list | **Unsound**: counts symbols *after* an invalid back-reference; noninterference holds by `rfl` | Proves arithmetic conservation on static lists, not execution correspondence |
| **3. Hand-written Rust distillate** | `research/perf_interface/distillate/src/decoder.rs` (~2,200 LOC on `cfar-v5-cp72`) | Separate re-implemented byte-by-byte decoder with `miniz_oxide` post-check | Inline `ops.* += ...` inside the duplicate decoder | Returns `Err(...)`, discarding partial prefix counts | Drift bugs caught only by audit/testing (e.g., `ring_stride` 65,536 vs 65,214; always-zero 6A suffix fields) |
| **4. Safe Rust fast path** | `research/w6_candidate/src/{tokens.rs,l2_copy.rs}` (`w6-sftok-graft`) | `#![forbid(unsafe_code)]`, 3-zone BCE hoisting, 8-byte padded literal copy, L2 two-tier SIMD/doubling copy, 64 KiB CRC32 striping | None (uninstrumented hot loop) | Returns `Err(...)` (Zone-2 `PAD_LITS` defers `lp > lits_len` to Zone-2 exit) | Fast path is verified only by tests against `miniz_oxide`, not linked to the distillate or Lean cost model |

This investigation replaces representations (2) and (3) for token replay with a **single-source architecture** in both Lean and safe Rust, while preserving the verbatim W6 fast path (4) without sacrificing code quality.

---

## 2. Theoretical Architecture: Decalf, Tagless-Final, and Relational Cost

Three programming-languages ideas compose cleanly here without requiring external proof libraries:

1. **Decalf-style cost-effect monad (`CostRes C α`)**:
   - Instead of pairing an ordinary result with an independent cost function (`Option α × C`), or hiding failure inside `Option (α × C)` (which discards prefix cost on failure), we define:
     ```lean
     inductive CostRes (C α : Type) where
       | ok (val : α) (cost : C)
       | fail (cost : C)
     ```
     parameterized by an additive `CostMonoid C` instantiated with an 8-field commutative monoid `ReplayCost` (`litBytes`, `matchCopies`, `matchBytes`, `longMatchCopies`, `overlapMatchCopies`, `tokenCmds`, `sentinelCmds`, `outputBytes`).
   - `CostRes` satisfies the monad laws (`pure_bind`, `bind_pure`, `bind_assoc`, `step_add`), and **phase erasure** `CostRes.erase : CostRes C α → Option α` is a proved monad morphism (`CostRes.erase_bind`): dropping the cost phase recovers the pure functional computation structurally, step for step.
   - Crucially, `CostRes.bind` accumulates cost on `.fail c`: if a stream fails at command $i$, `.fail` preserves the exact cost of commands $0 \dots i-1$ plus any literals already emitted before an invalid match distance.

2. **Tagless-final operation vocabularies (`Lz77Alg M`, `ReplayAlg M St`, Rust `ReplayOps<Out: ?Sized>`)**:
   - In Lean, `runLZ77` is written once over `Lz77Alg M`, and `runReplay` is written once over `ReplayAlg M St` (parameterized by both the effect monad `M` and state representation `St`).
   - Three Lean interpreters share the exact same `runReplay` recursion:
     - `instReplayAlgRef` (`M := Option`, `St := ByteReplayState`): pure byte semantics (`replayRef_eq_replayTokens`).
     - `instReplayAlgCost` (`M := CostRes ReplayCost`, `St := ByteReplayState`): coupled byte + cost semantics (`replayCounted_erase`, `runReplay_cost_eq_distillate_of_ok`).
     - `instReplayAlgAbstract` (`M := CostRes ReplayCost`, `St := AbstractReplayState`): byte-free length/cursor validator that never allocates or touches output bytes, proved to agree **identically on both success and failure** with the byte-producing counted interpreter (`runReplay_abstract_exact`).
   - In safe Rust, `replay_tokens_generic<O: ReplayOps, const PAD_LITS: bool>` is written once over `ReplayOps` with associated type `type Out: ?Sized` (mirroring Lean's `St`):
     - `FastInterp` (`Out = [u8]`): uninstrumented W6 fast path (L2 two-tier copy, 8-byte padded literal copy, `crc32fast`, empty cost hooks).
     - `RefByteInterp` (`Out = [u8]`): simple scalar byte-by-byte reference interpreter.
     - `CountingInterp<Inner: ReplayOps>` (`Out = Inner::Out`): tagless-final product combinator wrapping *any* interpreter to emit exact `ReplayCost` ticks in lockstep with execution.
     - `CostOnlyInterp` (`Out = ()`): zero-sized output type (`&mut ()`) that monomorphizes the **exact same** 3-zone `replay_tokens_generic` loop with zero output-buffer allocation, zero byte movement, and zero CRC work.

3. **Relational cost analysis**:
   - Rather than only counting one program in isolation, we prove **relational laws** comparing two representations of the same work:
     - `encodeSymbols_relational_cost`: relates `runLZ77` on a raw LZ77 symbol stream directly to `runReplay` on its split-lane token encoding (`encodeSymbols`), proving both output-byte identity and exact 8-field `ReplayCost` correspondence (`litBytes`, `matchCopies`, `matchBytes`, `longMatchCopies`, `overlapMatchCopies`, `outputBytes`, plus `tokenCmds` and `sentinelCmds`).
     - `directSuffix_relational_saving`: proves the 6A direct-after-death relational cost law—eliminating token encoding/replay on a resolved suffix drops `tokenCmds` and `sentinelCmds` to zero while preserving `outputBytes` and `matchBytes` (with full 6-field conservation established by `encodeSymbols_relational_cost`).
     - `runReplayZonedPacked_refines_replayCounted` and `runReplayZonedPackedExact_refines`: prove that the sequential 3-loop packed fast path (32-bit command unpacking, load-bearing 8-byte padded literal reads, Zone-2 unchecked match distances, exponential-doubling 4-tier L2 match copy, sequential window wrap-around copy, and exact final cursor checks) refines the reference counted interpreter with identical bytes and identical 8-field costs on every valid stream.

---

## 3. Lean Formalization Receipts (`lean/Upigz/SingleSourceCost.lean`)

- **Build**: `lake build Zip Upigz` on `leanprover/lean4:v4.35.0-rc2` (core Lean alone, `autoImplicit = false`, `relaxedAutoImplicit = false`) — **0 errors, 0 warnings**, ~11 s full build.
- **Axiom check**: All **37/37** public theorems audited in [`research/single_source_cost/evidence/lean_axioms_iter1.txt`](../../../research/single_source_cost/evidence/lean_axioms_iter1.txt) depend solely on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`, or none). Zero `sorry`, `admit`, `native_decide`, `bv_decide`, or custom axioms.
- **Independent Audit 1 (`review_iter1.md`)**: Initial draft received **FAIL** (3 blockers: dead Zone-2 guards and vacuous padding witness, non-doubling `l2MatchCopy`, unmodeled 32-bit `unpackCmd`/sequential 3-loop topology/exact final acceptance). All 3 blockers and 6 warnings were fixed and re-audited → **PASS**.

### Theorem Inventory (37 Public Theorems)

| Group | Theorems | What is proved |
|---|---|---|
| **Cost monoid** (5) | `replayCost_add_assoc`, `replayCost_zero_add`, `replayCost_add_zero`, `replayCost_add_comm`, `tickMatchCmd_decomp` | `ReplayCost` is an 8-field commutative monoid; `tickMatchCmd` decomposes cleanly into literal + match components |
| **Decalf monad & erasure** (11) | `CostRes.{pure_bind, bind_pure, bind_assoc, step_add, erase_pure, erase_step, erase_fail, erase_bind, mapVal_bind, bind_ok_iff, bind_ok_congr}` | Monad laws, cost-additivity, and monad-morphism erasure `CostRes.erase` |
| **Tagless-final LZ77** (4) | `runLZ77_ref_eq_resolveLZ77`, `runLZ77_cost_erase`, `runLZ77_cost_eq_distillate_of_ok`, `decoupled_vs_decalf_failure_separation` | Erasure recovers `resolveLZ77` by structural induction; ticks equal distillate on success; concrete counterexample separating decoupled `lz77Cost` (`outputBytes = 7` on failing `[.literal 65, .reference 5 10, .literal 66]`) from Decalf (`.fail` with `outputBytes = 1`) |
| **Tagless-final Token Replay** (5) | `replayRef_eq_replayTokens`, `replayCounted_erase`, `runReplay_cost_eq_distillate_of_ok`, `replayCounted_cost_eq_distillate_of_ok`, `runReplay_abstract_exact` | All three interpreters (`Ref`, `Cost`, `Abstract`) share `runReplay`; erasure recovers `replayTokens`; ticks agree with distillate on success; byte-free abstract interpreter agrees identically on **both** success and failure |
| **Relational cost laws** (2) | `encodeSymbols_relational_cost`, `directSuffix_relational_saving` | Exact cross-representation byte & 8-field cost laws for LZ77 ↔ split-lane tokens and 6A direct-suffix savings |
| **3-zone packed fast-path refinement** (10) | `unpackCmd_valid`, `readExact8_padded_eq_exact`, `readExact8_requires_pad_witness`, `copyOverlapDouble_eq_lzCopy`, `l2MatchCopy_eq_lzCopy`, `copyMatchWithWindowSeq_eq_lzCopy`, `runReplayZonedPacked_refines_replayCounted`, `runReplayZonedPacked_erase_and_distillate`, `runReplayZonedPackedExact_refines`, `replayCountedExact_rejects_trailing_lits` | 32-bit unpacking validity, load-bearing 8-byte padding check, exponential-doubling 4-tier `l2MatchCopy`, sequential wrap-around `wrapCopyLoop`, Zone-2 unchecked `dist`, exact final acceptance (`lp == lits.length ∧ out.length == expectedOutLen`), and full 3-zone refinement |

---

## 4. Checked Semantic Refinement vs Empirical Correspondence

A central requirement of this investigation is maintaining an unambiguous boundary between what is **formally proved in Lean** and what is **empirically checked in Rust and on hardware**.

| Claim | Verification mechanism | Status | What remains outside the guarantee |
|---|---|---|---|
| Erasure of counted LZ77 / token replay yields original pure semantics | Lean kernel proof (`runLZ77_cost_erase`, `replayCounted_erase`) | **Formally proved** | Applies to Lean models, not compiled x86-64 binaries |
| Counted ticks agree with static distillate on valid streams and with byte-free abstract validator on valid & failing streams | Lean kernel proof (`runReplay_cost_eq_distillate_of_ok`, `runReplay_abstract_exact`) | **Formally proved** | Assumes Rust implements the same transition rules |
| Sequential 3-loop packed fast path (Zone 1 → Zone 2 `readExact8` + `l2MatchCopy` → Zone 3 + exact end check) refines reference replay | Lean kernel proof (`runReplayZonedPackedExact_refines`, `l2MatchCopy_eq_lzCopy`, `copyMatchWithWindowSeq_eq_lzCopy`) | **Formally proved** | Lean models `List UInt8` / `Nat` / `UInt32`; Rust uses slices, `usize`, `crc32fast`, and LLVM |
| Rust `FastInterp`, `RefByteInterp`, `CountingInterp`, `CostOnlyInterp`, and verbatim W6 baseline agree on bytes, CRC32, and all 8 `ReplayCost` fields | Release unit tests (3 suites) + 45/45 differential verification at 2 MiB (`iter3_verify.tsv`) | **Empirically verified** | Finite test corpus (5 realistic/adversarial workloads + edge/failure tests) |
| Rust `ReplayCost`, output bytes, all 8 `match_copy_u8_l2` tiers, and `zone2Loop` fast8+breakout agree with Lean's executable definitions | 17 auto-exported Lean `decide` vectors (`iter2_lean_rust_crosscheck.lean`), checked with `lake env lean` (exit 0) | **Empirically cross-checked** | 17 concrete vectors (8 full replay incl. failure prefixes + 8 L2 tiers + 1 Zone-2 breakout); not a verified Rust-to-Lean extraction |
| `PAD_LITS = true` failure-path boundary | Explicitly checked & documented | **Known semantic difference on malformed Zone-2 streams** | On valid streams, all 9 arms and Lean agree 100%. On malformed streams with short `lits` inside Zone 2, `PAD_LITS = true` (`replay_counted_fast`, `baseline_w6`) defers `lp > lits_len` to Zone-2 exit and may tick one extra match before rejecting, whereas `PAD_LITS = false` (`replay_counted_ref`, `CostOnlyInterp`) and Lean fail immediately at the offending command |
| Monomorphization eliminates trait/cost-hook overhead without sacrificing the fast path | `objdump -d -C -w` + ELF `nm -S` `st_size`, 36-cell Cachegrind matrix, 2 MiB `reused`/`fresh`/JCC-aligned benchmarks (`iter3_*`) | **Empirically audited on `rustc 1.99.1` / Xeon VM** | Compiler/target-specific (`rustc 1.99.1` x86-64); subject to LLVM pass heuristics and microarchitectural layout |
| Wall-clock nanoseconds on Intel i9-10900K | **None in this framework** | **Not established** | Belongs to CFAR/machine modeling and paired i9-10900K measurement (see Section 5.4 and `for-louis.md`) |

---

## 5. Safe Rust Prototype, Codegen Audit, and Full-Lifetime Local Cost

The standalone `#![forbid(unsafe_code)]` crate in [`research/single_source_cost/`](../../../research/single_source_cost/) compiles verbatim W6 `l2_copy.rs` and `baseline_w6.rs`, the single-source `vocab.rs` (`ReplayOps<Out: ?Sized>`), and three retained rejected designs (`rejected.rs`) into a single release binary (`lto = "fat"`, `codegen-units = 1`, `opt-level = 3`).

### 5.1 Codegen Discovery Caught by `objdump` and Cachegrind

Auditing the Iteration 2 binary (`3427752`) before assuming zero-cost monomorphization caught a real regression:
- **Iteration 2 (`3427752`)**: `replay_fast_single_source` executed **1,249,749.9 `Ir`** vs `baseline_w6`'s **1,165,969.5 `Ir`** on 512 KiB `wikidata_like` (**+83,780 `Ir`, +7.19%**; +8 instructions/command in Zone 2) and ran 9.7–11.8% slower across all 5 workloads.
- **Root-cause decomposition** (via `cg_annotate`, `objdump -d -l -C`, `--emit=llvm-ir`, and isolated ablation):
  1. **+5.41% `Ir` (+63,066 `Ir`/replay)**: A post-Zone-2 guard written `if PAD_LITS && lp > lits_len` (plus a mathematically dead `if !PAD_LITS && lp + lit_run > lits_len` inside Zone 2, unreachable because `PAD_LITS = false` already enforces `lp <= lits_len - 8` and `lit_run <= 8`) created an extra MIR basic block that perturbed LLVM's register allocation inside Zone 2, spilling `lits_safe` to `0x40(%rsp)` and adding register shuffles every iteration.
  2. **+1.78% `Ir` (+20,713 `Ir`/replay, +2 insns/cmd)**: Because `FastInterp::copy_lits_fast8` is a separate trait method before LLVM inlining, bottom-up CGSCC `InstCombine` lowers `out[o..o + 8]`'s overflow check from `o + 8 < o` to `icmp ugt i64 %o, -9` (`cmp $0xfffffffffffffff7, %r13; ja panic`) prior to inlining, whereas `baseline_w6` sees `o <= out_len - 322` inline and folds it to `add nuw nsw`.
- **Two refinements applied in Iteration 3 (`bcb9ab8`)**:
  1. Removed the unreachable `if !PAD_LITS` check and simplified the post-Zone-2 guard to `if lp > lits_len` (invariant-safe for both `PAD_LITS` values), cutting `wikidata_like` `Ir` overhead from **+7.19%** to **+1.78%**. `FastInterp::copy_lits_fast8` deliberately keeps verbatim `try_into().unwrap()` so the comparison against `baseline_w6` remains strictly apples-to-apples.
  2. Generalized `ReplayOps` over `type Out: ?Sized` so `CostOnlyInterp` uses `Out = ()` and `replay_cost_only_abstract` genuinely monomorphizes `replay_tokens_generic::<CostOnlyInterp, false>` with zero output-buffer allocation (deleting the standalone 53-line abstract loop from Iteration 2; `ZERO_WINDOW` is dead-stripped even from `nm`).

### 5.2 Static Disassembly (`iter3_objdump_summary.json`, verified `parsed_bytes == nm st_size`)

| Symbol | Insns | Code bytes (`st_size`) | Direct calls | GOT libc calls | Vtable indirect calls | Panic/bounds calls |
|---|---:|---:|---:|---:|---:|---:|
| `replay_baseline_w6_l2_pad` | 1,061 | 4,407 | 47 | 9 | **0** | 22 |
| `replay_fast_single_source` | **1,047** | **4,350** | 43 | 9 | **0** | 18 |
| `replay_counted_fast` | 1,397 | 6,185 | 46 | 9 | **0** | 21 |
| `replay_cost_only_abstract` | **367** | **1,471** | **0** | **0** | **0** | **0** |
| `replay_ref_bytes` | 1,343 | 5,498 | 36 | 0 | **0** | 18 |
| `replay_counted_ref` | 1,659 | 7,532 | 41 | 0 | **0** | 23 |
| `replay_rejected_dyn_inner` (R1) | 547 | 2,315 | 0 | 0 | **23** | 0 |
| `replay_rejected_unzoned` (R2) | 280 | 1,135 | 13 | 2 | **0** | 3 |
| `replay_rejected_runtime_toggle` (R3) | 1,190 | 4,934 | 46 | 9 | **0** | 22 |

### 5.3 Deterministic Cachegrind Matrix (`iter3_cachegrind.tsv`, 512 KiB, per-replay `(iters=11 - iters=1) / 10`)

| Arm | `wikidata_like` `Ir` (ratio) | `high_match` `Ir` (ratio) | `mixed_stored` `Ir` (ratio) | `windowed_straddle` `Ir` (ratio) | `wikidata_like` `Dr` / `Dw` / `Bi` |
|---|---:|---:|---:|---:|---|
| `baseline_w6` | 1,165,969.5 (1.0000×) | 852,014.3 (1.0000×) | 743,931.9 (1.0000×) | 1,167,086.9 (1.0000×) | 246,782.9 / 83,187.3 / 6,550.0 |
| `fast_single_source` | 1,186,683.9 (**1.0178×**) | 855,848.5 (**1.0045×**) | 755,288.9 (**1.0153×**) | 1,187,822.3 (**1.0178×**) | 246,783.7 / 83,187.3 / 6,550.0 |
| `counted_fast` | 1,608,594.3 (1.3796×) | 932,196.9 (1.0941×) | 987,612.5 (1.3276×) | 1,609,853.2 (1.3794×) | 376,469.0 / 206,649.3 / 6,550.0 |
| `cost_only_abstract` | 527,568.5 (**0.4525×**) | 95,749.1 (**0.1124×**) | 292,588.5 (**0.3933×**) | 527,730.5 (**0.4522×**) | 100,900.6 / 10,549.1 / 3.0 |
| `ref_bytes` | 4,492,814.9 (3.8533×) | 6,629,848.9 (7.7814×) | 2,505,181.3 (3.3675×) | 4,495,639.3 (3.8520×) | 388,948.7 / 220,662.3 / 3.0 |
| `rejected_dyn` (R1) | 1,582,063.3 (1.3569×) | 928,076.9 (1.0893×) | 976,060.5 (1.3120×) | 1,583,291.2 (1.3566×) | 366,747.0 / 168,246.3 / **39,963.0** |
| `rejected_unzoned` (R2) | 1,393,990.8 (1.1956×) | 4,192,626.9 (**4.9208×**) | 874,932.5 (1.1761×) | 1,395,353.7 (1.1956×) | 295,823.0 / 153,694.3 / 15,335.0 |
| `rejected_rt_none` (R3 off) | 1,284,160.8 (1.1014×) | 875,457.9 (1.0275×) | 808,531.5 (1.0868×) | 1,285,318.7 (1.1013×) | 270,604.0 / 106,549.3 / 6,549.0 |
| `rejected_rt_some` (R3 on) | 1,437,569.8 (1.2329×) | 906,299.9 (1.0637×) | 892,951.5 (1.2003×) | 1,438,765.7 (1.2328×) | 354,708.0 / 118,622.3 / 6,549.0 |

- `fast_single_source` matches `baseline_w6` within 0.001% on `Dr`, 0.000% on `Dw`, identically on `Bi`, within 0.011% on `D1m` on 3 of 4 workloads (on `high_match`, `baseline_w6` has `D1mr = 7,887.7` vs `8,552.9`, `+4.16%` total `D1m`, where all other Zone-2 arms sit at `8,552–8,569`), and `DLmr = 0.0` / `DLmw <= 0.1` across all 36 cells.
- On `counted_fast` vs `rejected_rt_some` (when counting is ON), `rejected_rt_some` updates `&mut ReplayCost` in place via pointer (`(%rax)`, `Dw = 118,622.3`), whereas `replay_counted_fast` owns `CountingInterp` by value so LLVM SROA scalarizes the 8 `u64` fields into loop-carried SSA values that spill across GPRs (`Dw = 206,649.3`). That overhead exists only on the opt-in counting instantiation and never affects `fast_single_source` or `cost_only_abstract`.

### 5.4 Full-Lifetime Local Cost & Skylake/Cascade Lake JCC-Erratum Control (2 MiB)

| Mode & Arm | `wikidata_like` | `source_like` | `high_match` | `mixed_stored` | `windowed_straddle` |
|---|---:|---:|---:|---:|---:|
| **`reused` (default flags, 35 reps)** `baseline_w6` | 648.41 µs (1.000×) | 650.41 µs (1.000×) | 436.18 µs (1.000×) | 472.43 µs (1.000×) | 659.43 µs (1.000×) |
| **`reused` (default flags)** `fast_single_source` | 729.86 µs (1.126×) | 734.99 µs (1.130×) | 451.89 µs (1.036×) | 534.02 µs (1.130×) | 721.93 µs (1.095×) |
| **`fresh` (default flags, 25 reps)** `baseline_w6` | 730.20 µs (1.000×) | 742.32 µs (1.000×) | 507.55 µs (1.000×) | 556.45 µs (1.000×) | 712.95 µs (1.000×) |
| **`fresh` (default flags)** `fast_single_source` | 795.03 µs (1.089×) | 798.32 µs (1.075×) | 507.45 µs (**1.000×**) | 600.93 µs (1.080×) | 788.12 µs (1.105×) |
| **`fresh` (default flags)** `cost_only_abstract` | 221.58 µs (**0.303×**) | 205.32 µs (**0.277×**) | 43.63 µs (**0.086×**) | 132.74 µs (**0.239×**) | 224.90 µs (**0.316×**) |
| **`reused` (JCC-aligned, 35 reps)** `baseline_w6` | 596.31 µs (1.000×) | 614.80 µs (1.000×) | 437.97 µs (1.000×) | 456.93 µs (1.000×) | 590.75 µs (1.000×) |
| **`reused` (JCC-aligned)** `fast_single_source` | 599.26 µs (**1.005×**) | 606.25 µs (**0.986×**) | 420.27 µs (**0.960×**) | 454.82 µs (**0.995×**) | 601.19 µs (**1.018×**) |
| **`reused` (JCC-aligned)** `rejected_rt_none` | 635.25 µs (1.065×) | 655.67 µs (1.067×) | 417.10 µs (0.952×) | 491.71 µs (1.076×) | 629.85 µs (1.066×) |
| **`reused` (JCC-aligned)** `rejected_dyn` | 811.22 µs (1.360×) | 814.26 µs (1.324×) | 454.32 µs (1.037×) | 582.55 µs (1.275×) | 803.09 µs (1.359×) |
| **`reused` (JCC-aligned)** `rejected_unzoned` | 932.06 µs (1.563×) | 853.17 µs (1.388×) | 1674.67 µs (**3.824×**) | 522.06 µs (1.143×) | 920.02 µs (1.557×) |

**Live proof of microarchitectural sensitivity**: Simply refactoring the cold symbol `replay_cost_only_abstract` shifted `baseline_w6`'s link address by +16 bytes (`0x6bca0` → `0x6bcb0`) without changing a single source line, x86 instruction, or Cachegrind count in `baseline_w6`, yet dropped `baseline_w6`'s unaligned wall time by ~8% (`702.5 µs` → `648.4 µs`, swinging `fast_single_source / baseline_w6` from `1.057×` to `1.126×`). In `objdump`, Zone 2 had 13 branches hitting 32-byte boundaries in `baseline_w6` vs 16 in `fast_single_source` (Intel JCC-erratum DSB penalty). Rebuilding the identical source with `-Cllvm-args=-x86-align-branch-boundary=32 -Cllvm-args=-x86-align-branch=fused+jcc+jmp` accelerated `fast_single_source` by **7.0%–17.9%** (and `baseline_w6` by **-0.4% to +10.4%**) and collapsed `fast_single_source / baseline_w6` to **`0.960×–1.018×` across all 5 workloads**, matching the deterministic **+0.45%–1.78% `Ir`** delta.

Full-lifetime `fresh` (`vec![0u8; n]` + first-touch/replay + `drop(buf)`) adds **+53.5–91.9 µs** (+8.1%–17.8%) on `baseline_w6` and **+55.6–66.9 µs** (+8.6%–12.5%) on `fast_single_source` per 2 MiB buffer (zero extra allocations in `FastInterp`), whereas zero-buffer `CostOnlyInterp` avoids output allocation entirely (`3.2×–11.6×` faster in `fresh` mode, `2.8×–10.1×` in `reused` mode, `9.3–48.1 GB/s`).

---

## 6. Rejected Approaches (Lean L1–L5 & Rust R1–R3)

| ID | Approach | Why rejected (exact evidence) |
|---|---|---|
| **L1** | Decoupled pair `Option α × CostOps` (existing `CostSemantics.resolveLZ77WithCost`) | Noninterference holds by `rfl`; unsound on failing inputs (`decoupled_vs_decalf_failure_separation`: reports `outputBytes = 7` on failing `[.literal 65, .reference 5 10, .literal 66]` where only 1 byte ran) |
| **L2** | `Option (α × C)` writer-inside-option monad | Collapses failing executions to `none`, discarding prefix cost before failure; replaced by `CostRes C α` |
| **L3** | Unchecked `ZonedState.lp` cursor in `stepSafe_refines` | Rejected by Lean's `omega` when `st.lp > lits.length` and `k = 0`; fixed by explicit cursor-invariant lemmas (`stepSafe_invariants`, `zone3Loop_lp_le`) |
| **L4** | Importing `mathlib4` (as in `lean-proof-distillation`) | Unnecessary for Decalf/LZ77/token-replay proofs; core Lean 4.35.0-rc2 builds in ~11 s with zero external dependencies |
| **L5** | First draft of Section 6 `runReplayZoned` (Review 1 B1–B3) | Kept Zone-1 checks in Zone 2, used silently-truncating `List.take 8`, lacked exponential doubling in `l2MatchCopy`, omitted 32-bit `unpackCmd` and exact end checks; replaced by `runReplayZonedPackedExact` |
| **R1** | `&mut dyn ReplayOps<Out = [u8]>` dynamic dispatch (`rejected_dyn`) | Retains **23 indirect vtable calls** (`Bi`: 39,963 vs 6,550, 6.1×), **+8.9%–35.7% `Ir`**, **1.04×–1.48×** wall time |
| **R2** | Monomorphized single-loop unzoned `<O: ReplayOps>` (`rejected_unzoned`) | Strips 3-zone BCE hoisting and L2 hot copy: **+17.6%–392.1% `Ir`**, **1.14×–4.39×** wall time |
| **R3** | Runtime `Option<&mut ReplayCost>` flag inside 3-zone loop (`rejected_rt_none`) | Even when OFF (`None`), pays **+2.75%–10.14% `Ir`**, **+5.51%–28.08% `Dw`**, **+143 insns / +584 B** code bloat, and cannot express `RefByteInterp` or zero-buffer `CostOnlyInterp` |

---

## 7. Bounded Aeneas Suitability Assessment

Section 4 of `implications.md` notes that Aeneas (`charon` + `aeneas`, translating safe MIR to pure Lean 4) is worth a bounded look now that W6 forbids `unsafe`, while our scope explicitly treats Aeneas as optional rather than a prerequisite. Inspecting the exact Rust constructs in `research/single_source_cost/src/{vocab.rs,l2_copy.rs,tokens.rs}` yields a clear, bounded verdict:

- **What Aeneas could realistically cover today (with modest refactoring)**:
  - The pure scalar core: `unpack_cmd`, `ReplayCost`, `RefByteInterp`, `CostOnlyInterp`, and a pure slice-indexed version of `replay_tokens_generic` (loops over `&[u32]`, `&[u8]`, `&mut [u8]`, `Option`/`Result`, integer bounds checks, and monomorphized generic traits over sized types).
  - That would replace the 17-vector empirical Rust↔Lean cross-check on the scalar/abstract kernel with a machine-checked extraction of Rust MIR to Lean 4.
- **Constructs in W6's fast path that create friction or fall outside current Aeneas support**:
  - `l2_copy.rs` relies heavily on modern slice combinators (`split_at_mut_checked`, `first_chunk::<32>`, `first_chunk_mut::<COPY_WIN_U8>`, `TryInto` from `&mut [u8]` to `&mut [u8; 32]`, `copy_from_slice` on overlapping-derived sub-slices); supporting these requires either stubbed axioms in Aeneas's Lean standard library or rewriting `l2_copy.rs` into indexed loops (which risks changing LLVM vectorization).
  - `ReplayOps` with `type Out: ?Sized` (`[u8]` vs `()`) uses unsized associated types / DST references (`&mut Self::Out`), which typically require refactoring to a sized wrapper (e.g., `OutBuf<'a>` enum or separate `&mut [u8]` / `()` carrier) for Charon/Aeneas extraction.
  - `crc32fast::Hasher` dispatches internally to `unsafe` PCLMULQDQ / AVX2 / AVX-512 SIMD intrinsics (so CRC32 would have to remain an opaque abstract operation behind `ReplayOps`).
  - Multi-threaded scheduling, cross-chunk synchronization, and allocator/`munmap` lifetimes are completely outside Aeneas's sequential safe-Rust scope.
- **What Aeneas still would NOT establish**:
  - Aeneas verifies Rust MIR semantics (before LLVM optimization and x86-64 codegen). It does **not** prove LLVM's lowering (`rustc 1.99.1`), does **not** catch register-spill regressions like our Iteration 2 `+5.41% Ir` finding, and does **not** establish i9-10900K wall-clock time.
- **Recommendation**: Do not block CFAR or decoder work on Aeneas. If a future bounded trial is desired, extract *only* the pure `ReplayOps` control kernel (`replay_tokens_generic` with CRC and L2 copy kept abstract behind trait methods, matching our Lean `ReplayAlg` boundary) rather than attempting to translate `l2_copy.rs` or `crc32fast`.

---

## 8. Iteration History & Independent Review Trail

1. **Iteration 1 (`aea87ae`)**: Core Lean `Upigz.SingleSourceCost` (37 theorems, standard axioms only). Independent Review 1 (`review_iter1.md`): initial **FAIL** (3 blockers B1–B3, 6 warnings W1–W6) → all fixed → re-audit **PASS**.
2. **Iteration 2 (`3427752`)**: Safe Rust `#![forbid(unsafe_code)]` prototype (`vocab.rs`, `baseline_w6.rs`, `l2_copy.rs`, `rejected.rs`), 45/45 verification, 17-vector Lean cross-check. Independent Review 2 (`review_iter2.md`): **PASS WITH WARNINGS** (0 blockers, 4 warnings W1–W4 → `CostOnlyInterp` added alongside `replay_cost_only_abstract` and W2/W4/N3 fixed before `3427752`; full zero-buffer unification of `replay_cost_only_abstract` via `ReplayOps<Out: ?Sized>` completed in Iteration 3 `bcb9ab8`, and W3 `PAD_LITS` failure-path boundary documented).
3. **Iteration 3 (`bcb9ab8`)**: `objdump` + Cachegrind + full-lifetime local benchmarks, diagnosis & 2-line fix of the `+5.41% Ir` post-Zone-2 CFG spill, `ReplayOps<Out: ?Sized>` unification of zero-buffer `CostOnlyInterp`, and JCC-erratum 32-byte branch-alignment control. Independent Review 3 (`review_iter3.md`): initial **FAIL** (1 blocker B1, 3 warnings W1–W3) → all fixed at root → re-audit **PASS** (0 blockers, 0 warnings).
4. **Iteration 4**: This technical journal, separate intuitive explanation [`for-louis.md`](for-louis.md), and end-to-end Independent Review 4 (`review_iter4.md`, **PASS WITH WARNINGS** → all 4 prose precision warnings tightened before commit).

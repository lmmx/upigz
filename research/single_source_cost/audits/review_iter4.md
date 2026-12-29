# Independent Adversarial Audit — Iteration 4 (Final End-to-End Branch & Prose Deliverables)

**Branch:** `research/single-source-cost-semantics` (base `master` / `origin/master` at `568978b`, commits `aea87ae`, `3427752`, `bcb9ab8`, plus untracked Iteration 4 prose files)  
**Toolchains verified:** Lean `v4.35.0-rc2` (`autoImplicit = false`, `relaxedAutoImplicit = false`), `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `nm -S -C`, `objdump -d -C -w`  
**Audited prose deliverables:**
- `docs/journal/2026-12-29-single-source-cost-semantics/README.md` (26 lines)
- `docs/journal/2026-12-29-single-source-cost-semantics/technical-journal.md` (202 lines)
- `docs/journal/2026-12-29-single-source-cost-semantics/for-louis.md` (65 lines)

**Verified against raw branch sources and receipts:**
- `lean/Upigz/SingleSourceCost.lean` (2,061 lines), `lean/Upigz/TokenReplay.lean`, `lean/lakefile.lean`
- `research/single_source_cost/src/{vocab.rs,l2_copy.rs,baseline_w6.rs,rejected.rs,lib.rs,main.rs,tokens.rs,corpus.rs}`
- `research/single_source_cost/evidence/{lean_axioms_iter1.txt,iter2_lean_rust_crosscheck.lean,iter3_objdump_summary.json,iter3_objdump_hotloop.txt,iter3_cachegrind.tsv,iter3_bench_reused.tsv,iter3_bench_fresh.tsv,iter3_bench_reused_jcc_aligned.tsv,iter3_verify.tsv,iter3_codegen_and_cost.md}`
- `research/single_source_cost/audits/review_iter{1,2,3}.md`
- `docs/journal/2026-12-29-performance-theory-gaps/implications.md`
- Reference branches (`origin/research/cfar-v5-cp72`, commit `40eb89d`)

---

## Verdict: **PASS WITH WARNINGS**

The branch is technically sound, scope-clean, and empirically grounded across every layer: all 37 Lean public theorems build with zero errors/warnings and depend solely on standard Lean axioms; all 17 Rust↔Lean cross-check vectors pass under `lake env lean`; all 3 Rust release test suites and 45/45 differential checks at 2 MiB reproduce `iter3_verify.tsv` byte-for-byte; all 217 numeric values across the three tables in `technical-journal.md` match the raw JSON/TSV receipts with zero mismatches; all 15 relative markdown links resolve to real files on disk; all 4 cited commit hashes match `git log`; `#![forbid(unsafe_code)]` holds crate-wide; and root `src/`, `Cargo.toml`, `Justfile`, `bench/`, `.github/`, CFAR files, prices, and W5 predictions are completely untouched.

There are **0 BLOCKERS**, **4 WARNINGS** (minor factual and numerical imprecisions in prose statements relative to the raw receipts and Lean source), and **5 NOTES**. None of the warnings invalidate any theorem, receipt table, or architectural conclusion, and all four are trivial text tightening fixes.

---

## Independent Verification Receipts

### 1. Branch Hygiene, Scope & Commit History
```sh
git rev-parse --short master && git rev-parse --short origin/master
git log --oneline origin/master..HEAD
git diff origin/master -- src/ Cargo.toml Justfile bench/ .github/ docs/journal/2026-12-29-performance-theory-gaps/ | wc -l
rg -n "unsafe" research/single_source_cost/src/
```
- `master == origin/master == 568978b`.
- All 4 cited commit hashes match `git log` verbatim:
  - `568978b` (`master` base: `docs(journal): what the performance theory response implies for upigz`)
  - `aea87ae` (Iteration 1: `research(cost-semantics): iter 1 Lean Decalf + tagless-final cost semantics and 3-zone refinement`)
  - `3427752` (Iteration 2: `research(cost-semantics): iter 2 safe Rust shared ReplayOps vocabulary, interpreters, and 17-vector Lean cross-check`)
  - `bcb9ab8` (Iteration 3: `research(cost-semantics): iter 3 objdump, Cachegrind, full-lifetime cost audit, and Out: ?Sized single-source refinement`)
- Protected-path diff (`src/`, `Cargo.toml`, `Justfile`, `bench/`, `.github/`, `docs/journal/2026-12-29-performance-theory-gaps/`): **0 lines**. No CFAR files, prices, or W5 predictions were touched (branch diff modifies only `lean/{lakefile.lean,Upigz/TokenReplay.lean,Upigz/SingleSourceCost.lean}` and adds `research/single_source_cost/` plus untracked `docs/journal/2026-12-29-single-source-cost-semantics/`).
- Safety check: `#![forbid(unsafe_code)]` at line 1 of both `research/single_source_cost/src/lib.rs` and `src/main.rs`; zero `unsafe` blocks anywhere in `src/`.
- Repository commit-history hygiene gate (`range origin/master..HEAD`): `3 commit(s)`, clean, exit code `0`. Full-tree scan of all 34 added/untracked files on the branch against the repository gate matcher: **0 hits**.

### 2. Lean Build, Live Axiom Audit & 17-Vector Cross-Check
```sh
(cd lean && PATH="$HOME/.elan/bin:$PATH" lake build Zip Upigz)
(cd lean && PATH="$HOME/.elan/bin:$PATH" lake env lean ../research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean)
```
- `lake build Zip Upigz`: exit code `0`, `Build completed successfully (7 jobs)`, 0 errors, 0 warnings.
- Live `#print axioms` run via `lake env lean --stdin` on all **37/37** public theorems in `Upigz.SingleSourceCost`: exact byte-for-byte match with `research/single_source_cost/evidence/lean_axioms_iter1.txt`. All 37 depend solely on standard Lean axioms (`propext`, `Quot.sound`, `Classical.choice`, or none).
- Programmatic set comparison between the 37 theorems listed in `technical-journal.md` Section 3 (5 + 11 + 4 + 5 + 2 + 10 = 37) and `lean_axioms_iter1.txt`: **0 missing, 0 extra**.
- `iter2_lean_rust_crosscheck.lean`: exit code `0`, 0 errors, 0 warnings; contains **17** `example` checks (8 `runReplayZonedPackedExact` + 8 `l2MatchCopy` + 1 `zone2Loop`).

### 3. Rust Release Verification & Receipt Reproduction
```sh
cargo test --release --manifest-path research/single_source_cost/Cargo.toml
research/single_source_cost/target/release/upigz_single_source_cost verify 2097152 \
  | diff -u research/single_source_cost/evidence/iter3_verify.tsv -
research/single_source_cost/target/release/upigz_single_source_cost export-lean-crosscheck \
  | diff -u research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean -
```
- Release unit tests: `3 passed; 0 failed`.
- `verify 2097152`: exit code `0`, byte-for-byte identical to `iter3_verify.tsv` (5 workloads × 9 arms = 45/45 `PASS`).
- `export-lean-crosscheck`: exit code `0`, byte-for-byte identical to `iter2_lean_rust_crosscheck.lean`.
- `nm -S -C` on release binary confirms `replay_baseline_w6_l2_pad` at `0x6bcb0` (`st_size = 4,407`), `replay_fast_single_source` at `0x72030` (`st_size = 4,350`), `replay_cost_only_abstract` at `0x71a70` (`st_size = 1,471`), and `ZERO_WINDOW` absent from symbol table.

### 4. Programmatic Link & Table Audit (`README.md`, `technical-journal.md`, `for-louis.md`)
- **Relative markdown links**: **15/15** resolve to existing files or directories on disk (11 in `README.md`, 4 in `technical-journal.md`, 0 in `for-louis.md`).
- **`technical-journal.md` Table 5.2 (`objdump` + `st_size`)**: 9 symbols × 6 columns = 54 cells checked against `iter3_objdump_summary.json` → **0 mismatches** (inline deltas `-14 insns / -57 B`, `+143 insns / +584 B` also exact).
- **`technical-journal.md` Table 5.3 (Cachegrind)**: 9 arms × (4 workloads × `Ir` + ratio + `wikidata_like` `Dr`/`Dw`/`Bi`) = 99 values checked against `iter3_cachegrind.tsv` → **0 mismatches**.
- **`technical-journal.md` Table 5.4 (Benchmarks)**: 10 rows × 5 workloads × (`median_us` + 3-decimal ratio) = 100 values checked against `iter3_bench_{reused,fresh,reused_jcc_aligned}.tsv` → **0 mismatches** (note: `fresh` `cost_only_abstract` `mixed_stored` `132.74 / 556.45 = 0.23855`, correctly rounded half-up to `0.239×`).
- **Section 6 rejected-approach metrics**:
  - R1: 23 vtable calls; `Bi` `39,963.0 / 6,550.0 = 6.10×`; `Ir` `+8.93%` to `+35.69%` (`+8.9%–35.7%`); wall time across all 3 bench receipts `1.0373×` (`jcc` `high_match`) to `1.4777×` (`reused` `wikidata_like`) (`1.04×–1.48×`). Exact.
  - R2: `Ir` `+17.61%` to `+392.08%` (`+17.6%–392.1%`); wall time `1.1425×` (`jcc` `mixed_stored`) to `4.3883×` (`reused` `high_match`) (`1.14×–4.39×`). Exact.
  - R3 (off): `Ir` `+2.75%` to `+10.14%`; `Dw` `+5.51%` to `+28.08%`; code size vs `fast_single_source` `+143 insns / +584 B`. Exact.
- **Reference-branch historical claims**:
  - `origin/research/cfar-v5-cp72:research/perf_interface/distillate/src/decoder.rs` has 2,168 lines (`~2,200 LOC`).
  - Commit `40eb89d` confirms the audited `ring_stride` (`65214`) and 6A suffix counter bugs.
  - `implications.md:91` confirms the i9-10900K 128 KiB pointer-chase range of `2.7 to 5.5 ms`.

### 5. Conceptual Rigor & Completeness Check
- **Checked refinement vs empirical correspondence (`technical-journal.md` Section 4)**: Clearly and honestly demarcates Lean kernel proofs from Rust differential tests, the 17-vector cross-check, compiler-specific `objdump`/Cachegrind evidence, and unestablished i9-10900K wall-clock time.
- **`PAD_LITS = true` failure-path boundary**: Accurately stated in both `technical-journal.md` Section 4 and `for-louis.md` Section 2.
- **Rejected approaches (L1–L5, R1–R3)**: All eight entries are documented with concrete evidence in `technical-journal.md` Section 6.
- **Bounded Aeneas suitability assessment (`technical-journal.md` Section 7)**: Every cited Rust construct matches real code on disk — `l2_copy.rs` uses `split_at_mut_checked` (lines 40, 116, 168, 242), `first_chunk::<32>` (line 123), `first_chunk_mut::<COPY_WIN_U8>` (line 119), `TryInto` `&mut [u8]` → `&mut [u8; 32]` (line 124), and `copy_from_slice` on split slices (lines 33, 42, 74, 83, 105); `vocab.rs` uses `type Out: ?Sized` and `&mut Self::Out` (lines 97–129); `crc32fast::Hasher` dispatches to PCLMULQDQ / AVX2 / AVX-512 (`iter3_objdump_summary.json:22-24`). Recommendation is appropriately bounded and honest about what MIR extraction cannot prove.
- **Clarity of `for-louis.md`**: Concrete, readable, and directly answers both (a) which two hand-maintained representations are eliminated (`CostSemantics.lz77Cost` and the duplicate Rust distillate for token replay, leaving CFAR's price table untouched) and (b) five distinct reasons why operation counts cannot predict or bound i9-10900K wall-clock time.

---

## BLOCKERS

None.

---

## WARNINGS

### W1. JCC-Alignment Speedup Overstates `baseline_w6` Gain as "~15%"
- **Locations:** `technical-journal.md:157`, `for-louis.md:52` (inherited from `iter3_codegen_and_cost.md:142`).
- **Finding:** Both documents state that rebuilding with `-x86-align-branch-boundary=32` *"accelerated both arms ~15%"* / *"sped up both arms ~15%"*. Computing exact speedups from `iter3_bench_reused.tsv` → `iter3_bench_reused_jcc_aligned.tsv`:
  - `fast_single_source` speeds up by **7.0%–17.9%** (`wikidata_like` 17.9%, `source_like` 17.5%, `high_match` 7.0%, `mixed_stored` 14.8%, `windowed_straddle` 16.7%).
  - `baseline_w6` speeds up by only **-0.4% to +10.4%** (`wikidata_like` 8.0%, `source_like` 5.5%, `high_match` -0.4%, `mixed_stored` 3.3%, `windowed_straddle` 10.4%).
  - Moreover, the *asymmetric* recovery (larger gain on `fast_single_source` than on `baseline_w6`) is mathematically why `fast_single_source / baseline_w6` collapses from `1.036×–1.130×` to `0.960×–1.018×`; an equal ~15% speedup on both arms would have left their ratio unchanged.
- **Recommended fix:** Phrase accurately as accelerating `fast_single_source` by ~7–18% (~15–18% on 4/5 workloads) and `baseline_w6` by ~0–10% (`3.3%–10.4%` on 4/5, flat on `high_match`), collapsing the ratio to `0.960×–1.018×`.

### W2. Minor Lean Identifier, Universe-Signature, and Theorem-Conjunct Drift in `technical-journal.md` Section 2
- **Locations:** `technical-journal.md:32, 43-44, 55` vs `lean/Upigz/SingleSourceCost.lean:205, 493, 499, 516, 926-934, 967-977`.
- **Findings:**
  1. **Lines 43–44 (`ReplayState`):** Refers to `St := ReplayState` for `instReplayAlgRef` and `instReplayAlgCost`. The actual type alias in `SingleSourceCost.lean:493, 499, 516` is **`ByteReplayState`** (`ReplayState` does not exist).
  2. **Line 32 (`CostRes` universes):** Displays `inductive CostRes (C : Type u) (α : Type v)`, whereas `SingleSourceCost.lean:205` defines `inductive CostRes (C α : Type)` (monomorphic in `Type`).
  3. **Line 55 (`directSuffix_relational_saving` conjuncts):** States `directSuffix_relational_saving` proves conservation of all six fields (`litBytes`, `matchCopies`, `matchBytes`, `longMatchCopies`, `overlapMatchCopies`, `outputBytes`). In `SingleSourceCost.lean:967-977`, `directSuffix_relational_saving`'s conclusion explicitly asserts `tokenCmds`, `sentinelCmds`, `outputBytes`, and `matchBytes`; the other four fields (`litBytes`, `matchCopies`, `longMatchCopies`, `overlapMatchCopies`) are proved equal in `encodeSymbols_relational_cost` (`SingleSourceCost.lean:926-930`) and discarded via `_` in `directSuffix_relational_saving`'s proof (`line 980`).
- **Recommended fix:** Change `ReplayState` → `ByteReplayState`, `(C : Type u) (α : Type v)` → `(C α : Type)`, and attribute the full 6-field conservation explicitly to `encodeSymbols_relational_cost` (with `directSuffix_relational_saving` projecting `outputBytes` and `matchBytes` alongside the zeroed `tokenCmds`/`sentinelCmds`).

### W3. Carried-Over `fresh - reused` Range Understates Upper Bound and Percentage Spread
- **Locations:** `technical-journal.md:159`, `for-louis.md:56` (carried over from `iter3_codegen_and_cost.md:149`, previously flagged in `review_iter3.md` N4).
- **Finding:** Both documents cite *"~54–84 µs per 2 MiB buffer (~10–16%)"*, and `technical-journal.md:159` says *"identically to `baseline_w6` and `fast_single_source`"*. Exact `iter3_bench_fresh.tsv - iter3_bench_reused.tsv` deltas across the 5 workloads are:
  - `baseline_w6`: **`+53.5–91.9 µs` (`+8.1%–17.8%`)** — `windowed_straddle` `+53.52 µs` (+8.12%), `high_match` `+71.37 µs` (+16.36%), `wikidata_like` `+81.79 µs` (+12.61%), `mixed_stored` `+84.02 µs` (+17.78%), `source_like` `+91.91 µs` (+14.13%).
  - `fast_single_source`: **`+55.6–66.9 µs` (`+8.6%–12.5%`)**.
- **Recommended fix:** Update the range to `~54–92 µs` (`~8–18%` on `baseline_w6`, `~56–67 µs` / `~9–13%` on `fast_single_source`) and replace "identically" with "comparably" (zero extra allocations in `FastInterp`).

### W4. Operation-Count Conflation (`for-louis.md:22`) and Overstated Iteration 2 W1 Closure (`technical-journal.md:199`)
- **Locations:** `for-louis.md:22` vs `lean/Upigz/SingleSourceCost.lean:477-481`; `technical-journal.md:199` vs `git show 3427752:research/single_source_cost/src/vocab.rs`.
- **Findings:**
  1. `for-louis.md:22` refers to *"a tiny 12-operation interface (`ReplayOps` in Rust, `ReplayAlg` in Lean)"*. Rust's `ReplayOps` has 12 methods (plus `type Out: ?Sized`), whereas Lean's `ReplayAlg` has **4** operations (`pureM`, `bindM`, `onLitOnly`, `onMatchCmd`).
  2. `technical-journal.md:199` says Review 2's *"W1/W2/W4/N3 fixed before commit"* (`3427752`). Inspecting `git show 3427752:research/single_source_cost/src/vocab.rs` confirms W1 was only *partially* addressed before `3427752` (a `CostOnlyInterp` struct was added for tests, while `replay_cost_only_abstract` remained a standalone 53-line loop until Iteration 3 `bcb9ab8`, where it became Review 3 Blocker B1).
- **Recommended fix:** Clarify `for-louis.md:22` as *"a tiny operation interface (12 methods in Rust's `ReplayOps`, 4 in Lean's `ReplayAlg`)"*, and note in `technical-journal.md:199` that W1 was partially addressed in `3427752` and fully unified via `Out: ?Sized` in `bcb9ab8`.

---

## NOTES

- **N1 (`lz77Distillate` local mirror in `decoupled_vs_decalf_failure_separation`):** `technical-journal.md:72, 167` cites `lz77Cost` (`CostSemantics.lean`), whereas `SingleSourceCost.lean:461-467` evaluates the local `lz77Distillate` mirror (since `CostSemantics.lean` lives on `origin/research/cfar-v5-cp72`). Both share the exact same `outputBytes` recursion and yield `7` on `[.literal 65, .reference 5 10, .literal 66]`.
- **N2 (Cachegrind `Dr` precision on `high_match`):** `technical-journal.md:139` states `fast_single_source` matches `baseline_w6` within `0.001%` on `Dr`. Exact relative difference on `high_match` (`133,758.9` vs `133,760.5`) is `-0.00120%` (strictly `<= 0.0012%`, rounding to `0.001%` at 3 decimal places).
- **N3 (`3.2×–11.6×` / `9.3–48.1 GB/s` benchmark mode in `for-louis.md:29`):** Those numbers match `fresh` mode exactly (`3.17×–11.63×`, `9.33–48.07 GB/s`), as properly qualified in `technical-journal.md:159`; `reused` mode is `2.8×–10.1×` (`9.1–48.4 GB/s`) and JCC-aligned `reused` is `2.6×–10.0×` (`9.1–48.1 GB/s`).
- **N4 (Pre-fix diagnostic prose & `decide` tactic nuance):** Consistent with `review_iter3.md` N1, pre-fix `3427752` metrics (`1,249,749.9 Ir`, `+7.19%`, `9.7–11.8%`) and the pre-shift `0x6bca0` / `702.5 µs` observation (`technical-journal.md:103, 157`; `for-louis.md:52`) have no archived pre-fix TSV receipts; all post-refinement and JCC-aligned claims are backed by raw receipts and independently reproduced. In `iter2_lean_rust_crosscheck.lean`, 14 vectors prove directly via `by decide` and 3 overlap L2 vectors prove via `by rw [l2MatchCopy_eq_lzCopy _ _ _ (by decide) (by decide)]; decide` (still fully kernel-checked).
- **N5 (Working tree state):** The three prose deliverables under `docs/journal/2026-12-29-single-source-cost-semantics/` and this audit report (`research/single_source_cost/audits/review_iter4.md`) remain uncommitted in the working tree as requested.

---

*Independent Technical Review — Iteration 4*

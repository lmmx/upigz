# Single-Source Cost Semantics for Token Replay (`research/single-source-cost-semantics`)

Independent investigation of Section 4 ("Tie the Lean costs to the decoder") of [`docs/journal/2026-12-29-performance-theory-gaps/implications.md`](../2026-12-29-performance-theory-gaps/implications.md), combining Decalf-style cost-effect monads, tagless-final interpreters, and relational cost analysis across Lean 4 (`v4.35.0-rc2`) and `#![forbid(unsafe_code)]` Rust (`rustc 1.99.1`).

## Readings

- **[`technical-journal.md`](technical-journal.md)** — Full technical account: baseline comparison (`CostSemantics.lean`, hand-written Rust distillate, W6 safe token replay), Lean Decalf/tagless-final/relational proofs (37/37 theorems, standard axioms only), safe Rust shared vocabulary (`ReplayOps<Out: ?Sized>`), 17-vector Lean↔Rust cross-check, checked refinement vs empirical correspondence boundary, `objdump` / Cachegrind / full-lifetime local benchmarks (including the Skylake/Cascade Lake JCC-erratum control), all rejected approaches (Lean L1–L5, Rust R1–R3), and bounded Aeneas assessment.
- **[`for-louis.md`](for-louis.md)** — Separate intuitive explanation of which hand-maintained representations this work eliminates, how the single-source design preserves the fast path, and what it cannot establish about i9-10900K wall-clock time.

## Research Branch Artifacts

| Layer | Path | Scope & Verification |
|---|---|---|
| Lean formalization | [`lean/Upigz/SingleSourceCost.lean`](../../../lean/Upigz/SingleSourceCost.lean) | Core Lean 4.35.0-rc2 alone (no Mathlib), 37 public theorems, standard axioms only ([`lean_axioms_iter1.txt`](../../../research/single_source_cost/evidence/lean_axioms_iter1.txt)) |
| Lean token-replay base | [`lean/Upigz/TokenReplay.lean`](../../../lean/Upigz/TokenReplay.lean) | Imported verbatim from `origin/research/cfar-v5-cp72` |
| Safe Rust prototype | [`research/single_source_cost/src/`](../../../research/single_source_cost/src/) | `#![forbid(unsafe_code)]`, `ReplayOps<Out: ?Sized>`, 4 interpreters (`FastInterp`, `RefByteInterp`, `CountingInterp`, zero-buffer `CostOnlyInterp`), verbatim W6 baseline, and 3 retained rejected designs (R1–R3) |
| Differential & Lean cross-check | [`research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean`](../../../research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean) & [`iter3_verify.tsv`](../../../research/single_source_cost/evidence/iter3_verify.tsv) | 45/45 workload×arm verification at 2 MiB; 17/17 Lean `decide` vectors verified under `lake env lean` |
| Codegen, Cachegrind & local timing | [`research/single_source_cost/evidence/iter3_codegen_and_cost.md`](../../../research/single_source_cost/evidence/iter3_codegen_and_cost.md) | `objdump` + ELF `st_size`, 36-cell Cachegrind matrix, 2 MiB `reused`, `fresh`, and JCC-aligned control receipts |
| Independent audits | [`research/single_source_cost/audits/`](../../../research/single_source_cost/audits/) | `review_iter1.md` (FAIL → fixed → PASS), `review_iter2.md` (PASS WITH WARNINGS → fixed), `review_iter3.md` (FAIL → fixed → PASS), `review_iter4.md` |

## Scope Boundaries Observed

- Research branch `research/single-source-cost-semantics` only; `master`, root `src/`, root `Cargo.toml`, `Justfile`, `bench/`, and `.github/` are untouched.
- No production merge, no pull request, no CI workflow triggers, and no hardware dispatch.
- Does not replace CFAR, refit CFAR prices, reopen W5 predictions, or compete with decoder optimisation.

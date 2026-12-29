# Independent Adversarial Audit — Iteration 3 (`research/single_source_cost`)

**Branch:** `research/single-source-cost-semantics` (base commit `3427752`, unstaged working-tree edits for Iteration 3)  
**Toolchain verified:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, `valgrind-3.22.0`, `Lean 4.35.0-rc2`  
**Audited artifacts (final re-audit state):**
- `research/single_source_cost/src/vocab.rs` (Zone-2 2-line refinement + `ReplayOps::Out: ?Sized` generalization + monomorphized zero-buffer `CostOnlyInterp`)
- `research/single_source_cost/src/rejected.rs` (`dyn ReplayOps<Out = [u8]>`, `crc_update_range`)
- `research/single_source_cost/src/lib.rs`, `src/baseline_w6.rs`, `src/main.rs`, `src/tokens.rs`, `src/l2_copy.rs`
- `research/single_source_cost/target/release/upigz_single_source_cost`
- `research/single_source_cost/evidence/iter3_codegen_and_cost.md`
- `research/single_source_cost/evidence/iter3_objdump_summary.json` & `iter3_objdump_hotloop.txt`
- `research/single_source_cost/evidence/iter3_cachegrind.tsv` & `iter3_cachegrind.json`
- `research/single_source_cost/evidence/iter3_bench_reused.tsv`, `iter3_bench_fresh.tsv`, & `iter3_bench_reused_jcc_aligned.tsv`
- `research/single_source_cost/evidence/iter3_verify.tsv`
- `research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean`

---

## Final Verdict: **PASS**

*(Initial review returned `FAIL` on 1 blocker **B1** and 3 warnings **W1–W3**; all four items were resolved at the root and independently re-verified below. Zero blockers and zero warnings remain.)*

---

## 1. Resolution Audit of Prior Findings (B1, W1–W3)

### B1 (RESOLVED) — True Single-Source Zero-Buffer `CostOnlyInterp` via `ReplayOps::Out: ?Sized`
- **Prior finding:** `iter3_codegen_and_cost.md` originally claimed `replay_cost_only_abstract` monomorphized `replay_tokens_generic` via LLVM DCE, when in fact it was a separate 53-line standalone loop and `CostOnlyInterp` was test-only and still required an `&mut [u8]` buffer.
- **Re-audit verification:**
  - `src/vocab.rs:94-131` generalizes `ReplayOps` with `type Out: ?Sized`, `out_len_ok`, `truncate_out`, and `crc_update_range`. `FastInterp`, `RefByteInterp`, and `CountingInterp<Inner>` set `Out = [u8]` (or `Inner::Out`), while `CostOnlyInterp` sets `type Out = ()`.
  - `replay_cost_only_abstract` (`src/vocab.rs:806-821`) deletes the standalone 53-line loop completely and directly invokes `replay_tokens_generic::<CostOnlyInterp, false>(&mut interp, tok, &ZERO_WINDOW, hist_len, &mut unit_out)`.
  - `objdump -d -l -C` on `replay_cost_only_abstract` (`0x71a70`, `st_size = 1,471` bytes, `367` instructions) independently confirms:
    - `replay_tokens_generic<CostOnlyInterp, false>` is inlined directly into `replay_cost_only_abstract`;
    - `0` direct calls, `0` GOT libc calls, `0` vtable calls, `0` panic/bounds calls;
    - `0` references to `ZERO_WINDOW` (`ZERO_WINDOW` is completely dead-stripped and does not even appear in `nm -S -C`).
  - Independent Cachegrind run (`wikidata_like`, 512 KiB, `(iters=11 - iters=1) / 10`) on the newly monomorphized `cost_only_abstract` matches `iter3_cachegrind.tsv` to the exact decimal (`Ir = 527,568.5`, `Dr = 100,900.6`, `Dw = 10,549.1`, `Bc = 57,876.7`, `Bcm = 354.8`, `Bi = 3.0`).
  - Unit test `src/lib.rs:55-65` now exercises `CostOnlyInterp` with `let mut unit_out = ();` (zero buffer allocation).

### W1 (RESOLVED) — Exact ELF `st_size` Alignment in `iter3_objdump_summary.json` and Section 2 Table
- **Prior finding:** Continuation lines on >7-byte x86-64 instructions were dropped by the `objdump` parser, undercounting `code_bytes` on all 9 symbols by 10–283 bytes vs `nm -S` `st_size`.
- **Re-audit verification:** Independently ran `nm -S -C` and `objdump -d -C -w` bounded strictly to `[st_value, st_value + st_size)` and asserted `parsed_bytes == st_size` on all 9 symbols. Every field (`instructions`, `code_bytes == st_size`, `direct_calls`, `got_libc_calls`, `vtable_indirect_calls`, `indirect_jmps`, `panic_or_bounds_calls`, `direct_call_targets`, `got_libc_targets`) matches `iter3_objdump_summary.json` and Section 2 Table 100%:

| Symbol | Insns | ELF `st_size` (`nm -S`) | Direct calls | GOT libc | Vtable calls | Panic/bounds | Status |
|---|---:|---:|---:|---:|---:|---:|---|
| `replay_baseline_w6_l2_pad` | 1,061 | 4,407 | 47 | 9 | 0 | 22 | EXACT MATCH |
| `replay_fast_single_source` | 1,047 | 4,350 | 43 | 9 | 0 | 18 | EXACT MATCH |
| `replay_counted_fast` | 1,397 | 6,185 | 46 | 9 | 0 | 21 | EXACT MATCH |
| `replay_cost_only_abstract` | 367 | 1,471 | 0 | 0 | 0 | 0 | EXACT MATCH |
| `replay_ref_bytes` | 1,343 | 5,498 | 36 | 0 | 0 | 18 | EXACT MATCH |
| `replay_counted_ref` | 1,659 | 7,532 | 41 | 0 | 0 | 23 | EXACT MATCH |
| `replay_rejected_dyn_inner` (R1) | 547 | 2,315 | 0 | 0 | 23 | 0 | EXACT MATCH |
| `replay_rejected_unzoned` (R2) | 280 | 1,135 | 13 | 2 | 0 | 3 | EXACT MATCH |
| `replay_rejected_runtime_toggle` (R3) | 1,190 | 4,934 | 46 | 9 | 0 | 22 | EXACT MATCH |

- Inline deltas in lines 49 and 52 (`-14 insns / -57 bytes` for `fast_single_source` vs `baseline_w6`; `+143 insns / +584 bytes` for R3 vs `fast_single_source`; `+129 insns / +527 bytes` for R3 vs `baseline_w6`) are all exact.

### W2 (RESOLVED) — Accurate SROA vs Pointer-RMW Mechanism for `counted_fast` vs `rejected_rt_some`
- **Re-audit verification:** Section 6 item 4 (`iter3_codegen_and_cost.md:154`) now accurately explains that `replay_rejected_runtime_toggle` updates `&mut ReplayCost` in place via pointer `(%rax)` (`Dw = 118,622.3`), whereas `replay_counted_fast` owns `CountingInterp` by value so LLVM SROA scalarizes the 8 `u64` fields into loop-carried SSA values that exhaust GPRs and spill to stack slots (`Dw = 206,649.3`, `1.380× Ir` vs `1.233× Ir`).

### W3 (RESOLVED) — Accurate Cachegrind Prose & Receipt Consistency
- **Re-audit verification:**
  - `iter3_codegen_and_cost.md:87-89` accurately reports `Dr` within `0.001%`, `Dw` at `0.000%` difference across all 4 workloads, `Bi` exact, `D1m` within `0.011%` on `wikidata_like`/`mixed_stored`/`windowed_straddle`, and explicitly qualifies `high_match` (`D1mr = 7,887.7` on `baseline_w6` vs `8,552.9` on `fast_single_source`, `+4.16%` total `D1m`).
  - `iter3_codegen_and_cost.md:89` accurately states `DLmr = 0.0` across all 36 rows and `DLmw <= 0.1` (`0.1` on `high_match`/`baseline_w6` and `mixed_stored`/`ref_bytes`), and notes the `-0.1` `D1mr` teardown variance on `cost_only_abstract`.
  - `iter3_codegen_and_cost.md:153` accurately reports the full 4-workload R3-off ranges (`+2.75%–10.14% Ir`, `+5.51%–28.08% Dw`).
  - Section 5 (`iter3_bench_reused_jcc_aligned.tsv`) cleanly documents the Skylake/Cascade Lake 32-byte JCC-erratum control (`baseline_w6` verified at `0x6bcb0`), where `fast_single_source / baseline_w6` collapses to `0.960×–1.018×` across all 5 workloads.

---

## 2. Semantic Soundness of the `src/vocab.rs` Changes

### A. Zone-2 2-Line Refinement (`src/vocab.rs:225-231, 266`)
Let `out_len = tok.prefix_len`, `lits_len = if tok.finalized { tok.lits_len } else { tok.lits.len() }`, and `pad_ok = PAD_LITS && lits.len() >= lits_len + 8`.

1. **Removal of `if !PAD_LITS && lp + lit_run > lits_len` (Zone 2, `lit_run <= 8`):**
   - For `PAD_LITS == true`, `!PAD_LITS` was identically `false`.
   - For `PAD_LITS == false`, `pad_ok` is `false`, so entering Zone 2 (`vocab.rs:215`) strictly requires `lits_len >= 8`; `lits_safe = lits_len - 8` cannot underflow; loop guard `lp <= lits_safe` together with `lit_run <= 8` implies `lp + lit_run <= (lits_len - 8) + 8 = lits_len` without overflow. This holds for all valid and malformed `TokenStream`s (including `tok.finalized == false`, `lits_len < 8`, `lit_run == 8`, and forged `lits.len() < lits_len`).
2. **Replacement of `if PAD_LITS && lp > lits_len` with `if lp > lits_len` (post-Zone-2):**
   - For `PAD_LITS == true`, the two expressions are identical.
   - For `PAD_LITS == false`, `lp <= lits_len` is a loop invariant across Zone 1 and every branch of Zone 2, so `lp > lits_len` is always `false` upon leaving Zone 2 (and if ever triggered on a forged stream, returning `Err("token stream length mismatch")` is correct).

### B. `ReplayOps::Out: ?Sized` & `CostOnlyInterp` (`src/vocab.rs:94-163, 710-821`)
- For `Out = [u8]` (`FastInterp`, `RefByteInterp`, `CountingInterp<Inner>`), `out_len_ok` (`out.len() >= out_len`), `truncate_out` (`&mut out[..out_len]`), and `crc_update_range` (`self.hasher.update(&out[start..end])`) are verbatim equivalent to the pre-refactor slice operations.
- For `Out = ()` (`CostOnlyInterp`), `replay_cost_only_abstract` runs `replay_tokens_generic::<CostOnlyInterp, false>` with `PAD_LITS = false`, so Zone 2 enforces `lits_safe = lits_len - 8` and `o <= out_len - 322` (guaranteeing `lp + lit_run <= lits_len`, `o + lit_run + len <= out_len`, and `dist <= WINDOW <= o` on every hot command without over-ticking on malformed streams), Zone 1 and Zone 3 validate exact literal, output, and distance bounds with `on_match_dist_fail(lit_run)` prefix ticks, and final `lp != lits_len || o != out_len` rejects truncated/overlong streams identically to `CountingInterp<RefByteInterp>`.

---

## 3. Apples-to-Apples Fairness Check

- **`FastInterp` vs `baseline_w6`:** `FastInterp::copy_lits_fast8` (`vocab.rs:378-382`) retains the exact verbatim `lits[lp..lp + 8].try_into().unwrap()` / `(&mut out[o..o + 8]).try_into().unwrap()` idiom of `baseline_w6.rs:129-131` (no unshared `first_chunk::<8>()` shortcut). `FastInterp::copy_match_hot` (`vocab.rs:398-402`) matches `baseline_w6.rs:141-143` verbatim. `FastInterp::crc_finalize`'s `.clone()` is completely elided.
- **`rejected.rs` (R1, R2, R3):** Updated cleanly to `dyn ReplayOps<Out = [u8]>` and `crc_update_range` without introducing any handicap beyond the tested design choices (`dyn` dispatch for R1, unzoned single loop for R2, runtime `Option<&mut ReplayCost>` toggle for R3).

---

## 4. Independent Verification Commands & Receipts

All commands were executed directly in `/home/antigravity/lmmx/upigz` against the final working tree and compiled release binary (`2026-12-29 13:53:46 UTC`, post-dating all `src/*.rs` edits at `13:53:09–13:53:12 UTC` and pre-dating all `evidence/iter3_*` receipts at `13:53:47–13:58:14 UTC`):

1. **Release unit tests:**
   ```sh
   cargo test --release --manifest-path research/single_source_cost/Cargo.toml
   ```
   Result: exit code `0`, `3 passed; 0 failed`.

2. **Strict Clippy lints:**
   ```sh
   cargo clippy --manifest-path research/single_source_cost/Cargo.toml --all-targets -- -D warnings
   ```
   Result: exit code `0`, `0` warnings.

3. **Differential 45/45 verification (2 MiB):**
   ```sh
   research/single_source_cost/target/release/upigz_single_source_cost verify 2097152 \
     | diff -u research/single_source_cost/evidence/iter3_verify.tsv -
   ```
   Result: exit code `0`, byte-for-byte match with `evidence/iter3_verify.tsv`.

4. **Lean ↔ Rust 17-vector cross-check:**
   ```sh
   research/single_source_cost/target/release/upigz_single_source_cost export-lean-crosscheck \
     | diff -u research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean -
   (cd lean && PATH="$HOME/.elan/bin:$PATH" lake env lean ../research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean)
   ```
   Result: exit code `0`, byte-for-byte export match, `0` Lean errors/warnings.

5. **Exact `nm -S -C` + `objdump -d -C -w` & `objdump -d -l -C` verification:**
   - Verified `parsed_bytes == st_size` and exact metric agreement on all 9 symbols in `iter3_objdump_summary.json`.
   - Verified Zone-2 `cmp $0xfffffffffffffff7, %r13; ja` in `replay_fast_single_source` (`out[o..o + 8]`) vs its absence in `replay_baseline_w6_l2_pad`.
   - Verified `replay_cost_only_abstract` inlines `replay_tokens_generic<CostOnlyInterp, false>` with `0` calls and `0` `ZERO_WINDOW` references.

6. **Independent Cachegrind spot-checks (`wikidata_like`, 512 KiB, `(iters=11 - iters=1) / 10`):**
   - `baseline_w6`: `Ir = 1,165,969.5`, `Dr = 246,782.9`, `Dw = 83,187.3`, `Bc = 194,413.6`, `Bi = 6,550.0` (exact match).
   - `fast_single_source`: `Ir = 1,186,683.9` (`1.0178×`), `Dr = 246,783.7`, `Dw = 83,187.3`, `Bc = 194,412.7`, `Bi = 6,550.0` (exact match).
   - `cost_only_abstract`: `Ir = 527,568.5` (`0.4525×`), `Dr = 100,900.6`, `Dw = 10,549.1`, `Bc = 57,876.7`, `Bcm = 354.8`, `Bi = 3.0` (exact match).

7. **Programmatic table & receipt cross-check (all 6 Markdown tables):**
   - `0` mismatches across Section 2 (9 rows), Section 3 Table 1 (9 rows) & Table 2 (36 cells), Section 4 `reused` (45 cells) & `fresh` (45 cells), Section 5 JCC-aligned (40 cells), and JSON-vs-TSV parity across all 36 Cachegrind entries.

8. **Scope & safety cleanliness:**
   ```sh
   git rev-parse master origin/master
   git diff master -- src/ Cargo.toml Justfile bench/ .github/
   git status --porcelain -- src/ Cargo.toml Justfile bench/ .github/
   rg -n "unsafe" research/single_source_cost/src/
   ```
   Result: `master == origin/master` (`568978bd`); root `src/`, `Cargo.toml`, `Justfile`, `bench/`, and `.github/` are completely untouched; `#![forbid(unsafe_code)]` holds crate-wide with zero `unsafe` blocks.

---

## BLOCKERS

None.

## WARNINGS

None.

## NOTES

- **N1 (Pre-fix `3427752` diagnostic figures):** Section 1 cites pre-fix `3427752` numbers (`1,249,749.9 Ir`, `+7.19%`) in prose without an archived `iter3_before_*` receipt file; all post-refinement claims are fully backed by raw receipts and independently reproduced.
- **N2 (R2 out-of-line `copy_match_with_window` call):** `replay_rejected_unzoned` calls `copy_match_with_window` out-of-line on every match (matching W6's non-`#[inline(always)]` Zone-1 helper), so part of R2's non-overlap `Ir` penalty reflects call/return overhead alongside per-command bounds/window checks and missing L2 copy tiers.
- **N3 (Cachegrind `Bc` invariance under the extra `cmp -9; ja` guard):** `baseline_w6` and `fast_single_source` record identical function-internal `Bc` (`1,809,742` over 11 iterations) despite `fast_single_source`'s extra `cmp $0xfffffffffffffff7, %r13; ja` on `out[o..o + 8]`, because both `ja` guards target the same cold panic block and Valgrind's VEX instrumentation records one conditional branch event for the paired guard while charging all 4 x86 instructions to `Ir` (`+2 insns/cmd` net).
- **N4 (Minor prose rounding note in line 149):** `fresh - reused` adds `~54–92 µs` across the 5 workloads on `baseline_w6` (`source_like` is `91.9 µs`, `53.5–91.9 µs`; `fast_single_source` is `55.6–66.9 µs`), slightly wider at the upper end than the approximate `~54–84 µs` range noted in Section 6 item 2. Non-material to any conclusion.

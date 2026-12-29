# Independent Adversarial Audit — Iteration 2 (`research/single_source_cost`)

**Branch:** `research/single-source-cost-semantics`  
**Audited artifacts:**
- `research/single_source_cost/Cargo.toml`
- `research/single_source_cost/src/lib.rs` (225 lines)
- `research/single_source_cost/src/main.rs` (405 lines)
- `research/single_source_cost/src/tokens.rs` (381 lines)
- `research/single_source_cost/src/l2_copy.rs` (263 lines)
- `research/single_source_cost/src/baseline_w6.rs` (222 lines)
- `research/single_source_cost/src/vocab.rs` (720 lines)
- `research/single_source_cost/src/rejected.rs` (482 lines)
- `research/single_source_cost/src/corpus.rs` (235 lines)
- `research/single_source_cost/evidence/iter2_verify.tsv`
- `research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean`
- `research/single_source_cost/evidence/iter2_rust_notes.md`

**Reference implementations audited against:**
- `origin/research/w6-sftok-graft:research/w6_candidate/src/l2_copy.rs`
- `origin/research/w6-sftok-graft:research/w6_candidate/src/tokens.rs` (`copy_match_u8_base`, `copy_match_with_window`, `replay_prefix_bce_crc_stripe`)
- `origin/research/w6-sftok-graft:research/w6_candidate/Cargo.toml`
- `lean/Upigz/SingleSourceCost.lean` (`ReplayCost`, `ReplayAlg`, `runReplay`, `stepZone2Hot`, `runReplayZonedPackedExact`)
- `lean/Upigz/TokenReplay.lean` (`unpackCmd`)

---

## Verdict: **PASS WITH WARNINGS**

Iteration 2 delivers a clean, safe (`#![forbid(unsafe_code)]`), zero-warning Rust crate implementing the tagless-final `ReplayOps` operation vocabulary, single-source 3-zone `replay_tokens_generic` kernel, `FastInterp`, `RefByteInterp`, `CountingInterp<Inner>`, W6 control arm, and three retained rejected abstractions (`R1`–`R3`). All independent verification commands pass with zero errors, `l2_copy.rs` is byte-for-byte identical to W6, and disassembly confirms that `baseline_w6` is **not** unfairly handicapped and that `FastInterp` compiles to essentially identical machine code (including complete elision of `crc_finalize`'s `.clone()`).

There are **0 BLOCKERS**, **4 WARNINGS** (architectural/documentation drift on `replay_cost_only_abstract`, Zone-1-only scope of the Rust ↔ Lean cross-check vectors, subtle failure-path cost divergences on corrupted inputs, and a `#[inline(always)]` deviation on `copy_match_with_window`), and **5 NOTES**.

---

## Independent Verification Receipts

1. **Safety check (`#![forbid(unsafe_code)]` and `unsafe` grep):**
   ```sh
   rg -n "unsafe" research/single_source_cost/src/
   ```
   Result: `#![forbid(unsafe_code)]` at line 1 of both `src/lib.rs` and `src/main.rs`. Zero `unsafe` blocks, `unsafe fn`, or `unsafe impl` anywhere in `src/` (only the two crate attributes and two doc-comment mentions).

2. **Baseline control diff against `origin/research/w6-sftok-graft`:**
   - `src/l2_copy.rs` vs `origin/research/w6-sftok-graft:research/w6_candidate/src/l2_copy.rs`: **0 diff lines** (byte-for-byte identical).
   - `Cargo.toml` release profile (`codegen-units = 1`, `debug = "line-tables-only"`, `lto = "fat"`), `crc32fast = "1"`, `miniz_oxide = "0"`, and protocol constants (`WINDOW = 32_768`, `LIN_OUT_MARGIN = 322`, `MAX_LIT_RUN = 510`, `LIT_ONLY_TAG = 0xFF80_0000`, `MAX_LIT_ONLY = 0x007F_FFFF`, `STRIPE = 65_536`): **exact match**.
   - `src/baseline_w6.rs` vs `origin/research/w6-sftok-graft:research/w6_candidate/src/tokens.rs`: exact specialization of `replay_prefix_bce_crc_stripe::<true, true>` except `copy_match_with_window` changed from `#[inline(never)]` to `#[inline(always)]` (see **W4**; symmetric across baseline and `fast_single_source`).

3. **Lint check (`rustc 1.99.1 (58cf8f9c3 2026-10-13)`):**
   ```sh
   cargo clippy --manifest-path research/single_source_cost/Cargo.toml --all-targets -- -D warnings
   ```
   Result: exit code `0`, 0 warnings.

4. **Release test suite:**
   ```sh
   cargo test --release --manifest-path research/single_source_cost/Cargo.toml
   ```
   Result: exit code `0`, 3/3 tests passed (`all_interpreters_agree_on_standard_workloads`, `edge_cases_short_empty_sentinels_and_all_l2_tiers`, `failure_paths_and_prefix_cost_agreement`).

5. **Differential 9-arm verification (`verify`):**
   ```sh
   research/single_source_cost/target/release/upigz_single_source_cost verify 524288
   ```
   Result: exit code `0`, 5/5 workloads × 9 arms = 45/45 `PASS` (`wikidata_like`, `source_like`, `high_match`, `mixed_stored`, `windowed_straddle`). Re-running `verify 2097152` reproduced `evidence/iter2_verify.tsv` byte-for-byte.

6. **Lean ↔ Rust cross-check (`Lean 4.35.0-rc2`):**
   ```sh
   (cd lean && PATH="$HOME/.elan/bin:$PATH" lake env lean ../research/single_source_cost/evidence/iter2_lean_rust_crosscheck.lean)
   ```
   Result: exit code `0`, 0 errors, 0 warnings. Re-running `export-lean-crosscheck` reproduced `evidence/iter2_lean_rust_crosscheck.lean` byte-for-byte.

7. **Release binary disassembly spot-check (`nm` / `objdump`):**
   - `replay_baseline_w6_l2_pad`: `0x18dd` bytes (1,603 disassembly lines), `2` calls to `copy_overlap_u8_l2`, `1` call to `State::detect_uncached`.
   - `replay_fast_single_source`: `0x1915` bytes (1,612 disassembly lines), `2` calls to `copy_overlap_u8_l2`, `1` call to `State::detect_uncached`, **0 clone/memcpy overhead** from `FastInterp::crc_finalize`.
   - `replay_rejected_dyn_inner`: `0x9a1` bytes, `23` indirect `call *...` vtable instructions (genuinely non-devirtualized).
   - `replay_rejected_runtime_toggle`: `0x18ee` bytes, retains runtime null checks and `ReplayCost` field updates (`0x38(%rax)`) inside the loop (genuinely non-unswitched).

---

## BLOCKERS

None.

---

## WARNINGS

### W1. `replay_cost_only_abstract` Does Not Reuse `ReplayOps` / `replay_tokens_generic`, and Docstrings Reference a Non-Existent `CostOnlyInterp` Type

- **Locations:** `src/vocab.rs:12-13`, `src/vocab.rs:659-719`, `evidence/iter2_rust_notes.md:11,15`.
- **Finding:**
  - `vocab.rs:12` and `vocab.rs:659` document a fourth interpreter named `CostOnlyInterp`, and `iter2_rust_notes.md:11` describes "Four interpreters over the shared vocabulary / specification".
  - No `CostOnlyInterp` struct exists in the crate. Instead, `replay_cost_only_abstract` (`vocab.rs:666-719`) is a **standalone, hand-written single-loop function** that duplicates command unpacking, `out_len == 0` handling, literal/output length validation, distance validation, and `ReplayCost` ticking independently of `ReplayOps` and `replay_tokens_generic`.
  - In `lean/Upigz/SingleSourceCost.lean:477-548`, `ReplayAlg M St` abstracts over the state type `St`, allowing `instReplayAlgRef`, `instReplayAlgCost`, and `instReplayAlgAbstract` to execute the **exact same** `runReplay` definition. In Rust, `ReplayOps` fixes concrete `&mut [u8]` buffer parameters on its copy and CRC methods, so a byte-free interpreter cannot currently instantiate `ReplayOps`.
- **Impact:** Undermines the strict single-source claim for the 4th interpreter (leaving a second decoder loop that can drift from `replay_tokens_generic`) and leaves stale `CostOnlyInterp` references in `vocab.rs`.
- **Recommendation:** Either refactor `ReplayOps` / `replay_tokens_generic` to abstract the output buffer via an associated type `type Out: ?Sized` (with `type Out = ()` or a zero-sized dummy state for `CostOnlyInterp`), or explicitly document `replay_cost_only_abstract` as a standalone byte-free reference validator rather than a `ReplayOps` interpreter and remove the phantom `CostOnlyInterp` name.

### W2. `export-lean-crosscheck` Vectors (`v1`–`v8`) Exercise Zone 1 Only — Zero Zone 2 or Zone 3 Coverage Against Lean

- **Locations:** `src/main.rs:205-374`, `evidence/iter2_lean_rust_crosscheck.lean:6-13`, `evidence/iter2_rust_notes.md:27-29`.
- **Finding:**
  - Every test case in `cmd_export_lean_crosscheck` sets `out_safe: 0`, `lits_safe: 0`, and `expected_len <= 43` (well below `WINDOW = 32_768`).
  - Consequently, every `example` in `iter2_lean_rust_crosscheck.lean` calls `runReplayZonedPackedExact 0 0 ...` on inputs where `zone1Loop` consumes all commands while `out.length < 32768`; `zone2Loop` and `zone3Loop` receive `cmds = []` and perform zero steps in both Rust and Lean.
  - While Rust's internal unit tests (`edge_cases_short_empty_sentinels_and_all_l2_tiers`) and `verify` do cover Zone 2 and Zone 3 within Rust, **nothing in the Rust ↔ Lean cross-check verifies Zone 2 (`copy_lits_fast8` ↔ `readExact8`, `match_copy_u8_l2` ↔ `l2MatchCopy`, Zone 2 → Zone 3 break-out) or Zone 3 against Lean**.
- **Impact:** The empirical cross-check receipt does not cover the staged fast-path transitions or L2 copy tiers that are the main subject of Section 6 of `SingleSourceCost.lean`.
- **Recommendation:** Add direct Lean ↔ Rust cross-check vectors targeting `l2MatchCopy` (all tiers: `dist >= 32` short/long/overlap, `8 <= dist < 32`, `dist == 1`, `1 < dist < 8`) and `stepZone2Hot` / `zone2Loop` (or construct a synthetic `ZonedState` past `maxDist` / small-output `l2MatchCopy` comparison) so Zone 2 semantics are cross-checked empirically without needing 32 KiB lists inside `by decide`, and state the Zone-1 scope of `runReplayZonedPackedExact` vectors explicitly in `iter2_rust_notes.md`.

### W3. Failure-Path Cost Divergences on Corrupted Streams (Zone 2 `PAD_LITS = true`, Output Overrun, and `rejected.rs`)

- **Locations:** `src/vocab.rs:186-189, 204-256, 284-287, 703-706`; `src/rejected.rs:79-82, 168-175, 259-262, 351-357, 452-465`; `lean/Upigz/SingleSourceCost.lean:69-71, 1674-1684`.
- **Findings (three distinct failure-path mismatches; all valid streams agree 100%):**
  1. **Zone 2 `PAD_LITS = true` over-ticking (`vocab.rs:207-256`):** In `replay_counted_fast` (`PAD_LITS = true`), when `pad_ok` holds, `lits_safe = lits_len`. If a corrupted stream reaches Zone 2 (`o >= 32768`, `o <= out_safe`) with `lp <= lits_len` and encounters a match command with `lit_run <= 8` where `lp + lit_run > lits_len`, `replay_tokens_generic` reads into the 8-byte zero pad, runs `ops.copy_match_hot(...)`, and invokes `ops.on_match_cmd(lit_run, len, dist)` **before** exiting the Zone 2 loop and returning `Err("token stream length mismatch")` at line 254. That emits one phantom match-command tick (`lit_bytes`, `match_copies`, `match_bytes`, `token_cmds`, `output_bytes`) that `replay_counted_ref` (`PAD_LITS = false`), `replay_cost_only_abstract`, and Lean's `runReplayZonedPackedExact` do **not** emit. (`SingleSourceCost.lean:69-71` already notes that Rust's deferred `PAD_LITS` check is outside the Lean proof on corrupted streams, but `vocab.rs` and `iter2_rust_notes.md` omit this caveat for `replay_counted_fast`.)
  2. **Output overrun short-circuiting (`o + len > out_len` / `o + n > out_len`):** Rust (`vocab.rs:167, 186, 238, 265, 284, 688, 703`) fails immediately when a command would exceed `tok.prefix_len`, emitting `tick_lit_run(lit_run)` on match overrun. Lean's `runReplayZonedPackedExact` has no mid-stream output-length bound; it runs all remaining commands to completion (accumulating their ticks) before rejecting at the final `stFinal.out.length == expectedChunkLen` check.
  3. **`rejected.rs` missing failure-prefix ticks:** `replay_rejected_dyn_inner` (`rejected.rs:79-82, 168-175`), `replay_unzoned_generic` (`rejected.rs:259-262`), and `replay_rejected_runtime_toggle` (`rejected.rs:351-357, 452-465`) do not call `on_match_dist_fail(lit_run)` / `c.tick_lit_run(lit_run)` when a match fails after copying its literal run. While `R1`–`R3` are benchmarked on valid workloads, `rejected_rt_some` (and the public generic functions if instantiated with `CountingInterp`) would disagree with `vocab.rs` and Lean on failure-prefix costs.
- **Recommendation:** Document (1) and (2) explicitly as failure-path boundaries in `iter2_rust_notes.md` (or run `replay_counted_fast` with `if lp + lit_run > lits_len { return Err(...); }` if exact failure-prefix agreement in Zone 2 is desired for counted mode), and add the missing `on_match_dist_fail` / `tick_lit_run` calls to `rejected.rs` for consistency.

### W4. `copy_match_with_window` Changed from W6's `#[inline(never)]` to `#[inline(always)]` in `baseline_w6.rs`

- **Locations:** `src/baseline_w6.rs:23-24` vs `origin/research/w6-sftok-graft:research/w6_candidate/src/tokens.rs:1488-1489`, `evidence/iter2_rust_notes.md:6`.
- **Finding:** In W6 `tokens.rs`, `copy_match_with_window` was annotated `#[inline(never)]` to keep the cold Zone 1 / Zone 3 window-straddling path out of the hot function body. In `baseline_w6.rs:23`, it was changed to `#[inline(always)]`.
- **Fairness assessment:** Because `vocab.rs:15` and `rejected.rs:17` import and call `baseline_w6::copy_match_with_window`, both `replay_baseline_w6_l2_pad` and `replay_fast_single_source` receive the exact same inlining treatment (disassembly confirms both compile to ~1,603 vs ~1,612 instructions). There is **no unfair handicapping** of the baseline control. However, it contradicts the "extracted unchanged" claim and inflates code size of both functions compared to W6.
- **Recommendation:** Restore `#[inline(never)]` on `copy_match_with_window` so `baseline_w6.rs` matches W6's exact codegen layout before Iteration 3's `objdump` and Cachegrind audit.

---

## NOTES

### N1. `FastInterp::crc_finalize` Cloning Is Fully Elided by LLVM (Fair)
`ReplayOps::crc_finalize(&mut self) -> u32` uses `self.hasher.clone().finalize()` (`vocab.rs:402`) to keep `ReplayOps` object-safe for `&mut dyn ReplayOps` while `crc32fast::Hasher::finalize(self)` takes `self` by value. Disassembly of `replay_fast_single_source` confirms LLVM completely eliminates the `clone()` (zero extra instructions or calls relative to `baseline_w6`'s `h.finalize()`). Using `.clone()` is also preferable to `std::mem::take(&mut self.hasher)`, which would trigger a superfluous `Hasher::new()` / CPU feature check. One minor ordering difference: `replay_fast_single_source` constructs `FastInterp::new()` (initializing the `crc32fast` hasher) before the `out_len == 0` early return, whereas `baseline_w6` constructs `Hasher::new()` after `out_len == 0` and `out.len() < out_len` checks; this has zero effect on non-empty workloads.

### N2. Unreachable `!PAD_LITS` Guard Inside Zone 2 (`vocab.rs:216-218`)
In `replay_tokens_generic`, `if !PAD_LITS && lp + lit_run > lits_len { return Err(...); }` inside the `lit_run <= 8` branch of Zone 2 is unreachable: when `PAD_LITS == false`, `pad_ok` is `false`, `lits_safe = lits_len - 8`, and the loop guard `lp <= lits_safe` together with `lit_run <= 8` already guarantees `lp + lit_run <= lits_len`. Harmless dead code in `RefByteInterp`, and completely constant-folded away when `PAD_LITS == true`.

### N3. `cmd_bench` `reused` Mode Allocates 9 Distinct `n`-Byte Buffers (`main.rs:128`)
In `cmd_bench`, `let mut reused_bufs: Vec<Vec<u8>> = ALL_ARMS.iter().map(|_| vec![0u8; n]).collect();` allocates a separate `n`-byte buffer per arm (`9 × 2 MiB = 18 MiB` working set across the interleaved loop, including an unused 2 MiB allocation for `cost_only_abstract`). While the cyclic `(step + r) % ALL_ARMS.len()` rotation keeps arms symmetric, cycling through 18 MiB of output buffers can induce L3 capacity effects in Iteration 3 local wall-clock runs compared to reusing a single shared warm buffer across arms.

### N4. Empty-Stream `litOnly 0` Acceptance Edge Case (Rust vs Lean)
When `out_len == 0`, `lits_len == 0`, and `cmds = [pack_lit_only(0)]`, Rust (`baseline_w6`, `replay_tokens_generic`, `replay_cost_only_abstract`) returns `Err("token stream length mismatch")` because `!tok.cmds.is_empty()`, whereas Lean's `runReplayZonedPackedExact 0 0 0 [] [] pad [pack_lit_only(0)]` returns `CostRes.ok []` with `tokenCmds = 1, sentinelCmds = 1`. Real encoders (`TokenStream::finalize_cmds`) never emit `litOnly 0`, so this only affects hand-crafted degenerate streams.

### N5. Minor Deflate Harness Limitations (`tokens.rs:218, 330`)
`deflate_to_tokens` (`tokens.rs`) rejects valid RFC 1951 dynamic blocks whose distance table has all-zero code lengths (`max_bits == 0`, legal when a dynamic block contains only literals) and does not bounds-check `i + rep <= total` on code-length repeat symbol `16`. Because `corpus.rs` only feeds `miniz_oxide`-compressed buffers (verified round-trip via `miniz_oxide::inflate::decompress_to_vec`), this does not affect current workloads.

---

*Independent Technical Review — Iteration 2*

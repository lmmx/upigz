# Independent Pre-Freeze Review #1 — `research/w6-sftok-extinct`

**Branch:** `research/w6-sftok-extinct` (base `32339d6`, HEAD `dedfa29` + uncommitted Phase 3 diff)
**Scope:** Read-only audit (zero files edited). `cargo test --lib` in `research/w6_candidate` passes (`9 passed; 0 failed`).
**Preserved files (`git diff --stat 32339d6`):** Confirmed **0 changes** to `sftok_graft/*`, `docs/journal/2026-12-27-w6-sftok-graft.md`, `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, and `fast_tables.rs`.
**`unsafe` hygiene:** `#![forbid(unsafe_code)]` active in `lib.rs`, `main.rs`, `pipeline.rs`, `sftok_ext.rs`; `grep -rn "unsafe" research/w6_candidate/src/` finds only comments/attributes (`0` unsafe blocks/fns).

## Verdict: `FIX_REQUIRED`

The core algorithm (`ProbeBridgeToRf(384K)` + `ScalarCleanInline`), RLE/window/stored semantics, `ContinueFront` recovery, and `waiting_rf_window` concurrency protocol are **sound and deadlock-free** (`0` silent-corruption or deadlock bugs found; `0/320` E2E and `0/12` multi-wave parity failures). However, there is **1 real malformed-input underflow/panic bug** (2 tiny sites in `tokens.rs`) and **several factual/bound inaccuracies** in `EXACTNESS_AND_BOUNDS.md` and `CALIBRATION_PRICING.md` that must be fixed before `CP2-Freeze`. No architectural redesign is needed.

---

## Blockers (Must Fix Before `CP2-Freeze`)

### B1. Malformed-input `u32` underflow / panic in distance `SUB` tail handling
- **`research/w6_candidate/src/tokens.rs:2774-2778`** (`body_tokens_ringfree_s1`) and **`tokens.rs:3174-3178`** (`body_tokens_ringfree`):
  Missing `if tmp_b.bc < c { return Err("input overrun"); }` (which *is* present for `need` immediately below at lines `2786-2790` and `3187-3191`). On an unpadded / short truncated input slice where a `SUB` distance code hits EOF, `tmp_b.bc -= c` **panics on integer underflow in debug** and **wraps to `~u32::MAX` in release**, bypassing the subsequent `tmp_b.bc < need` check and reading bogus zero bits.
- **Fix:** Add `if tmp_b.bc < c { return Err("input overrun"); }` in both sites (and call `flush_all!()` before `return Err` in `body_tokens_ringfree` for consistency).

### B2. Factual error: `S2a`/`S2b` extinction ratio is `0/8`, NOT `0/13`
- **`CALIBRATION_PRICING.md:25`** and **`EXACTNESS_AND_BOUNDS.md:39`** both state `S2a`/`S2b` captured `0/13` extinctions on `cg_binary-8` at `cb = 262K`.
- **`phase1_diag_pricing.json`** (`diagnostics["cg_binary-8"]["262144"]["bridge"]`) shows `ok = 13` (total chunks) and **`ext = 8`**. The true ratio is **`0/8`**.

### B3. Wrong `R192K` `rewind_at` and rewind count/offset in `EXACTNESS_AND_BOUNDS.md`
- **`EXACTNESS_AND_BOUNDS.md:13`**: states `rewind_at ≈ 196,286` for `R192K` (`98,304` `u16`s = `196,608 B`), conflating `u16` count with byte count. Actual `R192K` `rewind_at = 98,304 - 322 = 97,982` `u16`s (stride `65,214` bytes).
- **`EXACTNESS_AND_BOUNDS.md:58` & `77`**: states `W_probe = 384 KiB` triggers at "the 3rd rewind ≈ `490 KiB`". Under `R192K` (`composed_cp2()`), `6 × 65,214 = 391,284 B < 384 KiB` (wait: `6 × 65,214 = 391,284 >= 393,216` is false), so it fires at the **7th rewind (`7 × 65,214 = 456,498 B ≈ 445.8 KiB`)**.

### B4. Storage-bound claims vs actual Rust allocations (`EXACTNESS_AND_BOUNDS.md` §3)
- **`tail_buf` floor:** Lines `74-76` state `2W + margin ≈ 66 KiB`. Actually `ensure_tail_cap` (`tokens.rs:222`) floors every resize at **`262,144 B` (`256 KiB`)**.
- **Eager `RfSlabs` heap allocation:** `TokenSlot::new` (`pipeline.rs:267`) unconditionally calls `RfSlabs::default()`, eagerly allocating `12,288 B` (12 KiB) per `TokenSlot` even when unused by `ProbeBridgeToRf` and `S1-inline`. State both algorithmic bound (`0 B`) and current struct overhead (`12 KiB` eager in `RfSlabs::default()`).
- **`S1-inline` stack/register count:** `body_tokens_ringfree_s1` keeps 5 `usize`s (`base_out`, `clean_abs`, `clean_cmd`, `clean_lit`, `ext_at` = `40 B`).

### B5. Overstated savings-capture range in `EXACTNESS_AND_BOUNDS.md:99`
- Claims `ProbeBridgeToRf(384K)` captures **"85–95%"** of `RF-None`'s maximum possible savings. Actual: `cg_wd-16` `89.4%`, `dev_dyn_16m` `89.9%`, **`cg_source-8` `76.8%`**. Fix range to **`76–90%`**.

---

## Detailed Audit Summary

- **(a) Soundness / Edge Cases:** RLE (`dst < len`), `pending_lit_run` flushing, stored `<32K`/`>=32K`, `ContinueFront` recovery via `tok.probe_active`, and bit-buffer (`bc`) invariants are all sound apart from Blocker B1.
- **(b) Concurrency / Deadlock:** `waiting_rf_window` is set in `drain_commits` alongside `needs_window_handoff: true`, unconditionally cleared on both `Ok`/`Err` in both worker and calling-thread loops, and `signal_state_change` bumps `need = 1` when `front.done.is_some()`. Deadlock-free.
- **(c) Quantitative Reconciliation:** All printed metrics in Tables 1–3 match the JSON receipts to `0.01%`/`0.1%`. Missing `probe384k_sel` cells in Table 2, `dev_mixed_sd` `ext=3/4`, `dev_stored_6m` `-2.12M` `1:1:1` variance, and `t=10` `sel == last` identity noted for fix before freeze.
- **(d) Arm Selection:** Approve **`probe384k_sel`** as primary, **`probe384k_last`** as control, and **`probe384k_all`** / **`s1i_all`** as ablations. Flag risk that on large holdouts (`~60` chunks at `t=4`), `sel` will trigger `~14` interior `waiting_rf_window` stalls.
- **(e) Non-blocking test additions recommended:** B1 regression test (unpadded truncated `SUB` distance code), `should_use_ringfree` unit tests for `Probe384k*`/`S1Inline*`, `ContinueFront` split tests for `ProbeBridgeToRfS1` / stored `<32K` / `>=32K` / early concrete exit, and full-tail comparison in `fuzz_all_modes_exact_window_soundness`.

---

## Resolution (Applied Prior to `CP2-Freeze`)
- **B1 fixed** in `tokens.rs` (`body_tokens_ringfree_s1` and `body_tokens_ringfree`), plus `flush_all!()` on error paths and unit regression test in `sftok_ext.rs`.
- **B2–B5 fixed** in `EXACTNESS_AND_BOUNDS.md` and `CALIBRATION_PRICING.md`, along with all 7 missing `probe384k_sel` Table 2 cells, `dev_mixed_sd` `ext=3/4`, `dev_stored_6m` `1:1:1` variance explanation, and `t=10` `sel == last` note.

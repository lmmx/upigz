# Pre-Freeze Adversarial Code & Design Review: `research/w6-sftok-parplay` (`bbe924e..dac2005c`)

## Summary

Read-only audit completed on `dac2005c4143dc1af27e2473d61a00f87602e6d5` across all 6 requested dimensions. No files were modified. No soundness, deadlock, `unsafe`, or preservation blockers were found; the branch is safe to freeze as long as the measurement and unseen-corpus caveats below are tracked in the frozen forecast and physical i9-10900K validation plan.

---

## Audit by Dimension

### 1. Exactness & Soundness of `L2-lit` (`LATE_MODE == 3`), `backtrace_phi`, `forward_replay_phi`
- **`late_lit_acc` & block accounting (`tokens.rs:2091-2100`, `tokens.rs:2236-2269`)**:
  - `blk_out0` takes `ring.len()` before switching to `ringfree` and `tok.prefix_len` after; `blk_lit0 = tok.lits.len()`. Both `body_tokens_probe` (`tokens.rs:2722`) and `body_tokens_ringfree::<false>` (`tokens.rs:3584`) push literals directly to `tok.lits` and maintain `tok.prefix_len == sum(cmds) + lit_run` and `tok.lits.len() == sum(lits) + lit_run` at every block boundary.
  - Stored blocks `< WINDOW` (`tokens.rs:2121-2128`) flush `lit_run` above `MAX_LIT_ONLY` and contribute `blk_out == blk_lits == src.len()`; stored blocks `>= WINDOW` set `tok.extinct = true` and bypass `LATE_MODE == 3`.
  - Cooldown (`tok.late_ext_next_check = tok.prefix_len.saturating_add(64 * 1024)`) and `blk_lits.saturating_mul(4) >= blk_out` are overflow-safe.
  - When `s1_check_trailing` returns `Ok((true, _))`, `lit_run` is reset to `0`, `tok.extinct = true`, `tok.extinct_by_stored = false`, `tok.tail_len = 0`, `tok.tail_hashed = 0`, and `tok.tail_crc` is reset. When it returns `Ok((false, 0))`, `tok.finalize_cmds()` was not called and `lit_run` / `tok.pending_lit_run` are untouched.
- **`s1_check_trailing` (`sftok_parplay.rs:554-630`)**:
  - `lit_run_pending >= WINDOW` fast path (`sftok_parplay.rs:577-584`) flushes commands via `finalize_cmds()`, ensures `2 * WINDOW + 512 = 66,048` B (`> 2 * WINDOW + LIN_OUT_MARGIN = 65,858` B), and copies exact trailing `WINDOW` bytes. Subsequent `body_direct_u8` / `append_stored_direct` call `ensure_tail_cap` before writing.
  - Backwards scan (`sftok_parplay.rs:590-621`): `total - p > max_back_bytes` stops after scanning past 128 KiB (allowing the crossing command to satisfy the cut condition on that iteration). `p_start < dist` rejects references to `W_in` and prevents underflow on `p_start - dist`. `p <= min_src && p <= target_clean` guarantees every match in `tok.cmds[idx_rev..]` has source `>= p` (including intra-command `lit_run` sources and RLE `dist < len` matches) and total output `>= WINDOW`. `LIT_ONLY_TAG` entries in valid `TokenStream`s are bounded (`511` B from `MAX_LIT_RUN` flushes, or `<= 32,767 + 510` B from `< WINDOW` stored blocks), so `materialize_window_ring` cannot hit an 8 MiB replay blow-up in practice.
- **`run_continue_probe_rf_late` (`tokens.rs:2014-2030`, `tokens.rs:2071-2089`)**:
  - `tok.pending_lit_run` and `tok.late_ext_next_check` are properly preserved across split-chunk continuations; `late_lit_acc` is local and resets to `0` across splits (recall gap only, sound; see `MINOR` #4).
- **Malformed/truncated/unpadded inputs**:
  - `s1_check_trailing` propagates `Err` from `materialize_window_ring` cleanly without committing the slot. See `MINOR` #5 (pre-existing `pos > in_end` in `body_tokens_probe` on raw `< 8`-byte unpadded slices) and `MINOR` #6 (direct API caller invariants on `s1_check_trailing` / `backtrace_phi`).
- **Spot-check of `backtrace_phi` and `forward_replay_phi` (`sftok_parplay.rs:113-548`)**:
  - `dist == WINDOW` leaves `q_dst >= WINDOW` lists in place (`q_src == q_dst`) and resolves `abs_dst < WINDOW` to `SYM_BASE | abs_dst`.
  - `dist != WINDOW` walks `wi` and bit index `b` strictly downward with `rem_mask` excluding bits `>= b`, so `dist = 32767` (`WINDOW - 1`) same-64-bit-word moves (`q_dst = 10 -> q_src = 11`) are NOT reprocessed inside the same command, while RLE `dist = 1` (`q_dst = 10 -> q_src = 9`) IS propagated in-order within the same command. Wraparound segments (`cur_end` crossing `WINDOW`) are sound because `len <= 258 < WINDOW`.
  - `forward_replay_phi` handles `rewind_at` safely (`LIN_OUT_MARGIN = 322 > 258`) and matches `BridgePhi` `ring.finish(phi)` even for `prefix_len < WINDOW`.

### 2. Concurrency, Deadlock-Freedom, and `in_flight_rf` Balance
- **`HandoffPriority` (`pipeline.rs:1015-1020`, `pipeline.rs:1117-1139`, `pipeline.rs:784-852`)**:
  - `st.waiting_rf_window` is set `true` when the handoff `ReplayJob` is queued, and `drain_commits` returns immediately while `waiting_rf_window == true` (`pipeline.rs:861`). Thus at most **one** handoff job can exist at any time.
  - No `free_out_pool` deadlock: `take_next_replay` only pops jobs with `seq < next_write_seq + cap`. If `next_write_seq` is still in `replay_queue` behind the pushed-front handoff job, at most `cap - 1` buffers can be held by `write_map`/in-flight replays, guaranteeing `free_out_pool.len() >= 1` so the handoff job can always be popped and complete.
  - No starvation/reordering: output order is enforced by `write_map.remove(&st.next_write_seq)` (`pipeline.rs:1914`), and `seq >= next_write_seq + cap` handoffs push to back. `take_preferred_replay` searches by `seq`, and `count_runnable_worker_tasks` scans all queued entries `< next_write_seq + cap`, so both interact cleanly with `push_front`.
- **`in_flight_rf` balance (`pipeline.rs:577, 693, 875, 884, 890, 940, 1013, 1023, 1099, 1544, 1680, 1759, 1795, 2045`)**:
  - Every normal exit path (`StartP1` discarded/skipped/later/err/finished/non-handoff/handoff->Replay Ok/Err, `calling_thread_c0` skipped/later) transfers or decrements `in_flight_rf` exactly once.
  - `bounded_by_candidate` only transitions `true -> false` (never `false -> true`), so `is_rf_flight` cannot become stale across `ExtendPlan`.
  - Under `InFlightCap1`, `in_flight_rf` itself never exceeds `1` (note: by design 1 interior RF with `is_rf_flight == true` and 1 last-unbounded RF with `is_rf_flight == false` may run concurrently).
  - One small leak exists on `ContinueFront` fatal/no-progress exit (see `MINOR` #3).

### 3. Matched-Pool Fairness (`preinit_matched`, lazy `RfSlabs`/`RfExtTracker`)
- `RfSlabs` is lazily boxed on first `is_rf` chunk (`pipeline.rs:339, 1302`), and `RfSlabs.lits`/`cmds` and `RfExtTracker.bitset` default to `Vec::new()`, so arms that do not use RF/slab/S3 pay zero allocation or memset for them.
- `matched_pool_verification.json` confirms the `±2 MiB` `__memset_avx2_unaligned_erms` swing is eliminated (`dev_stored_6m` spread: `71 Ir` at `t=4`, `96 Ir` at `t=10`; `LL20M` vs `LL256K` `__memset` bit-exact across all arms). Crucially, real work is **not** hidden: `cg_wd-16` `probe384k_all` still charges `+32,864 Ir` memset for its real `32 KiB` window-handoff buffer (`pipeline.rs:1211`).
- Caveat on wall-time SNR and cold-start `tail_buf`: see `MAJOR` #2.

### 4. Architectural Risk on Unseen `disjoint-v3` Corpora
- **`ehalf_late` (primary) vs `sel_late` (control) vs `ehalf`/`if1_late` (ablations)**:
  - `ehalf_late` cleanly fixes `ehalf`'s late-extinction regression on `dev_late_extinct` (`+4.91% -> -0.34% Ir/B` at `t=4`, `+4.92% -> -0.35% Ir/B` at `t=10`, `le=2, rw=0`) while preserving full `-3.2%..-11.4% Ir/B` and `-1.6%..-10.9% DLmw/B` wins at both `t=4` and `t=10`.
  - `sel_late` disables interior RF entirely when `threads > 10` (`pipeline.rs:740`), so at `t=16` it collapses to `LastOnly` (`0%` interior chain savings).
  - Key unseen-corpus risks: `L2-lit` false-trigger overhead on continuously `>= 25%`-literal dynamic streams (`dev_mixed_sd` precedent; see `MAJOR` #1), `t=10`/`t=16` wave serialization from `rw=8`-style stalls on physical 10c/16t hardware (see `NOTE` #7), and `dev_stored_6m` wall-time SNR (see `MAJOR` #2).
  - Small multi-member streams (`body_end - body <= chunk_bytes`) bypass `fused_scope` (`pipeline.rs:2410`), and `make_initial_stream_state` resets `in_flight_rf = 0` per member, so multi-member and stored-block streams are clean.

### 5. Preservation & Safety Boundaries
- `git diff --name-only bbe924e..HEAD` contains **only** `research/w6_candidate/sftok_parplay/*` (12 files) and `research/w6_candidate/src/{lib,main,pipeline,sftok_ext,sftok_parplay,tokens}.rs`.
- **Zero** modifications to `research/w6_candidate/sftok_graft/*`, `research/w6_candidate/sftok_extinct/*`, `docs/journal/2026-12-27-w6-sftok-graft.md`, `docs/journal/2026-12-29-w6-sftok-extinct.md`, `research/w6_candidate/src/{fresh_w6,swar_finder,dispatch,l2_copy,fast_tables}.rs`, root `src/`, root `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`, `research/perf_interface/`, or `lean/`.
- `#![forbid(unsafe_code)]` enforced; `grep -rn "unsafe" research/w6_candidate/src/` finds only comments/attributes (`0` `unsafe` blocks/fns).

---

## Verdict & Findings

**VERDICT: `APPROVE WITH NOTES`**

1. **`MAJOR` — Unmeasured `L2-lit` false-trigger wall overhead & missing `t=16` / `dev_mixed_sd` wall coverage** (`research/w6_candidate/src/tokens.rs:2243-2256`, `research/w6_candidate/src/pipeline.rs:747-749`, `research/w6_candidate/sftok_parplay/phase3_ehalf_late_dev.json`):
   - On `dev_mixed_sd t=4`, `ehalf_late` ran `bt_calls=13` with `late_ext=0` (`+0.18 pp Ir/B`, `-4.01% -> -3.83%`; `+0.9 pp DLmw/B`, `-5.5% -> -4.6%`), and `sel_late` ran `bt_calls=8` with `late_ext=0` (`+0.13 pp Ir/B`). On an unseen barely-compressible dynamic stream (e.g., UTF-8/base64/level-6 logs staying `>= 25%` literals with matches spanning `> 128 KiB`), `L2-lit` calls `s1_check_trailing(128 KiB)` every `64 KiB` (`2x` output scanned backward on `50%` of chunks under `ehalf_late`). Neither `dev_mixed_sd` wall time nor `t=16` was measured in Phase 3.
   - *Fix / validation action:* Include a `dev_mixed_sd`-like corpus and `t=16` in the frozen physical i9-10900K matrix; optionally consider exponential cooldown backoff (e.g., `64K -> 128K -> 256K` on consecutive failed checks) if `disjoint-v3` shows repeated `bt_calls > 0 && late_ext == 0` overhead.

2. **`MAJOR` — `none-matched` baseline dominance collapses `dev_stored_6m` wall-time SNR (and masks cold-start `tail_buf` growth)** (`research/w6_candidate/src/pipeline.rs:506-539`, `research/w6_candidate/src/main.rs:86-92`, `research/w6_candidate/sftok_parplay/PHASE3_ITER_SUMMARY.md`):
   - `preinit_matched` zero-fills `4 * cap` MiB (`24 MiB` at `t=4`, `48 MiB` at `t=10`). On `dev_stored_6m`, `none-matched` takes `12.76–14.56 ms` while actual net decode is only `3.87–5.03 ms` (`2.8–3.3x` smaller than the subtracted baseline), producing `±12–18%` wall-time noise (`ehalf_late +14.9%` at `t=4`, `+12.5%` at `t=10`; `sel -18.0%` at `t=10`) despite `±0.11% Ir/B`. Pre-zeroing `2 MiB` `tail_buf`s is fair for warm-pool multi-file streaming (where buffers are reused), but hides lazy `ensure_tail_cap` first-touch cost for single-shot cold-start CLI runs.
   - *Fix / validation action:* For physical i9-10900K wall-time runs on small/stored corpora, report warm-pool `call_us` (or `--repeat N` delta) alongside `--matched-pool` so subtraction jitter does not overwhelm the signal.

3. **`MINOR` — `in_flight_rf` accounting leak on `ContinueFront` fatal/no-progress path** (`research/w6_candidate/src/pipeline.rs:1499-1513`, `research/w6_candidate/src/pipeline.rs:2000-2014`):
   - On `Err(e)` or zero-progress in `ContinueFront`, `entry` is left at `commit_queue.front()` with `is_rf_flight == true` and `done == None` without decrementing `st.in_flight_rf`. Safe today because `st.fatal.is_some()` exits workers immediately and bypasses `pipe_all_done`.
   - *Fix:* Pop `commit_queue.front()` and decrement `st.in_flight_rf` if `entry.is_rf_flight` on those two error branches (post-freeze hygiene).

4. **`MINOR` — `late_lit_acc` resets across `ContinueFront` split boundaries (plus single-block dilution miss)** (`research/w6_candidate/src/tokens.rs:2072`, `research/w6_candidate/src/tokens.rs:2014`):
   - `late_lit_acc` is a local variable rather than a field on `TokenStream` (unlike `tok.late_ext_next_check` and `tok.pending_lit_run`), so a `32–63 KiB` literal-rich burst straddling `stop_bitpos` misses its trigger. Likewise, a single dynamic block blending e.g. `500 KiB` structured text (`20%` lit) + `32 KiB` random (`90%` lit) yields `24.2% < 25%` and skips `L2-lit`. Both are recall limitations only, never soundness bugs.
   - *Fix:* Optional post-freeze improvement: store `late_lit_acc: usize` on `TokenStream` and clear it in `TokenStream::clear()`.

5. **`MINOR` — Pre-existing unpadded `< 8`-byte input panic in `body_tokens_probe`** (`research/w6_candidate/src/tokens.rs:2567, 2574-2575`):
   - Inherited from `bbe924e`: `if pos > in_end` is `false` when `inp.len() < 8` (`in_end = 0, pos = 0`), causing `refill!()` (`inp[pos..pos + 8].try_into().unwrap()`) to panic if a public caller invokes `run_start_probe_rf_late` without `pad_input`. (`body_tokens_ringfree` correctly uses `pos >= in_end` at `tokens.rs:3289` and checked `inp.get` at `tokens.rs:3520`.)
   - *Fix:* Change `pos > in_end` to `pos >= in_end` in `body_tokens_probe` (or assert/document `IN_PAD` requirement).

6. **`MINOR` — Direct-caller invariant assumptions in `s1_check_trailing` and `backtrace_phi_inner`** (`research/w6_candidate/src/sftok_parplay.rs:296-314, 568-584, 602, 612`):
   - All invariants hold on `TokenStream`s produced by `TokenDecoder`, but direct callers passing malformed/already-finalized `TokenStream`s with nonzero `lit_run_pending` could panic on subtraction underflow. Also, `backtrace_phi_inner` walks `tok.pending_lit_run` before checking `max_back_bytes`/`max_work_steps`.

7. **`NOTE` — `dev_dyn_20ch t=10` `+8.7%` wall delta (`cv_waits=50`) is VM scheduling jitter, not `L2-lit`** (`research/w6_candidate/sftok_parplay/phase3_ehalf_late_dev.json`):
   - Both `ehalf` (`-0.9%` wall, `cv=39`) and `ehalf_late` (`+8.7%` wall, `cv=50`) recorded `bt_calls=0, late_ext=0, rf=9, rw=8` and nearly identical `Ir/B` (`-7.25%` vs `-7.22%`), with overlapping IQRs (`w6`: `[63.71, 72.17]`, `ehalf`: `[63.95, 70.29]`, `ehalf_late`: `[65.11, 71.81]`, `sel_late`: `[63.91, 71.73]`). However, `ehalf_late`'s `rw=8` serialization at `t=10`/`t=16` remains a real architectural comparison to settle on physical i9-10900K against `sel_late`.

8. **`NOTE` — `W6Pools::preinit_matched` hardcodes `W6PipeConfig::composed_cp2()` (`R192K`)** (`research/w6_candidate/src/lib.rs:233`):
   - Matches all `w6_stream_ht*` arms, but would clear and reallocate `free_tok_pool` if used with an `R384KW5Bug` ablation arm.

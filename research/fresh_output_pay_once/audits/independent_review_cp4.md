# Independent Adversarial Audit Report — CP4 (`4984b51`)

**Audited Commit:** `4984b511bff2c1a18f2403b781120aed38dcda24` (branch `research/fresh-output-pay-once`)  
**Frozen Forecast Commit:** `7f1ede6376ea1adf093b4990b42a1664fc3e9f16` (CP3)  
**Census Commit:** `2e2812dd2a05879f6ca51ebbb400a2ea6dbbb6a4` (CP2)  
**Verdict:** **`BLOCK`** (4 blockers + 7 material warnings + 4 nits; all addressed in CP5 and re-audited in `independent_review.md`).

---

## Blockers Identified at `4984b51`

1. **[BLOCKER 1 — R1 Hard Gate Unmet]:** `tests/parity_and_adversarial.rs:31-45` ran `upigz_integration_candidate::adversarial_suite::run_all()`, which tests legacy backends rather than `decode_fresh_pay_once` directly. Also `valid_high_ratio_overflow_and_spill_stitch_exact` did not assert `st.spills > 0 && st.path == "single_scope_pay_once"`.
2. **[BLOCKER 2 — RFC 1951 Precode Error Parity]:** `src/pay_once_kernels.rs:223-224` built precode tables via `build_opt_inline_rfc(..., false)` which allows a single-symbol length-1 tree; `zlib`, `miniz_oxide`, and `DirectDecoderRepaired` reject incomplete 1-symbol length-1 precode trees.
3. **[BLOCKER 3 — Multi-Member Bomb OOM & 2x Overshoot]:** `src/pay_once.rs:679-773` (`decode_shape2_option_b`) lacked a global speculative byte cap across parallel members (per-member 64 MiB cap allowed `M * 64 MiB` before verifying Member 0), and `src/pay_once_kernels.rs:1662-1676` (`decode_member_grow`) could double `out` past `max_bytes` by 2x before returning `Err("member cap exceeded")`.
4. **[BLOCKER 4 — R2 `cg_wd-16 2m_L3share` Hard Gate Miss & Fair-Sched Methodology]:** `cg_wd-16 2m_L3share` observed `27.829 MB` (`0.8851x` vs matched `--fair-sched=yes` W3 `31.442 MB`), exceeding `<= 0.85x` (`<= 25.3 MB` CP2 non-fair-sched gate).

## Material Warnings Identified at `4984b51`

1. **[WARNING 1 — Concurrency Lost Wakeups]:** `src/pay_once.rs:1354-1420` (`ContinueFront`, `ExtendPlan`, `DrainAction::None`, `StartP1`) could leave workers sleeping when `drain_commits` queued multiple `ReplayJob`s or freed multiple FP `TokenBuf`s.
2. **[WARNING 2 — `cg_binary-8` `+256k Bcm / +13.0M Ir` Finder Blowup]:** `repaired_finder::lut_find_block_nibble` scanned full `512 KiB` windows across 6 windows (`313k Bcm` vs W3 `57k Bcm`), causing `+15.6%` total `Bcm` regression even though decode/replay kernels saved `-41k Bcm`.
3. **[WARNING 3 — Minor `IN_PAD` / Past-`data_end` Reads]:** `valid_dynamic_header_any_bfinal` (`pay_once_kernels.rs:470-474`) read 8 bytes (`inp[body..body+8]`) instead of 2 bytes strictly `< data_end`; `find_chunks_repaired_after` (`pay_once.rs:1435, 1689`) received `padded` instead of `raw = &padded[..data_len]`.
4. **[WARNING 4 — `lit_run: u32` Overflow on `>4 GiB` Literal-Only Blocks]:** `body_tokens_k3` only flushed `lit_run` on matches, and `run_inner` used `saturating_add`.
5. **[WARNING 5 — Premature MT Abandonment on Back-to-Back Fake `1f 8b 08`]:** `resolve_target` (`pay_once.rs:1722`) stored `TARGET_NONE` when `find_chunks_repaired_after` returned `added == 0` with `bounded_by_candidate == true`.
6. **[WARNING 6 — `mm-bgzf-64k` Chunk-Size Mismatch]:** CP2 anchored `< 0.02` ratio at `cb = 64 KiB` (`828.9 ms`), whereas CP4 paired A/B ran `cb = 1 MiB` (`67.34 -> 3.50 ms`, `0.0508x`).
7. **[WARNING 7 — In-Process `paired` Caching & `wd-256` `munmap_bytes` Caveats]:** Document in `REPORT.md`.

## Nits Identified at `4984b51`

1. `eval_prototype.py:262` hardcoded `cg_wd-16` `out_bytes = 16_709_049` instead of actual `16_706_190`.
2. `eval_prototype.py:407-426` checked `<= hi` instead of two-sided `lo <= obs <= hi` for `in [lo, hi]` rules.
3. `CENSUS.md:51` (`binary-32`) minor rounding drift vs `data/census_w3_fresh.json`.
4. `pay_once.rs:1926-1927` stale comment (`64 KiB`/`256 KiB` vs `16 KiB`).

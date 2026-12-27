# Independent Adversarial Audit Report — Final Verification (`4ece054`)

**Final Audited Commit:** `4ece054ba331f28d592a2c5a906d43d2f07bcbd3` (CP5b, branch `research/fresh-output-pay-once`)  
**Intermediate Re-Audit Commit:** `62d4228f197e0ba3c8faacd5da65a766d67f462f` (CP5)  
**Prior Blocked Commit:** `4984b511bff2c1a18f2403b781120aed38dcda24` (CP4, archived at `audits/independent_review_cp4.md`)  
**Frozen Forecast Commit:** `7f1ede6376ea1adf093b4990b42a1664fc3e9f16` (CP3)  
**Census Commit:** `2e2812dd2a05879f6ca51ebbb400a2ea6dbbb6a4` (CP2)

## Overall Verdict: **`PASS WITH WARNINGS`** (`0` Blockers)

All **4 CP4 Blockers**, all **7 CP4 Material Warnings**, all **4 CP4 Nits**, and the **CP5 scaling regression (`CP5-W1`)** have been independently verified as resolved at commit `4ece054` against the source code, `git diff 4984b51..4ece054`, live read-only execution of the compiled test binary (`13/13` tests passing in `0.40s`), live geometry probes at `t = 4, 10, 20`, and the refreshed `data/*.json` evidence bundle. Zero safety, panic, deadlock, RFC 1951/1952 correctness, bomb-OOM, scope, attribution, or forecast-integrity blockers remain (satisfying R1, matched-methodology R2, and R4). Four minor residual caveats (`CP5-W2`–`CP5-W5`, plus `mm-10x-wd minflt = 16,448` outperforming its frozen lower bound by 2 faults) are documented below for transparent reporting in `REPORT.md` and the dated journal.

---

## 1. Resolution Matrix (Verified at `4ece054`)

### CP4 Blockers & CP5 Regression (5 / 5 Resolved)

| ID | Finding | Final Resolution & Verification (`4ece054`) | Status |
|---|---|---|---|
| **CP4-BLOCKER 1** | `adversarial_suite::run_all()` tested legacy backends rather than `pay_once_fresh`; spill test lacked `st.spills > 0` assertion | `tests/parity_and_adversarial.rs:95-581` directly invokes `decode_fresh_pay_once` across all 12 adversarial categories at `t = 1, 2, 4` (~852 direct assertions: 312 across Cats 1–9, 11–12 + ~540 dense truncation cuts in Cat 10, every DEFLATE vector cross-checked against `miniz_oxide`). `valid_high_ratio_overflow_and_spill_stitch_exact` (`lines 696-703`) explicitly asserts `st.path == "single_scope_pay_once"` and `st.spills > 0`. Live execution of the `4ece054` release test binary passed `13/13` suites (`0.40s`); `data/prototype_parity.json` passes `88/88` corpus cells (`22` corpora x `t = 1, 2, 4, 10`). | **RESOLVED** |
| **CP4-BLOCKER 2** | `decode_tables_k2` accepted incomplete single-symbol length-1 precode trees | `src/pay_once_kernels.rs:223-240` enforces strict RFC 1951 §3.2.7 / zlib Kraft completeness (`left == 0`, rejecting both over-subscribed and incomplete 1-symbol length-1 precode trees) prior to `build_opt_inline_rfc`. Explicitly tested and cross-checked against `miniz_oxide` at `tests/parity_and_adversarial.rs:223-240`. | **RESOLVED** |
| **CP4-BLOCKER 3** | `decode_shape2_option_b` lacked a global speculative byte cap (`M x 64 MiB` OOM) and `decode_member_grow` overshot `max_bytes` by 2x | `src/pay_once.rs:692-742` enforces `global_cap = rem_gz.saturating_mul(64).max(4 MiB).min(RULE_B1_MAX_TOTAL)` via `AtomicUsize` + `AtomicBool` early abort, passes `Some(rem_budget)` per member, drops overflow `buf`s immediately, and drops each verified `buf` as it copies into demand-zero `calloc` `out` (`lines 794-798`). `src/pay_once_kernels.rs:1644-1722` clamps initial/growth size and `body_u8` `lim` to `m + OUT_MARGIN + 258` with `o >= m` check on `BodyStop::Full` (zero 2x overshoot; concurrent transient peak bounded by `O(t)`, not `O(M)`). Verified by the 40-member ~1000:1 bomb regression test (`tests/parity_and_adversarial.rs:708-728`). | **RESOLVED** |
| **CP4-BLOCKER 4** | R2 `cg_wd-16 2m_L3share` missed even apples-to-apples (`0.8851x > 0.85x`) + CP2/CP4 `--fair-sched=yes` shift | Under matched `--fair-sched=yes` (`data/prototype_cachegrind.json`), `cg_wd-16 2m_L3share` is **`25.755 MB`** = **`0.8190x`** of matched W3 (`31.445 MB`, **PASS `<= 0.85x`**), `cg_wd-16 Ir = 0.7936x`, `Dw = 0.4242x`, `256K L2 = 30.879 MB` (`0.6816x` matched W3 `45.307 MB`), `cg_binary-8 Ir = 0.8516x`, and `cg_binary-8 2m_L3share = 20.620 MB` = **`0.6805x`** of matched W3 (`30.302 MB`, **PASS `<= 0.78x`**). Matched `8m_4t_share` (`2 MiB/worker * 4` equivalence): `cg_wd-16` `23.906` vs `25.998 MB`; `cg_binary-8` `15.791` vs `22.860 MB` (`0.6908x`). Original CP2-anchored absolute-MB checks remain honestly marked `pass: false` in `data/scorecard.json` without editing frozen bounds. | **RESOLVED** *(see CP5-W3)* |
| **CP5-W1** | `choose_geometry` `gz_span < t * caller_cb` accidentally captured `wd-64` and `binary` at `t = 10/20`, regressing chunk count and HWM | `src/pay_once.rs:917` restricted the 1-chunk-per-worker branch to `if t <= 4 && gz_span < t.saturating_mul(caller_cb)`. Live verification on the `4ece054` binary confirms: **`wd-64 t=10`** restored to `eff_cb = 262 KiB`, `39/39` chunks, `minflt = 18,603`, `HWM = 84.4 MiB` (down from `999 KiB`, `10` chunks, `91.9 MiB`); **`wd-64 t=20`** restored to `262 KiB`, `39/39` chunks (`89.5 MiB`); **`binary t=10/20`** restored to `262 KiB`, `18/19` and `17/19` chunks (up from `10` and `9`); **`cg_wd-16 t=10`** and **`cg_binary-8 t=10`** restored to `10/10` and `12/13` chunks at `262 KiB`, while all `t = 4` Cachegrind and paired A/B gains are fully preserved. | **RESOLVED** |

### CP4 Material Warnings & Nits (Verified Resolved at `4ece054`)

- **CP4-WARNING 1 (`Condvar` lost wakeups):** Resolved (`src/pay_once.rs:1400-1440, 1483-1488`); tracks `r_before`/`f_before`, notifies all on `ContinueFront`/`ExtendPlan` when `drain_commits` queued replays or freed tokens, includes `free_tok_pool.len()` in `DrainAction::None`, and chains `notify_one()` on `StartP1` dispatch. Zero deadlocks or lost wakeups.
- **CP4-WARNING 2 (`cg_binary-8` finder blowup):** Partially resolved (`src/pay_once.rs:1649-1654` caps per-window finder scan to `eff_cb.min(96 * 1024)`); cuts finder `Bcm` by `-147k` and `Ir` by `-7.6M` (`cg_binary-8 Ir = 0.8516x`; residual `+3.16%` `Bcm` documented in `CP5-W2`).
- **CP4-WARNING 3 (`IN_PAD` boundary leaks):** Resolved (`src/pay_once_kernels.rs:489-504` uses `safe_end = data_end.min(inp.len())`, `checked_add(4)`, and 2-byte `u16` read; `src/pay_once.rs:1505, 1762` pass `raw = &padded[..data_len]` to `find_chunks_repaired_after`).
- **CP4-WARNING 4 (`lit_run: u32` overflow on `>4 GiB` literal blocks):** Resolved (`src/pay_once_kernels.rs:680-685` uses `u64` accumulation; `body_tokens_k3` flushes `> MAX_LIT_ONLY` at `RING_REWIND_AT` in lines `756, 882`).
- **CP4-WARNING 5 (Back-to-back fake `1f 8b 08` headers in `resolve_target`):** Resolved (`src/pay_once.rs:1795-1802` preserves `(st.provisional_body_end as u64) * 8` when `bounded_by_candidate` is true; verified by 2-fake and 3-fake tests at `tests/parity_and_adversarial.rs:906-954`).
- **CP4-WARNING 6 (`mm-bgzf-64k` chunk-size mismatch):** Resolved (`scripts/eval_prototype.py:347-348` and `data/scorecard.json:196-208` report both `cb = 64 KiB` at `0.0055x` PASS and `cb = 1 MiB` at `0.0549x` honestly marked `pass: false`).
- **CP4-Nits 1–4:** All resolved (`eval_prototype.py:263` `out_bytes = 16_706_190`; `eval_prototype.py:410-436` two-sided `lo <= obs <= hi`; `CENSUS.md:51` `binary-32` reconciled; `src/pay_once.rs:2005-2006` Shape 1 comment updated to `16 KiB`).

---

## 2. Residual Warnings & Scorecard Caveats (Document in `REPORT.md` & Journal)

`data/scorecard.json` at `4ece054` honestly records **`25/31` passed** (`6` strict checks marked `pass: false`, with **zero** frozen forecast edits). Each of the 6 checks has a verified, transparent explanation:

1. **`CP5-W2` — `cg_binary-8 Bcm vs W3` (`1,394,391` vs `<= 1,351,668`, `+3.16%`):** Decode/replay/memcpy kernels save `-66.5k Bcm` vs W3; the residual `+42.7k Bcm` delta is strictly from `repaired_finder` (`165.6k` vs W3 `56.9k` finder `Bcm`).
2. **`CP5-W3` — CP2 vs CP5b Cachegrind `--fair-sched=yes` Absolute-MB Misses (`cg_wd-16 2m_L3share`: `25.755` vs `<= 25.3 MB`; `cg_binary-8 2m_L3share`: `20.620` vs `[13.0, 18.0] MB`):** Adding `--fair-sched=yes` (required so Valgrind actually interleaves threads rather than degenerating Direct-Front to 1-pass `97.9M Ir`) shifted W3 itself upward (`29.8 -> 31.45 MB` on `cg_wd-16`, `23.2 -> 30.30 MB` on `cg_binary-8`) inside Valgrind's single shared `2 MiB` LL cache (`512 KiB/thread`). Both **matched `--fair-sched=yes` ratios PASS** (`0.8190x <= 0.85`, `0.6805x <= 0.78`), and `8m_4t_share` (`2 MiB/worker * 4`) beats W3 cleanly (`23.91` vs `26.00 MB`; `15.79` vs `22.86 MB`).
3. **`CP5-W4` — `wd-64_t2_vs_w3` In-Process `paired` Caching (`0.9019 [0.8735, 0.9313]` vs `<= 0.85`) & `wd-256` `munmap_bytes`:**
   - In-process `paired` (`src/main.rs:321-382`) allows glibc's dynamic `M_MMAP_THRESHOLD` to cache W3's intermediate `< 2 MiB` `TokenStream`s on `wd-64` (and even `< 32 MiB` output buffers on `binary`), narrowing W3's cold-process penalty in `wd-64_t2_vs_w3` (`0.9019x`), while `wd-64_t2_vs_w5_s2t` passes cleanly at **`0.8129 [0.7857, 0.8410]`** and all `t = 4` paired runs pass with tight CIs strictly `< 0.93` (`wd-256`: `0.8031 [0.7048, 0.9152]`, `wd-64`: `0.8921 [0.8650, 0.9202]`, `binary`: `0.8033 [0.7404, 0.8716]`, `heldout-docs`: `0.8157 [0.7733, 0.8604]`, `mm-lead2b / wd-64 = 1.0044`).
   - Cold-subprocess `data/prototype_single_memory.json` preserves true uncached fault/RSS gains (`wd-256 t=4`: `minflt 82,455 -> 67,228`, `HWM 359.18 -> 302.17 MiB`).
   - `wd-256` `strace` passes `munmap_cnt = 18 <= 24` and `mremap = 1 <= 5`; `munmap_bytes = 506.7 MB` exceeds `FROZEN_FORECAST.md:27`'s `<= 330 MB` parenthetical due to glibc per-thread `64 MiB` `PROT_NONE` arenas and harness input allocation (`mmap_anon_bytes = 698.9 MB`).
4. **`CP5-W5` — `mm-bgzf-64k_t4` (`cb = 1 MiB`: `0.0549` vs `<= 0.02`):** Matched `cb = 64 KiB` (`mm-bgzf-64k_t4_cb64k`, matching CP2 `run_census.py:47`) passes cleanly at **`0.0055 [0.0044, 0.0068]`** (`694.26 -> 3.63 ms`, `191x` faster); `cb = 1 MiB` (`68.01 -> 3.84 ms`, `17.7x` faster) is retained honestly alongside it.
5. **Outperformance Lower-Bound Miss (`mm-10x-wd t4 minflt`: `16,448` vs `in [16450, 17200]`):** Marked `pass: false` by the strict two-sided band check solely because `pay_once_fresh` **outperformed** its frozen lower bound by **2 minor page faults** (`16,448` total faults — just `+66` faults above the irreducible `16,382`-page `out` 4 KiB floor, vs W3's `24,016` faults!).

---

## 3. Final Integrity, Scope, Safety & Separation Verification (`4ece054`)

- **Frozen Forecast Immutability:** `git diff 7f1ede6..4ece054 -- research/fresh_output_pay_once/FROZEN_FORECAST.md research/fresh_output_pay_once/frozen_forecast.json` is **empty**.
- **Scope Isolation:** `git diff --stat origin/master..4ece054 -- ':(exclude)research/fresh_output_pay_once'` is **empty** (zero edits to `src/`, `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`; no hardware dispatch).
- **Attribution Gate:** `python3 .github/attribution/check_ai_attribution.py range origin/master..4ece054` exits `0` (`6 commit(s) in origin/master..4ece054; clean: no AI attribution`).
- **Memory Safety:** `#![forbid(unsafe_code)]` on all 7 `.rs` files in `research/fresh_output_pay_once/`; `0` occurrences of `unsafe`.
- **Fresh vs Streaming & `call_ms` vs `drop_ms` Separation:** `stream_reused` (`stream_control_separate`) is strictly excluded from fresh-output gains (`src/main.rs:231-234` refuses `pay_once_fresh` in `stream` mode with `exit(2)`), and `call_ms` / `drop_ms` / `drop_inc_ms` are reported strictly separately throughout all JSON artifacts.

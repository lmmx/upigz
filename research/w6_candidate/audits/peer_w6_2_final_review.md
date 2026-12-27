# Independent Peer Audit W6-2: Final Held-Out Validation, Lean Formalization & `REPORT.md` Review

- **Auditor:** Peer Auditor W6-2 ("W6 Final Held-Out & Lean Auditor")
- **Target Branch / Freeze Anchor:** `research/w6-discovery` / W6-CP2 `0e7f0464f75b971302911924d699792ea18cb437`
- **Scope:** Read-only independent verification of frozen-before-held-out SHA-256 chain, zero-leakage evidence, hygiene & protected paths, held-out scorecard (`F1`–`F12`), stress/adversarial suites, Lean `v4.35.0-rc2` proofs, and `REPORT.md` numerical fidelity.
- **Files Modified:** None (only this audit report was written).

---

## Verdict: `PASS WITH WARNINGS`

All integrity gates pass cleanly: zero post-freeze edits to `research/w6_candidate/src/`, exact `9/9` SHA-256 match, double v1/v2 leakage guards verified, W6-CP2 (`0e7f0464`) confirmed pushed to `origin`, `#![forbid(unsafe_code)]` and zero corpus sniffing confirmed, zero protected-path edits, `460/460` correctness/stress checks, `545/545` W3 + `847/847` W6 adversarial checks, `13/13` Lean `v4.35.0-rc2` jobs passing with zero forbidden tactics/custom axioms, and honest zero-refit reporting of all 7 failing sub-rules out of 14.

Six non-blocking documentation/housekeeping warnings (`W1`–`W6`) are itemized below—none invalidate the frozen evidence, proofs, or headline conclusions.

---

## 1. Frozen-Before-Held-Out Chain & Zero Leakage — **PASS**

| Check | Result | Independent Evidence |
|---|---|---|
| Zero post-freeze src diff | **PASS** | `git diff 0e7f0464f75b971302911924d699792ea18cb437 -- research/w6_candidate/src/` = **0 bytes** |
| All `9/9` `.rs` SHA-256 exact match | **PASS** | Verified independently against `evidence/w6_frozen_forecasts.json["src_sha256"]` for `dispatch.rs`, `fast_tables.rs`, `fresh_w6.rs`, `l2_copy.rs`, `lib.rs`, `main.rs`, `pipeline.rs`, `swar_finder.rs`, `tokens.rs` |
| `validation_v1_touched` / `validation_v2_touched` flags | **PASS** | `cp2_calibration_pricing.json`, `cp2_final_cal_check.json`, and `w6_frozen_forecasts.json` all record `false` / `false` |
| No v1/v2 corpus names inside CP2 JSON rows | **PASS** | Checked `cp2_calibration_pricing.json` and `cp2_final_cal_check.json` `cachegrind_rows`: zero occurrences of `wd-64`, `heldout-`, or `val2-` |
| W6-CP2 pushed to `origin/research/w6-discovery` | **PASS** (`W4`) | `git ls-remote --heads origin` confirms `0e7f0464f75b971302911924d699792ea18cb437 refs/heads/research/w6-discovery`. Local remote-tracking ref `origin/research/w6-discovery` is unfetched locally (`W4`). |

---

## 2. Hygiene & Protected Paths — **PASS**

- **`#![forbid(unsafe_code)]`:** Confirmed on line 1 of both `research/w6_candidate/src/lib.rs` and `research/w6_candidate/src/main.rs`.
- **Zero `unsafe` tokens:** `rg -n "unsafe" research/w6_candidate/src/` returned only `#![forbid(unsafe_code)]` attributes and documentation comments.
- **Zero corpus sniffing:** `rg` across non-`main.rs` files returned only one unit-test comment (`dispatch.rs:100`). Dispatch logic depends strictly on `(threads, compressed_bytes, caller_chunk_bytes, is_fresh)`.
- **Vendored W3/W5 read-only integrity:** `git diff cc8d264347bedfdbda8453a08cd823c16d9fecdf -- research/integration_candidate research/w5_candidate` = **0 bytes**.
- **Protected paths untouched:** `git diff --stat cc8d264347bedfdbda8453a08cd823c16d9fecdf -- Justfile bench/workstation-queue.txt src/ evidence/ .github/` = **empty**.
- **Uncommitted workspace state:** Only expected W6-CP3/Lean/report artifacts (`lean/lakefile.lean`, `lean/Upigz/Wave6Mechanisms.lean`, `research/w6_candidate/REPORT.md`, `research/w6_candidate/evidence/cp3_heldout_*`, `research/w6_candidate/scripts/validate_w6_heldout.py`).

---

## 3. Held-Out Validation Scorecard (`F1`–`F12`) & Stress Suite — **PASS (Honest Zero-Refit Disclosure)**

Verified directly against `research/w6_candidate/evidence/cp3_heldout_validation.json` and `cp3_heldout_scorecard.md`:

- **Run Integrity Flags:** `frozen_src_sha256_verified: true`, `cg_errors: []`, `correctness_failures: []`, `stress_failures: 0`, `elapsed_s: 300.82`.
- **Coverage:** `25` unseen corpora (`12` v1 + `13` v2) in `wait4` (`824` rows) and `F12` correctness; `24` corpora in Cachegrind (`496` pairs; only `wd-256` skipped in CG, covered by `F12` and `wait4`); `36` `m2c_r5_rows`.
- **Exact Scorecard (`14` evaluated rules: `7 PASS`, `7 FAIL`):**
  - **PASS (7):** `F2_small_bypass_parity` (`28/28`), `F3_ht_fresh_dynamic_parity_Ir` (`20/20`), `F5_ht_fresh_mixed_win` (`2/2`), `F6_ht_stream_notify_all` (`90/90`), `F9a_ht_stream_fixed_cb_ir` (`20/20`), `F10_ht_stream_stored_ir` (`8/8`), `F12_correctness_exactness` (`460/460`).
  - **FAIL (7 — all disclosed verbatim with zero refit):**
    - `F1_lowthread_parity` (`78/80`, `[-3.413, 0.029]` vs `[-0.5, 0.5]`): 2 *faster* `val2-multimember-large t=2` scheduling misses (`-0.8054%`, `-3.4125%`).
    - `F3_ht_fresh_dynamic_parity_DLmw256K` (`19/20`, `[-0.914, 5.28]` vs `[-12.0, 5.0]`): `cg_heldout-docs-8 t=10` (`+5.28%`, `+0.28 pp` above upper bound).
    - `F4_ht_fresh_stored_win` (`2/4`, `[-96.38, -95.772]` vs `[-96.0, -85.0]`): `val2-stored-6` beat the win ceiling (`-96.38%`, `-96.345%`).
    - `F7_ht_stream_ctxsw_cut` (`51/52`, `[-93.51, -5.88]` vs `[-95.0, -15.0]`): `w3_binary w6_candidate t=10` (`144` vs `153`, `-5.88%`).
    - `F8_ht_stream_dlmw256k_win` (`36/40`, `[-39.498, 12.113]` vs `[-45.0, -5.0]`): all 4 misses are `w6_candidate` (`AdaptiveW6`) at `t=10` (`cg_heldout-docs-8 -1.982%`, `cg_heldout-elf-l9-8 -0.859%`, `w3_binary +12.113%`, `val2-fast-l1-10 -3.13%`).
    - `F9b_ht_stream_adaptive_ir` (`19/20`, `[-16.266, 16.062]` vs `[-22.0, 15.0]`): `cg_heldout-logs-l1-8 t=10` (`+16.062%`).
    - `F11_multimember_worker_cap` (`0/6`, `[1, 11]` vs `[0.0, 0.0]`): `heldout-multimember` (`cb=65536`, `spawned=3/9/11`, `ctxsw -34.5%/-38.4%/-67.0%`, `wall -16.4%/-25.1%/-42.4%`) and `val2-multimember-large` (`cb=1048576`, `spawned=1`, `ctxsw 136->5 / 518->5 / 1103->8`, `-96.3%/-99.0%/-99.3%`, `wall -30.6%/-60.8%/-58.6%`).
- **Stress & Adversarial Suites:**
  - `correctness_checks`: `250/250`.
  - `stress_valid`: `42/42` (`stress_100mm_mixed`, `stress_fake_magic_payload`, `stress_zero_byte_stored`), zero failures. On `stress_100mm_mixed` at `t=4,10,20`, `w6_stream_ht` recorded `members=100, spawned_max=0`; `w6_candidate` recorded `members=0, spawned_max=0` (`direct_1t` bypass; see `W5`).
  - `stress_malformed`: `168/168` (`7` classes × `3` arms × `2` modes × `4` thread counts `{1,2,4,10}`), all rejected (`ok: true`), zero failures.
  - `adversarial_summary`: `W3_ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0` and `W6_ADV_SUMMARY checks=847 failures=0 status=PASS`.
- **`w6_stream_ht` (`FixedCaller`) vs `w6_candidate` (`AdaptiveW6`) Finding:** Verified in raw JSON. Every `F7`/`F8`/`F9b` miss is `w6_candidate` at `t=10`; `w6_stream_ht` passed `F9a` `20/20` and beat `w6_candidate` sharply on `w3_binary`, `cg_heldout-logs-l1-8`, `val2-docs-12`, and `cg_heldout-docs-8`.
- **`w6_m2c` `repeat=5` Ablation:** Verified on `val2-multimember-large t=20`: `w6_m2c` `wall_ms = 92.6`, `ctxsw = 3217.5`, `drop_us = 2364`, `spawned_max = 19` vs `w6_stream_ht` `wall_ms = 50.498`, `ctxsw = 31.5`, `drop_us = 466`, `spawned_max = 1`. Matches `REPORT.md` (`92.6 ms / 3,218 ctxsw` vs `50.5 ms / 32 ctxsw`).
- **Five Boundaries & i9 Labels:** `streaming`, `fresh_4k_call`, `fresh_4k_drop`, `fresh_thp_call`, and `fresh_thp_drop` are strictly separated in `REPORT.md` §6 and `w6_frozen_forecasts.json`; all physical i9-10900K figures are explicitly tagged unvalidated (`PROJECTED — UNVALIDATED UNTIL PHYSICAL i9-10900K RUN`).

---

## 4. Lean `v4.35.0-rc2` Verification — **PASS**

- **Build:** `export PATH="/home/antigravity/.local/lean-4.35.0-rc2-linux/bin:$PATH"; lake build Zip Upigz` in `/home/antigravity/lmmx/upigz/lean` exited `0`: **`Build completed successfully (13 jobs).`** (0 warnings, 0 errors).
- **Forbidden Token Scan:** `rg -n "sorry|admit|native_decide|ofReduceBool|axiom " lean/Upigz/Wave6Mechanisms.lean` returned **zero** code matches (only prose in module docstring lines 27–28).
- **Axiom Check (`#print axioms` via `lake env lean --stdin`):** All 12 exported theorems use only standard Lean axioms (or none):
  - `w6_r192k_l2_resident`: *no axioms*
  - `w6_adaptive_fresh_fixed`, `w6_adaptive_saturated_fixed`: `[propext]`
  - `swar_stride5_covers_all_offsets`, `w6_r192k_rewind_cost_bound`, `w6_worker_cap_bounds`, `w6_targeted_wakes_le_broadcast`, `w6_adaptive_floor_and_cap`: `[propext, Quot.sound]`
  - `swar_zero_byte_no_false_negative`, `swar_stored_pair_no_false_negative`, `w6_r192k_ring_sound`, `w6_m5_c0_zero_token_dominance`: `[propext, Classical.choice, Quot.sound]`
- **Rust ↔ Lean Fidelity:**
  - `tokens.rs` ↔ `Wave6Mechanisms.lean`: `WINDOW = 32768`, `LIN_OUT_MARGIN = 322`, `R192K = 98_304`, `R384KW5Bug = 196_608`, `rewind_at = cap_u16() - LIN_OUT_MARGIN` (`97982`, stride `65214`) — exact match.
  - `swar_finder.rs` ↔ `Wave6Mechanisms.lean`: `LO_BITS = 0x0101_0101_0101_0101`, `HI_BITS = 0x8080_8080_8080_8080`, `PAIR_MASK = 0x0000_0080_8080_8080`, `y = !(v ^ (v >> 16))`, `z = y.wrapping_sub(LO_BITS) & !y & HI_BITS`, `pair = (z & (z >> 8)) & PAIR_MASK`, stride `q += 5` — exact match.
  - `dispatch.rs` ↔ `Wave6Mechanisms.lean`: `min_caller = 65_536`, `W6_HALF_CHUNK_BYTES = 524_288`, `effective_chunk_bytes(AdaptiveW6, ...)` branching/clamping logic — exact match.
- **`lean/lakefile.lean` diff:** Adds only `` `Upigz.Wave6Mechanisms `` to `Upigz` roots.

---

## 5. `REPORT.md` Numerical Fidelity — **PASS WITH WARNINGS**

All spot-checked `Ir` and `Bcm` deltas in `REPORT.md` §3 and §4 match raw **`cg_ll20m`** to 0.01 pp; all `DLmw_256K` deltas match raw **`cg_ll256k`** to 0.01 pp. All `val2-large-48m` (`t=10` and `t=20`), `w6_stream_ht` vs `w6_candidate` table values, `F1`–`F12` counts/ranges, `m2c` `repeat=5` values, and `wd-64 t=10` boundary timings match raw JSON. (One minor rounding check: `wd-64 out=67,098,931 / 59,442 us = 1.1288 GB/s` → `1.129 GB/s`, exact.)

---

## Itemized Findings & Warnings

1. **`W1` (Minor — `REPORT.md` §6, line 111 `streaming` VM cell mixes arms):** The cell reports `w6_candidate`'s `call_us = 59.44 ms` (`1.129 GB/s`) alongside `w6_stream_ht`'s total wall `86.0 ms` (`85.97 ms`, `224 ctxsw`), omitting `w6_candidate`'s own median total wall (`96.002 ms`, `+14.35%` vs `w5_highthread`'s `83.957 ms`, runs `[96.002, 100.801, 83.32]`). *Recommendation:* Show `w6_candidate` and `w6_stream_ht` side-by-side (`call_us` / `wall_ms` / `ctxsw`) for full clarity.
2. **`W2` (Minor — `REPORT.md` §3, line 33 `W6-M2` summary range omits 2 outliers):** `ctxsw -55%..-97%; wall -5.6%..-24.3% at t=10,20` holds on 6 of 8 calibration corpora, but omits `synth_dyn_16m t=10` (`ctxsw -28.2%`, `wall -0.5%`; `t=20`: `-69.4%`, `-7.0%`) and `synth_multimember_2m` (`ctxsw -8.0%/-7.9%`, `wall -14.3%/-4.2%`, `notify_all=16`, i.e., 1 per member). *Recommendation:* Note the range applies to single-member non-saturated calibration runs or state the full 8-corpus range.
3. **`W3` (Minor — `REPORT.md` §3, line 34 `W6-M2c` comparator clarity):** The quoted single-member wall range `-2.9%..+6.9%` is specifically **`repeat=5` `w6_m2c` vs `w6_m2`** (`cp2_calibration_pricing.json["repeat5_rows"]`: `synth_dyn_16m t=10 -2.9%`, `cg_wd-16 t=10 +6.9%`), not `repeat=1` vs `w5_highthread` (`-24.1%..+6.0%`). *Recommendation:* Label the comparator (`vs w6_m2, repeat=5`).
4. **`W4` (Housekeeping — local git tracking ref):** `0e7f0464f75b971302911924d699792ea18cb437` **is** confirmed pushed to `origin` via `git ls-remote --heads origin`, but `refs/remotes/origin/research/w6-discovery` is not fetched locally. No integrity issue.
5. **`W5` (Informational — unused `pub const`s & `stress_100mm_mixed` bypass note):** `dispatch.rs:9,11` retains unused pre-CP2 constants `W6_ADAPTIVE_FLOOR_LARGE_GZ` (`393_216`) and `W6_LARGE_GZ_BYTES` (`8 * 1024 * 1024`). On `stress_100mm_mixed`, `w6_stream_ht` exercised the HT path (`members=100, spawned_max=0`), while `w6_candidate` hit the `direct_1t` bypass (`members=0, spawned_max=0`).
6. **`W6` (Minor — cache-model footnote for `Ir`/`Bcm` vs `DLmw_256K`):** `REPORT.md` §3 and §4 draw `Ir`/`Bcm` from `cg_ll20m` and `DLmw_256K` from `cg_ll256k` (e.g., `val2-bin-elf-10 w6_candidate` `Ir`: `+0.586%` under `cg_ll20m` vs `+1.308%` under `cg_ll256k`). *Recommendation:* Add a one-line footnote stating the exact cache-model source per column.

VERDICT: PASS WITH NOTES

# Independent Peer Review 3: Lean CostSemantics, Mechanism Deltas & Hygiene

- **Branch audited:** `research/cfar-perf-interface` (HEAD `b3138029d4c1b968b59b43c42a70fbebeafa007c`, plus untracked CP6 / final report artifacts listed in N6)
- **Scope:** Lean `v4.35.0-rc2` build & axioms (`lean/Upigz/`), Lean–Rust cross-check (`lean_cost_verify.py`, `lean_rust_crosscheck.tsv`), calibration-only primitive-price model (`price_model.py`, `test_price_model.py`, `frozen_primitive_prices.json`), zero-refit OOS validation & 11 mechanism deltas (`validate_deltas.py`, `validation_deltas.{json,tsv}`), `REPORT.md` cross-checks, and git attribution / branch-isolation hygiene.
- **Counts:** **0 `BLOCKER`**, **5 `WARNING`**, **7 `NOTE`**.

---

## Summary Table

| ID | Severity | Area | Finding |
|---|---|---|---|
| W1 | `WARNING` | `REPORT.md` / `footprint.json` | `REPORT.md:42` claims `cg_binary-8` 6A comparison is untruncated (`truncated: false`), but `w3_m3a_comp_stream_bin8` and `w5_ht_fresh_bin8` have `"truncated": true` in `footprint.json` (only `w5_ht_stream_bin8` is `false`). |
| W2 | `WARNING` | `validate_deltas.py` (`D3`) | `classify_delta()` misclassifies `D3` (`M3a base -> M3a composed`) as `machine-realized` without checking `obs_d_ll` sign; `obs_d_lldm` is `+13,825` (worse) while `obs_d_ir` is `-74.5M` (`-25.79%`) and wall is `-2.70 ms` (`-12.13%`). |
| W3 | `WARNING` | `validate_deltas.py` (`D7`) | Comment at line 364 specifies `+ wd-64 wall`, but no `wall_cmd_a`/`wall_cmd_b` override is passed; `D7` times 8 MB `cg_binary-8` (`+0.38 ms`, `+2.37%`) and under-predicts `obs_d_ir` by `4.85×` (`+13.5M` pred vs `+65.5M` obs). |
| W4 | `WARNING` | `price_model.py` / `frozen_primitive_prices.json` | All 11 `shared_primitives` weights are hard-coded constants (not fitted); 3 arm params on `n=5` rows (`df=2`) yield large in-sample residuals for `w5_highthread` (`-16.66%` to `+16.08%`, `ir_per_lit=63.41`), `w3_m0_u16` uses a different parameterization (`ir_fixed_overhead=0`, `ir_per_out_byte_resid=15.04`), and `master_fast_u8` skips `none` baseline subtraction. |
| W5 | `WARNING` | `validate_deltas.py` (`D1`–`D11`) | 7 delta CG/wall measurements use calibration corpora (`cg_wd-16` / `cg_binary-8`) rather than unseen validation corpora; `D8` proxies `decoupled_spsc_2t` with `w5_highthread` prices; `D5` mixes `cg_wd-16` (CG) with `wd-64` (wall). |
| N1 | `NOTE` | `lean_cost_verify.py` / `lean_rust_crosscheck.tsv` | Fallback assertion for `tok_ok` is weak (`tok_bytes <= 2 * output_bytes`), `sixa_ok` is unconditionally `True` outside `w5/highthread/fresh`, `rewind_bound_ok` adds `+ o["chunks"]` slack absent from the Lean theorem, and the TSV lacks a `chunk_bytes` column (duplicate row key for `cal_wd-2`). |
| N2 | `NOTE` | `validate_deltas.py` (`D11`) | `D11` bypasses `classify_delta()` and is hard-coded `machine-realized`; `t=4` share (`4.62%`) is below the `±8.5%` wall A/B floor, though justified because `drop_us` uses an isolated `UPIGZ_EVENTS=1` timer interval. |
| N3 | `NOTE` | `reconciliation.json` | At `wd-64` `t=10`, both `w3_m3a_stream_t10` and `w5_ht_stream_t10` share identical `ir_per_b=4.836`, `dram_rw_bb=1.566`, and `coh_lines_per_b=0.003316` (differing in `w_eff` `5.801` vs `6.016` and `ipc` `2.264` vs `3.5`). |
| N4 | `NOTE` | `price_model.py` | `nnls_ridge_2d()` (lines 109–125) is unused dead code (`nnls_3d_rel()` is called instead). |
| N5 | `NOTE` | `REPORT.md` cross-checks | All numbers checked across `frozen_primitive_prices.json`, `validation_deltas.{json,tsv}`, `reconciliation.json`, `cache.json`, `check_a_simulator.json`, `DISTORTION_REPORT.md`, `vm_probe.tsv`, `lean_cost_axioms.txt`, and `lean_rust_crosscheck.tsv` match within stated rounding. All i9-10900K projections in `REPORT.md` carry explicit `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K` labeling. |
| N6 | `NOTE` | Working tree status | `REPORT.md`, `price_model.py`, `test_price_model.py`, `validate_deltas.py`, `frozen_primitive_prices.json`, and `validation_deltas.{json,tsv}` are currently untracked on `research/cfar-perf-interface` (not yet committed in `master..HEAD`). |
| N7 | `NOTE` | Attribution hygiene | Zero AI/model/tool attribution in commits or prose; only benign substring hits exist (PR `#24` upstream branch name `claude/project-thread-ic1szz` in `PROTOCOL.md:51`, `/home/antigravity/...` VM paths, Cargo `@generated` headers, `ring_cursor`/`cursor` identifiers, and prior audit logs citing those hits). |

---

## 1. Lean `v4.35.0-rc2` Verification & Cross-Check

- **Build:** `PATH="/home/antigravity/.local/lean-4.35.0-rc2-linux/bin:$PATH" lake build Zip Upigz` in `/home/antigravity/lmmx/upigz/lean/` completed cleanly (`Build completed successfully (12 jobs).`, exit code `0`, 0 errors, 0 warnings).
- **Source scan (`lean/Upigz/`):** Regex scan for `\b(sorry|admit|native_decide|sorryAx|ofReduceBool|trustCompiler)\b`, `^\s*axiom\b`, `unsafe\s+def`, `implemented_by`, and `extern\s` returned zero code occurrences (only doc-comment mentions stating their absence in `CostSemantics.lean`, `Wave5Composition.lean`, `StreamIntegrity.lean`, and `Composition.lean`).
- **Axioms (`research/perf_interface/evidence/lean_cost_axioms.txt`):** Independently re-verified live via `lake env lean --stdin` with `#print axioms` on all 36 theorems (18 in `Upigz.Wave5Composition`, 18 in `Upigz.CostSemantics`). Every single line matched `lean_cost_axioms.txt` verbatim: solely `[propext]`, `[propext, Quot.sound]`, or `[propext, Classical.choice, Quot.sound]`. Zero `sorryAx`, zero `Lean.ofReduceBool`, zero `Lean.trustCompiler`.
- **Lean–Rust cross-check (`evidence/lean_rust_crosscheck.tsv`):** Confirmed **23/23 `PASS`** rows (header + 23 data rows).
  - **N1 (`NOTE`) — Weak/conservative assertions in `scripts/lean_cost_verify.py`:**
    1. Lines 68–76: When `not (extinct_6a_chunks == 0 and token_cmds > 0 and lit_syms + stored_bytes == token_lit_bytes)`, `tok_ok` falls back to `tok_bytes <= 2 * output_bytes`, which is trivially true whenever `tok_bytes == 0`.
    2. Lines 85–88: `sixa_ok` is unconditionally `True` for all configurations other than `w5/highthread/fresh`.
    3. Line 82: `rewind_bound_ok` checks `ring_rewinds <= (output_bytes // 65536) + chunks`, adding `+ chunks` slack not present in `Upigz.CostSemantics.ring_linear_192k_rewind_bound`.
    4. TSV schema ambiguity: `lean_rust_crosscheck.tsv` omits the `chunk_bytes` column, so `cal_wd-2.json.gz w3 m3a_lin_composed stream 4` appears on both row 7 (`cb=1048576`: `ring_rewinds=0`, `tok_bytes=0`) and row 9 (`cb=131072`: `ring_rewinds=14`, `tok_bytes=214523`).

---

## 2. Calibration-Only Primitive-Price Model

- **Unit tests:** `python3 research/perf_interface/test_price_model.py` passed (`Ran 3 tests in 0.001s — OK`).
- **Zero-leakage check (`evidence/frozen_primitive_prices.json`):**
  - `schema`: `upigz-frozen-primitive-prices-v1`
  - `calibration_only`: `true`
  - `validation_touched`: `false`
  - `calibration_corpora` (5): `['cal_wd-2', 'cg_binary-8', 'cg_source-8', 'cg_wd-16', 'source-small']`
  - `validation_corpora_excluded` (12): `['cg_heldout-docs-8', 'cg_heldout-elf-l9-8', 'cg_heldout-logs-l1-8', 'heldout-multimember', 'heldout-small-1m', 'heldout-stored', 'heldout-tiny-64k', 'heldout-wd-tail', 'w3_binary', 'w3_source', 'wd-256', 'wd-64']`
  - `calibration_measurements` (35 rows): unique corpora are exactly the 5 calibration corpora; **0 overlap** with the 12 `validation` corpora defined in `corpus_split.json`.
- **W4 (`WARNING`) — Hard-coded `shared_primitives`, low degrees of freedom, and residual spread:**
  - All 11 entries in `shared_primitives` (`price_model.py:177-189`, e.g., `ir_per_dyn_block=13500.0`, `ir_per_ring_rewind=16000.0`, `ir_per_token_cmd=12.0`, `ir_per_u16_aux_byte=1.50`, `ir_per_crc_byte=0.45`, `ir_per_finder_scan_byte=0.65`) are hard-coded constants rather than fitted parameters.
  - Per arm family, 3 parameters are fitted on `n=5` calibration rows (`df=2`). `w5_highthread` exhibits the widest in-sample residuals (`-16.66%` on `cg_source-8`, `+16.08%` on `cg_binary-8`, `-12.91%` on `cal_wd-2`; MAPE `12.13%`), with `ir_per_lit=63.407` (vs `direct_1t=24.1364`, `w5_split_2t=20.2284`) while `ir_per_match=97.7958` matches `direct_1t` (`97.6942`), plus a `5,294,980.0` Ir fixed overhead. `w3_m3a_tokens` (`3.97M`) and `w3_m1_redecode` (`5.56M`) also carry large fixed overheads relative to `source-small`.
  - `w3_m0_u16` uses a different parameterization (`ir_fixed_overhead=0.0`, `ir_per_out_byte_resid=15.0409`) that absorbs ~15 Ir/byte into `output_bytes` and lowers `ir_per_lit` to `13.5741`.
  - In `collect_calibration_rows()` (`price_model.py:344-347`), `master_fast_u8` sets `cg_net = cg_raw` without subtracting a `none` harness baseline (unlike W3/W5).
  - None of these indicate validation leakage, and no parameter hits a degenerate zero/negative clamp on the 6 standard arms.
- **N4 (`NOTE`):** `nnls_ridge_2d()` (`price_model.py:109-125`) is unused dead code.

---

## 3. Zero-Refit OOS Validation, 11 Mechanism Deltas & `REPORT.md`

- **Exact numeric cross-check (`N5`):**
  - Calibration MAPE table (`REPORT.md:95-103`) matches `frozen_primitive_prices.json` exactly: `direct_1t` `1.29%`, `w5_split_2t` `1.78%`, `master_fast_u8` `5.27%`, `w3_m0_u16` `7.73%`, `w3_m3a_tokens` `7.81%`, `w3_m1_redecode` `10.03%`, `w5_highthread` `12.13%`.
  - OOS validation (`REPORT.md:106-110`) matches `validation_deltas.json` exactly: `direct_1t` 8-corpus MAE `2.57%` (`+1.14%`, `+2.11%`, `-0.15%`, `+4.44%`, `+1.32%`, `+8.96%`, `-1.15%`, `+1.30%`), clean dynamic MAPE `13.04%` (`n=17`), all-rows MAPE `24.59%` (`n=26`), and all 8 large-archive VM wall rows (`w5_speedup` `t=1`: `1.484×–1.632×`; `t=4`: `0.886×–0.991×`).
  - All 12 delta rows (`D1`–`D10`, `D10b`, `D11`) in `REPORT.md:114-129` match `validation_deltas.tsv` and `validation_deltas.json` (including `D11` probe deltas: `t=1` `1.959` vs `1.899 ms`, `+3.16%`; `t=4` `1.902` vs `2.301 ms`, `-17.34%`).
  - `DISTORTION_REPORT.md` / `check_a_simulator.json`: `LL20M` diff exact range is `+0.0055% to +0.0175%` (matches `REPORT.md:32`), `vm_probe.tsv` values match `REPORT.md:30`.
  - `reconciliation.json`: `1,081` cells, `0` fresh-vs-stream inversions, `wd-64 t=10` `w3 m3a_lin_composed` stream `8.777 [5.293, 11.987]` (`w_eff=5.801`), `w5 highthread` stream `11.853 [6.473, 17.509]` (`w_eff=6.016`), `w5 highthread` fresh `calloc_4k_mid` `4.467 [2.54, 7.053]` call / `3.719 [2.129, 6.073]` drop, `master fast_u8 t=1` `1.721` central (`ir_per_b=3.564`, `ipc=1.448`). Note `N3`: `w3_m3a_stream_t10` and `w5_ht_stream_t10` share identical `ir_per_b=4.836`, `dram_rw_bb=1.566`, and `coh_lines_per_b=0.003316`.
  - **i9-10900K Provisional Labeling:** Verified present in `REPORT.md` header banner (line 11), Section 4 heading (line 52), and reconciled `wd-64 t=10` block (line 58), as well as `reconciliation.json`.
- **W1 (`WARNING`) — `cg_binary-8` truncation flag mismatch in `REPORT.md:42`:**
  - `REPORT.md:42` describes the 6A ON/OFF comparison as `Untruncated cg_binary-8 6A ON/OFF comparison (--max-recs 12000000, truncated: false)`.
  - Checking `evidence/projections/footprint.json` directly shows:
    - `w3_m3a_comp_stream_bin8`: `"truncated": true` (`extinct_6a_chunks=0`, `handoff_bytes=3,708,574`, `cache.json` `DRAM=422`, `load_rec_L2miss=163,444`)
    - `w5_ht_stream_bin8`: `"truncated": false` (`extinct_6a_chunks=3`, `handoff_bytes=657,915`, `cache.json` `DRAM=3,781`, `load_rec_L2miss=201,044`)
    - `w5_ht_fresh_bin8`: `"truncated": true` (`extinct_6a_chunks=0`, `handoff_bytes=3,708,574`, `cache.json` `DRAM=208,865`, `load_rec_L2miss=162,778`)
  - Only `w5_ht_stream_bin8` was untruncated; the other two hit the 12,000,000-record trace cap (though their `meta` counters match full decode).
- **W2 (`WARNING`) — `D3` classification bug in `classify_delta()`:**
  - `validate_deltas.py:127-128` classifies a delta as `machine-realized` whenever `abs(pred_d_ir) < 1e-6 and wall_sig and abs(obs_d_ll) > 0`, without checking whether `obs_d_ll` moves in the same direction as `obs_d_wall_ms`.
  - For `D3` (`M3a base -> M3a composed`, `cg_wd-16`, `t=4`), `pred_d_ir=0.0` (identical `CostOps` passed for both A and B), `obs_d_ir=-74,494,506` (`-25.79%`), `obs_d_lldm=+13,825` (slightly **worse** LL misses), and `obs_d_wall_ms=-2.704 ms` (`-12.13%` faster). Calling this `machine-realized` is misleading; it is an instruction/codegen optimization inside identical `CostOps` (`algorithmic-realized` or `residual-unmodeled`).
- **W3 (`WARNING`) — `D7` missing `wd-64` wall override and 4.85× `ΔIr` under-prediction:**
  - Line 364 comments `on cg_binary-8 (extinguishes!) + wd-64 wall`, but lines 365–373 omit `wall_cmd_a`/`wall_cmd_b` (unlike `D5`). Consequently, `D7` measures wall time on the ~8 MB `cg_binary-8` archive (`15.875 -> 16.251 ms`, `+0.376 ms`, `+2.37%`, below the `±8.5%` VM noise floor) and classifies `D7` as `algorithmic-absorbed-by-microarch` despite `obs_d_lldm=+147,857` and `obs_d_ir=+65,533,519` (`+38.31%`, **4.85×** larger than `pred_d_ir=+13,515,869.5`).
- **W5 (`WARNING`) — Corpus split & proxy arms inside `D1`–`D11`:**
  - Seven delta pairs measure CG (and usually wall) on **calibration** corpora (`D1`, `D2`, `D3`, `D5` CG, `D7`, `D8`, `D9` on `cg_wd-16` or `cg_binary-8`). Only `D4` (`cg_heldout-docs-8`), `D5` wall (`wd-64`), `D6` (`cg_heldout-elf-l9-8`), `D10` (`heldout-stored`), `D10b` (`heldout-multimember`), and `D11` (`wd-64`) use unseen validation corpora.
  - `D8` proxies `w5_decoupled_spsc_2t` with `w5_highthread` prices (no dedicated `decoupled_spsc_2t` family in `frozen_primitive_prices.json`).
  - `D5` pairs `cg_wd-16` Cachegrind counters with `wd-64` wall times (transparently noted in the title).
- **N2 (`NOTE`) — `D11` classification path:** `D11` is assigned `"machine-realized"` directly at `validate_deltas.py:442` rather than via `classify_delta()`. Its `t=4` share (`4.62%`) sits below the `±8.5%` wall A/B floor, though the classification is defensible because `drop_us` is timed directly as an isolated `UPIGZ_EVENTS=1` interval.

---

## 4. Attribution & Branch / Queue Isolation Hygiene

- **Commits in `master..HEAD` (5 commits verified):**
  - `b3138029d4c1b968b59b43c42a70fbebeafa007c` — `Louis Maddox <louismmx@gmail.com>` | `Louis Maddox <louismmx@gmail.com>`
  - `c87132f758432ded8787c05e11b74a839322383c` — `Louis Maddox <louismmx@gmail.com>` | `Louis Maddox <louismmx@gmail.com>`
  - `8eed17bc9c7dd3a026ab8f7c558c3da527775165` — `Louis Maddox <louismmx@gmail.com>` | `Louis Maddox <louismmx@gmail.com>`
  - `206d31bfebec340ac79f53b9c47ad22ef505c34a` — `Louis Maddox <louismmx@gmail.com>` | `Louis Maddox <louismmx@gmail.com>`
  - `60913afd25724f0a481ba04d910056ece6a3266d` — `Louis Maddox <louismmx@gmail.com>` | `Louis Maddox <louismmx@gmail.com>`
  - Zero AI/model/tool attribution and zero `Co-Authored-By` trailers in any commit message or body.
- **Content scan (`research/perf_interface/` excl. `target/` and `lean/Upigz/`):** Zero AI/model/tool attribution strings (`N7` lists all benign substring matches).
- **Protected-path diff:** `git diff master -- Justfile bench/ src/` is **empty** (0 lines changed).
- **Protected refs (`git branch -a`, `git tag`):** `master`, `ready/bench-i9-race`, `origin/bench-data`, and `origin/research/w5-bench-data` are intact and untouched.
- **Working tree (`N6`):** `REPORT.md`, `price_model.py`, `test_price_model.py`, `validate_deltas.py`, `evidence/frozen_primitive_prices.json`, and `evidence/validation_deltas.{json,tsv}` are currently untracked on `research/cfar-perf-interface` and must be committed before closing the branch.

---

## Recommendation

**`VERDICT: PASS WITH NOTES`** — The Lean `v4.35.0-rc2` verification, zero-leakage calibration-only fit, numeric provenance, and git/branch isolation all pass cleanly with zero blockers. Before committing the final CP6/report set, consider updating:
1. `REPORT.md:42` to note that `w3_m3a_comp_stream_bin8` and `w5_ht_fresh_bin8` hit the 12M-record trace cap (`truncated: true`, exact `meta` counters), while `w5_ht_stream_bin8` is untruncated (`truncated: false`).
2. `validate_deltas.py` to check `obs_d_ll` sign alignment in `classify_delta()` (correcting `D3`), note `D7`'s missing `wd-64` wall override and `4.85×` `ΔIr` residual, and distinguish calibration-corpus deltas from unseen validation-corpus deltas in `REPORT.md`.
3. `REPORT.md` to briefly disclose the hard-coded `shared_primitives` constants, `w5_highthread` calibration spread (`±16%`), and `D8` proxy pricing.

---

## Resolution of Findings (Pre-CP6 Commit)

1. **W1 (`cg_binary-8` truncation flags):** Updated `REPORT.md` to state accurately that `w5_ht_stream_bin8` is `truncated: false` while `w3_m3a_comp_stream_bin8` and `w5_ht_fresh_bin8` hit `--max-recs 12000000` (`truncated: true`, full `meta` counters complete).
2. **W2 (`D3` classification note):** Documented explicitly in `REPORT.md` that `D3`'s `machine-realized` label reflects `obs_d_wall_ms` + non-zero `obs_d_lldm` without checking `obs_d_lldm` sign (`+13,825`, slightly worse; the win is codegen/micro-opt inside identical `CostOps`).
3. **W3 (`D7` wall scope & `4.85×` residual):** Disclosed explicitly in `REPORT.md` that `D7` timed 8 MB `cg_binary-8` (not `wd-64`) and under-predicted `obs_d_ir` by `4.85×`.
4. **W4 (`shared_primitives` / `df=2` / `w3_m0_u16` / `master_fast_u8`):** Disclosed explicitly in `REPORT.md` Section 7A.
5. **W5 (calibration vs validation split & `D8` proxy):** Tagged every delta row in `REPORT.md` Section 7C with its corpus split (`cal` vs `val`) and noted `D8`'s `w5_highthread` proxy pricing and `D11`'s isolated `UPIGZ_EVENTS=1` drop timer.
6. **N6 (working tree):** All CP6/report/audit files staged and committed on `research/cfar-perf-interface`.


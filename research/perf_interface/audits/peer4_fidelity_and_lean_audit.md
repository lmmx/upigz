# Peer 4 Audit — Fidelity & Lean–Rust Cross-Check (CP7)

**Scope:** Read-only independent audit of CP7 in `/home/antigravity/lmmx/upigz/research/perf_interface/` against reference worktrees (`master` `7e092a6e`, `w3` `ca4c8a7c`, `w5` `cc8d2643`).  
**Date:** 2026-12-27

## Verdict

**`PASS WITH WARNINGS`**

All core Check A/B/C fidelity gates, zero-truncation guarantees, reference-dispatch semantics (`cc8d2643`), native multi-member DAG barriers, unit tests, and repository scope constraints pass independent verification. Five warnings are documented below — most notably (W1) four always-zero `suffix_*` fields making `thm_6a_direct_after_death` tautological in `lean_cost_verify.py` (even though the underlying post-extinction branches in `decoder.rs` genuinely bypass token/marker/replay work) and (W2) a `+322`-entry (`65536` vs `65214`) `R192K` ring-stride mismatch between `decoder.rs` and W3 M3a / W5 lowthread source.

## Blockers

None.

## Warnings

- **W1 (High) — Tautological `thm_6a_direct_after_death` instrumentation:**
  In `distillate/src/decoder.rs:151-154`, `ChunkRecord` defines `suffix_token_cmds`, `suffix_token_lit_bytes`, `suffix_marker_substs`, and `suffix_replay_copies`, but none of those four fields are ever assigned or incremented anywhere in `decoder.rs` (confirmed via `rg`). Consequently, `scripts/lean_cost_verify.py:134-142` checks four fields that are always `0` by `Default::default()`. The actual post-extinction branches (`decoder.rs:1427-1439`, `1526-1530`, `1608-1620`, `1690`) do bypass token, marker, and replay emission — so the distillate semantics are sound — but the Python assertion is not mutation-sensitive. Snapshot deltas at `finish_6a_extinction` (or increment dedicated post-extinction counters) to close this gap.
- **W2 (Medium) — `R192K` ring stride `65536` vs `65214` for W3 M3a & W5 lowthread:**
  W5 high-thread matches `cc8d2643` exactly (`196_608 - 322 = 196_286`, `buf_bytes = 393_216`, stride `163_518`). However, both `ref-w3/research/integration_candidate/src/m3a/tokens.rs:11,35,40` and `ref-w5-cc8d/research/w5_candidate/src/lowthread/tokens_6a.rs:19,42,47` compute `rewind_at = WINDOW + 64 * 1024 - LIN_OUT_MARGIN` (`97_982`, stride **`65_214`**, with `LIN_OUT_MARGIN = 322`), which matches `DISTORTION_REPORT.md:65`. By contrast, `distillate/src/decoder.rs:18-19,1086-1091` omits `- 322` (`R192K_CAP = 98_304`), yielding stride **`65_536`** (+0.49% per rewind), and `lean_rust_crosscheck.tsv` records `ring_stride_max = 65536` on all W3 M3a and W5 `split_direct_2t` rows. On `binary.tar.gz` (`w3/m3a_lin_composed`, stream, `t=4`, `cb=1048576`), this shifts rewind count from `264` (at `65214`) to `262` (at `65536`). Also note `decoder.rs:19` sets `LIN_OUT_MARGIN = 512` (vs real `322`) and `decoder.rs:1312` sizes `ring_u16` to `ring_rewind_at + LIN_OUT_MARGIN + WINDOW`. Note that `lean/Upigz/CostSemantics.lean:281-285` (`ring_linear_192k_rewind_bound`) likewise instantiates `rewindAt = 98304` / stride `65536`.
- **W3 (Low) — Honest remaining Check B structural gaps:**
  - Compiled Lackey `line_acc` is **2.54×–8.26×** semantic `dstl 1` (matches `DISTORTION_REPORT.md:70`'s "2.5×–8.3×").
  - Semantic W3 M3a and `master fast_u8` over-count total DRAM lines by **`+5.82%` to `+7.14%`** (down from CP2's `-32.51%` to `-49.28%` deficit).
  - On W3 M3a, `sem_i9.load_L3miss` trails `lk_i9.load_L3miss` by ~38% (`3,731` vs `6,024` on `src_small`; `4,318` vs `6,936` on `cal_wd2`), whereas `w5_ht_stream_t1_cal_wd2` matches within `+2.0%` (`4,545` vs `4,454`).
- **W4 (Low) — `heldout-multimember.gz` coordinator overlap & `N/A` exclusions:**
  - `heldout-multimember.gz` peaks at `mean_active_workers = 1.0288` (`w3_m3a_lin_composed_streaming_reused_t1`, `peak_active_workers = 2`) because `extra_coordinator = 1` overlaps `Window`/`CrcCommit` on the coordinator thread with `Pass1`/`Pass2` on the worker within each member (still `<= 1.05`).
  - On `cg_binary-8.tar.gz` and `binary.tar.gz`, `w5_candidate` stream has `thm_token_m3a_vs_m0 = N/A` because every speculative chunk extinguished via 6A (`extinct_6a_chunks = 4` and `5`); `lean_cost_verify.py` properly excludes `N/A` from pass counts.
- **W5 (Low) — Historical entry retained in manifest & workspace paths:**
  - `evidence/binaries_manifest.json` retains `w5_candidate` (`96a08150`) alongside `w5_candidate_cc8d` and `traced_w5_cc8d` (`cc8d2643`), clearly labelled as historical pre-closure baseline. All 6 entries match disk SHA-256 and byte size.
  - Local absolute paths (`/home/antigravity/...`) appear in `binaries_manifest.json` and `scripts/lean_cost_verify.py:17`; these are filesystem paths, not attribution.

## Detailed Findings

### 1. Check A/B/C Fidelity & Zero Truncation

- **W5 commit:** `check_a_simulator.json` (`check-a-simulator-v2`) and `check_b_semantic_vs_lackey.json` (`check-b-semantic-vs-lackey-v2`) both record `"w5_commit": "cc8d2643"`.
- **Check A (`check_a_simulator.json`, 7/7 PASS):**
  - `|ir_diff_pct|` max = **0.0360%** (range `+0.0069%` to `+0.0360%`; bar ±0.5%).
  - `|d1_diff_pct|` max = **0.1427%** (range `-0.1427%` to `+0.0870%`; bar ±1.5%).
  - `|ll_256k_diff_pct|` max = **2.6806%** (range `-2.6806%` to `-0.0445%`; bar ±3.0%).
  - `|ll_20m_diff_pct|` max = **0.0638%** (range `+0.0055%` to `+0.0638%`).
  - Independent arithmetic recomputation from raw counts matched every reported percentage in `check_a_simulator.json` to `< 0.01%`.
- **Check B (`check_b_semantic_vs_lackey.json`, 7/7 `truncated: false`, `lackey_stage_isolated: true`):**
  - Exact `chunk_bytes` recorded on every row (`1,048,576` on the first 5 rows; `131,072` on `w3_m3a_stream_t1_cal_wd2` and `w5_ht_stream_t1_cal_wd2`).
  - Residuals vs isolated Lackey DRAM lines:
    - `master_fast_u8_src_small`: **`+5.90%`** (CP2 from `git show HEAD`: `-47.38%`)
    - `w3_m3a_stream_t1_src_small`: **`+7.14%`** (CP2: `-49.28%`)
    - `w3_fast_bce_direct_stream_src_small`: **`-1.88%`**
    - `w5_direct_1t_stream_src_small`: **`-2.85%`** (CP2: `-2.90%`)
    - `w5_direct_1t_stream_cal_wd2`: **`-2.63%`** (CP2: `-2.68%`)
    - `w3_m3a_stream_t1_cal_wd2`: **`+5.82%`** (CP2: `-32.51%`)
    - `w5_ht_stream_t1_cal_wd2`: **`-1.64%`**
  - Max `|line_diff_pct|` = **`7.14%`** (down from 15–50% in CP2).
  - Line-access ratio `lk_line_acc / sem_line_acc` = **2.54× to 8.26×** (see W3).
- **Check C (`check_c_distortion.json`, `check-c-distortion-v1`):**
  - Cachegrind (8 rows): max `|ir_delta_pct|` = **0.6448%**, max `|d1_delta_pct|` = **0.1440%**, max `|ll_delta_pct|` = **0.5202%**. W5 streaming rows are `≤0.0012% Ir`. Arithmetic recomputation matched all 8 rows to `< 0.01%`.
  - Wall-clock A/B (6 rows): `ratio_traced_over_uninst` = **0.9946× to 1.0325×**.
- **Zero truncation across projector JSONs:**
  Recursive scan of all 8 files in `evidence/projections/` found **`truncated_true = 0`** everywhere:
  - `footprint.json`: 29 `truncated: false`, 0 `true`
  - `cache.json`: 29 `truncated: false`, 0 `true`
  - `latency.json`: 29 `truncated: false`, 0 `true`
  - `combine.json`: 7 `truncated: false`, 0 `true`
  - `compute.json`: 7 `truncated: false`, 0 `true`
  - `core.json`, `critpath.json`, `active_workers_vm.json`: 0 `truncated: true`

### 2. Distillate Semantics (`distillate/src/decoder.rs`)

- **`select_w5_path()` (`decoder.rs:306-325`):**
  Matches `ref-w5-cc8d/research/w5_candidate/src/lib.rs:174-190` (`select_path`) and `lib.rs:354-387` (`decode_fresh_w5_candidate`) exactly:
  - `t == 1` → `direct_1t` (`selected`)
  - `t == 2`, `compressed_bytes < 1 MiB` → `direct_1t_bypass_b2` (`selected`), else `split_direct_2t` (`selected`)
  - `t >= 3`, `compressed_bytes < 2 * chunk_bytes` → `direct_1t_bypass_2cb` (`selected`)
  - `t >= 3`, `is_fresh == true` → `highthread_retained_w3_fresh` (`w3/m3a_lin_composed`, `selected`)
  - `t >= 3`, `is_fresh == false` → `highthread` (`w5/highthread`, `selected`)
  - Explicit `Arm::W5HighThread` with `is_fresh == true` is labelled `dispatch_role = "ablation"` (`decoder.rs:1001-1004`), matching `lib.rs:376`.
- **`RewindSize::R192K` geometry:**
  - W5 HT (`decoder.rs:1084-1096`): `196_608 - 322 = 196_286`, `buf_bytes = 393_216` (384 KiB), stride `163_518` — exact match to `ref-w5-cc8d/research/w5_candidate/src/highthread/tokens.rs:34-41`.
  - W3 M3a & W5 lowthread (`decoder.rs:18,1086-1091`): uses `98_304` (stride `65_536`) instead of `97_982` (stride `65_214`) — see W2.
- **`repaired_finder` (`decoder.rs:791-894`):**
  Mirrors `ref-w5-cc8d/research/w5_candidate/src/repairs/repaired_finder.rs:88-96,465-560` with `dyn_budget_bytes = 16_384`, `stored_probe_bytes = 65_544`, byte-aligned SWAR `u32` `LEN ^ NLEN == 0xffff` check, `valid_stored_chain(..., 2)`, and full fallback dynamic scan when no stored chain hits.
- **`master` 2× `out.resize` (`decoder.rs:1178-1181,1341-1356,1411,1499`):**
  Mirrors `ref-master/src/main.rs:531` (`want_len + (1 << 17)`) and `ref-master/src/fast.rs:593-594,601-602` (`out.resize((out.len() * 2).max(o + need + SLACK))`).
- **`always_token_pipeline()` (`decoder.rs:284-293`):**
  Includes `M3aBase`, `M3aComposed`, `M1Lin`, `W5HighThread`, and `W5HighThreadBarrier`. Confirmed against `ref-w3/research/integration_candidate/src/m3a/pipeline.rs:164-188,369-386` (runs `TokenDecoder` + `RingLinear` even when `threads == 1 || n == 1`) and `ref-w5-cc8d/research/w5_candidate/src/lib.rs:422` (`DIRECT_C0 = false`).
- **`master par_m0` structural rejections (`decoder.rs:1073-1080,1921-1923`):**
  Matches `ref-master/src/par.rs:185,196` (rejects streams `< 32 KiB`, chunks `< 32 KiB`, and multi-member gzip). Both `< 32 KiB` and multi-member rejections were confirmed live (exit code 1).

### 3. Native Multi-Member Barriers (`projectors/src/critpath.rs`)

- **12th `dag 1` column `member_id`:** `critpath.rs:156-165,178` parses optional 12th field `member_id` (defaults to `0`); `decoder.rs:1991-2006` emits all 12 columns (verified on live `heldout-multimember.gz` DAG output: `cols=12`).
- **Sequential `CrcCommit` barrier across members:** `critpath.rs:483-487` gates chunk `k`'s `Finder` on chunk `k-1`'s `CrcCommit` whenever `member_id` changes, and `critpath.rs:569-573` maintains ordered `CrcCommit` chain across all chunks.
- **Member-scoped `FinderMode::Barrier`:** `critpath.rs:463-474,490-502` groups finder IDs by `member_id` so `Pass1` waits only on finders within the same member (plus prior member's `CrcCommit`).
- **Unit tests:** `cargo test --manifest-path research/perf_interface/projectors/Cargo.toml --offline` → **12 passed, 0 failed**, including `critpath::tests::multimember_serializes_across_members` (`critpath.rs:924-938`).
- **`critpath.json` held-out checks:**
  - `heldout-multimember.gz` (74 configs, 782,569 B compressed): max `mean_active_workers = 1.0288` (`<= 1.05`; see W4). `w5_candidate` resolves to `direct_1t` because `782,569 < 2 * 1,048,576`.
  - `heldout-stored.gz` (98 configs, 4,194,652 B compressed): `w3_m3a_lin_composed_streaming_reused_t4` = **`1.0`** (`n_chunks = 1`), `w5_w5_candidate_streaming_reused_t4` = **`3.3964`** (`n_chunks = 5`).

### 4. Strict Lean–Rust Cross-Check (`scripts/lean_cost_verify.py` & `evidence/lean_rust_crosscheck.tsv`)

- **Structure:** 23 columns (including `chunk_bytes`), **34 data rows**, `row_status = {'PASS': 34}`, `exact_verified = {'True': 34}`, 0 `FAIL`.
- **Dispatch role coverage:** `selected: 18`, `control: 11`, `ablation: 5` (all 5 `highthread` fresh rows marked `ablation`, all `w5_candidate` fresh `t=4` rows resolved to `w3/m3a_lin_composed` with `dispatch_role = selected`, except `heldout-multimember.gz` which bypasses to `w5/direct_1t`).
- **Per-theorem `PASS` / `FAIL` / `N/A` breakdown (no `N/A` counted as `PASS`):**
  - `thm_output_conservation`: 34 `PASS`, 0 `N/A`, 0 `FAIL`
  - `thm_crc_eq`: 34 `PASS`, 0 `N/A`, 0 `FAIL`
  - `thm_token_m3a_vs_m0`: 22 `PASS`, 12 `N/A`, 0 `FAIL`
  - `thm_ring_rewind_bound`: 25 `PASS`, 9 `N/A`, 0 `FAIL` (zero slack against emitted `c["ring_stride"]`; note W2 regarding `65536` vs `65214`)
  - `thm_6a_direct_after_death`: 7 `PASS`, 27 `N/A`, 0 `FAIL` (**see W1** — `suffix_*` fields are always 0 by default)
  - `chk_6a_gated_off_fresh`: 5 `PASS`, 29 `N/A`, 0 `FAIL` (checks `extinct_6a_chunks == 0` strictly on the 5 `w5/highthread` fresh ablation rows)
  - `thm_pages_4k`: 34 `PASS`, 0 `N/A`, 0 `FAIL`
- **No unconditional `True` or vacuous fallbacks** in `lean_cost_verify.py` control flow (`tri()` returns `N/A` for `None`, `PASS`/`FAIL` for `bool`), except the always-zero `suffix_*` struct fields noted in W1.

### 5. Attribution & Scope Hygiene

- `git diff --stat -- Justfile bench/workstation-queue.txt src/` is empty (exit 0); `git status --short` shows modifications/additions strictly inside `research/perf_interface/`.
- Worktree HEADs verified directly on disk:
  - `/home/antigravity/wt/ref-master`: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`
  - `/home/antigravity/wt/ref-w3`: `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`
  - `/home/antigravity/wt/ref-w5`: `96a08150cda708c32002a90ea0023eeb57172a30`
  - `/home/antigravity/wt/ref-w5-cc8d`: `cc8d264347bedfdbda8453a08cd823c16d9fecdf`
  - `/home/antigravity/wt/traced-w5-cc8d`: `cc8d264347bedfdbda8453a08cd823c16d9fecdf`
- `evidence/binaries_manifest.json` (`upigz-binaries-manifest-v2`) records `cc8d2643` for both `w5_candidate_cc8d` and `traced_w5_cc8d`; all 6 binary entries match exact disk SHA-256 and size.
- Zero AI/model/tool attribution found in `DISTORTION_REPORT.md`, `binaries_manifest.json`, `lean_rust_crosscheck.tsv`, `lean_cost_verify.py`, `decoder.rs`, or `critpath.rs` (only standard `/home/antigravity/...` paths; see W5).

## Verified Spot-Checks

1. **Arithmetic check on `check_a_simulator.json`, `check_b_semantic_vs_lackey.json`, `check_c_distortion.json`:** Passed (`<0.01%` / `<0.02%` rounding tolerance across all rows).
2. **CP2 comparison (`git show HEAD:research/perf_interface/evidence/validation/check_b_semantic_vs_lackey.json`):** Confirmed CP2 diffs `-47.38%`, `-49.28%`, `-2.90%`, `-2.68%`, `-32.51%`.
3. **Recursive `truncated: true` scan across all 8 `evidence/projections/*.json`:** 0 occurrences of `truncated: true`.
4. **Live `upigz_distillate record` spot-checks (read-only, temp DAG):**
   - `cal_wd-2.json.gz w5/w5_candidate fresh t=4 cb=131072` → `w3/m3a_lin_composed`, `role=selected`, `rewinds=29` (at `65214`: `29`), `strides=[65536]`, `exact=True`.
   - `cal_wd-2.json.gz w5/highthread fresh t=4 cb=131072` → `w5/highthread`, `role=ablation`, `rewinds=11`, `strides=[163518]`, `extinct=0`, `exact=True`.
   - `cal_wd-2.json.gz w5/w5_candidate stream t=4 cb=131072` → `w5/highthread`, `role=selected`, `rewinds=5`, `strides=[163518]`, `extinct=1`, `exact=True`.
   - `heldout-multimember.gz w5/w5_candidate stream t=4 cb=1048576` → `w5/direct_1t`, `role=selected`, `cols=12`, `exact=True`.
   - `heldout-stored.gz w5/w5_candidate stream t=4 cb=1048576` → `w5/highthread`, `role=selected`, `rewinds=0`, `strides=[163518]`, `extinct=4`, `exact=True`.
   - `binary.tar.gz w3/m3a_lin_composed stream t=4 cb=1048576` → `w3/m3a_lin_composed`, `role=control`, `rewinds=262` (at `65214`: **`264`**), `strides=[65536]`, `exact=True`.
   - Synthetic `<32 KiB` & multi-member `master par_m0` → both exit 1 with explicit structural-limit errors.
5. **`cargo test --manifest-path research/perf_interface/projectors/Cargo.toml --offline`:** 12 passed, 0 failed.
6. **Manifest SHA-256 verification:** All 6 binaries in `evidence/binaries_manifest.json` matched disk SHA-256 and byte size.

## Post-Audit Addendum (W1 & W2 Resolved)

- **W1 resolved (`distillate/src/decoder.rs`):** `suffix_token_cmds` and `suffix_token_lit_bytes` now snapshot pre-6A counts at all 3 `finish_6a_extinction()` sites and compute post-6A deltas at Pass 1 end; `suffix_marker_substs` and `suffix_replay_copies` now increment during Pass 2 whenever `ch.extinct_6a` and output position `>= ch.emitted_before_6a`.
- **W2 resolved (`distillate/src/decoder.rs`):** `LIN_OUT_MARGIN` updated to `322` and non-W5-HT `ring_rewind_at` updated to `R192K_CAP - 322` so W3 M3a & W5 lowthread emit exact `ring_stride = 65214` (W5 HT retains `163518`). Rebuilt release with 0 warnings; `lean_cost_verify.py` re-verified **34/34 rows, 0 FAIL** (`thm_ring_rewind_bound` 25/25, `thm_6a_direct_after_death` 7/7).

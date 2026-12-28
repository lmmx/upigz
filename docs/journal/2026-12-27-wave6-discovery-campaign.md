# Wave 6 Discovery Campaign: Mechanism Pricing, Zero-Refit Held-Out Validation, and Lean Reconciliation

## Scope & Provenance

- Campaign branch: `research/w6-discovery` (no production merge, no changes to active W3 qualification, `Justfile`, `bench/workstation-queue.txt`, `src/`, `evidence/`, or `.github/`).
- Anchors: prior CFAR checkpoint `6b02c4e`, vendored read-only W5 closure `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`git diff cc8d2643 -- research/integration_candidate research/w5_candidate` = 0 bytes), overnight physical W3 i9-10900K receipt `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` (residual diagnosis only, zero refit), W6-CP1 `25dc5378`, W6-CP1b `885db166`, frozen pre-held-out lock **W6-CP2 `0e7f0464f75b971302911924d699792ea18cb437`**, and final held-out/Lean/audit checkpoint **W6-CP3 `08209bd1478342d597150a85cb1ff57b4b100088`**.
- Build hygiene: `#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, zero `unsafe`, zero PGO, zero corpus sniffing, zero compiler warnings in `upigz_w6_candidate`.
- Zero-leakage lock: `cp2_calibration_pricing.json`, `cp2_final_cal_check.json`, and `w6_frozen_forecasts.json` all record `validation_v1_touched: false` and `validation_v2_touched: false`, and W6-CP2 (`0e7f0464`) was pushed to `origin/research/w6-discovery` before touching any v1 or v2 validation file. `git diff 0e7f0464 -- research/w6_candidate/src/` is 0 bytes (`9/9 .rs` SHA-256 exact match).

## Evidence & Findings

- **Priced & kept mechanisms (Peer W6-1, `audits/peer_w6_1_mechanism_pricing.md`):**
  - `W6-M1` (exact L2-resident `R192K` ring, `98,304 u16 = 196,608 B`, 64 KiB headroom inside 256 KiB L2 vs W5's accidental `393,216 B`, plus `copy_long_ge32_u8_l2`): `cg_wd-16 t=4/10` `DLmw_256K -24.43% / -23.00%` (`Ir +3.01% / +3.14%`), `synth_dyn_16m t=10` `-27.65%`, `cg_binary-8 t=4` `Ir -1.17%`.
  - `W6-M2` (split worker/writer CVs, targeted `notify_one()`, worker cap, fused single scope per member, multi-member `first_end` cap): `notify_all` `10–11 -> 1` per single member (`16` on 16-member `synth_multimember_2m`), single-member `ctxsw -55%..-97%` and `wall -5.6%..-24.3%` at `t=10,20` (`synth_dyn_16m t=10`: `-28.2%` ctxsw, `-0.5%` wall).
  - `W6-M4(b0)` (5-byte/`u64` SWAR stored-block detector, `dyn_budget_bytes = 0`, + parallel member-header scan): `synth_stored_3m t=4` `-19.24% Ir`, `-68.52% Bcm` vs `w5_highthread` (`+0.81% Ir` on `cg_wd-16`).
  - `W6-M5` (zero-copy `DirectDecoder` Chunk 0 on calling thread, no `tail_buf`): `cg_wd-16 t=4/10` `Ir -8.33% / -8.07%`, `DLmw_256K -11.99% / -11.46%`; `cg_binary-8 t=4` `Ir -8.37%`, `DLmw_256K -11.56%`; `synth_multimember_2m` `Ir -24.57%`, `DLmw_256K -31.51%`.
- **Rejected / ablation-only mechanisms:**
  - `W6-M3b` (`FixedQuarter256k`): **REJECT** (`+115.44% Ir` / `+307.55% Bcm` on `synth_stored_3m`, `+48.49% Ir` on `cg_binary-8`).
  - `W6-M3a` (`AdaptiveW6`): **REJECT** on `fresh` (`+14.2%/+10.2%` wall); adjusted on `stream` before freeze (`floor = 512 KiB`, only if `n_caller < t`).
  - `W6-M6a` (`l2_affinity`), `W6-M6b` (fresh LPT, `+2.14%..+4.48% Ir`), `W6-M7` (fresh flat-window, `+2.01%..+4.63% Ir`): **REJECT**.
  - `W6-M2c` (persistent epoch worker pool): **ABLATION ONLY** (neutral `-2.9%..+6.9%` vs `w6_m2` on single-member `repeat=5`; on held-out `repeat=5` `val2-multimember-large t=20`, strictly worse than `w6_stream_ht` at `92.6 ms` / `3,217.5 ctxsw` vs `50.5 ms` / `31.5 ctxsw` because persistent epochs defeat per-member worker capping).
- **Zero-refit held-out scorecard (`F1`–`F12`, all 12 v1 + 13 v2 unseen corpora; `496/496` Cachegrind pairs at `--LL=262144,8,64` and `--LL=20971520,20,64`, `0` errors; `wd-256` skipped CG only and covered by correctness + `wait4`; `Ir`/`Bcm` from `cg_ll20m`, `DLmw_256K` from `cg_ll256k`):**
  - **7 PASS:** `F2_small_bypass_parity` (`28/28`, `[0.0, 0.028]%`), `F3_ht_fresh_dynamic_parity_Ir` (`20/20`, `[1.319, 2.19]%`), `F5_ht_fresh_mixed_win` (`2/2`, `[-82.878, -82.846]%`), `F6_ht_stream_notify_all` (`90/90`, exact `1`), `F9a_ht_stream_fixed_cb_ir` (`20/20`, `[-16.271, 4.218]%`), `F10_ht_stream_stored_ir` (`8/8`, `[-32.83, -19.387]%`), `F12_correctness_exactness` (`460/460`: `250/250` `zcat` SHA-256 + `42/42` valid stress incl. `stress_100mm_mixed` where non-bypassed `w6_stream_ht` hit `members=100, spawned_max=0` + `168/168` malformed rejections; plus `545/545` W3 and `847/847` W6 adversarial).
  - **7 FAIL (reported verbatim, zero refit):**
    - `F1_lowthread_parity` (`78/80`, `[-3.413, 0.029]%`): both misses are lower `Ir` on `val2-multimember-large t=2` from 2-thread scheduling nondeterminism inside retained `w5_split_direct_2t`.
    - `F3_ht_fresh_dynamic_parity_DLmw256K` (`19/20`, `[-0.914, 5.28]%`): single `+0.28 pp` miss (`cg_heldout-docs-8 t=10`).
    - `F4_ht_fresh_stored_win` (`2/4`, `[-96.38, -95.772]%`): `val2-stored-6` beat the frozen win bound (`[-96.0, -85.0]%`).
    - `F7_ht_stream_ctxsw_cut` (`51/52`, `[-93.51, -5.88]%`), `F8_ht_stream_dlmw256k_win` (`36/40`, `[-39.498, 12.113]%`), `F9b_ht_stream_adaptive_ir` (`19/20`, `[-16.266, 16.062]%`): **all 6 misses are `AdaptiveW6` (`w6_candidate`) splitting 2–5 MiB streams down to `512 KiB` at `t=10`**, whereas fixed-`caller_cb` `w6_stream_ht` passed every corpus cleanly (e.g., `w3_binary t=10`: `w6_stream_ht` `-6.09% Ir / -10.54% DLmw_256K / ctxsw 153 -> 68` vs `w6_candidate` `+12.04% / +12.11% / 144`; `wd-64 t=10`: `w6_stream_ht` `DLmw_256K -35.50%`, `ctxsw 308 -> 224`; `val2-large-48m t=10`: `DLmw_256K -34.19%`, `wall 76.9 -> 63.2 ms`).
    - `F11_multimember_worker_cap` (`0/6`, `[1, 11]`): `heldout-multimember` used `cb=64 KiB` and `val2-multimember-large` contains a member `> 1 MiB` (still cutting `ctxsw` `136->5 / 518->5 / 1103->8`, `-96.3%..-99.3%`, wall `-30.6%..-60.8%`).
- **Lean `v4.35.0-rc2` formalization (`lean/Upigz/Wave6Mechanisms.lean` on `research/w6-discovery` only):** `lake build Zip Upigz` succeeded (`13/13` jobs, 0 warnings, 0 errors). All 12 exported theorems (`W6-M4` `BitVec 64` SWAR zero-false-negative + stride-5 coverage, `W6-M1` `R192K` L2 residency & soundness/rewind links, `W6-M2` worker cap & targeted wakeup bounds, `W6-M5` zero-copy Chunk 0 cost dominance & CRC chaining, `W6-M3a` `AdaptiveW6` bounds) depend only on standard Lean axioms (`propext`, `Classical.choice`, `Quot.sound`, or none) with zero `sorry`, `admit`, `native_decide`, `ofReduceBool`, or custom axioms.
- **Independent Peer W6-2 review (`audits/peer_w6_2_final_review.md`):** verdict **`PASS WITH WARNINGS`** (zero blockers; minor documentation/reporting disclosures `W1`–`W3`, `W5`, `W6` addressed in `research/w6_candidate/REPORT.md` before pushing W6-CP3).
- **Five distinct boundaries on `wd-64 t=10` (all physical i9-10900K figures `PROJECTED — UNVALIDATED`, zero refit on `832366c2`):**
  - `streaming`: VM `w6_candidate` `call_us=59.44 ms` (`1.129 GB/s`), wall `96.0 ms` (`203 ctxsw`); `w6_stream_ht` wall `86.0 ms` (`224 ctxsw` vs W5 `308`). Unvalidated i9 instruction-ratio-only projection from frozen CP9 anchor (`6.725 [4.582, 8.457]` GB/s): `6.81 [4.475, 8.892]` GB/s *(excludes unmodeled i9 gains from `ctxsw`, `DLmw_256K`, and `notify_all=1`)*.
  - `fresh_4k_call`: VM `57.73 ms`; unvalidated i9 projection = retained W3 `2.746 [1.838, 3.683]` GB/s.
  - `fresh_4k_drop`: VM `drop_us=3.29 ms`, `call+drop=61.02 ms`; unvalidated i9 projection = retained W3 `2.444 [1.613, 3.397]` GB/s.
  - `fresh_thp_call` / `fresh_thp_drop`: exact parity with retained W3 `m3a_lin_composed` (measure directly on physical i9).

## What a Future Physical i9-10900K Test Would Decide

1. Whether `W6-M1` (`R192K`, `196 KiB`) restores L2 residency at `t=10` (1 thread/core) and `t=20` (2 SMT siblings sharing 256 KiB L2).
2. How much of the `832366c2` streaming IPC/`ctxsw` collapse (`1.37 -> 0.82`, `99k -> 237k`) is closed by `W6-M2` (`notify_all = 1`, targeted `notify_one()`, worker cap).
3. Whether `W6-M5` zero-copy Chunk 0 cuts real i9 wall time and `p95/p50` tail latency without stalling worker startup.
4. Whether **`w6_stream_ht` (`FixedCaller`)** beats **`w6_candidate` (`AdaptiveW6`)** on physical hardware as it did across held-out 2–5 MiB streams (deciding whether to drop `AdaptiveW6` or gate it at `>= 8 MiB`).
5. Whether `W6-M4(b0)` keeps dynamic-stream fresh overhead within `<1–2%` wall on physical DDR4-3200/5 GHz hardware while preserving the `>95%` stored-block reduction.

## Missing

- No physical i9-10900K runs exist for any W6 path (`w6_stream_ht`, `w6_candidate`, `w6_fresh_w3_swar`, `w6_m2c`), nor for `fresh_thp_call` / `fresh_thp_drop` under W6.
- Cachegrind was not run on `wd-256` (268 MiB raw; covered by `F12` correctness and sequential `os.wait4`).
- `research/w6_candidate/src/dispatch.rs` retains two unused pre-CP2 `pub const`s (`W6_ADAPTIVE_FLOOR_LARGE_GZ`, `W6_LARGE_GZ_BYTES`) left untouched to preserve the exact `0e7f0464` source freeze.
- No hardware was queued and no code from `research/w6-discovery` has been merged to `master`.

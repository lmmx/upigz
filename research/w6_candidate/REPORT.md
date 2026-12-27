# Wave 6 Discovery Campaign Report (`upigz_w6_candidate`)

## 1. Provenance & Integrity Anchors
| Artifact | Commit / Reference | Role |
|---|---|---|
| Prior CFAR checkpoint | `6b02c4e` | Starting point on `research/cfar-perf-interface` |
| W5 closure candidate | `cc8d264347bedfdbda8453a08cd823c16d9fecdf` | Vendored read-only (`git diff cc8d2643 -- research/integration_candidate research/w5_candidate` = 0 bytes) |
| Physical W3 i9-10900K receipt | `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba` | Out-of-sample residual diagnosis ONLY (zero refit) |
| W6-CP1 / W6-CP1b | `25dc5378` / `885db166` | Initial W6 candidate + `PersistentPool` drop-order & `l2_affinity` silent-drop fixes |
| **W6-CP2 (Frozen Forecast Lock)** | `0e7f0464f75b971302911924d699792ea18cb437` | Locked source (`9/9 .rs` SHA-256) + `w6_frozen_forecasts.{json,md}` pushed **before** touching any v1/v2 validation file |
| Primitive price model | `research/perf_interface/evidence/frozen_primitive_prices_v2.json` | Calibration-derived primitive costs (double v1/v2 leakage guard) |
| Build profile | `#![forbid(unsafe_code)]`, `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1` | Zero `unsafe`, zero PGO, zero corpus sniffing, zero warnings in `upigz_w6_candidate` |

Protected paths (`PR #24` / W3 qualification `ce34024c`/`e08462a3`, `Justfile`, `bench/workstation-queue.txt`, `src/` on `master`, `ready/*`, `origin/bench-data`, `origin/research/w5-bench-data`, `evidence`, `.github/`) were not modified.

---

## 2. Physical W3 i9-10900K Residuals Driving W6 (`832366c2`, Zero Refit)
The overnight physical W3 receipt (`832366c2`) identified four concrete bottlenecks that W6 addresses via real execution-cost and contention mechanisms rather than wall-time curve fitting:
1. **Streaming IPC & context-switch collapse:** `d1-default-10-stream` ran at `IPC = 1.37` (vs `2.264` `llvm-mca` prior) with `99,386` context switches (`2.58x` fresh's `38,556`); `d1-default-20-stream` collapsed to `IPC = 0.82` with `237,192` context switches and `cache-misses` rising from `9.06B` to `10.86B`. Addressed by **W6-M2** (split worker/writer CVs, targeted `notify_one()`, worker cap, fused single `std::thread::scope` per member, multi-member zero-spawn cap).
2. **L2 footprint blowup from accidental 384 KiB ring:** W5 allocated `196,608 u16 = 393,216 B` (> 256 KiB i9 L2). Addressed by **W6-M1** (exact `R192K`: `98,304 u16 = 196,608 B`, 64 KiB L2 headroom, plus slice `copy_long_ge32_u8_l2`).
3. **Quarter-chunk diagnostic:** `quarter-chunks-10-stream` cut `wd-64`/`wd-256` streaming latency 32–33% (`cache-misses 9.06B -> 8.45B`, `cpus_utilized 5.55 -> 6.09`). Tested cleanly via **W6-M3b** (`FixedQuarter256k`, **REJECTED** due to boundary/finder blowup) and **W6-M3a** (`AdaptiveW6`, adjusted to `stream`-only with `512 KiB` floor when `n_caller < t`).
4. **Finder cost & Chunk 0 copying:** W3 `lut_finder` blew up to `157.15 Ir/B` on stored blocks, while W5 `repaired_finder` still ran `67.21 Ir/B` (`b16k` dynamic budget). Addressed by **W6-M4** (5-byte/`u64` SWAR stored-block detector, `dyn_budget_bytes = 0`, plus parallel member-header scan) and **W6-M5** (zero-copy `DirectDecoder` on calling thread for Chunk 0, eliminating `tail_buf`).

---

## 3. Calibration-Only Mechanism Pricing & Rejection Ledger (Peer W6-1)
Measured strictly on the 5 calibration corpora + 3 synthetic streams (`validation_v1_touched: false`, `validation_v2_touched: false`, `research/w6_candidate/evidence/cp2_calibration_pricing.json`, audited in `research/w6_candidate/audits/peer_w6_1_mechanism_pricing.md`). All `stream` deltas below are vs `w5_highthread`; `fresh` deltas are vs retained W3 `m3a_lin_composed`.

| Mechanism | Description | Key Calibration Evidence | Verdict |
|---|---|---|---|
| **W6-M1** | Exact `R192K` (`98,304 u16`) + `copy_long_ge32_u8_l2` | `cg_wd-16 t=4/10`: `DLmw_256K -24.43% / -23.00%`, `Ir +3.01% / +3.14%`; `synth_dyn_16m t=10`: `DLmw_256K -27.65%`; `cg_binary-8 t=4`: `Ir -1.17%` | **KEEP** |
| **W6-M2** | Split CVs, targeted `notify_one()`, worker cap, fused scope, multi-member `first_end` cap | `notify_all`: `10–11 -> 1` single-member (`16` on 16-member `synth_multimember_2m`); single-member `ctxsw -55%..-97%`, `wall -5.6%..-24.3%` at `t=10,20` (`synth_dyn_16m t=10`: `-28.2%` ctxsw, `-0.5%` wall; `synth_multimember_2m`: `-8.0%/-7.9%` ctxsw, `-14.3%/-4.2%` wall) | **KEEP** |
| **W6-M2c** | Persistent epoch worker pool | Single-member wall neutral (`-2.9%..+6.9%` vs `w6_m2`, `repeat=5`), adds `drop_us`; on held-out `repeat=5` `val2-multimember-large`, **worse** than `w6_stream_ht` (`92.6 ms` / `3,217.5 ctxsw` vs `50.5 ms` / `31.5 ctxsw` at `t=20`) because persistent epochs defeat per-member worker capping | **ABLATION ONLY** (excluded from default) |
| **W6-M3a** | Stream-agnostic `AdaptiveW6` | `fresh` regressed `+14.2%/+10.2%` wall (rejected on `fresh`); on `stream`, adjusted before freeze to floor `512 KiB`, only when `n_caller < t`. **Post-freeze held-out finding:** still regresses medium 2–5 MiB streams vs fixed `w6_stream_ht` (see §4) | **ADJUSTED** (`stream`-only in W6-CP2; re-evaluate vs `FixedCaller` in W7/i9) |
| **W6-M3b** | Fixed 256 KiB quarter-chunks | `synth_stored_3m`: `+115.44% Ir`, `+307.55% Bcm`; `cg_binary-8`: `+48.49% Ir`, `+65.26% Bcm`; `cg_wd-16`: `+19.34%..+20.47% Ir`, `+26.58%..+27.65% DLmw_256K` | **REJECT** |
| **W6-M4 (`b0`)** | 5-byte/`u64` SWAR stored-block detector (`dyn_budget_bytes = 0`) + parallel member-header scan | `synth_stored_3m t=4`: `-19.24% Ir`, `-68.52% Bcm` vs `w5_highthread`; `cg_wd-16 t=4`: `+0.81% Ir` | **KEEP (`b0`)** |
| **W6-M5** | Zero-copy `DirectDecoder` Chunk 0 on calling thread | `cg_wd-16 t=4/10`: `Ir -8.33% / -8.07%`, `DLmw_256K -11.99% / -11.46%`; `cg_binary-8 t=4`: `Ir -8.37%`, `DLmw_256K -11.56%`; `synth_multimember_2m`: `Ir -24.57%`, `DLmw_256K -31.51%` | **KEEP** |
| **W6-M6a** | Same-worker Pass-1 → Pass-2 L2 affinity | Silent-drop deadlock fixed at `885db166`, but calibration showed net loss vs `FixedCaller` / no affinity benefit | **REJECT** |
| **W6-M6b** | Fresh LPT descending dispatch | `cg_wd-16 fresh t=10`: `Ir +4.48%`; `synth_dyn_16m fresh t=10`: `Ir +2.14%` | **REJECT** |
| **W6-M7** | Fresh flat-window single-queue | `cg_wd-16 fresh t=10`: `Ir +4.63%`; `synth_dyn_16m fresh t=10`: `Ir +2.01%` | **REJECT** |

**Composed W6-CP2 dispatch (zero corpus sniffing):**
- `t = 1`: `w5/direct_1t`
- `t = 2`: `w5/split_direct_2t` if `gz >= 1 MiB` else `w5/direct_1t`
- `t >= 3`, `gz < 2 * caller_cb`: `w5/direct_1t`
- `t >= 3`, `gz >= 2 * caller_cb`, `stream`: `w6/stream_ht_cp2` (`M1 + M2 + M4(b0) + M5 + adjusted M3a`); explicit fixed-`caller_cb` arm **`w6_stream_ht`** omits `M3a`
- `t >= 3`, `gz >= 2 * caller_cb`, `fresh`: **`w6_fresh_w3_swar_b0`** (exact retained W3 `m3a_lin_composed` + `W6-M4(b0)` + `repaired_gzip`, `FixedCaller`)

*Note: Throughout this report, `Ir` and `Bcm` are sourced from `cg_ll20m` (`--LL=20971520,20,64`), and `DLmw_256K` is sourced from `cg_ll256k` (`--LL=262144,8,64`).*

---

## 4. Zero-Refit Held-Out Validation Scorecard (`F1`–`F12`, All 12 v1 + 13 v2 Unseen Corpora)
Verified against W6-CP2 SHA-256 lock (`0e7f0464`, `9/9 .rs` files exact match, zero post-freeze edits). Full raw data in `research/w6_candidate/evidence/cp3_heldout_validation.{json,tsv}` and `cp3_heldout_scorecard.md`. Cachegrind ran `496/496` pairs (`--LL=262144,8,64` and `--LL=20971520,20,64`, `0` errors); `wd-256` (268 MiB raw) skipped Cachegrind only and was fully covered by `F12` correctness and sequential `os.wait4`. *(An initial Cachegrind attempt used `--LL=20971520,16,64`, which Valgrind rejects because set count must be a power of 2; corrected to `20971520,20,64` matching `verify_cp2_cal_final.py`, reusing the already-verified Sections A/B/D.)*

| Rule | Status | Passed / Checked | Observed Range | Frozen Interval | Root Cause of Any Miss (Zero Refit) |
|---|---|---:|---|---|---|
| `F1_lowthread_parity` | **FAIL** | 78/80 | `[-3.413, 0.029]` | `[-0.5, 0.5]` | 2 misses are **faster** `Ir` on `val2-multimember-large t=2` (`stream -0.81%`, `fresh -3.41%`) from 2-thread scheduling nondeterminism inside retained `w5_split_direct_2t` |
| `F2_small_bypass_parity` | **PASS** | 28/28 | `[0.0, 0.028]` | `[-0.5, 0.5]` | Exact bypass to `w5_direct_1t` |
| `F3_ht_fresh_dynamic_parity_Ir` | **PASS** | 20/20 | `[1.319, 2.19]` | `[-1.5, 4.0]` | Exact `~1.5 Ir/B` `member_aware` + SWAR `b0` scan overhead |
| `F3_ht_fresh_dynamic_parity_DLmw256K` | **FAIL** | 19/20 | `[-0.914, 5.28]` | `[-12.0, 5.0]` | 1 marginal miss: `cg_heldout-docs-8 t=10` `+5.28%` (`+0.28 pp` over upper bound) |
| `F4_ht_fresh_stored_win` | **FAIL** | 2/4 | `[-96.38, -95.772]` | `[-96.0, -85.0]` | `val2-stored-6` beat the frozen **win** ceiling (`-96.38%`, `-96.345%` vs `[-96, -85]%`) |
| `F5_ht_fresh_mixed_win` | **PASS** | 2/2 | `[-82.878, -82.846]` | `[-90.0, -15.0]` | Strong stored-span discovery gain |
| `F6_ht_stream_notify_all` | **PASS** | 90/90 | `[1, 1]` | `[1.0, 1.0]` | Split CVs + targeted `notify_one()` emit exactly 1 terminal `notify_all` per member |
| `F7_ht_stream_ctxsw_cut` | **FAIL** | 51/52 | `[-93.51, -5.88]` | `[-95.0, -15.0]` | 1 miss: `w3_binary` `w6_candidate t=10` (`144` vs `153`, `-5.88%`) because `AdaptiveW6` over-split `4.9 MiB` into 9 workers; fixed `w6_stream_ht` achieved `68` (`-55.6%`) |
| `F8_ht_stream_dlmw256k_win` | **FAIL** | 36/40 | `[-39.498, 12.113]` | `[-45.0, -5.0]` | **ALL 4 misses are `w6_candidate` (`AdaptiveW6`) at `t=10`** (`w3_binary +12.11%`, `cg_heldout-docs-8 -1.98%`, `cg_heldout-elf-l9-8 -0.86%`, `val2-fast-l1-10 -3.13%`). Fixed `w6_stream_ht` passed **20/20** (`-10.54%` to `-39.04%` on those same corpora!) |
| `F9a_ht_stream_fixed_cb_ir` | **PASS** | 20/20 | `[-16.271, 4.218]` | `[-22.0, 5.0]` | Fixed `caller_cb` `w6_stream_ht` meets forecast on every single unseen corpus |
| `F9b_ht_stream_adaptive_ir` | **FAIL** | 19/20 | `[-16.266, 16.062]` | `[-22.0, 15.0]` | 1 miss: `cg_heldout-logs-l1-8 t=10` `+16.06%` under `AdaptiveW6`; fixed `w6_stream_ht` gave **`-9.37%`** |
| `F10_ht_stream_stored_ir` | **PASS** | 8/8 | `[-32.83, -19.387]` | `[-35.0, -5.0]` | SWAR `b0` + zero-copy Chunk 0 |
| `F11_multimember_worker_cap` | **FAIL** | 0/6 | `[1, 11]` | `[0.0, 0.0]` | `heldout-multimember` uses `cb=64 KiB` (members > 64 KiB → `spawned=3,9,11`, `ctxsw -34.5%..-67.0%`); `val2-multimember-large` has a member > 1 MiB (`spawned=1`, `ctxsw 136->5 / 518->5 / 1103->8`, `-96.3%..-99.3%`, wall `-30.6%..-60.8%`). On `stress_100mm_mixed` (all 100 members `<=128 KiB <= 1 MiB`), `spawned_max = 0` at `t=4,10,20` |
| `F12_correctness_exactness` | **PASS** | 460/460 | `[0, 0]` | `[0, 0]` | `250/250` `zcat` SHA-256 across all 25 unseen corpora (`t∈{1,2,4,10,20}`, stream & fresh) + `42/42` valid stress + `168/168` malformed rejections (0 hangs, 0 mismatches, 0 unexpected panics); plus `adversarial` (`545/545` W3 + `847/847` W6) |

### Key Held-Out Mechanism Finding: `w6_stream_ht` (`FixedCaller`) vs `w6_candidate` (`AdaptiveW6`)
Every single held-out `F7`, `F8`, and `F9b` regression came from **`AdaptiveW6` splitting 2–5 MiB streams down to `512 KiB` at `t=10`**, NOT from `M1`, `M2`, `M4(b0)`, or `M5`:

| Corpus (`t=10` stream) | `w6_stream_ht` (`FixedCaller`) vs `w5_highthread` | `w6_candidate` (`AdaptiveW6`) vs `w5_highthread` |
|---|---|---|
| `wd-64` (10.2 MiB gz) | `Ir +4.22%`, `DLmw_256K -35.50%`, `ctxsw 308 -> 224` (`-27.3%`) | `Ir +4.29%`, `DLmw_256K -35.48%`, `ctxsw 308 -> 203` (`-34.1%`) |
| `heldout-wd-tail` (10.1 MiB gz) | `Ir +4.13%`, `DLmw_256K -35.43%`, `wall 83.5 -> 73.9 ms` | `Ir +4.28%`, `DLmw_256K -35.85%`, `wall 83.5 -> 72.3 ms` |
| `val2-large-48m` (9.4 MiB gz) | `Ir +4.09%`, `DLmw_256K -34.19%`, `wall 76.9 -> 63.2 ms` | `Ir +4.90%`, `DLmw_256K -33.24%`, `wall 76.9 -> 58.3 ms` |
| `val2-bin-elf-10` (17.7 MiB gz) | `Ir +0.93%`, `DLmw_256K -11.06%`, `wall 99.9 -> 92.3 ms` | `Ir +0.59%`, `DLmw_256K -11.04%`, `wall 99.9 -> 91.0 ms` |
| `w3_binary` (4.9 MiB gz) | **`Ir -6.09%`, `DLmw_256K -10.54%`, `ctxsw 153 -> 68`, `wall 33.6 -> 29.1 ms`** | `Ir +12.04%`, `DLmw_256K +12.11%`, `ctxsw 144`, `wall 35.9 ms` |
| `cg_heldout-logs-l1-8` (2.1 MiB gz) | **`Ir -9.37%`, `DLmw_256K -38.81%`** | `Ir +16.06%`, `DLmw_256K -23.85%` |
| `val2-docs-12` (2.3 MiB gz) | **`Ir -7.54%`, `DLmw_256K -39.04%`** | `Ir +11.24%`, `DLmw_256K -24.53%` |
| `cg_heldout-docs-8` (3.5 MiB gz) | **`Ir -16.23%`, `DLmw_256K -21.29%`** | `Ir +3.32%`, `DLmw_256K -1.98%` |

*Recommendation (no post-freeze change made in W6):* Benchmark **`w6_stream_ht` (`FixedCaller`)** as the primary streaming arm alongside `w6_candidate` (`AdaptiveW6`) in any physical i9-10900K A/B test; on 2–5 MiB streams, `FixedCaller` strictly dominates.

### Malformed & Extreme Multi-Member Stress Suite
- `stress_100mm_mixed.gz` (100 concatenated members: 0B, 1B, 17B, stored L0, fixed, dynamic L1/L6/L9 up to 128 KiB, 3,455,229 B raw): exact SHA-256 across `t∈{1,2,4,10,20}` (stream & fresh); the non-bypassed HT arm `w6_stream_ht` exercised all 100 members with **`members = 100, spawned_max = 0`** at `t=4,10,20` (while `w6_candidate` routed via `direct_1t` bypass, `members = 0, spawned_max = 0`).
- `stress_fake_magic_payload.gz` (embedded `1f 8b 08` + fake stored headers) & `stress_zero_byte_stored.gz` (`Z_SYNC_FLUSH` empty stored blocks): exact SHA-256 across all arms & thread counts.
- `mal_*` (7 classes × 3 arms × 2 modes × 4 thread counts = `168/168`): `mal_trunc_member1`, `mal_trunc_member2`, `mal_bad_crc_member2`, `mal_bad_isize_member2`, `mal_trunc_trailer_4b`, `mal_invalid_btype3`, `mal_invalid_dist_gt_win` all cleanly rejected with non-zero exit (0 hangs, 0 silent corruptions, 0 unexpected panics).

---

## 5. Lean `v4.35.0-rc2` Reconciliation (`lean/Upigz/Wave6Mechanisms.lean`)
Added on `research/w6-discovery` only (registered in `lean/lakefile.lean`). `lake build Zip Upigz` passes **13/13 jobs (0 warnings, 0 errors)** with **zero `sorry`, `admit`, `native_decide`, `ofReduceBool`, or custom axioms**. All 12 exported theorems rely solely on standard Lean axioms (`propext`, `Classical.choice`, `Quot.sound`, or none):

- **W6-M4:** `swar_zero_byte_no_false_negative`, `swar_stored_pair_no_false_negative` (exact `BitVec 64` proof over lanes `0..4`, zero false negatives even with cross-lane borrows), `swar_stride5_covers_all_offsets`.
- **W6-M1:** `w6_r192k_l2_resident` (no axioms; `2 * 98_304 = 196_608 B`, `+65_536 B` L2 headroom vs W5 `393_216 B > 262_144 B`, `LIN_OUT_MARGIN = 322 >= 288`, stride `65_214`), `w6_r192k_ring_sound` (linked to `Upigz.RingLinear.runRing_extractWindow_eq`), `w6_r192k_rewind_cost_bound` (linked to `Upigz.CostSemantics.ring_linear_rewind_bound`).
- **W6-M2:** `w6_worker_cap_bounds` (single-chunk/small-member `spawned = 0`, `spawned + 1 <= max 1 nChunks`), `w6_targeted_wakes_le_broadcast`.
- **W6-M5:** `w6_m5_c0_zero_token_dominance` (linked to `Upigz.CostSemantics.CostOps` and `Upigz.Wave5Composition.directAfterDeath_crc_combine`).
- **W6-M3a:** `w6_adaptive_fresh_fixed`, `w6_adaptive_saturated_fixed`, `w6_adaptive_floor_and_cap`.

---

## 6. Five Distinct Boundaries & Unvalidated i9-10900K Projections (`wd-64 t=10`)
All physical i9-10900K figures are **`PROJECTED — UNVALIDATED UNTIL PHYSICAL i9-10900K RUN`** (frozen CP9 anchor, zero refit on `832366c2`):

| Boundary | VM 4-vCPU `wait4` (`wd-64 t=10`) | Frozen CP9 i9-10900K Anchor | W6 i9-10900K Projection (Unvalidated) |
|---|---|---|---|
| `streaming` | `w6_candidate`: `call_us = 59.44 ms` (`1.129 GB/s` VM), total wall `96.0 ms` (`+14.35%` vs W5 `84.0 ms`, `203 ctxsw`); `w6_stream_ht`: total wall `86.0 ms` (`224 ctxsw` vs W5 `308`) | `w5_highthread`: `6.725 [4.582, 8.457]` GB/s | `6.81 [4.475, 8.892]` GB/s *(instruction-ratio only from cal `Ir Δ` `-4.90%`/`+2.40%`; excludes unmodeled gains from `-27..-99% ctxsw`, `-35.5% DLmw_256K`, `notify_all=1`)* |
| `fresh_4k_call` | `call_us = 57.73 ms` (vs W3 `51.9 ms` on 4-vCPU) | W3 `m3a_lin_composed`: `2.746 [1.838, 3.683]` GB/s | `2.746 [1.838, 3.683]` GB/s *(identical engine + SWAR `b0`; `-96% Ir` on stored-only)* |
| `fresh_4k_drop` | `drop_us = 3.29 ms`, `call+drop = 61.02 ms` (vs W3 `2.86 ms` / `54.8 ms`) | W3 `m3a_lin_composed`: `2.444 [1.613, 3.397]` GB/s | `2.444 [1.613, 3.397]` GB/s *(identical munmap/drop cost)* |
| `fresh_thp_call` | Not measured on VM (4K host pages) | Not tabulated in CP9 TSV | Exact parity with retained W3 `m3a_lin_composed` — measure on i9 |
| `fresh_thp_drop` | Not measured on VM (4K host pages) | Not tabulated in CP9 TSV | Exact parity with retained W3 `m3a_lin_composed` — measure on i9 |

### Reconciliation With `cc8d2643` and `frozen_primitive_prices_v2.json`
- W6 preserves W5 `cc8d2643` low-thread dispatch (`t=1` `w5_direct_1t`, `t=2` `w5_split_direct_2t` above `1 MiB`, `t>=3` bypass below `2 * caller_cb`) verbatim (`F2` `28/28` within `[0.0, +0.028]%`).
- On high-thread `fresh` (`t>=3`), W6 keeps the retained W3 `m3a_lin_composed` engine rather than W5's unselected `w5_highthread` fresh ablation, grafting only `W6-M4(b0)` + `repaired_gzip` (`+1.32%..+2.19% Ir` on dynamic streams, `-95.77%..-96.38% Ir` on stored-only, `-82.85%..-82.88% Ir` on mixed).
- On `val2-large-48m` (`48 MiB` raw, `9.4 MiB` gz), `w6_stream_ht` trims `DLmw_256K` by **`-34.19%`**, `ctxsw` `275 -> 161` (`-41.5%`) at `t=10` and `543 -> 198` (`-63.5%`) at `t=20`, and wall `76.9 -> 63.2 ms` (`-17.8%`) at `t=10` and `73.9 -> 61.1 ms` (`-17.3%`) at `t=20`.

---

## 7. What a Future Physical i9-10900K Test Would Decide
1. **L2 residency at `t=10` vs `t=20` SMT:** Does `W6-M1` (`R192K`, `196 KiB`) close the `cache-misses` surge when two SMT siblings share 256 KiB L2 at `t=20`?
2. **Real `ctxsw` & IPC recovery:** How much of the `832366c2` streaming gap (`IPC 1.37` at `t=10` / `0.82` at `t=20`, `99k/237k ctxsw`) is closed by `W6-M2` (`notify_all = 1`, targeted `notify_one()`, worker cap)?
3. **Chunk 0 zero-copy trade-off:** Does `W6-M5` lower real i9 wall time and `p95/p50` tail latency without delaying worker startup?
4. **`FixedCaller` (`w6_stream_ht`) vs `AdaptiveW6` (`w6_candidate`):** Held-out evidence shows `w6_stream_ht` dominates on 2–5 MiB streams while `AdaptiveW6` helped slightly on `val2-large-48m t=10`; a physical i9 A/B decides whether to drop `AdaptiveW6` or gate it at `>= 8 MiB`.
5. **SWAR `b0` dynamic-stream cost:** Confirm the `+1.3%..+2.2% Ir` `member_aware`+SWAR `b0` scan on `fresh` translates to `<1–2%` wall overhead on physical DDR4-3200/5 GHz hardware while retaining the `>95%` stored-block win.
6. **Persistent pool (`W6-M2c`):** Already ruled out for default multi-member streams by held-out `repeat=5` data; only test on i9 if a separate repeated-single-member library API benchmark is added.

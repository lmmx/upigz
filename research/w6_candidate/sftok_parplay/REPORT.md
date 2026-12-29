# Wave 6 SF-TOK Parallel Replay Report (`research/w6-sftok-parplay`)

- **Branch:** `research/w6-sftok-parplay` (base `origin/research/w6-sftok-extinct@bbe924e`)
- **Freeze Commit (`CP2-Freeze`):** `cdc03ed89c4c410bb876575fc892d9c5971d90a9`
- **Frozen Binary SHA-256:** `8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e`
- **Safe Rust:** `#![forbid(unsafe_code)]`, `0` `unsafe` blocks/fns in `research/w6_candidate/src/`
- **Independent Reviews:** Pre-Freeze [PEER_REVIEW_PREFREEZE.md](PEER_REVIEW_PREFREEZE.md) (`APPROVE WITH NOTES`, 0 blockers); Post-Eval [AUDIT_REPORT.md](AUDIT_REPORT.md) (`PASS WITH NOTES`, 0 numeric discrepancies)

> **Preserved Prior Verdicts (Unaltered):**
> - `origin/research/w6-sftok-graft@32339d6`: **`CONDITIONAL`** (`sftok_graft/*` untouched)
> - `origin/research/w6-sftok-extinct@bbe924e`: `w6_stream_ht_probe384k_sel` **`STOP`**, `w6_stream_ht_probe384k_last` **`CONDITIONAL`** (`sftok_extinct/*` untouched)

---

## 1. Executive Verdict Table (Verbatim Frozen `FROZEN_FORECAST_V3.md` Rules, Zero Refit)

| Arm | Role | Verdict | Hard Gate | R1 (Dyn `t=4`/`t=10`) | R2 (Guards + Late) | R3 (Stored/MM) | R4 (`fresh` NI) | R5 (Wall `t=4`) | `stop_reasons` |
|---|---|---|---|---|---|---|---|---|---|
| `ehalf_late` | Primary | **`STOP`** | `True` | `False` (`-0.037%` / `-4.47%`) | `False` (bounds `True`) | `True` | `True` | `True` (med `+3.7%`, mw `-3.8%`) | `['dyn_t4_med>-1.0%:-0.037%']` |
| `sel_late` | Control | **`STOP`** | `True` | `False` (`-0.019%` / `-0.11%`) | `True` (bounds `True`) | `True` | `True` | `True` (med `+1.4%`, mw `-3.8%`) | `['dyn_t4_med>-1.0%:-0.019%']` |
| `ehalf` | Ablation (no `L2-lit`) | **`STOP`** | `True` | `False` (`-0.019%` / `-4.49%`) | `False` (bounds `False`) | `True` | `True` | `True` (med `+0.3%`, mw `+0.3%`) | `['dyn_t4_med>-1.0%:-0.019%']` |
| `if1_late` | Ablation (`InFlightCap1`) | **`STOP`** | `True` | `False` (`-0.000%` / `-0.64%`) | `True` (bounds `True`) | `True` | `True` | `True` (med `-1.4%`, mw `-1.4%`) | `['dyn_t4_med>-1.0%:-0.000%']` |
| `sel` | Ref (`bbe924e` primary) | **`STOP`** | `True` | `False` (`-0.000%` / `-0.14%`) | `False` (bounds `False`) | `True` | `True` | `True` (med `+1.9%`, mw `-6.8%`) | `['dyn_t4_med>-1.0%:-0.000%']` |

All 5 arms return **`STOP`** verbatim under the frozen rules strictly because `dyn_t4_med > -1.0%` (`-0.037%` for `ehalf_late`). That verbatim verdict is preserved without refitting. Section 6 gives the explicitly post-hoc forensic breakdown showing why `dyn_t4_med` collapsed, where real multi-wave and late-extinction gains occurred, and the real `L2-lit` false-trigger cost exposed on `dv3-gradle-bin-14.tar.gz`.

---

## 2. Matched Pool Accounting & Non-Causal Swing Resolution

Prior branch `bbe924e` tripped Rule 3 on `dv2-stored-8` (`+5.365% Ir/B` at `t=4`) due to an exact `±2 MiB` `__memset_avx2_unaligned_erms` zero-fill scheduling swing inside `ensure_tail_cap`. On this branch:
- `W6Pools::preinit_matched` (`--matched-pool` vs `none-matched`) pre-allocates `cap = (threads.max(1) + 2).max(2)` `TokenSlot`s, `2 MiB` `tail_buf`s in slots & `free_tail_pool`, and `2 * chunk_bytes` `out_buf` capacities (`len = 0`).
- `RfSlabs.{lits,cmds}` and `RfExtTracker.bitset` default to `Vec::new()` (lazy allocation only when `USE_SLAB` or `ExactBitset`/`Hybrid` runs).
- Verification ([matched_pool_verification.json](matched_pool_verification.json), `all_pass=True`): `dev_stored_6m` `__memset` spread dropped from `±2,097,312` Ir to **`71` Ir (`t=4`) / `96` Ir (`t=10`)**, bit-exact between `LL20M` and `LL256K`, while still charging real `32 KiB` window-handoff buffer memsets.
- **Disjoint confirmation on `dv3-stored-8.gz`:** raw `.cg` `memset` `Ir` at `t=4 LL20M` was `w6=819,060`, `ehalf_late=819,124` (`+64 Ir`), `sel=819,124` (`+64 Ir`); e2e `Ir/B` deltas were **`+0.15%` (`t=4`), `+0.17%` (`t=10`), `+0.01%` (`t=16`)**, `rf_chunks=0`.

---

## 3. Mechanism Exploration: Negative Results & Surviving Mechanisms (`cal + dev`)

### 3.1 Phase 1 Negative Results — Pass-1 `phi` Reconstruction Costs More Than Live `BridgePhi`

Full receipts in [PHASE1_DIAG_SUMMARY.md](PHASE1_DIAG_SUMMARY.md) and [phase1_parplay_dev.json](phase1_parplay_dev.json). All mechanisms attempting to eliminate `waiting_rf_window` by reconstructing `phi` in Pass 1 lost decisively on both `Ir/B` and wall time:

- **`M1` (`backtrace_phi`, `probe384k_bt`):** Drove `rf_waits` to `0`, **but** even when `active_pos` decayed to `34–136` surviving slots, walking `2.0M–6.2M` bytes of `tok.cmds` added `+2.01..+5.77 Ir/B` (`+10.05%..+46.82%` e2e `Ir/B`, `+26%..+49%` wall time).
- **`M3` (`forward_replay_phi`, `probe384k_fwdphi`):** Added `+1.77..+4.36 Ir/B` (`+11.21%..+43.09%` e2e `Ir/B`, `+28%..+45%` wall time).
- **`M2` (`probe384k_bt_budget`):** Aborted on long-lived chunks (`rw=8/8`, `17/17`), adding wasted `+0.57..+0.76 Ir/B` over `probe384k_all`.
- **`L1` (`probe384k_bt_late`):** Periodic sparse 512 KiB backtrace added `+20%..+30%` `Ir/B` (`late_ext=0` mid-chunk).
- **`probe384k_half` (`M4a`):** Strongest Phase 1 instruction savings (`-16.17%` `cg_wd-16`, `-17.12%` `dev_dyn_16m`, `-11.44%` `dev_dyn_big_60m`, `-7.87%` `dev_dyn_20ch`), **but** putting `RF` at wave-0 `idx=1` and pushing handoff jobs to the back of `replay_queue` caused `+7.6%` (`t=4`) / `+11.8%` (`t=10`) wall regressions on `dev_dyn_big_60m`.

### 3.2 Phase 2 & Phase 3 Surviving Mechanisms (`CP1b-Iter2` & `CP1c-Iter3`)

Full receipts in [PHASE2_ITER_SUMMARY.md](PHASE2_ITER_SUMMARY.md) and [PHASE3_ITER_SUMMARY.md](PHASE3_ITER_SUMMARY.md):
- **Wave-0 `BridgePhi` lead + `HandoffPriority` (`ehalf` vs `half`):** Moving `BridgePhi` to `idx=1` (even `idx >= 2` on `RF`) and pushing eligible window-handoff `ReplayJob`s to the front of `replay_queue` (guarded by `seq < next_write_seq + cap`) flipped `dev_dyn_big_60m` wall time from `+7.6%` to `-3.6%` (`t=4`) and `+11.8%` to `-0.7%` (`t=10`) at nearly identical `-11.5% Ir/B` savings.
- **Dynamic `InFlightCap1` (`if1_late`):** Leak-free `in_flight_rf` ownership tracking capped interior `RF` chunks to `1` at a time. Worked cleanly at `t=4` (`-2.7%..-7.0%`), **but** shrunk toward `0%..-1.1%` on multi-wave `t=10` because `drain_start = n_cur - (threads - 1)` leaves too few eligible interior chunks.
- **Standalone `L2-lit` (`LATE_MODE == 3`):** After fixing a sub-32 KiB sub-block flush blind spot via `late_lit_acc >= WINDOW` (+64 KiB cooldown), `ehalf_late` cured `dev_late_extinct` completely (`t=4`: `+4.91% -> -0.34% Ir/B`, `rw=2 -> 0`, `le=2`, wall `+12.1% -> -7.1%`; `t=10`: `+4.92% -> -0.35% Ir/B`, `rw=2 -> 0`, `le=2`, wall `+16.4% -> +0.3%`).
- **Phase 3 `cal + dev` Verification:** `15/15` unit tests, `W3 545/545`, `W6 1975/1975`, `spectest 200` `7600/7600`, `1,680/1,680` parity (`840` P1 + `600` P2 + `240` P3), `fresh` NI `-0.0001%`.

---

## 4. Frozen `disjoint-v3` Overlap Audit & Correctness Gates

- **Prior corpora indexed:** **`45`** (`cal`, `dev`, `v2`, `val1`, `disjoint1`, `disjoint2`; `10,279` unique tar members, `105,621` unique ~4 KiB Gear CDC chunks).
- **CLEAN count:** **`11/12`** — all 11 CLEAN corpora achieved **`0.000%` exact SHA-256, `0.000%` tar-member, `0.000%` CDC, and `0.000%` pairwise CDC overlap**.
- **Excluded:** `dv3-pydist-12.tar.gz` (`24.9645%` tar / `12.1805%` CDC overlap with `v2/val2-fast-l1-10.tar.gz`, secondary `disjoint1/disjoint-py312-10.tar.gz`).
- **Hard Exactness Gate:** **`660/660` SHA-256 parity PASS (`failures=0`)** across `11` CLEAN × `t ∈ {1,2,4,10,16}` × `{stream,fresh}` × `6` arms.
- **Pipeline Invariants:** **`162/162` PASS (`failures=0`)** (`notify_all == num_members`, `direct_c0 == num_members`; `dv3-multimember-10.gz`: `6/6/6`).
- **`fresh` Noninterference (`LL20M`, `t=4`):** `dv3-i18n-10` `+0.0000%..+0.0001%`, `dv3-gradle-bin-14` `+0.0421%`, `dv3-stored-8` `-0.0003%..+0.0023%` (all `<= ±0.2%`).

---

## 5. Complete Frozen `disjoint-v3` Results (`--matched-pool`, vs `w6_stream_ht`)

### 5.1 Cachegrind Dual-LL + `--stats` (`t4`)

| Corpus | Class | `w6` `Ir/B` | `w6` `DLmw/B` | `ehalf_late` | `sel_late` | `ehalf` | `if1_late` | `sel` |
|---|---|---:|---:|---|---|---|---|---|
| `dv3-i18n-10.tar.gz` | dynamic | 17.247 | 0.0322 | `-0.04% / +0.7%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / -0.4%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / -0.1%` (rf=0,rw=0,le=0,bt=0) | `+0.06% / +0.4%` (rf=0,rw=0,le=0,bt=0) | `+0.10% / -0.4%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-x11-terminfo-10.tar.gz` | dynamic | 6.039 | 0.0188 | `-0.00% / -0.0%` (rf=0,rw=0,le=0,bt=0) | `+0.00% / +0.0%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / +0.0%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / +0.0%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / +0.0%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-gradle-bin-14.tar.gz` | binary | 32.110 | 0.0726 | `-7.39% / -12.5%` (rf=5,rw=4,le=0,bt=48) | `-2.90% / -4.8%` (rf=2,rw=1,le=0,bt=18) | `-7.80% / -12.1%` (rf=5,rw=4,le=0,bt=0) | `-2.92% / -7.1%` (rf=2,rw=1,le=0,bt=18) | `-3.04% / -4.8%` (rf=2,rw=1,le=0,bt=0) |
| `dv3-locale-bin-12.tar.gz` | binary | 18.409 | 0.0345 | `+0.13% / -1.1%` (rf=1,rw=0,le=0,bt=0) | `+0.13% / -1.4%` (rf=1,rw=0,le=0,bt=0) | `+0.13% / -0.7%` (rf=1,rw=0,le=0,bt=0) | `+0.14% / +0.1%` (rf=1,rw=0,le=0,bt=0) | `+0.10% / -1.4%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-gcc-12.tar.gz` | binary | 14.211 | 0.0345 | `+1.41% / +0.8%` (rf=1,rw=0,le=0,bt=3) | `+1.37% / +2.0%` (rf=1,rw=0,le=0,bt=3) | `+1.02% / +0.5%` (rf=1,rw=0,le=0,bt=0) | `+1.36% / +1.7%` (rf=1,rw=0,le=0,bt=3) | `+1.03% / +1.4%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-big-dyn-multiwave.gz` | dynamic-multiwave | 23.877 | 0.0519 | `-8.96% / -9.4%` (rf=9,rw=8,le=0,bt=0) | `-3.47% / -3.7%` (rf=4,rw=3,le=0,bt=0) | `-8.92% / -9.7%` (rf=9,rw=8,le=0,bt=0) | `-4.58% / -3.4%` (rf=5,rw=4,le=0,bt=0) | `-3.47% / -3.6%` (rf=4,rw=3,le=0,bt=0) |
| `dv3-barely-comp-12.gz` | barely-comp-dyn | 26.540 | 0.0243 | `-0.07% / -0.2%` (rf=0,rw=0,le=0,bt=0) | `-0.03% / -0.1%` (rf=0,rw=0,le=0,bt=0) | `-0.14% / +0.3%` (rf=0,rw=0,le=0,bt=0) | `-0.10% / -0.8%` (rf=0,rw=0,le=0,bt=0) | `-0.04% / -0.8%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-late-extinct-12.gz` | late-extinct | 5.768 | 0.0275 | `-1.72% / -0.8%` (rf=1,rw=0,le=1,bt=1) | `-1.69% / -0.6%` (rf=1,rw=0,le=1,bt=1) | `+2.71% / +2.5%` (rf=1,rw=0,le=0,bt=0) | `-1.69% / -1.1%` (rf=1,rw=0,le=1,bt=1) | `+2.71% / +2.5%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-mixed-sd-10.gz` | mixed-sd | 8.998 | 0.0342 | `-1.82% / -1.4%` (rf=1,rw=0,le=0,bt=0) | `-1.85% / +0.1%` (rf=1,rw=0,le=0,bt=0) | `-1.84% / -1.6%` (rf=1,rw=0,le=0,bt=0) | `-1.80% / -0.7%` (rf=1,rw=0,le=0,bt=0) | `-1.80% / +0.3%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-stored-8.gz` | stored | 3.230 | 0.0206 | `+0.15% / +0.8%` (rf=0,rw=0,le=0,bt=0) | `+0.18% / +0.7%` (rf=0,rw=0,le=0,bt=0) | `+0.15% / +0.3%` (rf=0,rw=0,le=0,bt=0) | `+0.14% / +0.7%` (rf=0,rw=0,le=0,bt=0) | `+0.03% / +0.6%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-multimember-10.gz` | multimember | 7.506 | 0.0215 | `+0.02% / -0.2%` (rf=0,rw=0,le=0,bt=0) | `+0.02% / -0.1%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / -0.2%` (rf=0,rw=0,le=0,bt=0) | `+0.04% / -0.1%` (rf=0,rw=0,le=0,bt=0) | `+0.02% / -0.1%` (rf=0,rw=0,le=0,bt=0) |

### 5.2 Cachegrind Dual-LL + `--stats` (`t10`)

| Corpus | Class | `w6` `Ir/B` | `w6` `DLmw/B` | `ehalf_late` | `sel_late` | `ehalf` | `if1_late` | `sel` |
|---|---|---:|---:|---|---|---|---|---|
| `dv3-i18n-10.tar.gz` | dynamic | 17.257 | 0.0320 | `-0.01% / +1.6%` (rf=0,rw=0,le=0,bt=0) | `+0.04% / +0.7%` (rf=0,rw=0,le=0,bt=0) | `-0.01% / -0.0%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / +0.9%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / +1.9%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-gradle-bin-14.tar.gz` | binary | 32.239 | 0.0745 | `-7.59% / -12.2%` (rf=5,rw=4,le=0,bt=48) | `-1.48% / -3.0%` (rf=1,rw=0,le=0,bt=7) | `-7.89% / -12.0%` (rf=5,rw=4,le=0,bt=0) | `-3.08% / -5.2%` (rf=2,rw=1,le=0,bt=18) | `-1.48% / -2.9%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-locale-bin-12.tar.gz` | binary | 18.417 | 0.0344 | `+0.10% / -0.4%` (rf=1,rw=0,le=0,bt=0) | `+0.09% / -1.5%` (rf=1,rw=0,le=0,bt=0) | `+0.11% / -0.4%` (rf=1,rw=0,le=0,bt=0) | `+0.13% / -0.4%` (rf=1,rw=0,le=0,bt=0) | `+0.09% / -2.0%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-gcc-12.tar.gz` | binary | 14.223 | 0.0341 | `+1.40% / +3.0%` (rf=1,rw=0,le=0,bt=3) | `+1.49% / +2.9%` (rf=1,rw=0,le=0,bt=3) | `+1.03% / +4.1%` (rf=1,rw=0,le=0,bt=0) | `+1.38% / +3.7%` (rf=1,rw=0,le=0,bt=3) | `+1.07% / +2.9%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-big-dyn-multiwave.gz` | dynamic-multiwave | 23.920 | 0.0527 | `-8.93% / -9.8%` (rf=9,rw=8,le=0,bt=0) | `-0.27% / +0.1%` (rf=1,rw=0,le=0,bt=0) | `-8.97% / -9.5%` (rf=9,rw=8,le=0,bt=0) | `-1.28% / -0.7%` (rf=2,rw=1,le=0,bt=0) | `-0.27% / +0.7%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-barely-comp-12.gz` | barely-comp-dyn | 26.576 | 0.0241 | `-0.12% / +1.9%` (rf=0,rw=0,le=0,bt=0) | `+0.03% / +0.6%` (rf=0,rw=0,le=0,bt=0) | `-0.09% / -0.2%` (rf=0,rw=0,le=0,bt=0) | `+0.02% / +3.1%` (rf=0,rw=0,le=0,bt=0) | `+0.00% / +1.2%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-late-extinct-12.gz` | late-extinct | 5.764 | 0.0275 | `-1.61% / -1.0%` (rf=1,rw=0,le=1,bt=1) | `-1.60% / -1.1%` (rf=1,rw=0,le=1,bt=1) | `+2.82% / +2.7%` (rf=1,rw=0,le=0,bt=0) | `-1.62% / -0.9%` (rf=1,rw=0,le=1,bt=1) | `+2.82% / +2.8%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-mixed-sd-10.gz` | mixed-sd | 9.027 | 0.0343 | `-2.01% / -1.2%` (rf=1,rw=0,le=0,bt=0) | `-2.04% / -0.1%` (rf=1,rw=0,le=0,bt=0) | `-2.03% / -1.0%` (rf=1,rw=0,le=0,bt=0) | `-1.85% / -0.6%` (rf=1,rw=0,le=0,bt=0) | `-1.98% / -0.8%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-stored-8.gz` | stored | 3.266 | 0.0209 | `+0.17% / +0.6%` (rf=0,rw=0,le=0,bt=0) | `+0.20% / +1.1%` (rf=0,rw=0,le=0,bt=0) | `+0.07% / +0.7%` (rf=0,rw=0,le=0,bt=0) | `+0.03% / +1.1%` (rf=0,rw=0,le=0,bt=0) | `+0.20% / -0.2%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-multimember-10.gz` | multimember | 7.517 | 0.0216 | `+0.02% / +0.1%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / +0.1%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / -0.0%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / -0.1%` (rf=0,rw=0,le=0,bt=0) | `-0.00% / -0.2%` (rf=0,rw=0,le=0,bt=0) |

### 5.3 Cachegrind Dual-LL + `--stats` (`t16`)

| Corpus | Class | `w6` `Ir/B` | `w6` `DLmw/B` | `ehalf_late` | `sel_late` | `ehalf` | `if1_late` | `sel` |
|---|---|---:|---:|---|---|---|---|---|
| `dv3-gradle-bin-14.tar.gz` | binary | 32.216 | 0.0744 | `-7.53% / -12.3%` (rf=5,rw=4,le=0,bt=48) | `-1.37% / -3.2%` (rf=1,rw=0,le=0,bt=7) | `-7.81% / -11.8%` (rf=5,rw=4,le=0,bt=0) | `-1.35% / -2.9%` (rf=1,rw=0,le=0,bt=7) | `-1.41% / -2.4%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-big-dyn-multiwave.gz` | dynamic-multiwave | 23.935 | 0.0541 | `-8.91% / -9.3%` (rf=9,rw=8,le=0,bt=0) | `-0.17% / -0.8%` (rf=1,rw=0,le=0,bt=0) | `-8.91% / -9.6%` (rf=9,rw=8,le=0,bt=0) | `-0.25% / +0.4%` (rf=1,rw=0,le=0,bt=0) | `-0.25% / +0.5%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-barely-comp-12.gz` | barely-comp-dyn | 26.581 | 0.0245 | `-0.11% / +0.3%` (rf=0,rw=0,le=0,bt=0) | `-0.02% / +1.1%` (rf=0,rw=0,le=0,bt=0) | `-0.15% / -1.1%` (rf=0,rw=0,le=0,bt=0) | `-0.01% / -0.5%` (rf=0,rw=0,le=0,bt=0) | `+0.01% / -0.8%` (rf=0,rw=0,le=0,bt=0) |
| `dv3-late-extinct-12.gz` | late-extinct | 5.771 | 0.0275 | `-1.71% / -0.4%` (rf=1,rw=0,le=1,bt=1) | `-1.71% / -1.1%` (rf=1,rw=0,le=1,bt=1) | `+2.67% / +2.6%` (rf=1,rw=0,le=0,bt=0) | `-1.71% / -0.9%` (rf=1,rw=0,le=1,bt=1) | `+2.70% / +2.9%` (rf=1,rw=0,le=0,bt=0) |
| `dv3-stored-8.gz` | stored | 3.270 | 0.0211 | `+0.01% / -0.2%` (rf=0,rw=0,le=0,bt=0) | `+0.09% / +3.5%` (rf=0,rw=0,le=0,bt=0) | `-0.09% / +0.2%` (rf=0,rw=0,le=0,bt=0) | `+0.15% / +0.6%` (rf=0,rw=0,le=0,bt=0) | `-0.26% / +0.4%` (rf=0,rw=0,le=0,bt=0) |

### 5.4 Indicative Idle-VM `--matched-pool` Wall-Time A/B (`1w+9r` serial, 4-vCPU Xeon 8581C cloud VM)

> Cloud-VM wall times are indicative only (not physical i9-10900K measurements). On `dv3-stored-8.gz`, `none_ms / w6_net` is `3.92×` (`t=4`) / `3.57×` (`t=10`), compressing SNR (`MAJOR #2`).

| Threads | Corpus | `load1` | `none` ms | `w6` net ms | `ehalf_late` | `sel_late` | `ehalf` | `if1_late` | `sel` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| t4 | `dv3-barely-comp-12.gz` | 0.77 | 24.35 | 19.86 | +1.1% | +5.1% | -5.7% | +3.8% | -0.0% |
| t4 | `dv3-big-dyn-multiwave.gz` | 0.56 | 36.24 | 53.49 | -3.8% | -3.8% | +0.3% | -1.4% | -6.8% |
| t4 | `dv3-gradle-bin-14.tar.gz` | 0.60 | 29.16 | 20.71 | +11.2% | +3.0% | +1.1% | +4.3% | +7.6% |
| t4 | `dv3-i18n-10.tar.gz` | 0.60 | 11.38 | 15.59 | +4.3% | +1.4% | -5.5% | -2.5% | +1.9% |
| t4 | `dv3-late-extinct-12.gz` | 0.58 | 8.23 | 15.67 | -2.0% | +6.3% | +36.3% | +6.2% | +31.2% |
| t4 | `dv3-mixed-sd-10.gz` | 0.58 | 11.94 | 7.97 | +2.7% | +5.3% | +2.7% | +3.6% | +3.8% |
| t4 | `dv3-stored-8.gz` | 0.58 | 17.42 | 4.44 | +10.0% | -1.9% | -7.1% | +4.3% | -4.3% |
| t4 | `dv3-x11-terminfo-10.tar.gz` | 0.56 | 4.55 | 7.91 | +3.7% | +2.8% | +4.2% | +5.7% | +3.1% |
| t10 | `dv3-barely-comp-12.gz` | 0.56 | 24.15 | 22.69 | -8.3% | -2.3% | -9.7% | -9.9% | -8.7% |
| t10 | `dv3-big-dyn-multiwave.gz` | 0.55 | 37.34 | 62.83 | +4.2% | +1.0% | +0.0% | +0.2% | +4.8% |
| t10 | `dv3-late-extinct-12.gz` | 0.59 | 8.98 | 15.57 | +3.4% | +3.4% | +39.3% | +5.5% | +35.7% |
| t10 | `dv3-stored-8.gz` | 0.57 | 20.05 | 5.62 | -1.4% | +5.5% | +15.3% | +25.9% | +15.8% |

---

## 6. Post-Hoc Forensic Breakdown (Does NOT Override Verbatim `STOP`)

1. **Why `dyn_t4_med` was `-0.037%` (class-composition effect):** After excluding `dv3-pydist-12.tar.gz` (`24.9645%` tar overlap), only 3 corpora remained in `{dynamic, dynamic-multiwave}`:
   - `dv3-x11-terminfo-10.tar.gz` (`1.08 MB` gz): `chunks_kept=1` (handled completely by `DirectC0`, `rf=0`, `-0.0008%`).
   - `dv3-i18n-10.tar.gz` (`4.26 MB` gz): `chunks_kept=5`, `4` extinguished inside the 384 KiB `BridgePhi` probe (`rf=0`, `-0.0369%`).
   - `dv3-big-dyn-multiwave.gz` (`18.16 MB` gz, `18` chunks): `ehalf_late` achieved **`-8.96% / -9.4%` (`t=4`, wall `-3.8%`, `-5.80%` vs `w5_highthread`)**, **`-8.93% / -9.8%` (`t=10`, wall `+4.2%`)**, and **`-8.91% / -9.3%` (`t=16`)**, where `sel_late` and `if1_late` collapsed to `-0.17%..-0.25%` at `t=16`.
2. **`dv3-gradle-bin-14.tar.gz` confirmed Pre-Freeze Reviewer `MAJOR #1` (`L2-lit` false-trigger overhead):**
   - Even though `dv3-gradle-bin-14` is in the `binary` class (`.jar` archives), `8/12` chunks survived past 384 KiB, and `ehalf_late` achieved **`-7.39% / -12.5%` (`t=4`)**, **`-7.59% / -12.2%` (`t=10`)**, **`-7.53% / -12.3%` (`t=16`)**.
   - However, `L2-lit` false-triggered **`bt_calls=48, late_ext=0`**, costing **`+0.41 pp Ir/B`** vs `ehalf` (`-7.80%`) and pushing indicative `t=4` wall time from **`+1.1%` (`ehalf`) to `+11.2%` (`ehalf_late`)** (`+10.17 pp` wall regression!).
   - Similarly on `dv3-gcc-12.tar.gz`, `bt_calls=3, late_ext=0` added **`+0.39 pp Ir/B`** (`+1.02% -> +1.41%`, still `<= +1.5%`).
   - **Actionable engineering lesson for any future branch (NOT refit here):** gate `L2-lit` with exponential cooldown backoff (`64K -> 128K -> 256K -> ...`) and/or a stricter literal-ratio threshold so repeatedly failing binary archives stop rescanning.
3. **`dv3-late-extinct-12.gz` validated `L2-lit` recovery (and exposed a comparator quirk in `eval_disjoint_v3.py`):**
   - Without `L2-lit`, `ehalf` regressed **`+2.71% / +2.5%` (`t=4` wall `+36.3%`)** and **`+2.82% / +2.7%` (`t=10` wall `+39.3%`)**.
   - With `L2-lit`, `ehalf_late` flipped that to **`-1.72% / -0.8%` (`t=4` wall `-2.0%`)**, **`-1.61% / -1.0%` (`t=10` wall `+3.4%`)**, and **`-1.71% / -0.4%` (`t=16`)** (`le=1, bt=1`, `-4.43 pp Ir/B`, `-38.3 pp` `t=4` wall).
   - `eval_disjoint_v3.py:247` checked strict `arm_rf_waits < ehalf_rf_waits`; because `dv3-late-extinct-12` had `3` chunks and `rf` was the last chunk (`rf_waits=0` for both), `0 < 0` evaluated `False` (setting `R2=False`). Waiving that quirk changes `R2` to `True` without altering `STOP`.
4. **Strongest Surviving Mechanism:** `EvenHalf` + `HandoffPriority` (`ehalf` / `ehalf_late`) is the only mechanism that maintains **`-7.4%..-9.0% Ir/B` and `-9.3%..-12.5% DLmw`** across `t=4`, `t=10`, and `t=16` on large surviving-chunk streams (`dv3-big-dyn-multiwave`, `dv3-gradle-bin-14`) without extra heap or Pass-1 `phi` reconstruction overhead.

---

## 7. Non-Promotion Boundary & Recommended Next Step

- **No W6 stack promotion**, **no `fresh`-output competition** (`pay_once_fresh` remains separate), **`Palette-Direct` remains conditional**, **no production merge**, **no physical i9-10900K dispatch**, and **no `ready/*` tags**.
- **Preserved untouched:** `sftok_graft/*`, `sftok_extinct/*`, prior journals, `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, `fast_tables.rs`, root `src/`, root `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`, `research/perf_interface/`, `lean/`.
- **Next step (separate future branch):** If continuing, test `ehalf` + **backoff-gated `L2-lit`** (`64K -> 128K -> 256K` exponential cooldown, plus `late_lit_acc` stored on `TokenStream` per Reviewer `MINOR #4` and `MINOR #3/#5` hygiene) against a multi-chunk `disjoint-v4` suite containing `>= 6` genuinely multi-chunk surviving dynamic corpora, then run physical i9-10900K warm-pool validation before considering any production port.

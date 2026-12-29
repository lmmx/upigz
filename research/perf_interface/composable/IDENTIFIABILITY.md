# Three-Host Identifiability Analysis & Xeon Controls (`S1`–`S5`)

**Status:** `HOLD` | **`#39` Archive:** `INVALID` | **Calibration Map:** `{}` (empty)

This document establishes what can and cannot be identified from structural inventories and cloud VM development controls without physical hardware calibration, synthesizing:
- **Host 1 (EPYC VM, CP56–CP71 recovered):** 5-vCPU AMD EPYC VM with a 4-CPU cgroup quota (`400000 100000`), no exposed SMT sibling pairs (`16,752` recovered records across 11 studies including W6 `v5/sections`).
- **Host 2 (Xeon VM, CP74–CP75 independent controls):** 4-vCPU Intel Xeon @ 2.00 GHz (Skylake-SP/Cascade Lake, family 6 model 85), verified L1d/L2 sibling pairs `[[0, 1], [2, 3]]` (32 KiB 8-way L1d, 1 MiB 16-way L2 per pair, 38.5 MiB 11-way 28-slice complex-hashed L3), Linux `6.18.65`, THP `madvise`, no cgroup quota (`6,816` records from `6,240` one-shot children).
- **Host 3 (`#39` i9-10900K, spent `INVALID` diagnostic only):** 10-core / 20-thread physical desktop (`2,712` phase rows), strictly excluded from calibration and training; used solely as zero-parameter directional/regime falsification evidence.

---

## 1. Algebraic Rank & Collinearity Audit (18 Deterministic Design Features)

Deterministic deduplication of treatment vectors (`identifiability.design_identifiability`) exposes exact structural confoundings in the recovered CP56–CP71 traces and verifies that the preregistered Xeon controls break every null-space relation:

| Dataset (Arm A) | Unique Designs | Active / 18 | Unexercised | Rank | Nullity | Condition No. | Key Collinearities / Null Vectors |
|---|---:|---:|---:|---:|---:|---:|---|
| EPYC `panel_vm` | 29 | 16 | 2 | 12 | **4** | `inf` | `4*chains_per_lane == 1 + colliding_peers`; team staging fixed at `n=4`; `kacqs`/`kbursts` dependent; `smt_packed_x_mops` & `out_alloc_kops` unexercised |
| EPYC `return_path` | 19 | 8 | 10 | 6 | **2** | `inf` | `mult_mops`, `kbursts`, `structural_kacqs` exact collinear (`|cos|=1.0`); `chains_per_lane` vs `colliding_peers` `|cos|=0.983` |
| EPYC `rotation` (centered) | 4 | 5 (2 var) | 13 | 2 | 0 | `1.0` | Exact orthogonal 2×2 factorial on `cross_cpu_kbursts` and `expected_unprod_kwakes` |
| EPYC `combined` | 43 | 16 | 2 | 14 | **2** | `inf` | `3*(stage_mb - serial_mb) + rewrite_mb == concurrent_bw_x_mb` (`0.0` raw residual); `kacqs`/`kbursts` null; `chains`/`colliding` `|cos|=0.993`; `smt` & `out_alloc` unexercised |
| **Xeon `S1`–`S5` (preregistered & realized)** | **120** | **18** | **0** | **18** | **0** | **`15.804`** | **Full rank `18/18`, `nullity=0`, `max |cos|=0.9627`; clean-ratio 113-cell subset also retains exact rank `18/18`** |

---

## 2. Four-Tier Identifiability Matrix Across All Three Hosts

Consistency across [`identifiability.py`](identifiability.py), [`models.py`](models.py), and [`interface.py`](interface.py) yields **2 Tier-1**, **4 Tier-2**, **1 Tier-3**, and **7 Tier-4** classifications:

| Tier | Mechanism / Contrast | EPYC VM | Xeon VM (`S1`–`S5`) | `#39` i9 (Diagnostic) | Interface Contract |
|---|---|---|---|---|---|
| **Tier 1** | `accounting.wall_occupancy_identity` | `raw/4/short` fails closure (`exit/plain = 2.86x`) | Linux 6.18.65 closes `raw/4/short` (`0.9879x`, `0` closure failures; `5` zero-entry arm-`X` threads) | `raw/4/short` fails closure (`exit/plain = 2.46x`) | Exact `wall = cpu / occ` only under `clock_closure_status == "verified"`; must be verified on every kernel |
| **Tier 1** | `commit.wait_overlap_nonadditivity` | W6 `v5/sections` (256 KiB): `wait_sum/span > 1.0` on `26/26` pairs (median `1.51x`), `held = 49.0%` of post-C0 span, observer `+10.2%` | `S4` `n=4 128K`: `occ` drops `1.77 -> 1.06` while wall rises `1.67x` | `inside` wall rises `1.50x`/`2.37x` while CPU drops `0.83x`/`0.37x` | Aggregate thread wait sums overlap and are never additive to elapsed wall |
| **Tier 2** | `first_use.page_first_touch_gt_rewrite` | `base 2w`: wall `6.50x`, CPU `5.61x` (`24/24`) | `base 2w`: wall `4.33x`, CPU `4.89x` (`24/24`); `huge 2w`: wall `6.15x`, CPU `4.37x` (`23/24`) | `base 4w`: wall `2.69x`, CPU `2.77x` (`24/24`) | Portable `+1` sign on wall and CPU |
| **Tier 2** | `signalling.broadcast_cpu_gt_signal_cpu` | `20w/4-lane`: CPU `5.96x` (`24/24`) | `n=3 ded 1.70x`, `n=3 shared 2.00x`, `n=12 ded 2.76x`, `n=12 shared 4.09x` (all `24/24`) | `20w` short `9.98x`, long `3.15x` (`24/24`) | Portable `+1` sign on CPU whenever unproductive wakes > 0 |
| **Tier 2** | `commit.inside_wall_gt_outside_wall` | `4w 32K`: wall `1.51x` (`22/24`) | `6/6` positive (`1.20x`–`1.67x`) across `n=2/4`, `32K/128K`; `occ` drops on all 6 | `4w 1.50x` (`23/24`), `20w 2.37x` (`24/24`) | Portable `+1` wall sign and negative occupancy delta when serializing positive staging bytes |
| **Tier 2** | `signalling.unicast_cross_cpu_occupancy_drop` | `n=1 occ 1.0005 -> n=4 0.7722` | `n=1 shared 0.986 -> same_core 0.871, cross_core 0.869, n=3 ded 0.731` | `n=1 1.0004 -> n=4 0.9504, n=20 0.4960` | Portable occupancy depression `< 1.0` on cross-CPU unicast handoffs |
| **Tier 3** | `first_use.return_to_chain_excess` | `20w t=1 priv/lane`: wall `8.11x` (`t=0 1.03x`), collinear `|cos|>0.98` | `n=20 t=1`: `aligned/lane 1.33x`, `staggered/lane 1.31x`, `t=0` invariance `True` | Unmeasured in `#39` | Host-local only; requires same-host `t=1` anchor within `<=15%` A/A MAD and `<=20%` half-drift |
| **Tier 4** | `first_use.capacity_vs_set_index_conflict` | Confounded (`panel_vm` nullity `4`, `|cos|=0.993`) | Locally deconfounded on Skylake-SP: `staggered/aligned = 1.0265x` wall / `1.0286x` CPU (`H2_CAPACITY_DOMINATED`) | Unmeasured | **Refused cross-host**: microarchitecture-specific (Skylake-SP complex-hashed L3 does not refute linear-indexed LLC conflict on other hosts) |
| **Tier 4** | `signalling.broadcast_minus_signal_wall` | `20w/4-lane`: wall `2.67x` (`24/24`) | **Single-host sign flip:** `n=3 ded 0.9394x` (`6/24`, negative) vs `n=3 shared 1.4330x` (`23/24`) vs `n=12 shared 2.3228x` (`24/24`) | `20w` short `0.80x` (`7/24`), long `0.62x` (`0/24`) | **Refused**: flips sign on a single host depending on oversubscription & issuer sharing |
| **Tier 4** | `commit.inside_minus_outside_cpu` | `4w 32K`: CPU `1.10x` (`18/24`, KVM futex dominates) | Monotonic traffic convergence: `n=2 packed 32K 1.2661x -> 128K 1.1788x -> n=4 32K 1.0993x (tie) -> 128K 1.0581x (tie)` | `4w 0.83x` (`0/24`), `20w 0.37x` (`0/24`, concurrent BW stall dominates) | **Refused**: futex overhead vs concurrent memory-bandwidth stall crossover |
| **Tier 4** | `signalling.cross_cpu_wake_wall_direction` | `ded/shared 1.35x`, `4v1 t=0 2.41x` | `n=1 same_core/shared 3.48x`, `cross_core/shared 3.43x` (`cross/same = 1.02x` → KVM IPI dominates, not L1/L2 bounce); `n=3 ded/shared 1.63x` | `signal/4096/4 vs 1 = 0.9426x` (`2/24` negative: preemption relief beats wake latency) | **Refused**: same-CPU preemption relief competes with cross-CPU IPI wake cost |
| **Tier 4** | `commit.allocate_minus_inside` | `4w`: wall `0.99x` (`12/24` tie) | `24` contrasts (`12` in-lock + `12` out-of-lock) span `[0.87x, 1.04x]` (`in_alloc/inside [0.94x, 1.04x]`): `1` resolved negative (`n2_spread_s32768_out_alloc_over_out 0.8691x`, `7/24`), `23` ties | `20w` short `1.11x` (`18/24` `+1`) vs `20w` long `0.95x` (`10/24` tie) | **Refused**: allocator tcache/arena/mmap regime flips sign across workloads and hosts |
| **Tier 4** | `occupancy.smt_packed_vs_spread` | Unexercised | `2w walk` wall `1.0078x` (tie) / CPU `1.0114x`; `S4` packed/spread wall in `[0.90x, 1.03x]` (ties) | Flips with footprint: `128K` `1.53x` (`24/24`) vs `8M` `0.94x` (`0/24`) | **Refused**: depends on working set vs shared-core cache/execution resources |
| **Tier 4** | `observability.unclosed_short_exit_cpu` | `raw/4/short` loses `>50%` CPU (`2.86x`) | Linux 6.18.65 closes `raw/4/short` (`0.9879x`) but emits `5/7,200` zero-entry arm-`X` threads | `raw/4/short` loses `>50%` CPU (`2.46x`) | **Refused** whenever `clock_closure_status != "verified"` |

---

## 3. Preregistered Xeon VM Results (`H1`–`H6`) & Honest Negatives

Executed once (`741.2s`, `6,240` children, `6,816` records, `0` throttled blocks, `0` accounting failures, `0` coverage failures) from CP74 `b5b3d0b`:

- **H1 (Clock Closure):** Unlike the older EPYC and `#39` kernels, Linux `6.18.65` closed `S1_closure/raw/4/short` (`plain cpu/loops = 1.3038`, `exit/plain CPU = 0.9879`, `0` true closure failures). Unexpectedly, `5` of `7,200` freshly launched `S1_closure/yield` arm-`X` threads reported `CLOCK_THREAD_CPUTIME_ID == 0` on immediate thread entry while `leave` (`293 µs–2.57 ms`) and `threads == sum(leave) - sum(entry)` closed identically.
- **H2 (First-Use Deconfounding):** Passed `t=0` invariance (`[0.973x, 1.054x]`) and classified cleanly as `H2_CAPACITY_DOMINATED` on Skylake-SP (`n=20, t=1`: `staggered/aligned = 1.0265x` wall / `1.0286x` CPU; `staggered/lane = 1.3089x` wall / `1.3242x` CPU).
- **H3 (Prospective 5-Tour Composition on Unseen Seed `7402`) — Honest Negative Exposed:**
  - `M1`/`M3` cut CPU median error in half vs `M0` (`22.65%` → `11.28%`), and `M3` automatically abstained (`ABSTAIN_NOISE`) on `20/aligned/wall` (`-36.35%`) and `20/staggered/wall` (`-32.46%`) using only the `t=1` anchor's A/A MAD (`0.1516` and `0.1642` > `0.15`), cutting predicted worst wall error from `51.94%` (`M0`) / `36.35%` (`M1`) to `17.70%`.
  - **Honest negative:** On CPU, `n=20 aligned t=5` and `n=20 staggered t=5` still suffered `-32.43%` and `-28.08%` errors under `M1`/`M3`. Forensic block analysis revealed this was **not** sleeping-thread L2 eviction: across blocks `0–8`, `n=20 aligned t=5` ran at `65.33 ms` CPU (`-13.9%`, matching `n=20 lane`'s `-13.7%`), then experienced a **+57% chronological bimodal shift starting at block 9** (`blocks 9–23 = 102.73 ms`, `half_drift = 38.6% CPU / 48.8% wall`; `staggered`: `67.35 -> 97.14 ms`, `drift = 24.2% CPU / 25.2% wall`, while `lane` stayed flat at `58.60 -> 59.34 ms`, `drift = 2.5%`). This motivated adding the explicit CP62 `20%` `anchor_half_drift` stability guard to `ComposableInterface.compose_tours()`.
- **H4 (Signalling Dual-Channel Asymmetry):** Proved a **single-host wall sign flip** on `broadcast - signal` (`n=3 dedicated = 0.9394x` vs `n=3 shared = 1.4330x` vs `n=12 shared = 2.3228x`) while broadcast CPU stayed strictly `> 1.0x` on all 4 regimes (`1.70x–4.09x`, all `24/24`). Also proved `n=1 cross_core (0->2) / same_core (0->1) = 1.0160x` wall (`0.9726x` CPU) against `3.48x`/`3.43x` over `shared (0->0)` — isolating the 3.4× cloud-VM unicast wake penalty to **KVM inter-vCPU IPI/reschedule overhead**, not L1/L2 cache-line bouncing.
- **H5 (Serialized Commit & Crossover):** Confirmed `6/6` prospective `inside > outside` wall ratios (`1.20x–1.67x`) and `6/6` occupancy drops, `stage_bytes = 0` parity, and monotonic convergence of `CPU(inside)/CPU(outside)` from `1.266x` (`n=2 packed 32K`) down to `1.058x` (`n=4 128K`), directly bridging EPYC futex dominance toward `#39` bandwidth-stall dominance.
- **Xeon Cloud VM Quality Failures (Why Cloud VMs Cannot Release `HOLD`):**
  - `quality_pass = False` with `179` failures (`136` wall / `43` CPU; `99` wall / `20` CPU across `S1`–`S4`; `37` wall / `23` CPU in `S5_pages`), `0` accounting failures, `0` coverage failures, and `0` throttled blocks.
  - **Real Linux kernel carryover artifact in `S5_pages` (`5` total ratio failures, `4` in `S5_pages`):** On `S5_pages/huge/first`, the first child of every mirrored `A`/`B` pair paid Linux THP compaction (`292.67 ms` median on `spread`, `210.52 ms` on `packed`), while the back-to-back second child immediately reused the freed order-9 hugepages (`42.07 ms` on `spread`, `35.08 ms` on `packed`), causing `B/A` ratios of `4.49x` wall / `5.02x` CPU (`spread`) and `1.90x` / `1.97x` (`packed`). Retaining all `179` failures transparently reinforces the CP71 hardware calibration `HOLD`.

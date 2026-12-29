# Preregistered Independent Xeon VM Development Controls (S1-S5)

**Scope: Cloud/VM development controls only. Preserve #39 INVALID and CP71 calibration HOLD.**
No workstation dispatch, no hardware calibration release, no decoder change, no retries, and no sample trimming. All hypotheses, gates, and schedules below are committed and pushed remotely **before** executing `xeon_controls.py collect`.

## Host and Topology Separation

The recovered CP56-CP71 development traces ran on a 5-vCPU AMD EPYC VM with a 4-CPU quota (`400000 100000`) and no exposed SMT sibling pairs. This independent control suite runs on a distinct 4-vCPU Intel Xeon VM (Skylake-SP/Cascade Lake, family 6 model 85) with two verified L1/L2-sharing sibling groups (`[[0, 1], [2, 3]]`, 32 KiB 8-way L1d and 1 MiB 16-way L2 per pair, 38.5 MiB 11-way 28-slice complex-hashed L3), 4 KiB base pages, THP `madvise`, and no cgroup CPU throttling quota.

## Why These Five Orthogonal Controls

CP72's deterministic algebraic rank audit (`identifiability.py`) proved that the combined recovered EPYC VM traces have **2 unexercised mechanisms** (`occupancy.smt_packed_x_mops` and `inherent.out_alloc_kops`), **nullity = 2** across the 16 active deterministic features (rank 14/16), exact nullity on `first_use` in `panel_vm`, and severe near-collinearity (`|cos| > 0.99`) between `chains_per_lane` and `colliding_peers`:

1. `inherent.out_alloc_kops` was unexercised (no study ran dynamic `malloc/free` outside mutual exclusion).
2. `inherent.stage_mb`, `commit.serial_mb`, `inherent.rewrite_mb`, and `occupancy.concurrent_bw_x_mb` are linearly dependent because team staging only ran at fixed `n = 4`.
3. `commit.structural_kacqs` and `signalling.kbursts` are linearly dependent at fixed burst width.
4. `occupancy.smt_packed_x_mops` was never exercised on the EPYC VM.
5. `first_use.chains_per_lane_x_msteps` and `first_use.colliding_peers_x_msteps` were exact-null in `panel_vm` and near-collinear (`|cos| > 0.99`) in `return_path` because every 2 MiB hugepage chain started at offset 0.

The five controls below break **every** null-space vector simultaneously and are verified by `xeon_controls.py plan` to achieve **exact full algebraic rank across all 18/18 deterministic design features (`nullity = 0`)** before any timed sample is collected.

## Study Grid (24 Mirrored Blocks, 12 Order Pairs, 108 Cases, 6,240 Children)

Seed `7400`, adjacent randomized arm replicas reversed on odd blocks, fresh process per child.

* **S1 — Clock Closure Gate (`../../stable/cpu/probe.c`, unchanged; 14 cases × 4 arms = 56 children/block):**
  `raw` at `0, 1, 4` workers and `yield` at `1, 2 (spread [0,2] / packed [0,1]), 4` workers, short (`65,536 × 16` waves) and long (`524,288 × 4` waves), arms `A, B, E, X`. Verifies whether the Xeon kernel exhibits short-worker exit CPU undercount before trusting CPU clocks.
* **S2 — Cache First-Use Deconfounding (`firstuse_probe.c`; 4 walk × 3 + 24 queue × 2 = 60 children/block):**
  Verified 2 MiB THP 128 KiB chains (2,048 64-byte lines, SplitMix64 closed full cycle).
  * Standalone walk controls (`walk`, 2²² steps, seed `7403`, arms `A, B, O`): 1 solo, 2 spread (`[0,2]`), 2 packed (`[0,1]`), 4 all lanes, with disjoint 128 KiB slots per lane (`colliding_peers = 0`).
  * Single-ticket queue (`K = 4,096`, 100 warm, 400 measured, seed `7401` for `t ∈ {0, 1}`, disjoint seed `7402` for `t = 5`, arms `A, B`) across:
    * `aligned` (offset `0` inside each worker's 2 MiB page — replicates CP62/CP68 layout)
    * `staggered` (offset `(id % 16) × 128 KiB` — identical `chains_per_lane`, identical footprint, identical 2 MiB THP backing, reduces `colliding_peers` from `n - 1` to `0` at `n = 8` and `1` at `n = 20`)
    * `lane` (shared single chain per lane at staggered offset, `colliding_peers = 0`)
    at `n ∈ {8, 20}` plus `n ∈ {1, 4}` aligned references.
* **S3 — Signalling Deconfounding (`signal_ctrl.c`; 12 cases × 3 arms = 36 children/block):**
  `K = 4,096`, 240 warm, 1,800 measured (divisible by `3`, `12`, and `EVERY = 200`), arms `A, B, O`:
  * `n = 1` signal: `shared` (`issuer=0, worker=0`, `cross_cpu=0.0`), `same_core` (`issuer=0, worker=1`, shared L1/L2, `cross_cpu=1.0`), `cross_core` (`issuer=0, worker=2`, separate L1/L2, `cross_cpu=1.0`).
  * `n = 3` (un-oversubscribed on `[0,1,2]`) and `n = 12` (4× oversubscribed on `[0,1,2]`): `signal` vs `broadcast` × `shared (issuer=0)` vs `dedicated (issuer=3)`, plus `direct` targeted-wakeup control at `n = 3` shared.
  * Preserves EPYC `waiting == n` condition-wait release semantics for direct protocol parity (early release can coalesce broadcast wakes across bursts when `K = 4,096`).
* **S4 — Serialized Commit, Allocation, Bandwidth & SMT (`commit_ctrl.c`; 48 cases × 2 arms = 96 children/block):**
  `K = 4,096`, 120 warm, 480 measured, seed `7404`, arms `A, B`:
  Full factorial over `policy ∈ {outside, outside_alloc, inside, inside_alloc}` × `stage_bytes ∈ {0, 32768, 131072}` × `(n=1 solo, n=2 spread [0,2], n=2 packed [0,1], n=4 all4)`.
  Note on allocator regimes: `stage_bytes = 0` (`malloc(64)`) probes glibc lock-free `tcache`; `32768` probes ptmalloc2 arena allocation; `131072` crosses glibc's initial `M_MMAP_THRESHOLD` during warmup before settling into arena reuse (consistent with `allocate - inside` being Tier-4).
* **S5 — Page Phases (`../../independent_i9/probe.c`, unchanged; 6 cases × 2 arms = 12 children/block):**
  `base` and `huge`, contiguous (`0`) and striped (`1`) at `n = 2` spread (`[0,2]`), plus contiguous packed (`[0,1]`), keeping `first`, `rewrite`, and `unmap` strictly separate.

## Preregistered Falsifiable Hypotheses (Frozen Before Collection)

1. **H1 (Clock Closure):** Tests whether this Xeon Linux kernel reproduces auto-reap exit tail loss (`S1 raw/4/short` plain `cpu/loops < 0.85` and `E/A CPU > 1.15`, recovered by `yield`). Expected closure failures on `S1 raw/4` are tracked separately from unexpected quality failures while preserving honest `quality_pass` reporting.
2. **H2 (Cache First-Use on Skylake-SP Xeon):**
   * *Microarchitectural scope caveat:* On Skylake-SP Xeon, each 128 KiB chain already fills 2 ways of all 1,024 L2 sets (64 KiB/way, 16-way 1 MiB L2), and the 38.5 MiB 28-slice L3 uses a complex address hash. At `n = 20` on 4 vCPUs (2 shared L2s), 10 workers share each 1 MiB L2 (`1.25 MiB > 1 MiB L2`). Thus `staggered` vs `aligned` on Xeon directly tests whether 2 MiB offset aliasing exists on Skylake-SP and isolates shared-L2 capacity eviction (`1.25 MiB > 1 MiB`), **without** refuting linear-indexed 2 MiB/way L3 conflict on AMD EPYC CP68.
   * *Zero-tour invariance check:* At `t = 0`, `staggered / aligned` and `aligned / lane` at `n ∈ {8, 20}` should stay near unity (`[0.85, 1.15]`).
   * *First-tour (`n = 20, t = 1`) classification:*
     * `H2_BOTH_CAPACITY_AND_SET_CONFLICT`: mirrored spread `[pair3, pair10]` of `staggered / aligned` strictly below `1.0` AND mirrored spread of `staggered / lane` strictly above `1.0`.
     * `H2_CONFLICT_DOMINATED`: `staggered / aligned` median `< 0.70` and `staggered / lane` includes `1.0`.
     * `H2_CAPACITY_DOMINATED`: `staggered / aligned` median in `[0.85, 1.15]` AND `staggered / lane` median `> 1.25`.
     * Otherwise `H2_INTERMEDIATE_OR_MIXED`.
3. **H3 (Prospective Tour Composition on Unseen Seed `7402`):** Frozen `M0..M3` evaluated without editing `models.py` on S2's 8 unseen 5-tour cells using anchor-only (`t=1`) inputs. Tests whether `M1`/`M3` strictly beat `M0` on both wall and CPU median absolute error, and checks whether rejected `M2_OccScaledHeuristic` again mis-scales low-error single-active cells.
4. **H4 (Signalling Dual-Channel Asymmetry):**
   * Unproductive broadcast wakes strictly inflate CPU at BOTH `n = 3` (un-oversubscribed) and `n = 12` (oversubscribed).
   * Broadcast wall penalty is strictly larger when oversubscribed (`n = 12`) than un-oversubscribed (`n = 3`), testing Tier-4 oversubscription regime dependence on a single host.
   * Separately measures `same_core` (`0->1`) vs `cross_core` (`0->2`) vs `shared` (`0->0`) unicast handoffs, `dedicated` vs `shared` at `n = 3, 12`, and `direct` targeted wakeup vs shared `signal`.
5. **H5 (Serialized Commit, Allocation & BW-vs-Futex Crossover):**
   * At `stage_bytes = 0`: `inside / outside` wall stays near parity (pure lock-code control).
   * At `stage_bytes ∈ {32768, 131072}` and `n ∈ {2, 4}`: `inside` wall > `outside` wall and `occ(inside) < occ(outside)` (prospective Tier-2 test on a third host!).
   * `outside_alloc / outside` isolates out-of-lock allocator cost separately from `inside_alloc / inside`.
   * Tracks `CPU(inside) / CPU(outside)` across `stage_bytes = 0 -> 32 KiB -> 128 KiB` and `n = 1 -> 2 -> 4` to test whether concurrent streaming drives the CPU ratio downward as memory traffic increases.
6. **H6 (Prospective Model Scorecard & Fair Linear Negative Controls):** Evaluate frozen `M0..M3` prospectively on all new Xeon directional contrasts (with within-block paired sign resolution) and test frozen EPYC-trained `M4_FairRidge` and `M4_FairNNLS` cross-host on unseen Xeon observations.

## Quality Gates

Retain CP62's exact quality rules: zero major faults, dual-clock consistency, `<= 2/24` accounting misses, 15% MAD, 20% chronological and alternating half gaps, `[0.85, 1.15]` observer/replica medians, `<= 8.5%` median absolute B/A error, 15% p90 tail warnings, and zero throttle increments. Retain all failures honestly; both output maps (`calibration`, `paired`) remain empty regardless of outcome.

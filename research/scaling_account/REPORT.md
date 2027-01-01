# Scaling Account for `upigz 0.1.5` and Candidate `AB2`

- **Branch:** `research/0-1-5-scaling-account`
- **Baseline:** published `upigz 0.1.5` (`3ef810bc7281f93f2b152947dc03e63` / `src` tree `e41cd979e57fbaff517f6beaa05e81945743b290`, `Cargo.toml` `dbc01602d098dcf8d4bc24ee12807760b75cf6d3`, `Cargo.lock` `64728021f4123b0b0f37920d44c53de356477eec`)
- **Frozen scaling account & prospective prediction:** commit `dc035f9f710b04cd27382df40efdf84eade10503` (committed before any `src/` edits)
- **Status:** Complete research handoff — **no i9 workstation slot queued** (`bench/workstation-queue.txt` untouched, no `ready/*` tag, `master` untouched). Independent review required before any i9 qualification run.

---

## 1. Executive Summary & Verdict

### Why short `wd-256` peaks near 16 workers while long `wd-race` peaks near 19 (and drops at 20)

Three mechanisms combine in published `0.1.5`:

1. **21-on-20 streaming oversubscription cliff (`stream.rs`):** Published `0.1.5` spawns `threads` worker helpers *plus* the calling thread (`threads + 1` runnable threads). At `T=2`, effective CPU already exceeds 2.0 (`2.054` on `wd-race`, `2.057` on `silesia`). At `T=19` (`20` runnable threads) streaming fits 1:1 on the i9's 20 logical CPUs; at `T=20` (`21` threads), total CPU stops rising (`+0.01%` `wd-256`, `-0.49%` `wd-race`, `+0.44%` `silesia`) while effective CPU crashes (`18.19 -> 17.06` on `wd-race`, `-5.73%` throughput `12.955 -> 12.213 GB/s`; `15.77 -> 15.12` on `wd-256`, `-4.09%` `10.645 -> 10.210 GB/s`; `silesia -1.66%`). By contrast, `fresh.rs` already spawns `threads - 1` helpers (`20` total) and rises monotonically through `20T` on all three corpora.
2. **Universal SMT contention (`T=10 -> 19`):** On i9, `CPU(T)/CPU(10)` climbs linearly at `+5.90%` to `+6.31%/thread` (`1.51–1.55×` at `19T`) identically across `wd-256`, `wd-race`, and `silesia`, and across both `stream` and `fresh`. Effective SMT throughput grows only `~1.16×` at `16T` to `~1.24×` at `19T` (`~+1.4%/thread` marginal wall gain from `16T` to `19T`).
3. **File-length-independent exposed waits + tail/ramp imbalance:** Non-imbalance exposed waits (`other_wait`: Phase-0 `find_chunks` barrier, full-file `another_member` scan, 2× thread-scope `clone3` spawns totaling `39` threads at `20T`, cold `mmap_lock` page faults `5,494 -> 9,097`, and lock/condvar wakes) are nearly constant across file length: `1.84 / 2.75 / 2.64 ms` on `wd-256` vs `1.41 / 2.54 / 2.88 ms` on `wd-race` at `10/16/19T`. Combined with pipeline ramp/drain imbalance (`7.87%` on 153-chunk `wd-256` vs `1.57%` on 744-chunk `wd-race` at `19T`), total exposed gaps consume **17.0%** of `25.2 ms` `wd-256` wall time at `19T` versus **4.3%** of `103.6 ms` `wd-race` — eroding the thin `16 -> 19/20T` SMT margin on short files so `release-v2`'s sparse grid peaks at `16T = 10.655 GB/s` vs `20T = 10.645 GB/s`.

### Honest Verdict Against the Decision Bar (`≥10%` peak throughput or substantial CPU/RAM reduction at unchanged speed)

- **Primary Wikidata (`wd-256`, `wd-race`) 19T peak:** **Does NOT reach `≥10%` with non-excluded scheduling, redistribution, or topology-admission work.** At `19T`, `wd-race` already runs at `95.7%` effective occupancy (`18.19 / 19`) and SMT contention is flat at `+6%/thread`. Candidate `AB2` is forecast at `+6.8–9.6%` vs `20T` (eliminating the 21-on-20 cliff and Phase-0 barrier) and **`+3.6–5.1%` vs `19T` peak**. No non-excluded policy/scheduling change can add `≥10%` on top of `95.7%` occupancy without reducing core entropy-decoding work.
- **Secondary Silesia and large-block workloads:** **`AB2` clears the bar decisively.** Across all `18/18` `silesia` `10T/16T/20T` cells (3 contracts × Layouts D & J), VM paired A/B measures **`wall_r = 0.8434–0.9133` (`+9.5%` to `+18.6%` faster; `stream` `+11.5%` to `+18.6%`)** and **`cpu_r = 0.8285–0.9121` (`-8.8%` to `-17.2%` CPU)** at unchanged RSS (`0.9930–1.0018`), corroborated deterministically by Cachegrind `silesia 10T`: **`Ir -176.9M (-3.4%)`, `Bcm -10.97M (-31.9%)`, `LLdm -1.03M (-35.9%)`**.
- **Handoff recommendation:** **No i9 slot is queued automatically.** An independent reviewer should decide whether to (a) qualify `AB2` on i9 for eliminating the 20T streaming oversubscription cliff + large-block Silesia speedup (`0` regressions across 76 A/B cells and `132/132` parity checks), or (b) stop here if only `≥10%` on the primary Wikidata `19T` peak justifies a release slot.

---

## 2. Measured 5-Component Scaling Account for Published `0.1.5`

All i9 numbers come from SHA-256-verified `origin/evidence` (`4bc2730a799e22d4bca6ed25a292f116414dfcad`) bundles recorded in [i9_scaling_account.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/i9_scaling_account.json):
- `i9-compete-0-1-5/20261231T232454Z.tar.gz` (`4b57e360...`)
- `i9-release-0-1-5-v2/20261231T203633Z.tar.gz` (`21c9ea08...`)
- `i9-qual-0-1-5/20261231T183427Z.tar.gz` (`e532f7f2...`)

### 2.1 i9 Streaming Decomposition (`10/16/19/20T`)

| Corpus | T | Wall (ms) | GB/s | CPU (ms) | SMT `CPU/CPU(10)` | Total gap | Sim. imbalance | Non-imb. `other_wait` | RSS (MiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` (153 ch) | 10 | 28.96 | 9.269 | 263.8 | 1.000× | 2.58 ms (8.9%) | 2.79% (0.74 ms) | 1.84 ms | 59.38 |
| `wd-256` (153 ch) | 16 | 26.31 | 10.202 | 358.7 | 1.360× | 3.89 ms (14.8%) | 5.11% (1.15 ms) | 2.75 ms | 65.35 |
| `wd-256` (153 ch) | 19 | 25.21 | 10.645 | 397.5 | 1.507× | 4.29 ms (17.0%) | 7.87% (1.65 ms) | 2.64 ms | 67.22 |
| `wd-256` (153 ch) | 20 | 26.29 | 10.210 | 397.6 | 1.507× | 6.41 ms (24.4%) | 8.14% (1.62 ms) | 4.79 ms | 67.91 |
| `wd-race` (744 ch) | 10 | 125.14 | 10.725 | 1229.1 | 1.000× | 2.23 ms (1.8%) | 0.66% (0.81 ms) | 1.41 ms | 208.39 |
| `wd-race` (744 ch) | 16 | 109.96 | 12.205 | 1696.8 | 1.381× | 3.91 ms (3.6%) | 1.30% (1.38 ms) | 2.54 ms | 214.69 |
| `wd-race` (744 ch) | 19 | 103.60 | 12.955 | 1884.1 | 1.533× | 4.43 ms (4.3%) | 1.57% (1.56 ms) | 2.88 ms | 216.52 |
| `wd-race` (744 ch) | 20 | 109.89 | 12.213 | 1875.0 | 1.525× | 16.14 ms (14.7%) | 1.80% (1.69 ms) | 14.46 ms | 217.42 |
| `silesia` (260 ch) | 10 | 51.10 | 4.148 | 463.8 | 1.000× | 4.72 ms (9.2%) | 3.63% (1.68 ms) | 3.04 ms | 94.12 |
| `silesia` (260 ch) | 16 | 47.89 | 4.426 | 634.7 | 1.369× | 8.22 ms (17.2%) | 7.06% (2.80 ms) | 5.42 ms | 101.75 |
| `silesia` (260 ch) | 19 | 45.92 | 4.616 | 699.3 | 1.508× | 9.12 ms (19.9%) | 11.09% (4.08 ms) | 5.03 ms | 104.29 |
| `silesia` (260 ch) | 20 | 46.70 | 4.539 | 702.4 | 1.515× | 11.58 ms (24.8%) | 11.65% (4.09 ms) | 7.49 ms | 105.21 |

`wd-race:fresh` (`threads - 1` helpers) scales monotonically to `20T = 10.634 GB/s` (`eff_cpu = 19.34`, `96.7%` occ), `wd-256:fresh` to `20T = 9.031 GB/s` (`eff_cpu = 17.32`), and `silesia:fresh` to `20T = 4.557 GB/s` (`eff_cpu = 16.88`). The `release-v2` sparse grid on `wd-256:stream` measured `16T = 10.6547 GB/s` vs `20T = 10.6448 GB/s`.

SMT slope `10 -> 19T` (fraction of `CPU(10)` per added thread): `wd-256:stream = +5.90%`, `wd-256:fresh = +6.31%`, `wd-race:stream = +6.20%`, `wd-race:fresh = +5.91%`, `silesia:stream = +6.00%`, `silesia:fresh = +5.94%`.

### 2.2 The Five Scaling Components

1. **Useful work & chunk cost distributions** ([chunk_distributions_0_1_5.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/chunk_distributions_0_1_5.json)):
   - `wd-256` `256 KiB` (153 chunks): `p1_sum = 349.09 ms` (`CV = 0.082`, `max/mean = 1.65`), `replay_sum = 117.92 ms`, `find_no_om = 18.60 ms`, `find_om = 22.37 ms` (`another_member` `+3.77 ms`).
   - `wd-race` `256 KiB` (744 chunks): `p1_sum = 1633.78 ms` (`CV = 0.138`, `max/mean = 2.62`), `replay_sum = 545.08 ms`, `find_no_om = 87.72 ms`, `find_om = 113.64 ms` (`another_member` `+25.91 ms`).
   - `silesia` `256 KiB` (260 chunks): `p1_sum = 449.82 ms` (`CV = 0.192`, `max/mean = 1.40`), `replay_sum = 155.93 ms`, **`find_no_om = 229.74 ms` (51.1% of Pass 1!)**, `find_om = 239.20 ms` (`another_member` `+9.46 ms`).
   - `silesia` `1024 KiB` (65 chunks): `find_no_om = 55.78 ms` (`4.1×` less finder CPU than `256 KiB`), `p1_sum = 453.46 ms`.
2. **Load imbalance:** Low chunk variance (`CV = 0.082–0.192`) leaves little room for work redistribution. Tail/ramp imbalance scales as `~1/n_chunks`: `7.87%` on `wd-256` (153 ch) vs `1.57%` on `wd-race` (744 ch) at `19T`.
3. **Exposed waits** ([stage_traces_0_1_5.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/stage_traces_0_1_5.json)):
   - Live VM stage tracing shows `find_chunks` barrier takes `5.3–5.9%` of total VM wall on `wd-256` (`10–20T`) and **`21.6–23.8%` on `silesia`** (`63.8–74.8 ms`).
   - `strace -f -c` on `0.1.5` at `20T` records `39 clone3` calls (2 thread scopes: finder + pipeline), `170–181 mmap` calls, and `6,380` (`wd-256`) / `9,719` (`silesia`) `futex` calls.
   - Note: `0.1.5` also incurs cold `mmap_lock` minor faults (`5,494 -> 9,097` on `wd-256`, `10,304 -> 14,281` on `silesia` from `10 -> 20T`).
4. **SMT contention & 21-on-20 cliff:** Linear `+5.9–6.3%` CPU/thread across `10 -> 19T` on all workloads, plus the `20T` cliff (`+14.46 ms` `other_wait` jump on `wd-race`, `+4.79 ms` on `wd-256`, confirmed by controlled VM `taskset` `N` vs `N+1` checks).
5. **Cache/memory traffic & the `silesia` `9T -> 10T` regression** ([cachegrind_0_1_5.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/cachegrind_0_1_5.json)):
   - `wd-256` `9T (1 MiB) -> 10T (256 KiB)`: `LLdm` drops **3.6×** (`6.15M -> 1.70M`), RSS drops `99.38 -> 59.38 MiB`, driving **`+24.0%` throughput** at `-0.75%` CPU.
   - `silesia` `9T (1 MiB) -> 10T (256 KiB)`: `LLdm` drops `4.98M -> 2.89M` and RSS drops `133.88 -> 94.12 MiB`, **but `Bcm` explodes `+57.4%` (`21.82M -> 34.35M`, `+12.53M` branch mispredicts)** from `find_chunks` calling branching `precode_complete` over large blocks, causing **`-5.13%` wall throughput and `+26.78%` CPU**.

---

## 3. Candidate Selection & Excluded Work

- **Rejected — Topology-aware physical-core capping (`C`):** Modeled capping at 10 physical cores saves `-30–36%` CPU but regresses wall speed `-9.4%` (`wd-256`), `-14.3%` (`wd-race`), and `-23.5%` (`silesia`), failing the unchanged-speed requirement.
- **Rejected — Coarse chunking / tail splitting (`B1`/`B3`):** Model predicts `512K`/`1024K` cuts `wd-256` peak throughput (`10.61 -> 10.31 / 9.58 GB/s` at `16T`) via tail imbalance; `B3` tail-splitting moves `wd-race` peak by `<0.1%`.
- **Selected candidate `AB2` (no i9-specific constants; `SMALL_CHUNKS_FROM = 10` left unchanged from `0.1.5`):**
  1. **Exact-`threads` caller-as-worker** in [stream.rs](file:///home/antigravity/lmmx/upigz/src/decode/stream.rs#L630-L632): spawns `helpers = total_workers.saturating_sub(1)` instead of `threads`; caller participates with work priority `GoOn / Write / HeadReplay / Replay / Find / Start`. Eliminates the `threads + 1` oversubscription cliff generally on any CPU count.
  2. **Single-scope overlapped boundary discovery + `one_member = false` default** in [finder.rs](file:///home/antigravity/lmmx/upigz/src/decode/finder.rs#L252-L307), [mod.rs](file:///home/antigravity/lmmx/upigz/src/decode/mod.rs#L158-L216), [stream.rs](file:///home/antigravity/lmmx/upigz/src/decode/stream.rs#L421-L438), [fresh.rs](file:///home/antigravity/lmmx/upigz/src/decode/fresh.rs#L293-L363), and [lib.rs](file:///home/antigravity/lmmx/upigz/src/lib.rs#L259-L312): unifies finder and pipeline into a single `std::thread::scope` (halving `clone3`), starts decoding chunk `0` as soon as boundary `1` finishes, and skips the redundant full-file `another_member` scan on default 256 KiB routes while preserving `one_member = true` contract behavior.
  3. **Branchless 2-symbol Kraft-weight `precode_complete`** in [lut.rs](file:///home/antigravity/lmmx/upigz/src/decode/lut.rs#L56-L90): replaces the branching prefix loop with a 64-entry `PAIR_KRAFT_W: [u8; 64]` lookup summing 10 pairs (`sum == 128`), verified exhaustively by unit test `branchless_precode_complete_matches_reference`.
- **Untouched exclusions:** queue capacities (`tok_cap`/`out_cap`), huge pages, single-worker direct decoding (`src/decode/direct.rs`), entropy kernels (`src/decode/tokens.rs`, `src/decode/replay.rs`), `Cargo.toml`, and `Cargo.lock`.

---

## 4. Frozen Prospective Prediction (`dc035f9`) vs Observed Measurements

> **Environment caveat:** The remote VM exposes **4 vCPUs** and is oversubscribed above `4T`. VM wall/CPU timings are indicative screening checks only and do **not** substitute for dedicated i9 hardware qualification. The frozen prediction in [prospective_prediction_frozen.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/prospective_prediction_frozen.json) is preserved verbatim without retroactive edits.

### 4.1 Frozen i9 Forecast vs VM Paired A/B (`AB2 / 0.1.5`, Layout D & J)

| Corpus | Contract | T | Frozen i9 forecast (`AB2` vs `0.1.5`) | VM wall ratio D [95% CI] | VM wall ratio J [95% CI] | VM CPU ratio (D / J) | VM RSS ratio (D / J) |
|---|---|---:|---|---|---|---|---|
| `wd-256` | `stream` | 10 | +5.1% to +5.7% tp, -0.7% to -4.0% cpu | 0.9795 [0.8916, 1.0760] | 0.9454 [0.8731, 1.0237] | 0.9679 / 0.9264 | 1.0040 / 0.9931 |
| `wd-256` | `stream` | 20 | +6.8% to +7.0% tp (+3.6–3.8% vs 19T), -0.5–2.5% cpu | 1.0080 [0.9064, 1.1209] | 0.9958 [0.9312, 1.0649] | 1.0168 / 0.9850 | 0.9949 / 0.9955 |
| `wd-256` | `fresh` | 16 | (overlap + fast finder) | **0.9523 [0.9369, 0.9680]** | **0.9412 [0.9070, 0.9767]** | 0.9611 / 0.9475 | 0.9998 / 0.9998 |
| `wd-256` | `cli` | 10 | (overlap + fast finder) | **0.9557 [0.9272, 0.9851]** | 0.9728 [0.9312, 1.0162] | 0.9386 / 0.9680 | 1.0019 / 0.9992 |
| `wd-race` | `stream` | 10 | +5.9% to +6.6% tp, -1.1% to -4.4% cpu | 0.9710 [0.9391, 1.0040] | — | 0.9556 | 1.0008 |
| `wd-race` | `stream` | 16 | (+5.1% model) | **0.9650 [0.9361, 0.9947]** | — | 0.9393 | 0.9993 |
| `wd-race` | `stream` | 20 | +9.2% to +9.6% tp (+4.7–5.1% vs 19T), -0.7–2.8% cpu | 0.9757 [0.9422, 1.0104] | — | 0.9793 | 0.9980 |
| `silesia` | `stream` | 10 | +39.9% to +47.9% tp, -1.1% to -24.3% cpu | **0.8497 [0.8037, 0.8983]** | **0.8434 [0.8039, 0.8848]** | 0.8611 / 0.8513 | 0.9966 / 0.9993 |
| `silesia` | `stream` | 16 | (+28.2–33.4% model) | **0.8713 [0.8440, 0.8995]** | **0.8667 [0.8502, 0.8835]** | 0.8700 / 0.8572 | 0.9978 / 0.9969 |
| `silesia` | `stream` | 20 | +24.5% to +28.9% tp, -0.8% to -16.9% cpu | **0.8971 [0.8423, 0.9555]** | **0.8840 [0.8428, 0.9273]** | 0.8867 / 0.8708 | 0.9971 / 0.9991 |
| `silesia` | `fresh` | 10 | (overlap + fast finder) | **0.8787 [0.8521, 0.9061]** | **0.8663 [0.8320, 0.9020]** | 0.8732 / 0.8804 | 0.9998 / 0.9998 |
| `silesia` | `cli` | 10 | (overlap + fast finder) | **0.8542 [0.7892, 0.9244]** | **0.8818 [0.8246, 0.9429]** | 0.8285 / 0.8724 | 1.0018 / 1.0015 |

*(Bold = 95% CI strictly below `1.0`.)* Full 76-cell dataset (`12` A/A controls, all straddling `1.0` at `0.9840–1.0404`; `64` A/B cells across `1/4/10/16/20T`, Layouts `D`/`J`, `stream`/`fresh`/`cli`, and `wd-race`) is in [ab2_screen_vm.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/ab2_screen_vm.json).

- **Summary across `10/16/20T`:**
  - `silesia` (`18/18` cells strictly faster): `wall_r = 0.8434–0.9133` (**`+9.5%` to `+18.6%` faster**), `cpu_r = 0.8285–0.9121`, `rss_r = 0.9930–1.0018`.
  - `wd-256` (`18/18` cells, zero regressions): `wall_r = 0.9412–1.0080`, `cpu_r = 0.9264–1.0168`, `rss_r = 0.9931–1.0040`.
  - Only `1` of `64` A/B cells had `CI_low > 1.0`: `wd-256 cli J T=1` (`1.0224 [1.0033, 1.0420]`), on the untouched `1T` direct path; an 8-pair recheck returned `1.0297 [0.9864, 1.0750]` (straddling `1.0`), while `wd-256 cli D T=1` was `0.9363 [0.8818, 0.9942]` and `silesia cli D T=1` was `0.9048 [0.8572, 0.9550]`.
- **General workloads (`binary.tar.gz`, `source.tar.gz`, `stream D`, 4 mirrored pairs)** in [ab2_general_vm.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/ab2_general_vm.json): zero regressions (`binary 4T = 0.9097 [0.8506, 0.9730]` faster; all remaining `1/4/10/16/20T` cells straddle `1.0` with generally lower CPU).
- **Controlled `taskset` `N` vs `N+1` A/B:** `silesia` improved on all three masks (`0-1 T=2: 0.9791`, `0-2 T=3: 0.9376 [0.9031, 0.9735]`, `0-3 T=4: 0.9410 [0.9026, 0.9809]`). `wd-256` straddled `1.0` on all three (`1.0397`, `0.9791`, `1.0218`) under VM jitter.

### 4.2 Deterministic Cachegrind A/B (`AB2` vs `0.1.5`, Layout D)

From [cachegrind_ab2_vs_0_1_5.json](file:///home/antigravity/lmmx/upigz/research/scaling_account/evidence/cachegrind_ab2_vs_0_1_5.json):

| Corpus | T | `Ir` ratio (delta) | `D1m` ratio | `LLdm` ratio (delta) | `Br` ratio | `Bcm` ratio (delta) |
|---|---:|---:|---:|---:|---:|---:|
| `silesia` | 4 | 0.9925 (-33.3M) | 1.0048 | 1.0050 (+0.01M) | 0.9931 | 0.8824 (-2.57M) |
| `silesia` | 10 | **0.9656 (-176.9M)** | 0.9778 | **0.6411 (-1.03M)** | 0.9562 | **0.6808 (-10.97M)** |
| `wd-256` | 4 | 1.0021 (+6.0M) | 1.0105 | 0.9928 (-0.01M) | 1.0142 | 0.9824 (-0.32M) |
| `wd-256` | 10 | **0.9914 (-25.2M)** | 0.9816 | **0.6067 (-0.67M)** | 0.9929 | **0.9498 (-0.96M)** |

Every predicted mechanism confirmed deterministically: on `silesia 10T`, branchless `precode_complete` cut branch mispredicts by **`-10.97M` (`-31.9%`)** (nearly matching the `+12.53M` baseline regression diagnosed at `dc035f9`), skipping `another_member` + unifying the scope cut `LLdm` by **`-35.9%`** on `silesia` and **`-39.3%`** on `wd-256`, and total `Ir` fell `-176.9M` (`silesia`) / `-25.2M` (`wd-256`).

### 4.3 Syscall Delta & Open Risk (`strace -f -c`, Layout D)

| Corpus | T | `clone3` (`0.1.5 -> AB2`) | `mmap` | `mremap` | `futex` (`0.1.5 -> AB2`) |
|---|---:|---:|---:|---:|---:|
| `wd-256` | 10 | `19 -> 9` | `97 -> 86` | `32 -> 31` | `3,073 -> 4,758` (+55%) |
| `wd-256` | 20 | `39 -> 19` | `169 -> 148` | `51 -> 52` | `6,240 -> 8,546` (+37%) |
| `silesia` | 10 | `19 -> 9` | `110 -> 97` | `54 -> 51` | `5,063 -> 7,360` (+45%) |
| `silesia` | 20 | `39 -> 19` | `179 -> 159` | `87 -> 85` | `11,107 -> 14,646` (+32%) |

**Open risk for i9 review:** Overlapped per-interval boundary discovery halves `clone3` (`39 -> 19`) and trims `mmap` (`~-20`), but increases `futex` calls by `+32%` to `+55%` at `10–20T` because workers wake incrementally as each `find_interval` completes rather than all at once after the Phase-0 barrier. On VM, wall and CPU still improved cleanly; on dedicated 20-logical-CPU i9 hardware, checking `futex` / `notify_all` contention at `16–20T` (and comparing `wd-256` vs `wd-race` `19T` and `20T`) is essential before shipping.

Note: `ab2_screen_vm.json` recorded `cand_commit` as `dc035f9` (HEAD before committing the `AB2` source edits). The exact committed candidate code matching the binaries tested in `ab2_screen_vm.json`, `ab2_general_vm.json`, and `cachegrind_ab2_vs_0_1_5.json` is the parent commit immediately preceding this report commit on `research/0-1-5-scaling-account`.

---

## 5. Correctness, Verification & Reproduction

- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`: **PASS**.
- `cargo test --locked`: **29/29 unit, 7/7 CLI, 22/22 parity, 2/2 doc tests PASS** (including exhaustive `branchless_precode_complete_matches_reference`).
- Checked parity fuzzing (`UPIGZ_CASES=1000 UPIGZ_SEED=42`): **PASS**.
- Storage-effects witnesses (`research/resource_model`): **`WITNESSES BYTE-IDENTICAL`**.
- Exact SHA-256 parity across `wd-256`, `silesia`, `wd-race`, `binary`, `source` × `1/4/10/16/20T` × Layout `D` & `J` × `stream`/`fresh`/`cli`: **132/132 PASS**.

### Reproduction Commands

```bash
# Baseline scaling account (reproduces committed evidence from dc035f9)
python3 research/scaling_account/i9_account.py
python3 research/scaling_account/run_probes.py
python3 research/scaling_account/stage_trace.py
python3 research/scaling_account/mem_profile.py
python3 research/scaling_account/model.py

# Candidate AB2 build, 132-cell parity, paired A/B screen, taskset, strace
python3 research/scaling_account/screen.py --pairs 6

# Deterministic Cachegrind A/B (after screen.py builds /tmp/upigz-ab2-screen/bin/*)
python3 research/scaling_account/mem_profile.py --bin /tmp/upigz-ab2-screen/bin/upigz-base-d --corpora wd-256 silesia --threads 4 10 --out /tmp/upigz-ab2-screen/cg_base.json
python3 research/scaling_account/mem_profile.py --bin /tmp/upigz-ab2-screen/bin/upigz-cand-d --corpora wd-256 silesia --threads 4 10 --out /tmp/upigz-ab2-screen/cg_cand.json
```

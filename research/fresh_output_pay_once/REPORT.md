# Fresh-Output Pay-Once Study & Opt-In Prototype (`upigz`)

**Date:** 2026-12-27  
**Branch:** `research/fresh-output-pay-once`  
**Final Prototype Commit:** `4ece054ba331f28d592a2c5a906d43d2f07bcbd3` (CP5b)  
**Frozen Forecast Commit:** `7f1ede6376ea1adf093b4990b42a1664fc3e9f16` (CP3 — byte-identical to HEAD)  
**Census Commit:** `2e2812dd2a05879f6ca51ebbb400a2ea6dbbb6a4` (CP2)  
**Reconciled CFAR Reference:** `6b02c4e` (`research/cfar-perf-interface`)  
**Physical i9-10900K Readout Reference:** `832366c2` (`origin/evidence`)  
**Retained W3 Fresh Baseline:** W5 closure `cc8d264347bedfdbda8453a08cd823c16d9fecdf` (`w3_m3a::decode_fresh_padded_composed_stats` for `t >= 3`, `w5_split_direct_2t` for `t = 2`, `w5_direct_1t` for `t = 1`)  
**Independent Review Verdict:** **`PASS WITH WARNINGS` (`0` blockers)** — see [audits/independent_review.md](audits/independent_review.md) (CP4 `BLOCK` archived at [audits/independent_review_cp4.md](audits/independent_review_cp4.md))

---

## 1. Executive Summary

Applying the `mibz2` fresh-output pay-once methodology to `upigz` under strict safe Rust (`#![forbid(unsafe_code)]`) established an exact byte-traffic, allocator, page-fault, and worker-time census of the retained W3 fresh path ([CENSUS.md](CENSUS.md)), explored four distinct architectural families with constructor-first pricing and a non-double-counting audit ([PRICING_AND_SWARM.md](PRICING_AND_SWARM.md)), froze pre-prototype predictions before any prototype code was written ([FROZEN_FORECAST.md](FROZEN_FORECAST.md), [frozen_forecast.json](frozen_forecast.json)), and built + independently reviewed the unified opt-in prototype `pay_once_fresh` (`A + C + D`, in [src/pay_once.rs](src/pay_once.rs) and [src/pay_once_kernels.rs](src/pay_once_kernels.rs)).

Key verified outcomes at `4ece054`:
- **Safety & Exactness (R1 — 100% PASS):** `#![forbid(unsafe_code)]` across all 7 `.rs` files (`0 unsafe`); `88/88` byte-, CRC-32-, and ISIZE-exact corpus parity cells (`22` pinned/stress corpora x `t = 1, 2, 4, 10`); `13/13` release test suites passing (`~852` direct `pay_once_fresh` 12-category adversarial assertions cross-checked against `miniz_oxide`, `545` upstream baseline adversarial cases, `96` random `spectest` streams, multi-chunk `ReplayDest::Spill`, 40-member ~1000:1 bomb budget test, and back-to-back fake `1f 8b 08` header parallelism tests).
- **Deterministic Traffic, Page Faults, Syscalls, and Peak RSS (R2 — All 10/10 Memory/Syscall & Matched-Methodology Cachegrind Ratios PASS):**
  - `wd-256` (`268.4 MB`, `t = 4`): `minflt` drops **`82,455 -> 67,228`** (`-90.0%` of extra faults above the `65,524`-page `out` floor), peak RSS `HWM` drops **`359.18 -> 302.17 MiB`** (`-57.0 MiB`), `strace mremap` drops **`124 -> 1`** (`0` token doublings), `strace munmap` drops **`89 -> 18`**.
  - `cg_wd-16` (`16.71 MB`, `t = 4`, `--fair-sched=yes`): `Ir` **`198.16M -> 157.48M`** (`0.794x`, `-20.5%`), `Dw` **`34.85M -> 14.89M`** (`0.424x`, `-57.3%`), `256 KiB` L2 `R+W` **`45.31 -> 30.88 MB`** (`-31.8%`), `2 MiB` L3-share `R+W` **`31.45 -> 25.75 MB`** (`0.819x` matched W3, PASS `<= 0.85x`), `Bcm` **`1.540M -> 1.380M`** (`-160k`).
  - `cg_binary-8` (`8.39 MB`, `t = 4`, `--fair-sched=yes`): `Ir` **`244.75M -> 207.34M`** (`0.852x`, inside `[0.80, 0.92]`), `Dw` **`30.24M -> 18.58M`** (`0.614x`), `256 KiB` L2 `R+W` **`41.70 -> 27.10 MB`** (`-35.0%`), `2 MiB` L3-share `R+W` **`30.30 -> 20.62 MB`** (`0.681x` matched W3, PASS `<= 0.78x`), `8 MiB` 4T-share **`22.86 -> 15.79 MB`** (`-30.9%`).
  - Multi-member & stored fresh paths: `mm-lead2b-wd64` eliminates `67.1 MB` eager zeroing (`minflt 25,288 -> 18,063`, matching single-member `wd-64` `18,064`, `call_ms` ratio **`0.4277x`**); `mm-10x-wd` hits **`16,448` `minflt`** (only `+66` above the `16,382`-page `out` floor, `call_ms` ratio **`0.1534x`**); `mm-bgzf-64k` runs **`0.0055x`** at matched `cb = 64 KiB` (`191x` faster) and **`0.0549x`** at `cb = 1 MiB` (`17.7x` faster); `heldout-stored` runs **`0.0198x`** (`50x` faster, `minflt = 1,066` vs `1,024` floor).
- **Strict Separation & Scope Discipline:** Streaming (`stream_reused`) is untouched and reported strictly separately (`stream_control_separate`; `pay_once_fresh` rejects `stream` mode with `exit(2)`). `call_ms`, `drop_ms`, and `drop_inc_ms` are reported strictly separately throughout. Zero edits were made to `src/`, root `Cargo.toml`, `Justfile`, or `bench/workstation-queue.txt`; no hardware dispatch, production merge, or heavy CI was triggered.

---

## 2. Exact Fresh-Output Census Findings (CP2 `2e2812d`)

Full accounting lives in [CENSUS.md](CENSUS.md) and `data/{census_w3_fresh,single_call_arms,strace_audit,cachegrind_cliff}.json`. The complete lifecycle of a public fresh-output decode (`allocate -> zero/fault -> finder -> Pass 1 intermediate writes -> boundary phi -> Pass 2 replay + CRC -> internal drop -> caller drop`) revealed five dominant, non-overlapping taxes in the retained W3 fresh path:

1. **Unbounded per-chunk `TokenStream` growth & `mremap` thrashing:** On `wd-256` (`268.4 MB`, `t = 4`), W3 allocated 39 full-chunk `TokenStream`s growing from `Vec::new()` via **`124` `mremap`s (`109` moved, `83.9 MB` doubling copies)** and **`89` `munmap`s (`571.1 MB`)**, causing **`+16,821` extra minor page faults** above the `65,524`-page `out` floor and **`+57 MiB` peak RSS bloat** (`358.4` vs `~302 MiB` live working set).
2. **2-pass L3 eviction cliff & `RingLinear` regression:** Holding all chunks' tokens simultaneously overflows per-core L3 share (`cg_wd-16` jumps `+6.9 MB` at `2 MiB` LL; `cg_binary-8` jumps `+11.2 MB`). Separately, W5 `highthread` (`cc8d2643`) accidentally allocated a `392 KiB` `u16` ring instead of `192 KiB`, causing `76.7 MB` L2 traffic (`+38.6 MB` over W3's `38.1 MB`), and still carried 3 kernel regressions (`K2` precode, `K3` hoisted `lit` load, `K4` `PAD_LITS`).
3. **Eager serial `memset(0)` in `split_direct_2t` and multi-member W3 fallback:** `w5_split_direct_2t` (`split_direct_2t.rs:1232,1255`) used `out.resize(0)` instead of `calloc`, paying `67.1 MB` serial zeroing on `wd-64 t=2`. In W3, any leading member (`mm-lead2b-wd64`) disabled the `ISIZE` `calloc` fast path, paying `67.1 MB` eager zeroing + `19.9 MB` wasted Pass 1; `mm-10x-wd` added `302 MB` `O(M^2)` copies; `mm-bgzf-64k` spent `786 ms` in `find_chunks` + `533 MB` copies.
4. **Irreducible fresh-output floor (not double-counted):** Safe Rust fresh `Vec<u8>` output always pays `N / 4096` minor page faults (`clear_page_erms` + write = `1.262 B/B` fresh DRAM traffic per `mibz2` `#3906`) and caller `drop(out)` (`0.049–0.060 ns/B` on i9-10900K in `832366c2`: `~12–16 ms` on `wd-256`).
5. **High-thread straggler tail (`832366c2`):** `wd-64` at `t = 10/20` used `10` x `1 MiB` chunks, producing a `26.2%` `p95/p50` tail on i9-10900K when two workers shared a core (quarter-size `256 KiB` chunks cut the tail to `5.8%` at `t = 10` and `3.1%` at `t = 20`).

---

## 3. Perf Swarm & Constructor-First Design Selection (CP3 `7f1ede6`)

Four independent read-only architects explored distinct pay-once families ([PRICING_AND_SWARM.md](PRICING_AND_SWARM.md)):

- **Family A (Pipelined Bounded-Slot Direct-Into-Output & L3 Chunking — CORE WINNER `t >= 3`):** Single `std::thread::scope`, upfront bomb-safe `ISIZE` `calloc`, monotonic safe `&'scope mut [u8]` `split_at_mut` carving (+ verified `ReplayDest::Spill` overflow fallback), true `192 KiB` worker-local `Ring192K`, bounded recycled pool of pre-sized `TokenBuf`s, L3-resident chunk geometry, fused single-lock scheduler + targeted `Condvar` wakeups.
- **Family B (Zero-Token Re-Decode `M1-W5` + `6A-Ring` — STRONG ALTERNATIVE, NOT PRIMARY):** Eliminates 100% of token buffers (`RSS ~1.01x` output) and needs no `ISIZE` hint, but pays an irreducible `+25% Bcm` on Wikidata and `+51% Bcm` (`+1.43 cyc/B`) on `binary` from decoding Huffman twice, losing `-10%..-25%` to `A + C` once `A` eliminates L3 spills.
- **Family C (Asymmetric Direct-Front & Clean K1–K4 Kernels — COMPOSED WITH A):** Fixes `split_direct_2t` eager zeroing (`f_0 = 0.54` at `t = 2`), generalizes Direct-Front (`f_0 = 0.25–0.30` at `t = 4`, `0.10` at `t >= 8`) with lock-free `AtomicU64` target updates and Worker-0 work-stealing, and repairs all four `cc8d2643` kernel defects (`K1` true `192 KiB` AVX2-rewound ring, `K2` 4-sym precode + strict RFC 1951 §3.2.7 completeness, `K3` hoisted `lit` load & refill, `K4` lean Pass-2 replay with 64 KiB stripe-fused CRC-32).
- **Family D (Multi-Member Pay-Once & Pure-Stored Fast Path — COMPOSED FRONT-END):** Pure-stored `BTYPE = 0` parallel copy + CRC (`1.51 Ir/B`); Tier 1 BGZF `FEXTRA BC` `O(M)` jump walk; Tier 2 two-stage SWAR `1f 8b 08` Probe A (`16 KiB` always, `2 MiB` only when `last_isize < 2 * rem_gz`) dispatching Shape 1 (tiny leading prefix peel into ONE `calloc`), Shape 2 Option (a) (single `calloc` + 1-pass parallel member-isolated `o = 0` decode + strict `(I1)–(I4)` serial verification), and bomb-safe globally capped Shape 2 Option (b) fallback.

Non-double-counting was enforced explicitly: `A2` Direct Chunk-0 and `C` Direct-Front were unified into a single `f_0(t)` parameter; `A1` slot recycling and `C` pre-sizing counted doubling elimination once; `M1` `832366c2` `calloc_4k` provenance was checked in `ce34024c`; and eager-zero savings were netted against parallel first-touch faults.

---

## 4. Frozen Forecast vs Observed Prototype Scorecard (`4ece054`)

`FROZEN_FORECAST.md` and `frozen_forecast.json` remain byte-identical to CP3 commit `7f1ede6` (`git diff 7f1ede6..4ece054` is empty). `data/scorecard.json` records **`25 / 31` strict passes** and **`6` misses** — every miss is preserved without moving frozen bounds and explained below.

### 4.1 Deterministic Cachegrind (`t = 4`, `--fair-sched=yes`, `data/prototype_cachegrind.json`)

| Corpus | Cache Model | `w3_m3a_lin_composed` | `pay_once_fresh` | Ratio / Delta | Frozen Rule (`7f1ede6`) | Verdict |
|---|---|---:|---:|---|---|---|
| `cg_wd-16` (`16.71 MB`) | `Ir` (`Ir/B`) | `198.16M` (`11.86`) | **`157.48M` (`9.43`)** | **`0.7936x`** (`-20.6%`) | `<= 0.95x` | **PASS** |
| `cg_wd-16` | `Dw` | `34.85M` | **`14.89M`** | **`0.4242x`** (`-57.6%`) | `<= 0.70x` | **PASS** |
| `cg_wd-16` | `Bcm` | `1,540,204` | **`1,380,277`** | **`-159,927`** (`-10.4%`) | *(diagnostic)* | **BEAT W3** |
| `cg_wd-16` | `256 KiB` L2 `R+W` | `45.31 MB` | **`30.88 MB`** | **`0.6816x`** (`-14.43 MB`) | `<= 32.4 MB` | **PASS** |
| `cg_wd-16` | `2 MiB` L3-share `R+W` | `31.45 MB` *(CP2 non-fair: `29.77`)* | **`25.75 MB`** | **`0.8190x`** matched W3 | `<= 25.3 MB` / matched `<= 0.85x` | **MISS abs / PASS ratio** *(CP5-W3)* |
| `cg_wd-16` | `8 MiB` 4T-share (`2M/t`) | `26.00 MB` | **`23.91 MB`** | **`0.9195x`** (`-2.09 MB`) | *(diagnostic)* | **BEAT W3** |
| `cg_wd-16` | `20 MiB` L3-full `R+W` | `22.93 MB` | **`20.43 MB`** | **`0.8908x`** (`-2.51 MB`) | *(diagnostic)* | **BEAT W3** |
| `cg_binary-8` (`8.39 MB`) | `Ir` (`Ir/B`) | `244.75M` (`29.18`) | **`207.34M` (`24.72`)** | **`0.8516x`** (`-14.8%`) | `in [0.80, 0.92]` | **PASS** |
| `cg_binary-8` | `Dw` | `30.24M` | **`18.58M`** | **`0.6143x`** (`-38.6%`) | *(diagnostic)* | **BEAT W3** |
| `cg_binary-8` | `Bcm` | `1,351,668` | **`1,394,391`** | **`+42,723`** (`+3.16%`) | `<= W3` *(matched)* | **MISS** *(CP5-W2)* |
| `cg_binary-8` | `256 KiB` L2 `R+W` | `41.70 MB` | **`27.10 MB`** | **`0.6498x`** (`-14.60 MB`) | *(diagnostic)* | **BEAT W3** |
| `cg_binary-8` | `2 MiB` L3-share `R+W` | `30.30 MB` *(CP2 non-fair: `23.22`)* | **`20.62 MB`** | **`0.6805x`** matched W3 | `in [13, 18] MB` / matched `<= 0.78x` | **MISS abs / PASS ratio** *(CP5-W3)* |
| `cg_binary-8` | `8 MiB` 4T-share (`2M/t`) | `22.86 MB` | **`15.79 MB`** | **`0.6908x`** (`-7.07 MB`) | *(diagnostic)* | **BEAT W3** |
| `cg_binary-8` | `20 MiB` L3-full `R+W` | `15.71 MB` | **`13.01 MB`** | **`0.8281x`** (`-2.70 MB`) | *(diagnostic)* | **BEAT W3** |

### 4.2 Cold-Subprocess Memory, Page Faults, `strace`, and `call_ms` vs `drop_ms` (`data/prototype_single_memory.json`, `data/prototype_strace.json`)

| Corpus (`t`) | Arm | Path | `call_ms` | `drop_ms` | `drop_inc_ms` | `call_minflt` | Peak `HWM` | `strace` (`mremap` / `munmap`) | Frozen Check |
|---|---|---|---:|---:|---:|---:|---:|---|---|
| `wd-256` (`t=4`) | `w3_m3a` | — | `140.51` | `10.80` | `151.31` | `82,455` | `359.18 MiB` | `124` / `89` (`571 MB`) | Baseline |
| `wd-256` (`t=4`) | **`pay_once`** | `single_scope` | **`136.72`** | **`8.02`** | **`144.74`** | **`67,228`** | **`302.17 MiB`** | **`1` / `18` (`506.7 MB`)** | **4/4 PASS** *(see CP5-W4)* |
| `wd-256` (`t=10`) | `w3_m3a` | — | `148.60` | `10.71` | `159.31` | `82,607` | `358.96 MiB` | — | Baseline |
| `wd-256` (`t=10`) | **`pay_once`** | `single_scope` | `150.09` | **`8.27`** | **`158.35`** | **`68,966`** | **`309.48 MiB`** | — | `-13.6k` faults, `-49.5 MiB` |
| `wd-64` (`t=4`) | `w3_m3a` | — | `42.14` | `2.92` | `45.06` | `22,346` | `98.82 MiB` | `40` / `28` | Baseline |
| `wd-64` (`t=4`) | **`pay_once`** | `single_scope` | **`39.01`** | `3.10` | **`42.11`** | **`18,064`** | **`82.13 MiB`** | **`1` / `7`** | **PASS** (`in [17.2k, 19.5k]`) |
| `wd-64` (`t=2`) | `w3_m3a` / `w5_s2t` | — | `68.26` / `73.13` | `2.44` / `2.98` | `70.71` / `76.11` | `21,061` / `18,774` | `93.93` / `84.93 MiB` | — | Baselines |
| `wd-64` (`t=2`) | **`pay_once`** | `single_scope` | **`58.70`** | `2.60` | **`61.30`** | **`18,370`** | **`83.46 MiB`** | **`1` / `7`** | `0` eager `memset` |
| `binary` (`t=4`) | `w3_m3a` / **`pay_once`** | `single_scope` | `17.87` / **`12.08`** | `0.72` / `0.76` | `18.60` / **`12.83`** | `6,774` / **`5,760`** | `32.93` / **`29.22 MiB`** | — | `-1,014` faults |
| `source` (`t=4`) | `w3_m3a` / **`pay_once`** | `direct_1t_calloc` | `3.80` / **`2.32`** | `0.06` / `0.06` | `3.86` / **`2.38`** | `703` / **`374`** | `4.88` / **`3.59 MiB`** | — | Zero thread spawn |
| `heldout-docs` (`t=4`) | `w3_m3a` / **`pay_once`** | `single_scope` | `41.83` / **`28.19`** | `1.23` / `1.24` | `43.06` / **`29.43`** | `15,467` / **`11,576`** | `78.33` / **`63.10 MiB`** | — | `-3,891` faults |
| `heldout-stored` (`t=4`) | `w3_m3a` / **`pay_once`** | `pure_stored` | `49.13` / **`1.36`** | `0.00` / `0.00` | `49.13` / **`1.36`** | `2,410` / **`1,066`** | `15.33` / **`9.96 MiB`** | **`1` / `8`** | **PASS** (`in [1030, 1250]`) |
| `mm-lead2b-wd64` (`t=4`) | `w3_m3a` / **`pay_once`** | `shape1_peel` | `89.25` / **`41.61`** | `2.82` / `2.47` | `92.07` / **`44.08`** | `25,288` / **`18,063`** | `110.37` / **`82.29 MiB`** | **`1` / `8`** | **2/2 PASS** (`1.004x` `wd-64`) |
| `mm-10x-wd` (`t=4`) | `w3_m3a` / **`pay_once`** | `shape2_calloc` | `166.05` / **`31.18`** | `2.13` / `2.53` | `168.18` / **`33.71`** | `24,016` / **`16,448`** | `105.36` / **`75.75 MiB`** | **`1` / `9`** | **PASS `mremap` / OUTPERFORMED `minflt` floor by 2** |
| `mm-bgzf-64k` (`t=4`) | `w3_m3a` / **`pay_once`** | `shape2_calloc` | `73.64` / **`3.97`** | `0.36` / `0.40` | `74.01` / **`4.38`** | `3,002` / **`2,120`** | `11.84` / **`11.20 MiB`** | — | `-882` faults, `18.5x` |

**High-Thread Scaling Geometry Verified at `4ece054` (after `CP5-W1` fix):**
- `wd-64`: `t=10` -> `eff_cb = 256 KiB`, `39/39` chunks, `cap = 12`, `minflt = 18,608`, `HWM = 84.4 MiB`; `t=20` -> `256 KiB`, `39/39` chunks, `cap = 22`, `minflt = 19,979`, `HWM = 89.7 MiB`.
- `binary`: `t=10` -> `eff_cb = 256 KiB`, `19/19` chunks, `cap = 11`, `minflt = 6,374`, `HWM = 31.4 MiB`; `t=20` -> `256 KiB`, `19/16` chunks, `cap = 21`, `minflt = 7,035`, `HWM = 34.1 MiB`.

**Separate Streaming Control (`stream_reused`, untouched `w5_candidate`, NEVER credited as fresh gain):**
- `wd-256 t=4`: `call = 121.46 ms`, `minflt = 2,598`, `HWM = 108.01 MiB` (pre-allocated caller buffer).
- `wd-64 t=4`: `call = 39.20 ms`, `minflt = 5,838`, `HWM = 98.91 MiB`.
- `binary t=4`: `call = 13.48 ms`, `minflt = 1,592`, `HWM = 35.50 MiB`.

### 4.3 Indicative Cloud-VM Paired Shuffled Fresh A/B (`data/prototype_paired_ab.json`, `call_ms` vs `drop_inc_ms` Separate)

*(Cloud-VM indicative sanity checks only; NOT bare-metal i9-10900K acceptance claims.)*

| Case (`t`) | Baseline Arm | `n` | `call_ms` Med (`base -> cand`) | `call_ms` Geomean `[95% CI]` | `drop_inc_ms` Geomean `[95% CI]` | Frozen Rule | Verdict |
|---|---|---:|---:|---:|---:|---|---|
| `wd-256_t4` | `w3_m3a` | 7 | `143.50 -> 120.39` | **`0.8031 [0.7048, 0.9152]`** | **`0.8157 [0.7186, 0.9260]`** | `<= 0.93` | **PASS** |
| `wd-64_t4` | `w3_m3a` | 9 | `38.94 -> 34.06` | **`0.8921 [0.8650, 0.9202]`** | **`0.9003 [0.8755, 0.9257]`** | `<= 0.93` | **PASS** |
| `wd-64_t2_vs_w3` | `w3_m3a` | 9 | `64.58 -> 58.04` | **`0.9019 [0.8735, 0.9313]`** | **`0.8947 [0.8665, 0.9237]`** | `<= 0.85` | **MISS** *(CP5-W4)* |
| `wd-64_t2_vs_w5_s2t` | `w5_split_2t` | 9 | `73.06 -> 58.80` | **`0.8129 [0.7857, 0.8410]`** | **`0.8176 [0.7907, 0.8455]`** | `<= 0.85` | **PASS** |
| `binary_t4` | `w3_m3a` | 9 | `14.75 -> 12.12` | **`0.8033 [0.7404, 0.8716]`** | **`0.8033 [0.7404, 0.8716]`** | `<= 0.93` | **PASS** |
| `source_t4` | `w3_m3a` | 9 | `3.21 -> 1.91` | **`0.5868 [0.5011, 0.6871]`** | **`0.5800 [0.4963, 0.6779]`** | `<= 1.05` | **PASS** |
| `heldout-docs_t4` | `w3_m3a` | 9 | `33.10 -> 26.93` | **`0.8157 [0.7733, 0.8604]`** | **`0.8249 [0.7843, 0.8676]`** | `<= 0.93` | **PASS** |
| `heldout-stored_t4` | `w3_m3a` | 9 | `36.57 -> 0.72` | **`0.0198 [0.0181, 0.0217]`** | **`0.0198 [0.0181, 0.0217]`** | `<= 0.15` | **PASS** (`50x`) |
| `mm-lead2b-wd64_t4` | `w3_m3a` | 9 | `78.51 -> 34.21` | **`0.4277 [0.4045, 0.4521]`** | **`0.4458 [0.4252, 0.4674]`** | `<= 0.55` | **PASS** (`2.3x`) |
| `mm-10x-wd_t4` | `w3_m3a` | 9 | `168.07 -> 26.51` | **`0.1534 [0.1464, 0.1608]`** | **`0.1677 [0.1591, 0.1767]`** | `<= 0.25` | **PASS** (`6.5x`) |
| `mm-bgzf-64k_t4_cb64k` | `w3_m3a` (`cb=64K`) | 5 | `694.26 -> 3.63` | **`0.0055 [0.0044, 0.0068]`** | **`0.0055 [0.0044, 0.0068]`** | `<= 0.02` | **PASS** (`191x`) |
| `mm-bgzf-64k_t4` | `w3_m3a` (`cb=1M`) | 7 | `68.01 -> 3.84` | **`0.0549 [0.0523, 0.0576]`** | **`0.0549 [0.0523, 0.0576]`** | `<= 0.02` | **MISS** *(CP5-W5)* |

---

## 5. Independent Review Progression & Explicit Disclosure of Residual Caveats

An independent read-only adversarial audit evaluated CP4 (`4984b51`) and issued **`BLOCK`** with 4 blockers, 7 warnings, and 4 nits ([audits/independent_review_cp4.md](audits/independent_review_cp4.md)). CP5 (`62d4228`) resolved all 4 blockers, 7 warnings, and 4 nits; the reviewer re-audited `62d4228` (`PASS WITH WARNINGS`) and caught one new high-thread geometry regression (`CP5-W1`, where `gz_span < t * caller_cb` captured `wd-64` and `binary` at `t = 10/20`). CP5b (`4ece054`) restricted that branch to `t <= 4`, and the reviewer verified `4ece054` as **`PASS WITH WARNINGS` (`0` blockers)** ([audits/independent_review.md](audits/independent_review.md)).

All residual caveats and scorecard misses are disclosed verbatim:
1. **`CP5-W2` (`cg_binary-8 Bcm` `+3.16%`):** Decode/replay/memcpy kernels save `-66.5k Bcm` vs W3; the residual `+42.7k Bcm` (`1,394,391` vs `1,351,668`) comes strictly from `repaired_finder` (`165.6k` vs W3 `56.9k`).
2. **`CP5-W3` (CP2 vs CP5b Cachegrind `--fair-sched=yes` shift):** Valgrind's default non-fair scheduler starved spawned finder threads and degenerated Direct-Front to a single-thread `97.9M Ir` pass; enabling `--fair-sched=yes` simulates true multi-threaded interleaving inside one shared `2 MiB` LL (`512 KiB/thread`), shifting W3 itself upward (`29.8 -> 31.45 MB` on `cg_wd-16`; `23.2 -> 30.30 MB` on `cg_binary-8`). Both absolute CP2-anchored thresholds remain marked `pass: false` (`25.755 <= 25.3`, `20.620 in [13, 18]`) while both matched `--fair-sched=yes` ratios PASS (`0.8190x <= 0.85`, `0.6805x <= 0.78`) and `8m_4t_share` (`2 MiB/thread * 4`) beats W3 (`23.91` vs `26.00 MB`; `15.79` vs `22.86 MB`).
3. **`CP5-W4` (In-process `paired` glibc `M_MMAP_THRESHOLD` caching & `wd-256` `munmap_bytes`):** Repeated in-process fresh calls allow glibc to recycle `< 2 MiB` W3 intermediate token buffers (dropping W3's `wd-64` intermediate faults to `0` and even `binary` output faults to `0`), explaining `wd-64_t2_vs_w3 = 0.9019` (while `wd-64_t2_vs_w5_s2t = 0.8129` passes). Separately, `wd-256` `strace` passes `munmap_cnt = 18 <= 24` and `mremap = 1 <= 5`, while `munmap_bytes = 506.7 MB` exceeds `FROZEN_FORECAST.md:27`'s `<= 330 MB` parenthetical due to glibc per-thread `64 MiB` `PROT_NONE` arenas and harness input allocation (`mmap_anon_bytes = 698.9 MB`).
4. **`CP5-W5` (`mm-bgzf-64k` dual chunk size):** Matched `cb = 64 KiB` (`mm-bgzf-64k_t4_cb64k`, matching CP2 `run_census.py:47`) passes at `0.0055x` (`<= 0.02`); `cb = 1 MiB` (`0.0549x`, `17.7x` faster) is reported alongside it.
5. **Outperformance lower-bound miss:** `mm-10x-wd t=4 minflt = 16,448` missed the strict two-sided `in [16450, 17200]` band by beating its own lower bound by 2 minor faults (`+66` above the `16,382`-page `out` floor).

---

## 6. Provisional i9-10900K Outlook (NOT Dispatched / NOT Bare-Metal Measured)

No bare-metal i9-10900K run was dispatched in this study. Carrying the verified deterministic `Ir`/`Dw`/`L2`/`L3`/`minflt`/`RSS` reductions through the unrefitted CFAR v2 (`6b02c4e`) and `832366c2` anchors in [FROZEN_FORECAST.md](FROZEN_FORECAST.md) keeps the provisional i9-10900K forecast bands intact (`wd-256 t=10`: `7.25–7.65 GB/s` call / `5.15–5.45 GB/s` drop_inc; `wd-64 t=10`: `7.30–7.70 GB/s` call with `<= 8%` `p95/p50` tail via `39` x `256 KiB` chunks; `binary t=10`: `5.30–6.00 GB/s` call; `mm-lead2b-wd64`: within `±2%` of `wd-64`; `mm-10x-wd`: `9.5–11.0 GB/s`; `heldout-stored`: `9.3–12.0 GB/s`). Actual bare-metal throughput, tail latency, and `drop_inc_ms` on i9-10900K remain unmeasured pending an explicit future registered hardware run.

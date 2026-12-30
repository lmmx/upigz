# Parallel Fresh Whole-Output Direct Placement (`F1_direct_carve`, 0.1.3 Candidate Investigation)

**30 December 2026 · Starting from exact released `v0.1.2`, executable fresh-output resource modeling, strategy pricing, three-iteration safe-Rust implementation, forecast reconciliation, and qualification-ready handoff.**

*All VM wall-clock measurements in this journal are indicative only (4-vCPU KVM Xeon @ 2.00 GHz) and are not physical qualification. Physical adoption requires a prospectively registered bare-metal i9-10900K qualification run under unchanged `docs/team/PERFORMANCE-POLICY.md` §2. No version bump, release, queue modification, ready tag, or physical dispatch has been performed.*

---

## 1. Exact Baseline, Prior Work Audit, and Root Cause

### 1.1 Exact Baseline and Candidate Artifacts

- **Baseline (`v0.1.2`):** Git tag `v0.1.2` (commit `6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a`, `src` tree `a3da15389e3e740d55dfa013bc7b61f97b122f81`). On bare-metal i9-10900K (`docs/journal/2026-12-30-i9-release-0.1.2/result.md`, `wd-256` 256 MiB Wikidata JSON), `v0.1.2` reaches **`8.391 GB/s`** streaming (`decode_to`, 10T) versus **`2.980 GB/s`** fresh whole-output (`Decoder::decode`, 10T) — a **`2.82×`** throughput gap, with fresh throughput hitting a flat ceiling from `4T` (`2.871 GB/s`) through `20T` (`2.742 GB/s`).
- **Frozen Pre-Implementation Model & Forecasts:** Commit `804920a` on `research/0-1-3-fresh-output` (`research/resource_model/evidence/fresh_forecasts_frozen.json`, zero `src/` edits). Never modified retroactively.
- **Pre-Audit Candidate (`cand_f3`, `F1_direct_carve`):** Commit `36c8e20a948c012b66ed6ca1939dfb068ea03c42` (`src` tree `7bc09d400b41a4744109dd3039db2671a3c812c5`) on `research/0-1-3-fresh-output` (used for Section 4 VM receipts).
- **Reviewed Qualification Candidate:** Commit `4179dda5452c6bc5d61488114ae72bac9827289d` (`src` tree `169468c61779adca5362638c9765b69400287262`, `Cargo.toml` `b4e84caf8fff5f287bfd451b1254adafe5950604`, `Cargo.lock` `89be36498d4129f0033a4bbc281de3e3f2dd95fa`; functionally identical to `03f4342` with a 1-line `i686` test-only `(isize::MAX as usize) + 1` fix in `src/decode/fresh.rs` and `taplo` formatting in `Cargo.toml`). Resolves the `try_alloc_zeroed` OOM-abort defect and `st.fatal` race identified in independent audit (Section 6) via narrowly scoped `bytemuck 1.25.2` (`extern_crate_alloc` only, zero transitive dependencies), preserving `unsafe_code = "forbid"`, unchanged public `Decoder::decode(&mut self, input: &Input) -> Result<Vec<u8>, Error>` and its graceful OOM contract, `Cargo.toml` version `0.1.2`, and zero runtime changes to `Decoder::decode_to` or `src/decode/stream.rs`.

### 1.2 Honest Audit of Prior Work (No Unqualified Prototypes Treated as Accepted)

Before modeling or editing `src/`, all prior fresh-output investigations were re-read directly from git history:

1. **PR `#37` pay-once (`6e1f79a0`, `docs/journal/2026-12-27-fresh-output-pay-once.md`, `docs/reviews/pay-once-87acb042/REVIEW.md`):**
   - Demonstrated the right physical mechanism (replacing serial `Output::write` with `calloc` + `split_at_mut` parallel placement), but was **never physically qualified**: its i9 run (`docs/journal/2026-12-28-i9-pay-once-result.md`) hung at batch 61 due to an invalid harness (`INVALID MACHINERY`) and was rejected.
   - Its independent code review (`docs/reviews/pay-once-87acb042/REVIEW.md`) uncovered a critical correctness defect in its `source` routing / chunk-0 handoff path (`15/80` failures on edge cases) plus `api` vs `drop_inc` accounting ambiguity (omitting the ~`munmap` teardown cost of a large fresh `Vec<u8>`).
2. **M3a fresh hill-climb (`2e34f3b`, `docs/journal/2026-12-29-m3a-fresh-result.md`):**
   - Measured an invalid A/A control and a `wd-64` regression on physical i9; therefore **not** an accepted baseline or strategy.
3. **`R1` negative result (`docs/journal/2026-12-30-0-1-0-resource-costs.md`):**
   - Confirmed that incremental streaming optimizations (`C1+C2+C3`, and later `v0.1.2` direct-write coalescing) did not redesign parallel fresh output: `Decoder::decode` (`t >= 2`) still routed through `decode_stream` into `Output(Vec<u8>)`.

Every mechanism in this investigation was therefore re-derived from first principles, witnessed statically in `research/resource_model/src/storage_effects.rs`, priced prospectively in `fresh_forecasts_frozen.json`, and validated from scratch against exact `v0.1.2`.

### 1.3 Separating Necessary DEFLATE Semantics from `v0.1.2` Implementation Work

For a fresh whole-output decode producing $U$ uncompressed bytes from $C$ compressed bytes across $t$ threads:

| Cost Component | Necessary DEFLATE / Fresh-Output Semantics | `v0.1.2` Implementation Work (`Decoder::decode`) |
|---|---|---|
| Compressed input scan & Huffman decode | Read $C$ bytes once; decode symbols; parallel discovery requires finder + 2-pass speculative decode (Pass 1 markers + Pass 2 replay) for chunks $k \ge 1$. | Same, plus single-chunk stretches (`s.len() == 2`) at `t >= 2` still paid 2-pass M3a + thread spawn instead of 1-pass direct decode. |
| Final `Vec<u8>` allocation & first-touch faults | Exactly $\lceil U / 4096 \rceil$ kernel 4 KiB demand-zero page faults (unavoidable for a fresh owned `Vec<u8>` without THP/pool reuse), plus $\text{munmap}(U)$ on drop. | At `t >= 2`: **all $\lceil U / 4096 \rceil$ faults execute serially on 1 thread** inside `Output::write`. At `t = 1`: `decode_direct_vec` uses `try_reserve_exact` + `out.resize(next_len, 0)`, paying **userspace `rep stosb` zero-fill on top of kernel zero-page faults** (`+12.49M Ir`, `+12.46M Dw` on `multi_chunk_16m`). |
| Intermediate chunk storage (`st.outs`) | **Zero** once each chunk's exact `out_len` is committed in order and its disjoint `&mut [u8]` slice is carved from `out`. | Allocates up to `cap = t + 2` intermediate `Vec<u8>` buffers (`+28–52 MiB` peak RSS and `+7,000–13,000` extra minor page faults on 64–128 MiB workloads). |
| Serial writer `memcpy` (`Output::write`) | **Zero** when `ISIZE` covers output (`U <= hint`). | Copies every output byte serially from `job.out` to `Output.0` (`2U` DRAM read+write traffic on 1 core), stalling `st.outs` whenever `workers > writer_rate`. |
| CRC-32 verification & trailer check | Hash $U$ bytes once (parallel per-chunk CRC + $O(1)$ `crc32_combine`). | Already parallel in `replay()`, but blocked behind `st.outs` writer backpressure. |
| Thread concurrency (`threads = t`) | $t$ total active threads (`t - 1` helpers + calling thread). | Spawns $t$ workers **plus** 1 calling writer thread (`t + 1` OS threads: helps at `t = 2` on 4+ cores, oversubscribes at `t = physical_cores`). |

**Isolated OS microbenchmark (64 MiB fresh buffer, 4-vCPU VM, `upigz-resource-model microbench 64`):**

| Primitive Operation (64 MiB) | Wall (`call_ms`) | Drop-inclusive (`drop_ms`) | Effective Rate | Cost per MB |
|---|---:|---:|---:|---:|
| `calloc` untouched (`vec![0u8; 64 MiB]`) | `0.01 ms` | `0.02 ms` | — | `0.000 ms/MB` |
| `serial_reserve_plus_resize0` (`malloc` + `memset(0)`) | `204.55 ms` | `209.61 ms` | `0.33 GB/s` | `3.048 ms/MB` |
| `serial_output_write_memcpy` (`v0.1.2` `Output::write`) | `56.22 ms` | `61.32 ms` | `1.19 GB/s` | `0.838 ms/MB` |
| `calloc` + parallel first-touch write `t = 1` | `54.25 ms` | `59.40 ms` | `1.24 GB/s` | `0.808 ms/MB` |
| `calloc` + parallel first-touch write `t = 2` | `32.47 ms` | `37.65 ms` | `2.07 GB/s` | `0.484 ms/MB` |
| `calloc` + parallel first-touch write `t = 4` | **`17.18 ms`** | **`22.33 ms`** | **`3.91 GB/s`** (**`3.16×`** vs `t=1`) | **`0.256 ms/MB`** |

This single table explains the entire i9-10900K `8.39 vs 2.98 GB/s` gap: on a 10-core CPU, 10 workers can decode + replay at ~`8.4 GB/s`, but a single core executing `Output::write` (`memcpy` + 65,536 serial 4 KiB page faults) caps out at ~`2.98 GB/s`.

---

## 2. Executable Storage-Effect Witnesses and Prospective Strategy Pricing

### 2.1 Static Storage-Effect Witnesses (8/8 PASS)

Extended `research/resource_model/src/storage_effects.rs` with four executable witnesses verifying safe-Rust (`#![forbid(unsafe_code)]`) direct-placement invariants before editing `src/`:

1. `witness_direct_carve_disjoint_and_ch0_overshoot`: Monotonic `split_at_mut` carving grants disjoint `&mut [u8]` ownership across workers, and `replay`'s Zone-2 wide stores stay strictly inside each chunk's carved slice even when initialized with poisoned bytes.
2. `witness_direct_carve_spill_stitch`: Under-estimated `ISIZE` hints (partial prefix, tiny 5 KiB hint, and exact hint) cleanly switch to `Dest::Spill` and stitch in exact sequence order with zero data loss or reordering.
3. `witness_direct_carve_ch0_window_handoff`: Direct-stretch handoff (`len ∈ {0, 1234, 32768, 51768}`) preserves the exact 32 KiB `Carry` sliding window.
4. `witness_direct_carve_multimember_fault1`: Enforces member-local `member_base` isolation across concatenated members (rejecting cross-member match distances at byte 0, inside chunk 0, and inside chunk 1).

### 2.2 Candidate Strategies Priced Prospectively (`fresh_forecasts_frozen.json`, commit `804920a`)

Hardware primitives were fit strictly on the 6 training workloads (`wd_like_64m`, `silesia_like_64m`, `long_match_32m`, `short_match_32m`, `single_chunk_4m`, `stored_mixed_16m`) plus the microbenchmark (`F0` baseline train MAPE `19.75%`, held-out MAPE `23.79%`) and frozen across all 16 workloads (6 train, 6 core held-out, 4 held-out fresh stress: `wd_like_128m`, `mm_lead2b_wd32m`, `mm_8x_wd32m`, `stored_32m`):

- **`F0_v012_baseline`:** Exact `v0.1.2` (`decode_direct_vec` with `resize(0)` at `t=1`; `decode_stream` -> `Output` at `t >= 2`).
- **`F1_direct_carve` (Selected):** `try_alloc_zeroed` (`calloc` demand-zero, zero userspace `memset(0)`), 1-pass `decode_direct_stretch` bypass when `s.len() == 2`, and `pipeline_fresh` (`threads - 1` helpers + calling thread, monotonic `split_at_mut` direct carving into `out`, parallel first-touch faults, zero `st.outs`, fallible `Dest::Spill` overflow stitch).
- **`F2_twophase_exact` (Ruled out a priori):** Barrier between Pass 1 (all $N$ chunks) and Pass 2 (exact total-size `calloc` + parallel replay). Holds all $N$ `TokenStream`s live simultaneously (`silesia_like_64m` RSS `140.0 MiB` vs `F1`'s `110.7 MiB`, `stored_32m` `102.8 MiB` vs `75.2 MiB`), spills L3, and suffers barrier stall (`6.28 GB/s` vs `6.62 GB/s` forecast at i9 10T).
- **`F3_direct_carve_ch0` (Deferred):** Runs chunk 0 in 1-pass direct while workers run Pass 1 on chunks $1..N-1$. Marginal i9 10T delta (`6.65` vs `6.62 GB/s`, `+0.5%`), slower on `wd_like_64m t=4` (`0.610x` vs `0.532x`) and `long_match_32m t=4` (`0.690x` vs `0.507x`) due to serializing chunk 0's unknown `out_len` before chunks $1..N-1$ can carve into `out`.
- **`F4_direct_carve_ch0_c256k` (Ruled out a priori):** Forces 256 KiB chunks at `t >= 4`. Causes `1.39×–1.90×` regressions on stored-block streams (`stored_mixed_16m`, `stored_32m`) from $4\times$ more `STORED_AFTER = 64 KiB` finder scans.
- **`F5_neg_resize_carve` (Negative falsifier, ruled out):** `try_reserve_exact` + serial `out.resize(hint, 0)` before parallel `split_at_mut`. Recreates the serial fault/memset brick wall (`2.99 GB/s` at i9 10T vs `2.98 GB/s` baseline).

### 2.3 Prospective i9-10900K `wd-256` Scaling Forecast (Frozen in `804920a`)

| Threads | `v0.1.2` Obs Stream | `v0.1.2` Obs Fresh | `F0` Model | **`F1_direct_carve` Forecast** | `F2` Forecast | `F5` (Neg) Forecast |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `1.543 GB/s` | `1.164 GB/s` | `1.16 GB/s` | **`1.29 GB/s`** (`1.11×`) | `1.29 GB/s` | `1.16 GB/s` |
| 2 | `2.008 GB/s` | `1.953 GB/s` | `1.65 GB/s` | **`1.53 GB/s`** (`0.93×` model; `0.78×` / `1.28×` wall vs obs) | `1.50 GB/s` | `1.26 GB/s` |
| 4 | `3.725 GB/s` | `2.871 GB/s` | `2.65 GB/s` | **`2.92 GB/s`** (`1.10×`) | `2.86 GB/s` | `1.96 GB/s` |
| 6 | `5.279 GB/s` | `2.840 GB/s` | `2.65 GB/s` | **`4.20 GB/s`** (`1.58×`) | `4.00 GB/s` | `2.42 GB/s` |
| 8 | `6.521 GB/s` | `2.811 GB/s` | `2.64 GB/s` | **`5.23 GB/s`** (`1.98×`) | `5.46 GB/s` | `2.70 GB/s` |
| **10** | **`8.391 GB/s`** | **`2.980 GB/s`** | **`2.88 GB/s`** | **`6.62 GB/s`** (**`2.22×`** vs obs) | `6.28 GB/s` | `2.99 GB/s` |
| 16 | `8.271 GB/s` | `2.890 GB/s` | `2.88 GB/s` | **`6.39 GB/s`** (`2.21×`) | `6.06 GB/s` | `2.99 GB/s` |
| 20 | `7.787 GB/s` | `2.742 GB/s` | `2.88 GB/s` | **`5.74 GB/s`** (`2.09×`) | `5.51 GB/s` | `2.88 GB/s` |

---

## 3. Three-Iteration Implementation and Iteration from Forecast Misses

1. **Iteration 1 (`cand_f1`, `ab_fresh_cand_f1.json`):** Implemented `src/decode/fresh.rs` (`pipeline_fresh` + 1-chunk direct bypass) and `try_alloc_zeroed` with `PROBE_THRESHOLD = 32 MiB`.
   - **Result:** 48/48 CRC-32 parity exact; `t = 4` **16/16 faster** (`wd_like_64m` `0.475x`, RSS `-36.7%`); `t = 1` Cachegrind `Dw -72.6%`.
   - **Two misses diagnosed:**
     - `stored_32m t = 1` regressed `1.041x` (`SLOWER`): `strace` caught a redundant `33.6 MB` `mmap`+`munmap` probe triggered by `PROBE_THRESHOLD = 32 MiB` on normal 32–128 MiB files.
     - `t = 2` trailed `v0.1.2` by `+5%–12%` on 4 compute-heavy workloads (`short_match_32m 1.116x`, `silesia_like_64m 1.069x`, `balanced_32m 1.057x`, `wd_like_64m 1.050x`), despite `-5%` to `-13%` less CPU and `-15%` to `-22%` lower RSS — because `v0.1.2` silently ran `2 + 1 = 3` OS threads while `F1` strictly honored `2` OS threads.
2. **Iteration 2 (`cand_f2`, `ab_fresh_cand_f2.json`):** Tested two changes simultaneously:
   - Raised `try_alloc_zeroed` probe gate to `n > 256 MiB || n > 32 * compressed_len` -> removed the redundant `mmap`/`munmap` on 32–128 MiB files (`stored_32m t = 1` `1.041x -> 0.993x`), though later independent review caught that skipping the probe and using a separate temporary reserve before infallible `vec![0u8; n]` did not satisfy true OOM fallibility (resolved in Section 6 via `bytemuck::allocation::try_zeroed_vec`).
   - Tested bounded-wave `split_direct_2t` at `t = 2` (front 45% 1-pass direct on calling thread + `<= 6` back Pass-1 chunks on 1 helper, then 2-thread replay) -> **MEASURED NEGATIVE RESULT**: wave barriers, per-wave `std::thread::scope` respawns, unpooled back `TokenStream`s, and fixed 45/55% Phase-A imbalance regressed `silesia_like_64m` (`1.069x -> 1.199x SLOWER`), `balanced_32m` (`1.057x -> 1.265x SLOWER`), `dynamic_only_16m` (`0.887x -> 1.205x SLOWER`), `stored_32m` (`0.859x -> 1.063x`), and `wd_like_128m` (`0.931x -> 1.185x`) while adding ~350 lines of branching complexity.
3. **Iteration 3 (`cand_f3`, commit `36c8e20`, `ab_fresh_cand_f3.json`):** Reverted the rejected `split_direct_2t` experiment, returning to the single unified, barrier-free `pipeline_fresh` for all `threads >= 2`. Passed `cargo fmt`, `clippy --all-targets -- -D warnings`, `cargo doc --no-deps` (`-D warnings`), 50/50 tests, and 2,000/2,000 checked parity fuzz cases (`UPIGZ_CASES=2000 UPIGZ_SEED=42`) prior to the independent review and defect fixes in Section 6.

---

## 4. Before / After Resource Receipts (`cand_f3` vs `v0.1.2`)

### 4.1 Fresh Whole-Output A/B Results (`ab_fresh_cand_f3.json`, 48/48 Exact CRC-32 Parity, 5 Mirrored Cold Pairs)

`call_ratio < 1.0` means `cand_f3` is faster (`drop_ratio` includes freeing the output `Vec<u8>`).

| Workload (Split) | `t = 1` Call (`drop`) | `t = 2` Call (`cpu`, RSS) | **`t = 4` Call (`drop`)** | **`t = 4` GB/s (`0.1.2 -> f3`)** | **`t = 4` Faults (`0.1.2 -> f3`)** | **`t = 4` RSS MiB (`0.1.2 -> f3`)** | `t = 4` Verdict |
|---|---:|---|---:|---:|---:|---:|---|
| `wd_like_64m` (train) | **`0.943x`** (`0.945x`) | `1.145x` (`0.932x`, `-22.5%`) | **`0.461x`** (`0.479x`) | **`0.50 -> 1.09`** (**`2.17×`**) | `34,400 -> 21,821` (`-36.6%`) | `134.4 -> 85.1` (`-36.7%`) | **FASTER** |
| `silesia_like_64m` (train) | **`0.968x`** (`0.968x`) | `1.124x` (`0.947x`, `-16.1%`) | **`0.792x`** (`0.802x`) | **`0.56 -> 0.70`** (`1.26×`) | `35,094 -> 28,181` (`-19.7%`) | `137.1 -> 110.1` (`-19.7%`) | **FASTER** |
| `long_match_32m` (train) | **`0.948x`** (`0.951x`) | **`0.743x`** (`0.683x`, `-44.6%`) | **`0.562x`** (`0.575x`) | **`0.48 -> 0.85`** (`1.78×`) | `18,995 -> 10,775` (`-43.3%`) | `74.3 -> 42.3` (`-43.1%`) | **FASTER** |
| `short_match_32m` (train) | `0.969x` (`0.971x`) | `1.096x` (`0.963x`, `-9.5%`) | **`0.863x`** (`0.861x`) | **`0.50 -> 0.58`** (`1.16×`) | `19,836 -> 15,703` (`-20.8%`) | `77.5 -> 61.3` (`-20.9%`) | **FASTER** |
| `single_chunk_4m` (train) | **`0.908x`** (`0.908x`) | **`0.464x`** (`0.586x`, `0.0%`) | **`0.516x`** (`0.525x`) | **`0.33 -> 0.64`** (`1.94×`) | `2,602 -> 1,353` (`-48.0%`) | `13.0 -> 13.0` (`0.0%`) | **FASTER** |
| `stored_mixed_16m` (train) | `0.976x` (`0.977x`) | **`0.824x`** (`0.809x`, `-25.1%`) | **`0.643x`** (`0.654x`) | **`0.48 -> 0.75`** (`1.56×`) | `12,500 -> 8,839` (`-29.3%`) | `49.1 -> 34.8` (`-29.1%`) | **FASTER** |
| `marker_persist_32m` (heldout) | **`0.911x`** (`0.917x`) | **`0.418x`** (`0.437x`, `-49.4%`) | **`0.405x`** (`0.423x`) | **`0.46 -> 1.14`** (**`2.47×`**) | `16,919 -> 8,499` (`-49.8%`) | `66.6 -> 33.7` (`-49.4%`) | **FASTER** |
| `marker_extinct_32m` (heldout) | **`0.954x`** (`0.953x`) | `1.102x` (`0.937x`, `-20.1%`) | **`0.590x`** (`0.613x`) | **`0.65 -> 1.09`** (`1.69×`) | `19,155 -> 12,630` (`-34.1%`) | `74.9 -> 49.4` (`-34.0%`) | **FASTER** |
| `balanced_32m` (heldout) | `0.997x` (`0.997x`) | `1.135x` (`0.948x`, `-6.6%`) | **`0.691x`** (`0.708x`) | **`0.62 -> 0.90`** (`1.45×`) | `17,771 -> 14,095` (`-20.7%`) | `69.5 -> 55.1` (`-20.7%`) | **FASTER** |
| `imbalanced_32m` (heldout) | `0.932x` (`0.934x`) | **`0.847x`** (`0.811x`, `-24.3%`) | **`0.587x`** (`0.604x`) | **`0.55 -> 0.93`** (`1.70×`) | `19,200 -> 14,330` (`-25.4%`) | `75.0 -> 56.1` (`-25.2%`) | **FASTER** |
| `multi_chunk_16m` (heldout) | **`0.931x`** (`0.929x`) | **`0.601x`** (`0.689x`, `-41.6%`) | **`0.599x`** (`0.613x`) | **`0.37 -> 0.61`** (`1.67×`) | `9,689 -> 5,612` (`-42.1%`) | `38.2 -> 22.2` (`-41.9%`) | **FASTER** |
| `dynamic_only_16m` (heldout) | **`0.946x`** (`0.947x`) | `1.029x` (`0.918x`, `-16.4%`) | **`0.753x`** (`0.758x`) | **`0.42 -> 0.56`** (`1.33×`) | `12,324 -> 8,797` (`-28.6%`) | `47.9 -> 34.3` (`-28.4%`) | **FASTER** |
| `wd_like_128m` (stress) | **`0.938x`** (`0.940x`) | `1.094x` (`0.848x`, `-14.8%`) | **`0.477x`** (`0.494x`) | **`0.60 -> 1.25`** (**`2.10×`**) | `52,804 -> 40,158` (`-23.9%`) | `206.3 -> 156.9` (`-23.9%`) | **FASTER** |
| `mm_lead2b_wd32m` (stress) | `0.948x` (`0.951x`) | **`0.701x`** (`0.739x`, `-40.4%`) | **`0.549x`** (`0.571x`) | **`0.42 -> 0.77`** (`1.82×`) | `19,814 -> 11,085` (`-44.1%`) | `77.5 -> 43.5` (`-43.9%`) | **FASTER** |
| `mm_8x_wd32m` (stress) | **`0.962x`** (`0.965x`) | **`0.707x`** (`0.719x`, `-18.4%`) | **`0.754x`** (`0.760x`) | **`0.35 -> 0.47`** (`1.33×`) | `13,103 -> 10,729` (`-18.1%`) | `51.0 -> 41.9` (`-17.8%`) | **FASTER** |
| `stored_32m` (stress) | `0.988x` (`0.989x`) | **`0.861x`** (`0.910x`, `-8.1%`) | **`0.689x`** (`0.697x`) | **`0.48 -> 0.70`** (`1.45×`) | `20,094 -> 18,278` (`-9.0%`) | `78.8 -> 71.7` (`-9.0%`) | **FASTER** |

- **`t = 4` fresh:** **16/16 statistically `FASTER` (`0.405x` to `0.863x`, `1.16×` to `2.47×` speedup)**, with **`-9.0%` to `-49.8%`** fewer minor page faults, **`0.0%` to `-49.4%`** peak RSS (`single_chunk_4m` `0.0%`, all 15 multi-chunk workloads `-9.0%` to `-49.4%`), and **`drop_inc` ratios matching `call` ratios within `0.002–0.023x`**.
- **`t = 1` fresh:** **10/16 `FASTER`, 6/16 `INCONCLUSIVE`, 0 `SLOWER`** (`0.908x` to `0.997x`, every point estimate `< 1.0x`).
- **`t = 2` fresh (proportionality check):** **9/16 `FASTER`** (`0.418x` to `0.861x`), **2/16 `INCONCLUSIVE`**, and **5/16 `SLOWER`** (`1.094x` to `1.145x`) — on every single one of those 5 workloads, `cand_f3` uses **`-3.7%` to `-15.2%` LESS total CPU time** and **`-6.6%` to `-22.5%` LESS peak RSS and minor faults**, with the wall-time gap caused solely by `v0.1.2` spawning 3 OS threads (`2` workers + `1` writer) on a 4-vCPU box when asked for `threads = 2`, whereas `cand_f3` strictly honors `threads = 2`. On bare-metal 10-core i9 (`wd-256`), the frozen model forecasts `1.53 GB/s` vs `v0.1.2` observed `1.953 GB/s` (`0.78×` throughput / `1.28×` wall), so the i9 qualification measures `t = 2` explicitly as a recorded trade-off cell alongside `1, 4, 10, 20`T.

### 4.2 Allocator Census (`strace`, `strace_fresh_v012.json` vs `strace_fresh_cand_f3.json`)

| Workload | `t` | `mmap` calls (`0.1.2 -> f3`) | `mremap` calls | `munmap` MB (`0.1.2 -> f3`) | `clone` threads (`0.1.2 -> f3`) |
|---|---:|---:|---:|---:|---:|
| `wd_like_64m` | 1 | `6 -> 6` (`75.4 -> 75.4 MB`) | `0 -> 0` | `75.3 -> 75.3` | `0 -> 0` |
| `wd_like_64m` | 4 | **`46 -> 39`** (`609.2 -> 557.6 MB`) | `34 -> 33` | `88.6 -> 95.5` | **`8 -> 7`** |
| `wd_like_128m` | 4 | **`46 -> 39`** (`684.4 -> 633.6 MB`) | `39 -> 30` | **`259.1 -> 130.9`** | **`8 -> 7`** |
| `mm_lead2b_wd32m` | 4 | **`38 -> 29`** (`552.5 -> 382.2 MB`) | `23 -> 16` | **`184.7 -> 36.9`** | **`6 -> 5`** |
| `mm_8x_wd32m` | 4 | **`39 -> 32`** (`498.8 -> 353.1 MB`) | `15 -> 15` | **`142.8 -> 43.2`** | **`7 -> 6`** |
| `stored_32m` | 1 | **`6 -> 6`** (`67.2 -> 67.2 MB`, `f1` was `7`) | `0 -> 0` | `67.2 -> 67.2` | `0 -> 0` |
| `stored_32m` | 4 | **`40 -> 32`** (`554.3 -> 547.9 MB`) | `20 -> 12` | **`183.8 -> 41.2`** | **`8 -> 7`** |

### 4.3 Deterministic Valgrind Cachegrind (`--fair-sched=yes`, `cachegrind_fresh_v012.json` vs `cachegrind_fresh_cand_f3.json`)

| Workload | `t` | Contract | `Ir` (`0.1.2 -> f3`) | `Dw` (`0.1.2 -> f3`) | `DLm` (`0.1.2 -> f3`) |
|---|---:|---|---:|---:|---:|
| `single_chunk_4m` | 1 | fresh | `22.95M -> 18.76M` (**`-18.28%`**) | `5.81M -> 1.61M` (**`-72.23%`**) | `0.07M -> 0.07M` (`+0.01%`) |
| `single_chunk_4m` | 4 | fresh | `40.52M -> 18.79M` (**`-53.63%`**) | `11.35M -> 1.65M` (**`-85.51%`**) | `0.15M -> 0.07M` (**`-51.49%`**) |
| `multi_chunk_16m` | 1 | fresh | `90.47M -> 73.68M` (**`-18.56%`**) | `23.10M -> 6.32M` (**`-72.64%`**) | `0.29M -> 0.29M` (`+0.00%`) |
| `multi_chunk_16m` | 4 | fresh | `165.29M -> 146.65M` (**`-11.27%`**) | `45.28M -> 27.98M` (**`-38.21%`**) | `0.63M -> 0.37M` (**`-42.14%`**) |
| `stored_mixed_16m` | 4 | fresh | `195.57M -> 183.17M` (**`-6.34%`**) | `42.43M -> 31.30M` (**`-26.22%`**) | `0.76M -> 0.59M` (**`-21.60%`**) |
| `dynamic_only_16m` | 4 | fresh | `480.92M -> 467.17M` (**`-2.86%`**) | `67.12M -> 54.71M` (**`-18.50%`**) | `0.72M -> 0.53M` (**`-26.10%`**) |
| `multi_chunk_16m` | 1 | **stream** | `77.98M -> 77.98M` (**`+0.00%`**) | `10.64M -> 10.64M` (**`+0.00%`**) | `0.03M -> 0.03M` (`+0.04%`) |
| `multi_chunk_16m` | 4 | **stream** | `163.44M -> 163.44M` (**`+0.00%`**) | `44.76M -> 44.76M` (**`+0.00%`**) | `0.37M -> 0.37M` (`+0.00%`) |
| `dynamic_only_16m` | 4 | **stream** | `479.07M -> 479.08M` (**`+0.00%`**) | `66.60M -> 66.60M` (**`+0.00%`**) | `0.45M -> 0.45M` (`+0.00%`) |

### 4.4 Streaming and CLI Non-Regression (Retaining Ordinary Layout `D` Alongside Diagnostic Layout `J`)

- **Streaming (`ab_stream_nonreg_f3.json`, `decode_to`):** **0/8 regressions** (`t = 1`: `0.954x–1.000x`, 3 `FASTER` / 1 `INCONCLUSIVE`; `t = 4`: `0.988x–1.068x`, all 4 `INCONCLUSIVE`; across all 7 recorded streaming Cachegrind cells in `cachegrind_fresh_cand_f3.json`, `Ir` delta is `-0.02%` to `+0.01%`).
- **Ordinary CLI Layout `D` (`ab_cli_nonreg_f3.json`, default `-C target-cpu=x86-64-v3`, retained as primary deployed CLI evidence):**
  - `t = 1`: `wd_like_64m` **`1.035x [1.016, 1.053]` (`SLOWER`)**, `silesia_like_64m` **`1.057x [1.023, 1.091]` (`SLOWER`)**, `short_match_32m` **`1.077x [1.027, 1.129]` (`SLOWER`)**, `stored_mixed_16m` `1.007x [0.967, 1.048]` (`INCONCLUSIVE`).
  - `t = 4`: `wd_like_64m` `1.016x`, `silesia_like_64m` `1.008x`, `short_match_32m` `1.043x`, `stored_mixed_16m` `0.987x` (all 4 `INCONCLUSIVE`).
- **Diagnostic CLI Layout `J` (`ab_cli_nonreg_f3_jcc.json`, `-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp`, 6 mirrored pairs):**
  - All 8 cells `INCONCLUSIVE` (**0/8 `SLOWER`**): `wd_like_64m` `0.960x` (`t=1`) / `1.025x` (`t=4`), `silesia_like_64m` `1.006x` (`t=1`) / `1.003x` (`t=4`), `short_match_32m` `0.999x [0.993, 1.005]` (`t=1`) / `0.961x` (`t=4`), `stored_mixed_16m` `1.046x [0.977, 1.119]` (`t=1`) / `1.014x [0.960, 1.070]` (`t=4`).
  - Both Layout `D` (ordinary deployed binary, gated under `PERFORMANCE-POLICY.md` §2) and Layout `J` (diagnostic JCC-alignment control) are measured and reported side by side in the physical i9 qualification (`bench-i9-qual-0-1-3`).

---

## 5. Quantitative Forecast Reconciliation (`fresh_forecasts_frozen.json` vs `ab_fresh_cand_f3.json`)

Scoring the untouched pre-implementation frozen forecasts (`804920a`) against observed `cand_f3` across all 48 cells (`price_fresh.py score`):
- **Direction match:** **`44 / 48`** (`91.7%`).
- **Median APE:** **`13.06%`** overall (**`13.37%`** across the 30 held-out / stress cells).
- **Peak RSS accuracy:** Predicted vs observed RSS ratios matched within `~1–2%` on almost all multi-chunk workloads (`wd_like_64m t=4`: pred `0.629x` vs obs `0.634x`; `silesia_like_64m t=4`: `0.799x` vs `0.803x`; `wd_like_128m t=4`: `0.759x` vs `0.761x`; `stored_32m t=4`: `0.923x` vs `0.910x`).

Every systematic error cluster has a concrete, verified mechanical explanation:

1. **`t = 1` fresh (`-8%` to `-24%` over-optimistic forecast, e.g., `wd_like_64m` pred `0.819x` vs obs `0.943x`):**
   - *Cause:* The frozen model priced `v0.1.2`'s `out.resize(next_len, 0)` using the whole-buffer `serial_reserve_plus_resize0` (`0.36 ms/MB` extra over faults), whereas `v0.1.2` called `out.resize` in 64 KiB L2-hot stripes (`~0.08–0.12 ms/MB` userspace `rep stosb` cost). The Cachegrind `-72.6% Dw` reduction is exact, and its true wall-time benefit is `4%–9%` rather than `15%–20%`.
2. **`single_chunk_4m` and `marker_persist_32m` at `t = 2, 4` (`+35%` to `+55%` conservative forecast, obs `0.405x–0.516x` vs pred `0.626x–0.696x`):**
   - *Cause:* The frozen `F1` simulator modeled `F1` through 2-pass M3a even when `chunks == 1` (reserving 1-pass chunk-0 for `F3`), whereas the implementation bypassed straight into 1-pass `decode_direct_stretch` whenever `s.len() == 2` (`Ir -53.6%`, `Dw -85.5%` on `single_chunk_4m t=4`).
3. **`mm_8x_wd32m` at `t = 2, 4` (2 of the 4 direction misses: pred `1.396x / 1.133x` vs obs `0.707x / 0.754x`):**
   - *Cause:* The frozen model assumed each of the 8 concatenated 4 MiB members would enter multi-chunk `pipeline_fresh` and pay `Dest::Spill` after the 4 MiB EOF `ISIZE` ran out. In reality, each 4 MiB member compresses to `~430 KiB < 1 MiB`, so every member has `s.len() == 2` and runs 1-pass `decode_direct_stretch` in place — turning a predicted regression into a **`1.33×–1.41×` win** with `-18%` RSS.
4. **`wd_like_64m t=2` and `marker_extinct_32m t=2` (the other 2 direction misses: pred `0.935x / 0.959x` vs obs `1.145x / 1.102x`):**
   - *Cause:* On the 4-vCPU VM, `v0.1.2`'s unbudgeted 3rd OS thread (`2` workers + `1` writer) overlapped more `Output::write` latency than the frozen simulator's conservative writer overlap estimate.

---

## 6. Post-Audit Defect Resolution (`bytemuck 1.25.2`, `Fatal` Enum, and OOM Verification)

Independent review of `36c8e20` identified two blocking correctness defects and four minor cleanups, all resolved before physical qualification registration:

1. **Blocking Defect #1 — Non-fallible `try_alloc_zeroed` (`SIGABRT` on OOM):**
   - *Reproduction:* On `wd-256.gz` (`268,385,618 B < 256 MiB`) under `RLIMIT_AS = 120 MiB`, released `v0.1.2` returned `Err(Error::Io(OutOfMemory))` on both `t = 1` and `t = 2`, whereas `36c8e20` aborted with `SIGABRT` (`rc = -6`) because `n <= 256 MiB && n <= 32 * len` skipped the probe — and even when probed, a separate `probe.try_reserve_exact(n)` + `drop(probe)` + infallible `vec![0u8; n]` is TOCTOU-unsound.
   - *Evaluation of safe zeroed-allocation crates (keeping `upigz` `#![forbid(unsafe_code)]`, MSRV `1.80`, unchanged API):*
     - **`bytemuck 1.25.2`** (`default-features = false, features = ["extern_crate_alloc"]`, license `Zlib OR Apache-2.0 OR MIT`, edition 2018, `build = false`, **zero transitive dependencies**): `try_zeroed_vec::<u8>(n)` delegates to `try_zeroed_slice_box` (`Layout::array::<u8>(n)` overflow check → `alloc_zeroed(layout)` → null check → `Box::from_raw` → `.into_vec()`). Measured on 64 MiB: **`12.4 µs`** (single `mmap`, zero `memset(0)`), returns `Err(())` cleanly under `RLIMIT_AS = 50 MiB` (`5.1 µs`, `rc = 0`) and `usize::MAX / 2` (`2.6 µs`, `rc = 0`).
     - **`zerocopy 0.8.66`** (`default-features = false, features = ["alloc"]`, MSRV `1.56.0`, license `BSD-2-Clause OR Apache-2.0 OR MIT`): equivalent runtime behavior (`11.8 µs` on 64 MiB, `rc = 0` under `RLIMIT_AS` and overflow), but includes a `build.rs` script and larger compile surface.
     - **Selection:** Pinned narrowly scoped **`bytemuck = { version = "1.25.2", default-features = false, features = ["extern_crate_alloc"] }`** (`cargo tree` adds only `bytemuck v1.25.2`, zero transitive deps).
   - *Lazy zero-slot OOM fallback:* In `decode_fresh`, if `try_alloc_zeroed(hint)` returns `None` (checked lazily inside `members()` after gzip header validation and `one_member` detection), `decode_fresh` falls back directly to `decode_direct_vec` (zero `Slot`s, zero `TokenStream`s, fallible 64 KiB `try_reserve` growth), preventing `TokenStream` doubling from aborting under tight `RLIMIT_AS` during `Dest::Spill`. `Dest::Spill` itself also uses `try_alloc_zeroed(len)`.
   - *Verified 26/26 `RLIMIT_AS` matrix:* `wd-256.gz` at `RLIMIT_AS ∈ {80, 100, 120, 150, 200} MiB × t ∈ {1, 2, 4, 10}` and `r64.gz` (60 MiB single chunk) at `{50, 60} MiB × t ∈ {1, 2, 4}` all returned `Err(Error::Io(OutOfMemory))` with `rc = 0` (zero aborts). `strace` on `wd-256.gz` `t = 1` confirmed a single `268,386,304 B` `mmap`/`munmap` pair (zero redundant probes).
2. **Blocking Defect #2 — `st.fatal` concurrent overwrite race:**
   - Replaced `fatal: Option<Err>` + `OOM_ERR` string matching in `src/decode/fresh.rs` with typed `enum Fatal { Invalid(Err), Oom }` and `st.fatal.get_or_insert(...)` so concurrent workers cannot clobber `Invalid` with `Oom` or vice versa.
3. **Cleanups & test additions:**
   - Removed unreachable `alone_fresh` (`o >= carry.hist` holds inductively; documented and `debug_assert!`ed).
   - Switched `spill_total` in `pipeline_fresh` to overflow-checked `try_fold(..., usize::checked_add)`.
   - Updated stale `Decoder::decode` doc line in `src/lib.rs` while preserving the exact `# Errors` OOM contract verbatim.
   - Added `parallel_fresh_multi_stretch_continuation_preserves_history` and `try_alloc_zeroed(0 / usize::MAX)` assertions; all 51/51 tests + 2,000/2,000 checked parity fuzz cases (`UPIGZ_SEED=23`) pass.

See `docs/journal/2026-12-30-i9-qual-0.1.3/registration.md` and `review.md` for the frozen prospective physical i9 qualification against exact released `upigz 0.1.2`.

# Executable Resource Model of Published `upigz 0.1.0`

An independently inspectable, `#![forbid(unsafe_code)]` executable resource description of published
`upigz 0.1.0` (`src/` at `py-0.1.0` / `cb1310f`), separating **exact machine-independent resource
bounds** from **calibrated VM hardware predictions**, accompanied by an executable storage-effect
and lifetime-reuse verifier and a discrete-event simulator of `src/decode/stream.rs:pipeline()`.

## Published 0.1.5 timing checkpoint

The [wall-time model](wall/README.md) projects semantic work through direct and parallel schedules.
It includes prospective VM scores, a build-specific price audit, an executable export and a
[physical review handoff](wall/HANDOFF.md). Earlier models and the storage readout below retain their original scope.

## Architecture

| File | Role |
|---|---|
| `src/model.rs` | Line-for-line ticking executable model of `upigz 0.1.0` (`Horizon`, `Lut16Nibble`, `precode_complete`, `header_ok`, `TokenDecoder` + `RingLinear`, `Carry::pass` + `resolve_phi_valid`, 3-zone `replay` + `crc32fast`, `alone` vs `pipeline`), verified byte-for-byte against the published crate |
| `src/storage_effects.rs` | Executable version-aliasing & lifetime-reuse verifier: reproduces the modulo-ring clobber witnesses (`W` splat, `W+18` vs `W+19`), verifies poisoned-buffer `replay()` non-observability (`keep-out-len`), and verifies linear-rewind `u8` non-aliasing + multi-member `FAULT-1` guard (`direct-1t`) |
| `src/schedule.rs` | Exact discrete-event simulator of `stream.rs:pipeline()` (`threads` workers, `cap = threads + 2` slots and `out` buffers, `GoOn > Replay > Start` priority, serial `drain`/`Carry::pass`, serial caller `sink.write_all` / `Output::write`) |
| `src/workloads.rs` | Deterministic generator for 6 discriminating workload pairs (12 `.gz` files compressed with `gzip -6 -n`) isolating macro Wikidata-vs-Silesia structure, symbol/match-length density, marker persistence vs extinction, per-chunk expansion skew, `alone()` vs `pipeline()`, and stored-block finder fallback |
| `scripts/vm_bench.py` | Controlled mirrored-pair VM harness (geometric mean, 95% Student-t CI, A/A control) and deterministic Cachegrind (`--cache-sim=yes --branch-sim=yes`) validator |
| `scripts/libdeflate_ref.c` | Minimal C reference driver calling system `libdeflate.so.0` (`fresh`) and `zlib` (`stream`/`fresh`) on the same workloads |
| `scripts/price_candidates.py` | Fits a 5-primitive NNLS hardware model on 6 training workloads, evaluates out-of-sample on 6 held-out workloads, and writes frozen pre-implementation candidate forecasts (`evidence/candidate_forecasts_frozen.json`) |
| `scripts/score_forecasts.py` | Scores frozen pre-implementation forecasts against controlled VM A/B receipts |

## Explicit Separation of Contracts

Every workload is accounted across four distinct contracts that are never mixed:

1. **Serial (`threads = 1`, `decode_to` to `/dev/null`):** In published `0.1.0`, files with `C > 1 MiB` still run `find_chunks(1, false)`, spawn a worker thread + `Mutex`/`Condvar`, allocate `cap = 3` `Slot`s (`819 KiB`), run Pass 1 (`RingLinear` 16-bit + `TokenStream`), `Carry::pass` (32 KiB alloc + `resolve_phi_valid`), re-zero `out` via `job.out.clear()` + `out.resize(len, 0)`, and run Pass 2 (`replay` + CRC). Files with `C <= 1 MiB` enter `alone()` but still allocate `cap = 3` `Slot`s and run the two-pass M3a path.
2. **Bounded streaming (`Decoder::decode_to`):** Holds compressed input `C` plus up to `cap = threads + 2` `Slot`s, `TokenStream`s, `out` buffers, and `Carry` windows. Output goes straight to `sink` with zero whole-output allocation.
3. **Fresh whole output (`Decoder::decode`):** Pre-reserves `Vec<u8>` from `ISIZE`, then streams through `decode_to` into `Output(Vec<u8>)`, paying an additional serial `2U` `memcpy` (read `job.out`, write `Output.0`) plus `ceil(U / 4096)` serial 4 KiB minor page faults on the calling thread.
4. **CLI end-to-end (`upigz` binary):** Adds process startup/teardown, `Input::open` (`C` bytes read + `ceil(C / 4096)` page faults), and `munmap` on exit to the bounded-streaming path.

## Discharged Semantic and Lifetime Proof Obligations

### Claim 1: Write-Before-Read Non-Observability in `replay()` (`keep-out-len`)
- **Statement:** For any `TokenStream`, `window`, `hist_len`, and mutable slice `out` of length `>= tok.out_len` initialized with arbitrary stale bytes from a previous chunk, if `replay(tok, window, hist_len, &mut out[..len])` returns `Ok(crc)`, then: (i) zero pre-existing bytes of `out` were read during execution; (ii) every byte in `out[0..len]` was written by this invocation; and (iii) `crc` depends solely on `tok`, `window[WINDOW - hist_len..]`, and `hist_len`.
- **Proof sketch:** Induct on the command loop invariant `I(o, hashed)`: all indices in `[0, o)` were written by this call and `hashed <= o`. Base `o = 0, hashed = 0` holds vacuously. Every literal write fills `[o, o + n)` (or `[o, o + 8)` in Zone 2 with `o <= out_len - 322`) from `lits`. Every match read accesses either `window[WINDOW - (dist - o)..]` (guarded by `dist <= o + hist_len`), `out[0..o]` (`hist`), or already-written prefix indices of the current match (`i < o + from_win + i` for `from_win >= 1`; `filled - dist + W <= filled` for `dist >= W` with `W in {8, 32}`; `step <= filled` in exponential doubling). Wide-store surplus writes land strictly in `[o + len, o + rounded) ⊆ [o + len, out_len)` and are never read before being overwritten by subsequent tokens. Final check `lp == lits_len && o == out_len` guarantees full coverage of `[0, out_len)`, and on `Err` `pipeline()` sets `st.fatal` without calling `sink.write_all`.
- **Executable verification:** `storage_effects::verify_poisoned_replay` initializes every slot of `out` to `Cell::Stale(idx)` and verifies zero `Stale` reads and exact byte equality across all 12 workloads.

### Claim 2: Linear-Rewind `u8` Non-Aliasing and Multi-Member `FAULT-1` Guard (`direct-1t`)
- **Statement:** In `decode_direct_to`'s reusable buffer of size `WINDOW + DIRECT_STRIPE + LIN_OUT_MARGIN` (`164,162` B), wide match stores (`32`-byte and `8`-byte overshoot, `dist == 1` 32-byte splat) never overwrite live history `[o - WINDOW, o)`, and no match in member `k > 0` can read bytes belonging to member `k - 1` (including across empty stored blocks).
- **Proof sketch:** Unlike a modulo-`W` ring (where `C >= W + (p - l)` is required and `W + 18` fails for surplus 19, witnessed by `check_capacity_bound_w_plus_18_vs_19`), linear rewind executes strictly between symbols when `o >= WINDOW + DIRECT_STRIPE`. Every store within a fast-loop iteration writes to `[o, o + 2 + 288) ⊆ [o, o + LIN_OUT_MARGIN)`, strictly above `o` and disjoint from `[o - WINDOW, o)`. Multi-member safety maintains the invariant `o >= WINDOW` and `o - member_base == member_out.min(o)` at every symbol boundary (including after empty stored blocks, where `member_base = WINDOW - member_out.min(WINDOW)`). Since every match checks `1 <= dst <= o - member_base`, every read index `o - dst >= member_base` lies within the current member's emitted bytes.
- **Executable verification:** `storage_effects::check_direct_u8_linear_rewind_and_fault1`, unit test `direct_empty_stored_block_preserves_member_history`, and `tests/parity.rs` (`a_distance_before_the_start_is_an_error_even_if_the_crc_fits` + 3,000-case checked fuzzing).

### Claim 3: Redundancy of `build_opt` in `header::Decoder::header_ok` (`header-no-build`)
- **Statement:** After `codes_complete(&l[..hlit])` and `codes_complete(&l[hlit..total])` both return `true` (with `hlit <= 286`, `hdist <= 30`, `l[i] <= 15`), `build_opt(..., Allow::Incomplete)` on `LIT_ENOUGH = 2342` (`LB = 11`) and `DIST_ENOUGH = 402` (`DB = 8`) cannot return `Err`, and `header::Decoder` never reads the resulting tables.
- **Proof sketch:** `codes_complete` guarantees `left == 0` at every length `1..=15`, ruling out empty (`max_len == 0`), over-subscribed (`left < 0`), and incomplete (`left != 0`) codes. By Adler's `enough` theorem (RFC 1951 / zlib), `2342` and `402` are tight upper bounds on the total main+subtable entries over all complete canonical prefix codes of `<= 286` (at `LB=11`) and `<= 30` (at `DB=8`) symbols with max bit length 15, ruling out table overflow.

## Reproduction

```bash
# 1. Build and run executable 0.1.0 resource model + storage-effect witnesses
RUSTFLAGS="-C target-cpu=x86-64-v3" cargo build --release --manifest-path research/resource_model/Cargo.toml
./research/resource_model/target/release/upigz-resource-model analyze target/workloads research/resource_model/evidence/model_0_1_0.json

# 2. Run controlled baseline VM timings and Cachegrind validation
gcc -O2 -march=x86-64-v3 research/resource_model/scripts/libdeflate_ref.c -o research/resource_model/target/libdeflate_ref -ldl -lz
python3 research/resource_model/scripts/vm_bench.py baseline --pairs 4
python3 research/resource_model/scripts/vm_bench.py cachegrind

# 3. Generate mathematical bounds and calibrated pre-implementation forecasts
python3 research/resource_model/scripts/price_candidates.py report
```

---

## Extension: Fresh Whole-Output Resource Model (Starting from Released `v0.1.2`)

To characterize and redesign parallel fresh whole-output decompression (`Decoder::decode`, where `v0.1.2` on i9-10900K measured `8.391 GB/s` streaming vs `2.980 GB/s` fresh at 10T), the model was extended from exact tag `v0.1.2` (`6a04bee`, `src` tree `a3da1538`):

| File | Role |
|---|---|
| `src/fresh_model.rs` | Per-workload fresh-output cost decomposition separating necessary DEFLATE semantics from implementation work across strategies `F0`–`F5` (`analyze-fresh`), plus isolated OS page-fault/memcpy/zero-fill microbenchmark (`microbench`) and contract runner (`run-fresh`) |
| `src/storage_effects.rs` | Four additional static storage-effect witnesses (8/8 PASS): `witness_direct_carve_disjoint_and_ch0_overshoot`, `witness_direct_carve_spill_stitch`, `witness_direct_carve_ch0_window_handoff`, and `witness_direct_carve_multimember_fault1` |
| `src/schedule.rs` | Multi-strategy discrete-event simulator (`FreshStrategy`: `F0_v012_baseline`, `F1_direct_carve`, `F2_twophase_exact`, `F3_direct_carve_ch0`, `F4_direct_carve_ch0_c256k`, `F5_neg_resize_carve`) modeling critical-path overlap, writer backpressure, serial vs parallel 4 KiB page faults, and peak RSS |
| `src/workloads.rs` | Four additional held-out fresh-stress workloads (`wd_like_128m`, `mm_lead2b_wd32m`, `mm_8x_wd32m`, `stored_32m`) alongside the 12 core workloads (6 train, 6 held-out) |
| `scripts/bench_fresh.py` | Cold-subprocess mirrored-pair VM harness measuring `call_ms`, `drop_inc_ms`, `cpu_ms`, `ru_minflt`, `VmHWM` RSS, exact CRC-32 parity preflight, `strace` allocator census, Valgrind Cachegrind (`--fair-sched=yes`), and CLI non-regression |
| `scripts/price_fresh.py` | Fits hardware primitives strictly on the 6 training workloads + microbench, validates on 10 held-out workloads, projects the i9-10900K `wd-256` curve (`t = 1..20`), freezes `evidence/fresh_forecasts_frozen.json`, and scores observed A/B receipts |

### Fresh-Output Reproduction

```bash
# 1. Build model runner and verify all 8 static storage-effect witnesses + F0..F5 accounting
RUSTFLAGS="-C target-cpu=x86-64-v3" cargo build --release --manifest-path research/resource_model/Cargo.toml
./research/resource_model/target/release/upigz-resource-model analyze-fresh target/workloads research/resource_model/evidence/fresh_model_0_1_2.json

# 2. Measure isolated OS page-fault / memcpy / calloc scaling microbenchmark
./research/resource_model/target/release/upigz-resource-model microbench 64

# 3. Fit hardware model and score a candidate A/B receipt against frozen forecasts
python3 research/resource_model/scripts/price_fresh.py fit
python3 research/resource_model/scripts/price_fresh.py score \
  --ab-json research/resource_model/evidence/ab_fresh_cand_f3.json \
  --strategy F1_direct_carve
```

---

## The Performance model page

[The site's page](https://lmmx.github.io/upigz/benchmarks/performance-model/) is built from this directory's evidence by
`docs/scripts/performance_model.py`, on every documentation build. [`readout.toml`](readout.toml) says what it reads: the
forecasts and the commit that froze each, the prices and the source files that invalidate them, and what was never measured.
Its header has the format.

**A new study** (streaming storage is already listed, as `planned`) needs no change to the exporter:

1. Commit the forecast as `upigz-forecast-cells/v1`, then set the study's `state = "frozen"`, `forecast` and `frozen_at`.
2. After the measurement, commit it as `upigz-observed-cells/v1`, then set `state = "measured"` and `observed`.

Git's dates decide whether the page calls it a forecast. One committed after its measurement is shown as retrospective.

```bash
# The witnesses' receipt, which CI regenerates and compares
cargo run --release --manifest-path research/resource_model/Cargo.toml -- witnesses research/resource_model/evidence/storage_effects.json
```

---

## Extension: Streaming Live-Storage & Allocation-Lifetime Model (Starting from `0.1.3`)

Motivated by physical i9-10900K streaming peak RSS scaling (`upigz 0.1.3`: `wd-256` `40.3 MiB @ 1T`, `80.0 MiB @ 4T`, `69.4 MiB @ 10T`, `99.7 MiB @ 20T`; `silesia` `67.2 / 121.6 / 107.3 / 131.2 MiB`), the model was extended from exact `0.1.3` (`5da1c63`, `src` tree `169468c61779adca5362638c9765b69400287262`):

| File | Role |
|---|---|
| `src/stream_model.rs` | Executable live-storage, allocation-lifetime, cache-residency, and discrete-event scheduler model for `S0_v013_baseline` + `S1..S6` (`analyze-stream`), plus `/proc/self/status` `VmHWM` / `VmRSS` / `VmStk` / `VmSize` / `ru_minflt` probe (`probe-stream`) |
| `src/storage_effects.rs` | Six additional static storage-effect witnesses (14/14 PASS): `witness_ring_reload_from_phi_goon`, `witness_phi_released_at_commit`, `witness_decoupled_out_cap_deadlock_free`, `witness_out_fallible_replace_and_trim`, `witness_striped_head_replay_exact`, and `witness_chunk0_direct_stream_handoff` |
| `src/workloads.rs` | Six additional streaming-memory stress workloads (`wd_like_256m`, `silesia_like_128m`, `high_ratio_128m`, `low_ratio_32m`, `concat_16x_wd64m`, `concat_4x_mixed64m`) across 22 total deterministic workloads |
| `scripts/bench_stream.py` | Cold-subprocess `launch` + `probe-stream` baseline, mirrored-pair `stream`/`fresh` A/B, end-to-end CLI Layout `D` & `J` A/B, `strace` allocator/clone census, Valgrind Cachegrind, and 44-case `RLIMIT_AS` OOM matrix |
| `scripts/price_stream.py` | Reconciles `VmHWM` RSS against fixed/per-worker/workload-dependent costs (`3.95%` median APE across 110 cells), fits 6-train NNLS primitives, projects physical i9-10900K `wd-256` & `silesia` curves, freezes `evidence/stream_forecasts_frozen.json`, and scores observed A/B receipts |

### Streaming Live-Storage Reproduction

```bash
# 1. Verify all 14 static storage-effect witnesses and analyze S0..S6
RUSTFLAGS="-C target-cpu=x86-64-v3" cargo build --release --manifest-path research/resource_model/Cargo.toml
./research/resource_model/target/release/upigz-resource-model analyze-stream target/workloads research/resource_model/evidence/stream_model_0_1_3.json

# 2. Reconcile baseline RSS and freeze pre-implementation forecasts
python3 research/resource_model/scripts/price_stream.py fit

# 3. Score winning S3_striped_head_tight A/B receipt against frozen forecasts
python3 research/resource_model/scripts/price_stream.py score \
  --ab-json research/resource_model/evidence/ab_stream_final.json \
  --strategy S3_striped_head_tight
```

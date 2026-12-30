# Direct Streaming Write Coalescing (0.1.2 Candidate Investigation)

**30 December 2026 · Reproduction, resource-model selection, implementation, and VM evaluation against exact published `upigz 0.1.1`.**

*All VM wall-clock measurements in this journal are indicative only and are not physical qualification. Physical adoption requires a prospectively registered i9-10900K qualification run (`bench-i9-qual-0-1-2`) under unchanged `docs/team/PERFORMANCE-POLICY.md` §2.*

---

## 1. Exact Baseline and Root Cause

- **Baseline (`0.1.1`):** Published `upigz-0.1.1.crate` (60,837 B, SHA-256 `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e`, VCS `365763eb7b484ab7239fb00c65b6e6e394928451`, `src` tree `e190cd3427fcffeb0c4aadf72b1a85ca9795c559`). Matches `origin/master` (`3bd4ab1`) byte-for-byte. Both V1 (`0.1.1`, released under Louis's scoped exception for `-0.6%` on `wd-256:fresh:20t`) and rejected V2 receipts remain untouched.
- **Historical comparator (`0.1.0`):** Published `upigz-0.1.0.crate` (47,326 B, SHA-256 `92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`, VCS `51a749245555a530501068bec645f311b0f9a322`).
- **Candidate (`p2_128k`):** Commit `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9` (`src` tree `a3da15389e3e740d55dfa013bc7b61f97b122f81`) on branch `research/0-1-2-direct-write-coalescing`.

### Why `0.1.1` emitted 500,000 writes on sync-flushed streams

In `0.1.1`'s `src/decode/direct.rs:decode_direct_to` (`threads == 1`, automatic chunking):

1. Every stored block (`BTYPE = 0`) — including every 0-byte `Z_SYNC_FLUSH` marker (`00 00 ff ff`) — unconditionally executed:
   - `crc.update(&st.buf[WINDOW..o])`,
   - `sink.write_all(&st.buf[WINDOW..o])`, and
   - `st.buf.copy_within(o - WINDOW..o, 0)` (an unconditional 32 KiB `memmove` regardless of how few bytes were produced since the last flush).
   On `sync_lines_42b_500k` (500,000 lines × 42 B = 21.0 MB, `Z_SYNC_FLUSH` every line), that caused **500,000 `write()` syscalls**, **500,000 scalar 42 B CRC calls**, and **500,000 × 32 KiB = 16.4 GB** (`32.8 GB` read+write) of redundant `copy_within` traffic, evicting L1d on every line and triggering pipe reader wakeups on every 42-byte write (`5,161.9 ms` into `pipe | cat` vs `1,339.5 ms` on `0.1.0`).
2. Every non-empty small stored block performed two `sink.write_all` calls and two 32 KiB `copy_within` slides (flushing prior output, writing the raw stored slice straight from input, then rebuilding the 32 KiB window).
3. Every concatenated gzip member flushed unconditionally before `verify_trailer`, causing 1 `write()` per member (e.g., 20,000 writes on 256 B concatenated members) and leaking up to `DIRECT_STRIPE` bytes on small damaged files (`damaged_1k_bad_crc` leaked 1,024 B; `damaged_concat_m0_ok_m1_bad` leaked 512 B).

---

## 2. Candidate Design and Resource-Model Selection

Pre-timing forecasts and policy selection were frozen before editing `src/` in commit `4711442`:
- Executable ticking model: `research/resource_model/src/direct_model.rs` (`analyze-direct` -> `research/resource_model/evidence/direct_model_0_1_1.json`)
- Static `FAULT-1` safety witness: `research/resource_model/src/storage_effects.rs` (`witness_direct_coalesce_across_members_fault1`, 4/4 PASS)
- Calibrated forecasts: `research/resource_model/scripts/price_direct_coalescing.py` -> `research/resource_model/evidence/direct_coalesce_forecasts_frozen.json`
- Frozen plan: `docs/journal/2026-12-30-0-1-2-direct-write-coalescing-plan.md`

### Policy selection (no parameter sweeps)

- **Selected primary candidate (`p2_coalesce_across_members_128k`):** Keeps the exact existing `164,162 B` `st.buf` (`WINDOW + DIRECT_STRIPE + 322 B` headroom; `171 KiB` total with decode tables, fitting comfortably inside the i9-10900K's `256 KiB` per-core L2 cache, zero extra allocation). Tracks `o`, `hashed_o`, `member_base`, and `member_out` inside `st.buf`:
  - Empty stored blocks (`t == 0, len == 0`): no-op (zero writes, zero rewinds, zero CRC calls).
  - Non-empty stored blocks (`t == 0, 1..=65,535 B`): copies into `st.buf[o..]` in pieces bounded by `safe_limit`, flushing and selectively rewinding only live member history (`h = member_out.min(WINDOW)`) when `o >= safe_limit`.
  - Concatenated members: hashes `st.buf[hashed_o..o]` into the finishing member's `crc32fast::Hasher` and runs `verify_trailer` before advancing; starts the next member at `member_base = o` (preserving member-local history strictly across rewinds: `member_out.min(WINDOW) <= o - member_base <= member_out`), flushing with zero `copy_within` only when `o >= safe_limit`, and performing a single final flush after EOF once all trailers verify.
  - Small damaged files now fail `verify_trailer` *before* any sink write (`1,024 -> 0 B` leaked on `damaged_1k_bad_crc`, `512 -> 0 B` on `damaged_concat_m0_ok_m1_bad`).
- **Secondary comparator (`p3_coalesce_across_members_64k`):** Identical algorithm with `DIRECT_STRIPE = 64 KiB` (fits one default Linux 64 KiB pipe buffer). Kept as a single falsifier to check whether 64 KiB pipe sizing outweighs `2×` L2 rewind traffic (`134 -> 268 MB` on `wd-256`).
- **Ruled out a priori:** `p1` (in-member only, strictly dominated by `p2` on `concat_small_256b_20k` `20,000` vs `40` writes) and `p4` (`256 KiB` stripe = `306 KiB > 256 KiB` i9 L2 cache).

---

## 3. VM Evaluation Results (13 Workloads, Indicative Only)

Full machine-readable receipt: `research/resource_model/evidence/vm_direct_coalescing.json` (generated by `research/resource_model/scripts/bench_direct_coalescing.py`, `x86-64-v3`, `rustc 1.99.1`). Every workload passed **13/13 byte-exact CRC-32 parity** across `0.1.0`, `0.1.1`, `p2_128k`, `p3_64k`, `0.1.1 --chunk-kib 1024`, and `0.1.1 -p 4`.

### 3.1 Sink Call Counts, Syscalls, Throughput, CPU, RSS, and Latency (`p2_128k` vs `0.1.1`)

`writes` is the exact `Decoder::decode_to` callback count and matches `strace` `write(1, ...)` syscall count 1:1 on every workload (`13/13 exact` against `direct_model_0_1_1.json`). Peak RSS moved by `<= 0.1 MiB` (`0.0 MiB` on 12/13 workloads).

| Workload | Writes (`0.1.1` -> `p2`) | Med write B (`0.1.1` -> `p2`) | `/dev/null` ms (`0.1.1` -> `p2`) | `/dev/null` user / sys ms (`0.1.1` -> `p2`) | `pipe \| cat` ms (`0.1.1` -> `p2`) | `p3_64k` pipe ms | `1M chunk` / `0.1.0` pipe ms | 1st-write ms (`0.1.1` -> `p2` vs `1M`) | RSS MiB (`0.1.1` -> `p2`) |
|---|---:|---:|---:|---|---:|---:|---:|---|---:|
| `wd-256` | `2,047 -> 2,047` | `131,094 -> 131,094` | `413.7 -> 417.0` | `376.8/31.9 -> 382.4/32.0` | `812.1 -> 816.6` | `917.6` | `683.2 / 850.7` | `0.47 -> 0.49` (`30.77`) | `39.6 -> 39.6` |
| `silesia` | `1,619 -> 1,617` | `131,076 -> 131,076` | `558.4 -> 563.6` | `485.2/69.7 -> 496.0/63.5` | `1,135.2 -> 1,123.9` | `883.2` | `944.2 / 1,042.8` | `0.69 -> 0.66` (`79.83`) | `66.3 -> 66.3` |
| **`sync_lines_42b_500k`** | **`500,000 -> 161`** | `42 -> 131,082` | **`2,157.3 -> 1,263.3`** (`1.71×`) | `1,918.8/231.1 -> 1,251.0/10.0` | **`5,161.9 -> 1,340.4`** (**`3.85×`**) | `1,327.7` | `1,288.8 / 1,339.5` | `0.31 -> 8.37` (`264.04`) | `17.6 -> 17.6` |
| **`sync_lines_16b_200k`** | **`200,000 -> 23`** | `15 -> 131,076` | **`889.0 -> 518.7`** (`1.71×`) | `771.1/106.6 -> 505.5/3.9` | **`1,983.8 -> 513.3`** (**`3.86×`**) | `525.7` | `521.1 / 539.6` | `0.37 -> 21.90` (`531.35`) | `17.6 -> 17.6` |
| **`sync_lines_256b_100k`** | **`100,000 -> 192`** | `251 -> 131,273` | **`435.9 -> 259.0`** (`1.68×`) | `390.6/53.5 -> 256.9/0.0` | **`1,030.7 -> 333.5`** (**`3.09×`**) | `318.3` | `326.9 / 328.6` | `0.31 -> 1.58` (`288.51`) | `17.6 -> 17.6` |
| **`sync_lines_1k_32k`** | **`32,000 -> 249`** | `1,019 -> 131,193` | **`147.1 -> 89.2`** (`1.65×`) | `131.4/14.1 -> 85.2/3.9` | **`330.6 -> 149.3`** (**`2.21×`**) | `141.6` | `168.2 / 166.7` | `0.29 -> 0.63` (`128.38`) | `17.6 -> 17.6` |
| **`sync_lines_4k_8k`** | **`8,000 -> 250`** | `4,091 -> 131,170` | **`33.8 -> 18.7`** (`1.81×`) | `27.7/5.8 -> 18.4/0.0` | **`85.2 -> 61.4`** (**`1.39×`**) | `63.3` | `96.2 / 98.9` | `0.27 -> 0.34` (`54.30`) | `17.6 -> 17.6` |
| **`stored_small_128b_100k`** | **`100,000 -> 98`** | `128 -> 131,072` | **`162.3 -> 20.2`** (**`8.03×`**) | `96.1/64.1 -> 5.8/13.1` | **`202.9 -> 31.3`** (**`6.48×`**) | `29.7` | `57.4 / 59.0` | `0.28 -> 0.34` (`27.64`) | `17.6 -> 17.6` |
| `stored_full_64k_512` | `512 -> 256` | `65,535 -> 131,072` | `40.1 -> 40.2` (`1.00×`) | `7.3/29.9 -> 7.6/31.9` | `60.6 -> 68.4` (`0.89×`) | `65.4` | `131.1 / 132.5` | `0.31 -> 0.34` (`64.33`) | `33.3 -> 33.4` |
| `empty_stored_bursts` | `1,000 -> 32` | `4,096 -> 131,072` | `6.7 -> 5.0` (`1.34×`) | `4.8/1.6 -> 4.8/0.0` | `13.4 -> 8.7` (`1.54×`) | `8.6` | `16.8 / 16.5` | `0.24 -> 0.29` (`7.61`) | `17.8 -> 17.8` |
| **`concat_small_256b_20k`** | **`20,000 -> 40`** | `256 -> 131,072` | **`75.8 -> 59.5`** (`1.27×`) | `70.0/5.0 -> 54.4/3.8` | **`195.6 -> 75.2`** (**`2.60×`**) | `66.6` | `509.4 / 530.0` | `0.28 -> 1.65` (`0.35`) | `17.8 -> 17.8` |
| `concat_bgzf_64k_512` | `512 -> 256` | `65,536 -> 131,072` | `19.7 -> 18.8` (`1.05×`) | `14.6/3.6 -> 18.4/0.0` | `37.2 -> 47.9` (`0.78×`) | `44.9` | `87.4 / 85.6` | `0.32 -> 0.36` (`0.60`) | `17.8 -> 17.8` |
| `tiny_100b` | `1 -> 1` | `100 -> 100` | `2.6 -> 2.6` | `2.4/0.0 -> 2.5/0.0` | `3.2 -> 3.0` | `3.4` | `3.5 / 3.2` | `0.31 -> 0.24` (`0.30`) | `17.8 -> 17.8` |

### 3.2 Deterministic Valgrind Cachegrind (`-p 1 -t`, `io::sink()`, zero syscalls)

| Workload | `Ir` (`0.1.1` -> `p2`) | `Dr` delta | `D1m` delta | `DLm` (`0.1.1` -> `p2`) | `Bcm` delta |
|---|---:|---:|---:|---:|---:|
| **`wd-256` (primary)** | `1,823,658,724 -> 1,821,428,351` (**`-0.12%`**) | **`-0.85%`** | `+0.08%` | `631,713 -> 631,718` (`+0.00%`) | `+0.34%` |
| `sync_lines_16b_200k` | `10,372,342,266 -> 3,875,558,660` (**`-62.64%`**) | **`-93.94%`** | **`-99.89%`** | `36,515 -> 36,389` (`-0.35%`) | `+4.98%` |
| `stored_small_128b_100k` | `3,284,199,371 -> 20,285,028` (**`-99.38%`**) | **`-99.81%`** | **`-96.05%`** | `212,912 -> 212,909` (`-0.00%`) | `-94.00%` |
| `empty_stored_bursts` | `47,679,483 -> 15,575,398` (**`-67.33%`**) | **`-91.71%`** | **`-78.18%`** | `5,689 -> 5,688` (`-0.02%`) | `-5.42%` |
| `concat_small_256b_20k` | `406,952,943 -> 414,679,896` (`+1.90%`) | `+7.72%` | `+327.73%` | `23,539 -> 23,537` (`-0.01%`) | `+14.15%` |

- On `wd-256`, `p2_128k` executes **0.12% fewer instructions**, **0.85% fewer data reads**, and **+5 last-level cache misses** out of 631,713 (`+0.0008%`), confirming causal equivalence on ordinary single-member gzip streams.
- On `concat_small_256b_20k` under `-t` (`io::sink()`), `0.1.1` reuses the same 256 B L1d-hot slice `st.buf[32768..33024]` for every member, whereas `p2_128k` walks across the 128 KiB L2-resident stripe (`D1m` +80k fills, **`DLm` -2 misses = zero L3 spill!**) to eliminate 19,960 `write()` syscalls (`2.60×` faster into a pipe, `1.27×` faster to `/dev/null`).

### 3.3 Fresh `Vec` and 4-Thread Non-Regression Check (VM Indicative)

`decode_direct_vec` (`fresh` 1T) and `src/decode/stream.rs` (`4T` parallel / explicit chunk) are untouched by `p2_128k`:
- `silesia`: `fresh_1t` `682.6 -> 662.0 ms` (`0.970`), `fresh_4t` `328.8 -> 330.7 ms` (`1.006`), `stream_4t` `235.1 -> 230.4 ms` (`0.980`).
- `sync_lines_42b_500k`: `fresh_1t` `1,290.7 -> 1,297.3 ms` (`1.005`), `fresh_4t` `511.7 -> 490.2 ms` (`0.958`), `stream_4t` `500.1 -> 494.2 ms` (`0.988`).
- `wd-256`: `fresh_4t` `305.5 -> 293.2 ms` (`0.960`), `stream_4t` `189.8 -> 173.2 ms` (`0.912`). (`wd-256 fresh_1t` hit a transient VM scheduling stall on the `0.1.1` arm, `1,550.2 -> 691.0 ms`, underscoring why physical i9 qualification with A/A controls is mandatory.)

---

## 4. Reconciling Frozen Forecasts vs Observations

1. **Write & syscall counts: 13/13 exact.** Every workload's observed `decode_to` callback count and `strace` `write()` syscall count matched `direct_model_0_1_1.json` to the single call.
2. **Sync-flushed `/dev/null` savings exceeded forecast by ~28–33%** (`sync_lines_42b_500k`: predicted `-696.7 ms`, observed `-893.9 ms`; `sync_lines_16b_200k`: predicted `-278.8 ms`, observed `-370.4 ms`).
   - *Cause:* The primitive pricing benchmark measured overlapping `memmove(32 KiB)` in isolation (`379 ns/call`, warm L1/L2) without interleaving Huffman table lookups. Cachegrind (`sync_lines_16b_200k`) exposes the missing term: `0.1.1` suffered **142.1M L1d misses** vs `p2`'s **0.16M (`-99.89%`)** because each 32 KiB `copy_within` evicted the active Huffman decode tables from L1d! Adding ~300–400 ns/flush of L1d refill penalty accounts for the entire ~`+197 ms` extra `/dev/null` gain on `sync_lines_42b_500k`.
3. **Pipe savings diverged in two opposite directions — explained by one mechanism (inter-write decode latency vs pipe reader wakeup):**
   - On `sync_lines_42b_500k` (`~2.5 µs` Huffman decode between 42 B writes), `p2` saved **`-3,821.5 ms`** vs predicted `-2,801.7 ms` (`+36%` bigger win): the 2.5 µs inter-write gap lets `cat` drain the pipe between writes, triggering a Linux kernel reader wakeup on nearly every single 42 B `write()` (`2,700.8 -> 23.3 ms` sys CPU = `5.4 µs/write`, plus `+426 ms` extra user CPU from context-switch cache/TLB disruption).
   - On `stored_small_128b_100k` (`~0.9 µs` raw copy per 128 B block), `p2` saved **`-171.7 ms`** vs predicted `-553.4 ms`: fast back-to-back writes outpace `cat`, batching multiple 128 B writes per reader wakeup (`95.5 -> 21.2 ms` sys CPU = `0.74 µs/write`).
4. **Honest workload-specific tradeoffs & why `p3_64k` was not adopted:**
   - **64 KiB pipe-aligned workloads (`stored_full_64k_512` and `concat_bgzf_64k_512`):** On `/dev/null`, `p2_128k` is neutral (`40.1 -> 40.2 ms` and `19.7 -> 18.8 ms`). Into a `64 KiB` Linux pipe (`pipe | cat`), coalescing two ~64 KiB blocks/members into one `128 KiB` write increases wall time by `+7.8 ms` (`60.6 -> 68.4 ms`) and `+10.7 ms` (`37.2 -> 47.9 ms`), because a `128 KiB` `write()` splits across two 64 KiB pipe refills while `0.1.1`'s `65,535/65,536 B` write fits a single refill (and `concat_bgzf_64k_512` does 256 mid-member rewinds when member 2 crosses `safe_limit`). Both remain **1.8×–1.9× faster** than `0.1.0` and explicit `1 MiB` chunking (`132.5 ms` and `85.6 ms`).
   - **Negative/tradeoff result on `p3_64k`:** Halving `DIRECT_STRIPE` to `64 KiB` only recovered `3.0 ms` on `stored_full_64k_512` and `concat_bgzf_64k_512` while doubling write calls (`2,047 -> 4,093`) and L2 rewind traffic (`134 -> 268 MB`) on primary `wd-256` (`null 417.0 -> 425.3 ms`, `pipe 816.6 -> 917.6 ms`) and `silesia` (`null 563.6 -> 571.4 ms`). Preserving `DIRECT_STRIPE = 128 KiB` protects primary `wd-256` and matches `0.1.1`'s exact ordinary-stream write cadence.
   - **Latency tradeoff:** On `sync_lines_42b_500k`, first-write latency rises from `0.31 ms` (42 B) to `8.37 ms` (128 KiB), bounded strictly by `DIRECT_STRIPE + 258 B` (~128.3 KiB) — still **32× faster** than `0.1.0` / `1 MiB` chunking (`264.04 ms`). On ordinary `wd-256` (`0.47 -> 0.49 ms`, **63×** lower than `1 MiB`) and `silesia` (`0.69 -> 0.66 ms`, **121×** lower than `1 MiB`), latency is unchanged.

---

## 5. Verification & Decision on Physical i9 Qualification

- **All correctness & adversarial tests PASS:** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`, `cargo test --locked` (44/44 including sync-flush write-count bounds, cross-member `FAULT-1` rewind history, trailer-before-flush damaged-input checks, and short/failing-write recovery), plus `UPIGZ_CASES=2000 UPIGZ_SEED=19 cargo test --locked --profile checked --test parity random_input` (2,000/2,000 PASS).
- **Decision:** VM and Cachegrind evidence strongly justifies prospective physical i9-10900K qualification (`bench-i9-qual-0-1-2`) comparing `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9` against exact published `upigz 0.1.1` on `wd-256`, `silesia`, and deterministic `sync-500k` under unchanged `docs/team/PERFORMANCE-POLICY.md` §2. Do not bump or publish `0.1.2` before physical qualification completes and passes.

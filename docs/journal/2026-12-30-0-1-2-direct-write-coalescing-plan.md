# Pre-Timing Plan & Frozen Forecasts: Direct Streaming Write Coalescing (0.1.2 Candidate)

**30 December 2026 · Frozen pre-timing predictions, candidate selection, and test/acceptance plan.**

Committed before modifying `src/` or timing any candidate build.

## 1. Baseline and Problem Statement

- **Exact baseline (`0.1.1`):** Published `upigz-0.1.1.crate` (SHA-256 `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e`, VCS `365763eb7b484ab7239fb00c65b6e6e394928451`, `src` tree `e190cd3427fcffeb0c4aadf72b1a85ca9795c559`).
- **Historical comparator (`0.1.0`):** Published `upigz-0.1.0.crate` (SHA-256 `92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`, VCS `51a749245555a530501068bec645f311b0f9a322`).
- **Prompting defect (independent `0.1.1` release review, `docs/journal/2026-12-30-v0.1.1-release.md`):**
  In `src/decode/direct.rs:decode_direct_to` (`threads == 1`, automatic chunking), encountering any stored block (`BTYPE = 0`, including every 0-byte `Z_SYNC_FLUSH` marker) unconditionally flushes `st.buf[WINDOW..o]` to `crc32fast` + `sink.write_all` and executes a `32 KiB` `copy_within(o - WINDOW..o, 0)`. Non-empty small stored blocks perform two `sink.write_all` calls and two `32 KiB` slides per block; small concatenated gzip members flush on every member end before trailer verification.
- **Baseline reproduction on this VM (`sync_500k_lines.gz`, 500,000 × 42 B = 21.0 MB, `Z_SYNC_FLUSH` per line, `x86-64-v3`):**
  - `0.1.1 -p 1` to `pipe | cat`: **4.870 s** (`user=2.206s`, `sys=2.592s`, **500,000** `write()` syscalls) vs `0.1.0 -p 1` **1.388 s** (`user=1.309s`, `sys=0.064s`, `6` writes) and `0.1.1 -p 1 --chunk-kib 1024` **1.324 s** (`6` writes).
  - `0.1.1 -p 1` to `/dev/null`: **2.199 s** (`user=1.915s`, `sys=0.236s`, **500,000** writes) vs `0.1.0 -p 1` **1.330 s** (`6` writes).
  - `0.1.1 -p 1 -t` (`io::sink()`, zero syscalls): **1.706 s** (`user=1.668s`) vs `0.1.0 -p 1 -t` **1.367 s** (`user=1.306s`) — showing `+0.36s` pure user CPU from `500,000 × 32 KiB` = `16.4 GB` (`32.8 GB` RW) redundant `copy_within` + `500,000` scalar 42-byte CRC calls, plus `+0.49s` `/dev/null` syscall cost and `+2.59s` kernel pipe wakeup/backpressure cost.

## 2. Candidate Selection from the Executable Resource Model

Using `research/resource_model` (`analyze-direct` -> `evidence/direct_model_0_1_1.json`) and measured VM hardware primitives (`price_direct_coalescing.py` -> `evidence/direct_coalesce_forecasts_frozen.json`), five policies were priced a priori:

1. **Selected primary candidate — `p2_coalesce_across_members_128k`:**
   - Empty stored block (`t == 0, len == 0`): no-op (zero writes, zero `copy_within`, zero CRC calls).
   - Non-empty stored block (`t == 0, 1..=65,535 B`): copies into `st.buf[o..]`, flushing and selectively rewinding (`h = member_out.min(WINDOW)` live bytes only) only when `o >= WINDOW + DIRECT_STRIPE` (`safe_limit`).
   - Concatenated members: tracks `flushed_o` and `hashed_o` inside `st.buf` (`WINDOW <= flushed_o <= hashed_o <= o`). Each member updates its own `crc32fast::Hasher` and runs `verify_trailer` before advancing, starting the next member at `member_base = o` (`FAULT-1` guard holds strictly, statically witnessed by `witness_direct_coalesce_across_members_fault1`). Flushes to `sink` at `o >= safe_limit` (with zero `copy_within` at exact member boundaries) or once at EOF after all trailers verify.
   - **Memory:** identical single reusable buffer (`164,162 B` + `11 KiB` tables = `171 KiB < 256 KiB` L2 cache on i9-10900K; zero extra allocation).
   - **Damaged-input leak improvement:** `verify_trailer` runs before tail flush, reducing leaked bytes on `damaged_1k_bad_crc` (`1024 -> 0 B`) and `damaged_concat_m0_ok_m1_bad` (`512 -> 0 B`).
2. **Secondary comparator — `p3_coalesce_across_members_64k`:**
   - Same design with `DIRECT_STRIPE = 64 KiB` (fits a single default 64 KiB Linux pipe buffer). Priced to double rewind traffic on `wd-256` (`134.1 -> 268.2 MB`) and `silesia` (`105.9 -> 211.9 MB`) and double writes (`2,047 -> 4,093`). Kept as a single principled falsifier to verify whether `64 KiB` pipe sizing offsets `2×` L2 rewind cost on ordinary corpora.
3. **Ruled out a priori (not implemented as production candidates):**
   - `p1_coalesce_in_member_128k`: strictly dominated by `p2` on `concat_small_256b_20k` (`20,000` vs `40` writes) and damaged-concat leak (`256 B` vs `0 B`), at identical single-member cost.
   - `p4_coalesce_across_members_256k`: `stream_buf_bytes + tables = 306 KiB > 256 KiB` i9 L2 cache (`fits_l2_256k = false`), risking L2-to-L3 regression on primary `wd-256` and `silesia`.

## 3. Frozen Pre-Timing Quantitative Forecasts (`p2` vs Exact `0.1.1`)

Machine-independent counts from `direct_model_0_1_1.json` and calibrated VM deltas from `direct_coalesce_forecasts_frozen.json`:

| Workload | `0.1.1` writes -> `p2` writes | Rewind RW delta | Pred `/dev/null` wall delta | Pred `pipe \| cat` wall delta | First-write latency bytes (`0.1.1` -> `p2` vs `1 MiB chunk`) |
|---|---:|---:|---:|---:|---|
| `wd-256` | `2,047 -> 2,047` (`1.0×`) | `0.0 MB` | `+0.0 ms` | `+0.0 ms` | `131,072 -> 131,072 B` (vs `7,824,710 B`) |
| `silesia` | `1,619 -> 1,617` (`1.0×`) | `-0.1 MB` | `+0.0 ms` | `+0.0 ms` | `131,077 -> 131,077 B` (vs `2,894,087 B`) |
| `sync_lines_42b_500k` | `500,000 -> 161` (`3,106×`) | `-32,757.5 MB` | `-696.7 ms` | `-2,801.7 ms` | `42 -> 131,082 B` (vs `3,999,492 B`) |
| `sync_lines_16b_200k` | `200,000 -> 23` (`8,696×`) | `-13,105.8 MB` | `-278.8 ms` | `-1,120.8 ms` | `15 -> 131,079 B` (vs `3,000,000 B`) |
| `sync_lines_256b_100k` | `100,000 -> 192` (`521×`) | `-6,541.1 MB` | `-133.5 ms` | `-554.5 ms` | `251 -> 131,273 B` (vs `25,100,000 B`) |
| `sync_lines_1k_32k` | `32,000 -> 249` (`129×`) | `-2,080.9 MB` | `-42.3 ms` | `-177.0 ms` | `1,019 -> 131,226 B` (vs `32,608,000 B`) |
| `sync_lines_4k_8k` | `8,000 -> 250` (`32×`) | `-508.0 MB` | `-10.2 ms` | `-43.9 ms` | `4,091 -> 131,191 B` (vs `32,728,000 B`) |
| `stored_small_128b_100k` | `100,000 -> 98` (`1,020×`) | `-6,547.2 MB` | `-132.4 ms` | `-553.4 ms` | `128 -> 131,072 B` (vs `1,009,280 B`) |
| `stored_full_64k_512` | `512 -> 256` (`2.0×`) | `-16.8 MB` | `+2.8 ms` | `+2.8 ms` | `65,535 -> 131,072 B` (vs `1,048,560 B`) |
| `empty_stored_bursts` | `1,000 -> 32` (`31×`) | `-63.5 MB` | `-2.1 ms` | `-3.5 ms` | `4,096 -> 131,072 B` (vs `4,096,000 B`) |
| `concat_small_256b_20k` | `20,000 -> 40` (`500×`) | `0.0 MB` | `-19.2 ms` | `-103.4 ms` | `256 -> 131,072 B` (vs `256 B`) |
| `concat_bgzf_64k_512` | `512 -> 256` (`2.0×`) | `+16.8 MB` | `+0.1 ms` | `+0.1 ms` | `65,536 -> 131,072 B` (vs `65,536 B`) |
| `tiny_100b` | `1 -> 1` (`1.0×`) | `0.0 MB` | `+0.0 ms` | `+0.0 ms` | `100 -> 100 B` (vs `100 B`) |

### Latency Tradeoff Prediction

- Coalescing bounds unwritten output to at most `DIRECT_STRIPE + 258 B` (~128.3 KiB), trading sub-millisecond per-line delivery (`42 B`) for bounded ~128 KiB delivery (`~0.1 ms` on `wd-256`/`silesia`, `~8–10 ms` on dense 500k fixed-header sync-flushed lines) — still **30×–60× lower** first-write latency than `0.1.0` / explicit 1 MiB chunking (`3–8 MiB`), and with zero unbounded stall because `upigz::Input` holds the complete compressed buffer in memory.
- `stored_full_64k_512` is explicitly predicted to pay ~`+2.8 ms` for copying `33.6 MB` of 65,535-byte stored blocks into L2 to halve syscalls (`512 -> 256`); we will inspect whether that matches measurement or warrants keeping/noting the tradeoff honestly.

## 4. Test and Acceptance Plan

1. **Correctness & Adversarial Parity (mandatory, zero exceptions):**
   - Existing `cargo test --locked` (unit, CLI, parity, doctests), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, and `UPIGZ_CASES=2000 cargo test --profile checked --test parity random_input`.
   - New adversarial unit & parity tests covering:
     - Sync-flushed lines across multiple record sizes (`16 B`, `42 B`, `256 B`, `1 KiB`, `4 KiB`), asserting exact byte output AND bounded write count (`writes <= ceil(decoded / 128 KiB) + 1`, zero mid-stream writes `< 128 KiB`).
     - Bursts of consecutive empty stored blocks (`t == 0, len == 0`) with back-references crossing them, verifying member-local history preservation.
     - Non-empty stored blocks straddling `safe_limit` (including `65,535 B` max stored blocks and mixed dynamic + stored blocks).
     - Concatenated members crossing `safe_limit` (including member `k` starting at `safe_limit - 50`, triggering mid-member rewind with `member_out < WINDOW`, verifying `FAULT-1` rejection of `dist = member_out + 1` and exact match on `dist = member_out`).
     - Damaged members (bad CRC, bad ISIZE, truncated trailer, bad header in member `k > 0`, bad distance), verifying exact error parity and reduced/zero prefix leakage on small damaged files.
     - Tiny inputs (`0 B` payload, `1 B`, `100 B`) and decoder reuse after error.
     - Short writes (writer accepting only 1, 7, or 13 bytes per `write()` call) and failing writes (`Interrupted`, `BrokenPipe`, `Other` on write #1, #2, mid-stream, and final flush), verifying exact `Error::Io` propagation and clean `Decoder` recovery.
2. **Performance, Latency, Syscall, and Memory Evaluation on VM (indicative; not physical qualification):**
   - Compare exact `0.1.1` direct vs `p2` (128 KiB) vs `p3` (64 KiB) vs `0.1.1 --chunk-kib 1024` vs `0.1.1 -p 4` (and `0.1.0 -p 1` comparator) across all 13 workloads on `/dev/null`, `pipe | cat`, and API counting-sink (`decode_to`), plus `fresh` (`Decoder::decode`) and `4T` non-regression checks.
   - Report actual sink call counts, median/p95/max write sizes, wall time, user/sys CPU, time-to-first-write latency, and peak RSS; score all frozen predictions against observations and explain any discrepancy.
3. **Physical i9 Qualification Gate (under unchanged `PERFORMANCE-POLICY.md` §2):**
   - VM results are indicative only. If and only if VM evaluation validates the predictions, shows large clean wins on sync-flushed/stored/concatenated streams with neutral `wd-256`/`silesia` 1T and `fresh`/`4T` parity, and passes independent adversarial review, prepare a prospective physical i9 qualification registration comparing the reviewed candidate against exact published `0.1.1` on `wd-256`, `silesia`, and sync-flushed workloads (using unchanged `PERFORMANCE-POLICY.md` §2 gates — no policy relaxation, no premature `0.1.2` publication).

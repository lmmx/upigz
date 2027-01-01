# Remaining CLI cost after upigz 0.1.8/0.1.9: bounded-slab overlapped file pipeline

**Base:** exact published `upigz` 0.1.9 source (`bc6a58e`, `v0.1.9` `src/` tree unchanged).
**Host:** 4-vCPU Intel Xeon @ 2.00 GHz KVM VM, 15 GiB RAM, Linux 6.18.65, `rustc 1.99.1`. Figures on this host are indicative only; the i9-10900K decides adoption through a reviewed qualification recipe.

## 1. Phase decomposition on published 0.1.9

On the i9-10900K (`docs/journal/2027-01-01-i9-qual-0.1.9/result.md`), 0.1.9 streams `wd-256` at 20 workers in `22.73 ms` (`11.81 GB/s`) while the CLI takes `30.53 ms` (`8.79 GB/s`) — a **7.80 ms** gap (`11.95 ms` on `silesia`: `37.02 ms` stream vs `48.97 ms` CLI).

Direct instrumentation on this host (`decompose_0_1_9.json`, `phase_probe.rs`) isolated four distinct costs inside that gap:

1. **First-touch page faults and kernel zeroing (64–70% of input read time):**
   Reading into freshly allocated whole-file memory vs a prefaulted buffer (`read_breakdown`, 1 MiB pieces):

   | Corpus | 1T fresh | 1T prefault | 4T fresh | 4T prefault | Minor faults (fresh) |
   |---|---:|---:|---:|---:|---:|
   | `wd-256` (38 MiB) | 26.08 ms | 8.67 ms | 9.21 ms | 3.16 ms | 9,789 |
   | `silesia` (65 MiB) | 45.25 ms | 14.96 ms | 14.15 ms | 5.08 ms | 16,660 |
   | `wd-race` (186 MiB) | 120.51 ms | 41.35 ms | 49.02 ms | 14.55 ms | 47,592 |

2. **`load.rs` warm-cache false serialization:**
   `SLOW = 1 ms` false-triggered on warm page-cache 1 MiB reads under multi-thread fault contention (`16/39` pieces > 1 ms on `wd-256` 4T, `36/66` on `silesia` 4T, `41/186` on `wd-race` 8T), latching `Pieces::in_turn()` permanently to 1-thread serial reads (`open_ms` jumped from `9.2 ms` to `26.1 ms` on `wd-256` 4T).
3. **Exposed input preparation + discovery barrier + 3 separate thread pools:**
   0.1.9 CLI spawns and joins three separate thread pools in sequence (`read_in_pieces`, `find_chunks`, `pipeline`; `26` `clone3` calls at 10T; empty 20T scope spawn+join is `3.28 ms` on this host), scans the entire file for `another_member` and block starts before decoding chunk 0, and exposes the full read before first output (`TTFB` `59 ms` on `wd-256` 20T, `115 ms` on `silesia` 20T).
4. **Teardown (`drop` + `exit_mmap`):**
   Explicitly skipping `drop(input)` and `drop(decoder)` (`forget` or `std::process::exit(0)`) did **not** remove teardown cost from end-to-end `launch` wall time (`wd-256` 4T `drop` `2.71 + 1.88 + 2.68 = 7.27 ms` vs `forget` `7.07 ms`; 20T `8.26 ms` vs `7.98 ms`) because kernel `exit_mmap` still tears down every mapped page before `wait4` returns. Removing teardown cost requires mapping far fewer input pages in the first place.
5. **Output delivery (`/dev/null`):**
   `write_all` took `0.24–0.46 ms` at 4T–20T and overlapped with workers.
6. **Regular-file stdin (`upigz < file.gz`):**
   `src/main.rs` always routed `-` through `Input::read(io::stdin().lock())` (serial growing `Vec::read_to_end`), even when stdin was a regular file at offset 0.

## 2. Mechanisms priced before implementation

| Component (`wd-256`, i9 20T forecast / VM 4T) | Baseline 0.1.9 | Mech B (`load.rs` + stdin fix) | Mech C (whole-buf fused read+find) | Mech A (bounded-slab overlapped single-pool file pipeline) |
|---|---|---|---|---|
| Process startup | ~0.9 ms / 2.6 ms | ~0.9 ms / 2.6 ms | ~0.9 ms / 2.6 ms | ~0.9 ms / 2.6 ms |
| Exposed input prep before decode | ~4.0 ms / 26.1 ms (9.2 w/o bug) | ~3.2 ms / 9.2 ms | ~3.2 ms / 9.2 ms | ~0.1 ms / ~0.3 ms (probe only) |
| Input first-touch pages | 9,789 pages | 9,789 pages | 9,789 pages | ~1,500–2,000 pages (5–6x fewer; 24x on `wd-race`) |
| Discovery barrier & extra pools | 3 pools, ~1.0 ms | 3 pools, ~1.0 ms | 2 pools, ~0.2 ms | 1 pool, overlapped, no `another_member` scan |
| Input + scratch teardown | ~2.0 ms / 5.0 ms | ~2.0 ms / 5.0 ms | ~2.0 ms / 5.0 ms | ~0.8 ms / 2.2 ms |
| Forecast i9 20T `wd-256` CLI gap (throughput) | 7.80 ms (8.79 GB/s) | ~6.8–7.3 ms (~9.0 GB/s) | ~5.8–6.3 ms (~9.3 GB/s) | **~2.5–3.5 ms (~10.2–10.6 GB/s)** |
| Peak RSS (`wd-256` / `silesia` / `wd-race`) | 67 / 104 / 218 MiB | unchanged | unchanged | **~38 / ~49 / ~40 MiB** |

Only **Mechanism A** removes first-touch page faults, exposed input waiting, the discovery barrier, redundant thread pools, and whole-file teardown together, giving a credible path above 10 GB/s CLI on `wd-256` while cutting peak memory by 44–86%.

## 3. Implementation (`src/decode/file_stream.rs`, `load.rs`, `lib.rs`, `main.rs`)

- **Decoder/replay and 1T/2T routes untouched:** `tokens.rs`, `replay.rs`, `direct.rs`, `lead.rs`, `tables.rs`, `fresh.rs`, and `room.rs` are unmodified.
- **Zero `unsafe`:** crate stays `#![forbid(unsafe_code)]`; no new dependencies.
- **Zero-fake-pad invariant (prevents every `05b811bd` failure):**
  - Each slab holds real file bytes `[base .. base + valid]` with **no** zero padding while `!at_eof`. Every byte observed by `TokenDecoder` is a real byte from the file, so any `Ok(())` or non-overrun error is bit-for-bit identical to whole-file decoding.
  - Only `Err("input overrun")` when `!at_eof` extends the slab forward from the file (never re-reading already-read bytes, never retrying after writing any output byte). Only when verified true EOF is reached are `PAD` zero bytes written after `valid`.
  - Pool of reusable slabs (`<= tok_cap`) keeps pages faulted and L3-warm with zero `memset(0)` between reuses.
  - `80 KiB` overlap tail exceeds the max `65.5 KiB` stored block plus `4 KiB` header margin, publishing `starts[k + 1]` atomically so workers avoid duplicate `find_block` work and wake any waiting `drain()`.
  - Fast `32 KiB` stack pre-probe rejects invalid headers and dense small-member files (64 KiB BGZF members) with zero heap allocation before falling back cleanly.
  - All allocations are fallible (`try_alloc_zeroed` / `try_reserve`), and every thread spawn goes through `room::room_for` per member.
  - Files with nonzero initial `stream_position` (such as BSD/macOS shared-offset `/dev/stdin`) fall back before reading; successful decodes leave the file positioned at EOF.
  - Mid-read file growth and trailing small members seamlessly hand off via `FileStreamOutcome::TailFrom` without re-writing any bytes.
- **Additive API:** `Decoder::decode_file_to` and `Decoder::decode_from_file`; `src/main.rs` routes both path arguments and regular-file stdin through them.
- **`load.rs`:** `SLOW` raised from `1 ms` to `4 ms` so fallback/2T/`Decoder::open` warm reads do not false-serialize.

## 4. Correctness and hard-limit verification (run before timing)

- `cargo clippy --all-targets --locked -- -D warnings`: pass (0 warnings).
- `cargo test --locked`: **80/80** pass (including new unit test in `src/decode/file_stream.rs`).
- Adversarial suite (`verify_correctness.py` against exact 0.1.9 `base-d`): **211/211 checks pass, 0 failures**:
  - Real corpora (`wd-256`, `silesia`, `wd-race`) bit-exact SHA-256 across D, J, generic (`g`) builds, `1/2/3/4/10/20` workers, `--chunk-kib` `64/256/1024/100000`, and `stream`/`fresh` API drivers.
  - Synthetic >4.5 MiB compressed stress cases: pure stored blocks (`5 MiB`), dynamic high-expansion, `two_big` (two >5 MiB members), `big_plus_tiny` (`TailFrom`), `m64k` (180x64 KiB BGZF fallback), `big_plus_m64k`, mixed stored+dynamic.
  - 15 damaged/truncated/trailing-garbage/bad-CRC/bad-ISIZE/bit-flipped >4.5 MiB files at `4/10/20T`: exact exit code, error class, and byte-prefix preservation.
  - Transports: `< file`, `- < file`, `cat | upigz`, `/dev/stdin`, process substitution, named FIFO, multi-file concatenation, `-o`/`-fo`/`-t`, output pipe `BrokenPipe` (exit 1, silent stderr), nonzero stdin offset, stdin left at EOF, `DUPSTDIN=1`.
  - Syscall fault injection (`inj.c`: `short`, `eintr`, `eio`, `eof`) and mid-read file mutations (`grow.c`: `ACT=grow` decodes appended member cleanly; `ACT=cut` returns clean `invalid gzip data`).
  - Hard limits: **82 launches** under `ulimit -v` (`60..1000 MiB`) and `ulimit -d` (`60..160 MiB`) with `cpus20.so` (20 simulated CPUs): **0 aborts, 0 wrong outputs**.

## 5. Paired VM benchmark results (`final_part1.json`, `final_part2.json`, `final_part3.json`)

Ratios are paired geometric mean `cand / base` wall time with 95% Student-t CI (below 1 is faster).

### Layout D (`x86-64-v3`, crate release profile) — warm cache

| File | Workers | CLI base → cand (ms) | CLI ratio [95% CI] | Stream API ratio [95% CI] | CLI RSS (MiB) | CLI minor faults |
|---|---:|---:|---|---|---:|---:|
| `wd-256` | 1 | 330.5 → 331.5 | 1.008 [0.988, 1.029] | 0.981 [0.954, 1.009] | 39.6 → 39.7 | 10,055 → 10,063 |
| `wd-256` | 2 | 218.1 → 221.2 | 0.988 [0.931, 1.048] | 1.006 [0.938, 1.078] | 43.4 → 44.2 | 11,107 → 11,330 |
| `wd-256` | 4 | 167.5 → 141.6 | **0.866 [0.817, 0.918]** | 0.962 [0.890, 1.039] | 64.6 → **31.9** | 16,673 → 8,299 |
| `wd-256` | 10 | 187.0 → 169.8 | **0.905 [0.852, 0.961]** | 1.008 [0.963, 1.056] | 59.5 → **26.2** | 15,629 → 7,946 |
| `wd-256` | 20 | 204.2 → 188.0 | **0.920 [0.859, 0.985]** | 0.993 [0.945, 1.043] | 68.6 → **38.5** | 18,810 → 10,625 |
| `silesia` | 1 | 420.6 → 416.5 | 0.995 [0.984, 1.007] | 0.996 [0.975, 1.017] | 66.4 → 66.5 | 16,925 → 16,933 |
| `silesia` | 2 | 300.7 → 302.8 | 1.017 [0.992, 1.043] | 0.953 [0.883, 1.028] | 73.8 → 73.6 | 18,917 → 18,831 |
| `silesia` | 4 | 244.0 → 200.3 | **0.878 [0.826, 0.932]** | 0.990 [0.920, 1.065] | 100.8 → **41.2** | 30,381 → 15,066 |
| `silesia` | 10 | 290.5 → 270.5 | **0.943 [0.901, 0.986]** | 0.945 [0.891, 1.002] | 93.9 → **33.7** | 27,269 → 11,243 |
| `silesia` | 20 | 291.5 → 291.4 | 1.001 [0.961, 1.043] | 0.972 [0.908, 1.042] | 105.4 → **48.5** | 30,619 → 15,717 |
| `wd-race` | 1 | 1585.5 → 1612.1 | 1.008 [0.976, 1.042] | 0.999 [0.987, 1.011] | 187.2 → 187.3 | 47,857 → 47,865 |
| `wd-race` | 2 | 1048.9 → 1047.1 | 0.995 [0.967, 1.023] | 1.007 [0.976, 1.039] | 192.6 → 192.8 | 49,359 → 49,371 |
| `wd-race` | 4 | 897.3 → 750.8 | **0.810 [0.697, 0.940]** | 1.009 [0.889, 1.146] | 212.9 → **32.5** | 55,617 → 8,442 |
| `wd-race` | 10 | 851.8 → 725.4 | **0.851 [0.819, 0.885]** | 0.987 [0.975, 0.999] | 208.4 → **28.2** | 54,264 → 8,572 |
| `wd-race` | 20 | 869.2 → 731.7 | **0.864 [0.720, 1.036]** | 1.019 [0.941, 1.104] | 218.0 → **40.3** | 57,768 → 12,061 |

Matched `fresh` API controls (Layout D): `wd-256` 4T `0.962 [0.912, 1.016]`, 20T `0.998 [0.946, 1.054]`; `silesia` 4T `1.045 [0.951, 1.148]`, 20T `0.974 [0.952, 0.997]`; peak RSS identical.

### Layout J (32-byte JCC alignment) and Generic (`g`) builds — warm cache CLI

| File | Workers | Layout J CLI ratio [95% CI] | Generic (`g`) CLI ratio [95% CI] |
|---|---:|---|---|
| `wd-256` | 1 / 2 | 0.994 / 1.001 | 0.983 / 0.999 |
| `wd-256` | 4 / 10 / 20 | 0.903 / 0.941 / 0.968 | **0.893** / 0.954 / 0.920 |
| `silesia` | 1 / 2 | 1.004 / 0.991 | 0.969 / 0.958 |
| `silesia` | 4 / 10 / 20 | 0.901 / **0.937** / 0.953 | **0.859** / 0.947 / **0.928** |
| `wd-race` | 4 / 20 | 0.873 / 0.863 | 0.923 / 0.957 |

All matched `stream` API controls in Layout J and generic builds were level (`0.941–1.058`, RSS unchanged).

### Genuinely cold input (`POSIX_FADV_DONTNEED`), TTFB, transports, and 64 KiB guard (Layout D)

- **Cold cache CLI:** `wd-256` 4T `0.793 [0.758, 0.830]`, 10T `0.912`, 20T `0.919`; `silesia` 4T `0.701 [0.589, 0.835]`, 10T `0.885`, 20T `0.892`; `wd-race` 4T `0.881`, 20T `0.902`.
- **Time to first output byte (TTFB):** `wd-256` 4T `34.8 → 26.8 ms` (`0.69x`), 10T `47.0 → 18.8 ms` (`0.38x`), 20T `59.2 → 22.5 ms` (`0.38x`); `silesia` 4T `72.3 → 22.4 ms` (`0.36x`), 10T `88.7 → 26.5 ms` (`0.27x`), 20T `114.6 → 34.0 ms` (`0.30x`).
- **Transports (4T):** `stdin_reg` (`upigz < file`) `0.832 [0.795, 0.870]` (`wd-256`) and `0.808 [0.792, 0.825]` (`silesia`); `stdin_pipe`, `fifo`, `out_file`, and `out_pipe` level or faster.
- **64 KiB multi-member guard (`m64k`):** 4T `1.014 [0.998, 1.031]` (AA `1.004`), 20T `0.983 [0.902, 1.072]` (AA `0.967`).

## 6. Limits and review handoff

- **VM vs i9:** 10T and 20T cells on this 4-vCPU VM are 2.5–5x oversubscribed; physical i9-10900K (10 cores / 20 threads) qualification is required to verify the `>= 10 GB/s` CLI forecast on `wd-256` and confirm 20T `silesia` behavior without oversubscription.
- **Spinning disk / macOS / Windows:** Cold tests ran on cloud block storage (`~0.5–1.3 GB/s`), not an HDD. Non-Unix builds compile via the `#[cfg(not(unix))]` stub returning `Fallback`; macOS was not run.
- **No physical work queued and 0.1.9 untouched:** Changes stay on branch `research/cli-remaining-cost` ready for independent review before any i9 qualification recipe is frozen.

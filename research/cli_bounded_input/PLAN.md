# Plan: Distinct Correctness-Preserving Bounded-Input CLI Delivery on `upigz 0.1.6`

**Start UTC:** `2027-01-01T14:08:33Z` · **Frozen Forecast UTC:** `2027-01-01T14:14:30Z`  
**Base:** `v0.1.6` (`master` at `66a7d610c648dfad156a519dc9650c3f99166b7b`, byte-identical in `src/`, `tests/`, `Cargo.toml`, `Cargo.lock` to tag `v0.1.6` = `8e0b991`).  
**Preserved STOP:** `research/0-1-5-cli-delivery@05b811bd` remains STOPPED. Zero code is taken from `file_stream.rs`.

## 1. Reproduced Failures of `05b811bd` (Exact Counterexamples)

Recorded in [`evidence/repro_05b811bd.json`](evidence/repro_05b811bd.json) by [`repro_05b811bd.py`](repro_05b811bd.py):

| Class | Counterexample | `upigz 0.1.6` | `05b811bd` (or `v0.1.6 + 05b811bd`) | Root cause |
|---|---|---|---|---|
| **F1a** Valid long fixed block | 3 B member + 3,000,000 B single fixed-Huffman block (`t2/t4/t10`) | exit `0`, `3,000,003` B | exit `1`, `1,179,651` B, `invalid gzip data` | `alone()`/`run_single_chunk` writes partial output to `sink`, hits `input overrun`, retries from byte 0 |
| **F1b** Valid long dynamic block | 3 B member + 2,200,000 B single dynamic-Huffman block (`t2/t4/t10`) | exit `0`, `2,200,003` B | **exit `0`, `6,394,339` B (silent wrong output!)** | Same unguarded partial write before retry — writes duplicated prefix with exit 0 |
| **F2** Stored-block PAD overrun | 65,535 B stored block starting at `iv_end - 1` (`t4 --chunk-kib 256`) | exit `0`, CRC `0x492cb0be` | exit `1`, CRC `0xc2854b30`, `invalid gzip data` | At `chunk=256 KiB`, `lookahead=65,536 < 65,540` max stored block; `05b811bd` zeroes `PAD[..16]` after non-EOF window, and `tokens.rs::read_stored` reads those zeros as file bytes |
| **F3** BGZF member boundaries | `m64k.gz` (`30,316,229` B, 64 KiB raw members, `t4`) | `30,322,246` B read (`1.00×`) | **`1,807,084,870` B read (`59.6×` amp!)** | Per-member header/horizon/chunk reads re-read ~1 MiB window for each 64 KiB member |
| **F4a** File grows during read | `grow.so` (`ACT=grow`): append `source.tar.gz` on `pread64` #2 | decodes both (`18,851,840` B) | exit `0`, `17,428,480` B (**drops appended member**) | Fixed snapshot `file_len` never probes past EOF |
| **F4b** File truncated during read | `grow.so` (`ACT=cut`): truncate to `3,000,000` B on `pread64` #2 | `invalid gzip data: input overrun` | `input file shrank while reading` | Different error class/message when `read_at` sees `Ok(0)` |
| **F4c** Shared offset (`/dev/stdin`) | `inj.so` (`DUPSTDIN=1`): `after_junk`, `after_member1`, `named_twice` | `(0,17428480)`, `(0,17428480)`, `(1,18851840)` | `(1,0,"bad gzip magic")`, **`(0,18851840)`**, `(0,37703680)` | `read_at` ignores fd offset 0; doesn't advance fd offset on completion |
| **F4d** Error order (`EIO`) | `inj.so` (`INJ=eio`) on `bad_tail.gz` | `invalid gzip data: CRC-32 mismatch` | `Input/output error (os error 5)` | Positional read error surfaces directly instead of falling back cleanly |
| **F5** Constrained `ulimit -v` + `#98` | 96 launches (`200..2500 MiB`, `cpus20.so`, `4T/20T`, `wd-256`/`silesia`) | `96` decoded, `0` err, `0` abort | **`72` decoded, `23` err, `1` abort** | `git merge` succeeds cleanly with zero conflict, but `file_stream.rs` bypasses `room.rs` |

## 2. Separate Work & I/O Pricing on `upigz 0.1.6`

Measured on the 4-vCPU VM (`taskset -c 0-3`), recorded in [`evidence/pricing_016.json`](evidence/pricing_016.json):

| Corpus | `serial_open` (exposed) | `finder_probe_4t` (exposed) | `bounded_pread_4t` (overlapped) | `seq_reader` (1T) |
|---|---:|---:|---:|---:|
| `silesia` (68.2 MB) | `60.03 ms`, `66.1 MiB`, `16,881 flt` | `3.32 ms`, `1.1 MiB`, `319 flt` | `9.30 ms` wall / `24.25 ms` CPU, `5.6 MiB`, `1,474 flt` | `14.41 ms`, `1.6 MiB`, `352 flt` |
| `wd-256` (40.1 MB) | `33.86 ms`, `39.2 MiB`, `10,011 flt` | `3.48 ms`, `1.1 MiB`, `320 flt` | `7.60 ms` wall / `13.96 ms` CPU, `5.6 MiB`, `1,474 flt` | `7.83 ms`, `1.6 MiB`, `351 flt` |
| `m64k` (30.3 MB) | `28.09 ms`, `29.9 MiB`, `7,624 flt` | `3.32 ms`, `1.1 MiB`, `319 flt` | `6.95 ms` wall / `15.60 ms` CPU, `5.6 MiB`, `1,474 flt` | `7.64 ms`, `1.6 MiB`, `352 flt` |

- `stage_copy_212m` (128 KiB staging into 4 MiB reused `Vec`): `14.94 ms` wall / `14.48 ms` CPU / `2.2 MiB` RSS.
- `finder_probe_10t` (`one_member=true`, 256 KiB intervals): `silesia` `11.89 ms` exposed (`68.1 MB` read), `wd-256` `8.77 ms` exposed (`39.9 MB` read).
- **Note on baseline gap measurement:** In `price_016.py`, `api-base-D` (`bench/scaling/driver.rs`) uses `stdout().lock()`, while `upigz-base-D` uses `File::from(fd)`. Both pay `Input::open` inside `launch.c`. The direct `micro_io` pricing above isolates `Input::open` (`60.0 ms` on `silesia`, `33.9 ms` on `wd-256`, `28.1 ms` on `m64k`) cleanly from stdout buffering.

## 3. Distinct Safe Design: Unified `Source<'a>`

Rather than duplicating the streaming pipeline (`file_stream.rs`), parameterize the **one** existing member loop (`src/decode/mod.rs`) and **one** existing streaming pipeline (`src/decode/stream.rs`) over `Source<'a>` (`src/decode/source.rs`):

1. **Exact File Prefix Invariant (`Window<'a>`):** Zeroed `PAD` guard bytes are appended **only** when `read_at` actually observed EOF (`Ok(0)`). Non-EOF windows pass `slice = &buf[..real_len]` with **zero synthetic zero bytes**, making F2 structurally impossible.
2. **Staged Single-Chunk Reads (`StageSink<'a>`):** For `!at_eof` single-chunk decodes (`alone()`), output is staged in a bounded `4 MiB` buffer until `decode_direct_stretch_to` returns `Ok(())`. On `input overrun` or any error, zero bytes are leaked to the caller's `sink`. If output exceeds `4 MiB`, the window is extended fallibly to EOF (`at_eof = true`) and decoded directly once. Making F1 structurally impossible.
3. **Zero-Amplification Sequential Window (`SeqReader<'a>`):** A single `512 KiB` sliding buffer serves headers, `Horizon::member`, `alone()`, and trailers with `copy_within` slide and zero re-reads. Eliminates F3 (`m64k` read amplification `59.6× -> ~1.00×`).
4. **Live-File Safety & Error Semantics (F4):**
   - Check `file.stream_position() == Ok(0)` before entering `Source::File`; otherwise fall back to `Input::read_from_file`.
   - On `Ok`, seek `file` to `final_pos` so shared fds advance identically to `read_to_end`.
   - Probe 1 byte past `file_len` at EOF so appended members are decoded cleanly.
   - On `SourceErr::Io` when zero output bytes have been written, clear input scratch buffers and fall back to `Input::read_from_file` + `decode_to` so truncation/EIO error order matches `0.1.6`.
5. **100% Thread Starts Through `room.rs` (F5):** Both `Searches::find_chunks_source` (`on_threads`) and `pipeline()` (`room_for` / `room.arrived`) go through `src/decode/room.rs`. Zero private `thread::scope` spawns anywhere.
6. **Zero Kernel Changes:** `src/decode/{direct,tokens,replay,tables,lut,header,gzip,room,fresh}.rs` remain byte-for-byte identical to `v0.1.6`.

## 4. Frozen Forecasts & Pass/Stop Rule

Frozen in [`evidence/forecast_frozen.json`](evidence/forecast_frozen.json) before any edit to `src/`:

- `silesia` CLI 4T: **`0.87` [0.83, 0.91]**, `−59.5 MiB` RSS
- `wd-256` CLI 4T: **`0.89` [0.85, 0.93]**, `−33.0 MiB` RSS
- `silesia` / `wd-256` CLI 2T: `0.91` / `0.93`
- `m64k` CLI 4T: `0.92`, `1.00×` bytes read, `−27.5 MiB` RSS
- `m1m` CLI 4T: `0.93`, `−18.0 MiB` RSS
- `stream` / `fresh` APIs: `1.00`, `ΔRSS = 0.0 MiB`
- **1T scope:** Keep `threads == 1` on `Input::open` for this minimal, high-signal cut (`threads >= 2 && size >= 1 MiB`); `1T SeqReader` is noted as a separate follow-up.

**No direct i9 queue entry, no `ready/*` tag, no release.** Hand off for independent review.

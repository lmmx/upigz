# Bounded-Input CLI Delivery on `upigz 0.1.6` — Review Handoff

**Status:** Complete on branch `research/0-1-6-cli-bounded-input` and handed off for independent review.  
**No direct i9 queue edit (`bench/workstation-queue.txt` untouched), no `ready/*` tag created, no release.**

## Lineage & Hashes

| Artifact | Ref / SHA |
|---|---|
| Base (`master`, identical to `v0.1.6` in `src/`, `tests/`, `Cargo.toml`, `Cargo.lock`) | `66a7d610c648dfad156a519dc9650c3f99166b7b` |
| Release tag `v0.1.6` | `36119c5bf9d49873292850c71dd63907d1cfb6d7` → commit `8e0b991e24758fcd5c908270e6d4a004c84fb09d` |
| Preserved **STOP** (rejected implementation, zero code reused) | `research/0-1-5-cli-delivery@05b811bda642b5ae051f90c4e0cb58a66440fdb5` |
| Frozen forecast commit (committed **before** any `src/` edit) | `0ab24f56b9db0cd9160c5384b31d0047a74f32f1` |
| Implementation, tests, scripts, and evidence commit | `d59563f054208133b9d5d709eef03ccac9767f37` |
| `src/` tree SHA at implementation commit | `5d14778a7a10abbaa47c7e5016fbff04c657021c` |
| Kernel / `room` / `fresh` diff vs `v0.1.6` | **Empty** (`src/decode/{direct,tokens,replay,tables,lut,header,gzip,room,fresh}.rs`) |

## 1. Preserved STOP & Reproduced Counterexamples of `05b811bd`

Reproduced by [`repro_05b811bd.py`](repro_05b811bd.py) into [`evidence/repro_05b811bd.json`](evidence/repro_05b811bd.json):

| Class | Witness | `upigz 0.1.6` | `05b811bd` (or `v0.1.6 + 05b811bd`) | Root cause |
|---|---|---|---|---|
| **F1a** Valid long fixed block | 3 B member + 3,000,000 B single fixed-Huffman block (`t2/t4/t10`) | exit `0`, `3,000,003` B | exit `1`, `1,179,651` B, `CRC-32 mismatch` | Unguarded partial write to `sink` before retry from byte 0 |
| **F1b** Valid long dynamic block | 3 B member + 2,200,000 B single dynamic-Huffman block (`t2/t4/t10`) | exit `0`, `2,200,003` B | **exit `0`, `6,394,339` B** (silent wrong output) | Same unguarded partial write before retry — duplicated prefix with exit 0 |
| **F2** Stored-block PAD overrun | 65,535 B stored block at `iv_end - 1` (`t4 --chunk-kib 256`) | exit `0`, CRC `0x492cb0be` | exit `1`, CRC `0xc2854b30`, `CRC-32 mismatch` | Non-EOF window zeroed `PAD[..16]`; `read_stored` read zeros as payload |
| **F3** BGZF member boundaries | `m64k.gz` (`30,316,229` B, 64 KiB raw members, `t4`) | `30,322,246` B read (`1.00×`) | **`1,807,084,870` B read (`59.6×`)** | Per-member window reads re-read ~1 MiB per 64 KiB member |
| **F4a** File grows during read | `grow.so` (`ACT=grow`), append `source.tar.gz` on `pread64` #2 | decodes both (`18,851,840` B) | exit `0`, `17,428,480` B (drops appended member) | Fixed `file_len` snapshot never probes past EOF |
| **F4b** File truncated during read | `grow.so` (`ACT=cut`), truncate to `3,000,000` B on `pread64` #2 | `invalid gzip data: input overrun` | `input file shrank while reading` | Distinct error class/message when `read_at` sees `Ok(0)` |
| **F4c** Shared fd offset (`/dev/stdin`) | `DUPSTDIN=1`: `after_junk`, `after_member1`, `named_twice` | `(0,17428480)`, `(0,17428480)`, `(1,18851840)` | `(1,0,bad gzip magic)`, `(0,18851840)`, `(0,37703680)` | `read_at` ignored fd position 0 and did not advance offset on exit |
| **F4d** Error order (`EIO`) | `inj.so` (`INJ=eio`) on `bad_tail.gz` | `invalid gzip data: CRC-32 mismatch` | `Input/output error (os error 5)` | Positional read error surfaced directly without fallback |
| **F5** Constrained `ulimit -v` + `#98` | 96 launches (`200..2500 MiB`, `cpus20.so`, `4T/20T`, `wd-256`/`silesia`) | `96` decoded, `0` err, `0` abort | **`72` decoded, `23` err, `1` abort (`rc=-6`)** | Clean merge with zero conflict, but `file_stream.rs` bypassed `room.rs` |

## 2. Distinct Safe Design: Unified `Source<'a>`

Rather than duplicating the streaming pipeline (`file_stream.rs`), this branch parameterizes the single existing member loop (`src/decode/mod.rs`) and streaming pipeline (`src/decode/stream.rs`) over `Source<'a>` (`src/decode/source.rs`):

- **Exact File Prefix Invariant (`Window<'a>`):** Zeroed `PAD` guard bytes are appended **only** when `read_at` actually observes `Ok(0)`. Non-EOF windows expose only real file bytes (`&buf[..real_len]`), making F2 structurally impossible.
- **Spurious-EOF Distinction (`verify_eof`):** Checks whether an `Ok(0)` before `file_len` is genuine truncation (matches `0.1.6` `Invalid` error) or a spurious/injected premature EOF (`UnexpectedEof` → clean fallback).
- **Staged Single-Chunk Reads (`StageSink<'a>`):** Non-EOF `alone_source` decodes stage output in a bounded `4 MiB` `Vec` and flush only on `Ok(())`. If output exceeds `4 MiB`, `stage_buf` is freed before extending the window fallibly to EOF (`try_reserve_exact`), eliminating F1 and avoiding doubled OOM peaks.
- **Zero-Amplification Sequential Window (`SeqReader<'a>`):** A single `512 KiB` sliding buffer serves headers, `Horizon::member_source`, `alone_source`, and trailers with `copy_within`. Capping the initial `alone_source` minimum window at `SEQ_WIN / 2` (`256 KiB`) keeps small-member files like `m64k.gz` sliding in place without repeated `1 MiB` re-reads (`pread64`: `1,381 → 113`, `rchar` = `1.0000×`).
- **Live-File Safety & Error Semantics (F4):** `Decoder::decode_file_to` activates on Unix only when `threads >= 2 && is_regular && size >= 1 MiB && file.stream_position() == Ok(0)`. On `Ok`, it seeks `file` to `final_pos` (preserving shared-fd offset semantics). On `probe_eof` seeing growth, `seq.clear_eof()` continues decoding appended members. On `SourceErr::Io` with zero output written (`!sink.wrote_any && sink.failed.is_none()`), it clears file-input scratch and falls back to `Input::read_from_file` + `decode_to`.
- **100% Thread Starts Through `room.rs` (F5):** Both `Searches::find_chunks_file` (`on_threads`) and `pipeline()` (`room_for` / `room.arrived`) route every worker spawn through `src/decode/room.rs`. When `room.threads < want.min(2)`, `decode_stream_source` steps in bounded `256 KiB` reads.
- **Unchanged Paths:** `threads == 1`, stdin (`"-"`), FIFOs/non-regular/non-zero-offset files, files `< 1 MiB`, and the `stream` / `fresh` library APIs stay on the existing in-memory path. (`1T SeqReader` is left as a separate follow-up.)
- **Minimal Repo Surface:** `#![forbid(unsafe_code)]`, zero new dependencies, MSRV 1.80, zero edits to the 9 kernel/room/fresh files.

## 3. Separate Work & I/O Pricing on `0.1.6`

Measured on the 4-vCPU VM (`taskset -c 0-3`), [`evidence/pricing_016.json`](evidence/pricing_016.json):

| Corpus | `serial_open` (exposed) | `finder_probe_4t` (exposed) | `bounded_pread_4t` (overlapped) | `seq_reader` (1T) |
|---|---:|---:|---:|---:|
| `silesia` (`68.2 MB`) | `60.03 ms`, `66.1 MiB`, `16,881 flt` | `3.32 ms`, `1.1 MiB`, `319 flt` | `9.30 ms` wall / `24.25 ms` CPU, `5.6 MiB`, `1,474 flt` | `14.41 ms`, `1.6 MiB`, `352 flt` |
| `wd-256` (`40.1 MB`) | `33.86 ms`, `39.2 MiB`, `10,011 flt` | `3.48 ms`, `1.1 MiB`, `320 flt` | `7.60 ms` wall / `13.96 ms` CPU, `5.6 MiB`, `1,474 flt` | `7.83 ms`, `1.6 MiB`, `351 flt` |
| `m64k` (`30.3 MB`) | `28.09 ms`, `29.9 MiB`, `7,624 flt` | `3.32 ms`, `1.1 MiB`, `319 flt` | `6.95 ms` wall / `15.60 ms` CPU, `5.6 MiB`, `1,474 flt` | `7.64 ms`, `1.6 MiB`, `352 flt` |

`stage_copy_212m` measured `14.94 ms` wall / `14.48 ms` CPU / `2.18 MiB` RSS.

## 4. Frozen Forecast vs Observed VM A/B (32 Cells)

Mirrored-pair cold-subprocess harness [`ab_vm.py`](ab_vm.py) (`pairs=12`, 24 samples/arm, `taskset -c 0-3`), [`evidence/vm_ab.json`](evidence/vm_ab.json), compared against [`evidence/forecast_frozen.json`](evidence/forecast_frozen.json) (frozen in `0ab24f5` before editing `src/`):

### Primary CLI Cells (Layouts D and J)

| Kind | L | Corpus | T | Base ms | Cand ms | Ratio [95% CI] | Forecast | A/A | CPU | Base→Cand RSS (Δ MiB) | Base→Cand minflt |
|---|---|---|---:|---:|---:|---|---:|---:|---:|---:|---:|
| `cli` | D | `silesia` | 1 | 433.53 | 428.43 | `0.9972 [0.9776, 1.0171]` | — | 0.9993 | 0.997 | `66.4 → 66.4` (`+0.04`) | `16924 → 16924` |
| `cli` | D | `silesia` | 2 | 454.66 | 416.32 | `0.9042 [0.8861, 0.9228]` | `0.91` (`-62.0`) | 1.0021 | 0.965 | `85.1 → 23.0` (`-62.02`) | `25456 → 10279` |
| **`cli`** | **D** | **`silesia`** | **4** | **301.37** | **248.46** | **`0.8237 [0.7994, 0.8488]`** | **`0.87 [0.83, 0.91]`** | 0.9932 | 0.974 | **`100.8 → 42.4` (`-58.39`)** | `30382 → 17189` |
| `cli` | D | `silesia` | 10 | 374.67 | 331.07 | `0.8840 [0.8531, 0.9160]` | `0.92` (`-59.0`) | 1.0022 | 0.994 | `93.8 → 34.4` (`-59.37`) | `27237 → 13795` |
| `cli` | D | `wd-256` | 1 | 345.51 | 344.59 | `1.0017 [0.9868, 1.0168]` | — | 0.9996 | 1.000 | `39.6 → 39.6` (`+0.04`) | `10053 → 10054` |
| `cli` | D | `wd-256` | 2 | 318.41 | 291.62 | `0.9213 [0.8936, 0.9498]` | `0.93` (`-35.0`) | 0.9986 | 0.970 | `52.9 → 17.7` (`-35.17`) | `13614 → 5168` |
| **`cli`** | **D** | **`wd-256`** | **4** | **200.81** | **171.03** | **`0.8527 [0.8084, 0.8993]`** | **`0.89 [0.85, 0.93]`** | 0.9955 | 0.990 | **`64.5 → 31.7` (`-32.75`)** | `16668 → 9401` |
| `cli` | D | `wd-256` | 10 | 216.49 | 186.48 | `0.8747 [0.8462, 0.9041]` | `0.93` (`-33.0`) | 0.9780 | 0.988 | `59.4 → 26.3` (`-33.03`) | `15669 → 8608` |
| `cli` | J | `silesia` | 1 | 392.33 | 392.22 | `0.9935 [0.9702, 1.0173]` | — | 1.0041 | 0.999 | `66.5 → 66.5` (`+0.02`) | `16924 → 16926` |
| `cli` | J | `silesia` | 2 | 433.75 | 385.15 | `0.8968 [0.8808, 0.9130]` | — | 0.9634 | 0.949 | `85.0 → 22.9` (`-62.09`) | `25471 → 10270` |
| **`cli`** | **J** | **`silesia`** | **4** | **285.92** | **234.27** | **`0.8391 [0.7990, 0.8812]`** | — | 1.0203 | 0.986 | **`100.8 → 41.4` (`-59.31`)** | `30360 → 17090` |
| `cli` | J | `silesia` | 10 | 367.23 | 312.70 | `0.8570 [0.8329, 0.8818]` | — | 0.9585 | 0.985 | `93.6 → 34.4` (`-59.31`) | `27054 → 13679` |
| `cli` | J | `wd-256` | 1 | 326.23 | 330.87 | `1.0176 [0.9891, 1.0469]` | — | 1.0007 | 1.004 | `39.6 → 39.6` (`+0.03`) | `10053 → 10056` |
| `cli` | J | `wd-256` | 2 | 287.68 | 263.61 | `0.9103 [0.8662, 0.9567]` | — | 1.0061 | 0.965 | `52.9 → 17.7` (`-35.11`) | `13613 → 5181` |
| **`cli`** | **J** | **`wd-256`** | **4** | **179.99** | **153.61** | **`0.8291 [0.7929, 0.8668]`** | — | 1.0158 | 0.986 | **`64.4 → 31.8` (`-32.41`)** | `16655 → 9460` |
| `cli` | J | `wd-256` | 10 | 208.17 | 183.93 | `0.8760 [0.8423, 0.9111]` | — | 1.0092 | 1.012 | `59.4 → 26.2` (`-33.37`) | `15818 → 8950` |

### Pipe, Multi-Member, Small-File, Stdin, and API Guard Cells (Layout D)

| Kind | Corpus | T | Base ms | Cand ms | Ratio [95% CI] | Forecast / Guard | A/A | CPU | Base→Cand RSS (Δ MiB) |
|---|---|---:|---:|---:|---|---|---:|---:|---:|
| `cli-pipe` | `silesia` | 4 | 423.03 | 380.40 | `0.8598 [0.7816, 0.9458]` | gain | 0.9585 | 0.980 | `100.7 → 42.6` (`-58.18`) |
| `cli-pipe` | `wd-256` | 4 | 295.22 | 279.30 | `0.9300 [0.8035, 1.0764]` | gain (noisy pipe) | 1.1343 | 0.974 | `64.4 → 32.2` (`-32.18`) |
| `cli` | `m64k` | 4 | 234.55 | 221.10 | `0.9501 [0.9176, 0.9838]` | `0.92` / guard `<1.05` | 1.0253 | 0.946 | `30.2 → 1.9` (`-28.32`) |
| `cli` | `m1m` | 4 | 172.03 | 172.59 | `1.0044 [0.9576, 1.0536]` | `0.93` / guard `<1.05` | 1.0152 | 1.016 | `23.4 → 9.6` (`-13.77`) |
| `cli` | `binary` | 4 | 43.12 | 40.28 | `0.9483 [0.9028, 0.9962]` | guard `<1.05` | 1.0250 | 1.026 | `22.2 → 22.9` (`+0.67`) |
| `cli` | `small` | 4 | 5.19 | 5.19 | `0.9612 [0.8143, 1.1347]` | guard `<1.05` | 0.9760 | 1.005 | `1.6 → 1.6` (`+0.01`) |
| `cli` | `tiny` | 4 | 2.69 | 2.70 | `1.0392 [0.9479, 1.1393]` | guard `<1.05` | 0.9667 | 1.022 | `1.2 → 1.2` (`+0.06`) |
| `cli-stdin` | `wd-256` | 4 | 214.78 | 220.84 | `1.0106 [0.9701, 1.0528]` | guard `<1.05` | 1.0153 | 1.002 | `64.5 → 64.6` (`+0.07`) |
| `stream` | `silesia` | 1 | 456.34 | 448.75 | `0.9921 [0.9732, 1.0114]` | `1.00` / `<1.03` | 0.9895 | 0.997 | `66.4 → 66.4` (`+0.00`) |
| `stream` | `silesia` | 4 | 321.71 | 304.02 | `0.9747 [0.9392, 1.0116]` | `1.00` / `<1.03` | 0.9990 | 0.984 | `100.8 → 100.8` (`+0.01`) |
| `stream` | `wd-256` | 1 | 384.47 | 376.78 | `0.9752 [0.9472, 1.0040]` | `1.00` / `<1.03` | 0.9818 | 0.990 | `39.6 → 39.6` (`+0.02`) |
| `stream` | `wd-256` | 4 | 219.23 | 212.94 | `0.9955 [0.9645, 1.0274]` | `1.00` / `<1.03` | 0.9660 | 0.981 | `64.5 → 64.5` (`+0.02`) |
| `fresh` | `silesia` | 1 | 620.82 | 610.98 | `0.9928 [0.9707, 1.0154]` | `1.00` / `<1.03` | 1.0087 | 0.995 | `268.3 → 268.3` (`+0.02`) |
| `fresh` | `silesia` | 4 | 336.79 | 333.01 | `0.9994 [0.9678, 1.0320]` | `1.00` / `<1.03` | 1.0275 | 1.000 | `282.8 → 283.0` (`+0.32`) |
| `fresh` | `wd-256` | 1 | 590.54 | 582.56 | `0.9818 [0.9585, 1.0056]` | `1.00` / `<1.03` | 1.0232 | 1.007 | `295.2 → 295.3` (`+0.02`) |
| `fresh` | `wd-256` | 4 | 269.55 | 265.91 | `0.9871 [0.9507, 1.0249]` | `1.00` / `<1.03` | 1.0137 | 0.985 | `306.2 → 306.2` (`-0.14`) |

### Verdict Against Frozen Gate

- **Primary 4T CLI gate: PASS.** Both D and J layouts have 95% CIs wholly `< 0.94` on both corpora (`0.8237–0.8527`) with `−58.4` to `−59.3 MiB` RSS on `silesia` and `−32.4` to `−32.8 MiB` RSS on `wd-256`.
- **Guard gate: PASS.** Every guard cell is `< 1.05` (`m64k` `0.9501`, `m1m` `1.0044`, `binary` `0.9483`, `small` `0.9612`, `tiny` `1.0392`, `cli-stdin` `1.0106`). Note `m64k` and `m1m` came in slightly above their `0.92`/`0.93` point forecasts while still cutting RSS by `−28.3 MiB` and `−13.8 MiB` respectively; `cli-pipe wd-256` showed elevated shell/pipe noise (`aa=1.1343`).
- **API non-regression gate: PASS.** All 8 `stream`/`fresh` cells have ratios `0.9747–0.9994` (every CI spans `1.00`) and `ΔRSS` within `±0.32 MiB`.

## 5. Correctness & Verification Summary

- **Witness suite [`verify_witnesses.py`](verify_witnesses.py) → [`evidence/witness_verify.json`](evidence/witness_verify.json): `11/11` PASS (`all_pass: true`).**
  - `F1` (fixed + dynamic long blocks & staging): 16/16 exact match.
  - `F2` (stored-block `PAD` boundary): 12/12 exact match.
  - `F3` (`m64k.gz` read amplification): `30,322,246 B` vs `30,322,246 B` (**`amp_ratio = 1.0`**; `strace -f -c -e pread64`: `113` calls / `3.638 ms`, down from `1,381` calls before the `SEQ_WIN / 2` cap).
  - `F4a`–`F4g`: file growth (both members decoded), file truncation (`invalid gzip data: input overrun`), `inj.so` (`short`, `eintr`, `eio`, `eof` — 48/48 runs), error order (`CRC-32 mismatch`), `DUPSTDIN=1` shared offset (5/5 cases), FIFO/stdin CLI modes, and 100 corrupt/truncated inputs — all exact match (with mid-stream `m64k.gz` `INJ=eio`/`eof` returning clean `Error::Io` after earlier members are flushed).
  - `F5` (`ulimit -v` + `#98`): wide grid **96/96** decoded (`0` err, `0` abort) and tight grid **288/288** decoded (`0` err, `0` abort) — **384/384 total**.
- **Cargo & lint checks on commit `d59563f`:**
  - `cargo fmt --check`: PASS.
  - `cargo clippy --locked --all-targets -- -D warnings`: PASS.
  - `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`: PASS.
  - `cargo test --locked`: **77/77 PASS** (42 lib + 0 main + 10 cli + 22 parity + 1 room + 2 doc-tests).
  - `UPIGZ_CASES=2000 cargo test --locked --profile checked --test parity random_input`: PASS (run before the 1-line `SEQ_WIN / 2` cap in `Source::File`-only `alone_source`).
  - `git diff v0.1.6 -- src/decode/{direct,tokens,replay,tables,lut,header,gzip,room,fresh}.rs`: empty.

## 6. Known Limits & Out of Scope

- Measured on a **4-vCPU Intel Xeon @ 2.00 GHz KVM VM** with warm page cache only.
- Not run on physical i9-10900K, macOS, Windows, ARM, 32-bit targets, or cold page cache.
- `threads == 1` intentionally stays on `Input::open`; a `1T SeqReader` path is a clean separate follow-up.
- **No i9 queue entry, no `ready/*` tag, no release.** Ready for independent review.

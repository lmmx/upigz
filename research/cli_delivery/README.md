# Closing the `upigz 0.1.5` CLI Throughput Gap (Bounded-Input File Streaming, M2)

**Result (VM screen, 4 vCPU, `taskset -c 0-3`):** **PASS — `primary_4t_ge_10pct=True`, `all_guards_ok=True`.**
- **Elapsed:** `2027-01-01T10:39:41Z` → `11:18:27Z` (~39 minutes, well ahead of the 60-minute reassessment).
- **Baseline:** published `upigz 0.1.5` (`v0.1.5` / `master` at `3ef810b`, crate SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`).
- **Frozen forecast commit (before any `src/` edit):** [`775402f3680ba1d6a181381f486f764e5de8483c`](evidence/cli_forecasts_frozen.json)
- **Implementation + evidence commit:** `bf894950634d84ab4db404848dbb001439132467` (`src` tree `0b121e2c21a38c6bfc26e35183f996d81370a2f6`)
- **Status:** Pushed on `research/0-1-5-cli-delivery` for **independent review**. **No physical i9 run is queued, tagged, or authorised without independent review.**

---

## 1. Contract-Specific Gap Diagnosis (7 Components, Exposed vs Overlapping)

Replayed from immutable `evidence` bundles (`i9-compete-0-1-5/20261231T232454Z.tar.gz` and `i9-qual-0-1-5/20261231T183427Z.tar.gz`) in [`evidence/physical_gap.json`](evidence/physical_gap.json), plus matched VM profiling in [`evidence/vm_baseline_profile.json`](evidence/vm_baseline_profile.json) and [`evidence/micro_io_vm.json`](evidence/micro_io_vm.json):

| Component | Classification | Physical i9-10900K (`silesia` 10T/20T) | Physical i9-10900K (`wd-256` 10T/20T) | VM 4 vCPU (`silesia` 4T) |
|---|---|---:|---:|---:|
| **Compressed input** (`Input::open`, `src/lib.rs:112-123`) | **EXPOSED serial** | `22.13 / 22.22 ms` (`28.9–30.4%` of CLI; `16,740` minor faults; `0.325 ms/MB`) | `13.04 / 13.03 ms` (`29.7–31.0%` of CLI; `9,860` minor faults; `0.325 ms/MB`) | `40.48 ms` (`15.5%` of CLI; `16,880` faults) |
| **Startup** (`posix_spawn` + exec + runtime init) | **EXPOSED serial** | Part of residual (`+3.59 / +4.11 ms` incl. `drop(input)` + `exit_group`) | Part of residual (`+2.40 / +2.30 ms` incl. `drop(input)` + `exit_group`) | `2.60 ms` (`--version`) |
| **Finder barrier** (`find_chunks` separate `thread::scope`) | **EXPOSED serial** (between input and pipeline) | `19 / 39` `clone3` calls at 10T/20T | `19 / 39` `clone3` calls at 10T/20T | `7` `clone3` calls at 4T |
| **Useful decode** (`stream` API call time) | Parallel core work | `49.74 / 44.99 ms` (`4.148 / 4.539 GB/s` compete) | `27.54 / 25.33 ms` (`9.269 / 10.210 GB/s` compete) | `205.34 ms` |
| **Output transfer & write calls** (`File::from(fd)` on `/dev/null`) | **Largely overlapping** | Minor (`write` median `688K` Silesia, `1,668K` wd-256 at 10T) | Minor (zero writes `<= 512 KiB` at 10T) | `1.48 ms` total for 212 MiB in 128 KiB writes (`0.19 ms` in 1 MiB) |
| **Caller delivery** (`HeadReplay` / `Write` loop) | Overlapping except final drain | Included inside `stream` call | Included inside `stream` call | Included inside `stream` call |
| **Teardown** (`drop(decoder)` + `drop(input)` + `exit_group`) | **EXPOSED serial** | `1.11 / 1.71 ms` `drop(decoder)` + input VMA teardown in residual | `0.87 / 1.35 ms` `drop(decoder)` + input VMA teardown in residual | `3.06 ms` `drop(decoder)` + `~4.0 ms` input `munmap` |

### Why `0.1.5` wins `stream` and `fresh` on Silesia yet loses `cli`
On `silesia` (`68.24 MB` gz → `211.96 MB` raw, ratio `3.11×`):
- `stream` 10T/20T: `upigz` takes `51.10 / 46.70 ms`, beating `rapidgzip` (`63.93 / 60.15 ms`) by **12.8–13.5 ms**.
- `cli` 10T/20T: `upigz` adds **`+24.83 / +24.80 ms`** (`32.7–34.7%` of CLI wall time), whereas `rapidgzip` adds only `+8.05 / +10.10 ms` and `gzippy` adds only `+6.97 / +6.94 ms` (both show ~60–65 MiB lower RSS in CLI than `stream` because they do not buffer the whole compressed file up front).
- `Input::open` alone accounts for **`78–83%`** of the `cli − stream` gap on both `silesia` and `wd-256` (and implies `~63.4 ms` on `wd-race`, `194.94 MB`).

### Note on `wd-256` 1T variance in `qual_0_1_5_rerun`
At 1T `wd-256`, `qual_0_1_5_rerun` recorded `stream=175.83 ms` (vs `compete_0_1_5` `169.60 ms`) while `cli` agreed (`183.91` vs `183.38 ms`), yielding a negative residual (`−4.92 ms`). This reflects code-layout sensitivity on `direct.rs` inside the API driver vs CLI binary and is not attributed to I/O.

### Why M2 dominates M1 (and `mem::forget`)
From [`evidence/micro_io_vm.json`](evidence/micro_io_vm.json) (4-vCPU VM, `taskset -c 0-3`):
- `serial_read` (`Input::open`): `49.34 ms` wall / `48.62 ms` CPU / `66.1 MiB` RSS / `16,880` minflt (`silesia`); `27.96 ms` / `27.76 ms` / `39.2 MiB` / `10,010` minflt (`wd-256`).
- `serial_read_forget`: `47.30 ms` (`silesia`), `28.95 ms` (`wd-256`) — kernel still tears down anonymous VMAs at `exit_group()`.
- **M1** (parallel `read_at` into whole-file `Vec`): `36.59 ms` wall / **`65.37 ms` CPU** (`silesia`); `27.55 ms` wall / `41.36 ms` CPU (`wd-256`) — severe `mmap_lock` page-fault contention.
- **M2** (bounded reused ~1.1 MiB per-worker `read_at` buffers): **`9.28 ms` wall / `18.07 ms` CPU / `5.3 MiB` RSS / `1,409` minflt** (`silesia`); **`9.39 ms` / `13.30 ms` / `4.4 MiB` / `1,159` minflt** (`wd-256`) — overlapped with decoding inside a single fused `std::thread::scope`.

---

## 2. Candidate M2 Implementation (Zero Decoder Kernel Changes)

- **New module:** [`src/decode/file_stream.rs`](../../src/decode/file_stream.rs) (`#[cfg(unix)]`, `#![forbid(unsafe_code)]`, fallible allocations throughout, `u64` file offsets via `FileExt::read_at`, `usize::try_from` guards for 32-bit portability).
- **Single fused `std::thread::scope`:**
  - When `one_member == false` (`threads < 10`, explicit `--chunk-kib`, or retry after `SEVERAL_MEMBERS`), workers resolve `found[k]`, peek dynamic `found[k+1]` inside already-loaded `LOOKAHEAD` (bounded safely by `MEMBER_TAIL = 560` and `STORED_AFTER`), and run Pass 1 directly from their L2/L3-hot `local_in` buffer in one `read_at` syscall per chunk.
  - When `one_member == true` (`threads >= 10 && size >= 6 MiB`), `Work::CheckMember(k)` runs inside the same fused scope before delivery begins so `SEVERAL_MEMBERS` still aborts with zero bytes written.
  - Handles `NO_START` intervals (compacting known `NO_START` and `bp < end` entries in `drain()` before waiting to guarantee deadlock-freedom even at `--chunk-kib 16`), huge single DEFLATE blocks exceeding `LOOKAHEAD` (extending `local_in` on `input overrun` with `GoOn` snapshot rollback), multi-member files, trailing zero/junk bytes, and exact OS I/O error propagation.
- **Minimal wiring:** `pub(super)` visibility in `finder.rs`, `mod.rs`, and `stream.rs` (plus reusable `Scratch::in_bufs` cleared in `clear_mt`); `Input::read_from_file` and `Decoder::decode_file_to` in `src/lib.rs`; named file routing in `src/main.rs` (`stdin` unchanged).
- **Unchanged (byte-identical to `v0.1.5`):** `src/decode/{direct,tokens,replay,tables,lut,header}.rs`. Clear of direct-decode, PR #98 (`room.rs`), and Codex's parallel entropy study.

---

## 3. Frozen Forecast vs Observed VM A/B Results

Scored by [`score.py`](score.py) into [`evidence/forecast_score.json`](evidence/forecast_score.json) from 35 mirrored-pair cells ([`evidence/vm_ab_m2.json`](evidence/vm_ab_m2.json)):

### Primary CLI Cells (VM 4 vCPU, 12 mirrored pairs/cell)

| Cell | Layout | Base → Cand (ms) | Observed ratio [95% CI] | Gain | Frozen pred (`775402f`) | Error | A/A | Peak RSS Δ (MiB) | Minflt |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|
| `silesia` 2T | D | `440.27 → 387.69` | `0.8831 [0.8538, 0.9133]` | **+13.2%** | `0.9089` | `−2.58 pp` | `0.9871` | **`−62.7`** (pred `−62.5`) | `25,452 → 9,606` |
| `silesia` 4T | D | `293.73 → 246.06` | `0.8415 [0.7940, 0.8919]` | **+18.8%** | `0.8457` | **`−0.42 pp`** | `1.0075` | **`−60.2`** (pred `−60.2`) | `30,328 → 15,110` |
| `silesia` 10T | D | `358.68 → 324.76` | `0.8926 [0.8701, 0.9158]` | **+12.0%** | *(diag)* | — | `1.0214` | **`−59.7`** | `26,938 → 13,499` |
| `wd-256` 2T | D | `294.99 → 267.45` | `0.9128 [0.8776, 0.9493]` | **+9.6%** | `0.9154` | **`−0.26 pp`** | `0.9647` | **`−35.8`** (pred `−35.8`) | `13,608 → 4,573` |
| `wd-256` 4T | D | `184.50 → 157.45` | `0.8461 [0.8140, 0.8796]` | **+18.2%** | `0.8700` | `−2.39 pp` | `0.9836` | **`−33.4`** (pred `−33.5`) | `16,665 → 8,295` |
| `wd-256` 10T | D | `217.51 → 190.52` | `0.8748 [0.8441, 0.9066]` | **+14.3%** | *(diag)* | — | `1.0020` | **`−33.6`** | `16,065 → 8,574` |
| `silesia` 2T | J | `399.96 → 357.09` | `0.9091 [0.8760, 0.9435]` | **+10.0%** | `0.9089` | **`+0.02 pp`** | `1.0177` | **`−62.7`** | `25,367 → 9,543` |
| `silesia` 4T | J | `257.38 → 206.85` | `0.8312 [0.7826, 0.8828]` | **+20.3%** | `0.8457` | `−1.45 pp` | `0.9978` | **`−60.3`** | `30,353 → 15,130` |
| `silesia` 10T | J | `319.05 → 277.95` | `0.8788 [0.8548, 0.9034]` | **+13.8%** | *(diag)* | — | `0.9757` | **`−59.6`** | `26,768 → 13,406` |
| `wd-256` 2T | J | `248.13 → 225.91` | `0.9141 [0.8657, 0.9651]` | **+9.4%** | `0.9154` | **`−0.13 pp`** | `0.9492` | **`−35.6`** | `13,603 → 4,566` |
| `wd-256` 4T | J | `153.79 → 132.76` | `0.8767 [0.8441, 0.9104]` | **+14.1%** | `0.8700` | **`+0.67 pp`** | `1.0066` | **`−33.3`** | `16,655 → 8,297` |
| `wd-256` 10T | J | `179.31 → 156.62` | `0.8865 [0.8751, 0.8981]` | **+12.8%** | *(diag)* | — | `1.0073` | **`−33.5`** | `16,033 → 8,509` |

### Guards (All `guard_ok=True`)
- **Pipe stdout (`cli-pipe` D 4T):** `silesia` **`0.8738` (+14.4%, −60.2 MiB RSS)**, `wd-256` **`0.8812` (+13.5%, −33.5 MiB RSS)**.
- **1T CLI:** `silesia` D `0.9720` / J `0.9955`; `wd-256` D `1.0228` / J `1.0009` (all span ~1.0; exact same code path).
- **Small / multi-member / stdin CLI:** `tiny_100b` `0.9771 / 0.9973`, `small_64k` `0.9965 / 1.0897 (aa=1.0869)`, `small_512k` `1.0691 / 1.0445`, `concat_bgzf` `0.9730 / 0.9813`, `cli-stdin` `1.1096 (aa=1.0533, CI [0.9889, 1.2450])` — zero regressions beyond noise (all use fallback path).
- **`stream` API:** `silesia` `0.9658 (1T) / 0.9990 (4T)`, `wd-256` `0.9645 (1T) / 1.0489 (4T, aa=1.0446)`, `ΔRSS = 0.0 MiB`.
- **`fresh` API:** `silesia` `0.9391 (1T) / 0.9764 (4T)`, `wd-256` `0.9931 (1T) / 0.9980 (4T)`, `ΔRSS ≤ 0.1 MiB`.

### Syscall Census ([`evidence/cand_strace.json`](evidence/cand_strace.json))
- `clone3` (single fused scope): **`7 → 4`** (4T), **`19 → 10`** (10T), **`39 → 20`** (20T).
- `read(>=4K)`: **`1 → 0`** (replaced by bounded `pread64`).
- `write` median size preserved (`128K` at 4T, `689–709K` Silesia 10–20T, `1664–1667K` wd-256 10–20T).

### Prospective i9-10900K Projections (Unmeasured — Requires Independent Review + C5 Run)
From [`evidence/cli_forecasts_frozen.json`](evidence/cli_forecasts_frozen.json):
- `silesia` 10T/20T CLI: `2.768 → 3.980 GB/s` (**+43.8%**, −61.6 MiB) / `2.902 → 4.346 GB/s` (**+49.7%**, −58.1 MiB).
- `wd-256` 10T/20T CLI: `6.121 → 8.924 GB/s` (**+45.8%**, −34.7 MiB) / `6.389 → 9.763 GB/s` (**+52.8%**, −31.2 MiB).
- `wd-race` 10T/20T CLI: `6.785 → 10.220 GB/s` (**+50.6%**, −182.4 MiB) / `7.388 → 11.789 GB/s` (**+59.6%**, −178.9 MiB).

---

## 4. Verification & Parity

- `python3 research/cli_delivery/check_parity.py`: **256 / 256 PASS** (exact stdout on valid streams, exact exit code & stderr on failing streams, including `wd-256`, `silesia`, all small/BGZF guards at 1–20T, `--chunk-kib 16`, `-o`, `-f -o`, `-t`, multi-file, stdin, named FIFO, `BrokenPipe`, 15 corrupt/truncated cases, and 150 mutated fuzz streams).
- `cargo fmt --check`: **PASS**
- `cargo clippy --locked --all-targets -- -D warnings`: **PASS**
- `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`: **PASS**
- `cargo test --locked`: **64 / 64 PASS** (32 unit + 8 CLI + 22 parity + 2 doc-tests)
- `UPIGZ_CASES=3000 cargo test --locked --profile checked --test parity random_input`: **PASS**
- Storage-effect witnesses (`14/14`): **identical** to `research/resource_model/evidence/storage_effects.json`.
- Decoder kernel diff vs `v0.1.5`: **empty** (`direct.rs`, `tokens.rs`, `replay.rs`, `tables.rs`, `lut.rs`, `header.rs`).
- `python3 .github/attribution/test_ai_attribution.py`: **31 / 31 PASS**.

---

## 5. Exact-Head Handoff (Ready for Independent Review)

- **Branch:** `research/0-1-5-cli-delivery`
- **Frozen forecast commit:** `775402f3680ba1d6a181381f486f764e5de8483c`
- **Code + evidence commit:** `bf894950634d84ab4db404848dbb001439132467`
- **Source tree (`HEAD:src`):** `0b121e2c21a38c6bfc26e35183f996d81370a2f6`
- **Not yet done:** non-Unix / 32-bit `i686` / `aarch64` CI matrix run; MSRV `1.80.0` check; physical i9-10900K paired qualification run (**must NOT run without independent review**). No `ready/*` tag created and `bench/workstation-queue.txt` untouched.

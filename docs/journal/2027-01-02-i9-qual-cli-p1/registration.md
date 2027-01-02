# Registration: bounded-slab CLI pipeline (PR 122) and Pass-1 direct tokens (PR 123) against published 0.1.9 on the i9

**2 January 2027 · draft adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2, §4a).** Prepared for independent review prior to freezing/tagging. Dispatch is held pending review (no `ready/` tag or workstation queue entry set).

## Question

Two disjoint changes target published `0.1.9` (`05d03b44`):

- **`cli` ([PR 122](https://github.com/lmmx/upigz/pull/122), reviewed head `b866b48b`):** bounded-slab overlapped single-pool Unix file pipeline (`src/decode/file_stream.rs`, `src/decode/load.rs`, `src/lib.rs`, `src/main.rs`) eliminating whole-file input buffering, first-touch page faults, separate `find_chunks` barrier, and whole-file teardown. Independent adversarial review recorded in [`cli-remaining-cost-review.md`](../2027-01-01-performance-research/cli-remaining-cost-review.md).
- **`p1` ([PR 123](https://github.com/lmmx/upigz/pull/123), code commit `7f5e83e3`):** direct-length Pass-1 DEFLATE token decoding (`src/decode/tokens.rs`, `src/decode/tables.rs`).

Measured individually and combined in mirrored blocks against published `0.1.9`:

1. Does `cli` materially reduce the remaining end-to-end CLI gap on warm files, genuinely cold input (`mincore`-verified), and regular-file stdin, without delaying first output (`ttfb`) or regressing Silesia, 64 KiB BGZF files, ordinary generic builds (`g`), or matched `stream`/`fresh` APIs?
2. Does `cli + p1` compose cleanly (each change keeping its own marginal gain `cand / no<change>`) and advance the CLI path toward 10 GB/s on `wd-256` and `wd-race`?

| arm | source | pinned identity |
|---|---|---|
| `base` | published `0.1.9` from crates.io | `05d03b44`, SHA-256 `7c2d120f...b0be1ce` |
| `nop1` (`cli` alone) | PR 122 reviewed head | `b866b48b`, `src` tree `02d95c32` |
| `nocli` (`p1` alone) | PR 123 code commit | `7f5e83e3`, `src` tree `c35b953c` |
| `cand` (`cli + p1`) | `nop1` + `nocli`'s `tokens.rs` & `tables.rs` overlay | SHA-256 `56685acb...` & `4e27e402...` |

Note: PR 123 already defines `bench/qual_0_1_10/` (`bench-i9-qual-0-1-10`) for Pass-1 alone with 0.1.8 replay composability. This recipe lives in `bench/qual_cli_p1/` (`bench-i9-qual-cli-p1`) so the two recipes have zero path collisions and can be scheduled independently or used directly for combined CLI + `p1` qualification.

## What ships

- **Every gate passes (`cand`):** both `cli` and `p1` meet their own marginal gains (`cand/nocli` and `cand/nop1`) and `cand` passes every loss, TTFB, secondary, and memory gate -> advance `cand` (`cli + p1`).
- **Only `primary_no_loss` fails on `cand` (with both own gains passing):** one policy re-run with identical recipe and sources.
- **Combined fails, one individual arm passes:** if `cand` fails while `nop1` (`cli` alone) or `nocli` (`p1` alone) meets its required gains directly against `base` (`0.1.9`) and passes every gate -> advance that passing single-change arm (`PASS WITHOUT ONE`).
- **Both fail or `INVALID`/`REFUSED`:** refused; no figure from an invalid run is quoted.

## What is timed

- **Files:** `wd-256` and `wd-race` (primary), `silesia` (secondary), plus `wd-256-64k` and `silesia-64k` (65,280-byte multi-member BGZF guard).
- **Builds:** `d` (crate release profile with `-C target-cpu=x86-64-v3`) and `g` (ordinary generic x86-64 build with empty `RUSTFLAGS`, covering both `api-*-g` consumer and `*-g` generic CLI).
- **Contracts:**
  - `cli`, `stream`, `fresh`: standard end-to-end CLI and matched in-memory API controls.
  - `stdin`: CLI reading regular files from fd 0 (`< file`) via `launch_cli io`.
  - `ttfb`: time from `posix_spawn` to first non-zero byte read from child stdout pipe via `launch_cli ttfb`.
  - `cold`: CLI after `mincore`-verified `POSIX_FADV_DONTNEED` page-cache eviction (`drop()`).
- **Order:** deterministic per-block shuffles run forwards then backwards (`PAIRS = 32` mirrored pairs, round 0 warm-up unscored; geometric mean and 95% Student-t CI with `BATCH = 2`).
- **Exactness first:** every distinct `(file, contract, build, arm, workers)` is checked byte-for-byte by SHA-256 before any timing sample is collected.

| contract | build | files | workers | A/A `dup` | why |
|---|---|---|---|---|---|
| `cli`, `stream`, `fresh` | `d` | `wd-256`, `silesia` | 1, 2, 4, 10, 16, 20 | 1, 10 | policy matrix + matched API controls |
| `cli`, `stream`, `fresh` | `g` | `wd-256`, `silesia` | 4, 10, 20 | 4, 10 | ordinary generic x86-64 build |
| `cli`, `stream` | `d` | `wd-race` | 20 | 20 | long-file headline (path toward 10 GB/s CLI) |
| `stdin` | `d` | `wd-256`, `silesia` | 4, 10, 20 | 10 | regular-file stdin routing |
| `ttfb` | `d` | `wd-256`, `silesia` | 4, 10, 20 | 10 | first-byte latency (no output delay) |
| `cli` | `d` | `wd-256-64k`, `silesia-64k` | 4, 20 | 4 | 64 KiB BGZF multi-member fallback guard |
| `cold` | `d` | `wd-256`, `silesia` | 10, 20 | 10 | genuinely cold page-cache input (`mincore` verified) |

## Gates

All ratios are `arm / base` (or `cand / no<change>` for `own_gains`); `< 1` is faster / lower latency / less memory:

1. **`own_gains` (`cli`):** on `wd-256` build `d`, `cli` at 10T and 20T and `stdin` at 10T and 20T each `<= 0.95` with 95% CI upper bound `< 1.0`.
2. **`own_gains` (`p1`):** on `wd-256` `stream` in both `d` and `g`, 4T `<= 0.97`, 10T `<= 1.00`, and 20T `<= 1.00`, each with 95% CI upper bound `< 1.0` (matching PR 123's thresholds).
3. **`primary_no_loss`:** every warm `wd-256` and `wd-race` cell (`cli`, `stream`, `fresh`, `stdin`) has estimate `<= 1.03`, and wherever changed code runs, CI lower bound `<= 1.0`.
4. **`ttfb_no_delay`:** every `ttfb` cell has estimate `<= 1.03` (and CI lower bound `<= 1.0` where changed code runs) on `wd-256`, and `<= 1.05` on `silesia`.
5. **`secondary_bounded`:** every `silesia`, `wd-256-64k`, `silesia-64k`, and `cold` cell has estimate `<= 1.05`.
6. **`memory_bound`:** every cell has median peak RSS `<= 1.10` of `base`.
7. **Validity:** every SHA-256 check passes, schedule is complete, machine and thermal health hold, and all warm A/A `dup/base` intervals lie within `[0.95, 1.05]` (`cold` A/A is recorded without invalidating warm results, matching `qual_0_1_8`).

## Forecast for the i9

From paired 4-vCPU VM evidence (`research/cli_gap/final_part{1,2,3}.json`), PR 123's Pass-1 research package (`research/pass1_tokens/results.md`), and the verified `cli + p1` composition build (55/55 unit+CLI tests passing):

- `nop1` (`cli` alone) vs `0.1.9`: `wd-256` `cli`/`stdin` `d` 10T/20T `~0.80–0.88` (removing ~4–6 ms of the ~8 ms CLI gap), `ttfb` `~0.35–0.65`, `wd-race` `cli` 20T `~0.82–0.90`, CLI peak RSS `~0.45–0.56` (`~0.14–0.20` on `wd-race`), `stream`/`fresh` `~0.99–1.01`, `64k` `~0.98–1.02`, `cold` `~0.75–0.92`.
- `nocli` (`p1` alone) vs `0.1.9`: `wd-256` `stream` `d`/`g` `~0.90–0.96` across 4T–20T, `cli` `~0.93–0.98`.
- `cand` (`cli + p1`) vs `0.1.9`: near-multiplicative composition on CLI (`wd-256` `cli`/`stdin` 10T/20T `~0.75–0.84`, `wd-race` `cli` 20T `~0.77–0.86`, pushing `wd-256`/`wd-race` CLI cleanly toward the 10 GB/s target) with `p1`'s `stream`/`fresh` gains and `cli`'s TTFB and RSS reductions both preserved.

## Cost (policy §4a)

22 steps, 293 arm-slots, 19,045 total samples (`PAIRS = 32`); expected ~34–38 minutes on the i9 (hard timeout 80 minutes).

1. **Decision changed:** whether `cli` (PR 122), `p1` (PR 123), or their composition `cli + p1` ships, and whether each change keeps its gain when composed.
2. **Why each condition is there:** `cli`/`stdin`/`cold`/`ttfb` test the four CLI execution modes directly; `stream`/`fresh` and `g` verify `p1`'s library gains and `cli`'s non-interference; `wd-race` tests the long-file headline; `64k` guards BGZF multi-member fallback.
3. **Why cheaper evidence won't do:** 4-vCPU cloud VMs cannot resolve 10T/20T bandwidth near 10 GB/s, cold NVMe latency, or the interaction between `cli` slab overlap and `p1` Pass-1 speedup on the 10-core i9-10900K.

The untimed check is `just bench-i9-qual-cli-p1 1`.

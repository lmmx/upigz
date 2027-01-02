# Registration: direct-length Pass-1 DEFLATE decoding against published 0.1.9 on the i9

**2 January 2027 · adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2, §4a).** [Its review](review.md) came before the freeze. The rules and forecasts below are frozen before any i9 timing. The sources are pinned in `bench/qual_0_1_10/pin.json`, and the whole recipe in `bench/i9-qual-0.1.10.frozen`.

## Question

Branch `p1-direct-tokens` (`7f5e83e3`) replaces Pass-1 DEFLATE's `Vec::push` loop and secondary `LEN_BASE`/`LEN_EXTRA` lookups in `src/decode/tokens.rs` with a direct-length `u32` literal/length table, a slice-based 3-literal fast loop with sub-2 KiB chunks (`1536/384`), packed match metadata (`lm3`/`dst_m1`), and an 8-byte zero-clear in `dynamic_header_opt` (removing 22 unused lines in `src/decode/tables.rs`; zero `unsafe`; `replay.rs`, `direct.rs`, `lead.rs`, `stream.rs`, and `fresh.rs` untouched).

Is it materially faster than published `0.1.9` in both the crate's own build (`d`) and an ordinary Cargo program (`g`), does it cross 12.0 GB/s on standard Wikidata (`wd-256` 20T streaming `d`), does it compose cleanly with `0.1.9`'s match-replay change against published `0.1.8`, and is nothing worse than the policy allows?

| name | source |
|---|---|
| `base` | published `0.1.9`, from crates.io (`05d03b44`) |
| `cand` | `7f5e83e3`, `0.1.9` with `src/decode/tokens.rs` and `src/decode/tables.rs` changed |
| `base018` | published `0.1.8`, from crates.io (`771b9492`), separate replay control |
| `cand018` | published `0.1.8` overlaid with `cand`'s exact `src/decode/tokens.rs` and `src/decode/tables.rs` (by SHA-256) |

## What ships

- **Every gate passes:** `cand` is released as `0.1.10`.
- **Only `primary_no_loss` fails:** the policy's one re-run follows, the same recipe and sources, once. It is released if there all the other gates pass, no cell flagged the first time is flagged again, and every `wd-256` and `wd-race` estimate is at most 1.03. A cell flagged for the first time there, at or under 1.03, is published and doesn't refuse. The scorer may print `re-run` or `FAIL` there; this paragraph decides. Without a valid re-run, it is not released.
- **Any other gate fails:** it is refused, and the PR is closed with the result. That holds if only one build shows its gain: there is one source, so it cannot be released for one build only.
- **INVALID or REFUSED** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all. That is apart from the re-run above, so there is at most one of each.

Every receipt is kept and published, with both runs' estimates side by side if there are two.

## What is timed

- **Files:** `wd-256` and `wd-race` (primary), `silesia` and `long-runs` (secondary). `long-runs` is built by the recipe (91 MB where almost every match has 33–40 literals before it).
- **Builds:** `d` is the crate's own release profile for `x86-64-v3`. `g` is an ordinary Cargo program that depends on the library (`bench/qual_0_1_7/consumer/Cargo.toml`, empty `RUSTFLAGS`, no LTO).
- **Order:** fixed shuffles per block, each run forwards and then backwards (mirrored pairs), round 0 unscored warmup. 32 pairs in every cell, and 48 pairs for `g` on `wd-256` (where 10-worker variance is highest).
- **Replay composability:** `base018` and `cand018` run inside the exact same mirrored blocks as `base` and `cand` on `wd-256` (`stream` and `fresh`, `d` and `g`, 4/10/20 workers) to measure `base/base018` (replay only), `cand018/base018` (Pass-1 only), `cand/base018` (combined), and the multiplicative interaction `combined / (replay_only * pass1_only)`.
- **Reading:** geometric means and 95% Student-t intervals (`bench/qual_0_1_5/protocol.py`).
- **First:** every distinct program, file, contract, and worker count is checked byte-for-byte by SHA-256.

| contract | build | files | workers | arms | why |
|---|---|---|---|---|---|
| `stream`, `fresh` | `d` | `wd-256` | 1, 2, 4, 10, 16, 20 | `base`, `cand`, `dup` (1, 10), `base018`/`cand018` (4, 10, 20) | full worker table + replay composability |
| `cli` | `d` | `wd-256` | 1, 2, 4, 10, 16, 20 | `base`, `cand`, `dup` (1, 10) | full worker CLI table |
| `stream`, `fresh`, `cli` | `d` | `silesia` | 1, 2, 4, 10, 16, 20 | `base`, `cand`, `dup` (1, 10) | full secondary table |
| `stream`, `fresh` | `g` | `wd-256` | 1, 2, 4, 10, 16, 20 | `base`, `cand`, `dup` (4, 10), `base018`/`cand018` (4, 10, 20) | full worker ordinary Cargo build + replay composability (48 pairs) |
| `stream`, `fresh` | `g` | `silesia` | 1, 2, 4, 10, 16, 20 | `base`, `cand`, `dup` (4, 10) | full worker ordinary Cargo secondary table |
| `stream` | `d` | `wd-race` | 20 | `base`, `cand`, `dup` (20) | longer-file headline reference |
| `stream`, `fresh` | `d`, `g` | `long-runs` | 4, 10 | `base`, `cand`, `dup` (4) | literal-heavy regression guard |

**Left out:** 64 KiB concatenated members (`wd-256-64k`). Cloud screening showed `0.9796` wall / `0.9937` CPU vs `0.1.9` (no regression; Pass-1's table build cost did not increase).

## Gates

Times are `cand` over `base` (`0.1.9`), so below 1 is faster.

1. **`primary_gain`:** streaming `wd-256`, in `d` and in `g`. On 4 workers the estimate is at most 0.97 and the interval lies below 1. On 10 and 20 workers the interval lies below 1.
2. **`primary_no_loss`:** in every `wd-256` and `wd-race` cell the estimate is at most 1.03, and above one worker the interval's lower end is at most 1.
3. **`long_runs`:** in every `long-runs` cell the estimate is at most 1.03.
4. **`secondary_bounded`:** in every `silesia` cell the estimate is at most 1.05.
5. **`memory_bound`:** in every cell, median peak RSS is at most 1.10 of `base`'s.

**Stated target (reported beside the verdict, never part of the gate):** `wd-256` `stream` `d` 20 workers >= **12.0 GB/s** (`0.1.9` baseline: 11.807 GB/s).

**One worker** takes the direct route (`src/decode/direct.rs`), which this change does not touch, so it has a bound (`1.03` / `1.05`) and no test of a tie.

**Valid** only if every distinct output is exact by SHA-256, the schedule is complete (13,435 rows), the machine and health checks hold without throttling or governor changes, and all 25 A/A intervals lie within `[0.95, 1.05]`.

## Frozen forecast for the i9

Derived from the i9's stage shares (`docs/journal/2027-01-01-timing-model/README.md`: Pass 1 accounts for 48–65% of exposed library wait above 1 worker, slightly higher after `0.1.9`'s ~5% replay speedup; Pass 1 is 25–34% branch-bound at 4–10T and ~20% at 20T SMT) combined with `p1i`'s counted Pass-1 work reduction (−15.2% Pass-1 `Ir` in `d`, −23.6% `body_fast` `Ir` in `g`) and cloud-host screening (`d` 0.951, `g` 0.899 across 2–20T). Ratios are `cand / 0.1.9` (below 1 is faster); ranges are prospective judgement intervals.

### Crate's own build (`d`)

| file | workers | `stream` | `fresh` | projected `stream` GB/s (from `0.1.9`) |
|---|---:|---|---|---|
| `wd-256` | 4 | 0.945 (0.92 to 0.97) | 0.960 (0.93 to 0.99) | 4.80 (from 4.538) |
| `wd-256` | 10 | 0.950 (0.92 to 0.98) | 0.965 (0.93 to 0.99) | 10.50 (from 9.972) |
| `wd-256` | 20 | 0.945 (0.91 to 0.98) | 0.965 (0.93 to 1.00) | **12.49** (12.05 to 12.97, from 11.807) |
| `silesia` | 4 | 0.935 (0.90 to 0.97) | 0.945 (0.91 to 0.98) | 2.73 (from 2.557) |
| `silesia` | 10 | 0.940 (0.91 to 0.98) | 0.950 (0.92 to 0.98) | 5.41 (from 5.083) |
| `silesia` | 20 | 0.935 (0.90 to 0.97) | 0.950 (0.92 to 0.98) | 6.12 (from 5.725) |

### Ordinary Cargo program (`g`)

| file | workers | `stream` | `fresh` | projected `stream` GB/s (from `0.1.9`) |
|---|---:|---|---|---|
| `wd-256` | 4 | 0.915 (0.88 to 0.95) | 0.935 (0.90 to 0.97) | 4.18 (from 3.822) |
| `wd-256` | 10 | 0.920 (0.88 to 0.96) | 0.940 (0.90 to 0.98) | 9.35 (from 8.600) |
| `wd-256` | 20 | 0.920 (0.88 to 0.96) | 0.945 (0.91 to 0.98) | 10.84 (from 9.972) |
| `silesia` | 4 | 0.900 (0.86 to 0.94) | 0.915 (0.88 to 0.95) | 2.40 (from 2.159) |
| `silesia` | 10 | 0.905 (0.87 to 0.95) | 0.920 (0.88 to 0.96) | 4.88 (from 4.416) |
| `silesia` | 20 | 0.905 (0.87 to 0.95) | 0.925 (0.89 to 0.96) | 5.42 (from 4.903) |

### Other cells and replay composability

- **`wd-race` `stream` `d` 20T:** `0.945` (0.91 to 0.98), projected **14.65 GB/s** (from 13.840 GB/s).
- **`long-runs` `stream`/`fresh` `d`/`g`:** `0.92` (0.88 to 0.97) — faster, because `p1i` speeds literal runs (`runs40` `0.881–0.899x` on the cloud host).
- **1 worker (`direct.rs` untouched):** `1.000` (0.98 to 1.02) across both builds.
- **2 and 16 workers:** intermediate between adjacent worker counts (`0.94–0.97` in `d`, `0.90–0.94` in `g`).
- **Peak RSS:** `1.000` (0.99 to 1.01) across all cells.
- **Replay composability (`cand/base018` vs `(base/base018) * (cand018/base018)`):** interaction `1.00` (0.97 to 1.03) across all 12 `(wd-256, stream/fresh, d/g, 4/10/20T)` cells. Combined `cand/base018` on `wd-256` `stream` `d` 20T: `~0.895` (`~12.5 GB/s` from `0.1.8`'s 11.189 GB/s).

## What is known before the run

- **[Research summary](../2027-01-01-performance-research/pass1-direct-tokens.md) and [complete screens & negative results](../../../research/pass1_tokens/results.md):** Callgrind −10.4% total `Ir` (−15.2% Pass 1) in `d` and −13.5% total `Ir` (−23.6% `body_fast`) in `g`. Cloud 2–20T matrix (n=180): `p1i / v019` = `0.9399 [0.9256, 0.9544]` wall (`d` `0.9513`, `g` `0.8991`, `j` `0.9707`), `0.9296` CPU, `1.0002` RSS; composability vs `0.1.8`: `v019/v018 = 0.9702`, `p1_018/v018 = 0.9596`, `p1i/v018 = 0.9119` (interaction `0.963–1.011`).
- **Correctness and guards (`7f5e83e3`):** 79/79 unit/CLI/parity/doc tests in release and `--profile checked`; byte-for-byte SHA-256 parity across 6 corpora × 3 builds × 2 contracts; 2,000 damaged inputs (0 status/message diffs, 0 non-nested outputs); `RLIMIT_AS` 60–1500 MiB (100% parity); 36/36 writer-recovery checks; independent adversarial code review PASS.
- **No i9 figure for `7f5e83e3` exists yet.**

## Cost (policy §4a)

**About 27 minutes expected, with a limit of 60:** 13,435 samples plus 4 source builds and 162 exact-output checks (`0.1.9`'s 11,339 samples plus 2 builds took 20 minutes on the i9; weighting the added 1T/2T `g` cells, composability arms, and extra builds by `0.1.9`'s measured i9 speeds gives ~26–28 minutes).

1. **The decision it changes:** whether `7f5e83e3` is released as `0.1.10` (and whether standard `wd-256` streaming crosses 12.0 GB/s) or the PR is closed.
2. **Why each condition is there:** the last column of the table above. Full 1–20 worker coverage in both `d` and `g` verifies scaling across single-thread control, low-worker hybrid, physical cores, and SMT; co-timed `0.1.8` and `cand018` arms settle replay composability in the same blocks without a second workstation run.
3. **Why cheaper evidence won't do:** the 4-vCPU cloud host has 4–9% run-to-run variance, cannot separate 10/16/20 physical workers, and cannot verify the 12.0 GB/s i9 target or narrow 3% gates.

The untimed check is `just bench-i9-qual-0-1-10 1`.

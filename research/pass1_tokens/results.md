# Pass-1 DEFLATE token decoding: full measurements, negative results, and guards

All timings below are from the 4-vCPU cloud research host (screenings only; not i9 numbers). Candidate source is commit `7f5e83e3a790f03531cc36d82513d2f560a4b524` (`p1i`), built against published `upigz 0.1.9` (`05d03b44`) and published `upigz 0.1.8` (`771b9492`, separate control without PR #119's replay change).

## 1. Operation census and pricing before editing

Baseline `v0.1.9` on the i9 streams `wd-256` at **11.807 GB/s** (20T `d`) and **9.972 GB/s** (20T `g`), and decodes fresh whole output at **9.599 GB/s** (20T `d`). Crossing 12.0 GB/s on `wd-256` requires at least a 1.65% wall reduction on 20T `d` (and a larger margin to clear noise and justify a release).

Physical counters from the timing-model study (`docs/journal/2027-01-01-timing-model/README.md`) showed Pass 1 accounts for **48–65%** of exposed library wall time above one worker, that removing the literal/match branch by adding many instructions lost badly (`+29–35%`), and that store stalls were only `0.1–0.3%` of cycles. Useful-work reduction per decoded token — fewer dependent lookups, redundant bounds checks, and redundant table/buffer work without increasing instruction count — was therefore priced first.

### Measured `v0.1.9` Pass-1 token census (`wd-256`, `silesia`, `web-google`, `runs40`)

- `wd-256` (268.4 MB decoded, 7,632 dynamic blocks, 35.2 KiB mean block):
  - High block rate makes per-block table setup and per-block buffer initialization non-trivial (7,632 blocks × 64 KiB/chunk transitions).
  - Match distance distribution: `dist > 8` bits (`DB = 8` subtable miss) occurs on only **0.354%** of matches; `dist_bits + extra <= 8` occurs on **7.3%** of matches. Widening `DB` was killed by census before coding.
  - Zero-marker byte frequency in the 32 KiB sliding ring: only **0.7%** of `wd-256` bytes hit zero markers, killing a `u8` zero-marker ring switch before coding.
  - Match lengths: `len > 32` is **20.5%** on `wd-256` (important later for negative prototype `p1g`).
- Baseline `v0.1.9` Callgrind instruction counts (`wd-256` 4T `stream`, `api-*-d` and `api-*-g`):
  - `v0.1.9-d`: **2,713.8M Ir** (`body` 1,744M + `run`/tables 117M = 1,861M Pass 1).
  - `v0.1.9-g`: **3,145.5M Ir** (`body` 2,066M; `Vec::push` and per-token slice indexing do not inline across crates).

### Useful-work targets identified in `src/decode/tokens.rs`

1. **Eliminate dependent `LEN_BASE`/`LEN_EXTRA` lookups in the hot loop**: encode `base` length directly into Pass-1's own `u32` literal/length table (`build_tok_lit`), packing `kind | (extra_or_bits << 8) | (value_or_base << 16)` so every match decodes directly with zero secondary table loads.
2. **Eliminate per-token `Vec::push` and `Vec::extend` capacity checks**: pre-size `lits` and `cmds` in bounded chunks (`LITS_CHUNK = 1536`, `CMDS_CHUNK = 384`, both strictly below glibc's 2048-byte `rep stosb` `memset` threshold), maintain advancing mutable slices (`&mut [u8]` / `&mut [Cmd]`), and commit lengths once at chunk/block boundaries (`lp`/`cp`).
3. **Pack `lm3` and `dst_m1` directly and keep `bitbuf` refill idempotent**: avoid repeated `- 3` / `- 1` / `>= 3` work and preserve the 3-literal unroll structure (`body_fast` + `body_tail` for the final `< 31` bytes of input).
4. **Fast 8-byte zero-clear in `dynamic_header_opt`**: replace byte-by-byte code-length run clearing with 8-byte chunk writes where headroom permits.

## 2. Callgrind instruction progression (`wd-256`, 4T `stream`)

| build / variant | total `Ir` (`d`) | delta vs `v0.1.9-d` | total `Ir` (`g`) | delta vs `v0.1.9-g` | notes |
|---|---:|---:|---:|---:|---|
| `v0.1.9` | 2,713,836,672 | — | 3,145,508,710 | — | published baseline (`body` 1,744M `d` / 2,066M `g`) |
| `p1a` | 2,504,582,613 | −209.3M (−7.7%) | 3,027,737,576 | −117.8M (−3.7%) | direct-length `u32` table, still `Vec::push` |
| `p1b` | 2,533,911,277 | −179.9M (−6.6%) | 2,943,659,238 | −201.8M (−6.4%) | 4 KiB resize + per-block truncate caused 115.4M `memset` bug |
| `p1c` | 2,730,716,662 | +16.9M (+0.6%) | 3,090,461,281 | −55.0M (−1.7%) | compound `lit+lit` + `lit+len` table build added +138M/+189M Ir |
| `p1e` | 2,465,228,237 | −248.6M (−9.2%) | 2,853,764,046 | −291.7M (−9.3%) | direct-len 3-lit unroll, 4096/1024 chunks (still 63.4M `rep stosb`) |
| **`p1i` (final)** | **2,431,292,150** | **−282.5M (−10.4%)** | **2,721,752,887** | **−423.7M (−13.5%)** | `1536/384` chunks + advancing `mut lits` + `lm3`/`dst_m1`; `__memset` eliminated; `body_fast` 1,578.3M `g` (−23.6%); Pass-1 `d` −15.2% |
| `direct.rs` (1T `d` ref) | 1,556,168,402 | — | — | — | untouched 1-worker direct decoder (`body_fast` 992.2M) |

## 3. Preserved prototype screens and negative results (4T, `d`/`j`/`g`, `stream`/`fresh`)

All three prototype screens ran on `wd-256`, `silesia`, `web-google`, and `runs40` × `stream`/`fresh` × `d`/`j`/`g` at 4 workers (`24` cells per round, paired vs `v019` with an embedded `dup` A/A copy of `v019`).

### Screen 1: `p1a`–`p1e` (`screen_p1_a_e.jsonl.gz`, 6 rounds, n=144/arm)

| arm | description | wall / `v019` [95% CI] | CPU / `v019` [95% CI] | peak RSS | verdict |
|---|---|---|---:|---:|---|
| `dup` | A/A control (`v019`) | 1.0111 [0.9945, 1.0279] | 1.0107 [0.9954, 1.0262] | 1.0004 | control ok |
| `p1a` | direct-length `u32` table, `Vec::push` | 0.9608 [0.9441, 0.9779] | 0.9635 [0.9488, 0.9784] | 1.0002 | superseded by slice-based loop |
| `p1b` | 4 KiB resize + per-block truncate | 0.9393 [0.9207, 0.9583] | 0.9401 [0.9237, 0.9567] | 1.0001 | rejected: 115.4M `memset` bug on re-resize |
| `p1c` | compound `lit+lit` + `lit+len`, 2-entry unroll | 0.9711 [0.9527, 0.9898] | 0.9698 [0.9541, 0.9858] | 1.0002 | **negative**: regressed `runs40` to `1.0259`; table-build cost on `wd-256` (+16.9M `d` Ir) |
| `p1d` | fixed persistent `lp`/`cp` + compound table | 0.9621 [0.9443, 0.9803] | 0.9585 [0.9437, 0.9735] | 1.0004 | **negative**: still hurt by compound table build on 7,632 `wd-256` blocks (`0.9679`) and 2-entry unroll on `runs40` (`1.0057`) |
| `p1e` | direct-length 3-lit unroll, 4096/1024 chunks | **0.9199 [0.9026, 0.9375]** | **0.9244 [0.9087, 0.9403]** | 1.0000 | advanced to Screen 2 |

### Screen 2: `p1e`–`p1h` (`screen_p1_e_h.jsonl.gz`, 8 rounds, n=192/arm)

| arm | description | wall / `v019` [95% CI] | CPU / `v019` [95% CI] | peak RSS | verdict |
|---|---|---|---:|---:|---|
| `dup` | A/A control (`v019`) | 1.0097 [0.9954, 1.0242] | 1.0042 [0.9920, 1.0165] | 1.0001 | control ok |
| `p1e` | baseline winner from Screen 1 | **0.9461 [0.9319, 0.9606]** | **0.9420 [0.9284, 0.9557]** | 1.0000 | best in Screen 2 |
| `p1f` | 3 KiB stack `Stage` copy buffer | 0.9547 [0.9398, 0.9699] | 0.9534 [0.9397, 0.9672] | 1.0000 | **negative**: extra `extend_from_slice` copy hurt `d`/`j` |
| `p1g` | `len <= 32` fast ring-copy specialization | 0.9572 [0.9422, 0.9725] | 0.9500 [0.9363, 0.9638] | 1.0002 | **negative**: 20.5% `len > 32` branch mispredicts regressed `wd-256` to `0.9866` and `web-google` to `1.0131` |
| `p1h` | 4-literal unroll | 0.9565 [0.9420, 0.9712] | 0.9500 [0.9370, 0.9633] | 1.0001 | **negative**: tied or worse than 3-literal unroll on `d`/`j` |

### Screen 3: `p1i` / `p1i2` / `p1j` vs `p1e` (`screen_p1_i_j.jsonl.gz`, 6 rounds, n=144/arm)

| arm | description | wall / `v019` [95% CI] | CPU / `v019` [95% CI] | peak RSS | verdict |
|---|---|---|---:|---:|---|
| `dup` | A/A control (`v019`) | 1.0085 [0.9870, 1.0303] | 1.0069 [0.9886, 1.0255] | 0.9999 | control ok |
| `p1e` | 4096/1024 chunks (`rep stosb` threshold hit) | 0.9502 [0.9315, 0.9693] | 0.9437 [0.9269, 0.9608] | 1.0000 | beaten by `p1i` |
| **`p1i`** | **`1536/384` chunks + advancing `mut lits` + `lm3`/`dst_m1`** | **0.9292 [0.9093, 0.9495]** | **0.9254 [0.9081, 0.9430]** | **0.9998** | **selected candidate (`7f5e83e3`)** |
| `p1i2` | `16384/4096` larger chunks | 0.9370 [0.9195, 0.9549] | 0.9318 [0.9164, 0.9475] | 1.0006 | rejected: slower than `p1i` |
| `p1j` | pure `lit+lit` compound table, 3-entry unroll | 0.9621 [0.9443, 0.9802] | 0.9560 [0.9399, 0.9723] | 1.0000 | **negative**: helped `wd-256 g`, but regressed `runs40` (`1.0001`), `j` (`1.0145`), and lagged `p1i` on `silesia` (`0.9599` vs `0.9145`) and `d` (`0.9672` vs `0.9140`) |

**`p1i` vs `v019` breakdown in Screen 3 (`screen_p1_i_j.jsonl.gz`)**:

- By corpus (n=36): `wd-256` `0.9452` (CPU `0.9489`), `silesia` `0.9145` (`0.9054`), `web-google` `0.9591` (`0.9510`), `runs40` `0.8992` (`0.8976`).
- By build (n=48): `d` `0.9140` (`0.9137`), `g` `0.8963` (`0.8861`), `j` `0.9794` (`0.9787`).
- Key `wd-256` / `silesia` cells (n=6 each): `wd-256 stream d` `0.8955`, `wd-256 stream g` `0.9456`, `wd-256 stream j` `0.9760`, `wd-256 fresh d` `0.9210`, `wd-256 fresh g` `0.9810`, `silesia stream d` `0.9406`, `silesia stream g` `0.8514`, `silesia fresh d` `0.8912`, `silesia fresh g` `0.8814`.

### Ideas killed before coding (census-gated)

- **`u8` zero-marker ring switch**: only 0.7% of `wd-256` bytes hit zero markers; zero material payoff.
- **Widening `DB` beyond 8 bits**: only 0.354% of matches exceed 8 distance bits; `dist_bits + extra <= 8` is only 7.3%.

## 4. Full worker-count matrix and replay composability (`1/2/4/10/16/20` workers)

Source: `matrix_workers.jsonl.gz` (1,080 rows: 3 rounds × `wd-256`/`silesia` × `stream`/`fresh` × `1/2/4/10/16/20`T × `d`/`j`/`g` × 5 arms: `v018`, `dup` (copy of `v018`), `v019`, `p1_018`, `p1i`).

### Overall summary (`2..20T`, n=180 per comparison)

| comparison | wall [95% CI] | CPU [95% CI] | peak RSS |
|---|---|---|---:|
| `dup` vs `v018` (A/A control) | 1.0073 [0.9942, 1.0207] | 1.0055 [0.9930, 1.0182] | 1.0001 |
| `v019` (replay only) vs `v018` | 0.9702 [0.9556, 0.9851] | 0.9711 [0.9567, 0.9857] | 1.0000 |
| `p1_018` (Pass-1 only) vs `v018` | 0.9596 [0.9459, 0.9735] | 0.9523 [0.9391, 0.9657] | 1.0001 |
| `p1i` (both) vs `v018` | **0.9119 [0.8983, 0.9256]** | **0.9027 [0.8900, 0.9155]** | 1.0002 |
| **`p1i` vs `v019` (incremental)** | **0.9399 [0.9256, 0.9544]** | **0.9296 [0.9157, 0.9436]** | 1.0002 |

### Breakdown of `p1i` vs `v019` (`2..20T`)

- By corpus (n=90): `wd-256` wall `0.9424` / CPU `0.9293`; `silesia` wall `0.9374` / CPU `0.9298`.
- By contract (n=90): `stream` wall `0.9302` / CPU `0.9131`; `fresh` wall `0.9496` / CPU `0.9463`.
- By build (n=60): `d` wall `0.9513` / CPU `0.9397`; `g` wall `0.8991` / CPU `0.8847`; `j` wall `0.9707` / CPU `0.9662`.

### Replay composability by worker count (wall ratio over `v018`, n=36/row)

`pred = (v019/v018) * (p1_018/v018)`; `int = (p1i/v018) / pred` (`< 1` indicates slight positive synergy or noise, `~1` indicates full multiplicative composition).

| workers | `dup/v018` | `v019/v018` | `p1_018/v018` | `pred` | `p1i/v018` | `int` | `p1i/v019` |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 (`direct.rs` control) | 0.9995 | 0.9807 | 1.0116 | 0.9921 | 0.9954 | 1.0033 | 1.0149 |
| 2 | 1.0114 | 0.9827 | 0.9778 | 0.9609 | 0.9508 | 0.9894 | 0.9675 |
| 4 | 1.0232 | 0.9808 | 0.9700 | 0.9514 | 0.9201 | 0.9671 | 0.9381 |
| 10 | 1.0194 | 0.9628 | 0.9626 | 0.9268 | 0.8927 | 0.9633 | 0.9273 |
| 16 | 0.9815 | 0.9480 | 0.9314 | 0.8830 | 0.8929 | 1.0112 | 0.9418 |
| 20 | 1.0017 | 0.9773 | 0.9567 | 0.9350 | 0.9043 | 0.9672 | 0.9253 |

Pass-1 (`p1i`) and PR #119's replay change (`v019`) compose cleanly with no negative interference (`int = 0.963–1.011` across `2–20T`; `stream` `0.967`, `fresh` `0.993`).

## 5. Additional 4-corpus composability screen (`matrix_corpora.jsonl.gz`, 4T, 2 rounds)

| corpus | `p1i` vs `v019` wall (n=12) | `p1i` vs `v019` CPU (n=12) | note |
|---|---:|---:|---|
| `runs40` | 0.8808 | 0.8780 | 33–40 byte literal runs; strong gain (no regression) |
| `small-binary` | 0.9477 | 0.9359 | small binary payload |
| `wd-256-64k` | 0.9796 | 0.9937 | 64 KiB concatenated members; no regression |
| `web-google` | 1.0334 | 0.9866 | 2-round VM noise (`0.9591` wall / `0.9510` CPU in 6-round Screen 3) |

## 6. Isolated single-thread Pass-1 stage timings (`d`)

- `silesia`: `p1_ms` fell from `524.9 ms` to `452.2 ms` (`0.8615x`, −13.8%).
- `wd-256`: `p1_ms` fell from `379.8 ms` to `365.6 ms` median (`0.9624x`; `383.7 -> 340.6 ms` = `0.888x` on quiet rounds).

## 7. Correctness, error, memory, writer-recovery, and code-review guards (`7f5e83e3`)

- **Rust lints & docs**: `cargo fmt --check`, `cargo clippy --all-targets --offline -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --offline`: all clean.
- **Unit, CLI, parity & checked tests**: `cargo test --locked --offline` (**79/79 passed**); `cargo test --profile checked --locked --offline` (**79/79 passed**, debug assertions + overflow checks).
- **Exact byte-for-byte output parity**: SHA-256 identical to `v0.1.9` and `v0.1.8` across all 6 corpora (`wd-256`, `silesia`, `web-google`, `small-binary`, `wd-256-64k`, `runs40`) × `d`/`g`/`j` × `stream`/`fresh`.
- **Damaged & truncated inputs** (`research/match_replay/damage3.py`, 2,000 inputs at 2 and 4 workers vs `v0.1.9`): **0/2000** status or error-message diffs, **0/2000** non-nested partial outputs.
- **Address-space limits** (`research/match_replay/limits.py`, `RLIMIT_AS` 60–1500 MiB, `d` and `g`, `stream` and `fresh`): **100% parity** with `v0.1.9` (`stream`: 8/8 exact down to 60 MiB; `fresh`: 8/8 refused 60–300 MiB, 8/8 exact 400–1500 MiB).
- **Writer recovery** (`research/decode_budget/writers.rs`, `wd-256` and `silesia` at 4/10/20 workers): **36/36 passed** (`Interrupted`, `WriteZero`, `BrokenPipe`, exact prefix written, clean decoder shutdown).
- **Independent adversarial code review**: **PASS** across bit-buffer headroom proofs, refill idempotency, `inp.len() < 31` tail boundary, `dynamic_header_opt` 8-byte zero-clear induction, table packing/bounds, `(lp, cp)` truncation paths, `try_reserve` parity, and scope isolation.

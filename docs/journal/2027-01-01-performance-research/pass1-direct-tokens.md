# Direct-length Pass-1 DEFLATE token decoding (`p1i`), on 0.1.9

**2 January 2027 · Candidate `7f5e83e3` on `p1-direct-tokens`, independently reviewed (code PASS), registered for the i9 in [`2027-01-02-i9-qual-0.1.10/registration.md`](../2027-01-02-i9-qual-0.1.10/registration.md).** Nothing below this line is from the i9. [Harness, raw paired rows, and every screen](../../../research/pass1_tokens/README.md).

## What it does

In `0.1.9`, parallel workers spend 48–65% of exposed wall time in Pass 1 (`src/decode/tokens.rs`). Each symbol decoded in the fast loop performs a table lookup, tests for literal vs match, looks up `LEN_BASE` and `LEN_EXTRA` on matches, pushes into `Vec<u8>` / `Vec<Cmd>` with per-token capacity checks, and on ordinary Cargo builds (`g`, without cross-crate LTO) keeps those helper paths out of line.

`p1i` (`7f5e83e3`) changes only `src/decode/tokens.rs` and removes 22 unused lines in `src/decode/tables.rs` (zero `unsafe`; `replay.rs`, `direct.rs`, `lead.rs`, `stream.rs`, and `fresh.rs` are untouched):

1. **Direct-length `u32` literal/length table (`build_tok_lit`)**: packs symbol kind, bit count / extra-bit count, and literal byte or base length directly into each entry so matches decode with zero dependent `LEN_BASE`/`LEN_EXTRA` lookups.
2. **Slice-based fast loop (`body_fast`) with sub-2 KiB chunks (`1536` literals / `384` commands)**: pre-sizes `lits`/`cmds` outside the inner loop, advances mutable slices without per-token `Vec::push` checks, and commits lengths once per chunk/block. Keeping chunks under 2048 bytes eliminates glibc's `rep stosb` `memset` penalty that appeared with 4 KiB chunks.
3. **Packed match metadata (`lm3`, `dst_m1`) and 8-byte zero-clear in `dynamic_header_opt`**: removes redundant per-match arithmetic and speeds dynamic block header decoding across `wd-256`'s 7,632 blocks.

## Counted work (`wd-256`, 4T `stream`, Callgrind)

- Crate's own build (`d`): `2,713.8M -> 2,431.3M Ir` (**−282.5M Ir**, −10.4% total, **−15.2%** in Pass 1; `__memset` eliminated from the top 15 functions).
- Ordinary Cargo program (`g`): `3,145.5M -> 2,721.8M Ir` (**−423.7M Ir**, −13.5% total; `body_fast` `2,066M -> 1,578.3M Ir`, **−23.6%**).

## Cloud VM screens (4-vCPU host; not i9 figures)

All timings are paired in randomized order with embedded A/A controls (`dup`) across `d`, `j` (JCC32 branch-alignment control), and `g` (ordinary Cargo build):

- **4T screen (`screen_p1_i_j.jsonl.gz`, 6 rounds, 4 corpora, n=144)**: `p1i / v019` = **0.9292 [0.9093, 0.9495]** wall, **0.9254 [0.9081, 0.9430]** CPU, `0.9998` peak RSS (`dup = 1.0085`). By build: `d = 0.9140`, `g = 0.8963`, `j = 0.9794`. By corpus: `wd-256 = 0.9452`, `silesia = 0.9145`, `web-google = 0.9591`, `runs40 = 0.8992`.
- **1–20T worker & replay composability matrix (`matrix_workers.jsonl.gz`, 3 rounds, `wd-256` & `silesia`, `d`/`j`/`g`)**:
  - `2..20T` incremental `p1i / v019` (n=180): **0.9399 [0.9256, 0.9544]** wall, **0.9296 [0.9157, 0.9436]** CPU, `1.0002` peak RSS (`dup / v018 = 1.0073`).
  - By build (`2..20T`, n=60): `d = 0.9513`, `g = 0.8991`, `j = 0.9707`.
  - Replay composability vs published `0.1.8`: `v019/v018 = 0.9702`, `p1_018/v018 = 0.9596`, `p1i/v018 = 0.9119` (multiplicative interaction `0.963–1.011` across `2–20T`; `1T` `direct.rs` control `0.9954`).
- **Additional corpora at 4T (`matrix_corpora.jsonl.gz`)**: `runs40` `0.8808`, `small-binary` `0.9477`, `wd-256-64k` `0.9796`.
- **Isolated single-thread Pass-1 stage (`d`)**: `silesia` `524.9 -> 452.2 ms` (`0.8615x`), `wd-256` `379.8 -> 365.6 ms` median (`0.9624x`; `0.888x` on quiet rounds).

## Preserved negative and ablated results

Every rejected mechanism is kept in `research/pass1_tokens/results.md` and the gzipped JSONL logs:

- **Compound `lit+lit` / `lit+len` Pass-1 tables (`p1c`, `p1d`, `p1j`)**: `p1c` added +138M/+189M table-build `Ir` across `wd-256`'s 7,632 tiny blocks and regressed `runs40` (`1.0259`); `p1d` fixed persistent `(lp, cp)` but still lagged `p1e`/`p1i` (`0.9621`, `runs40` `1.0057`); pure `lit+lit` 3-entry `p1j` helped `wd-256 g` but regressed `runs40` (`1.0001`), `j` (`1.0145`), and trailed `p1i` on `d` (`0.9672` vs `0.9140`) and `silesia` (`0.9599` vs `0.9145`).
- **4 KiB chunk resize with per-block truncate (`p1b`) and 4096/1024 chunks (`p1e`)**: triggered glibc `rep stosb` zeroing (115.4M `Ir` in `p1b`, 63.4M `Ir` in `p1e`); shrinking chunks to `1536/384` in `p1i` eliminated it. Larger `16384/4096` chunks (`p1i2`, `0.9370`) were slower than `p1i` (`0.9292`).
- **3 KiB stack copy buffer (`p1f`, `0.9547`)**: extra `extend_from_slice` hurt `d`/`j`.
- **`len <= 32` fast ring copy (`p1g`, `0.9572`)**: 20.5% `len > 32` frequency on `wd-256` caused branch mispredicts (`wd-256` regressed to `0.9866`, `web-google` to `1.0131`).
- **4-literal unroll (`p1h`, `0.9565`)**: tied or slightly slower than 3-literal unroll on `d`/`j`.
- **Census-killed before coding**: `u8` zero-marker ring switch (only 0.7% zero-marker bytes on `wd-256`); widening `DB` beyond 8 bits (only 0.354% of matches exceed 8 bits).

## Guards and review (`7f5e83e3`)

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`: clean.
- `cargo test --locked`: 79/79 passed; `cargo test --profile checked --locked`: 79/79 passed.
- Byte-for-byte SHA-256 parity across all 6 corpora × `d`/`j`/`g` × `stream`/`fresh` against `0.1.9` and `0.1.8`.
- `research/match_replay/damage3.py` (2,000 damaged inputs at 2T & 4T vs `0.1.9`): 0/2000 status/message diffs, 0/2000 non-nested outputs.
- `research/match_replay/limits.py` (`RLIMIT_AS` 60–1500 MiB): 100% parity with `0.1.9`.
- `research/decode_budget/writers.rs` (4/10/20T × `wd-256`/`silesia`): 36/36 passed.
- Independent adversarial code review: **PASS**.

## Exact-head handoff

`p1-direct-tokens` pins candidate code at `7f5e83e3a790f03531cc36d82513d2f560a4b524` (`src` tree `c35b953c928e7d4b7fe976d4014dac49dfb23e8b`) and registers `bench-i9-qual-0-1-10` against published `0.1.9` (with published `0.1.8` and `p1_018` in the same mirrored blocks for replay composability) in [`docs/journal/2027-01-02-i9-qual-0.1.10/registration.md`](../2027-01-02-i9-qual-0.1.10/registration.md).

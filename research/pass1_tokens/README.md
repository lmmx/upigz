# Pass-1 DEFLATE token decoding (direct-length tables and slice-based fast loop)

This directory holds the reproducible screening harness, raw paired timing datasets, negative-result records, and guard receipts for the `p1-direct-tokens` investigation toward crossing 12 GB/s on standard Wikidata (`wd-256`, 268.4 MB decoded).

## Pinned sources

| arm | source | pinned SHA / digest |
|---|---|---|
| `v019` (primary base) | published `upigz 0.1.9` (`crates.io`) | commit `05d03b44266b00f9ff3cc443a0b7b879f811a856`, crate SHA-256 `7c2d120fe761a190aa54ffffb86516c267434ddf172b4bf163ab86268b0be1ce` |
| `v018` (replay control) | published `upigz 0.1.8` (`crates.io`) | commit `771b949255c78062b9922a73ab70ab5a2f4e5115`, crate SHA-256 `9c9cbf9a81ad4578015e7ad456f9527aa665a775c60b1cf68b3e3ac2d156bf27` |
| `p1i` (candidate) | `p1-direct-tokens` commit `7f5e83e3a790f03531cc36d82513d2f560a4b524` | `src` tree `c35b953c928e7d4b7fe976d4014dac49dfb23e8b`, `src/decode/tokens.rs` SHA-256 `56685acbeea450e3109106742b8ee365e5ba39661927ce4124dbe3a60b7fd5fd`, `src/decode/tables.rs` SHA-256 `4e27e4021be3fa4831b3f0d8cff8fe471bb2922f4f3812ae6490357b985e527c` |
| `p1_018` (composability arm) | published `0.1.8` with candidate's `tokens.rs` and `tables.rs` | separates Pass-1 gain from `0.1.9`'s replay change (`replay.rs`) |

Scope untouched in `7f5e83e3`: `src/decode/replay.rs`, `src/decode/direct.rs`, `src/decode/lead.rs`, `src/stream.rs`, `src/fresh.rs`. Zero `unsafe`.

## Files

- [`results.md`](results.md): full census, Callgrind instruction counts, all ablated/negative prototypes (`p1a`–`p1h`, `p1i2`, `p1j`, `u8` ring, wider `DB`), 1–20 worker composability matrix, 4-corpus screen, isolated single-thread stage timings, and correctness/memory/writer-recovery/review receipts.
- [`screen.py`](screen.py): paired A/B screening runner (seeded random order per cell per round, round 0 warmup, geometric mean wall & CPU ratios with 95% Student-t CI and median peak RSS).
- Raw paired timing rows (all from the 4-vCPU cloud research VM; never quoted as i9 figures):
  - `screen_p1_a_e.jsonl.gz`: 1,008 rows (`p1a`, `p1b`, `p1c`, `p1d`, `p1e`, `dup` vs `v019`; 6 rounds × 4 corpora × 2 contracts × 3 builds at 4T).
  - `screen_p1_e_h.jsonl.gz`: 1,152 rows (`p1e`, `p1f`, `p1g`, `p1h`, `dup` vs `v019`; 8 rounds × 4 corpora × 2 contracts × 3 builds at 4T).
  - `screen_p1_i_j.jsonl.gz`: 864 rows (`p1e`, `p1i`, `p1i2`, `p1j`, `dup` vs `v019`; 6 rounds × 4 corpora × 2 contracts × 3 builds at 4T).
  - `matrix_workers.jsonl.gz`: 1,080 rows (`v018`, `v019`, `p1_018`, `p1i`, `dup` (copy of `v018`); 3 rounds × 2 corpora × 2 contracts × 6 worker counts `1/2/4/10/16/20` × 3 builds `d/j/g`).
  - `matrix_corpora.jsonl.gz`: 240 rows (`v018`, `v019`, `p1_018`, `p1i`, `dup` (copy of `v018`); 2 rounds × 4 corpora (`runs40`, `small-binary`, `wd-256-64k`, `web-google`) × 2 contracts × 3 builds at 4T).

## Builds screened

- `d`: crate release profile (`RUSTFLAGS="-C target-cpu=x86-64-v3"`, fat LTO, `codegen-units=1`).
- `j`: same as `d` plus `-C link-arg=-Wl,--x86-used-note=no` / `-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp` (JCC32 branch-alignment control).
- `g`: ordinary downstream Cargo consumer (`bench/qual_0_1_7/consumer/Cargo.toml`, empty `RUSTFLAGS`, default release profile, no LTO, generic x86-64).

## Verification commands

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
cargo test --locked
cargo test --profile checked --locked
python3 research/match_replay/damage3.py <work> <v019-d> <p1i-d>
python3 research/match_replay/limits.py <work> <v019> <p1i>
```

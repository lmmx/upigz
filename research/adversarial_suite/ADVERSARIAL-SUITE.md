# Adversarial Differential & Counterexample Suite (`research/adversarial_suite/`)

Standalone, pure-Rust adversarial test suite (zero dependency on `csrc/isal_shim.c`) for verifying `upigz` and Wave 2 candidate decoders against deterministic RFC 1951 / RFC 1952 corner cases and malformed inputs.

## Control Modules Under Test (Unmodified)

Byte-for-byte verbatim copies of `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`:

| File | SHA-256 |
|---|---|
| `src/control/fast.rs` | `b981e8cf5b31b9b7378cc8e0b43796861d30f4e740e22bec6c25bcfb5da4b0e7` |
| `src/control/par.rs` | `d1638eb43f296af9a38e8ff3caa62c060dee1adb0630255000af6bc9d23c9ede` |
| `src/control/spec.rs` | `2b54fd7c4fbb84bb00c1e4269b23c79069703b5e7d739a32930149eb9c5d543d` |

## Reproducibility

```bash
CARGO_TARGET_DIR=/home/antigravity/wt/w1-audit-control/target \
  cargo run --release --manifest-path research/adversarial_suite/Cargo.toml -- run
```

Full machine-readable output is committed at `research/adversarial_suite/data_results.tsv`. Wave 2 candidates can implement the `DeflateBackend` trait in `src/suite.rs` and run against the exact same deterministic bitwriter vectors.

## Summary Results (Safe Control Build)

`SUMMARY total=545 pass=535 fail=0 panic=1 known_gap=9`

| Category | Checks | PASS | FAIL | PANIC | KNOWN_GAP | Notes |
|---|---:|---:|---:|---:|---:|---|
| `stored` (BTYPE=0: len=0, 1, 65535, odd alignment bits 0..7, NLEN mismatch) | 56 | 56 | 0 | 0 | 0 | All alignments + NLEN mismatch handled cleanly |
| `fixed` (BTYPE=1: empty EOB, mixed literals/overlaps) | 9 | 9 | 0 | 0 | 0 | Byte-exact vs `miniz_oxide` oracle |
| `dynamic` (BTYPE=2: single-sym incomplete, empty dist tree, 15-bit subtables, RLE 16/17/18, invalid rep16@0, rep18 overflow, HLIT=287) | 40 | 39 | 0 | **1** | 0 | **NEW BUG**: `dyn_single_dist_incomplete/fast_decode` panics (`unchecked` overflows heap!) |
| `mixed_blocks` (`stored → stored(0) → fixed → dynamic → stored`) | 5 | 5 | 0 | 0 | 0 | Byte-exact |
| `overlap_boundary` (`dist=1..12`, `len=3..258` crossing marker boundary + lit-to-marker cross) | 328 | 328 | 0 | 0 | 0 | All `fast::run::<u16>+resolve` and `spec::run+resolve` exact |
| `short_history` (`0..32767` B before block start; valid max-dist + OOB `hist+1`) | 30 | 30 | 0 | 0 | 0 | Valid refs exact; `hist+1` caught at resolve time |
| `short_chunk` (`par::decompress` with `0, 1, 100, 32767` B output) | 4 | 0 | 0 | 0 | **4** | **F4 confirmed**: `"first chunk shorter than a window: not handled yet"` |
| `multi_member` (concatenated gzip: 2-byte leading `"[\n"`, empty leading member) | 2 | 0 | 0 | 0 | **2** | **F4 confirmed**: stops after member 1 |
| `crc_isize` (> 4 GiB `u32` wraparound arithmetic, `Hasher::combine`, flipped CRC/ISIZE) | 4 | 4 | 0 | 0 | 0 | Note: `zcat` `want_len + (1<<17)` truncates >4 GiB ISIZE |
| `truncation` (gzip header 0..9, DEFLATE body 12 cut offsets, trailer missing 1..8 B) | 45 | 45 | 0 | 0 | 0 | Raw decoders return `Err("input overrun")` cleanly (CLI panics on unwrap) |
| `malformed` (BTYPE=3, over-subscribed precode/litlen/dist, `dist > hist`, missing EOB, trailing garbage, bad magic/CM, corrupt FHCRC) | 20 | 18 | 0 | 0 | **2** | Speculative `u16` defers `dist > hist` to resolution by design |
| `gzip_headers` (`FEXTRA + FNAME + FCOMMENT + FHCRC` valid) | 1 | 1 | 0 | 0 | 0 | Checked parser handles all 4 flags (see CLI gap below) |
| `finder_fp` (Kraft-complete dynamic header planted inside stored block payload) | 2 | 1 | 0 | 0 | **1** | **F4 confirmed**: `find_block` hits fake header; `par::decompress` fails with `Err("stored length mismatch")` |
| **Total** | **545** | **535** | **0** | **1** | **9** | |

## Every Non-PASS Entry (Exact Output)

```text
id                                      category     target                      outcome    detail
dyn_single_dist_incomplete/fast_decode  dynamic      fast::decode                PANIC      panicked on valid stream
short_chunk_par_0                       short_chunk  par::decompress             KNOWN_GAP  F4 gap confirmed: Err("first chunk shorter than a window: not handled yet")
short_chunk_par_1                       short_chunk  par::decompress             KNOWN_GAP  F4 gap confirmed: Err("first chunk shorter than a window: not handled yet")
short_chunk_par_100                     short_chunk  par::decompress             KNOWN_GAP  F4 gap confirmed: Err("first chunk shorter than a window: not handled yet")
short_chunk_par_32767                   short_chunk  par::decompress             KNOWN_GAP  F4 gap confirmed: Err("first chunk shorter than a window: not handled yet")
concat_2byte_leading_member/fast_u8     multi_member control single-member model F4 gap     stopped after member 1 (2 B vs 48002 B total)
concat_empty_plus_member/fast_u8        multi_member control single-member model F4 gap     stopped after empty member 1 (0 B vs 48000 B)
malformed_dist_gt_hist_u8/fast_u16      malformed    fast::run::<u16>            KNOWN_GAP  unexpectedly accepted (3 B out); expected: distance too far back
malformed_dist_gt_hist_u8/spec          malformed    spec::Spec::run             KNOWN_GAP  unexpectedly accepted (3 B out); expected: distance too far back
finder_false_positive_par_recover       finder_fp    par::decompress             KNOWN_GAP  F4 gap confirmed: Err("stored length mismatch")
```

## NEW Control Bug Found: `fast::decode` Buffer Overflow when `limit <= OUT_MARGIN (322)`

In `src/fast.rs:873` and `src/fast.rs:904`:

```rust
let out_end = limit.saturating_sub(OUT_MARGIN); // OUT_MARGIN = 258 + 64 = 322
// ...
if pos > in_end || o > out_end {
    break false;
}
```

When `limit <= 322` (e.g., `dyn_single_dist_incomplete`, where `limit = 4`, `out.len() = 4 + SLACK = 20`):
- `out_end` saturates to `0`.
- At iteration 0, `o = 0`, so `o > out_end` (`0 > 0`) is **`false`**.
- The fast loop **executes anyway** on a 20-byte slice and attempts an unrolled 40-byte `w5!` match write!
- **Safe build**: panics at `src/fast.rs:369:9`: `range end index 25 out of range for slice of length 20`.
- **`unchecked` build (confirmed by Valgrind Memcheck)**: **silent heap buffer overflow**:
  ```text
  ==47215== Invalid write of size 8
  dyn_single_dist_incomplete/fast_decode  dynamic  fast::decode  PASS  byte-exact (4 B)
  ==47215== ERROR SUMMARY: 2 errors from 1 contexts (suppressed: 0 from 0)
  ```
- **Fix for Wave 2 candidates**: guard entry with `if limit <= OUT_MARGIN || pos > in_end || o >= out_end` (or `o + OUT_MARGIN > limit`).

## Prebuilt `upigz` Control Binary (`7e092a6`) CLI F4 Checks

Probed read-only on `/home/antigravity/lmmx/upigz/target/release/upigz`:

| Case | `upigz zcat` | Comparison | Finding |
|---|---|---|---|
| Concatenated gzip with 2-byte leading `"[\n"` (`-P1`) | `rc=101` (`CRC-32 mismatch`) | — | Reads `want_crc` from member 2's trailer while decoding only member 1 |
| Concatenated gzip with 2-byte leading `"[\n"` (`-P2`) | `rc=101` (`chunk shorter than a window`) | — | F4: short chunk rejected |
| Single-member `< 32 KiB` (`-P2`) | `rc=101` (`chunk shorter than a window`) | — | F4: short chunk rejected |
| **Corrupted `FHCRC` flag (`FLG & 2`)** | **`rc=0` (silent accept, 500 B out!)** | `igzip`: `rc=1` | **NEW F4 gap**: `src/main.rs:45-47` (`gz_body`) skips 2 `FHCRC` bytes without checking CRC-16 |
| Flipped trailer CRC-32 (`-P1`) | `rc=101` (panic) | — | Detects corruption, lacks clean exit code 1 |
| Truncated at 50% (`-P1`) | `rc=101` (`input overrun` panic) | `igzip`: `rc=1`; `rapidgzip -P1`: **`rc=0`** | Upigz catches truncation (via panic); rapidgzip 0.16.2 silently exits 0 |
| 2-byte truncated header `1f 8b` (`-P1`) | `rc=101` (`not gzip at 0`) | — | `gz_body` panics on missing bytes / unchecked slice indexing |

## Notes on Subtle Existing Behavior

- `fast::run::<u16>` and `spec::Spec::run` defer `distance > history` checks to window resolution by design, because slots `0..WINDOW` are seeded with unknown-history markers. Any Wave 2 decoder must reject absent-history marker references at resolution time (verified by `short_hist_oob_*`).
- `fast::dynamic_header` (`src/fast.rs:696`) does not check `hlit > 286 || hdist > 30`, unlike `dynamic_header_strict` (`src/fast.rs:778`).

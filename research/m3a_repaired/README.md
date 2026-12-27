# M3a, repaired

M3a (`research/integration_candidate`) passed its i9 qualification on 27 December 2026 and was not adopted,
because of faults that have nothing to do with its speed. This crate is M3a with those faults mended. The
qualified crate is untouched and is the control. There is no `unsafe` code here.

**Not measured on the i9.** Every figure below is from a shared cloud VM with 4 CPUs, and is indicative.

## The repairs

Each can be turned off (`Repairs`), so that each can be tested and timed alone. With all three off
(`Repairs::NONE`) the decoder finds the same chunks as M3a, and accepts what M3a accepts.

| repair | what M3a does | what this does |
|---|---|---|
| `strict_codes` | accepts incomplete Huffman codes that gzip and zlib refuse, when the CRC fits | zlib's rule: a code may be incomplete only if it is a single code of one bit, or has no distances at all. It is checked only when a table turns out incomplete |
| `member_horizon` | searches the whole rest of the file for every member, so many small members take quadratic time | searches only as far as the member is likely to reach, and further only if it does |
| `stored_after` | looks for dynamic blocks only, so it finds no chunks in stored data | after 64 KiB without a dynamic block, looks for a stored one |

Two more are not switches, since nobody would want them off:

- **A file cut short in the wrong place** made M3a panic in fresh output and wait for ever in the stream. The
  fast loop refills up to twice a turn and left room for one. Found here by fuzzing.
- **A sink that panics, or a scratch used again with fewer threads,** made M3a's stream wait for ever.

## Exactness

- Eleven corpora, fresh and streaming, at 1, 2, 3, 4, 10 and 20 threads in 256 KiB and 1 MiB chunks: 528
  decodes (half are M3a's), each with the length and CRC-32 of `gzip -dc`.
- 6,000 files with made-up Huffman codes of 17 kinds, their CRCs right: the same answer as zlib on all.
- Damaged files with the CRC and ISIZE checks turned off, so that nothing hides behind them, against zlib:
  about 13,000 files and 120,000 decodes, no difference, panic or hang.
- `tests/parity.rs` holds all of this in small, against `miniz_oxide`, with a test for each repair.

**An ordinary file is decoded as M3a decodes it.** On wd-64, wd-256, `binary`, `source`, `heldout-docs`,
`heldout-elf-l9` and the two larger tars, the chunks found, kept and re-decoded are M3a's. Instructions over
M3a's, both modes, 4 threads:

| | 256 KiB | 1 MiB |
|---|---|---|
| wd-64 | 0.997 to 0.998 | 0.997 |
| binary | 0.997 to 0.999 | 0.998 to 0.999 |
| heldout-docs | 0.986 to 0.990 | 0.999 to 1.002 |
| source | 1.015 to 1.017 | 0.988 to 0.990 |

## What the repairs are worth

| 4 threads | M3a | repaired |
|---|---:|---:|
| BGZF, 1,027 members, 10.8 MB, streaming | 71 s | 0.11 s |
| the same, fresh | 72 s | 0.12 to 0.14 s |
| `stored-6`, 1 MiB chunks, time against M3a | 1 | 0.09 to 0.10 |
| `mixed-6` | 1 | 0.19 to 0.36 |
| `inter-96` | 1 | 0.22 to 0.42 |

**Why 64 KiB.** The longest search that M3a's finder needs before it hits a dynamic block is 28 KiB on
Wikidata, 46 on `binary`, 52 on `source` and 87 on `heldout-docs`. So the fallback does not start on Wikidata
or `binary` at all, and starts on 2 of 64 chunks of `heldout-docs`. W6 used 16 KiB, and searched every file for
members too, and its fresh output was 7 to 15% slower on `binary` and `heldout-docs`.

## 256 KiB or 1 MiB chunks

Time in 256 KiB chunks over time in 1 MiB, this crate, medians of 5 to 15 interleaved rounds. The spread of
a cell is about 5%, and more under 10 ms.

| | streaming, 4 threads | streaming, 20 | fresh, 4 | fresh, 20 |
|---|---:|---:|---:|---:|
| Wikidata, 4 MiB decoded | 0.63 | 0.69 | 0.63 | 0.67 |
| Wikidata, 16 MiB | 0.72 | 0.73 | 0.81 | 0.87 |
| Wikidata, 64 MiB | 0.95 | 1.06 | 0.93 | 1.10 |
| Wikidata, 256 MiB | 1.04 | 1.11 | 1.05 | 1.08 |
| Wikidata, 768 MiB | 1.07 | 1.13 | 1.18 | 1.16 |
| source | 1.40 | 1.60 | 1.40 | 1.47 |
| binary | 1.10 | 0.96 | 1.00 | 1.15 |
| heldout-docs | 1.25 | 1.25 | 1.12 | 1.20 |

- **Four CPUs can't show the i9's gain.** There M3a streamed Wikidata 30 to 41% faster in 256 KiB chunks at 10
  and 20 threads, and level at 4 (docs/journal/2026-12-27-i9-w6-result.md).
- **It is not free on other files.** `heldout-docs` is 20 to 37% slower here, streaming. The i9 has never run it.
- **It saves memory.** Peak, streaming: wd-256 130 to 97 MB at 4 threads and 282 to 143 at 20; wd-64 61 to 39
  and 112 to 81. Fresh output is unchanged within 10%, but `heldout-docs` at 20 threads, 97 to 112.

## Limits

- **A large first member followed by many tiny ones** still costs one slow search of the whole file.
- **Members are decoded one after another.** A file of many small members gets no gain from more threads.
- **A member that holds gzip files uncompressed** can look shorter than it is. That costs a few ms once (15 to 22
  ms on a 16 MB file), never a wrong answer.
- **A hopeless chunk start in stored data** costs a re-decode. `inter-96` in 1 MiB chunks has one or two.
- `integration_candidate`'s `stream_io.rs`, which reads its input as it goes, is not repaired.

## Running it

    cargo test --release                              # about a minute
    M3A_CASES=1000 M3A_SEED=7 cargo test --release random_input

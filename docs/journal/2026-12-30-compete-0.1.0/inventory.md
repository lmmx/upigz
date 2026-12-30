# Gzip decoders in December 2026: what each one is, and what it does with a damaged file

**30 December 2026.** This is the inventory for the [one-off comparison](README.md) of the published
upigz 0.1.0 crate. Everything below was read from source or tested here. No speed is taken from
another project's page. Pins are in [pins.json](../../../bench/compete/pins.json), builds in
[build.sh](../../../bench/compete/build.sh).

The question for every candidate was the same: given one ordinary gzip member, with no index and no
help from whoever compressed it, what does it do?

## Measured

| Decoder | Pin | One ordinary member | CRC-32 and length | Contracts |
|---|---|---|---|---|
| **upigz** | 0.1.0, the published crate | parallel | always | CLI, fresh, streaming |
| **rapidgzip** (C++) | 0.17.0, 18 December | parallel | length always, CRC-32 only with `--verify` | CLI, fresh, streaming |
| **rapidgzip-rust** (COMBINE-lab) | 0.3.2 | parallel; `-P` is a maximum, and it may choose its serial path | always | CLI, fresh, streaming |
| **gzippy** | 1.1.2, 20 December | parallel | always | CLI, fresh, streaming |
| **gzfast** | 0.4.0 | serial, whatever `-t` says; parallel only with `--marker-path`, which it calls experimental | always | CLI, both ways |
| **riptide** | `e2e38d5`, no releases | parallel, whole output in memory | always | CLI |
| **libdeflate** | 1.27 | serial | always | CLI, fresh |
| **ISA-L** (`igzip`) | 2.32.1 | serial; `-T` threads compression only | always | CLI, fresh, streaming |
| **zlib-ng** | 2.3.3 | serial | always | fresh, streaming |
| **zlib-rs** | 0.6.10 | serial | always | fresh, streaming |
| **zune-inflate** | 0.2.56 | serial | always in `decode_gzip` | fresh |
| **GNU gzip** | 1.15 | serial | always | CLI |
| **pigz** | 2.8 | serial inflate; helper threads read, write and check | always | CLI |
| **lean-zip** | `0ec8752` | serial, with Lean proofs of its decoder | always | CLI, through our own caller |
| **rust-djinn** | `5cf5830`, `example/gzip` | serial, with proofs from its specification | always | CLI, fresh |

- **zlib-ng, zlib-rs and zune-inflate have no command line,** so they have no CLI row. zlib-ng's
  `minigzip` is a test program.
- **zune-inflate has a streaming decoder, but for raw DEFLATE.** It checks no CRC-32, so it isn't in
  the verified streaming table.
- **libdeflate 1.27 is only for this comparison.** The release history stays on 1.25.
- **lean-zip is pinned to master.** Its release tags hold an older binding to zlib, not the verified
  decoder. It ships no command, so [ours](../../../bench/compete/lean/Main.lean) is a dozen lines
  that raise its output limit and change nothing else.
- **rust-djinn was built with its evidence gate off.** Its macro refuses to compile when the committed
  proof report is older than its current tool, and that is the state of the commit. The code is
  unchanged. We didn't re-run its proofs, so we report its speed and not its proof status.
- **rust-djinn can't decode the 1.34 GB file.** Its proofs fix the output limit at 1 GiB.

## Not measured, and why

| Project | Why |
|---|---|
| pugz, pugz-rs | Parallel on one member, but only for text within a restricted range of bytes. Neither takes arbitrary gzip |
| pgunzip, `ptgzip` | Parallel only on files that its own compressor marked with chunk sizes |
| crabz, gzp, htslib's `bgzip` | Parallel only on BGZF or their own multi-member files |
| klauspost/pgzip | Parallel compression. Its reader inflates serially |
| indexed_deflate, indexed_gzip, zran | Need an index from an earlier serial pass |
| pigzpp | A compressor. It inflates one member serially with zlib-ng or ISA-L, both measured here |
| rapidgzip-rs, python-isal, libdeflater, flate2 | Bindings to decoders measured here |
| lib-rapidgzip (Java) | A port of rapidgzip. It would measure the JVM's start-up and memory as much as the decoder |
| smrdotgg/bgzip | A new serial decoder in the Blood language, which puts itself at 91–95% of libdeflate. Its binaries and its compiler come only from GitHub releases, which this host couldn't reach. **A gap** |
| miniz_oxide, fdeflate | Serial Rust decoders. Six serial libraries are measured. **A gap** |

The search covered GitHub repositories, crates.io and PyPI. A private or unindexed decoder would be
missed.

## Exactness

Every arm decoded all three files at 1, 2, 4, 10 and 20 requested workers, where it takes a worker
count, and every output matched the reference's SHA-256: 304 of 304. One arm needed a second try.
lean-zip was killed on the 1.34 GB file while other work shared the VM's 16 GB. Alone, it was exact,
with a peak of 12.3 GB in the timed runs.

## Damaged input

[conform.py](../../../bench/compete/conform.py) makes 24 files from the first 32 MiB of wd-256:
truncations, bit flips, wrong trailers, wrong headers and valid but unusual files. A decoder over
3 GiB resident was stopped.

**No arm in the verified tables returned success for a wrong CRC-32, a wrong length, a flipped bit
or a truncated DEFLATE stream.** That is the condition for sharing a table. The differences are at
the edges:

| Case | What happened |
|---|---|
| Truncated file | **gzippy 1.1.2 doesn't fail cleanly.** It goes on decoding past the end and its memory grows until something stops it: more than 6 GB for a 5 MB file. The CLI and both API calls do it, at 1 and 4 workers. It never reported success. A cut at 10% did end in an error, after 1.3 GB ([observations](vm/observations.jsonl)) |
| Wrong CRC-32 or flipped bit, rapidgzip without `--verify` | **Accepted, with wrong bytes.** This is why it has its own table |
| Truncated file, rapidgzip | Refused. Version 0.16.2 exited 0 here ([our note of 22 November](../2026-11-22-truncation.md)), and 0.17.0 has fixed it |
| A 10-byte header and nothing else | rapidgzip exits 0 with no output. Every other arm refuses |
| Empty input, or not gzip at all, through the API | gzippy returns an empty result as success, as it documents. rapidgzip-rust does so for empty input, at 4 workers but not at 1 |
| Zeros after the member (tape padding) | GNU gzip, igzip, pigz, riptide and lean-zip accept it, and so does gzippy at 1 worker (at 4 its memory grows as above). **upigz refuses it**, after writing the right bytes. So do rapidgzip, rapidgzip-rust, libdeflate and gzfast |
| A second member | Every CLI except rust-djinn's reads both. zune-inflate returns only the first, as success |
| Wrong header CRC (`FHCRC`) | upigz, gzip, igzip, pigz, gzfast, gzippy, rapidgzip-rust, zlib-ng and zlib-rs refuse. The rest don't check it |

Streaming decoders write bytes before they reach the checksum, upigz among them. Their output is
good only once they exit with 0.

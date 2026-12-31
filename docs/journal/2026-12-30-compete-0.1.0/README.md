# Where published upigz 0.1.0 stands among gzip decoders

**30 December 2026. The VM comparison is below. The i9 run is done, and [its result](result.md) is the one
to read first.** This is a one-off. The release history and its libdeflate 1.25 baseline are unchanged.

- **The question:** one ordinary gzip member, no index, checksums verified. How does the crate people
  can install today compare with the decoders they could install instead?
- **What the VM can say:** with 4 workers, upigz had the highest throughput on both Wikidata files,
  in every contract. On Silesia it didn't: rapidgzip was as fast or faster in two of the three
  contracts. With 1 worker, it was behind gzippy, ISA-L and libdeflate wherever they ran, and behind
  rapidgzip in all but fresh output on Wikidata.
- **What it can't say:** most of those orders carry no verdict. The VM was too noisy to pass its own
  control in 8 of the 9 cells. That is why the i9 run exists.

[Inventory, exclusions and damaged-input results](inventory.md) ·
[rule posted before the data](https://github.com/lmmx/upigz/pull/2#issuecomment-8222355483) ·
[receipts](vm/) · [harness](../../../bench/compete/)

## Which comparisons were meaningful

| Comparison | Kept? | Why |
|---|---|---|
| CLI, launch to exit | Yes | What a user runs. Every row checks CRC-32 and length |
| Library call returning the whole output | Yes, apart | It pays to allocate and first touch the output, which the CLI doesn't |
| Library call streaming in bounded memory | Yes, apart | libdeflate, zune-inflate (for gzip) and rust-djinn have no such call, so they have no row |
| rapidgzip without `--verify`, its default | Own table | It returned success with wrong bytes on damaged files |
| Serial decoders beside upigz at 4 workers | No verdict | Rows meet at the same requested workers. The best of each is description only |
| pigz with its helper threads | One extra row | The helpers read, write and check. They don't decode |
| gzfast's threads without `--marker-path` | No | It decodes one member serially whatever `-t` says |
| BGZF, multi-member or indexed speed | No | A different problem. The input was made for the decoder |
| Published figures from other projects | No | Other machines, other files |

## Throughput on the VM

Decoded GB/s, geometric means, by requested workers. 4 vCPUs of a Xeon at 2.3 GHz, shared, with
AVX-512. 8 mirrored pairs of rounds, 4 on wd-race. wd-256 and wd-race are Wikidata JSON (268 MB and
1.34 GB decoded). Silesia is the public mixed corpus as one tar (212 MB). Rows are sorted by
their best on wd-256. **Except for wd-256 fresh, read these as throughputs, not as a ranking.**

### CLI, launch to exit

| Decoder | wd-256: 1 | wd-256: 2 | wd-256: 4 | wd-race: 1 | wd-race: 2 | wd-race: 4 | silesia: 1 | silesia: 2 | silesia: 4 | Peak memory, wd-race |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **upigz** | 0.78 | 1.23 | 2.13 | 0.82 | 1.51 | 2.60 | 0.48 | 0.77 | 1.27 | 247 MiB |
| rapidgzip-rust | 0.99 | 0.91 | 1.35 | 1.05 | 1.03 | 1.70 | 0.64 | 0.73 | 1.13 | 177 MiB |
| rapidgzip | 1.01 | 1.19 | 1.31 | 1.06 | 1.45 | 1.55 | 0.72 | 1.03 | 1.48 | 367 MiB |
| gzippy | 1.26 | 1.25 | 1.31 | 1.35 | 1.43 | 1.38 | 0.85 | 0.83 | 1.29 | 24 MiB |
| ISA-L | 1.19 |  |  | 1.22 |  |  | 0.76 |  |  | 4 MiB |
| libdeflate | 1.04 |  |  | 1.10 |  |  | 0.70 |  |  | 1467 MiB |
| riptide | 0.44 | 0.59 | 0.77 | 0.46 | 0.64 | 0.86 | 0.43 | 0.58 | 0.74 | 2858 MiB |
| rust-djinn | 0.59 |  |  |  |  |  | 0.49 |  |  | not run |
| GNU gzip | 0.57 |  |  | 0.66 |  |  | 0.33 |  |  | 2 MiB |
| gzfast | 0.56 |  |  | 0.59 |  |  | 0.34 |  |  | 12 MiB |
| pigz | 0.53 |  |  | 0.57 |  |  | 0.30 |  |  | 2 MiB |
| gzfast `--marker-path` | 0.52 | 0.22 | 0.32 | 0.60 | 0.24 | 0.37 | 0.34 | 0.14 | 0.19 | 259 MiB |
| pigz, default helpers | 0.42 |  |  | 0.43 |  |  | 0.26 |  |  | 2 MiB |
| lean-zip | 0.09 |  |  | 0.09 |  |  | 0.08 |  |  | 11728 MiB |

### Fresh whole output

| Decoder | wd-256: 1 | wd-256: 2 | wd-256: 4 | wd-race: 1 | wd-race: 2 | wd-race: 4 | silesia: 1 | silesia: 2 | silesia: 4 | Peak memory, wd-race |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **upigz** | 0.80 | 1.31 | 1.88 | 0.82 | 1.53 | 2.33 | 0.50 | 0.90 | 1.38 | 1528 MiB |
| libdeflate | 1.16 |  |  | 1.11 |  |  | 0.81 |  |  | 1467 MiB |
| rapidgzip-rust | 0.81 | 0.90 | 1.15 | 0.85 | 1.04 | 1.39 | 0.56 | 0.71 | 0.98 | 1625 MiB |
| rapidgzip | 0.79 | 1.09 | 1.13 | 0.77 | 1.24 | 1.37 | 0.59 | 0.89 | 1.23 | 1799 MiB |
| gzippy | 0.96 | 0.92 | 0.96 | 1.04 | 1.06 | 1.03 | 0.67 | 0.67 | 1.02 | 1474 MiB |
| ISA-L | 0.91 |  |  | 1.00 |  |  | 0.70 |  |  | 1468 MiB |
| zlib-rs | 0.80 |  |  | 0.86 |  |  | 0.56 |  |  | 1468 MiB |
| zlib-ng | 0.78 |  |  | 0.81 |  |  | 0.52 |  |  | 1467 MiB |
| rust-djinn | 0.61 |  |  |  |  |  | 0.52 |  |  | not run |
| zune-inflate | 0.52 |  |  | 0.55 |  |  | 0.40 |  |  | 1468 MiB |

### Bounded streaming

| Decoder | wd-256: 1 | wd-256: 2 | wd-256: 4 | wd-race: 1 | wd-race: 2 | wd-race: 4 | silesia: 1 | silesia: 2 | silesia: 4 | Peak memory, wd-race |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **upigz** | 0.81 | 1.37 | 2.39 | 0.87 | 1.47 | 2.96 | 0.50 | 0.85 | 1.55 | 239 MiB |
| rapidgzip-rust | 1.00 | 0.91 | 1.42 | 1.04 | 1.07 | 1.75 | 0.64 | 0.75 | 1.12 | 363 MiB |
| rapidgzip | 0.99 | 1.23 | 1.33 | 1.08 | 1.44 | 1.61 | 0.71 | 1.03 | 1.57 | 556 MiB |
| gzippy | 1.29 | 1.33 | 1.33 | 1.33 | 1.39 | 1.37 | 0.85 | 0.87 | 1.33 | 194 MiB |
| ISA-L | 1.28 |  |  | 1.36 |  |  | 0.88 |  |  | 188 MiB |
| zlib-rs | 0.98 |  |  | 1.09 |  |  | 0.65 |  |  | 188 MiB |
| zlib-ng | 0.95 |  |  | 1.05 |  |  | 0.60 |  |  | 188 MiB |

- **gzippy at 2 and 4 workers on Wikidata is serial by its own choice.** Its cost model expected no
  gain, and it used one CPU. From 6 workers on the same files it used several
  ([observations](vm/observations.jsonl)).
- **One upigz worker used 1.13 to 1.21 CPUs in the fresh contract,** because the calling thread copies
  output while the worker decodes. Its one-worker rivals there used one. riptide used 1.9 at `-P 1`. So
  a one-worker row isn't quite a comparison of kernels.
- **Peak memory includes the input** in the two library contracts, where it is held in memory.
- [report.json](vm/report.json) has elapsed time, CPUs used, memory and intervals for every row.

## The controls, and the one cell with verdicts

upigz ran twice in every round at 4 workers. If the two copies differ by more than 5% within the
interval, the cell can't separate decoders that differ by 5%.

| A/A at 4 workers | CLI | Fresh | Streaming |
|---|---:|---:|---:|
| wd-256 | 0.962 [0.890, 1.040] | 0.998 [0.951, 1.047] **holds** | 1.021 [0.931, 1.120] |
| wd-race | 0.990 [0.849, 1.153] | 0.993 [0.873, 1.130] | 0.958 [0.854, 1.074] |
| silesia | 1.036 [0.968, 1.108] | 0.957 [0.908, 1.009] | 1.020 [0.948, 1.099] |

The interval had to lie inside 0.95 to 1.05. One cell passed, wd-256 fresh. Above 1 means upigz was
faster. The intervals are corrected for the 15 comparisons in the cell.

| Rival | Workers | Its time over upigz's | Verdict on upigz |
|---|---:|---:|---|
| rapidgzip | 1 | 1.02 [0.93, 1.12] | unresolved |
| rapidgzip | 2 | 1.20 [1.12, 1.29] | ahead |
| rapidgzip | 4 | 1.66 [1.45, 1.90] | ahead |
| rapidgzip-rust | 1 | 1.00 [0.89, 1.13] | unresolved |
| rapidgzip-rust | 2 | 1.46 [1.27, 1.69] | ahead |
| rapidgzip-rust | 4 | 1.63 [1.45, 1.83] | ahead |
| gzippy | 1 | 0.84 [0.71, 1.00] | behind |
| gzippy | 2 | 1.43 [1.22, 1.66] | ahead |
| gzippy | 4 | 1.96 [1.65, 2.33] | ahead |
| libdeflate | 1 | 0.69 [0.64, 0.76] | behind |
| ISA-L | 1 | 0.88 [0.76, 1.02] | unresolved |
| zlib-ng | 1 | 1.03 [0.95, 1.11] | unresolved |
| zlib-rs | 1 | 1.01 [0.90, 1.14] | unresolved |
| zune-inflate | 1 | 1.55 [1.41, 1.71] | ahead |
| rust-djinn | 1 | 1.33 [1.20, 1.47] | ahead |

At 2 and 4 workers upigz was ahead of each parallel rival, by 1.2 to 2.0 times. At 1 worker it was
behind libdeflate and gzippy, ahead of zune-inflate and rust-djinn, and not separated from the rest.

## What the checksum costs rapidgzip

rapidgzip's time with `--verify` over its time without, in the same rounds:

| rapidgzip on | 1 | 2 | 4 |
|---|---:|---:|---:|
| wd-256 | 0.970 [0.913, 1.032] | 1.032 [0.988, 1.079] | 1.022 [0.964, 1.083] |
| wd-race | 1.036 [0.916, 1.172] | 1.008 [0.981, 1.035] | 1.108 [1.017, 1.208] |
| silesia | 1.002 [0.958, 1.047] | 1.025 [0.960, 1.094] | 1.022 [0.954, 1.096] |

In eight of the nine rows the interval includes no cost at all. On wd-race at 4 workers it was about
11%. (These intervals aren't corrected for the nine rows, and the control for each cell failed.)

## Limits

- **One virtual machine.** Four vCPUs, no 10- or 20-worker point, and other tenants. AVX-512 may
  help ISA-L, zlib-ng and libdeflate here in ways it can't on the i9.
- **Three files, two kinds of data.** Both Wikidata files were chosen because upigz's fixtures are
  Wikidata, and they are where it does best. Silesia is the check on that, and upigz does worse.
- **All `gzip -6`.** Other compressors and levels make other block structures.
- **Warm input, output discarded.** No disk is measured.
- **One build recipe, and it suits upigz.** Everything is built for x86-64-v3. upigz has no run-time
  choice of kernel, so it gains more from that than ISA-L, zlib-ng, libdeflate, rapidgzip and gzippy,
  which have one. Its PyPI wheels aren't built this way and will be slower. They weren't measured.
- **Gaps:** smrdotgg/bgzip, miniz_oxide and fdeflate weren't measured.

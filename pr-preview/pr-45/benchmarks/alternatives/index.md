# Alternatives

Loading the chart…

upigz's **safe default build** beside other gzip decoders on master's latest recorded commit, decoded in the same shuffled rounds on one GitHub Actions runner ([History](<https://lmmx.github.io/upigz/pr-preview/pr-45/benchmarks/history/index.md>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

| decoder | what runs | threading and check |
| --- | --- | --- |
| upigz (reference) | `cargo build --release`: `upigz -p T file` from 0.1.0, `upigz zcat file T 1024` before | bounded output at every thread count from 0.1.0; before, a whole-output buffer at 1 thread (since `#21`) and `T` workers + 1 coordinator above; checks CRC-32 and ISIZE |
| rapidgzip | 0.16.2, from PyPI: `rapidgzip -P T --verify -dc` | chunk-parallel; `--verify` checks CRC of decoded output, but exits `0` on truncated input ([truncation journal](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-11-22-truncation.md>)) |
| igzip | ISA-L's command-line tool: `igzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |
| libdeflate | `libdeflate-gunzip -c` (Ubuntu's `libdeflate-tools`) | single-threaded; checks CRC-32 |
| pigz | `pigz -dc` | single-threaded inflate, with reading, writing and CRC check in helper threads |
| gzip | GNU gzip: `gzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |

- **Single-threaded decoders run at 1 thread only.** At 2 and 4 requested threads, only upigz and rapidgzip are measured.
- **Peak RSS reflects output mode.** From 0.1.0, upigz holds at most `T + 2` chunks of output at every thread count, and the 40 MB compressed input. In records from before it, 1 thread (from PR `#21` onward) allocated a fresh whole-output buffer (\~553 MB RSS on `wd-256`), and 2 and 4 threads held `T + 2` chunks (\~189–261 MB RSS).
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-45/benchmarks/index.md>); rankings and defaults are decided on the physical i9-10900K ([physical i9 qualification status](<https://lmmx.github.io/upigz/pr-preview/pr-45/benchmarks/history/#physical-i9-qualification-status>)).

The latest record: [`7e092a6`](<https://github.com/lmmx/upigz/commit/7e092a6ea42377f0f127aa970f9f35c1b10dabfc>) (2026-11-22).

**bench 1.0.0**, 10 rounds, on AMD EPYC 7763 64-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/45063025782>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 515 | 0.521 | 0.521 | 553.3 | 1 (reference) |
| 1 | rapidgzip | 833 | 0.322 | 0.322 | 81.3 | 0.621 \[0.615, 0.627\] |
| 1 | igzip | 1052 | 0.255 | 0.255 | 24.7 | 0.491 \[0.488, 0.493\] |
| 1 | libdeflate | 814 | 0.330 | 0.330 | 295.7 | 0.634 \[0.630, 0.637\] |
| 1 | pigz | 522 | 0.514 | 0.708 | 24.7 | 0.992 \[0.977, 1.007\] |
| 1 | gzip | 576 | 0.466 | 0.466 | 24.7 | 0.897 \[0.893, 0.902\] |
| 2 | upigz | 778 | 0.345 | 0.644 | 189.4 | 1 (reference) |
| 2 | rapidgzip | 614 | 0.437 | 0.834 | 178.4 | 1.270 \[1.256, 1.283\] |
| 4 | upigz | 879 | 0.305 | 1.036 | 261.4 | 1 (reference) |
| 4 | rapidgzip | 702 | 0.382 | 1.249 | 334.2 | 1.235 \[1.173, 1.300\] |

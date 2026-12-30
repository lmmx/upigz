# CI alternatives

This is a GitHub Actions **CLI end-to-end** comparison. Its time ratios use upigz as the reference. [Release benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-72/benchmarks/index.md>) use libdeflate as the throughput reference.

Loading the chart…

upigz's **safe default build** beside other gzip decoders on master's latest recorded commit, decoded in the same shuffled rounds on one GitHub Actions runner ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-72/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-72/journal/prototype/index.md>); rankings and defaults are decided on the physical i9-10900K ([physical i9 qualification status](<https://lmmx.github.io/upigz/pr-preview/pr-72/journal/experiments/#physical-i9-qualification-status>)).

The latest record: [`6a04bee`](<https://github.com/lmmx/upigz/commit/6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a>) (2026-12-30).

**bench 1.0.0**, 10 rounds, on AMD EPYC 7763 64-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/52836945815>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 938 | 0.286 | 0.286 | 40.7 | 1 (reference) |
| 1 | rapidgzip | 733 | 0.366 | 0.366 | 81.3 | 1.280 \[1.272, 1.288\] |
| 1 | igzip | 978 | 0.274 | 0.274 | 24.6 | 0.958 \[0.949, 0.968\] |
| 1 | libdeflate | 715 | 0.376 | 0.375 | 295.7 | 1.316 \[1.300, 1.331\] |
| 1 | pigz | 482 | 0.557 | 0.813 | 24.6 | 1.944 \[1.885, 2.005\] |
| 1 | gzip | 541 | 0.496 | 0.496 | 24.6 | 1.737 \[1.723, 1.752\] |
| 2 | upigz | 1100 | 0.244 | 0.440 | 62.1 | 1 (reference) |
| 2 | rapidgzip | 539 | 0.498 | 0.942 | 182.5 | 2.036 \[2.017, 2.055\] |
| 4 | upigz | 1377 | 0.195 | 0.621 | 96.4 | 1 (reference) |
| 4 | rapidgzip | 614 | 0.437 | 1.398 | 338.7 | 2.222 \[2.177, 2.268\] |

# CI alternatives

This is a GitHub Actions **CLI end-to-end** comparison. Its time ratios use upigz as the reference. [Release benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-56/benchmarks/index.md>) use libdeflate as the throughput reference.

Loading the chart…

upigz's **safe default build** beside other gzip decoders on master's latest recorded commit, decoded in the same shuffled rounds on one GitHub Actions runner ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-56/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-56/journal/prototype/index.md>); rankings and defaults are decided on the physical i9-10900K ([physical i9 qualification status](<https://lmmx.github.io/upigz/pr-preview/pr-56/journal/experiments/#physical-i9-qualification-status>)).

The latest record: [`51a7492`](<https://github.com/lmmx/upigz/commit/51a749245555a530501068bec645f311b0f9a322>) (2026-12-29).

**bench 1.0.0**, 10 rounds, on AMD EPYC 9V74 80-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/52616320861>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 834 | 0.322 | 0.323 | 50.9 | 1 (reference) |
| 1 | rapidgzip | 1032 | 0.260 | 0.260 | 81.3 | 0.807 \[0.805, 0.810\] |
| 1 | igzip | 1363 | 0.197 | 0.197 | 24.7 | 0.611 \[0.609, 0.613\] |
| 1 | libdeflate | 994 | 0.270 | 0.270 | 295.7 | 0.837 \[0.833, 0.841\] |
| 1 | pigz | 602 | 0.446 | 0.617 | 24.7 | 1.384 \[1.373, 1.396\] |
| 1 | gzip | 663 | 0.405 | 0.404 | 24.7 | 1.257 \[1.250, 1.264\] |
| 2 | upigz | 1506 | 0.178 | 0.331 | 62.0 | 1 (reference) |
| 2 | rapidgzip | 734 | 0.366 | 0.697 | 185.9 | 2.082 \[2.020, 2.146\] |
| 4 | upigz | 1937 | 0.139 | 0.468 | 82.9 | 1 (reference) |
| 4 | rapidgzip | 868 | 0.309 | 1.004 | 321.3 | 2.213 \[2.181, 2.245\] |

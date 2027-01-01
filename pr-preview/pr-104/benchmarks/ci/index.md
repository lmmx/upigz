# CI evidence

GitHub's shared runners time each merged change's command against a few decoders, at up to 4 threads. This is a check on upigz's own changes. For a ranking, see the [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-104/benchmarks/alternatives/index.md>). Its ratios are time over upigz's: above `1×`, the other decoder is slower.

Loading the chart…

upigz's **safe default build** on master's latest recorded commit beside other gzip decoders, decoded in the same shuffled rounds ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-104/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-104/journal/prototype/index.md>); the ranking is the physical i9-10900K's, on [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-104/benchmarks/alternatives/index.md>).

The latest record: [`82faf6d`](<https://github.com/lmmx/upigz/commit/82faf6d60cc887c1d3dec695ffca30dd523f5ca1>) (2026-12-31).

**bench 1.0.0**, 10 rounds, on AMD EPYC 9V74 80-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/53021379708>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 1266 | 0.212 | 0.212 | 40.7 | 1 (reference) |
| 1 | rapidgzip | 1036 | 0.259 | 0.259 | 81.3 | 1.221 \[1.214, 1.228\] |
| 1 | igzip | 1369 | 0.196 | 0.196 | 24.6 | 0.924 \[0.919, 0.928\] |
| 1 | libdeflate | 996 | 0.270 | 0.269 | 295.7 | 1.278 \[1.264, 1.291\] |
| 1 | pigz | 596 | 0.450 | 0.613 | 24.6 | 2.119 \[2.090, 2.149\] |
| 1 | gzip | 665 | 0.404 | 0.403 | 24.6 | 1.902 \[1.890, 1.914\] |
| 2 | upigz | 1753 | 0.153 | 0.285 | 54.3 | 1 (reference) |
| 2 | rapidgzip | 741 | 0.362 | 0.692 | 186.2 | 2.372 \[2.351, 2.393\] |
| 4 | upigz | 2202 | 0.122 | 0.400 | 65.8 | 1 (reference) |
| 4 | rapidgzip | 871 | 0.308 | 0.993 | 330.6 | 2.533 \[2.498, 2.568\] |

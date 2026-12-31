# CI evidence

GitHub's shared runners time each merged change's command against a few decoders, at up to 4 threads. This is a check on upigz's own changes. For a ranking, see the [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-85/benchmarks/alternatives/index.md>). Its ratios are time over upigz's: above `1×`, the other decoder is slower.

Loading the chart…

upigz's **safe default build** on master's latest recorded commit beside other gzip decoders, decoded in the same shuffled rounds ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-85/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-85/journal/prototype/index.md>); the ranking is the physical i9-10900K's, on [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-85/benchmarks/alternatives/index.md>).

The latest record: [`5da1c63`](<https://github.com/lmmx/upigz/commit/5da1c63d41af36b8a8ddac9334f08cb102606c7e>) (2026-12-31).

**bench 1.0.0**, 10 rounds, on AMD EPYC 7763 64-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/52870825131>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 1015 | 0.264 | 0.264 | 40.7 | 1 (reference) |
| 1 | rapidgzip | 831 | 0.323 | 0.323 | 81.3 | 1.225 \[1.216, 1.235\] |
| 1 | igzip | 1054 | 0.255 | 0.254 | 24.6 | 0.965 \[0.961, 0.970\] |
| 1 | libdeflate | 819 | 0.328 | 0.328 | 295.7 | 1.240 \[1.232, 1.248\] |
| 1 | pigz | 528 | 0.509 | 0.706 | 24.6 | 1.930 \[1.907, 1.954\] |
| 1 | gzip | 577 | 0.466 | 0.465 | 24.6 | 1.765 \[1.758, 1.773\] |
| 2 | upigz | 1194 | 0.225 | 0.407 | 62.1 | 1 (reference) |
| 2 | rapidgzip | 617 | 0.435 | 0.831 | 178.6 | 1.945 \[1.927, 1.964\] |
| 4 | upigz | 1499 | 0.179 | 0.584 | 82.9 | 1 (reference) |
| 4 | rapidgzip | 698 | 0.385 | 1.248 | 339.1 | 2.147 \[2.114, 2.180\] |

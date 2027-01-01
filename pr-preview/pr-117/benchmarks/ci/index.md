# CI evidence

GitHub's shared runners time each merged change's command against a few decoders, at up to 4 threads. This is a check on upigz's own changes. For a ranking, see the [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-117/benchmarks/alternatives/index.md>). Its ratios are time over upigz's: above `1×`, the other decoder is slower.

Loading the chart…

upigz's **safe default build** on master's latest recorded commit beside other gzip decoders, decoded in the same shuffled rounds ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-117/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-117/journal/prototype/index.md>); the ranking is the physical i9-10900K's, on [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-117/benchmarks/alternatives/index.md>).

The latest record: [`7f838cb`](<https://github.com/lmmx/upigz/commit/7f838cb1964b5896ffe9b45f34db7a07942b0d94>) (2027-01-01).

**bench 1.0.0**, 10 rounds, on INTEL(R) XEON(R) PLATINUM 8573C (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/53183471325>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 1179 | 0.228 | 0.227 | 40.7 | 1 (reference) |
| 1 | rapidgzip | 752 | 0.357 | 0.357 | 81.3 | 1.569 \[1.562, 1.577\] |
| 1 | igzip | 1016 | 0.264 | 0.264 | 24.8 | 1.160 \[1.152, 1.169\] |
| 1 | libdeflate | 790 | 0.340 | 0.339 | 295.7 | 1.489 \[1.482, 1.496\] |
| 1 | pigz | 408 | 0.658 | 0.844 | 24.8 | 2.873 \[2.843, 2.902\] |
| 1 | gzip | 487 | 0.551 | 0.551 | 24.8 | 2.424 \[2.408, 2.440\] |
| 2 | upigz | 1731 | 0.155 | 0.295 | 46.4 | 1 (reference) |
| 2 | rapidgzip | 555 | 0.483 | 0.926 | 185.9 | 3.103 \[3.070, 3.136\] |
| 4 | upigz | 1934 | 0.139 | 0.512 | 66.0 | 1 (reference) |
| 4 | rapidgzip | 669 | 0.401 | 1.324 | 323.6 | 2.874 \[2.810, 2.941\] |

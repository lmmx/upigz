# CI evidence

GitHub's shared runners time each merged change's command against a few decoders, at up to 4 threads. This is a check on upigz's own changes. For a ranking, see the [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-125/benchmarks/alternatives/index.md>). Its ratios are time over upigz's: above `1×`, the other decoder is slower.

Loading the chart…

upigz's **safe default build** on master's latest recorded commit beside other gzip decoders, decoded in the same shuffled rounds ([CI history](<https://lmmx.github.io/upigz/pr-preview/pr-125/journal/experiments/#ci-history>) has the method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`, SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more peak memory) than upigz at that requested thread count.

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
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-125/journal/prototype/index.md>); the ranking is the physical i9-10900K's, on [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-125/benchmarks/alternatives/index.md>).

The latest record: [`4279cd1`](<https://github.com/lmmx/upigz/commit/4279cd1f9f8233d99f91ef0b9146f61c3818d711>) (2027-01-02).

**bench 1.0.0**, 10 rounds, on AMD EPYC 9V45 96-Core Processor (4 cores) · [run](<https://github.com/lmmx/upigz/actions/runs/53247457458>). Each arm decodes the whole file end to end (CRC checked), output to /dev/null; ratios are each arm's time over upigz's at the same thread count, paired by round, with a 95% interval (below 1 is faster than upigz).

Versions: rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14.

## wikidata

wd-256.json.gz: 40,095,641 bytes compressed, 268,385,295 decoded. wikidata-20261116-all.json.gz: the first 256 MiB, whole lines, gzip -6 -n (bench/ci\_corpus.py)

| threads | arm | MB/s | wall s | CPU s | peak RSS MB | wall vs upigz |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | upigz | 1539 | 0.174 | 0.174 | 40.8 | 1 (reference) |
| 1 | rapidgzip | 1104 | 0.243 | 0.243 | 81.3 | 1.394 \[1.363, 1.425\] |
| 1 | igzip | 1477 | 0.182 | 0.181 | 24.6 | 1.041 \[1.027, 1.055\] |
| 1 | libdeflate | 1032 | 0.260 | 0.260 | 295.7 | 1.496 \[1.479, 1.513\] |
| 1 | pigz | 632 | 0.425 | 0.546 | 24.6 | 2.444 \[2.393, 2.497\] |
| 1 | gzip | 691 | 0.389 | 0.388 | 24.6 | 2.214 \[2.167, 2.262\] |
| 2 | upigz | 2480 | 0.108 | 0.205 | 46.4 | 1 (reference) |
| 2 | rapidgzip | 836 | 0.321 | 0.611 | 186.3 | 2.941 \[2.904, 2.978\] |
| 4 | upigz | 3331 | 0.081 | 0.295 | 33.0 | 1 (reference) |
| 4 | rapidgzip | 1058 | 0.254 | 0.831 | 309.1 | 3.163 \[3.100, 3.228\] |

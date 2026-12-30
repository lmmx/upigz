# upigz

Fast parallel gzip decoding in Rust.

Use all your cores to decode a single gzip member, even the 157 GB Wikidata JSON dump.

[Get started](<https://lmmx.github.io/upigz/pr-preview/pr-50/getting-started/index.md>) [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-50/benchmarks/index.md>)

## How it works

μpigz splits a gzip member into chunks and decodes them in parallel. Matches can refer back as far as 32 KiB. A chunk can start before it has that history. The decoder fills in missing bytes later.

1. **Find blocks** A finder scans each chunk for a plausible dynamic-block header.
2. **Decode chunks** Pass 1 emits 16-bit symbols, using markers for unknown history bytes.
3. **Pass windows** Windows pass in order. Each chunk’s last 32 KiB is resolved through the previous window.
4. **Resolve and verify** Resolution and the CRC run in parallel. The decoder checks CRC-32 and ISIZE against the trailer.

A chunk start is used only if the previous chunk's decode lands on it exactly, so a wrong guess by the finder can cost time but never correctness.

## Performance

On a 4-core research host its first prototype decoded a 1.34 GB single-member Wikidata file at 1.21 GB/s (unchecked; 1.15 GB/s safe build in a separate race) end to end, against rapidgzip's 0.80 on the same cores: [the benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-50/benchmarks/index.md>) have the figures and their caveats. They are indicative only. A 10-core workstation decides the ranking.

## Where to go

- [Getting started](<https://lmmx.github.io/upigz/pr-preview/pr-50/getting-started/index.md>) Install the command or library and see what it supports.
- [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-50/benchmarks/index.md>) Compare single-thread and parallel results on the research host.
- [History](<https://lmmx.github.io/upigz/pr-preview/pr-50/benchmarks/history/index.md>) Explore safe-build CI history and physical i9 qualification results.
- [Alternatives](<https://lmmx.github.io/upigz/pr-preview/pr-50/benchmarks/alternatives/index.md>) Compare gzip decoders on the latest CI run.
- [Journals](<https://lmmx.github.io/upigz/pr-preview/pr-50/journal/index.md>) Follow the research record, entry by entry.
- [Blog](<https://lmmx.github.io/upigz/pr-preview/pr-50/blog/index.md>) Read about the experiments and their findings.

[View the source on GitHub](<https://github.com/lmmx/upigz>)

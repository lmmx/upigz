# upigz

Fast parallel gzip decoding in Rust.

Use all your cores to decode a single gzip member, even the 157 GB Wikidata JSON dump.

[Get started](<https://lmmx.github.io/upigz/pr-preview/pr-115/getting-started/index.md>) [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/index.md>)

## How it works

μpigz splits a gzip member into chunks and decodes them in parallel. Matches can refer back as far as 32 KiB. A chunk can start before it has that history. The decoder fills in missing bytes later.

1. **Find blocks** A finder scans each chunk for a plausible dynamic-block header.
2. **Decode chunks** Pass 1 emits 16-bit symbols, using markers for unknown history bytes.
3. **Pass windows** Windows pass in order. Each chunk’s last 32 KiB is resolved through the previous window.
4. **Resolve and verify** Resolution and the CRC run in parallel. The decoder checks CRC-32 and ISIZE against the trailer.

A chunk start is used only if the previous chunk's decode lands on it exactly, so a wrong guess by the finder can cost time but never correctness.

## Performance

The [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/alternatives/index.md>) ranks upigz among gzip decoders on one machine. [Release benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/index.md>) compare it with libdeflate on one gzip member. Choose the command line, a fresh output buffer or a bounded writer. The [research journal](<https://lmmx.github.io/upigz/pr-preview/pr-115/journal/index.md>) keeps the prototype races and qualification runs.

## Where to go

- [Getting started](<https://lmmx.github.io/upigz/pr-preview/pr-115/getting-started/index.md>) Install the command or library and see what it supports.
- [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/alternatives/index.md>) See where upigz ranks among gzip decoders, by workers and file.
- [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/index.md>) Compare published upigz with libdeflate.
- [Release history](<https://lmmx.github.io/upigz/pr-preview/pr-115/benchmarks/history/index.md>) Explore thread scaling by release.
- [Journals](<https://lmmx.github.io/upigz/pr-preview/pr-115/journal/index.md>) Follow the research record, entry by entry.
- [Blog](<https://lmmx.github.io/upigz/pr-preview/pr-115/blog/index.md>) Read about the experiments and their findings.

[View the source on GitHub](<https://github.com/lmmx/upigz>)

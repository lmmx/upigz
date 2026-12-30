---
description: "A fast parallel gzip/DEFLATE decoder in Rust, built for the single-member file."
hide:
  - navigation
  - toc
---
<div class="home-hero" markdown>

<div class="home-copy" markdown>

# upigz

Fast parallel gzip decoding in Rust.
{ .home-tagline }

Use all your cores to decode a single gzip member,
even the 157 GB Wikidata JSON dump.

[Get started](getting-started/index.md){ .start }
[Benchmarks](benchmarks/index.md){ .measure }
{ .home-actions }

</div>

<div class="home-pig">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/images/upigz.svg#still">
    <img src="assets/images/upigz.svg" alt="The pink upigz pig" width="1026" height="790">
  </picture>
</div>
</div>

## How it works

μpigz splits a gzip member into chunks and decodes them in parallel. Matches can refer back
as far as 32 KiB. A chunk can start before it has that history. The decoder fills in missing
bytes later.

1. **Find blocks** A finder scans each chunk for a plausible dynamic-block header.
2. **Decode chunks** Pass 1 emits 16-bit symbols, using markers for unknown history bytes.
3. **Pass windows** Windows pass in order. Each chunk’s last 32 KiB is resolved through the previous window.
4. **Resolve and verify** Resolution and the CRC run in parallel. The decoder checks CRC-32 and ISIZE against the trailer.

A chunk start is used only if the previous chunk's decode lands on it exactly, so a wrong guess
by the finder can cost time but never correctness.
{ .guarantee }

## Performance

On a 4-core research host its first prototype decoded a 1.34 GB single-member Wikidata file at 1.21 GB/s
(unchecked; 1.15 GB/s safe build in a separate race) end to end, against rapidgzip's 0.80 on the
same cores: [the benchmarks](benchmarks/index.md) have the figures and their caveats. They are
indicative only. A 10-core workstation decides the ranking.

## Where to go

- [Getting started](getting-started/index.md) Install the command or library and see what it supports.
- [Benchmarks](benchmarks/index.md) Compare single-thread and parallel results on the research host.
- [History](benchmarks/history.md) Explore safe-build CI history and physical i9 qualification results.
- [Alternatives](benchmarks/alternatives.md) Compare gzip decoders on the latest CI run.
- [Journals](journal/index.md) Follow the research record, entry by entry.
- [Blog](blog/index.md) Read about the experiments and their findings.

[View the source on GitHub](https://github.com/lmmx/upigz)

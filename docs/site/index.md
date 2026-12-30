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

μpigz splits a gzip member into chunks. Each chunk can start decoding before it knows the
32 KiB of history its matches may reach back into. The decoder fills in the missing bytes
afterwards.

1. **Find blocks** A finder scans each chunk for a plausible dynamic-block header.
2. **Decode chunks** Pass 1 decodes each chunk into 16-bit symbols, using markers for unknown history bytes.
3. **Pass windows** Windows pass in order. Each chunk’s last 32 KiB is resolved through the previous chunk’s.
4. **Resolve and verify** Resolution and the CRC run in parallel. CRC-32 and ISIZE are checked against the trailer.

A chunk start is used only if the previous chunk's decode lands on it exactly, so a wrong guess
by the finder can cost time but never correctness.

On a 4-core research host its first prototype decoded a 1.34 GB single-member Wikidata file at 1.21 GB/s
(unchecked; 1.15 GB/s safe build in a separate race) end to end, against rapidgzip's 0.80 on the
same cores: [the benchmarks](benchmarks/index.md) have the figures and their caveats. They are
indicative only. A 10-core workstation decides the ranking.

upigz is a Rust library and a command: see [getting started](getting-started/index.md) for
installing it and what it doesn't do yet.

## Where to go

- [Getting started](getting-started/index.md): installing upigz, the command and the library.
- [Benchmarks](benchmarks/index.md): the research host's figures, single thread and parallel.
- [History](benchmarks/history.md): CI benchmark history (safe build) and physical i9 qualification results and status.
- [Alternatives](benchmarks/alternatives.md): latest CI comparison against other gzip decoders.
- [Journals](journal/index.md): the research record, entry by entry.
- [Blog](blog/index.md): what the experiments find, as they find it.
- The source is on [GitHub](https://github.com/lmmx/upigz).

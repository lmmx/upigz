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
  <img src="assets/images/upigz.svg" alt="The pink upigz pig" width="1026" height="790">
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

The [Competitor comparison](benchmarks/alternatives.md) ranks upigz among gzip decoders on one machine.
[Release benchmarks](benchmarks/index.md) compare it with libdeflate on one gzip member.
Choose the command line, a fresh output buffer or a bounded writer. The
[research journal](journal/index.md) keeps the prototype races and qualification runs.

## Where to go

- [Getting started](getting-started/index.md) Install the command or library and see what it supports.
- [Competitor comparison](benchmarks/alternatives.md) See where upigz ranks among gzip decoders, by workers and file.
- [Benchmarks](benchmarks/index.md) Compare published upigz with libdeflate.
- [Release history](benchmarks/history.md) Explore thread scaling by release.
- [Journals](journal/index.md) Follow the research record, entry by entry.
- [Blog](blog/index.md) Read about the experiments and their findings.

[View the source on GitHub](https://github.com/lmmx/upigz)

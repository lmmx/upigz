---
description: "upigz's safe default build beside other gzip decoders on master's latest CI run: rapidgzip, igzip, libdeflate, pigz and gzip, with paired 95% intervals."
hide:
  - navigation
  - toc
---

# Alternatives

<div id="alternatives-hero" data-src="../../assets/alternatives.json" markdown>
Loading the chart…
</div>

upigz's **safe default build** beside other gzip decoders on master's latest recorded commit,
decoded in the same shuffled rounds on one GitHub Actions runner ([History](history.md) has the
method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`,
SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more
peak memory) than upigz at that requested thread count.

| decoder | what runs | threading and check |
|---|---|---|
| upigz (reference) | safe default `cargo build --release`: `upigz zcat file T 1024` | 1t: fresh whole-output buffer, 1 thread (since `#21`); 2t/4t: `par::stream`, `T` workers + 1 coordinator; checks CRC-32 and ISIZE |
| rapidgzip | 0.16.2, from PyPI: `rapidgzip -P T --verify -dc` | chunk-parallel; `--verify` checks CRC of decoded output, but exits `0` on truncated input ([truncation journal](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-11-22-truncation.md)) |
| igzip | ISA-L's command-line tool: `igzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |
| libdeflate | `libdeflate-gunzip -c` (Ubuntu's `libdeflate-tools`) | single-threaded; checks CRC-32 |
| pigz | `pigz -dc` | single-threaded inflate, with reading, writing and CRC check in helper threads |
| gzip | GNU gzip: `gzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |

- **Single-threaded decoders run at 1 thread only.** At 2 and 4 requested threads, only upigz and
  rapidgzip are measured.
- **Peak RSS reflects output mode.** At 1 thread (from PR `#21` onward), upigz allocates a fresh
  whole-output buffer (`want_len + 128 KiB`, ~553 MB RSS on `wd-256`). At 2 and 4 threads,
  `par::stream` bounds chunks in flight at `T + 2` (~189–261 MB RSS, with the 40 MB compressed
  input read upfront).
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on
  [Benchmarks](index.md); rankings and defaults are decided on the physical i9-10900K
  ([physical i9 qualification status](history.md#physical-i9-qualification-status)).

--8<-- "docs/generated/alternatives.md"

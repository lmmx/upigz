---
description: "upigz's safe default build beside other gzip decoders on master's latest CI run: rapidgzip, igzip, libdeflate, pigz and gzip, with paired 95% intervals."
hide:
  - navigation
  - toc
---

# CI alternatives

This is a GitHub Actions **CLI end-to-end** comparison. Its time ratios use upigz as
the reference. [Release benchmarks](index.md) use libdeflate as the throughput reference.

<div id="alternatives-hero" data-src="../../assets/alternatives.json" markdown>
Loading the chart…
</div>

upigz's **safe default build** beside other gzip decoders on master's latest recorded commit,
decoded in the same shuffled rounds on one GitHub Actions runner ([CI history](../journal/experiments.md#ci-history) has the
method). The workload is one gzip member: `wd-256.json.gz` (256 MiB decoded, `gzip -6 -n`,
SHA-256 checked before timing). A ratio above `1×` means the alternative takes longer (or more
peak memory) than upigz at that requested thread count.

| decoder | what runs | threading and check |
|---|---|---|
| upigz (reference) | `cargo build --release`: `upigz -p T file` from 0.1.0, `upigz zcat file T 1024` before | bounded output at every thread count from 0.1.0; before, a whole-output buffer at 1 thread (since `#21`) and `T` workers + 1 coordinator above; checks CRC-32 and ISIZE |
| rapidgzip | 0.16.2, from PyPI: `rapidgzip -P T --verify -dc` | chunk-parallel; `--verify` checks CRC of decoded output, but exits `0` on truncated input ([truncation journal](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-11-22-truncation.md)) |
| igzip | ISA-L's command-line tool: `igzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |
| libdeflate | `libdeflate-gunzip -c` (Ubuntu's `libdeflate-tools`) | single-threaded; checks CRC-32 |
| pigz | `pigz -dc` | single-threaded inflate, with reading, writing and CRC check in helper threads |
| gzip | GNU gzip: `gzip -dc` | single-threaded; checks CRC-32 and exits non-zero on truncation |

- **Single-threaded decoders run at 1 thread only.** At 2 and 4 requested threads, only upigz and
  rapidgzip are measured.
- **Peak RSS reflects output mode.** From 0.1.0, upigz holds at most `T + 2` chunks of
  output at every thread count, and the 40 MB compressed input. In records from before it, 1 thread
  (from PR `#21` onward) allocated a fresh whole-output buffer (~553 MB RSS on `wd-256`), and 2 and
  4 threads held `T + 2` chunks (~189–261 MB RSS).
- **These are one cloud runner's figures, not a ranking.** The 4-vCPU research-host races are on
  [Prototype races](../journal/prototype.md); rankings and defaults are decided on the physical i9-10900K
  ([physical i9 qualification status](../journal/experiments.md#physical-i9-qualification-status)).

--8<-- "docs/generated/alternatives.md"

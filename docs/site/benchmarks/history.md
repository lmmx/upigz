---
description: "upigz's CI benchmark history (chained paired PR changes and runner-specific absolutes) plus physical i9-10900K qualification status."
hide:
  - navigation
  - toc
---

# History

How upigz's safe default build changes commit by commit on `master`, measured on GitHub Actions
runners (`.github/workflows/bench.yml`,
[`bench/ci_bench.py`](https://github.com/lmmx/upigz/blob/master/bench/ci_bench.py)), with a
separate view reserved for verified physical i9-10900K qualification runs. Interaction patterns
follow lmmx/mibz2's History UX redesign, adapted strictly to upigz's own data and evidence
boundaries.

<div id="bench-history" data-src="../../assets/bench-history.json" markdown>
Loading the benchmark history…
</div>

## What each view shows

- **Chained CI changes** (default): each merged pull request's paired benchmark (its head against
  its base, both safe default builds, 10 shuffled rounds on one GitHub runner,
  [`bench/links.py`](https://github.com/lmmx/upigz/blob/master/bench/links.py)). The top panel
  multiplies those paired changes over time (relative `%`, or anchored to one runner model's
  newest master record in `Absolute` mode); the bottom panel shows each merge's own paired change
  and 95% interval. Merges that left the decoder unchanged are hollow A/A pairs and add nothing.
  Merges before PR benchmarking existed are backfilled against their first parent.
- **Absolute by runner**: master's recorded MB/s, CPU seconds, wall seconds and peak RSS. GitHub's
  runners vary in CPU model, so each runner model is plotted on its own axis — never joined or
  mixed with another runner model, another
  [bench meaning major](https://github.com/lmmx/upigz/blob/master/bench/CHANGELOG.md), or
  another corpus SHA-256.
- **Physical i9 qualification**: accepts only valid, SHA-256-verified runs executed on the
  physical i9-10900K workstation. **No verified physical i9 timings exist yet.** GitHub CI
  runners, the 4-vCPU cloud research VM, cloud VM dry runs, and W3/W5 cost-model forecasts are
  never mixed into this view or treated as results.

## Workload, builds, and timing boundaries

- **Workload.** One gzip member: the first 256 MiB of the dated Wikidata JSON dump of
  16 November 2026 (`wd-256.json.gz`), whole lines, compressed with `gzip -6 -n` (40 MB,
  decoded SHA-256 `5de4eebf4865…`). Every arm's output is checked against that SHA-256 before
  timing.
- **Build.** CI benchmarks build `cargo build --release` — the **safe default build**, without
  `--features unchecked`.
- **Requested vs active workers, and streaming vs fresh output.** At 2 and 4 requested threads,
  `upigz zcat` runs `par::stream` with `T` worker threads plus 1 coordinator/writer thread
  (`cap = T + 2` chunks in flight, compressed file read upfront, CRC-32 and ISIZE checked). At
  1 requested thread, merges `#10`–`#20` ran `par::stream` (~132 MB peak RSS on EPYC 9V74);
  PR `#21` (`2913d1e`) switched 1-thread `zcat` to a fresh whole-output buffer
  (`fast::Decoder::run::<u8>` into `vec![0; want_len + 128 KiB]`, ~553 MB peak RSS on
  EPYC 7763, `-15.4%` wall time and `+318%` peak RSS in that paired link).
- **Notable safe-build change.** PR `#16` (`37713bd`) moved the `unchecked` kernel to parity with
  libdeflate on the research host, but regressed the **safe default CI build** on `wd-256` by
  about `+4.5%` wall at 1 thread and `+6.2%` wall at 4 threads in the backfilled paired links.
- **No release scaling curves.** upigz is `0.0.0` (`publish = false`) with no release tags, so
  this page omits release-over-release scaling curves rather than inventing them.

## Physical i9 qualification status

The i9-10900K workstation (10 physical cores / 20 threads, dual-channel DDR4) decides rankings
and defaults under [the research charter](https://github.com/lmmx/upigz/blob/master/docs/team/research-charter/README.md).
The first registered run (`bench-i9-race`,
[registration](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-11-22-i9-race-registration.md))
was attempted once on 22 November 2026 (`20261122T160855Z` on
[`evidence`](https://github.com/lmmx/upigz/tree/evidence/i9-race)) and **`REFUSED`** before
timing because `csrc/isal_shim.c` unconditionally required `isa-l/igzip_lib.h`. Zero timed rounds
were produced.

Analytical W3/W5 cost-model forecasts and cloud VM dry runs prepared on `research/*` branches are
planning and harness-verification artifacts, not benchmark results.

## Raw records

- CI results and paired links: [`bench-results`](https://github.com/lmmx/upigz/tree/bench-results)
  (`records.jsonl`, `links.jsonl`, `runs/<commit>.json`, `raw/<commit>.jsonl`).
- Workstation bundles: [`evidence`](https://github.com/lmmx/upigz/tree/evidence).
- Cloud research-host baselines and journals: [Benchmarks](index.md).
- Latest CI comparison against other decoders: [Alternatives](alternatives.md).

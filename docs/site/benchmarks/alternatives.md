---
description: "Published upigz ranked against 13 other gzip decoders on an i9-10900K, in decoded GB/s, by worker count, file and output contract."
hide:
  - navigation
  - toc
---

# Competitor comparison

## Scaling against alternatives

--8<-- "docs/generated/competition-scaling.md"

--8<-- "docs/generated/competition-note.md"

## The whole picture

Each square is upigz's speed against the **fastest other decoder** in that test, given the same number of workers.

--8<-- "docs/generated/competition-i9.md"

**#1 / 6** is upigz's rank among the six decoders measured there. **Grey** means that the measurement can't
separate upigz from that rival. A **clear lead** is an interval wholly above the rival, by at least 5% on
average. A **matched win** is the same against any one decoder. Select a square for its bars.

The matrix shows four of the twenty worker counts. **From 2 workers up, upigz 0.1.5 clearly leads every Wikidata test,** and from
5 up every test but one. The exception is the command on Silesia, a mix of text, programs and images: rapidgzip is ahead up to 12 workers,
bar a tie at 9, and above 12 nothing separates upigz from the fastest. **With 1 worker, upigz leads nothing.** gzippy, ISA-L or libdeflate is the
fastest there, and upigz is 7 to 19% slower.

## Compare the decoders

Each decoder keeps its colour throughout. Select one to pick it out, and any row for its wall time, CPU time, memory and
interval. A decoder with one decoding thread is a fixed reference: it can't use more workers, so it never counts as a
rival above 1. None of them is as fast as upigz with 2.

--8<-- "docs/generated/competition-i9-bars.md"

--8<-- "docs/generated/competition-earlier.md"

## What was compared

| Contract | The clock covers |
|---|---|
| **CLI end-to-end** | The command, from launch to exit: a cached file in, `/dev/null` out. |
| **Fresh whole output** | The library call that returns the whole output, its allocation included. The input is in memory. |
| **Bounded streaming** | The library call that writes in order to `/dev/null`, holding only part of the output. |

A decoder is missing from a contract when it has no such command or call. All three files are `gzip -6`.
The 1.34 GB file was timed only with five of the rivals.

- **Requested workers aren't CPUs used.** gzippy decoded both Wikidata files on one CPU when given up to 5 workers.
  riptide used about two for 1 worker. The full table has each figure.
- **Every program was built for x86-64-v3** from unmodified source. That helps upigz more than the decoders that choose their
  fastest code at run time. upigz's PyPI wheels aren't built that way.
- **The control:** upigz also ran twice in every round. In all nine file and contract pairs, its two copies agreed to within 5%.
- **The method** was [registered](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-compete-0.1.5/registration.md) and
  reviewed before the run. The [inventory](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-compete-0.1.0/inventory.md)
  says what was left out, and what each decoder does with a damaged file.

--8<-- "docs/generated/competition-decoders.md"

## On a cloud VM: a separate, noisier run

upigz 0.1.0 again, on a shared virtual machine with 4 virtual CPUs (30 December 2026). These numbers don't mix with the i9's.
The control failed in eight of nine pairs, so **the order is provisional** except in the outlined row, marked ✓.
Here "highest" means only the higher throughput.

--8<-- "docs/generated/competition-vm.md"

<details class="cp-old" markdown>
<summary>The VM's ranked bars and full table</summary>

lean-zip was measured only here.

--8<-- "docs/generated/competition-vm-bars.md"

</details>

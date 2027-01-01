# Valid input that loses the ability to grow

**Reject both experimental variants.** This result is independent of
throughput, thread startup and the decision interval. On this Linux kernel
and glibc, changing the policy of the interior of a large Vec prevents
glibc from extending its original mapping via mremap. Whether actual
transparent huge pages are available is a separate question.

## Discovery and unrestricted case

The [retained-output test](live.rs) holds four simultaneously live results
on one decoder while changing worker counts (20, 16, 10, 2). It checks
distinct capacities, mutation, later calls and growth in reverse order
after dropping the decoder. All three builds and both layouts were exact.
The [log](data/live.txt) includes two full reference files and both inputs.
After the first growth and drop, the high-water mark on D was about 93,400
KiB higher with advice even though live RSS was essentially unchanged.

The [isolated trace](data/resize.jsonl) uses four workers, one reference
outside the process, and the same direct library in each case. All returned
byte counts and contents agree without address-space limits. Observe two
different kinds of resize.

* Ask the caller's Vec for exactly 65,536 additional bytes. It initially
  has only 323 spare. The Wikidata base mapping of 268,386,304 bytes grows
  to 268,451,840 bytes with MREMAP_MAYMOVE. On both advised versions
  that operation returns EFAULT. The pointer can move in **all** three
  builds. Pointer change alone would not diagnose the copy. Under a limit
  of the observed VmSize + 8192 KiB, imposed after the input and decoder
  are gone, both advised versions return a reservation error on both files.
  Both original reservations still succeed. The prior bytes survive.
* Prepend a gzip member whose decoded content is 65,536 bytes of x to a
  canonical gzip. The final ISIZE covers the second member only. The
  leading member fills some of the hinted allocation before the parallel
  stretches. Committed chunks beyond the remainder use spill buffers.
  After scope exit, stitching uses try_reserve on the original output.
  In this case it doubles capacity. The old and new vectors must coexist
  during an allocate-and-copy fallback. No caller growth is involved.

| Input with leading member | Returned bytes | Capacity in bytes, all builds | Base VmHWM MiB | Hint | Shared |
|---|---:|---:|---:|---:|---:|
| Wikidata | 268,450,831 | 536,771,236 | 307.9 | 563.6 | 563.2 |
| Silesia | 212,023,296 | 423,916,166 | 288.8 | 485.7 | 486.4 |

VmHWM covers the process lifetime. These are individual observations.
The extra resident peak is close to one old output. Doubling capacity
is inherited. The inability to extend the old mapping is new.

## Constrained decode

[All 198 trials](data/spill.jsonl) and [counts](data/spill.txt). Each child
opens its own input and performs one ordinary four-worker decode with
automatic chunks. The parent compares every output byte on success and
requires zero published bytes on error. No crashes or unrelated errors
here. At 840 MiB RLIMIT_AS, counting both layouts, both corpora and three
launches per cell, the outcome was unambiguous.

| Case | 0.1.5 | Hint | Shared |
|---|---:|---:|---:|
| Original single member | 12 exact | 12 exact | 12 exact |
| With prefix | 12 exact | 12 OOM | 12 OOM |
| With prefix, THP disabled in child, D only | 6 exact | 6 OOM | 6 OOM |

On D the divergent sampled limits were 840, 920 and 1000 MiB for Wikidata,
760 and 840 for Silesia. At smaller tested limits all returned clean memory
errors. At larger ones all agreed and returned exact output. These are
address-space limits, not physical memory thresholds or portable constants.

At 840 MiB, strace covered the main thread on the first launch in each cell.
In the original, mremap of the Wikidata output to 536,772,608 succeeds.
Both advised builds show successful MADV_HUGEPAGE, **EFAULT** from mremap,
then three replacement mmap attempts refused with **ENOMEM**. The Rust
caller gets Error::Io with kind OutOfMemory from decode. The same pattern
occurs on Silesia and even with THP disabled. The [mapping check](CHECKS.md)
separately establishes the advice flag without promotion in disabled
children. Linux distinguishes VM areas with different attributes, and
growing the existing range across that boundary fails here.

This failure does not involve starting a thread. It persists after removing
the per-page gates, is reproducible with ordinary valid files, and survives
disabling physical promotion. Extending the hint to the allocator's private
edge pages would exceed the demonstrated ownership. Reserving less on spill
could shift a limit but leaves both the copying peak and the caller's own
growth problem. Restricting advice to suspected single members would also
leave the caller exposed. None of these is a supported fix.

## Replication

A [second run from clean builds](data/recheck/spill.txt) reproduced every
cell and the same syscall failure counts. The [second resize traces](data/recheck/resize.jsonl)
also reproduce the caller-side reservation failure, the inability to
extend the advised mapping and the extra resident copy during decoding.
The independent [startup screen](CHECKS.md) is much less stable.

The [short reproduction](METHOD.md#short-reproduction-of-the-blocking-failure)
made a [third pass](data/replay/spill.txt) with the same six spill
executable hashes as the second. All 840 MiB outcomes and the counts
of mapping errors repeated. At **920 MiB** on Silesia D, the release
again succeeded three times, plain advice returned one memory error
and shared touch returned two. All nine had succeeded on both earlier
passes. The other 195 outcomes agreed. The [raw records](data/replay/spill.jsonl)
retain these three extra failures. Only 840 MiB was traced. The higher
limit is sensitive to the run and the reason for its variation is
unresolved.

# Fresh output on upigz 0.1.5

**Closed without a candidate for physical qualification.** On Wikidata at
20 workers the published call timer showed 3.5% and 2.0% shorter times
in the two VM layouts. Both intervals include a loss. A valid concatenation
also turned a successful decode into an out-of-memory error in both
experimental builds. The i9 has no new result. Its published peaks remain
**9.284 GB/s fresh at 20 and 10.655 GB/s streaming at 16**. No review
request, workstation submission, queue edit or signal.

[Cost account](COST.md) · [Memory counterexample](GROWTH.md) ·
[Correctness](CHECKS.md) · [All guards](data/guards.md) ·
[Reproduction](METHOD.md) · [Evidence hashes](SHA256SUMS)

## What would have to change

The [published receipt](data/published.txt) gives 28.9094 ms for
268,385,295 bytes. Eleven GB/s requires 24.3987 ms, a saving of
**4.5108 ms or 15.603%**. Streaming at 20 takes 25.2128 ms. Closing
the entire observed gap still leaves 0.8141 ms to find.

The [earlier physical comparison](data/i9.txt) supplies CPU counters.
Fresh pays 117.05 more CPU-ms at 20, or 5.85 wall-ms if spread perfectly.
It uses the machine more fully, offsetting 2.15 ms of that cost. This
explains a net 3.70 ms wall difference. Even eliminating all its unused
capacity at unchanged CPU cost saves only 3.33 ms. The allocation request
itself takes microseconds in the VM. Paying for the backing pages happens
during replay. Freeing the returned output took another 9.97 ms in the
physical comparison, entirely outside the call.

The first pass produces a compact token stream and symbolic history.
Commit must respect predecessor history and exact lengths before workers
can take disjoint final slices. A late first pass blocks placement. A late
replay can hold up the final CRC while other jobs recycle storage. The
caller participates in the fresh pool. Streaming can also use its separate
caller for striped replay and ordered writes. [Recomputing the dependent
finish](data/finish.txt) gives a median saving of 1.46 ms from cutting first
pass by 10%, 0.39 from replay byte work, 0.59 from incremental fresh service
and just 0.03 from CRC updates. Each is a separate modeled intervention.
The [observed live counts](data/flow.txt) and [CPU partition](data/split.txt)
explain why adding worker timers, memory passes and teardown would overstate
what is available. In all four 20-worker Wikidata fresh
[traces](data/depend.txt), an earlier chunk had the final replay
completion. Median time from that event to the final CRC drain was
only 4.4 µs on the VM.

[Resimulating the full target](data/required.txt) with no page benefit
requires a **32% median reduction in first-pass service alone** across
54 calibrations (range 24–45%). With the originally assumed 65% recovery
of incremental fresh service, that falls to 7.5%. These are model
requirements. The measurements did not deliver those cuts.

## Intervention and forecast

The baseline was the [published crate](PLAN.md), VCS
`82faf6d60cc887c1d3dec695ffca30dd523f5ca1`, with matching source and
lockfile. Both experiments kept 0.1.3's direct placement, 0.1.4's
separate lifetimes and 0.1.5's grouped matches.
Neither the [held successor](https://github.com/lmmx/upigz/tree/04b9c748844755eecd8cfa618b90923755ff3eda/research/successor)
nor [PR 98](https://github.com/lmmx/upigz/pull/98) supplied production code.
The one-worker direct decoder was only a performance guard.

The aim was to replace tens of thousands of independent 4 KiB first
faults with demand faults on complete aligned 2 MiB interior pages of
the same fallible, zero-initialized Vec. The shared variant elects the
first intersecting worker per page. Its provisional store belongs to
its own slice. No untrusted size hint triggers bulk touching. The
simpler variant only requests promotion. Neither changes validation,
CRC coverage, the system allocator, chunking, output ownership or the
timed boundary.
The [page proof](SAFETY.md) distinguishes Rust aliasing from the OS
resource consequences.

The [pre-code forecast](FORECAST.md) credited 65% of the CPU differential
and charged 0.35 ms additional imbalance. That gave **3.45 ms saved,
10.54 GB/s**, with 2.28–4.62 ms across the assumed recovery range.
Reaching 11 required about 83% recovery. The forecast also expected
8 ms off release. An [older i9 experiment](../../docs/journal/2026-12-27-i9-qual-overnight-result.md)
on a different decoder had severe tails under simple advice. The
[ablation](ABLATION.md) found no reliable tail benefit from the gates
on this VM. At 20 the plain hint was faster in both layouts, so it
advanced alone to independent confirmation.

## What held up

D is ordinary x86-64-v3, J adds 32-byte branch alignment. Ratios are
candidate time divided by release time. Each interval uses 16 mirrored
comparisons and is pointwise 95%. This shared VM has only four CPUs of
quota. Its absolute times and worker occupancy do not predict i9 speed.

| Wikidata fresh | D ratio [95%] | J ratio [95%] |
|---|---:|---:|
| [Qualification driver](data/confirm.txt), 20 | 0.870 [0.750, 1.008] | 0.845 [0.725, 0.984] |
| Same, CPU in call | 0.851 [0.738, 0.980] | 0.829 [0.707, 0.970] |
| Same, through output release | 0.830 [0.716, 0.963] | 0.806 [0.693, 0.937] |
| Same, 16 workers, call | 0.935 [0.826, 1.059] | 0.937 [0.815, 1.077] |
| [History driver](data/history.txt), 20 | 0.965 [0.867, 1.075] | 0.980 [0.833, 1.154] |
| Same, 16 workers, call | 0.792 [0.703, 0.892] | 0.988 [0.875, 1.115] |

The [rule](PLAN.md) required at least 5% at 20 with both intervals
excluding parity, corroboration at 16, credible transfer and clear
guards. Ordinary D missed. The identical duplicate's 20-worker call
ratios were 0.957 D and 1.002 J, with wide intervals. The separate
[History check](HISTORY.md) used the actual scaling caller without
counters. It failed to reproduce the primary magnitude. Its Silesia
fresh 20 ratios were 0.942 D and 0.799 J. These are different builds
and runs of the callers, so no claim that the counter instructions
themselves caused the discrepancy.

[Absolute VM times](data/boundaries.txt) on the 20-worker confirmation
show the distinction. Call and inclusive times are geometric means in
ms. The incremental release observation is a separate median. It also
covers the intervening counter and length reads.

| Layout | Arm | Call | Through release | Release increment | Minor faults |
|---|---|---:|---:|---:|---:|
| D | 0.1.5 | 258.70 | 272.68 | 13.48 | 70,216 |
| D | Advice | 225.03 | 226.45 | 0.92 | 5,895 |
| J | 0.1.5 | 278.14 | 294.43 | 13.95 | 70,238 |
| J | Advice | 234.96 | 237.17 | 1.09 | 5,906 |

The scale of the fault reduction was real. [Mapping checks](data/mapping.txt)
found 252 MiB promoted on Wikidata. At the same size with 20 workers,
[isolated allocation](data/memory-summary.txt) took 4.83 µs on the
release and 4.22 µs before advice. The hint itself took 17.77 µs.
Median cold fill fell from 43.64 to 27.63 ms. Repeat fills on populated
pages achieved 19.18 and 19.28 GB/s. These separate tests include no
decode and cannot be subtracted from the call times.
[Disabled controls](data/disabled.txt) lost the clear reduction in faults.
[Switching policy in the identical executable](data/cause.txt) also
reduced system CPU while leaving wall results uneven. The large saving
on release exceeds the forecast numerically on this VM but earns no
credit toward the 11 GB/s target. Transferring just the confirmation
CPU ratios to the i9 at fixed unused time plus 0.35 ms would give
[10.56 and 10.80 GB/s](data/transfer.txt). This sensitivity assumes the
very transfer the experiments fail to establish. It is not a measured
speed or a prediction interval.

## Why stop

* [Growth](GROWTH.md) independently disqualifies both versions. At
  840 MiB address space with a 64 KiB leading member, the original
  succeeded 12/12 times across both files and layouts. Both variants
  returned OutOfMemory 12/12 times each. Interior advice split the
  mapping. mremap failed even with promotion disabled. On unrestricted
  Wikidata, peak RSS during stitching rose from 307.9 to 563.6 MiB.
  The same issue affected a caller growing a returned vector. A
  [clean rebuild](data/recheck/spill.txt) reproduced the failure,
  independently of the inherited [thread-start aborts](CHECKS.md).
* [108 cells](data/guards.md) covered both files, both layouts, fresh,
  streaming and CLI at 1, 2, 4, 6, 8, 10, 12, 16 and 20. All 216
  baseline and candidate output checks matched. Four mirrored pairs per
  cell give little precision. In the longer History check, 16-worker
  Wikidata streaming gave 1.059 D and 0.949 J. Silesia one-worker fresh
  J gave 1.159 [0.981, 1.369]. The CLI and one-worker results are
  retained in full. This does not establish preservation of the i9
  streaming peak or one-worker performance for the experimental builds.
* Two separately priced ways to cover the remaining millisecond also
  stopped. A [parallel token side exit](FOLD.md) forecast 5% less
  first-pass time but cost 0.8% and 2.0% more on Wikidata. The
  [member lookahead test](LOOKAHEAD.md) saved only 0.405 ms at four
  workers in D, below its 0.5 ms prerequisite. No combined build,
  threshold retuning or extension to the direct decoder.

## 90-minute reassessment

Close the experiment. On each of [three runs](GROWTH.md#replication)
the original succeeded 12 times at 840 MiB with the leading member.
Each variant failed all 12 times. The last run also exposed three
additional failures on Silesia at 920 MiB. More timing samples cannot
fix the lost ability to grow the returned allocation.

The forecast assumed that eliminating most faults would recover 65%
of the CPU difference on the critical path. The published caller
did not show a reliable wall saving of that scale. The two independent
attempts to cover the rest missed their prerequisites. Retain 0.1.5,
leave the physical machine alone and end this line of investigation.

## Checkpoints

The branch tip differs from the release **only under research/fresh**.
[extract.sh](extract.sh) reconstructs both page variants. [fold.sh](fold.sh)
and [find.sh](find.sh) recreate the two auxiliary experiments.
The opt-in dependency requires Rust 1.97. The restored crate has the
original dependency set and Rust 1.80 minimum.

| Stage | Record |
|---|---|
| Decision and price before code | [27b23b1](https://github.com/lmmx/upigz/commit/27b23b153eb9afc3bb784ced09f96ec05ce2c8e2) · [9d861c4](https://github.com/lmmx/upigz/commit/9d861c4a40e625d53ae69e61844eafd7670a1a7b) |
| Timed implementation and private tests | [cfeb1d2](https://github.com/lmmx/upigz/commit/cfeb1d286f65064cd1cfacef8dd32eb6a17c3ff3) · [31c2726](https://github.com/lmmx/upigz/commit/31c27262c2daf3418be45b71641b6883ff6e1ae8) |
| [Protocol](SCREEN.md) and [selection](ABLATION.md) | [2f1465a](https://github.com/lmmx/upigz/commit/2f1465a34e2b69e7fb4487ef8ee509a77f6be2ec) · [f4f0e21](https://github.com/lmmx/upigz/commit/f4f0e21d834f98ef5933fd9693ec9598afc565cb) |
| [Post-decision controls](POST.md) and restoration | [71a1a25](https://github.com/lmmx/upigz/commit/71a1a25edce902b2c0e6915aab1ebcdf14c78046) · [7d0f952](https://github.com/lmmx/upigz/commit/7d0f952d66a3a668ec650d9c9189491d93836254) |

Use `python3 research/fresh/audit.py` from the repository root with
the histories in [METHOD.md](METHOD.md). The audit verifies source pins,
measurement schedules, recorded checks, both binary manifests and
recomputed results. It does not rerun the speed tests.

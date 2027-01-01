# Prospective i9 qualification of grouped replay and paired literals

**Proposed for review only, 1 January 2027. No ready signal, queue entry or approval.** The [Silesia single-thread guard](RESULTS.md#guard-attribution) remains unresolved despite the direct-path counts. Do not request a slot while this concern stands. No repeat of that VM guard.

If independently admitted, one attempt in the next slot **after** the current competitor campaign. This requires the Coordinator's disposition of that risk, independent review of the exact source and method, and green checks on the execution head. The queue, tags, workstation and release remain under the Coordinator's control. This record alone never starts a job.

## Question and decision

Does [7e6f521](https://github.com/lmmx/upigz/commit/7e6f5214d44bc61c26e9f1a74f3c7d019be71d46) improve bounded Wikidata streaming at 16 workers on the i9-10900K while preserving the other release contracts? Compare the exact candidate tree and manifest objects in [pin.json](../../bench/qual_group/pin.json) against published 0.1.5, crate SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`, VCS `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`.

* A valid pass supports adoption under the performance policy, subject to independent safety review, green checks and release stewardship. Report actual throughput, including any shortfall.
* A valid failure rejects adoption. Preserve every cell and the failure.
* Invalid, refused or incomplete evidence does not qualify anything. No automatic repeats, exclusions or post-data changes.

The separate 12 GB/s goal is measured at 16 workers, the published peak. Report met beyond noise if the lower 95% limit reaches 12, met by the mean if only the geometric mean does, otherwise missed. Do not select a different count after the run. A later published scaling measurement is required for History.

## Method frozen for review

Use [the previous method](../../docs/journal/2026-12-31-i9-qual-0.1.5/registration.md) including [its inherited controls](../../docs/journal/2026-12-31-i9-qual-0.1.4-v2/registration.md), the same host, placement, validity checks, isolation, driver, exact files, statistics and regression bounds. The new [protocol](../../bench/qual_group/protocol.py) uses the order seed `qual-group`, adds 16 workers in every step and moves the primary gain and throughput report to 16. Both builds use pinned Rust 1.99.1, x86-64-v3, fat LTO, one codegen unit, ordinary D and alternate JCC alignment J. Verify all 84 outputs before sampling.

For each of wd-256 and Silesia, run ordinary stream, CLI, J CLI and fresh on 1, 4, 10, 16, 20 workers, retaining 2T fresh. One warmup round per step. Every mirrored pair includes a duplicate baseline at 10. Use 32 pairs for stream and CLI, 24 for J CLI and fresh. 5,212 rows including warmups, 42 cells. Apply the wider of the paired log and two-pair batch Student intervals. Measure API decode wall and CPU, fresh drop separately, command process wall and CPU, faults and process peak RSS. Record input and teardown separately as in the previous run. The gate uses call time for APIs and process time for CLI. Require complete ordered rows, healthy machine and all eight duplicate intervals entirely within [0.95, 1.05].

Candidate time divided by baseline must satisfy every condition.

1. The upper 95% limit at wd-256 stream 16T is below one, and its point estimate is at most 0.95. This additional five-percent minimum excludes marginal gains even if statistically clear. It applies to this prospective run alone.
2. Across all 16 ordinary wd-256 cells the lower 95% limit is at most one and the point estimate at most 1.03.
3. Across all 16 ordinary Silesia cells the point estimate is at most 1.05.
4. Across all 42 cells median peak RSS is at most 1.10 times baseline.

## Proportionality

The core VM confirmation saved 7.1% and 8.7% at 16 workers in the two layouts. A separate contract screen gave 4.4% with an interval crossing parity. The stage transfer model gives only 4.2%, below the proposed minimum. This is a decision about one implementation with a genuine risk of failure. The Silesia timing concern remains open.

The previous 34-cell protocol needed about ten minutes. Allow fifteen to twenty, with the same 35-minute timeout. The candidate shortens serial Huffman chains and removes bounds and distance decisions from replay. Silesia has far fewer joinable literals. Its setup and surplus storage costs remain. Both parallel paths use these kernels, with different storage and CRC schedules. The CLI includes input and delivery. Single-worker default calls take the unchanged direct route but code placement can still cost time, as seen in the first 0.1.5 qualification. The J layout distinguishes alignment sensitivity. The 10-core and SMT counts constrain different memory and service limits. The four-CPU VM cannot determine those limits or the production layout cost. Prior receipts cover different code, and simulator counts cannot establish hardware speed. The campaign already in progress measures the published release alone.

If approved, use only the reviewed frozen head and the normal ready signal and evidence submission procedure. Preserve the first attempt, including any invalid or refused outcome. Dry check with `just bench-i9-qual-group 1`. The physical recipe identifier is `bench-i9-qual-group`.

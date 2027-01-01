# Contracts and limits

[Page argument](SAFETY.md) · [Tests](data/tests.txt) · [Inherited witnesses](data/extra.txt) · [Reproduction](METHOD.md)

## Byte ownership

All 216 build/cell checks in the breadth test compared the complete byte
stream to verified files. The release, plain hint and shared-touch drivers
also ran a [reuse oracle](ownership.rs) with the same decoder at 2, 4, 10,
16 and 20 workers with explicit 128 KiB chunks. A 12,590,001-byte member
is large enough to activate the intervention with the true hint. It contains
mixed compressible and random data. Each build saw 80 fresh and 80 streaming
trials. Successful bytes, retained prior Vec with an intentionally changed
first byte, distinct live allocation, read-only compressed input and successful
recovery after errors all checked. Each complete sequence of reported errors
was identical. These cases include magic, flags, CRC, ISIZE, oversize and
short hints, cuts, trailing bytes, two members with spill and a damaged second
member. This is evidence for those cases. Concurrent errors in unrelated jobs
can race in the original algorithm too.

[Release](data/base-own.txt) · [Hint](data/hint-own.txt) · [Shared](data/share-own.txt)

## Backing memory and first touch

[Sixty observations](data/mapping.txt) with the output and decoder still alive
on Linux. Each arm used the same output capacity, decoded length plus 323.
For Wikidata the advised interior covered 126 full 2 MiB pages (252 MiB).
For Silesia it covered 100 (200 MiB). In every normal hint and shared sample,
smaps AnonHugePages on VMAs intersecting the returned vector matched that
amount. The baseline and THP-disabled controls had zero. Disabled children
can still show the hg flag. A successful hint alone does not prove promotion.
The system-wide fault allocation delta never exceeded the promoted count in
this grid. It does not measure the number of discarded speculative clear
operations inside the kernel. There is no direct evidence of a large duplication
cost on this VM.

[Seventy-two separate hint tests](data/hints.txt) used a 14,687,153-byte decoded
member with enough compressed bytes to allow the full 32-bit size hint. Sizes
0, 1, true, true + 1, 512 MiB and 4 GiB − 1, unrestricted or with RLIMIT_AS
3200 MiB, 4 and 20 workers on all three builds. All 12 valid results were
exact. All 60 mismatches returned the same ISIZE error and no fresh output.
At 3200 MiB the full 32-bit hint exceeds the limit and the existing allocation
fallback applies. Maximum process peak KiB by build was 32672, 32788 and
32812. This is measured RSS, not a limit on future inputs or virtual size.

## Thread starts remain a hold

[Full pressure grid](data/pressure.jsonl). Three launches per arm and combination
of 4/20 workers, fresh/stream and 13 address-space limits from 10 to 3000 MiB.
The child driver uses the same generated valid member as the ownership check.
Successful bytes are verified outside the limit. OOM means a returned memory
error. Aborts killed the child. No dropped rows.

| Arm | Exact | OOM | Abort | Fresh aborts | Stream aborts |
|---|---:|---:|---:|---:|---:|
| 0.1.5 | 128 | 24 | 4 | 1 | 3 |
| Interior advice | 125 | 25 | 6 | 1 | 5 |
| Shared touch | 127 | 25 | 4 | 2 | 2 |

All 14 aborts were at 20 workers. Both release and selected fresh aborts
report failure allocating an alternate thread stack. Other diagnostics include
TLS registration and small allocations. The five streaming aborts on the
selected executable cannot have executed the new fresh code. The limit also
shifts where allocation fails. The grid establishes neither equal rates nor a
new causal explanation. It leaves the pre-existing [thread-start
problem](https://github.com/lmmx/upigz/pull/98) unresolved here. That repair
has not been incorporated or timed. The Linux hint can have independent
memory effects, including VMA splits, compaction and physical page rounding.
Correctness under ordinary resources does not waive this concern.

## Test coverage

The pinned toolchain passed default and hint-only tests (28 unit, seven CLI,
22 parity and two doc tests each) and shared touch (three more unit tests),
Clippy with warnings denied on all three selections, rustfmt and all-feature
docs. The Rust 1.80 default check passed. The opt-in dependency needs 1.97.
The checked profile used seed 401 over 3,000 generated random cases, with
985 accepted and 1,962 rejected against the oracle. The existing plain-header
filter skipped the other 53. These relatively small generated bodies test the
decoder contract, not large-page coverage. The separate large cases above
exercise advice. The legacy harness checked 99 speculative block starts in
50 streams. The storage-effect witness JSON matched the repository artifact.
The harness initially lacked CMake. With local CMake and ISA-L it built
and completed. Neither the harness nor its optional unchecked kernel is in
the timed or published decoder.

## Independent failure during growth

The earlier mapping and hint tests leave a blind spot. Holding a fully
correct fixed-size Vec does not test subsequent growth. [The valid-input
counterexample](GROWTH.md) closes that gap. At the same 840 MiB limit,
0.1.5 succeeds and both experimental builds fail during spill stitching,
on both layouts and both corpora. No approval for the experimental code.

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

## Rebuild and partial delivery on errors

From a separate checkout and a fresh download of both corpora and the
crate, the timed snapshots reproduced all 18 [normalized load images](data/rebuild.json).
The two builds have different full-file hashes because of debugging data
and build IDs. [The repeated controls](data/recheck) include new copies
of the ownership, forged-size, resize, concatenation and startup screens.
The ownership transcripts agree byte for byte across builds and runs.
All 72 size-hint outcomes repeated. [All 198 concatenation and control
outcomes](data/recheck/spill.txt) matched the first run, as did the
remapping error counts. The Wikidata unrestricted peak again rose from
307.9 to 563.6 MiB with plain advice. Silesia rose from 289.3 to 487.1 MiB.

In contrast, the second [startup screen](data/recheck/pressure.jsonl)
again produced aborts but with different frequencies. These untimed
checks shared the VM with compilation and tests. One baseline child
aborted at four workers under 20 MiB. The other 17 aborts in this grid
were at 20 workers. The numbers do not establish any arm's startup safety.

| Rebuild | Exact | OOM | Abort | Fresh aborts | Stream aborts |
|---|---:|---:|---:|---:|---:|
| 0.1.5 | 124 | 22 | 10 | 7 | 3 |
| Interior advice | 125 | 28 | 3 | 1 | 2 |
| Shared touch | 128 | 23 | 5 | 2 | 3 |

The original and rebuilt grids recorded lengths for failed streaming
calls. Three and seven respectively wrote a prefix before returning an
error. Those two grids verified each success and recorded failure sizes.
They did not retain failed output bytes. For a [separate prefix
test](data/prefix.txt) the parent compared every byte immediately and
saved a [digest](data/prefix.jsonl) for independent replay. It ran 12
launches per arm and mode at both affected settings, 4 workers at 10 MiB
and 20 workers at 20 MiB. All 72 fresh trials returned OOM without output.
All 72 streaming trials failed, with 64 returned memory errors and eight
aborts. Nineteen clean errors and one baseline abort had delivered bytes.
Every captured prefix, from 65,536 to 1,513,883 bytes when nonempty, was
an exact prefix of this valid input's reference. The streaming API allows
partial delivery on failure. A caller must wait for success before
depending on the output. The fresh API returned no partial vector.

The clean [test replay](data/recheck/tests.txt) repeated all three
configurations, including the same 985 accepted and 1,962 rejected
generated inputs. The [legacy checks](data/recheck/extra.txt) matched
the first run after fixing the local CMake Python search path.
On the [restored release](data/recheck/restored.txt), formatting,
28 unit tests, seven CLI tests, 22 parity tests, two documentation tests,
Rust 1.80 checking, Clippy and documentation with warnings denied all passed.

## Performance guards

The [full grid](data/guards.md) covers all nine worker counts. For a
second look, the [separately specified](HISTORY.md) scaling-driver
checks below have 16 mirrored pairs. Each entry is elapsed time with
plain advice divided by elapsed time on the published build. D uses
ordinary layout and J adds branch alignment.

| File and workers | Fresh D | Fresh J | Stream D | Stream J | CLI D | CLI J |
|---|---:|---:|---:|---:|---:|---:|
| Wikidata 1 | 0.9975 | 0.8763 | 0.9790 | 1.0042 | 0.9685 | 0.9629 |
| Silesia 1 | 1.0016 | 1.1587 | 1.0320 | 1.0698 | 0.9567 | 1.0090 |
| Wikidata 16 | 0.7920 | 0.9881 | 1.0588 | 0.9494 | — | — |
| Silesia 16 | 0.9894 | 0.8895 | 0.9276 | 1.0445 | — | — |
| Wikidata 20 | 0.9651 | 0.9801 | 0.9754 | 0.9996 | — | — |
| Silesia 20 | 0.9423 | 0.7986 | 1.0061 | 1.0371 | — | — |

The [pointwise 95% intervals](data/history.txt) all include parity
for the one-worker and streaming checks. At the published 16-worker
streaming peak the Wikidata intervals are 0.929–1.207 and 0.814–1.107.
Silesia one-worker fresh J is a concern at 0.981–1.369. Neither the
unchanged direct source nor these noisy measurements establish
equivalence. Multiworker CLI measurements are in the full grid only.

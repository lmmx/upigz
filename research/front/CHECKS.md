# Correctness and storage

**No advancement.** On the checked workloads the two research decoders produced the same output and errors as the release. Failure-time pool admission does change. The address-space probe also reproduced runtime aborts. None of these checks qualifies a binary on the i9.

## What was compared

* The [screen](GRID.md) required 180 complete file comparisons before collecting timing. Each of 60 cells has the release plus both candidates. The duplicate is the release executable. [Raw check records](data/grid/checks.jsonl).
* [Seed 8129](data/errors.json) covers 3,000 generated files on each source with fresh and streaming APIs at 1, 2, 3, 4, 10, 16 and 20 workers and varied chunk sizes. Across the 1,043 cases valid under the independent miniz_oxide, length and CRC oracle, all 14,602 calls per source matched every byte. Across 1,908 invalid cases there were 26,712 refusals per source in 11 categories without a changed error string or panic. The six-worker-count subset matches the earlier [cursor transcript](data/errors-cursor.json). Raw logs for [release](data/errors-base.txt.gz), [cursor](data/errors-cursor.txt.gz) and [runway](data/errors-cand.txt.gz).
* The other 49 inputs fell outside the plain-header oracle. The comparison there is with 0.1.5 only. The initial test recorded 294 accepted length and CRC results and 392 errors per source. A [second check](headers.py) regenerates those cases, checks those transcripts, then compares files containing every status, length and byte or error with cmp. [Input and frame hashes](data/header-receipts.json) · [totals](data/header-results.txt).
* The [member and writer checks](data/guards.json) include 220 public API calls per source, of which 140 reject bad blocks, member history, reset, size, trailer, header or checksum. They use defaults and a 32 KiB override, including 16 workers. All three [transcripts](data/guards/) agree with the previously archived one. The two layouts each have 60 injected writer failures per source. Every writer runs on its calling thread, checks the prefix, handles short writes and interruptions, propagates the expected error and decodes again with the same object.
* [300 separate CLI calls](data/guards/cli.jsonl) cover status, stderr and output on both layouts. For the [210 rejected calls](data/guards/cli-prefix.jsonl) a second pass also compared the entire output against the correct raw prefix. For instance, on CRC failure the one-worker command already emitted 7,608,985 bytes, the parallel commands 7,634,946, identically for all three sources. [Prefix totals](data/prefix.txt).
* [Private tests and review](REVIEW.md) cover canonical entries, fallback, the bit cursor and overlap. [Independent expansion](data/symbols.txt) used 512 streams with 1,060 speculative origins, 624 short stops and 548 continuations from a separate scratch. It checked 4,112,585 matches, including 985,976 with marker origins. The [cursor](data/test-cursor.log) and [runway](data/test-cand.log) logs include formatting, Clippy with warnings denied, docs, full test and release suites and generic x86-64 library tests. The big-endian representation has a code argument only. This host ran x86-64.

## Live storage on the two inputs

[Serial scratch witness](witness.py) · [all cuts and hashes](data/witness/) · [totals](data/witness.json) · [logical overcopy](TRAFFIC.md).

The tests overwrite spare tape and history entries and the rounded excess of snapshot and literal copies. They compare a length-framed image of live literals, command words and the entire symbolic window at every cut against 0.1.5. A separate scalar expansion verifies the history including overlapping markers. Across the 517 cuts neither the live bytes nor either vector capacity differed for either candidate. The numbers below concern one reused token stream. They do not bound the whole process.

| Input | Cut KiB | Chunks | Largest tape capacity in bytes | Changed capacities per candidate |
|---|---:|---:|---:|---:|
| Wikidata | 256 | 153 | 985,088 | 0 |
| Wikidata | 1024 | 39 | 2,498,560 | 0 |
| Silesia | 256 | 260 | 1,249,280 | 0 |
| Silesia | 1024 | 65 | 4,997,120 | 0 |

The ring remains 192 KiB, tables 10,976 bytes. No larger table, queue or heap reserve was introduced. The [bounds argument](REVIEW.md) covers stripe capacity, stack arrays, overcopy and command extent. Queue slots are finite but neither implementation establishes an input-independent byte bound on expanded data.

## A failed start changes admission

The [first body witness](data/retention.txt) used the production body and the unchanged [pool function](../../src/decode/stream.rs#L167-L179). The [full-block witness](admission.py) goes through the production start, table builder, heuristic, body and an independent zlib check of the fixture. Both use test-only copies and run outside the timed binaries.

1. Decode 4,500,000 zero literals and finalize. The tape has capacity 8,544,256 bytes, with an accepted return to the pool.
2. Reuse it at a 256 KiB chunk setting. Emit 2,136,063 zero literals and encounter a length with an absent distance code. Every version returns the same invalid-distance error. There are no committed command words.
3. The return limit is max(4 × used, 12 × chunk, 4 MiB). Release has length 2,136,063 and limit 8,544,252. It drops the tape by four bytes. Cursor and runway have initialized 2,140,048 bytes because the fast error skips the success truncation. Their limit is 8,560,192, admitting the same allocation. A subsequent start clears the vector and succeeds.
4. This difference holds at all eight starting bit offsets. All three drop the tape at 4,097 bytes below the quarter-capacity boundary. All three keep it on the boundary and one byte above. [Results](data/admission.txt).

The additional live vector length is at most 4,096 on this path, moving the used-length threshold by at most 16 KiB. The consequence can be a whole buffer. This is an **intermediate pool** decision. A separate [end-of-call trim](../../src/decode/stream.rs#L818-L846) also considers committed work, so the witness does not show an extra 8.54 MB of RSS after a public call. There is no claim of a leak or of identical malformed-input storage behavior. Any new design must account for the logical cursor on all failure exits before proposing equivalent retention.

## Process memory

The [memory file](data/memory.json) includes every cell, arm, load, peak, post-call and post-drop observation summary where applicable. Values below are the largest observed process peak in KiB over all five worker counts, both layouts and repeats. These are sample maxima.

| Input | Contract | 0.1.5 | Cursor | Runway |
|---|---|---:|---:|---:|
| Wikidata | stream | 73,984 | 73,848 | 75,804 |
| Wikidata | fresh | 318,532 | 318,544 | 318,524 |
| Wikidata | CLI | 77,780 | 71,812 | 72,796 |
| Silesia | stream | 108,544 | 108,484 | 109,412 |
| Silesia | fresh | 295,784 | 295,904 | 296,032 |
| Silesia | CLI | 108,924 | 108,840 | 109,780 |

The largest cell increase in the geometric mean of process peaks was 0.48% for cursor and 0.44% for runway. Comparing within-cell **maxima** separately raises another concern. Runway Wikidata stream 16 J peaked at 72,048 vs 69,136 KiB (+4.21%). The largest post-call observation there was 72,396 vs 69,472 KiB. After drop, Wikidata stream 20 D and J maxima were 3.87% and 3.30% higher too. The clocks use separate samplers. Those maxima need not come from the same call. Cursor’s largest peak ratio of maxima was 1.026.

## Address-space failures

[Raw pressure outcomes](data/guards/pressure.jsonl). D CLI integrity test only. Two inputs, five worker counts and compressed size rounded up plus 3, 12, 28 or 64 MiB. First trial kept at each limit. The 40 outcomes per source include asynchronous runtime startup and are too few to estimate abort rates.

| Source | Success | Handled memory error | SIGABRT |
|---|---:|---:|---:|
| 0.1.5 | 16 | 22 | 2 |
| cursor | 16 | 24 | 0 |
| runway | 16 | 22 | 2 |

Release aborted registering a TLS destructor on Wikidata 20 at 51 MiB and Silesia 20 at 78 MiB. Runway aborted at 78 MiB on Silesia 10 during TLS registration and 16 during alternate-stack allocation. These outcomes are consistent with the independent worker-start problem. Cursor’s zero in this sample provides no evidence of a repair. No source from [#98](https://github.com/lmmx/upigz/pull/98) was included and none of these outcomes tests #98.

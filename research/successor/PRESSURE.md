# Address-space pressure blocks a safety claim

**Open on 0.1.5 and 7e6f521.** Preserve these as a separate reliability finding for the Coordinator. The initial candidate check failed. Do not advance the candidate on the strength of baseline failures.

## Initial guard

Run the exact ordinary CLI in test mode on each gzip, with 1, 4, 10, 16 and 20 workers. Set both soft and hard Linux `RLIMIT_AS` to the rounded-up input size plus 3, 12, 28 or 64 MiB. This limits process virtual address space, including anonymous mappings and thread stacks. Peak resident memory in [the ordinary calls](RESULTS.md) answers a different question. No wall or CPU time was sampled here.

[All 80 launches](data/limits.csv). Both builds completed 16 of 40. Published 0.1.5 returned an out-of-memory error on the other 24. The candidate returned 22 such errors and aborted twice, on Wikidata at 16 workers and 51 MiB and Silesia at 20 and 78 MiB. Both diagnostics name the standard library's alternate signal stack allocation. The checker rejects signals. Its assertion failed.

## Attribution

[Decision before attribution](https://github.com/lmmx/upigz/pull/2#issuecomment-8269234982). Keep just the failing settings, with 20 untimed pairs at each, alternating which build runs first. [Every exit, diagnostic, pair and binary hash](data/pressure/calls.jsonl). Each row below totals 20. Error text can interleave across threads. Classify an alternate stack diagnostic first, then a thread-local destructor message, then an otherwise unlocated allocation failure.

| File | Workers | Limit MiB | Build | Clean OOM | Alternate stack abort | TLS abort | 41-byte allocation abort |
|---|---:|---:|---|---:|---:|---:|---:|
| wd-256 | 16 | 51 | 0.1.5 | 19 | 1 | 0 | 0 |
| wd-256 | 16 | 51 | 7e6f521 | 17 | 2 | 1 | 0 |
| Silesia | 20 | 78 | 0.1.5 | 15 | 2 | 1 | 2 |
| Silesia | 20 | 78 | 7e6f521 | 15 | 2 | 0 | 3 |

Both exact CLIs reproduce the same alternate stack failure at both limits. The two earlier candidate aborts remain in the first guard. Selecting these limits for diagnosis and repeating them under varying allocation orders cannot estimate deployed incidence or prove the two builds equivalent.

One further traced launch per arm and case, kept separate. Both Wikidata calls returned OOM. Both Silesia calls aborted. [Base](data/pressure/silesia-base.strace.gz) reported a TLS destructor failure interleaved with a 544-byte allocation error. In the [review trace](data/pressure/silesia-review.strace.gz), parent 659227 receives success creating thread 659266. That thread finds no existing alternate signal stack, then gets ENOMEM on a **12,288-byte** `MAP_STACK` mapping. The same thread reports the failed alternative stack at `std/src/sys/pal/unix/stack_overflow.rs:230` and receives SIGABRT. See the sequence with the following command.

```sh
gzip -dc research/successor/data/pressure/silesia-review.strace.gz | grep -E '^659266 |^659227 .*659266'
```

[Finder](../../src/decode/finder.rs#L279) uses [the common helper](../../src/decode/mod.rs#L212). [Bounded streaming](../../src/decode/stream.rs#L742) also spawns workers. Both paths set a 256 KiB thread stack and handle a refused spawn. A child can fail during runtime initialization **after** creation, before its own decoder closure. Earlier workers can already be allocating. These paths, heap reservations and worker counts have the same source on both builds. Layout, mapped executable size and the order of allocations can still differ. The other 41-byte failures have no call-site evidence. They remain unresolved. This finding does not show a failure of the checked packet span or literal reservation.

An isolated repair would have to address both stages of worker creation and errors inside the runtime. A successful speculative reserve followed by a free cannot guarantee capacity for a future child. Keep that question separate from decoder qualification, with an independent safety decision. No allocator change, queue change, new unsafe code or exception to error handling here.

## Replay

Use the original sources, binaries and input setup in [METHOD.md](METHOD.md). The first command below reads the archives only. The remaining commands are the diagnostic invocations in order. The first guard intentionally exits nonzero on any abort. Preserve its output even on failure. The exact failure count can vary with launch order, host and available address space. Never use the later rows to replace the first ones.

```sh
R=research/successor
python3 "$R/pressure.py" "$R/data/pressure"
python3 "$R/limits.py" "$S" > "$S/limits.csv"
python3 "$R/pressure.py" "$S/pressure" "$S"
```

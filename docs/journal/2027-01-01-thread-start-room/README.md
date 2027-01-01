# A thread that can't start no longer aborts the process

The repair of the abort that 0.1.4 and 0.1.5 share under a limit on address space (`RLIMIT_AS`). Its rule was
[posted before its data](https://github.com/lmmx/upigz/pull/2#issuecomment-8269712424). Everything here was measured on the research
host, a shared 4-CPU cloud machine. Nothing ran on the i9.

## Cause

On 64-bit glibc a thread's first allocation maps 128 MiB of address space and keeps an aligned 64 MiB of it, its arena. Twenty threads ask
for more than 1 GiB, however little the decode needs. Under a limit they use it up, and then either an ordinary allocation is refused (a clean
error), or a thread that has just been made can't get its signal stack (the standard library panics outside any `catch_unwind`) or register a
destructor (glibc aborts).

The [first report](https://github.com/lmmx/upigz/pull/2#issuecomment-8269646536) had it at 51 and 78 MiB. It reaches 900 MiB on 20 threads.

## Repair

`src/decode/room.rs`: before starting threads, reserve what they need and give it straight back. If that is refused, count the room in
64 MiB pieces and start as many threads as fit. A stretch with no room for two workers is decoded on the calling thread, in one pass. There
is no `unsafe`, no dependency and no change of allocator.

It is a check and not a promise: another part of the program can take the room in between.

With 64 MiB a thread in place of 128, 20 threads still reported no memory in 2 of 12 launches at 700 MiB and 7 of 12 at 900.

## Results

The command's `-t` on 2, 4, 10, 16 and 20 threads under 15 limits from 44 to 3000 MiB, on wd-256 and Silesia, 20 launches a cell and 3,000
an arm ([`limits.py`](limits.py)). The first grid ran the first version (`022edec4`). The second ran the final one (`99c5d7a2`), which decodes
on the calling thread where there is room for only one worker.

| Grid | Build | Decoded | Clean error | Aborted |
|---|---|---:|---:|---:|
| [First](limits-run1.csv) | 0.1.5 | 1,227 | 1,562 | **211** |
| | Repair | 2,500 | 500 | **0** |
| [Second](limits-run2.csv) | 0.1.5 | 1,242 | 1,558 | **200** |
| | Repair | 2,500 | 500 | **0** |

- **No aborts,** and no cell lost that 0.1.5 always completed. The rule's first three gates pass on both grids.
- **The 500 errors are Silesia at 60 MiB or less.** Its compressed file alone is 65 MiB, so no number of threads would help.
- **Output:** one more launch in each cell wrote its output, and every one that succeeded was exact. The test suite passes.
- `tests/room.rs` decodes by both routes under 11 limits. It fails on 0.1.5.

## Time without a limit

The first version against 0.1.5, 24 mirrored pairs a cell on wd-256. Above 1 is slower:

| Route | Threads | Ratio |
|---|---:|---:|
| Streaming | 4 | 1.0057 [0.9980, 1.0136] |
| Streaming | 20 | 1.0170 [0.9979, 1.0369] |
| Fresh | 4 | 1.0098 [1.0015, 1.0180], **flagged** |
| Fresh | 20 | 1.0135 [1.0018, 1.0256], **flagged** |

([`pairs.py`](pairs.py), [`control.py`](control.py) and [`time_one.rs`](time_one.rs) hold the method.) A diagnostic of 40 pairs a cell followed, with a byte-identical copy of 0.1.5 and a build that never asks for the room:

| Route | Threads | Copy of 0.1.5 | Never asks | Repair |
|---|---:|---:|---:|---:|
| Fresh | 4 | 1.0060 [0.9976, 1.0154] | 0.9982 [0.9883, 1.0085] | 1.0026 [0.9939, 1.0113] |
| Fresh | 20 | 1.0076 [0.9970, 1.0190] | 0.9986 [0.9883, 1.0097] | 1.0029 [0.9908, 1.0152] |
| Streaming | 4 | 1.0064 [0.9989, 1.0142] | 0.9981 [0.9905, 1.0062] | 1.0061 [0.9972, 1.0149] |
| Streaming | 20 | 1.0138 [1.0019, 1.0257] | 1.0058 [0.9950, 1.0176] | 1.0200 [1.0101, 1.0299] |

The copy reads as slow as the repair in most cells, so a difference of this size can't be told from none here. The two flags and the
20-thread streaming figure are not cleared by that. Asking costs 4 to 11 µs, twice a decode. Only the i9 can settle a loss of about 1%.

## Time under a limit

Fewer threads are slower. The command on 4 threads, wd-256, the median of 7:

| Limit, MiB | 0.1.5, ms | Repair, ms |
|---:|---:|---:|
| 100 | 122 | 281 |
| 300 | 123 | 280 |
| 600 | 117 | 118 |
| 1000 | 120 | 117 |
| 3000 | 120 | 110 |

0.1.5 completed those 4-thread runs, so there the repair is a loss of speed. It is the price of not failing elsewhere: 4 threads are given their
full number from about 600 MiB more than the compressed file, and 20 from about 2.7 GiB more.

## Not covered

- **Time of the final version without a limit** was only checked in the table above, not in pairs. Its change is reached only when room is short.
- macOS, Windows and musl: the check runs there with a smaller figure for the allocator (2 MiB a thread), and wasn't tried under a limit.
- A program that takes address space on other threads while upigz starts its own.
- The fresh route under limits is covered by `tests/room.rs` (11 limits), not by the grid, which runs the command.

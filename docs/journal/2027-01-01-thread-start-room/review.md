# Review of the thread-start room check, head c2a4d152

Source tree 567f137e, against the published 0.1.5 source (tree e41cd979).

## Verdict: PROCEED WITH CHANGES

No correctness, memory-safety or deadlock fault was found, and the repair does what it is for. The changes asked for are to the wording (findings 1 to 3). Finding 1 is a real loss of threads in a setting where 0.1.5 had no problem: accept and document it, or fix it. It is not a reason to hold the release on correctness.

## Findings

### 1. Medium: the check asks for memory that is charged, where the thread's arena is not (`src/decode/room.rs`, `reserve`, `ARENA`)

glibc maps an arena with no access and makes only its used part writable. The check reserves the same 128 MiB a thread as writable memory. A limit that counts only writable memory therefore refuses the check where the threads would have started.

Measured with a limit on data (`ulimit -d`), no limit on address space, on the 256 MiB file. The figure is the most threads seen while streaming, the caller included:

| `ulimit -d`, KiB | Asked for | 0.1.5 | This head |
|---:|---:|---:|---:|
| 2,000,000 | 20 | 21 | 21 |
| 600,000 | 20 | 21 | 7 |
| 400,000 | 4 | 5 | 3 |
| 400,000 | 20 | 21 | 3 |
| 200,000 | 4 | 5 | 1 |
| 200,000 | 20 | 21 | 1 |

Every one of those decodes succeeded in both builds (one launch each). So the change turns a parallel decode into a single-threaded one there, with nothing gained in these launches.

Strict overcommit (`vm.overcommit_memory=2`) charges in the same way, so a machine near its commit limit should lose threads too. That is reasoning, not a measurement: the setting is machine-wide and this machine is shared.

The documentation speaks only of a limit on address space. Either say that any limit on memory the system counts (a data limit, strict overcommit) can lower the thread count, or make the check apply only where address space is what is short.

### 2. Low to medium: while it counts, the check takes the room itself (`room.rs`, `free_up_to`)

When the first request is refused, the check holds every 64 MiB piece it can get at the same time, for as long as counting takes. Less than 64 MiB is then left for the rest of the process, including another decoder's running workers and the program's own threads. An allocation they make in that moment can be refused where nothing was refused before. `ASKING` does not help: it orders the askers, and not the threads that are already starting.

I could not make it fail. See "Residual race" below for the counts. The module comment's "another part of the program can take the room in between" gives only one direction; it should add that the check can briefly take room from the rest of the program.

### 3. Low: wording that claims too much

- `CHANGELOG.md`: "no longer aborts the process when a thread can't start" is absolute, while `room.rs` says "a check and not a promise". Suggest "upigz now checks for room first", plus a sentence that a program using address space on other threads can still meet the failure.
- `tests/room.rs`, first line: "must never take the process with it" has the same fault.
- `room.rs`: "costs address space for a moment and no memory" is not true of a process that has locked its future mappings (`mlockall(MCL_FUTURE)`), where the reservation would be filled in. By reading, not tested.
- `room.rs`, `PEAK`: "the arenas that are there already" is an estimate. glibc caps the number of arenas, the program's own threads can take over idle ones, and a worker's arena is released only as the thread exits, slightly after `RUNNING` can fall.

### 4. Low: the tests hold the main fix and none of its refinements

With `if reserve(most).is_some()` replaced by `if true`, `tests/room.rs` fails at 160 MiB. These seven mutants survive the library's unit tests and `tests/room.rs`, one run each:

| Mutant | Does it matter? |
|---|---|
| `others` = 0 (no `STARTING` term) | Yes. It is the head commit's own change, and no test holds it |
| `arrived` leaves `STARTING` unchanged | Yes. The count then grows for the life of the process, and would in the end cut threads with no limit set |
| `RUNNING` not given back on drop | Somewhat. The idle credit is lost for good, so later decodes under a limit get fewer threads |
| `idle` = 0 | Somewhat, the same effect |
| `ARENA` 64 MiB | Somewhat. The journal reports errors at 700 and 900 MiB with it |
| `want.min(2)` to `want.min(1)` | No, speed only |
| `refused` = false in `fresh.rs` | No, speed and buffers only |

A cheap test in a process of its own would hold the second and third: after several decodes, `STARTING` and `RUNNING` are 0. It need not hold the release.

### 5. Information: which error is reported can change under a limit

When a file has several faults, or a fault and a failing writer, the calling thread meets them in file order and the pipeline may not. In the runs where I also decoded on one thread with 0.1.5, all 32 differences with room for 0 or 1 gave exactly its one-thread error. 0.1.5's own choice also varies between runs when the writer fails. The documentation promises no particular one.

## Checked and found sound

**The fallback on the calling thread.** I built a copy whose room was forced to 0, 1, 2 or a random count, with overflow and debug checks on, and compared it with 0.1.5 on random good, cut, bit-flipped and spliced files, on 2, 3, 4 and 20 threads by both routes, some with a failing writer.

| Room | Comparisons | Different errors |
|---|---:|---:|
| 0 | 7,600 | 29 |
| 1 | 7,600 | 18 |
| 2 | 7,600 | 7 |
| Random | 7,600 | 10 |
| As shipped | 10,000 | 2 |

- No output differed where both succeeded, no file was accepted by one build and refused by the other, and where a decode failed, what one build had written was always a prefix of what the other had.
- In the 8,000 shipped comparisons without failing writers, no error differed. The 2 differences were in the 2,000 with them.
- The forced builds pass all of `tests/parity.rs` (22) and `tests/cli.rs` (7) at 0, 1 and random.
- Four of the 32 unit tests fail at 0 and at 1, and three at random. They assert that a worker ran, that pools were filled or how many chunks were kept. None reports wrong output.
- `tests/room.rs` fails with a random count, as it should, since that ignores the room.
- The stop bit, window, CRC and `SEVERAL_MEMBERS` are right by reading: the fallback passes the stretch's first and last starts to the routine that already decodes a one-chunk stretch, and the several-members refusal comes before any stretch is decoded.

**The accounting,** by reading. `STARTING` is raised before any thread is spawned. A thread lowers it once, and `Drop` takes back what never arrived (a failed spawn, or an unwinding loop). `Room` outlives the thread scope on every route. A poisoned lock is taken over. The sums saturate, 1,024 threads on a 32-bit target included. The lock is not held while threads run, so a nested decoder cannot deadlock on it. I found no path that lowers the thread count for good with no limit set.

**The ordinary path.** When all the room is granted, `threads` is passed on unchanged, so pools and chunks are as in 0.1.5. Peak thread counts while streaming, with no limit, are the same as 0.1.5's at 2, 4, 10, 20, 200 and 1,024 threads asked for (one launch each). The only added work I see is the check. At 1,024 threads on this 16 GB machine, a trace of one launch shows two whole requests refused with no limit set, so the count in pieces runs there on an ordinary decode too; I did not time it.

**The suite,** unmodified: 32 unit, 7 command, 22 parity, 1 room and 2 documentation tests pass.

**No `unsafe`, no allocator change, no new dependency,** and the crate builds on Rust 1.80.0.

## Residual race

What can still go wrong after room is granted: the program, or another decoder's buffers, takes the address space before the threads start; the idle credit counts an arena that someone else now has; or finding 2. The result is a clean out-of-memory error or, if what is left is too small for a signal stack, the old abort.

Attempts to provoke it on this head, with no abort and no error:

- One, two and four decoders on 20 threads, 10 decodes each, 30 launches a cell at 300, 700 and 1500 MiB (3000 too for one decoder). The time limit cut the larger cells for two and four decoders. 0.1.5 aborted in up to 30 of 30 launches in the same grid.
- Four decoders, 60 launches a cell, both routes, at 200 and 500 MiB. Larger limits were not reached.
- Three decoders on 8 threads, 300 decodes each, 12 launches a cell: streaming at 150 to 600 MiB, fresh at 150 to 450. About 75,000 decodes.
- One decoder while the program's own thread started threads or allocated 1 or 40 MiB in a loop: 120 launches.
- The program's own threads taking over the idle arenas before a second decode: 70 launches.

So it is rare, and far rarer than in 0.1.5. It is not shown to be impossible.

## Platforms

- **glibc, 64-bit, default overcommit:** tested. One request larger than the machine's memory is refused there even with no limit, and the count in pieces then finds the room.
- **Everything else is by reading only.** musl, macOS, Windows and 32-bit use 2 MiB in place of the arena. On Windows the reservation is committed for a moment: about 190 MiB for 20 threads, 6 GiB for 1,024. On 32-bit a large thread count can hold most of the address space for a moment (finding 2).
- **A custom global allocator** is asked in place of the system. One that keeps or fills large blocks would make the check cost real memory.

## Not checked

- Speed: no timing was taken, as the machine was shared.
- Any platform but this one, strict overcommit, Miri and a custom allocator.
- The journal's own grids and ratios were not run again.
- Silesia was not decoded.

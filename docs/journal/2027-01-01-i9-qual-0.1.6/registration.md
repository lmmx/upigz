# Registration: 0.1.6 against published 0.1.5 on the i9

**1 January 2027 · adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** The rules below are frozen before any
i9 timing. The sources are pinned in `bench/qual_0_1_6/pin.json`, and the whole recipe in `bench/i9-qual-0.1.6.frozen`.

## Question and decision

0.1.6 holds two changes to 0.1.5. Is it faster with one worker in every contract, and nowhere worse than the policy allows?

| name | source |
|---|---|
| `base` | published 0.1.5, from crates.io |
| `direct` | 0.1.5 with the new one-worker decoder (`src/decode/direct.rs`) |
| `cand` | `direct` with the thread-start repair of #98: what 0.1.6 would be |

The four gates are read twice, for `cand` and for `direct`, each against `base`. The release is settled now:

- **`cand` passes:** it is released as 0.1.6.
- **`cand` fails only `primary_no_loss`:** the policy's one re-run follows, whatever `direct` did: the same recipe and sources, once. **The re-run then
  decides alone,** as in 0.1.5's rule: a source passes if it passes all four gates there, in every cell. `cand` is released if it does; failing that,
  `direct` if it does; else nothing. The scorer may print `re-run` again; there isn't one.
- **`cand` fails any other gate:** it is refused and #98 waits. `direct` is then judged the same way: it is released if it passes, and gets
  the one re-run if it fails only `primary_no_loss`.
- **INVALID or REFUSED:** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all.

Every receipt is kept and published.

## What is timed

- **Files:** `wd-256` (primary) and `silesia` (secondary), 0.1.5's own files and digests. Both again as gzip members of 65,280
  bytes each, BGZF's size, which the recipe makes with gzip 1.15 and checks by digest.
- **Contracts:** `stream` (`decode_to` a writer), `fresh` (`decode` into a new buffer) and `cli` (the command, launch to exit).
- **Workers:** 1, 4, 10, 16 and 20. The small members run at one worker, in `stream`.
- **Layouts:** D (`-C target-cpu=x86-64-v3`) has all three sources. J, the same with branches kept off 32-byte boundaries, has `base` and
  `cand`. **D decides time.** J shows whether a result is an accident of code placement, and its memory is gated.
- **Rivals, with one worker, in the same rounds:** libdeflate 1.27 (`fresh`, `cli`; it has no streaming API), ISA-L 2.32.1 and gzippy
  1.1.2 (all three). They are the 0.1.5 comparison's own programs, by digest. Each verifies CRC-32 and size.
- **Order:** fixed shuffles, each run forwards and then backwards. 32 such pairs in every cell.
- **Reading:** geometric means and 95% intervals, by 0.1.5's own code.
- **First:** all 172 distinct outputs are checked by SHA-256.

## Gates

Times are over `base`'s, so below 1 is faster. Gates 2 to 4 are 0.1.5's, unchanged in rule, over this run's cells.

1. **`primary_gain`:** on `wd-256` with one worker, the interval lies below 1 in each of the three contracts.
2. **`primary_no_loss`:** in all 15 `wd-256` cells, the interval's lower end is at most 1 and the estimate at most 1.03.
3. **`secondary_bounded`:** in all 15 `silesia` cells and both small-member cells, the estimate is at most 1.05.
4. **`memory_bound`:** in every cell of both layouts, median peak memory is at most 1.10 of the baseline's.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and every A/A interval lies within
[0.95, 1.05]. In D each file and contract has one A/A at 1 worker and, except for the small members, one at 10. J has one at 10.

**A true tie fails gate 2 about once in 40 cells.** With 12 parallel cells that neither change is meant to alter, one false flag is
likely enough (up to about 1 in 4) that the re-run rule is written here, not after the data. 0.1.5 met exactly this.

**32 pairs everywhere,** where 0.1.5 had 24 in `fresh` and layout J: resampling its A/A pairs, 24 left about a 10% chance that noise alone
made this run INVALID, and 32 leaves about 2%.

**Reported, and never a gate:** the repair's own effect (`cand` over `direct`, every D cell; at one worker that code isn't reached, so there it is a
control for code placement), upigz against each rival, layout J's times, and CPU time.

## What is known before the run

- **Cloud machines only.** `direct` takes about 0.82 to 0.87 of 0.1.5's time with one worker on the two files, and 0.92 to 0.97 on BGZF-size members.
- **The small-member cells are here because the first candidate failed them.** `8010a06f` sent each member's first 32 KiB down its slow path, and
  BGZF-size members took 1.28 to 1.40 of 0.1.5's time. `c7cdf3a` gives that prefix a fast loop.
- **Still slower, and not gated:** members or flushed blocks under about 4 KB, up to 1.5 times, because the new table costs more to build. Neither is
  in the policy's corpora. It goes in the release notes.
- **Reviews:** [the decoder](source-review.md) and [the repair](../2027-01-01-thread-start-room/review.md): PROCEED, the second with changes, since made. [This recipe](recipe-review.md) was held for its re-run rule, since corrected.
- **Correctness, errors and writer recovery** are settled by tests and by those reviews, not by this run.

## Cost (policy §4a)

**About 30 minutes expected, with a limit of 50.** 0.1.5's receipts give about 25 minutes of timing for this schedule, and the builds and checks add 5. Since it may pass 30:

1. **The decision:** the release, by the list above.
2. **Why each condition:** one worker is the change, in three contracts that share its loop but not its buffers. The parallel cells run #98's new code, and `direct`'s first
   stretch. J is there because this loop's speed moved with placement on the cloud machine.
3. **Why nothing cheaper:** the cloud machine has 4 virtual CPUs and couldn't separate #98's cost from 1%. One run for both changes costs less than two.

The untimed check is `just bench-i9-qual-0-1-6 1`.

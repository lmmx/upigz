# Registration: direct-length tokens and slab input, together and alone, against published 0.1.9 on the i9

**2 January 2027 · adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2, §4a).** [Its review](review.md) came before the freeze. The rules and forecasts below are frozen before any i9 timing. The sources are pinned in `bench/qual_0_1_10_both/pin.json`, and the whole recipe in `bench/i9-qual-0.1.10-both.frozen`.

## Question

Two independent changes wait for the i9. Is the source that holds both faster than 0.1.9, does each earn its place, and is nothing worse than the policy allows?

| change | what it does | where its code runs |
|---|---|---|
| `p1` ([123](https://github.com/lmmx/upigz/pull/123)) | The first pass decodes a match's length in one table lookup instead of two, and writes tokens into slices | every contract above 1 worker |
| `slab` ([122](https://github.com/lmmx/upigz/pull/122), corrected in [124](https://github.com/lmmx/upigz/pull/124)) | The command reads a file of 4 MiB or more in small reused pieces, on the decoder's threads, as they decode | `cli` above 2 workers |

| name | source |
|---|---|
| `base` | published 0.1.9, from crates.io |
| `cand` | both changes, `af68958f` |
| `p1only` | `7f5e83e3`, exactly as published on 123 |
| `slabonly` | `9e218efd`: `fabd6edb` from 122, with 124's corrections |

`cand` over `slabonly` is `p1`'s own effect, and `cand` over `p1only` is `slab`'s. In `cli`, each is timed alone in every cell where the other's code runs. In `stream`, both are timed alone on `wd-256` at 4, 10 and 20 workers. Elsewhere `p1only` has the candidate's figure, because it runs the same code, and `slabonly` has none above 1 worker, because it runs 0.1.9's.

## The run of `p1` alone that was already under way

[123's own recipe](https://github.com/lmmx/upigz/blob/62cfad463be06e5f777334af9bac17a71aca9c4e/docs/journal/2027-01-02-i9-qual-0.1.10/registration.md), `bench-i9-qual-0-1-10`, started on the i9 at 01:34 UTC, while this one was being written. This paragraph was written before its result was posted, and the gates here were frozen at `33efbb6d` before that too. Its limits for `p1`'s gain are the ones used here.

- **It passes:** it is evidence for `p1` alone. It doesn't release 0.1.10, because the owner asked for both changes if the pair passes. This run still decides.
- **It refuses `p1`,** by its own rule and after its own re-run if it has one: neither `cand` nor `p1only` is released, whatever this run says of them. `slabonly` is, on the terms of step 3.
- **It asks for its re-run:** this run is that evidence too. `p1` is refused if a cell that it flagged is flagged here again for `p1only` or, where `p1only` isn't timed, for `cand`.
- **It is INVALID or REFUSED:** it decides nothing.

Both results are published side by side.

## What ships

The scorer applies these in order:

1. **Every gate passes for `cand`, and both changes show their gains:** `cand` is released as 0.1.10.
2. **Both show their gains, and only `own_no_loss` or `primary_no_loss` fails:** the policy's one re-run follows, the same recipe and sources, once.
3. **Anything else fails:** `p1only` is released if it shows its gain and passes the other gates itself, and if not, `slabonly` on the same terms. The change left out is refused as it stands.
4. **Neither does:** nothing is released from this run.

**In the re-run,** `cand` is released if both changes show their gains again, no cell flagged the first time is flagged again, every primary estimate is at most 1.03, and the other gates pass. A cell flagged for the first time there, at or under 1.03, is published and doesn't refuse. If `cand` is refused, a source from step 3 is released only if it passes step 3 in both runs. The scorer may print `re-run` or `FAIL` there; this paragraph decides. Without a valid re-run, step 3 is applied to the first run, whose result for it is already in `report.json` as `fallback`.

**INVALID or REFUSED** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all. That is apart from the re-run.

Every receipt is kept and published, with both runs' estimates side by side if there are two.

## What is timed

- **Files:** `wd-256` and `wd-race` (primary). `silesia`, `long-runs`, both corpora as members of 65,280 bytes and of 1 MiB, and `wd-256` as ISA-L writes it (secondary).
- **Builds:** `d` is the crate's own profile for `x86-64-v3`. `g` is an ordinary program that depends on the library.
- **Order:** fixed shuffles, each run forwards and then backwards. 32 such pairs in every cell, and 48 for `g` on `wd-256`.
- **Reading:** geometric means and 95% intervals, by 0.1.5's own code.
- **First:** every distinct output is checked by SHA-256.

| contract | build | files | workers | why |
|---|---|---|---|---|
| `stream`, `fresh`, `cli` | `d` | `wd-256`, `silesia` | 1, 2, 4, 10, 16, 20 | The policy's table |
| `stream`, `fresh` | `g` | `wd-256`, `silesia` | 4, 10, 20 | `p1` is new decoding code, and the ordinary build compiles it differently |
| `stream`, `cli` | `d` | `wd-race` | 20 | A longer file. The slabs' memory matters most there |
| `stream`, `fresh` | `d`, `g` | `long-runs` | 4, 10 | Almost every match has 33 to 40 literals before it, and `p1` changes how literals are written |
| `cli` | `d` | `long-runs` | 10 | The same through the slabs |
| `stream` and `cli` | `d` | members of 65,280 bytes and of 1 MiB | 4, and 10 for 1 MiB in `cli` | `p1` builds a table for each block. `slab` hands these to the whole-file decoder, and 1 MiB members are its weakest case on the cloud machine |
| `cli` | `d` | `wd-256` by ISA-L, level 2 | 4, 10 | Another writer's blocks. An earlier form of `slab` lost 14 to 16% on ISA-L files |
| `cold`: `cli`, the file dropped from the cache before each launch | `d` | `wd-256`, `silesia` | 10 | `slab` changes when the file is read |

`silesia` as small members is timed in `cli` alone. The ISA-L file's compressed bytes depend on the processor, so it is checked by what it decodes to.

**If a file can't be dropped from the cache,** the `cold` cells are reported as not measured, and the rest decides.

## Gates

Times are over `base`'s, so below 1 is faster.

1. **`p1`'s gain:** streaming `wd-256`, in `d` and in `g`. At 4 workers the estimate is at most 0.97 and the interval lies below 1. At 10 and 20 the interval lies below 1.
2. **`slab`'s gain:** `cli` on `wd-256`. One of these, because the policy counts a memory gain as a gain:
   - at 4 and at 10 workers, the interval lies below 1;
   - at 4, 10 and 20 workers, peak memory's interval lies below 0.90.
3. **`own_no_loss`:** in every cell of `wd-256` and `wd-race` except the `cold` one, each change's own effect is at most 1.03. Where its code runs, the interval's lower end is also at most 1. So one change's gain can't hide the other's loss.
4. **`primary_no_loss`:** in the same cells, the source over `base` is at most 1.03, and where its code differs from 0.1.9's, the interval's lower end is at most 1.
5. **`long_runs`:** in every `long-runs` cell, the estimate is at most 1.03.
6. **`secondary_bounded`:** in every other cell, the estimate is at most 1.05.
7. **`memory_bound`:** in every cell, median peak memory is at most 1.10 of `base`'s.

Gains are each change's own effect for `cand`, and over `base` for a source with one change.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and every A/A interval lies within [0.95, 1.05]. The `cold` cells' A/A is reported and doesn't gate.

**12 GB/s streaming and 10 GB/s from the command,** on `wd-256` at 20 workers, are forecasts. They are reported beside the verdict and gate nothing.

## Forecast for the i9

`cand` over 0.1.9 on `wd-256`, in `d`:

| workers | `stream` | GB/s | `cli` | GB/s | `slab`'s own effect on `cli` |
|---|---|---|---|---|---|
| 4 | 0.945 (0.92 to 0.97) | 4.8 from 4.54 | 0.90 (0.85 to 0.97) | 4.5 from 4.02 | 0.94 (0.90 to 0.98) |
| 10 | 0.950 (0.92 to 0.98) | 10.5 from 9.97 | 0.85 (0.78 to 0.95) | 9.2 from 7.83 | 0.89 (0.82 to 0.98) |
| 20 | 0.945 (0.91 to 0.98) | 12.5 from 11.81 | 0.82 (0.76 to 0.97) | 10.7 from 8.79 | 0.87 (0.80 to 1.02) |

- **`p1` in `stream`, `fresh` and `g`** is forecast as in 123's registration, from its instruction counts: 0.92 in `g`, and 0.965 on whole output in `d`.
- **`slab`** is 122's estimate of the milliseconds saved, widened towards what the cloud machine shows.
- **Memory in `cli`:** 0.5 of 0.1.9's at 4 workers on `wd-256`, 0.4 to 0.7 elsewhere on single members.
- **1 MiB members in `cli`, 10 workers:** 1.02 (0.98 to 1.05). This is the likeliest gate to fail.
- **ISA-L's file:** 0.97 (0.93 to 1.02).

The ranges are judgement, not computed.

## What is known before the run

On 4 processors of a cloud machine, the final sources, paired, `cli` in Cargo's release build:

| file | workers | `cand` over 0.1.9 | peak MiB |
|---|---|---|---|
| `wd-256` | 4 | 0.975 [0.955, 0.996] | 66 to 34 |
| `wd-256` | 2 | 1.030 [0.986, 1.076] | 46 to 47 |
| `silesia` | 4 | 0.937 [0.900, 0.975] | 102 to 43 |
| ISA-L, level 1 | 4 | 0.974 [0.946, 1.003] | 115 to 29 |
| members of 1 MiB | 4 | 0.998 [0.947, 1.052] | 61 to 62 |
| members of 1 MiB | 10 | 1.035 [1.026, 1.043] | 66 to 70 |

- **`p1` didn't show in the command there:** `cand` over `slabonly` at 4 workers is 1.006 [0.987, 1.024]. Its streaming gain is 123's own measurement, 0.951 in `d` and 0.899 in `g`.
- **Known cost, not timed here:** a 7 MB file that is a single block takes 1.36 to 1.39 of 0.1.9's time, about 20 ms. No corpus class of the policy has such files.
- **Correctness:** the crate's tests, and 668 damaged, cut, joined and long-header files against 0.1.9 on the final sources with no difference.
- **Reviewed by a session that wrote neither change:** proceed on correctness and memory safety, for `af68958f` and `9e218efd`. It first held an earlier `slab` for refusing a valid file, now fixed and tested. Its 1,740 random files and damage cases, and 27,354 small files of random codes, gave 0.1.9's status and output. In 81 of those, two faults race and the message varies, as it does in 0.1.9.
- **More memory in one known case:** a short block and then a 60 MB one peak at 410 to 440 MiB, from 338.
- **Not tested:** macOS, a slow disk, and a file that changes while it is read.
- **No i9 figure for any of the three sources had been posted** when this was written.

## Cost (policy §4a)

**About 32 minutes expected, with a limit of 60:** 15,264 samples. At 0.1.9's own i9 speeds they decode for 18 minutes, where its 11,339 took 13 of a 20-minute run.

1. **The decision it changes:** which of three sources is released as 0.1.10, or none.
2. **Why each condition is there:** the last column of the table. The sources with one change run only where that separates the two.
3. **Why cheaper evidence won't do:** the cloud machine has 4 processors, so it can't show 10 to 20 workers, and two copies of one build differ there by up to 9%. Two separate runs would take longer, and neither would measure the source that ships.

The untimed check is `just bench-i9-qual-0-1-10-both 1`.

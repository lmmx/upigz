# Registration: three changes together against published 0.1.7 on the i9

**1 January 2027 · draft of an adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2, §4a). Not frozen: it waits for 0.1.7's decision, for
the published base, and for its review.** The rules below are frozen before any i9 timing. The sources are pinned in `bench/qual_0_1_8/pin.json`, and the whole
recipe in `bench/i9-qual-0.1.8.frozen`.

## Question

Three independent changes wait for the i9. Is the source that holds all three faster than 0.1.7, does each change earn its place, and is nothing worse than the policy allows?

| pull request | change | where its code runs |
|---|---|---|
| [106](https://github.com/lmmx/upigz/pull/106) | Streaming runs one worker fewer when it is asked for every processor | `stream` and `cli` at 20 workers |
| [107](https://github.com/lmmx/upigz/pull/107) | The command reads a file of 4 MiB or more on the decoder's threads | `cli` above 1 worker |
| [110](https://github.com/lmmx/upigz/pull/110) | Two workers: one decodes at the front, beside one helper | every contract at 2 workers |

| name | source |
|---|---|
| `base` | published 0.1.7, from crates.io. If 0.1.7 is refused, the newest published version |
| `cand` | all three changes on exactly that source |
| `no106`, `no107`, `no110` | `cand` with that change taken out (`bench/qual_0_1_8/without-*.patch`) |

`cand` over `no106` is 106's own effect, beside the other two, and so for each. A `no` arm is timed in every cell where its change's code can run. Elsewhere it runs the same code as the candidate, and the candidate's figure stands for it.

## What ships

One change that fails doesn't block the others. The scorer applies these in order:

1. **Every gate passes for `cand`, and each change shows its gain:** `cand` is released.
2. **Only `cand`'s `primary_no_loss` fails:** the policy's one re-run follows, the same recipe and sources, once.
3. **Anything else fails:** the first of `no106`, `no107` and `no110` is released whose other two changes show their gains, and which passes `primary_no_loss`, `secondary_bounded` and `memory_bound` itself. The change left out is refused as it stands.
4. **None does:** nothing is released from this run. No source without two of the changes is tried, because none was timed.

**In the re-run,** `cand` is released if every change shows its gain again, no cell flagged the first time is flagged again, every primary estimate is at most 1.03, and the other gates pass.
A cell flagged for the first time there, at or under 1.03, is published and doesn't refuse. If `cand` is refused, a source from step 3 is released only if it passes step 3 in both runs.
The scorer may print `re-run` or `FAIL` there; this paragraph decides. Without a valid re-run, step 3 is applied to the first run, whose result for it is already in `report.json` as `without_one`.

**INVALID or REFUSED** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all.

Every receipt is kept and published, with both runs' estimates side by side if there are two. A change that isn't ready when this is frozen is taken out before the freeze, and waits for the next release.

## What is timed

- **Files:** `wd-256` and `wd-race` (primary), `silesia` (secondary), and `wd-256` and `silesia` as members of 65,280 bytes.
- **Builds:** `d` is the crate's own profile for `x86-64-v3`. `g` is an ordinary program that depends on the library, as in 0.1.7's run.
- **Order:** fixed shuffles, each run forwards and then backwards. 32 such pairs in every cell.
- **Reading:** geometric means and 95% intervals, by 0.1.5's own code.
- **First:** every distinct output is checked by SHA-256.

| contract | build | files | workers | why |
|---|---|---|---|---|
| `stream`, `fresh`, `cli` | `d` | `wd-256`, `silesia` | 1, 2, 4, 10, 16, 20 | The policy's table. 2 is 110's, 20 is 106's, and `cli` is 107's |
| `stream`, `fresh` | `g` | `wd-256`, `silesia` | 2 | 110 is new decoding code, and the ordinary build compiles it differently |
| `stream` | `d` | `wd-race` | 20 | 106's forecast is largest on a longer file |
| `stream` | `d` | members of 65,280 bytes | 2 | 110 missed its own limit here by 0.002 |
| `cli` | `d` | members of 65,280 bytes | 4 | 107 reads these files too |
| `cold`: `cli`, the file dropped from the cache before each launch | `d` | `wd-256`, `silesia` | 10 | 107 was 1 to 3% slower here |

**If a file can't be dropped from the cache,** before the timing or at any point in it, the recipe sees its pages there. After five tries, the `cold` cells are reported as not measured, and the rest decides.

**19 workers are left out.** 106 acts only where the workers asked for would take every processor, so at 19 only 107's code runs, in `cli`, and 107 is timed at 16 and 20.

## Gates

Times are over `base`'s, so below 1 is faster.

1. **Each change's gain,** `cand` over the candidate without it, on `wd-256` in `d`:
   - 106: in `stream` at 20 workers, the interval lies below 1.
   - 107: in `cli` at 4 and at 10 workers, the estimate is at most 0.95 and the interval lies below 1.
   - 110: in `stream` and in `fresh` at 2 workers, the estimate is at most 0.95 and the interval lies below 1.
2. **`primary_no_loss`:** in every cell of `wd-256` and `wd-race` except the `cold` one, the estimate is at most 1.03. Where a change's code runs, the interval's lower end is also at most 1.
3. **`secondary_bounded`:** in every other cell, the estimate is at most 1.05.
4. **`memory_bound`:** in every cell, median peak memory is at most 1.10 of `base`'s.

106 has no least gain beyond a tie, because it is a few lines that remove a thread.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and every A/A interval lies within [0.95, 1.05]. The `cold` cells' A/A is reported and doesn't gate, since a disk's noise says nothing about the rest.

## Forecast for the i9

| change | cell | own effect | from |
|---|---|---|---|
| 106 | `stream`, 20 workers, `wd-256` | 0.959 | 19 workers against 20 on the i9, with 0.1.5 |
| 106 | the same, `wd-race` | 0.943 | the same |
| 106 | the same, `silesia` | 0.984 | the same |
| 107 | `cli`, 10 workers, `wd-256` | 0.775 (0.73 to 0.82) | the read's share in 0.1.5's receipts: 10 of 44.5 ms saved |
| 107 | `cli`, 4 workers, `wd-256` | 0.885 (0.84 to 0.92) | the same, 9 of 78.7 ms saved |
| 107 | `cli`, 10 workers, `silesia` | 0.76 (0.72 to 0.80) | the same, 17 of 70.2 ms saved |
| 110 | `stream`, 2 workers, `wd-256` | 0.87 | the cloud machine |
| 110 | `fresh`, 2 workers, `wd-256` | 0.84 | the cloud machine |

107's forecasts are restated here against 0.1.7's valid run (`i9-qual-0-1-7/20270101T153641Z`). The milliseconds saved are those forecast on 0.1.6, and only the command's total is new: 0.77, 0.88 and 0.78 before.

## What is known before the run

- **The combined source** passes the crate's tests, and so does each source without one change.
- **106:** [its measurement](../2027-01-01-performance-research/high-worker-scaling.md), reviewed: proceed.
- **107:** [0.917 and 0.882](../2027-01-01-performance-research/cli-input.md) of 0.1.6's time on 4 workers of a cloud machine, on `wd-256` and `silesia`. Outside the cache, 1.011 and 1.026. [Reviewed](../2027-01-01-performance-research/cli-input-review.md): proceed. No Mac has run it.
- **110:** [0.867 and 0.840](../2027-01-01-performance-research/low-worker.md) streaming and 0.841 and 0.830 whole, on 2 workers of a cloud machine. [Reviewed](../2027-01-01-performance-research/low-worker-review.md): proceed.
  **Its limit on 64 KiB members was missed and stays a miss:** 1.003 [0.975, 1.032] against 1.03. The review's separate measurement was 0.999 [0.995, 1.002].

## What 0.1.7's invalid first run changes here

That run (`i9-qual-0-1-7/20270101T143024Z`) was invalid because one control, `wd-256` in `g` at 10 workers, varied too much for 32 pairs.

- **Nothing in this recipe changes.** It times `g` at 2 workers only. From the two copies of 0.1.6 in that run, resampled singly and in clusters, each control in `d` at 1 and 10 workers, and in `g` at 4, would fail by noise in under 0.5% of runs at 32 pairs.
  Neither build has an i9 control at 2 workers yet, nor `d` at 4 and 20, and the clusters are only as good as that one run.
- **Its author saw that run's figures for 0.1.7** when its log was opened. None is quoted or used. The gates and arms here were written and reviewed before. 107's forecast is restated only from 0.1.7's valid run.

## Cost (policy §4a)

**About 25 minutes expected, with a limit of 60:** 9,620 samples, and 0.1.7's 7,800 took 17 minutes in all. A first rebuild of `wd-race` adds a few. It could pass 30 minutes, so:

1. **The decision it changes:** which of four sources is released, or none, as set out above for each outcome.
2. **Why each condition is there:** the last column of the table. The arms without a change run only where its code does. 1, 4, 10 and 16 workers in `stream` and `fresh` reach none of the three changes, and are kept as bounds because the program around them moves.
3. **Why cheaper evidence won't do:** the cloud machine has 4 processors, so it can't show 10, 16 or 20 workers, and its page faults cost differently. Three separate runs would take longer, and none would measure the source that ships.

The untimed check is `just bench-i9-qual-0-1-8 1`.

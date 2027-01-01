# Registration: faster match replay against published 0.1.8 on the i9

**1 January 2027 · adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2, §4a).** [Its review](review.md) came before the freeze. The rules below are frozen before any i9 timing. The sources
are pinned in `bench/qual_0_1_9/pin.json`, and the whole recipe in `bench/i9-qual-0.1.9.frozen`.

## Question

[Pull request 119](https://github.com/lmmx/upigz/pull/119) replays a match that has at most 32 literals before it without a branch on their number. Is it materially faster than 0.1.8, and is nothing worse than the policy allows?

| name | source |
|---|---|
| `base` | published 0.1.8, from crates.io |
| `cand` | `08262367`, which is 0.1.8 with `src/decode/replay.rs` changed, and a test |

## What ships

- **Every gate passes:** `cand` is released as 0.1.9.
- **Only `primary_no_loss` fails:** the policy's one re-run follows, the same recipe and sources, once. It is released if there all the other gates pass, no cell flagged the first time is flagged again, and every `wd-256` and `wd-race` estimate is at most 1.03.
  A cell flagged for the first time there, at or under 1.03, is published and doesn't refuse. The scorer may print `re-run` or `FAIL` there; this paragraph decides. Without a valid re-run, it is not released.
- **Any other gate fails:** it is refused, and pull request 119 is closed with the result. That holds if only one build shows its gain: there is one source, so it can't be released for one of them.
- **INVALID or REFUSED** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all. That is apart from the re-run above, so there is at most one of each.

Every receipt is kept and published, with both runs' estimates side by side if there are two.

## What is timed

- **Files:** `wd-256` and `wd-race` (primary), and `silesia` (secondary). `long-runs` is made by the recipe: 91 MB in which almost every match has 33 to 40 literals before it, just over the new loop's limit.
- **Builds:** `d` is the crate's own profile for `x86-64-v3`. `g` is an ordinary Cargo program that depends on the library, as in the last two runs.
- **Order:** fixed shuffles, each run forwards and then backwards. 32 such pairs in every cell, and 64 for `g` on `wd-256`, as 0.1.7's second run had, and for `long-runs`, where one cell over the bound refuses the change.
- **Reading:** geometric means and 95% intervals, by 0.1.5's own code.
- **First:** every distinct output is checked by SHA-256.

| contract | build | files | workers | why |
|---|---|---|---|---|
| `stream`, `fresh`, `cli` | `d` | `wd-256`, `silesia` | 1, 2, 4, 10, 16, 20 | the policy's table |
| `stream`, `fresh` | `g` | `wd-256`, `silesia` | 4, 10, 20 | the cloud machine's gain was smaller here, and the compiler treats it differently |
| `stream` | `d` | `wd-race` | 20 | the headline figure, on a longer file |
| `stream`, `fresh` | `d`, `g` | `long-runs` | 4, 10 | the review found a loss here, before the guard |

**Left out:** members of 65,280 bytes. Each is replayed by the old code for its first 32 KiB, and the cloud machine showed no change, 0.98 to 1.02.

## Gates

Times are over `base`'s, so below 1 is faster.

1. **`primary_gain`:** streaming `wd-256`, in `d` and in `g`. On 4 workers the estimate is at most 0.97 and the interval lies below 1. On 10 the interval lies below 1.
2. **`primary_no_loss`:** in every `wd-256` and `wd-race` cell the estimate is at most 1.03, and above one worker the interval's lower end is at most 1.
3. **`long_runs`:** in every `long-runs` cell the estimate is at most 1.03. The interval isn't gated.
4. **`secondary_bounded`:** in every `silesia` cell the estimate is at most 1.05.
5. **`memory_bound`:** in every cell, median peak memory is at most 1.10 of `base`'s.

The policy asks only for a gain beyond noise. 0.97 is asked here because a smaller one isn't worth a release's cost. `long-runs` has a tighter bound than the policy's 5% because the guard was added to remove that loss.

**One worker** takes the direct route, which this change doesn't reach, so it has a bound and no test of a tie.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and all 25 A/A intervals lie within [0.95, 1.05].

## Forecast for the i9

Replay's stage timings on 0.1.6 (0.76 of the time streaming, 0.83 whole) times what [the i9's account of 0.1.6](../2027-01-01-timing-model/README.md) says faster replay saves:

| file | workers | `stream` | `fresh` |
|---|---:|---|---|
| `wd-256` | 4 | 0.947 (0.92 to 0.97) | 0.978 (0.95 to 1.00) |
| `wd-256` | 10 | 0.948 (0.92 to 0.98) | 0.968 (0.94 to 0.99) |
| `wd-256` | 20 | 0.942 (0.91 to 0.98) | 0.971 (0.94 to 1.00) |
| `silesia` | 4 | 0.946 (0.92 to 0.98) | 0.966 (0.94 to 0.99) |
| `silesia` | 10 | 0.955 (0.93 to 0.99) | 0.974 (0.95 to 1.00) |
| `silesia` | 20 | 0.943 (0.91 to 0.98) | 0.971 (0.94 to 1.00) |

The same is forecast for both builds. `long-runs` is forecast level, 0.97 to 1.02, from the review's files with runs of 40 and of 33 to 36. This exact file, on the reviewer's cloud machine with the guard, takes 1.012 streaming in `d` and 1.028 in `g`, and 1.009 and 1.008 whole. Two copies of 0.1.8 differ there by as much. The ranges are judgement, not computed.

## What is known before the run

- **[The measurement](../2027-01-01-performance-research/match-replay.md) and [its review](../2027-01-01-performance-research/match-replay-review.md),** on 4 workers of two cloud machines. The review's, streaming `wd-256` over 60 rounds: 0.933 [0.914, 0.951] in `d` and 0.956 [0.938, 0.975] in `g`.
- **The guard:** before it, `d` lost 6 to 7% on long runs. With it, the review's copy streamed them at 0.976 and 1.007. Whole output on those files wasn't timed with the guard.
- **Correctness:** 1.6 million made-up token streams through the old and new replay give the same bytes, errors and writes, and 800,000 more with the guard. 2,000 damaged files give the same message and status.
- **No i9 figure for this change exists.**

## Cost (policy §4a)

**About 29 minutes expected, with a limit of 60:** 11,339 samples, and 0.1.8's 9,620 took 24 minutes in all. It could pass 30 minutes, so:

1. **The decision it changes:** whether 0.1.9 is released with this change, or pull request 119 is closed.
2. **Why each condition is there:** the last column of the table. One worker doesn't reach the change, and is kept as a bound because the program around it moves.
3. **Why cheaper evidence won't do:** the cloud machines have 4 processors, and two copies of 0.1.8 differ there by up to 9%. Neither can show 10 to 20 workers, or settle a gain of 5%.

The untimed check is `just bench-i9-qual-0-1-9 1`.

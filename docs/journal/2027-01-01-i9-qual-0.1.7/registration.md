# Registration: 0.1.7 against published 0.1.6 on the i9

**1 January 2027 · adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** The rules below are frozen before any
i9 timing. [Its review](review.md) came before the freeze. The sources are pinned in `bench/qual_0_1_7/pin.json`, and the whole recipe in `bench/i9-qual-0.1.7.frozen`.

## Question and decision

0.1.7 holds two changes to published 0.1.6. Is an ordinary program that depends on upigz faster with it, and is nothing worse than the policy allows?

1. **Match copies keep their fixed width in every build** (`src/decode/replay.rs`). A crate's own release profile doesn't reach a program that depends on
   it. In such a build the compiler lost the width and called `memmove` for each copy. The command and the wheels never had the fault.
2. **The block finder checks a block's code lengths without branches** (`src/decode/lut.rs`).

| name | source |
|---|---|
| `base` | published 0.1.6, from crates.io |
| `cand` | the two changes on exactly that source |

- **All four gates pass:** it is released as 0.1.7.
- **Only `primary_no_loss` fails:** the policy's one re-run follows, the same recipe and sources, once. **If all four gates pass there, it is released. It refuses the release if a cell flagged the first time is
  flagged again,** if any `wd-256` estimate is above 1.03, or if any other gate fails. A cell flagged for the first time in the re-run, at or under 1.03, is published and doesn't refuse. The scorer may print
  `re-run` or `FAIL` there; this paragraph decides. Without a valid re-run, it is not released. Both runs' estimates are published side by side.
- **Any other gate fails:** it is refused.
- **INVALID or REFUSED:** decides nothing, and no figure from it is quoted. The cause is found first, and one further attempt is allowed in all.

Every receipt is kept and published.

**This re-run rule differs from 0.1.6's,** where any flag in the re-run refused. The policy says "if it shows again, it stands". Twelve gated cells are
expected to be near ties, and each has about 1 chance in 40 of a false flag. So about 1 run in 4 flags one, and the old rule would then
refuse a harmless change in about 1 re-run in 4. Over both runs that is about 7% of the time, and under 1% with this rule (taking the 12 cells as independent).

## What is timed

- **Files:** `wd-256` (primary) and `silesia` (secondary), the earlier qualifications' own files and digests.
- **Two builds:** `g` is an ordinary Cargo program that depends on the library, in Cargo's default release profile, for the generic x86-64 target
  (`bench/qual_0_1_7/consumer/`). `d` is the crate's own profile for `x86-64-v3`, as in every earlier run.
- **Contracts:** `stream` and `fresh` in both builds, and `cli` in `d`. (`cargo install` builds the command with the crate's own profile.)
- **Workers:** 1, 4, 10, 16 and 20.
- **Order:** fixed shuffles, each run forwards and then backwards. 32 such pairs in every cell. (Since [the first run](attempt-2.md), which was invalid: 64 for `g` on `wd-256`.)
- **Reading:** geometric means and 95% intervals, by 0.1.5's own code.
- **First:** all 100 distinct outputs are checked by SHA-256.

## Gates

Times are over `base`'s, so below 1 is faster.

1. **`primary_gain`:** in `g`, on `wd-256` with 4 and with 10 workers, the interval lies below 1 in `stream` and in `fresh`.
2. **`primary_no_loss`:** in all 25 `wd-256` cells the estimate is at most 1.03, and in the 20 with more than one worker the interval's lower end is at most 1.
3. **`secondary_bounded`:** in all 25 `silesia` cells, the estimate is at most 1.05.
4. **`memory_bound`:** in every cell, median peak memory is at most 1.10 of the baseline's.

**One worker** takes the direct route (`src/lib.rs`, `threads == 1`), which reaches neither change. Its code is identical in both
builds of each kind, and only its position moves. Under §4a it needs a bound on wall time, not a test of a tie: 1.03 here. The cloud machine's 1.009 [1.004, 1.014] is such a cell.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and all 20 A/A intervals lie within
[0.95, 1.05]: at 1 and 10 workers in `d`, and at 4 and 10 in `g`.

**Left out:** the layout that keeps branches off 32-byte boundaries, which has never decided anything, and members of BGZF's size, whose decoding reaches neither change.

## What is known before the run

On a 4-CPU cloud machine, 12 pairs a cell:

| build | file | contract | workers | time over 0.1.6's |
|---|---|---|---:|---|
| `g` | wd-256 | stream | 4 | 0.778 [0.699, 0.866] |
| `g` | wd-256 | fresh | 4 | 0.817 [0.745, 0.895] |
| `g` | silesia | stream | 4 | 0.694 [0.627, 0.768] |
| `g` | silesia | fresh | 4 | 0.798 [0.718, 0.887] |
| `d` | wd-256 | stream | 4 | 0.966 [0.884, 1.057] |
| `d` | silesia | stream | 4 | 0.980 [0.929, 1.033] |
| `d` | silesia | stream | 10 | 0.875 [0.839, 0.912] |
| `d` | wd-256 | stream | 1 | 1.009 [1.004, 1.014] |

- **Forecast for the i9:** in `g`, 15 to 30% less time above one worker. In `d`, 3 to 15% less on Silesia from 10 workers up, and `wd-256` within 2%.
- **Correctness:** the crate's tests, 3,000 generated inputs with overflow checks on, and 1,573 random files, whole and damaged, with the same output and
  errors as 0.1.5. The new check is compared with its definition on 400,000 headers.

## Cost (policy §4a)

**About 25 minutes expected, with a limit of 50:** 7,800 samples at 0.1.6's recorded speeds are about 20 minutes, and builds and checks add 4.
The cloud machine can't give this: it shares 4 CPUs among 10 and 20 workers.

The untimed check is `just bench-i9-qual-0-1-7 1`.

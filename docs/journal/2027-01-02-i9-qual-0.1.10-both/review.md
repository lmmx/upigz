# Independent review of the 0.1.10 registration

**2 January 2027 · by the thread that reviewed both changes, and wrote neither.** Read at `c399348868d305a071bf7e4935ea185354f67383`. **PROCEED. Nothing has to change.**

## Checked

- **Sources:** the `src`, `Cargo.toml` and `Cargo.lock` trees in `pin.json` are those of `af68958f`, `7f5e83e3` and `9e218efd`. Each of the last two differs from 0.1.9 only by its own change, and the first is the two together. All three are the commits I reviewed for correctness and memory safety.
- **Recipe:** every file in the frozen list matches its digest, and the 20 tests of the rule pass. Apart from its sources, files and report, `i9.py` is 0.1.8's.
- **Untimed run:** I ran `i9.py --dry` at this commit on a 4-CPU cloud machine. All 180 distinct outputs are exact.
- **`p1`'s gain** has the limits of 123's own registration: at most 0.97 at 4 workers, and below 1 at 4, 10 and 20, in both builds.
- **`slab`'s gain** may be speed or memory. The policy counts a memory gain as a gain, and the limit used is its own, an interval wholly below 0.90.
- **Untimed sources:** `p1only` borrows the candidate's figure only where the slab code doesn't run. `slabonly` has no figure only where it runs 0.1.9's code. So no source hides a cell where its own code differs.
- **The decision** follows steps 1 to 4 as written. `own_no_loss` applies to the candidate alone, and can only lead to the re-run or to a source with one change.

## The change after 123's run

123's run was INVALID on one control, `cli` on `wd-256` at 10 workers. I read the verdict, the controls, and the rows of the two copies of 0.1.9. I read no candidate figure from it.

- **The argument holds.** I drew again from the two copies in that run and in 0.1.9's, pooled, and read each draw with the recipe's own `interval`. A control fails by noise this often:

| pairs | `wd-256` | `silesia` |
|---|---|---|
| 32 | 11% | 40% |
| 64 | 0.1% | 3.4% |
| 96 | none in 4,000 | 0.2% |

- **`silesia` comes out worse here** than the registration's 28% and 0.04%. The conclusion is the same.
- **Slow commands** are 2 to 16% of each copy's, and don't come in long runs, so drawing them independently is fair. Why they are slow isn't shown. The registration says "probably", which is right.
- **The code does what the text says:** all six `cli` files at 10 workers have 96 pairs, and `g` on `wd-256` has 64. The reader supports both counts and their halves. No gate or limit moved.
- **Order of events:** the gates were committed at 01:57 UTC and how 123's run would count was posted by 01:59. Its result was posted at 02:00.

## Before the ready tag

- CI must be green on the commit that is tagged.
- `ready/bench-i9-qual-0-1-10` is still set. This run takes the place of that one's further attempt, so clear that tag and its queue line.

## Limits

- The other four `cli` files at 10 workers have no earlier i9 noise to draw from. 96 pairs there is a judgement.
- I didn't check the forecasts or the 37 minutes, beyond the 19,873 samples. The limit of 60 minutes leaves room.
- The cloud timings under "What is known before the run" are the author's, and I didn't repeat them.

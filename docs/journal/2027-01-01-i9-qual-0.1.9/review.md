# Independent review of the 0.1.9 registration

**1 January 2027 · by the thread that reviewed the change itself, and wrote neither.** Read at `4c3c8cb51eb739da3da67e029a1fe549a87f9e3c`. **PROCEED. One optional change is approved in advance.**

## Checked

- **Source:** `src` is tree `39a10ac0`, the one [reviewed](../2027-01-01-performance-research/match-replay-review.md) with its guard. The base's pinned SHA-256 is that of the crate crates.io serves.
- **Recipe:** every file in the frozen list matches its digest, and the seven tests of the rule pass. Apart from dropping the `cold` cells and the sources without one change, `i9.py` does what 0.1.8's did.
- **Rule:** its bounds are the policy's or tighter, with two stated exceptions, and I accept both:
  - **One worker** has no test of a tie. The decoder takes the direct route there, which uses only two constants from `replay.rs`.
  - **Files of small members** aren't timed, though the policy lists them as secondary. The registration gives the reason and the cloud machine's 0.98 to 1.02.
- **The long-run file** was made again here, byte for byte. In its first 59 blocks, 94% of matches have 33 to 40 literals before them and 2% have 32 or fewer.
- **Cost:** 10,059 samples, as stated, and the policy's three answers are there.

## The long-run file, timed with the guard

The registration says this hadn't been done. The [rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8290636237) was posted first: ask for changes if any estimate is above 1.03 with its interval above 1. None is.
4 workers of a cloud machine, 40 mirrored pairs, the recipe's own builds of both pinned sources, time over 0.1.8's:

| contract | build | candidate | 0.1.8 again |
|---|---|---|---|
| `stream` | `d` | 1.012 [0.992, 1.032] | 0.980 [0.964, 0.996] |
| `stream` | `g` | 1.028 [0.997, 1.059] | 1.028 [0.989, 1.067] |
| `fresh` | `d` | 1.009 [0.989, 1.030] | 1.004 [0.985, 1.024] |
| `fresh` | `g` | 1.008 [0.982, 1.035] | 0.993 [0.961, 1.027] |

All four estimates are above 1, and two copies of 0.1.8 differ by as much. So a loss of 1 to 2% is possible, and this can't show it.

## Optional: 64 pairs on `long-runs`

Each decode takes about 65 ms here, and less on 10 workers of the i9. A cell over 1.03 there refuses the change, with no re-run. If the true loss is 1%, noise could do that.
Doubling this file's pairs in both builds makes it less likely: 11,339 samples, all of the extra ones short. The tests pass with that change and their two counts updated. It needs no second review if nothing else changes but the text and digests that follow from it.

## How the attempts read

The re-run after a primary loss, and the further attempt after an INVALID or REFUSED run, are separate. There is at most one of each.

## Limits

One shared virtual machine with 4 processors. The dry run's 114 exact outputs are the author's and weren't repeated, except that both sources decode `long-runs` exactly on 4 workers. Some CI jobs were still running on this commit, and must be green before the ready tag.

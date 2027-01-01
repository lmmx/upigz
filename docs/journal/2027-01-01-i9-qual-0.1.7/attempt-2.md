# The first run was invalid, and how the one further attempt differs

**1 January 2027 · an amendment to [the registration](registration.md), made before the second run's data.**

## The first run decides nothing

`i9-qual-0-1-7/20270101T143024Z`, bundle SHA-256 `54f0372cafd5f72838c56c0f6b37658267262e32cf14f38e4f609c5ff5984e29`, on the `evidence` branch at `306140b4`.
Every output was exact, the schedule was complete, and the machine and health checks held. One of the 20 A/A controls, two copies of 0.1.6 against each other, failed:
`wd-256`, `fresh`, `g`, 10 workers, 0.9692 [0.9364, 1.0032], where the limits are 0.95 and 1.05.

**No figure of the candidate's was looked at** to find the cause or to choose the change below. The bundle holds them, and none is quoted.

## The cause: too few pairs for how much this cell varies

- **With 10 workers on the i9's 10 cores, samples fall in two groups.** The two copies have the same median, 44.1 and 44.0 ms. But 31% and 14% of their samples took over 6% longer, mostly 50 to 57 ms.
- **The likely reason is two workers on one core.** Slow samples used 5 to 11% more processor time. None was over 6% slower at 1 or 4 workers, in any control.
- **The ordinary build on `wd-256` varies most:** 6 to 9% in `fresh` and 7 to 8% in `stream` at 10 workers, against 4 to 6% in the crate's own build, which is what 32 pairs were chosen on for 0.1.6. This build had never been timed on the i9.
- **So noise alone ends about 1 run in 6.** Resampling the controls ([`controls.py`](controls.py)): 10.6% from this cell and 6.7% from `stream`. Every other control is under 1%.

The registration should have allowed for this, and didn't.

## What changes

**`g` on `wd-256` gets 64 pairs in place of 32,** in `stream` and in `fresh`. That brings both controls to about 0.1%. It is 9,336 samples in place of 7,800, and the first run took 17 minutes in all, so about 21 are expected. The limit stays 50.

**Nothing else changes:** the sources, builds, files, workers, controls, their limits, all four gates and what follows from each. More pairs narrow the intervals of those ten cells,
so a real loss there is likelier to be seen as well as a real gain.

**This is the one further attempt.** If it is INVALID or REFUSED too, nothing is released from this registration. If it is valid and only `primary_no_loss` fails, the policy's re-run follows as registered, with these pairs.

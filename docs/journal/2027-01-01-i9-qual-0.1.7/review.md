# Independent review of 0.1.7's source and recipe

**1 January 2027 · by an agent that wrote neither.** Source `58d14178607e5e0cb674dd66c8a5ac9681774ed0`, recipe at
`3a40389a562290d263e52800f6b5ea7c4456a1d1`.

## Source: PROCEED, no defect found

- The new check of a block's code lengths gave its definition's answer on 325,699,910 generated headers.
- The fixed-width copies gave 0.1.6's bytes in 2,995,680 generated groups, and 3,484 whole decodes were equal.
- Nine of eleven deliberate faults were caught. The other two don't change what the code does.
- It builds on Rust 1.80, the oldest version supported, and checks for 32-bit x86. No `unsafe`, no new dependency.

## Recipe: PROCEED WITH CHANGES

Every change asked for was made, after this review and before the freeze:

| finding | change |
|---|---|
| The ordinary build took compiler flags from the machine's own Cargo configuration | It sets empty flags, refuses a machine-wide profile, and records the configuration |
| The paragraph on one worker argued from the policy wrongly | Reworded: a bound on wall time, not a test of a tie |
| It didn't say what follows if the re-run is invalid, or passes | Not released without a valid one; released if all four gates pass |
| "1 time in 4" is the chance within a re-run | The chance over both runs is given too |
| The ordinary build was described as having no LTO | No cross-crate LTO |
| The tests didn't pin the 3%, 5% and 10% limits, a fast control, or two gates failing together | They do |

The review also asked for both runs' estimates to be published side by side, if there are two. The registration says so.

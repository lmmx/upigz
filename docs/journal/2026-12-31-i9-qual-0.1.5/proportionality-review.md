# Review: is the one-thread loss proportionate? (before the re-run)

**Verdict: CONDITIONAL**, 31 December 2026. By a reviewer that wrote none of the code or the gate.

If the loss shows again, a release is proportionate only as the owner's named exception, and only under [these conditions](disposition.md) with two
clarifications, both since made: the 1.5% applies to each estimate, not its interval, and a second failure is reported as a repeated loss. It would not
be a pass under PERFORMANCE-POLICY.md §2, which allows no primary loss, and §4a's causal evidence doesn't convert a failed registration.

## The cell, from the raw rows
- The frozen scorer gives `report.json` exactly: 1.0062 [1.0003, 1.0120]. The median pair is 1.0035, and 23 of 32 pairs are slower.
- There is no drift (halves 1.0065 and 1.0058), and no single pair causes the failure.
- The ratio is 1.0175 where the candidate ran first and 0.9949 where it ran second. The mirrored order balances this.
- Times fall near 177 or 184 ms. 0.1.4 was in the faster group 18 times of 64 and the candidate 12, which is about 0.7 of the 1.1 ms.
- The other `wd-256` cells on 1 thread are 0.9982 (stream), 0.9947 (fresh) and 0.9960 (aligned branches). All three intervals include 1.
- With no true difference one such cell fails about 1.9% of the time, and at least one of 13 independent ones about 21%. A second failure in the
  same cell would make chance unlikely, and a small placement cost likely.

## What runs there
- One thread takes the direct route. `direct.rs`, `main.rs`, `lib.rs`, `Cargo.toml` and `Cargo.lock` are unchanged.
- Only the four functions that `result.md` names differ, and neither one-thread profile contains them.
- Callgrind counts 1,786,774,015 instructions for 0.1.4 and 1,786,773,404 for the candidate. The difference is in start-up relocation.
- Placement remains possible: the checksum routine moves from offset 0x00 to 0x30 in its cache line, and `Hasher::update` from 0x20 to 0x10.

## Benefit and harm
- Every `wd-256` cell on 2 or more threads takes 6 to 13% less time or better. The largest memory ratio is 1.005.
- No correctness fault found in the diff. The crate's tests pass: 28 unit, 7 command, 22 parity, 2 documentation.
- 720 intact, truncated or altered inputs at 1, 2 and 4 threads gave the same exit codes and messages from both versions. In 16 failing cases the length
  written before the error differed. The [source review](source-review.md) saw that between runs of 0.1.4 alone; this review didn't repeat that control.

## Not checked
Native timing, hardware counters, why the times fall in two groups, Miri, fuzzing, other platforms, the archive's own digest, and the re-run.

# The one re-run of 0.1.5's qualification, registered before its data

**31 December 2026.** The [first attempt](registration.md) is **VALID: FAIL (primary_no_loss)**, and that verdict stands as recorded:
`i9-qual-0-1-5/20261231T171113Z.tar.gz` on `evidence` at `4511411893d3c8ed9e5bf76482ba6068354a39b8`, SHA-256
`e5a9833639a5276ec800d5075c95d4dcc11d784fe94c4b60be71e144b0b6b228`.

## Why there is a second run

One cell of 34 failed: the command on `wd-256` with 1 thread, `1.0062 [1.0003, 1.0120]`, a primary cell slower beyond noise by
the registered test. The other three gates passed. PERFORMANCE-POLICY.md §2 says what follows, and said it before this
candidate existed: "Only a flagged primary regression gets one re-run; if it shows again, it stands."

The registration said "one attempt" and didn't mention that rule. This page applies it. Nothing in the recipe changes.

## The rule

The same recipe, candidate, baseline, schedule, gates and scorer, at the same frozen files (`bench/i9-qual-0.1.5.frozen` is
untouched). All 34 cells run again, not only the one that failed.

- **VALID: PASS:** the loss did not show again. Adopt the candidate and release it as 0.1.5.
- **VALID: FAIL,** in that cell or any other: the failure stands. The Coordinator doesn't adopt the candidate, and Louis is asked.
- **INVALID or REFUSED:** decides nothing. The first verdict is then the only one, and Louis is asked.

There is no third run. Whatever the outcome, both attempts are published with the release record, and the flagged cell is
reported from both runs together as well as from each.

## Cost

10 minutes, as the first attempt took.

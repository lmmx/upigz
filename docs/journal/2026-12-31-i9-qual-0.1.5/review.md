# Review: the 0.1.5 i9 qualification recipe, before its data

**31 December 2026 · Read at `29610650`. Verdict: PROCEED.** No blocking findings.

## Checked

- **Unchanged from 0.1.4-v2:** corpora, digests, cells, pairs, intervals, A/A limits, and machine and health checks. The driver, launcher, CPU clock and Silesia script are that recipe's own files, and still match its freeze.
- **Gates:** the code matches the registration and `PERFORMANCE-POLICY.md` §2. `protocol.py` was committed at 16:31, before the candidate commit at 16:38, and hasn't changed since.
- **Memory:** 1.10 is the policy's limit, also used for 0.1.2 and 0.1.3. The dropped gain gate tested 0.1.4-v2's own memory claim. This candidate claims speed, and no data from this run exists, so the change is legitimate.
- **Target:** it is computed after the verdict and can't change it. An A/A failure returns `INVALID` with no target. Incomplete runs raise an error before a report exists.
- **Pins:** the downloaded crate's SHA-256 and VCS commit match. Its `src` and `Cargo.lock` equal those at `60b9bd0`. All three candidate pins match both `d529610` and HEAD.
- **Runner:** shared paths resolve. The ready/hold tag, dirty-checkout, freeze and source checks are intact. One script builds both arms with the same flags, outside the checkout.
- **Dry run:** I read its output and did not run it. It passed 68 of 68 exact checks, at `bf4ec1bd`, whose `src` HEAD shares.
- **Tests:** all 11 pass, and CI runs them. My own synthetic traces agreed:
  - each timing guard failed when its cell alone regressed;
  - memory at 1.11 failed and at 1.09 passed, in each of the 34 cells;
  - each A/A control pushed out of range gave `INVALID`;
  - short, reordered and zero-time traces were refused;
  - a fast candidate with a primary loss failed, though it met the target.

## Findings

1. **Required before the ready tag, already planned:** `bench/i9-qual-0.1.5.frozen` doesn't exist, so the run would refuse now.
2. **Minor:** the registration says "only these differ", but omits two runner changes: an extra corpus cache location, and no older cache for the baseline crate. Both remain digest-checked. One sentence would cover them.
3. **Minor:** I did not find the 0.845 and 0.903 cloud figures in the Markdown on the two research branches or HEAD. Link their source. They don't affect the verdict.
4. **Informational:** `cli-jcc` time is diagnostic, as in 0.1.4-v2. A slowdown there alone still passes.

*After the review: findings 1 to 3 were addressed in the freeze commit. Nothing else changed.*

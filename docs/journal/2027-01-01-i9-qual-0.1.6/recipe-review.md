# Recipe review: 0.1.6 against 0.1.5 on the i9 (a524494, before its data)

**Verdict: HOLD, for finding 1 only.** It is a wording fix. Once it is made, and the final `cand` passes the check in finding 2, this can proceed without another review. The harness, schedule, scorer and four gates do what the registration says.

## Findings

1. **High: the re-run rule is looser than 0.1.5's, doesn't say so, and leaves one release undecided.**
   - 0.1.5's `rerun.md` let a failure "in that cell or any other" stand. Here only a cell that failed before counts, so a *different* `wd-256` cell may fail the re-run and `cand` still ships. The policy's "if it shows again" can be read that way, but "Gates 2 to 4 are 0.1.5's, unchanged in rule" hides the change.
   - If `cand` needs the re-run and `direct` passed the first receipt, the text doesn't say what happens when `direct` then fails the second. "The same rule, on the same receipts" reads both ways.
   - On a second receipt `score()` can print `release: re-run` again, which the registration forbids.
   - **Fix:** either restore 0.1.5's rule (any failure in the re-run refuses), or state the difference and its reason. Add: "a source is released only if it passes the latest receipt under this rule; on a re-run, the registration decides and the printed `release` line doesn't." Say also whether an INVALID re-run gets the one further attempt.
2. **Medium: a pinned commit missing from the i9's clone stops the run after it has queued.** The waiter fetches only the queue entry's branch, and `sources()` needs both `direct` and `cand` in the clone. A fresh clone without `cand` failed for me at `git rev-parse` (exit 128). A squash merge, or a deleted branch, would cause this. The once-per-commit marker then forces a new tagged commit.
   - **Fix:** keep both pins as ancestors of the tagged commit (merge commits, no squash). Before tagging, run `--dry` from a fresh clone of only the queued branch. An ancestor check in CI would also do.
3. **Medium: about a 10% chance that noise alone makes the run INVALID.** I resampled the A/A pairs of both 0.1.5 receipts. The risk is nearly all in `wd-256` at 10 workers with 24 pairs: `fresh` about 3.5% in D and 3% in J, `stream` about 3% in J. This assumes J is as noisy as D. At 32 pairs the total is about 2%.
   - **Fix (optional):** 32 pairs everywhere, about 3 minutes more. Don't widen the bounds.
4. **Low: the expected time is nearer 27 minutes than 25** (below). Say "25 to 30". The three policy §4a answers are already given, and the limit of 50 is ample.
5. **Low: `inputs.txt` has five lines and `submit.sh` posts four,** so `silesia-64k` is missing from the notice. It is still in the bundle. No fix needed, or drop the crate's line, which `identity.json` already has.
6. **Low: `--dry` never runs `sample()`,** so a parsing fault would appear only after the build and checks. I ran it on all 192 arms and it works. No fix needed unless the callers change.

## Checked

- **Schedule and scorer:** 10,784 samples, 172 distinct outputs, mirrored pairs, and cells, arms and controls as registered. CPU and wall columns are right for both output shapes (3 and 12 fields). Ratios and rival speeds point the right way.
- **Gates against the policy and 0.1.5:** primary loss (lower end above 1, or estimate above 1.03), secondary 1.05, memory 1.10 and A/A [0.95, 1.05] are unchanged. The gain gate is stricter than the policy: all three contracts. Small members are added to gate 3.
- **Synthetic runs:** single failures of each gate, failures in `direct` only, in both, in J only, and mixed ones each gave the registered choice. Zero, negative, float, NaN, boolean, string and oversized values, and short, duplicated, extra or empty runs, were all refused. The 9 repository tests pass.
- **Rivals:** contracts match. Input is in memory before the clock; `fresh` allocates inside it and frees outside it; `stream` writes to the same `/dev/null`. The C callers ask for CRC-32 and size checks; for gzippy I relied on the 0.1.0 comparison's corruption tests. Two small differences, neither worth a change: libdeflate's decompressor is allocated inside the clock and upigz's `Decoder` outside it, and `libdeflate-gzip` holds the whole output in memory (295 MiB against 40), so its `cli` memory isn't like for like.
- **Running it:** from a clone, with the trial `cand` fetched by hand, all 172 outputs were exact, the small files matched their digests, and the checkout stayed clean. The frozen list verifies. Binaries total 35 MB, inside the bundle limits. By reading only: the tag, hold, machine and health checks, the `just` wrapper, and `submit.sh` and `run-queue.sh`, whose interface is 0.1.5's.
- **Time:** 0.1.5's receipts give about 1,130 s of decoding for this schedule and 0.02 s of overhead a sample, so 22 minutes of timing. Builds, small files and checks add 4 to 5. My cloud samples scale to 30 minutes of timing, close to the registration's 31.

## Not checked

The i9 itself, the final `cand`, #98's source, and the decoder (reviewed apart).

*After the review: 1, the re-run decides alone, as in 0.1.5. 2, both pins are ancestors of the tagged commit, and the dry run is repeated from a
fresh clone of its branch. 3, 32 pairs everywhere. 4, about 30 minutes. 5, the crate is left out of `inputs.txt`.*

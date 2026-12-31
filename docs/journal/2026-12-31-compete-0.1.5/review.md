# Independent reviews of the comparison run

The first two reviewed it for upigz 0.1.3 and the third for 0.1.4. Neither was started. The fourth reviewed the change to 0.1.5.

## The first version, at 1, 4, 10 and 20 workers

**31 December 2026. PROCEED,** at `d32f05b3a0d75a09eacaaa06e83aff85020eaf7f`, with nothing blocking. The reviewer was a separate,
read-only agent that wrote none of it. The freeze is what was reviewed.

- **The freeze:** against 0.1.0's, only the recipe, `i9.py`, `i9.json` and `series.json` differ among the files both list. The plan and
  every rule are the same, and so are 20 of the 22 programs.
- **The build:** the crate has its pinned digest and commit. The reviewer's own build gave the same `api-upigz`. The command
  embeds the path it was built in, so its digest differs elsewhere, but its code and data sections matched.
- **The path to the archive:** the real waiter, recipe, bundler and submission ran as an ordinary user, against a scratch origin with
  mocked machine readings and one short step.
- **Dry run,** untimed, on a 4-CPU VM: 205 of 205 outputs exact, all three files present. The author ran it.
- **Two notes on the registration, neither touching a rule.** It takes over the statement that one upigz worker uses 1.13 to 1.21 CPUs in
  the fresh contract, which was 0.1.0's: 0.1.3 no longer starts that second thread. And 0.1.2 changed one-thread streaming too.
- **Not checked:** the i9 itself.

It was never queued. Louis widened the question before any data. One frozen file then changed, `bench/compete/refresh/Cargo.toml`: a note
telling cargo-machete that the two dependencies are used. It changes no build.

## The registered version, at every worker count from 1 to 20

**31 December 2026. PROCEED,** with nothing blocking. A separate, read-only agent that wrote none of it reviewed what changed. It didn't repeat the build
or the path to the archive.

- **The plan and the code match:** 906 arms, none repeated, one duplicate per contract at 10 workers, 50,226 timed samples. `i9.py` needed no change.
- **The cost, from 0.1.0's raw rows:** 3.6 hours of timing and about 4.2 in all. If every new count cost as much as the next lower measured one, 5.1. The
  largest file in the bundle would be about 17 MB, under the 50 MB limit.
- **The pairs:** 12 fresh pairs give intervals 0.83 to 0.91 as wide as 0.1.0's. The wider CLI and streaming intervals, and the rest of its
  advisories, are now stated in the registration. No rule, plan or program changed after the review.
- **Dry run,** untimed, on a 4-CPU VM: 906 of 906 outputs exact, all three files present. The author ran it, on the reviewed commit.
- **Not checked:** the i9 itself, with its free disk space, and how the rivals behave there at the new counts.

## The same run, for 0.1.4

**31 December 2026. PROCEED,** at `28740dbf46a81acd1149a216f522dec7c84b6656`, with nothing blocking. A separate, read-only agent that wrote none of it
reviewed what changed since the version above.

- **Only the release changed:** in `i9.json`, the release and the digests of upigz's two programs. The plan, rivals, pairs, worker counts and time limit
  are identical.
- **The crate and the programs:** crates.io, the crate's own record and the release tags name the same digest and commit. The reviewer's own build gave
  the same `api-upigz`. The command's digest differs with its build path, but its code and data sections are identical.
- **After the review:** one sentence of the registration now says that 0.1.4 changed streaming's scheduling as well as its storage, as the reviewer advised.
- **`bench/scaling/series.json` has gained 0.1.4** since, for the release history. The freeze was regenerated for that file and the sentence above, and nothing else. The reviewer found
  that safe, as long as its `host` and `cpu` stay the same: this harness reads nothing else from it.
- **Dry run,** untimed, on a 4-CPU VM: 906 of 906 outputs exact, all three files present. The author ran it, on the reviewed commit.
- **Not checked:** the i9 itself, with its free disk space, and how the rivals behave there at the new counts.

It had a ready tag for about 20 minutes. Louis then put the 10 GB/s streaming work first, and asked for this run to measure the release that came of it.

## The same run, for 0.1.5

**31 December 2026. PROCEED,** at `26ebd206474a8334189de1d291d6a499fe0a3de0`, with nothing blocking. The third review's reviewer, who wrote none of it, checked
what changed since.

- **Only the release changed:** the release and the digests of upigz's two programs in `i9.json`, and the names.
- **The crate and the programs:** as for 0.1.4. The digest and commit agree everywhere, and the reviewer's own build matched.
- **After the review:** one sentence of the registration now speaks of each release's own receipt, not 0.1.3's alone, as the reviewer advised. The freeze was
  regenerated for that and for `bench/scaling/series.json`, which gains 0.1.5 for the release history. The reviewer found that safe.
- **Dry run,** untimed, on a 4-CPU VM: 906 of 906 outputs exact, all three files present. The author ran it, on the reviewed commit.
- **Not checked:** the i9 itself, with its free disk space, and how the rivals behave there at the new counts.

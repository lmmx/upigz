# Independent review of the 0.1.3 rerun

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

## After the review: not queued as it stands

- **Louis widened the question before any data:** every worker count from 1 to 20. This version was never queued. The wider run
  replaces it, with its own registration, freeze and review.
- **One frozen file changed,** `bench/compete/refresh/Cargo.toml`: a note telling cargo-machete that the two dependencies are used. It
  changes no build, and the freeze lists the new digest.

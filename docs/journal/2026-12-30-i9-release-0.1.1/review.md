# Independent review · 0.1.1's release scaling run · 30 December 2026

**PROCEED,** at `fd5a7f0497f8485fd8e75b8634f9d624b770e18f`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed. This note is its 13th.

- **Method:** against 0.1.0's v2 freeze, only `.just/bench.just` and `series.json` differ.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `365763eb7b484ab7239fb00c65b6e6e394928451`, and its files are
  that commit's.
- **Recipe:** with a stub runner, the old and new recipes gave the same directory, outcome, exit code and bundle on success,
  refusal, an invalid run, a timeout, a dry run and a bad argument. `just submit`, its upload stubbed, found the bundle.
- **Gate and reader:** the gate asks for this recipe's own tags and freeze. The site's reader lists 0.1.1 as awaiting
  measurements, and still replays 0.1.0's receipt.
- **Registration:** its statements are true, and the run repeats neither 0.1.1 qualification. The `evidence` branch has no
  scaling bundle for 0.1.1.
- **Dry run,** untimed, at the reviewed commit on a 4-CPU VM: all 32 outputs exact.
- **Not checked:** anything on the i9 itself, the version of `just` there included.

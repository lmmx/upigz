# Independent review · 0.1.2's release scaling run · 30 December 2026

**PROCEED,** at `f4e69e3f51b5b7983839a1e18d22d829d683ba6b`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed. This note is its 13th.

- **Method:** against 0.1.1's v2 freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.2 entry. The
  recipe's shared body is the one that 0.1.1 ran.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a`, and its files are
  that commit's.
- **Gate and reader:** the gate asks for this recipe's own tags and freeze, and refuses a missing tag, another commit or a
  hold. The site's reader lists 0.1.2 as awaiting measurements, and still replays both earlier receipts.
- **Registration:** no false statement found. The `evidence` branch has no scaling bundle for 0.1.2. wd-256 has no
  sync flush, but its one-thread streaming and command cells do run the function that 0.1.2 rewrote.
- **Dry run,** untimed, on a 4-CPU VM, made just before the reviewed commit with the same pins and scripts: all 32
  outputs exact.
- **Not checked:** anything on the i9 itself, and the recipe's refusal and timeout paths, whose code is 0.1.1's.

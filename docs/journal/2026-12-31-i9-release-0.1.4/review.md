# Independent review · 0.1.4's release scaling run · 31 December 2026

**PROCEED,** at `0f6f0843f52ce31034243bc9f9c3686dc09f23f9`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed, but for one phrase of the registration, below. This note is its 13th.

- **Method:** against 0.1.3's v2 freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.4 entry (and 0.1.3's
  receipt, attached after its run). The recipe's shared body is the one that 0.1.3 ran.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `60b9bd0daeb3bf150b7c112d695e2f9827177b10`, and its files are
  that commit's.
- **Gate and reader:** run with stand-in git answers, the gate accepts this recipe's own tag at the head, and refuses a missing tag, another
  commit, a hold or a changed checkout. The site's reader lists 0.1.4 as awaiting measurements, and still replays the four earlier receipts.
- **Registration:** every link and figure checked. One phrase was ambiguous and is reworded: 7.8 GB/s is 0.1.3's own release curve at
  20 threads, not the paired receipt's figure (7.7). It is an expectation and touches no rule. The `evidence` branch has no scaling bundle for 0.1.4.
- **Dry run,** untimed, on a 4-CPU VM, at the reviewed commit: all 32 outputs exact. The coordinator ran it, not the reviewer.
- **Not checked:** anything on the i9 itself, and the recipe's refusal and timeout paths, whose code is 0.1.3's.

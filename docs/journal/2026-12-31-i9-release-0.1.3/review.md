# Independent review · 0.1.3's release scaling run · 31 December 2026

**PROCEED,** at `9cc2f6656a29cc35d3a650e6d2b0b3c65de4f2cf`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed. This note is its 13th.

- **Method:** against 0.1.2's v2 freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.3 entry (and 0.1.2's
  receipt, attached after its run). The recipe's shared body is the one that 0.1.2 ran.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `5da1c63d41af36b8a8ddac9334f08cb102606c7e`, and its files are
  that commit's.
- **The new dependency:** the unchanged `build.sh` builds 0.1.3 with `bytemuck` and links the API driver.
- **Gate and reader:** run with stand-in git answers, the gate accepts this recipe's own tag at the head, and refuses a missing tag, another
  commit, a hold or a changed checkout. The site's reader lists 0.1.3 as awaiting measurements, and still replays the three earlier receipts.
- **Registration:** no false statement found. The `evidence` branch has no scaling bundle for 0.1.3.
- **Dry run,** untimed, on a 4-CPU VM, at the reviewed commit: all 32 outputs exact. The coordinator ran it, not the reviewer.
- **Not checked:** anything on the i9 itself, and the recipe's refusal and timeout paths, whose code is 0.1.2's.

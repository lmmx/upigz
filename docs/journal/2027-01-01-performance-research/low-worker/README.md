# Two workers on 0.1.6: scripts and results

Behind [the entry](../low-worker.md). Nothing here is built into the crate. Paths are the research host's, under `/root/w`.

- `results.txt`: every timed cell, the instruction counts, and the correctness and memory-limit counts.
- The timings are by the review's [`ab.py` and `driver.rs`](https://github.com/lmmx/upigz/tree/master/research/candidate_review).
- `members.py`: makes the files of 64 KiB, 1 MiB and 8 MiB members from wd-256.
- `fuzz.rs`: this branch against 0.1.6 on random files, through `decode` and `decode_to`.
- `limits.sh`: launches of each under `ulimit -v`.

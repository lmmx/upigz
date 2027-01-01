# Review of the candidates for after 0.1.6

The scripts and raw results behind
[the journal entry](../../docs/journal/2027-01-01-performance-research/library-candidates-review.md).
Nothing here is built into the crate. Paths are the review host's: `/root/w/src/<arm>` held a checkout of
each arm, `/root/w/t/<arm>` its command and `/root/w/drv/<arm>` the driver built against it.

- `results.txt`: every timed cell, and the correctness, memory-limit and read counts.
- `ab.py`: paired timing of two arms. `driver.rs`: the library's caller that it times.
- `long_block.py`, `stored.py`: the valid files that the bounded file input gets wrong.
- `fuzz.py`: each arm against 0.1.5 on random files, whole and damaged (needs `deflate` and `zopfli` from PyPI).
- `cli-input-repair.patch`: the repair of those two faults, on `05b811bd`. Not reviewed.

# The command's input, read on several threads

Scripts and results behind
[the journal entry](../../docs/journal/2027-01-01-performance-research/cli-input.md).
The change is `src/decode/load.rs`. Paths are the research host's: `/root/w/t/<arm>` held each
arm's build, and `/root/w/corpus` the files.

- `results.txt`: every timed cell, and the correctness and memory-limit counts.
- `ab.py`: paired timing of two commands, with an A/A arm. `cold.py`: the same with the file dropped from the cache.
- `check.py`: the two commands against each other, on the kinds of file that the bounded input got wrong and on random files (needs `deflate` and `zopfli` from PyPI).
- `limits.sh`: launches under a limit on address space.
- `read_cost.rs`, `read_cost_cold.rs`: the read alone, before anything was built.
- `windows_probe.patch`, `windows_probe.py`: what cutting the decode into windows costs, on `90114aa6`.
- `corpora.py`: the many-member and small files, from wd-256.

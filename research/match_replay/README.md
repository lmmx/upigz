# The bounded replay loop (R1) on 0.1.8

Scripts and results behind [the journal entry](../../docs/journal/2027-01-01-performance-research/match-replay.md).
The change is `replay_runs` in `src/decode/replay.rs`. WORK is a directory with `src/base` (0.1.8), `src/r1` (the
change on it) and `corpus/` (`wd-256.gz` and `silesia.gz`, by their registered digests).

- `results.md`: every timed cell. `four-workers.jsonl.gz`, `wider.jsonl.gz`: the rows, in the order they ran.
- `build.sh`: one source in one build. `corpora.py`: the two made files.
- `ab.py`, `score.py`: paired timing with two copies of 0.1.8, and its table.
- `damage.py`: 2,000 damaged files. It asks for equal partial output, which 0.1.8 doesn't give against itself. `damage2.py` shows that, and `damage3.py` is the check that replaced it.
- `limits.py`: both contracts under limits on address space.

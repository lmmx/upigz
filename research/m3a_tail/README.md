# M3a's stream, with its scheduling as switches

For the plan in [`docs/journal/2026-12-27-m3a-tail-plan.md`](../../docs/journal/2026-12-27-m3a-tail-plan.md): is
M3a's latency less variable if idle workers aren't started, or aren't woken? The decoder is the repaired M3a
(`research/m3a_repaired`) and this changes only who runs and who is woken. There is no `unsafe` code here.

| switch (`Sched`) | repaired M3a | with the switch |
|---|---|---|
| `cap_workers` | starts every thread asked for | starts no more than the stretch has chunks. A chunk is in pass 1 or in replay, never both, so there are never more jobs than that |
| `targeted` | wakes every sleeper at every transition | wakes one worker for each job that is ready, and the writer only for its next chunk |
| `keep_len` | zeroes an output buffer again for each chunk | doesn't. This is about the median, and is kept apart from the other two |

**Fresh output has none of them.** It starts no more workers than chunks already, and its threads never wait on a condition
variable. `src/fresh.rs` only adds the probe.

- `derive.py` writes `src/{lib,stream,fresh}.rs` from the repaired crate's by exact edits, and `derive.py --check`
  says if they have drifted. Edit it, not them. The block finder, tables and token code are the repaired crate's files.
- `tests/schedule.rs` runs all eight settings on whole, damaged and many-member files, on gzip files stored inside
  gzip files (whose chunks start falsely), and with sinks that fail and panic. Each gives the repaired M3a's bytes in order, or
  refuses what it refuses, and always ends. The error's wording isn't compared.
- A test inside `src/stream.rs` makes a worker panic, on all eight settings: the decode ends, and the next one is right.
- `wake_model.py` tries every interleaving of the targeted wakeups on small cases (197,330 states): none hangs. It
  is a model written by hand, and leaves out false starts and errors, which the tests cover.
- **An independent review** ran 31,565 more decodes, with refused threads and panics injected in the decoder: no hang, wrong
  byte or output out of order. With the probe off it could not tell the shipped setting from the repaired crate's time, to
  within the VM's 1 to 2%.
- `src/bin/tail_probe.rs` counts wakeups and times the arms. `data/` has its output from a 4-CPU cloud VM, commit
  `d83865a5` of the repaired crate, whose decoder is the same today. Four CPUs can count wakeups. They can't show what a wakeup costs on 20 threads.

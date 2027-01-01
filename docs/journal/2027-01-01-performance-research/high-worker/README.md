# High-worker scaling: scripts and raw results

Behind [the journal entry](../high-worker-scaling.md). Paths are the research host's: `/root/w/src/<arm>` held each
arm's source, `/root/w/drv/<arm>` the driver built against it, `/root/w/t/<arm>` its command (`R` is 0.1.6).

- `i9_19_over_20.py`: 19 workers against 20 on the i9, from the evidence bundle `i9-compete-0-1-5/20261231T232454Z`.
- `ab.py`, `driver.rs`, `timings.jsonl`: the paired timings on the cloud machine. Each line of the results is a cell and its rounds, as
  milliseconds of wall time, milliseconds of processor time and MiB at the peak.
- `par.py`, `fz.py`: output and errors of the two parts of AB2, on whole files and on 900 random ones, a third of them cut short and a third with a changed bit.
- `cpus20.c`, `route.py`, `lim.py`, `err.py`: the successor, made to see 20 processors: threads started, limits on address space, damaged files.
- `caller-takes-chunks.patch`, `ab2-on-0.1.6.patch`: the two stopped arms. Each applies to `8e0b991e` with `lut.rs` taken from `43bf7f1`. Not reviewed.

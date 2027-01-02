# Independent review of 0.1.10's release scaling run

**2 January 2027 · by the thread that reviewed 0.1.10's qualification, and wrote neither.** Read at `dc88b9a0b05708939561a92e45a0936f599f3c54`. **PROCEED. Nothing has to change.**

## Checked

- **The freeze:** all 12 entries match. Against 0.1.9's, only `.just/bench.just`, `series.json` and the registration differ, and 0.1.9's review isn't carried over. `bench.just` gains one recipe and a comment. `series.json` gains 0.1.9's receipt, which is the one I verified, and 0.1.10's entry.
- **The crate:** crates.io serves the pinned SHA-256, `855afb87…`. Its VCS commit is `4279cd1f`, and its `src`, `Cargo.toml` and `Cargo.lock` are that commit's.
- **What to expect:** 6%, 14%, 13% and 13% on 4, 10, 16 and 20 threads are `slabonly`'s `cli` cells in the result. In the source, whole output and streaming from memory have no change but visibility and one more field that is freed with the rest.
- **The untimed check:** I ran the `just` recipe itself with `1`, on a 4-CPU cloud machine. It built the published crate, and every byte check passed.
- **No earlier attempt:** there is no bundle, and no ready or hold tag, for this recipe.
- **The controls** are unlikely to fail by noise. I drew again from 0.1.9's release run, and from this source's rows in its qualification. With 112 pairs on the command, none of 4,000 draws left the limits.

## One note, not a condition

"One and 2 threads don't run the changed code" is true of the slab input. But 2 threads do use `load.rs`, where the limit for calling a read slow went from 1 to 4 ms. The qualification found 2 threads level, 1.005 [0.996, 1.015], so the expectation stands.

## Not checked

- CI was still running on this commit. It must be green before the ready tag.
- Nothing was timed here, and I didn't read the qualification's bundle again beyond one source's command rows.
- Whether another repository has the workstation now.

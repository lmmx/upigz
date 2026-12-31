# Registration: published upigz 0.1.3 beside the same gzip decoders, on the i9-10900K

**31 December 2026. One descriptive attempt, frozen before its data.** The
[0.1.0 comparison](../2026-12-30-compete-0.1.0/registration.md) ran on 30 December and every one of its
controls held. Three releases have followed it. How does 0.1.3, the current one, compare with the same
decoders on the same machine?

Louis asked for this refresh on 31 December, so that the public page needn't join 0.1.3's times from one
run to rivals' times from another.

## The method is 0.1.0's, unchanged

[Its registration](../2026-12-30-compete-0.1.0/registration.md) is the whole method: the three files, the three
contracts, the rivals, the worker counts, the pairs and batches, the intervals, the verdicts, the control
and what stops a run. `contracts.py`, `measure.py`, `conform.py` and `pins.json` are byte for byte what its
freeze lists. Only these differ:

| | 0.1.0 | 0.1.3 |
|---|---|---|
| Recipe | `bench-i9-compete-0-1-0` | `bench-i9-compete-0-1-3` |
| upigz | `upigz-0.1.0.crate` | [`upigz-0.1.3.crate`](https://static.crates.io/crates/upigz/upigz-0.1.3.crate), SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, from commit `5da1c63d41af36b8a8ddac9334f08cb102606c7e` |
| upigz's two programs | in `i9-bins.tar.xz` | in `upigz-0.1.3.tar.xz`, unpacked over them |
| Order of the arms in each round | shuffled from the recipe's name | the same rule, so another shuffle |

- **The 20 other programs are the same files,** from the same archive, each checked by digest before
  anything runs. They are the decoders' current versions as of 30 December.
- **upigz's two are built as 0.1.0's were,** by [refresh.sh](../../../bench/compete/refresh.sh): the published
  crate, Rust 1.99.1, x86-64-v3, on Ubuntu 24.04. The library driver is the same source, compiled over the
  new crate ([refresh/](../../../bench/compete/refresh/)).
- **`i9.py` and the recipe changed only to take the version** from `i9.json` and to unpack those two programs.
- **`bench/scaling/series.json` has gained releases since.** This harness reads only its machine identity from it.

## Reading it

The same rules as 0.1.0's: a verdict is about one file, one contract and one worker count, and a
file and contract whose control fails keeps its throughputs and loses its verdicts.

**No figure is taken from the 0.1.0 run.** A change between the two pages of results is between separate
runs, and is not a measurement of what changed in upigz. Those comparisons were paired, in each
release's own qualification.

## Cost, and what it decides (performance policy §4a)

**One hour.** 0.1.0's attempt took 60 minutes from start to submission, checks included. The limit is two hours.

1. **The decision.** What [the public comparison](https://lmmx.github.io/upigz/benchmarks/alternatives/) shows first.
   - *Complete:* 0.1.3's results lead the page, with every verdict, those against upigz included. 0.1.0's stay below.
   - *A control fails:* that file and contract shows throughputs marked as having no verdict.
   - *Invalid or refused:* the page goes on leading with 0.1.0, labelled so, and says that the refresh failed.
2. **Why each condition matters.** As registered for 0.1.0. Since then 0.1.1 changed the one-thread route, and 0.1.3 the
   whole-output route on many threads, so 1 worker and the fresh contract are where the picture may change. The
   command and streaming cells are re-timed because they share those rounds' question: where the current
   release stands.
3. **Why nothing cheaper will do.** The release receipts time 0.1.3 beside libdeflate 1.25 alone, on one file. The
   research VM failed its control in 8 of 9 cells.

It is no release gate, changes no default, and there is no second run to improve a result.

## Order

It enters the shared queue behind what is registered there, under the machine lock that mibz2's runs take.
The reviewed files are listed in `bench/i9-compete-0.1.3.frozen`:
`sha256sum -c bench/i9-compete-0.1.3.frozen`. The untimed check is `just bench-i9-compete-0-1-3 1`.

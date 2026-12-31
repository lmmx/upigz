# Registration: published upigz 0.1.5 beside the same gzip decoders, at every worker count from 1 to 20

**31 December 2026. One descriptive attempt on the i9-10900K, frozen before its data.** The
[0.1.0 comparison](../2026-12-30-compete-0.1.0/registration.md) ran on 30 December at 1, 4, 10 and 20 workers, and
every one of its controls held. Five releases have followed it. How does 0.1.5, the current one, compare with
the same decoders on the same machine, and how does each of them scale?

Louis asked on 31 December for a matched run of the current release, then for every worker count from 1 to 20. This is
one run for both. It was registered for 0.1.3 first, then for 0.1.4. Louis chose each time to wait for the next release,
so neither was started and nothing was timed. Only the release changed.

## The method is 0.1.0's

[Its registration](../2026-12-30-compete-0.1.0/registration.md) is the whole method: the three files, the three
contracts, the rivals, the intervals, the verdicts, the control and what stops a run. `contracts.py`, `measure.py`,
`conform.py` and `pins.json` are byte for byte what its freeze lists. Only these differ:

| | 0.1.0 | 0.1.5 |
|---|---|---|
| Recipe | `bench-i9-compete-0-1-0` | `bench-i9-compete-0-1-5` |
| upigz | `upigz-0.1.0.crate` | [`upigz-0.1.5.crate`](https://static.crates.io/crates/upigz/upigz-0.1.5.crate), SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`, from commit `82faf6d60cc887c1d3dec695ffca30dd523f5ca1` |
| upigz's two programs | in `i9-bins.tar.xz` | in `upigz-0.1.5.tar.xz`, unpacked over them |
| Requested workers | 1, 4, 10, 20 (no 4 on wd-race) | 1 to 20, every one, on all three files |
| Pairs in the fresh contract | 8 | 12 |
| Order of the arms in each round | shuffled from the recipe's name | the same rule, so another shuffle |
| Time limit | 2 hours | 6 hours |

- **The 20 other programs are the same files,** from the same archive, each checked by digest before
  anything runs. They are the decoders' current versions as of 30 December.
- **upigz's two are built as 0.1.0's were,** by [refresh.sh](../../../bench/compete/refresh.sh): the published
  crate, Rust 1.99.1, x86-64-v3, on Ubuntu 24.04. The library driver is the same source, compiled over the
  new crate ([refresh/](../../../bench/compete/refresh/)).
- **`i9.py` changed only to take the version** from `i9.json` and to unpack those two programs.
- **`bench/scaling/series.json` has gained releases since.** This harness reads only its machine identity from it.

- **One statement of 0.1.0's no longer holds:** that one upigz worker uses 1.13 to 1.21 CPUs in the fresh contract. Since 0.1.3 there is no second
  thread. CPU time is reported beside every row, as before.

**A decoder that has only one decoding thread is still timed once a round,** as before, in the same rounds as everything
else. At more than one worker it is a fixed reference, not a matched rival. It gets no verdict there.

## Why the pairs are what they are

- **CLI stays at 24 pairs and streaming at 48.** On 0.1.0's own rows, the control's interval over half as many streaming
  pairs left ±5% in one of the six halves. Half the pairs in both would save about 87 minutes, and could cost
  a contract its verdicts. All six halves of the CLI's held, the closest at 0.954, so its case is precision rather than the control.
- **Fresh goes from 8 to 12.** The interval is corrected over every rival's row in one file and contract. That is 61 to 107
  rows here, against 10 to 27 before. With 8 pairs the correction alone would widen fresh's intervals by about a quarter. Four more
  pairs more than give that back, for about 13 minutes.

- **CLI and streaming intervals widen too,** by 16 to 30%, because their pairs stay the same. Half of 0.1.0's were within about 1.5%.
  rapidgzip without its check is a family of its own: 20 rows, against 3 or 4.

## What is reused, and what is not

- **Nothing is taken from another run into a verdict, a ratio or a curve.** All of it needs upigz and the rival in the same rounds.
- **Each release's own receipt,** such as [0.1.3's](../2026-12-31-i9-release-0.1.3/result.md), has upigz at nine worker counts on wd-256, beside libdeflate alone.
  No other rival was in its rounds, so it can't supply any of these comparisons. It stays the release history's.
- **0.1.0's comparison** keeps its own place on the page. A change between the two is between separate
  runs, and is not a measurement of what changed in upigz. Those comparisons were paired, in each
  release's own qualification.

## Cost, and what it decides (performance policy §4a)

**About 4 hours, once, unattended:** 3½ of timing and half an hour of checks. That is 0.1.0's own times on the i9, interpolated between its worker
counts. 0.1.0's attempt took one hour. The checks write each arm's output to the cache disk once and delete it: about
500 GB in all.

**The longer run risks more.** Any failure that makes the attempt INVALID can now lose 4 hours. Over 0.1.0's hour no throttle counter rose and the
peak was 80 °C, against a limit of 90.

1. **The decision.** What [the public comparison](https://lmmx.github.io/upigz/benchmarks/alternatives/) shows first.
   - *Complete:* 0.1.5's results lead the page, with every verdict, those against upigz included, and a scaling curve
     for each decoder. 0.1.0's stay below.
   - *A control fails:* that file and contract shows throughputs marked as having no verdict.
   - *Invalid or refused:* the page goes on leading with 0.1.0, labelled so, and says that this run failed.
2. **Why each condition matters.** Louis asked for each worker count. A reader has the CPU they have: 2, 6, 8, 12 and 16
   are common, and none was measured. On Wikidata gzippy changes from one thread to many somewhere between 4 and 10
   workers, and upigz's command was slower at 20 than at 10, so neither curve can be read off four points. On Silesia gzippy was already parallel
   at 4, and upigz was slightly faster at 20. Since 0.1.0, 0.1.1
   changed the one-thread route, 0.1.2 one-thread streaming, 0.1.3 the whole-output route on many threads, 0.1.4 mainly
   streaming's storage and scheduling on many, and 0.1.5 how repeated text is copied on two threads or more.
3. **Why nothing cheaper will do.** No other receipt has these rivals beside 0.1.5. The research VM has 4 virtual CPUs,
   and failed its control in 8 of 9 cells.

It is no release gate, changes no default, and there is no second run to improve a result.

## Order

**It goes last.** Louis asked for it after the release and StreamPool work, which 0.1.4 and 0.1.5 are. It joins the shared queue behind what is
there, under the machine lock that mibz2's runs take, and behind any i9 run that 0.1.5's own release needs.

The reviewed files are listed in `bench/i9-compete-0.1.5.frozen`:
`sha256sum -c bench/i9-compete-0.1.5.frozen`. The untimed check is `just bench-i9-compete-0-1-5 1`.

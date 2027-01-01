# High-worker scaling, after 0.1.6

**1 January 2027 · The rest of AB2, moved onto 0.1.6 and timed by itself. Neither half earns an i9 slot. A much smaller change does better on the evidence there is, and is offered to 0.1.7.**
Rules, each posted before its data: [the two halves](https://github.com/lmmx/upigz/pull/2#issuecomment-8281929994), [the successor](https://github.com/lmmx/upigz/pull/2#issuecomment-8282052606).
[Scripts and every result](high-worker/README.md).

**Base.** 0.1.6, `8e0b991e`. The published crate (`df442cc0…`) has the same `src` and `Cargo.lock`. The timings add 0.1.7's branchless finder check to it, so that its gain isn't counted twice.

## What the i9 had already measured

Streaming runs its workers and the calling thread, which writes. So 20 workers on the i9's 20 processors are 21 threads. The 0.1.5 comparison
timed both 19 and 20, in the same rounds:

| 19 workers over 20, time | Streaming | Command |
|---|---|---|
| wd-256 | 0.959 [0.954, 0.965] | 0.976 [0.967, 0.986] |
| wd-race | 0.943 [0.940, 0.946] | 0.968 [0.963, 0.973] |
| Silesia | 0.984 [0.979, 0.988] | 0.991 [0.986, 0.997] |

Twenty is the default there. This is most of what AB2 was forecast to gain at 20 workers on Wikidata (6.8 to 9.6%).

## The two halves of AB2

Ratios of time on the 4-processor cloud machine, 24 pairs unless said. Below 1 is faster.

| | The calling thread also takes chunks | All of AB2's remainder |
|---|---|---|
| wd-256 streaming, 4 workers | **1.053 [1.015, 1.092]** | 1.009 [0.967, 1.054] |
| the same, run again with 40 pairs | **1.044 [1.001, 1.090]** | 0.967 [0.932, 1.003] |
| Silesia streaming, 4 workers | **1.061 [1.033, 1.090]** | 0.982 [0.946, 1.020] |
| wd-256 streaming, 2 workers on 2 processors | 0.970 [0.933, 1.009] | 0.981 [0.942, 1.021] |
| wd-256 streaming, 3 on 3 | 1.001 [0.974, 1.029] | 1.014 [0.975, 1.055] |
| wd-256 streaming, 10 and 20 workers | same code path | 0.975 and 0.981, both including 1 |
| Silesia streaming, 10 workers | same code path | 0.974 [0.953, 0.996] |
| wd-256 whole output, 4 and 10 | same code | 0.970 and 0.976, both including 1 |
| Silesia whole output, 10 | same code | 0.977 [0.942, 1.013] |

- **The calling thread taking chunks: stopped** by its rule. The likely cause, which wasn't traced: while it is inside a chunk, of 1 MiB here, nothing is
  written, and the two output buffers fill behind it.
- **Finding overlapped with decoding: not taken forward.** With the branchless check already in, what is left is 2 to 3% at most, and on
  Wikidata no interval excludes 1. It rewrites about 770 lines of the finder and both pipelines. Against the first half it did pass the posted rule in one
  cell (0.926 [0.889, 0.964]), but the first half is the arm that lost there. The rule should have compared it with the base, and is read the stricter way.
- **Both are exact.** 80 whole-file decodes and 900 random files, whole and damaged, gave the base's output and errors.

## The successor

Asked for as many streaming workers as there are processors, if that is 20 or more, upigz runs one fewer. The calling thread's job doesn't change. So 20 workers
on the i9 become the decoder that 19 already is, buffers included.

- **Forecast for the i9,** at 20 workers: the table above. Everywhere else, and for whole output: no change. It raises the default, not the peak, which is already at 19.
- **Why 20.** Below it, one worker is a larger share of the machine than the 4 to 6% it saves. A 16-processor machine might gain too, and hasn't been measured.
- **Checked** on a machine made to look like 20 processors: it starts 37 threads over the decode, as 19 workers do, where 0.1.6 starts 39. 150 files, 100 of them
  damaged, gave 0.1.6's output and errors. 132 launches under 11 limits on address space all decoded, as 0.1.6's did.
- **Not yet known:** the i9's own verdict. The table is from 0.1.5, and 0.1.6 left this path as it was except for asking for room first.

## Left for a later idea

- At 20 processors the limit is now mostly the processors themselves: 18.2 of them are busy on wd-race at 19 workers, and each further worker adds 1 to 2%. More than that has to come from doing less work in each chunk.
- A calling thread that helps must be able to stop part of the way through a chunk, or write from inside one. Nothing here prices that.

## Readback: the i9's verdict, 1 January 2027

The successor passed in [0.1.8's qualification](../2027-01-01-i9-qual-0.1.8/result.md) and is merged (#106, in #107). Streaming at 20 workers, over the same source without it:

| | Forecast | Measured |
|---|---|---|
| wd-256 | 0.959 | 0.9521 [0.9426, 0.9618] |
| wd-race | 0.943 | 0.9389 [0.9354, 0.9423] |
| Silesia | 0.984 | 0.9790 [0.9709, 0.9872] |

Each came out slightly better than forecast. Twenty workers is now faster than 16 on wd-256, 11.18 GB/s against 10.71, where before it was level or behind. Nineteen wasn't timed in that run. Still
unmeasured: machines with more than 20 processors, and whether the cutoff should be lower.

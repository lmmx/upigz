# Ten threads, placement and the change to twenty

This is the [supplementary check specified at CP36](PLACEMENT.md).
Its 36 rows describe repeated W3 settings from an earlier qualification.
They do not enlarge the v5 accuracy sample.

The [table](../evidence/v5/readback/placement.tsv) retains the three
measured medians at default chunks, both quarter-chunk medians, four
ratios with paired resampling ranges, and the frozen scaling ratios at
both chunk sizes. `t10_mask` is unrestricted time / restricted time.
`t10_t20` is unrestricted 10-thread time / 20-thread time. A ratio
above one favors the denominator. `q` denotes quarter-size chunks.
`gt1_passes` counts ratios above one in the four individual passes.

## Restricting the CPU mask

| Boundary | Settings | Median absolute change in ratio | Range of unrestricted / restricted | Above one in all four passes |
|---|---:|---:|---:|---:|
| Stream | 12 | 0.19% | 0.9977–1.0055 | 2 |
| Fresh 4 KiB call | 12 | 0.69% | 1.0003–1.0335 | 8 |
| Same call plus release | 12 | 1.85% | 1.0004–1.0533 | 8 |

On `wd-256`, M3a took 40.70 and 40.63 ms in streaming mode. The
corresponding fresh call took 46.61 and 45.16 ms. Including release
gave 61.30 and 58.52 ms, with an unrestricted / restricted ratio of
1.0475 [1.0400, 1.0606]. The two M3a replicas also gave 1.0587 and
1.0462 for the inclusive ratio. At this same boundary, changing to
twenty threads still gave a larger shift. Either ten-thread time
exceeded the twenty-thread median of 50.03 ms.

The last column of the ledger is the largest absolute percentage
difference between either A/A copy and the main M3a median over all five
settings in a row. M1 and M0 have no A/A copies and show `NA`.
Its median over 12 rows was 0.71% and the maximum
was 2.61%. These controls caution against interpreting sub-percent
shifts. The whole-start ratios of cycles to task-clock were
4.880–4.898 GHz. No start increased the package throttle count. These
counters cover the mixed harness, including its unmatched master.

## Where the scheduling approximation fails

For M3a on `wd-64` with 1 MiB chunks the frozen input has **ten**
surviving chunks, nine search intervals and no discarded start. The
pipeline spawns ten or twenty workers in addition to the caller. The
search phase uses nine in either case. See the [pinned implementation](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/integration_candidate/src/m3a/pipeline.rs#L831-L1062)
and the [DAG](workload.py). The simulator never has more than ten
simultaneous useful jobs here. The modeled critical launch cost is
154 µs in both cases and critical SMT cost is zero. Its wall estimates
are 12.3767 and 12.3765 ms, essentially a tie. Removing SMT gives the
same ratio. Removing scheduling gives exactly one.

The older start medians were 12.2863 versus 14.8837 ms, a ratio of
0.8255 [0.8050, 0.8408]. Substituting the restricted ten-thread run
gives 0.8243 [0.8045, 0.8374]. All four passes favor ten. At quarter
chunks there are 39 surviving chunks and the gap narrows to 0.9519
[0.9434, 0.9598]. The model now charges a sibling penalty and projects
0.8658. Thus a single charge proportional to thread count would obscure
the difference between the two geometries.

The later [primary W3 observations](../evidence/v5/readback/walls.tsv)
show the same direction at 1 MiB, with a smaller gap. In the default
layout wall increased from 12.22 to 13.36 ms. Median process CPU
increased from 108.57 to 112.04 ms, while CPU time per wall fell from
8.89 to 8.38. The second layout also falls from 8.92 to 8.38. In the
model, mean occupied slots stay at 9.18 in both cases.

One candidate mechanism is work done by awakened threads that find no
job. The implementation broadcasts on multiple transitions and checks
queues under a mutex. [The simulator](engine.py) charges wake and
broadcast when dispatching a useful job. It does not execute a
wake–lock–check–sleep cycle on every idle worker. The observations
identify missing CPU work and lost overlap together. They cannot
assign the excess to a lock, an idle thread or a hardware resource.

## Sensitivity to the frozen charges

| Geometry | Rows | Median absolute ratio error | Remove SMT | Remove scheduling | Frozen exact ties |
|---|---:|---:|---:|---:|---:|
| Default | 36 | 2.72% | 2.72% | 2.76% | 16 |
| Quarter | 36 | 9.75% | 19.58% | 11.85% | 0 |

These medians use `100 × abs(predicted ratio / measured ratio − 1)`
over the ten-to-twenty comparisons only. Ties include cells with too
few jobs to use extra workers. A small default median conceals large
individual misses. At quarter size removing SMT worsens magnitude
while the central sign count goes from 25 to 26 out of 36. This is
weak evidence for a resource penalty and poor evidence for its exact
price. No substitute forecast was selected.

## Reproduction

Run from the interface root with Node 20 or newer, Git, GNU tar and
the existing archived object. The script verifies the input digests,
40 starts, order and 59,040 rows including warmups. It runs negative
checks for an omitted sample, a failed decode, an out-of-order round
and an altered release, and a positive check for matched resampling.

```sh
node v5/placement.mjs > /tmp/cfar-placement.tsv
diff -u evidence/v5/readback/placement.tsv /tmp/cfar-placement.tsv
```

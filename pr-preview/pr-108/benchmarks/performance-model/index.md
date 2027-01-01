# Performance model

Before upigz changes how it decodes, a model counts the work that the new design would do on a set of files. It counts bytes moved, pages of memory first touched and threads kept waiting. It multiplies each count by a price, which is the time that work takes on one machine. The sum is a forecast of how long the design will take.

This page checks those forecasts against what the machines then measured. It also shows where the time goes inside each call, and how busy the threads are.

The charts need JavaScript. The [tables](<#every-figure>) hold their main figures.

## How to read it

- **Forecast** means that the numbers were committed before the measurement, and haven't changed since. The build checks that in the repository's history.
- **Fitted** means that the model was adjusted to that measurement. Agreement there proves nothing.
- **Retrospective** means that the comparison was made, or can only be shown to have been made, after the fact.

The three contracts are timed differently, and [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-108/benchmarks/#what-the-clock-includes>) says how. A forecast for one is never scored against another.

A price is only as good as the code it was measured on. When that code changes, the price is marked **invalidated** until something measures it again. **Provisional** prices were assumed, never measured by themselves. A **stale** one has been contradicted by a later measurement, or prices work that upigz no longer does.

When newer code is priced again, the old price stays listed and names the one that replaced it.

**Stage shares** are of the time that you wait, not of processor time. Processor time added up over threads is longer than the wait, and says little about what to speed up. Memory is forecast apart from time, in the peak RSS studies above.

The VM is a shared 4-core cloud machine. Its results choose what to try next. The i9 decides.

## Every figure

The [full record](<https://lmmx.github.io/upigz/pr-preview/pr-108/assets/performance-model.json>) holds these figures and the rest, with their sources. Its format is [shared with mibz2](<https://lmmx.github.io/upigz/pr-preview/pr-108/assets/data/performance-model-schema.json>).

**Show the tables**

### Forecasts

| Study | Contract | Machine | Kind | Cells | Error |
| --- | --- | --- | --- | --- | --- |
| Fresh output on the i9, 0.1.3 | Fresh whole-output API | i9-10900K | Forecast | 9 of 9 | 9.2% median, 12.0% mean |
| Fresh output on the i9, 0.1.3 against 0.1.2 in one run | Fresh whole-output API | i9-10900K | Forecast | 5 of 5 | 6.2% median, 14.0% mean |
| Fresh output on a VM, 0.1.3's design against 0.1.2 | Fresh whole-output API | 4-vCPU VM | Forecast | 48 of 48 | 13.1% median, 17.2% mean |
| Number of writes, 0.1.2 on one thread | Bounded streaming API | machine-independent | Forecast | 13 of 13 | 13 of 13 exact |
| Command to /dev/null on a VM, 0.1.2 less 0.1.1 | CLI end-to-end | 4-vCPU VM | Forecast | 13 of 13 | 29 ms mean |
| Command into a pipe on a VM, 0.1.2 less 0.1.1 | CLI end-to-end | 4-vCPU VM | Forecast | 13 of 13 | 151 ms mean |
| Streaming on a VM, 0.1.1's design against 0.1.0 | Bounded streaming API | 4-vCPU VM | Forecast | 24 of 24 | 7.8% median, 38.7% mean |
| Fresh output on a VM, 0.1.1's design against 0.1.0 | Fresh whole-output API | 4-vCPU VM | Forecast | 24 of 24 | 4.9% median, 7.0% mean |
| Storage in the streaming decoder | Bounded streaming API | i9-10900K | Forecast | 8 of 8 | 4.2% median, 3.8% mean |
| Storage in the streaming decoder, v2 (10T scheduling fix) | Bounded streaming API | i9-10900K | Forecast | 8 of 8 | 0.3% median, 0.4% mean |
| Cheaper copying in the streaming decoder, 0.1.5 | Bounded streaming API | i9-10900K | Forecast | 2 of 2 | 6.7% median, 6.7% mean |
| Fresh output on a VM, 0.1.5, by the stage model | Fresh whole-output API | 4-vCPU VM | Forecast | 40 of 40 | 4.9% median, 9.3% mean |
| Streaming on a VM, 0.1.5, by the stage model | Bounded streaming API | 4-vCPU VM | Forecast | 40 of 40 | 7.0% median, 10.8% mean |
| The command on a VM, 0.1.5, by the stage model | CLI end-to-end | 4-vCPU VM | Forecast | 40 of 40 | 5.0% median, 8.8% mean |
| Fresh output on a VM, 0.1.6, by the stage model | Fresh whole-output API | 4-vCPU VM | Forecast | 40 of 40 | 6.9% median, 7.2% mean |
| Streaming on a VM, 0.1.6, by the stage model | Bounded streaming API | 4-vCPU VM | Forecast | 40 of 40 | 6.6% median, 7.8% mean |
| The command on a VM, 0.1.6, by the stage model | CLI end-to-end | 4-vCPU VM | Forecast | 40 of 40 | 6.2% median, 7.0% mean |
| Fresh output on the i9, 0.1.2 | Fresh whole-output API | i9-10900K | Fitted | 9 of 9 | 5.0% median, 5.3% mean |

### Fresh output on the i9, 0.1.3

| Threads | Forecast, GB/s | Measured \[95% interval\] | Error |
| --- | --- | --- | --- |
| 1 | 1.290 | 1.198 \[1.194, 1.201\] | \+7.7% |
| 2 | 1.530 | 1.686 \[1.679, 1.693\] | \-9.2% |
| 4 | 2.920 | 3.119 \[3.113, 3.124\] | \-6.4% |
| 6 | 4.200 | 4.531 \[4.522, 4.540\] | \-7.3% |
| 8 | 5.230 | 5.803 \[5.777, 5.830\] | \-9.9% |
| 10 | 6.620 | 6.984 \[6.934, 7.034\] | \-5.2% |
| 12 | 6.010 | 6.955 \[6.930, 6.980\] | \-13.6% |
| 16 | 6.390 | 7.684 \[7.655, 7.713\] | \-16.8% |
| 20 | 5.740 | 8.475 \[8.453, 8.498\] | \-32.3% |

### Fresh output on the i9, 0.1.3 against 0.1.2 in one run

| Threads | Forecast, time ratio | Measured \[95% interval\] | Error |
| --- | --- | --- | --- |
| 1 | 0.900 | 0.964 \[0.957, 0.972\] | \-6.7% |
| 2 | 1.082 | 1.154 \[1.145, 1.163\] | \-6.2% |
| 4 | 0.907 | 0.914 \[0.910, 0.919\] | \-0.8% |
| 10 | 0.434 | 0.425 \[0.420, 0.430\] | \+2.2% |
| 20 | 0.501 | 0.325 \[0.322, 0.327\] | \+54.2% |

### Fresh whole-output API: 0.1.5 against 0.1.4 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 0.993 \[0.985, 1.001\] | 0.993 | 1.0 to 1.0 | 296 to 296 | 65,527 to 65,528 |
| wd-256 | 2 | 0.890 \[0.882, 0.899\] | 0.889 | 2.0 to 2.0 | 302 to 302 | 67,072 to 67,075 |
| wd-256 | 4 | 0.893 \[0.889, 0.897\] | 0.895 | 3.8 to 3.8 | 305 to 306 | 68,111 to 68,122 |
| wd-256 | 10 | 0.898 \[0.874, 0.923\] | 0.900 | 9.3 to 9.4 | 304 to 304 | 68,093 to 68,096 |
| wd-256 | 20 | 0.920 \[0.911, 0.930\] | 0.919 | 17.7 to 17.7 | 310 to 310 | 70,277 to 70,267 |
| silesia | 1 | 1.002 \[0.994, 1.009\] | 1.002 | 1.0 to 1.0 | 269 to 269 | 51,751 to 51,752 |
| silesia | 2 | 0.951 \[0.944, 0.959\] | 0.951 | 2.0 to 2.0 | 277 to 277 | 53,887 to 53,862 |
| silesia | 4 | 0.954 \[0.950, 0.958\] | 0.955 | 3.8 to 3.8 | 283 to 284 | 55,604 to 55,650 |
| silesia | 10 | 0.949 \[0.936, 0.961\] | 0.961 | 9.0 to 9.2 | 280 to 280 | 55,022 to 55,022 |
| silesia | 20 | 0.909 \[0.903, 0.914\] | 0.948 | 16.5 to 17.2 | 288 to 288 | 57,614 to 57,586 |

### Bounded streaming API: 0.1.5 against 0.1.4 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.000 \[0.994, 1.006\] | 1.000 | 1.0 to 1.0 | 40 to 40 | 44 to 45 |
| wd-256 | 4 | 0.880 \[0.876, 0.884\] | 0.875 | 3.8 to 3.8 | 65 to 65 | 6,547 to 6,559 |
| wd-256 | 10 | 0.871 \[0.852, 0.891\] | 0.872 | 9.4 to 9.4 | 59 to 59 | 5,497 to 5,494 |
| wd-256 | 20 | 0.886 \[0.878, 0.895\] | 0.877 | 15.8 to 15.7 | 68 to 68 | 9,061 to 9,097 |
| silesia | 1 | 1.001 \[0.996, 1.007\] | 1.001 | 1.0 to 1.0 | 67 to 67 | 44 to 45 |
| silesia | 4 | 0.947 \[0.944, 0.950\] | 0.950 | 3.8 to 3.8 | 101 to 102 | 13,489 to 13,487 |
| silesia | 10 | 0.935 \[0.922, 0.947\] | 0.952 | 9.1 to 9.3 | 94 to 94 | 10,316 to 10,304 |
| silesia | 20 | 0.896 \[0.892, 0.901\] | 0.949 | 14.7 to 15.6 | 105 to 105 | 14,298 to 14,281 |

### CLI end-to-end: 0.1.5 against 0.1.4 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.001 \[0.995, 1.006\] | 1.000 | 1.0 to 1.0 | 40 to 40 | 9,913 to 9,912 |
| wd-256 | 4 | 0.897 \[0.895, 0.900\] | 0.879 | 3.3 to 3.2 | 65 to 65 | 16,414 to 16,413 |
| wd-256 | 10 | 0.912 \[0.898, 0.927\] | 0.876 | 6.5 to 6.2 | 59 to 59 | 15,371 to 15,358 |
| wd-256 | 20 | 0.907 \[0.900, 0.914\] | 0.880 | 10.0 to 9.7 | 68 to 68 | 18,933 to 18,611 |
| silesia | 1 | 0.999 \[0.993, 1.005\] | 0.999 | 1.0 to 1.0 | 67 to 67 | 16,784 to 16,783 |
| silesia | 4 | 0.954 \[0.952, 0.957\] | 0.948 | 3.2 to 3.2 | 101 to 101 | 30,244 to 30,226 |
| silesia | 10 | 0.948 \[0.940, 0.957\] | 0.948 | 6.4 to 6.4 | 94 to 94 | 27,056 to 27,080 |
| silesia | 20 | 0.931 \[0.925, 0.938\] | 0.949 | 9.8 to 10.0 | 105 to 105 | 31,000 to 30,990 |

### Where 0.1.6's time goes on the VM, mean of 10 files

| Contract | Workers | Search | Huffman and tables | One pass | Replay | Checksum | Buffers and writing | Start, end, hand-over | No thread at work | Threads at work |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Fresh whole-output API | 1 | 0.0% | 0.0% | 98.6% | 0.0% | 1.4% | 0.0% | 0.0% | 0.0% | 100% |
| Fresh whole-output API | 2 | 7.9% | 63.3% | 0.0% | 26.8% | 0.8% | 0.0% | 0.3% | 0.8% | 96% |
| Fresh whole-output API | 4 | 8.2% | 61.4% | 0.0% | 27.1% | 0.8% | 0.0% | 0.6% | 1.8% | 89% |
| Fresh whole-output API | 10 | 21.7% | 51.1% | 0.0% | 23.5% | 0.6% | 0.0% | 1.2% | 1.9% | 58% |
| Fresh whole-output API | 20 | 21.2% | 51.1% | 0.0% | 23.5% | 0.6% | 0.0% | 1.3% | 2.2% | 39% |
| Bounded streaming API | 1 | 0.0% | 0.0% | 97.2% | 0.0% | 1.6% | 1.2% | 0.0% | 0.0% | 100% |
| Bounded streaming API | 2 | 8.9% | 67.8% | 0.0% | 20.6% | 0.8% | 0.3% | 0.4% | 1.2% | 67% |
| Bounded streaming API | 4 | 8.5% | 65.2% | 0.0% | 22.4% | 0.9% | 0.3% | 0.7% | 2.2% | 70% |
| Bounded streaming API | 10 | 22.2% | 55.9% | 0.0% | 17.2% | 0.6% | 0.6% | 1.4% | 2.1% | 50% |
| Bounded streaming API | 20 | 21.0% | 57.1% | 0.0% | 16.3% | 0.6% | 0.9% | 1.5% | 2.7% | 33% |
| CLI end-to-end | 1 | 0.0% | 0.0% | 86.8% | 0.0% | 1.4% | 0.5% | 11.1% | 0.1% | 100% |
| CLI end-to-end | 2 | 7.6% | 60.2% | 0.0% | 18.5% | 0.7% | 0.1% | 11.8% | 1.0% | 62% |
| CLI end-to-end | 4 | 6.8% | 53.7% | 0.0% | 18.8% | 0.8% | 0.2% | 18.1% | 1.7% | 61% |
| CLI end-to-end | 10 | 19.0% | 48.3% | 0.0% | 14.9% | 0.6% | 0.4% | 15.0% | 1.8% | 44% |
| CLI end-to-end | 20 | 18.2% | 49.7% | 0.0% | 13.9% | 0.5% | 0.6% | 14.8% | 2.3% | 30% |

### Stage model against bytes alone, 120 held-out results

| Model | Median error | Mean error | Bias | Inside the 90% range |
| --- | --- | --- | --- | --- |
| Stages | 6.3% | 7.3% | \+3.1% | 95% |
| One rate | 15.4% | 35.2% | \+10.5% | 85% |
| Fixed cost and a rate | 19.5% | 30.4% | \+6.4% | 96% |

### Prices

| Price | Set | Contract | Value | Kind | Measured on | Status |
| --- | --- | --- | --- | --- | --- | --- |
| One-pass decode, one thread | i9 anchors, from the newest release run | streaming | 0.649 ms/MB | fitted | 0.1.5 | invalidated |
| Two-pass decode, thread time on 10 threads | i9 anchors, from the newest release run | streaming | 1.048 ms/MB | fitted | 0.1.5 | invalidated |
| Returning a new vector, one thread | i9 anchors, from the newest release run | fresh | 0.1851 ms/MB | fitted | 0.1.5 | invalidated |
| Returning a new vector, wall time on 10 threads | i9 anchors, from the newest release run | fresh | 0.02544 ms/MB | fitted | 0.1.5 | invalidated |
| Being a command, one thread | i9 anchors, from the newest release run | cli | 0.02916 ms/MB | fitted | 0.1.5 | invalidated |
| Being a command, wall time on 10 threads | i9 anchors, from the newest release run | cli | 0.06069 ms/MB | fitted | 0.1.5 | invalidated |
| One-pass decode | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.648 ms/MB | fitted | 0.1.2 | invalidated |
| Pass 1, to symbols | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.74 ms/MB | assumed | 0.1.2 | stale |
| Pass 2, replay and CRC | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.42 ms/MB | assumed | 0.1.2 | stale |
| Handing a window to the next chunk | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.015 ms/chunk | assumed | 0.1.2 | invalidated |
| Finding a block start | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.008 ms/chunk | assumed | 0.1.2 | invalidated |
| Page faults, one thread | i9 prices behind the 0.1.3 fresh forecast | fresh | 0.125 ms/MB | assumed | 0.1.2 | stale |
| Zero-filling the vector | i9 prices behind the 0.1.3 fresh forecast | fresh | 0.086 ms/MB | assumed | 0.1.2 | stale |
| One thread copying into the vector | i9 prices behind the 0.1.3 fresh forecast | fresh | 0.21 ms/MB | fitted | 0.1.2 | stale |
| First use of a chunk's own buffer | i9 prices behind the 0.1.3 fresh forecast | fresh | 0.14 ms/MB | assumed | 0.1.2 | invalidated |
| Symbols evicted from the shared cache | i9 prices behind the 0.1.3 fresh forecast | fresh | 0.06 ms/MB | assumed | 0.1.2 | provisional |
| Starting a thread | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.05 ms | assumed | 0.1.2 | provisional |
| Usable cores at each thread count | i9 prices behind the 0.1.3 fresh forecast | fresh | 1: 1, 2: 1.95, 4: 3.85, 6: 5.7, 8: 7.5, 10: 9.6, 12: 9.3, 16: 9.5, 20: 9.2 cores | assumed | 0.1.2 | stale |
| Page faults, slowdown with threads | i9 prices behind the 0.1.3 fresh forecast | fresh | 1: 1, 2: 1.15, 4: 1.35, 6: 1.55, 8: 1.75, 10: 2.05, 12: 2.25, 16: 2.5, 20: 2.8 times | assumed | 0.1.2 | provisional |
| One pass, per literal | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.9401 ns | fitted | 0.1.6 | current |
| One pass, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 7.349 ns | fitted | 0.1.6 | current |
| One pass, more when literals precede the match | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.902 ns | fitted | 0.1.6 | current |
| One pass, more for a match over 32 bytes long | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 7.523 ns | fitted | 0.1.6 | current |
| One pass, building one block's tables | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 3.964 µs | fitted | 0.1.6 | current |
| One pass, placing output in the vector | VM prices by stage, refitted on published 0.1.6 | fresh | 223.2 ns/kB | fitted | 0.1.6 | current |
| One pass, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.08297 ns | fitted | 0.1.6 | current |
| One pass, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.054 ns | fitted | 0.1.6 | current |
| One pass, per compressed bit | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.1973 ns | fitted | 0.1.6 | current |
| Pass 1, per literal | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.595 ns | fitted | 0.1.6 | current |
| Pass 1, per match or run | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 5.557 ns | fitted | 0.1.6 | current |
| Pass 1, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 7.019 ns | fitted | 0.1.6 | current |
| Pass 1, more when literals precede the match | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 4.555 ns | fitted | 0.1.6 | current |
| Pass 1, building one block's tables | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 3.281 µs | fitted | 0.1.6 | current |
| Pass 1, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.1987 ns | fitted | 0.1.6 | current |
| Pass 1, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.47 ns | fitted | 0.1.6 | current |
| Pass 1, more for a match over 32 bytes long | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 9.007 ns | fitted | 0.1.6 | current |
| Pass 1, more for a match over 8 KiB back | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 5.96 ns | fitted | 0.1.6 | current |
| Replay, per literal | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.00511 ns | fitted | 0.1.6 | invalidated |
| Replay, per match or run | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 1.425 ns | fitted | 0.1.6 | invalidated |
| Replay, per byte matched | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.03451 ns | fitted | 0.1.6 | invalidated |
| Replay, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 12.27 ns | fitted | 0.1.6 | invalidated |
| Replay, more when literals precede the match | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.9511 ns | fitted | 0.1.6 | invalidated |
| Replay, more for a match over 32 bytes long | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.024 ns | fitted | 0.1.6 | invalidated |
| Replay, more for a match over 8 KiB back | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 2.96 ns | fitted | 0.1.6 | invalidated |
| Replay, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.07319 ns | fitted | 0.1.6 | invalidated |
| Replay, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.7818 ns | fitted | 0.1.6 | invalidated |
| Checksum | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 18.04 ns/kB | fitted | 0.1.6 | current |
| One pass, handing output on | VM prices by stage, refitted on published 0.1.6 | streaming, cli | 0 ns/kB | fitted | 0.1.6 | current |
| First use of output memory, in replay | VM prices by stage, refitted on published 0.1.6 | streaming, fresh | 239.6 ns/kB | fitted | 0.1.6 | invalidated |
| Searching one interval for a block start | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 5.517 µs | fitted | 0.1.6 | current |
| Searching, per kB scanned | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 34.99 µs/kB | fitted | 0.1.6 | current |
| Looking for a second member | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 0.1282 µs/kB | measured | 0.1.6 | current |
| Handing one window on | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 16.06 µs | measured | 0.1.6 | current |
| Starting a thread | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 24.95 µs | measured | 0.1.6 | current |
| Waking a waiting thread | VM prices by stage, refitted on published 0.1.6 | streaming, fresh, cli | 27.05 µs | measured | 0.1.6 | current |
| Starting and ending the process | VM prices by stage, refitted on published 0.1.6 | cli | 1.817 ms | measured | 0.1.6 | current |
| Reading the compressed file | VM prices by stage, refitted on published 0.1.6 | cli | 0.3355 ms/MB | fitted | 0.1.6 | current |
| Freeing the compressed file | VM prices by stage, refitted on published 0.1.6 | cli | 0.02855 ms/MB | fitted | 0.1.6 | current |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.6 | fresh | 1: 0.992334, 2: 1.03453, 4: 1.05392, 10: 1.22147, 20: 1.30106 times | fitted | 0.1.6 | invalidated |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.6 | streaming | 1: 1.00538, 2: 1.04354, 4: 1.09012, 10: 1.28467, 20: 1.34776 times | fitted | 0.1.6 | invalidated |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.6 | cli | 1: 0.9891, 2: 1.02485, 4: 1.06122, 10: 1.24318, 20: 1.28517 times | fitted | 0.1.6 | invalidated |
| One-pass decode, per symbol | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 5.223 ms/M symbols | fitted | 0.1.2 | invalidated |
| One-pass decode, per byte | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.5424 ms/MB | fitted | 0.1.2 | invalidated |
| Pass 1, per symbol | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 3.558 ms/M symbols | fitted | 0.1.2 | invalidated |
| Pass 2, per byte moved | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.524 ms/MB | fitted | 0.1.2 | invalidated |
| Finding block starts, per byte scanned | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 50.87 ms/MB | fitted | 0.1.2 | invalidated |
| Handing a window to the next chunk | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.35 ms/MB | assumed | 0.1.2 | invalidated |
| Page faults, one thread | VM prices behind the 0.1.3 fresh forecast | fresh | 0.5433 ms/MB | assumed | 0.1.2 | invalidated |
| Zero-filling the vector | VM prices behind the 0.1.3 fresh forecast | fresh | 0.3622 ms/MB | assumed | 0.1.2 | stale |
| One thread copying into the vector | VM prices behind the 0.1.3 fresh forecast | fresh | 0.6999 ms/MB | fitted | 0.1.2 | stale |
| First use of a chunk's own buffer | VM prices behind the 0.1.3 fresh forecast | fresh | 0.6633 ms/MB | assumed | 0.1.2 | invalidated |
| Page faults, slowdown with threads | VM prices behind the 0.1.3 fresh forecast | fresh | 1: 1, 2: 1.2, 4: 1.27, 10: 1.45 times | measured | 0.1.2 | current |
| Symbols evicted from the shared cache | VM prices behind the 0.1.3 fresh forecast | fresh | 0.18 ms/MB | assumed | 0.1.2 | provisional |
| Freeing the vector | VM prices behind the 0.1.3 fresh forecast | fresh | 0.075 ms/MB | measured | 0.1.2 | current |
| Starting a thread | VM prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.12 ms | assumed | 0.1.2 | provisional |
| Moving 32 KiB of history a short way | VM prices behind the 0.1.2 write forecast | streaming, cli | 379.1 ns | measured | 0.1.1 | current |
| Moving 32 KiB of history 128 KiB | VM prices behind the 0.1.2 write forecast | streaming, cli | 1,210 ns | measured | 0.1.1 | current |
| One write to /dev/null | VM prices behind the 0.1.2 write forecast | cli | 960 ns | measured | 0.1.1 | current |
| One small write to a pipe | VM prices behind the 0.1.2 write forecast | cli | 5,170 ns | measured | 0.1.1 | current |
| One 4 KiB write to a pipe | VM prices behind the 0.1.2 write forecast | cli | 2,381 ns | measured | 0.1.1 | current |
| Copying through a pipe | VM prices behind the 0.1.2 write forecast | cli | 1.15 ns/byte | measured | 0.1.1 | current |
| A CRC call on under 64 bytes | VM prices behind the 0.1.2 write forecast | streaming, cli | 55 ns | measured | 0.1.1 | current |
| Outgrowing the private cache | VM prices behind the 0.1.2 write forecast | streaming, cli | 0.04 fraction | assumed | 0.1.1 | provisional |
| Decoding, per symbol | VM prices behind the 0.1.1 forecast | streaming | 4.211 ms/M symbols | fitted | 0.1.0 | invalidated |
| Pass 1's history ring, per byte moved | VM prices behind the 0.1.1 forecast | streaming | 0 ms/MB | fitted | 0.1.0 | invalidated |
| Pass 2, per byte moved | VM prices behind the 0.1.1 forecast | streaming | 0.4257 ms/MB | fitted | 0.1.0 | invalidated |
| Zero-filling chunk buffers | VM prices behind the 0.1.1 forecast | streaming | 0 ms/MB | fitted | 0.1.0 | invalidated |
| Finding block starts, per byte scanned | VM prices behind the 0.1.1 forecast | streaming | 54.04 ms/MB | fitted | 0.1.0 | invalidated |

### Not measured

| What | Contract | Why |
| --- | --- | --- |
| An i9 forecast for the CLI end-to-end | CLI end-to-end | Measured on the i9, but no forecast was frozen first. |
| Processor counters on the i9 | All contracts | The i9 runs record time, processor time, memory and page faults. None records instructions, cache misses or stalls for a released upigz. The instruction counts here come from Cachegrind's simulation. |
| What a faster stage would save | All contracts | A stage's share isn't what speeding it up would save, because threads overlap. The model's schedule is tested by adding work to one stage and timing the wait. Its forecast was 20.5% off at the median for 0.1.5 and 7.3% for 0.1.6, and the limit set in advance was 20%. Savings are shown only once it also holds on the i9. |
| Times by stage on the i9 | All contracts | The stages were timed on a cloud machine. The i9 run that prices them there, and scores forecasts on files that machine hasn't seen, is written and waits for the release runs ahead of it. |
| Why a literal costs what it does | All contracts | 0.1.5's worst miss is explained: bytes stored uncompressed were priced as literals. Pass 1 takes about 2.6 ns for a real literal and 0.2 ns for a stored byte. What holds a literal at 2.6 ns, waiting for each table look-up or guessing branches wrongly, needs the i9's counters by stage. |
| First use of the returned vector, timed by itself | Fresh whole-output API | It happens inside replay, one page at a time. The model has a price for it. The stage shares can't show it apart. |
| Traffic between the i9 and its memory | All contracts | Reading the memory controller's counters needs administrator rights. The planned run counts lines that reach each core instead. |
| A fresh forecast for Silesia on the i9 | Fresh whole-output API | Silesia was measured on the i9, but the forecast covers only the Wikidata file. |
| Large files joined into one, on the i9 | Fresh whole-output API | 0.1.3 was slower on them on a VM. No i9 run has timed them. |
| The build without x86-64-v3 | All contracts | Every i9 figure is for a build that targets x86-64-v3. The wheels and a plain cargo install don't. |
| 15 forecasts for the W5 experiment | Fresh whole-output API | They were written before the run, which was invalid. They have never been scored. |

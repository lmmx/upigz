# Performance model

Before upigz changes how it decodes, a model counts the work that the new design would do on a set of files. It counts bytes moved, pages of memory first touched and threads kept waiting. It multiplies each count by a price, which is the time that work takes on one machine. The sum is a forecast of how long the design will take.

This page checks those forecasts against what the machines then measured. It also shows where the time goes inside each call, and how busy the threads are.

The charts need JavaScript. The [tables](<#every-figure>) hold their main figures.

## How to read it

- **Forecast** means that the numbers were fixed before the measurement, and haven't changed since. The build checks that in the repository's history, or in the log of the run that wrote them.
- **Fitted** means that the model was adjusted to that measurement. Agreement there proves nothing.
- **Retrospective** means that the comparison was made, or can only be shown to have been made, after the fact.

The three contracts are timed differently, and [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-124/benchmarks/#what-the-clock-includes>) says how. A forecast for one is never scored against another.

A price is only as good as the code it was measured on. When that code changes, the price is marked **invalidated** until something measures it again. **Provisional** prices were assumed, never measured by themselves. A **stale** one has been contradicted by a later measurement, or prices work that upigz no longer does.

When newer code is priced again, the old price stays listed and names the one that replaced it.

**Stage shares** are of the time that you wait, not of processor time. Processor time added up over threads is longer than the wait, and says little about what to speed up. Memory is forecast apart from time, in the peak RSS studies above.

**Stage shares and counters** are the i9's, for 0.1.6. The VM is a shared 4-core cloud machine. Its results choose what to try next. The i9 decides.

## Every figure

The [full record](<https://lmmx.github.io/upigz/pr-preview/pr-124/assets/performance-model.json>) holds these figures and the rest, with their sources. Its format is [shared with mibz2](<https://lmmx.github.io/upigz/pr-preview/pr-124/assets/data/performance-model-schema.json>).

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
| Fresh output on a VM, 0.1.8, by the stage model | Fresh whole-output API | 4-vCPU VM | Forecast | 40 of 40 | 6.8% median, 8.7% mean |
| Streaming on a VM, 0.1.8, by the stage model | Bounded streaming API | 4-vCPU VM | Forecast | 40 of 40 | 7.1% median, 9.0% mean |
| The command on a VM, 0.1.8, by the stage model | CLI end-to-end | 4-vCPU VM | Forecast | 40 of 40 | 5.9% median, 7.5% mean |
| Fresh output on a VM, 0.1.6, by the stage model | Fresh whole-output API | 4-vCPU VM | Forecast | 40 of 40 | 6.9% median, 7.2% mean |
| Streaming on a VM, 0.1.6, by the stage model | Bounded streaming API | 4-vCPU VM | Forecast | 40 of 40 | 6.6% median, 7.8% mean |
| The command on a VM, 0.1.6, by the stage model | CLI end-to-end | 4-vCPU VM | Forecast | 40 of 40 | 6.2% median, 7.0% mean |
| Fresh output on the i9, 0.1.6, by the stage model | Fresh whole-output API | i9-10900K | Forecast | 40 of 40 | 4.3% median, 5.3% mean |
| Streaming on the i9, 0.1.6, by the stage model | Bounded streaming API | i9-10900K | Forecast | 40 of 40 | 4.1% median, 5.9% mean |
| The command on the i9, 0.1.6, by the stage model | CLI end-to-end | i9-10900K | Forecast | 40 of 40 | 4.0% median, 4.9% mean |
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

### Fresh whole-output API: 0.1.9 against 0.1.8 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.008 \[1.000, 1.016\] | 1.008 | 1.0 to 1.0 | 296 to 296 | not recorded |
| wd-256 | 2 | 0.981 \[0.973, 0.989\] | 0.984 | 2.0 to 2.0 | 301 to 301 | not recorded |
| wd-256 | 4 | 0.961 \[0.954, 0.968\] | 0.953 | 3.8 to 3.8 | 307 to 307 | not recorded |
| wd-256 | 10 | 0.957 \[0.939, 0.975\] | 0.956 | 9.3 to 9.3 | 304 to 304 | not recorded |
| wd-256 | 16 | 0.987 \[0.979, 0.994\] | 0.983 | 14.3 to 14.2 | 308 to 308 | not recorded |
| wd-256 | 20 | 0.971 \[0.963, 0.978\] | 0.971 | 17.8 to 17.8 | 310 to 310 | not recorded |
| silesia | 1 | 0.999 \[0.992, 1.006\] | 0.999 | 1.0 to 1.0 | 269 to 269 | not recorded |
| silesia | 2 | 0.977 \[0.971, 0.984\] | 0.977 | 2.0 to 2.0 | 277 to 277 | not recorded |
| silesia | 4 | 0.951 \[0.947, 0.954\] | 0.952 | 3.8 to 3.8 | 283 to 283 | not recorded |
| silesia | 10 | 0.964 \[0.948, 0.980\] | 0.963 | 9.1 to 9.1 | 280 to 280 | not recorded |
| silesia | 16 | 0.967 \[0.961, 0.973\] | 0.962 | 13.9 to 13.9 | 285 to 285 | not recorded |
| silesia | 20 | 0.970 \[0.965, 0.974\] | 0.963 | 17.3 to 17.2 | 288 to 288 | not recorded |

### Bounded streaming API: 0.1.9 against 0.1.8 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.006 \[0.996, 1.016\] | 1.006 | 1.0 to 1.0 | 40 to 40 | not recorded |
| wd-256 | 2 | 0.953 \[0.946, 0.961\] | 0.960 | 1.9 to 1.9 | 46 to 46 | not recorded |
| wd-256 | 4 | 0.952 \[0.948, 0.956\] | 0.948 | 3.8 to 3.8 | 65 to 65 | not recorded |
| wd-256 | 10 | 0.967 \[0.946, 0.989\] | 0.962 | 9.4 to 9.4 | 59 to 60 | not recorded |
| wd-256 | 16 | 0.950 \[0.942, 0.957\] | 0.954 | 14.2 to 14.2 | 65 to 65 | not recorded |
| wd-256 | 20 | 0.948 \[0.942, 0.953\] | 0.956 | 16.4 to 16.6 | 67 to 67 | not recorded |
| silesia | 1 | 0.994 \[0.987, 1.001\] | 0.994 | 1.0 to 1.0 | 67 to 67 | not recorded |
| silesia | 2 | 0.967 \[0.958, 0.977\] | 0.958 | 2.0 to 1.9 | 75 to 75 | not recorded |
| silesia | 4 | 0.951 \[0.949, 0.953\] | 0.950 | 3.8 to 3.8 | 102 to 102 | not recorded |
| silesia | 10 | 0.962 \[0.947, 0.977\] | 0.961 | 9.3 to 9.2 | 94 to 94 | not recorded |
| silesia | 16 | 0.949 \[0.943, 0.955\] | 0.954 | 13.6 to 13.7 | 102 to 102 | not recorded |
| silesia | 20 | 0.947 \[0.944, 0.951\] | 0.961 | 15.6 to 15.8 | 104 to 104 | not recorded |

### CLI end-to-end: 0.1.9 against 0.1.8 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 0.994 \[0.986, 1.002\] | 0.994 | 1.0 to 1.0 | 40 to 40 | not recorded |
| wd-256 | 2 | 0.949 \[0.940, 0.958\] | 0.946 | 1.9 to 1.9 | 46 to 46 | not recorded |
| wd-256 | 4 | 0.946 \[0.941, 0.950\] | 0.942 | 3.6 to 3.6 | 65 to 65 | not recorded |
| wd-256 | 10 | 0.971 \[0.940, 1.002\] | 0.947 | 8.1 to 7.9 | 59 to 59 | not recorded |
| wd-256 | 16 | 0.941 \[0.919, 0.963\] | 0.950 | 11.4 to 11.5 | 65 to 65 | not recorded |
| wd-256 | 20 | 0.972 \[0.941, 1.003\] | 0.955 | 13.4 to 13.1 | 67 to 67 | not recorded |
| silesia | 1 | 0.988 \[0.982, 0.994\] | 0.988 | 1.0 to 1.0 | 67 to 67 | not recorded |
| silesia | 2 | 0.966 \[0.960, 0.973\] | 0.956 | 1.9 to 1.9 | 75 to 75 | not recorded |
| silesia | 4 | 0.955 \[0.952, 0.959\] | 0.951 | 3.7 to 3.7 | 102 to 101 | not recorded |
| silesia | 10 | 0.962 \[0.933, 0.993\] | 0.960 | 7.9 to 7.9 | 94 to 94 | not recorded |
| silesia | 16 | 0.961 \[0.926, 0.998\] | 0.960 | 11.1 to 11.1 | 102 to 102 | not recorded |
| silesia | 20 | 0.950 \[0.921, 0.979\] | 0.963 | 12.6 to 12.8 | 104 to 104 | not recorded |

### Where 0.1.6's time goes on the i9, mean of 10 files

| Contract | Workers | Search | Huffman and tables | One pass | Replay | Checksum | Buffers and writing | Start, end, hand-over | No thread at work | Threads at work |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Fresh whole-output API | 1 | 0.0% | 0.0% | 96.5% | 0.0% | 3.4% | 0.0% | 0.0% | 0.0% | 100% |
| Fresh whole-output API | 2 | 6.9% | 60.5% | 0.0% | 29.7% | 2.0% | 0.0% | 0.3% | 0.7% | 97% |
| Fresh whole-output API | 4 | 7.1% | 58.5% | 0.0% | 30.5% | 2.0% | 0.0% | 0.4% | 1.5% | 90% |
| Fresh whole-output API | 10 | 19.3% | 49.4% | 0.0% | 25.2% | 1.6% | 0.0% | 1.3% | 3.2% | 86% |
| Fresh whole-output API | 20 | 17.9% | 50.9% | 0.0% | 25.2% | 1.3% | 0.0% | 1.4% | 3.4% | 76% |
| Bounded streaming API | 1 | 0.0% | 0.0% | 93.9% | 0.0% | 4.3% | 1.7% | 0.0% | 0.0% | 100% |
| Bounded streaming API | 2 | 7.9% | 67.7% | 0.0% | 20.5% | 2.2% | 0.3% | 0.4% | 1.0% | 67% |
| Bounded streaming API | 4 | 7.6% | 64.5% | 0.0% | 22.8% | 2.3% | 0.3% | 0.5% | 2.1% | 70% |
| Bounded streaming API | 10 | 20.5% | 54.6% | 0.0% | 18.1% | 1.8% | 0.3% | 1.4% | 3.3% | 75% |
| Bounded streaming API | 20 | 17.8% | 54.5% | 0.0% | 20.5% | 1.6% | 0.4% | 1.6% | 3.7% | 63% |
| CLI end-to-end | 1 | 0.0% | 0.0% | 80.7% | 0.0% | 3.7% | 0.8% | 14.8% | 0.1% | 100% |
| CLI end-to-end | 2 | 6.6% | 57.4% | 0.0% | 17.6% | 1.8% | 0.2% | 15.5% | 0.9% | 62% |
| CLI end-to-end | 4 | 5.8% | 49.5% | 0.0% | 17.9% | 1.8% | 0.2% | 23.3% | 1.6% | 59% |
| CLI end-to-end | 10 | 13.8% | 36.2% | 0.0% | 12.3% | 1.2% | 0.1% | 34.2% | 2.3% | 53% |
| CLI end-to-end | 20 | 11.6% | 35.1% | 0.0% | 13.5% | 1.0% | 0.2% | 36.2% | 2.5% | 43% |

### Stage model against bytes alone, 120 held-out results

| Model | Median error | Mean error | Bias | Inside the 90% range |
| --- | --- | --- | --- | --- |
| Stages | 4.1% | 5.4% | \+0.6% | 98% |
| One rate | 21.3% | 35.8% | \+3.9% | 89% |
| Fixed cost and a rate | 16.2% | 23.1% | \+2.0% | 98% |

### Prices

| Price | Set | Contract | Value | Kind | Measured on | Status |
| --- | --- | --- | --- | --- | --- | --- |
| One-pass decode, one thread | i9 anchors, from the newest release run | streaming | 0.5257 ms/MB | fitted | 0.1.9 | invalidated |
| Two-pass decode, thread time on 10 threads | i9 anchors, from the newest release run | streaming | 0.9908 ms/MB | fitted | 0.1.9 | invalidated |
| Returning a new vector, one thread | i9 anchors, from the newest release run | fresh | 0.184 ms/MB | fitted | 0.1.9 | invalidated |
| Returning a new vector, wall time on 10 threads | i9 anchors, from the newest release run | fresh | 0.0252 ms/MB | fitted | 0.1.9 | invalidated |
| Being a command, one thread | i9 anchors, from the newest release run | cli | 0.03524 ms/MB | fitted | 0.1.9 | invalidated |
| Being a command, wall time on 10 threads | i9 anchors, from the newest release run | cli | 0.02682 ms/MB | fitted | 0.1.9 | invalidated |
| One-pass decode | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.648 ms/MB | fitted | 0.1.2 | stale |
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
| One pass, per literal | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.1967 ns | fitted | 0.1.6 | invalidated |
| One pass, more for a match under 32 bytes back | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 6.728 ns | fitted | 0.1.6 | invalidated |
| One pass, more when literals precede the match | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.6047 ns | fitted | 0.1.6 | invalidated |
| One pass, more for a match over 32 bytes long | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 5.838 ns | fitted | 0.1.6 | invalidated |
| One pass, building one block's tables | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 2.568 µs | fitted | 0.1.6 | invalidated |
| One pass, placing output in the vector | i9 prices by stage, fitted on published 0.1.6 | fresh | 213.1 ns/kB | fitted | 0.1.6 | invalidated |
| One pass, per byte stored uncompressed | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.04369 ns | fitted | 0.1.6 | invalidated |
| One pass, per unpredictable turn between literals and matches | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 1.02 ns | fitted | 0.1.6 | invalidated |
| One pass, per compressed bit | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.1567 ns | fitted | 0.1.6 | invalidated |
| Pass 1, per literal | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 2.716 ns | fitted | 0.1.6 | invalidated |
| Pass 1, per match or run | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 8.967 ns | fitted | 0.1.6 | invalidated |
| Pass 1, more for a match under 32 bytes back | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 2.486 ns | fitted | 0.1.6 | invalidated |
| Pass 1, more when literals precede the match | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 2.78 ns | fitted | 0.1.6 | invalidated |
| Pass 1, building one block's tables | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 3.165 µs | fitted | 0.1.6 | invalidated |
| Pass 1, per byte stored uncompressed | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.1656 ns | fitted | 0.1.6 | invalidated |
| Pass 1, per unpredictable turn between literals and matches | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 1.645 ns | fitted | 0.1.6 | invalidated |
| Pass 1, more for a match over 8 KiB back | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 1.271 ns | fitted | 0.1.6 | invalidated |
| Replay, per literal | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.03954 ns | fitted | 0.1.6 | invalidated |
| Replay, per match or run | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 3.416 ns | fitted | 0.1.6 | invalidated |
| Replay, per byte matched | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.05186 ns | fitted | 0.1.6 | invalidated |
| Replay, more for a match under 32 bytes back | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 6.96 ns | fitted | 0.1.6 | invalidated |
| Replay, more when literals precede the match | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.3266 ns | fitted | 0.1.6 | invalidated |
| Replay, more for a match over 8 KiB back | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.4278 ns | fitted | 0.1.6 | invalidated |
| Replay, per byte stored uncompressed | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.05911 ns | fitted | 0.1.6 | invalidated |
| Replay, per unpredictable turn between literals and matches | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.6103 ns | fitted | 0.1.6 | invalidated |
| Checksum | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 28.92 ns/kB | fitted | 0.1.6 | invalidated |
| One pass, handing output on | i9 prices by stage, fitted on published 0.1.6 | streaming, cli | 7.446 ns/kB | fitted | 0.1.6 | invalidated |
| First use of output memory, in replay | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh | 338.8 ns/kB | fitted | 0.1.6 | invalidated |
| Searching one interval for a block start | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 3.738 µs | fitted | 0.1.6 | invalidated |
| Searching, per kB scanned | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 33.52 µs/kB | fitted | 0.1.6 | invalidated |
| Looking for a second member | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.08177 µs/kB | measured | 0.1.6 | invalidated |
| Handing one window on | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 18.4 µs | measured | 0.1.6 | invalidated |
| Starting a thread | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 13.93 µs | measured | 0.1.6 | invalidated |
| Waking a waiting thread | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 6.759 µs | measured | 0.1.6 | invalidated |
| Starting and ending the process | i9 prices by stage, fitted on published 0.1.6 | cli | 0.6217 ms | measured | 0.1.6 | invalidated |
| Reading the compressed file | i9 prices by stage, fitted on published 0.1.6 | cli | 0.3212 ms/MB | fitted | 0.1.6 | invalidated |
| Freeing the compressed file | i9 prices by stage, fitted on published 0.1.6 | cli | 0.04373 ms/MB | fitted | 0.1.6 | invalidated |
| What the stages leave out, by workers | i9 prices by stage, fitted on published 0.1.6 | fresh | 1: 1.00567, 2: 1.01981, 4: 1.0378, 10: 1.0747, 20: 1.05837 times | fitted | 0.1.6 | invalidated |
| What the stages leave out, by workers | i9 prices by stage, fitted on published 0.1.6 | streaming | 1: 1.00713, 2: 1.04753, 4: 1.04658, 10: 1.08431, 20: 1.05505 times | fitted | 0.1.6 | invalidated |
| What the stages leave out, by workers | i9 prices by stage, fitted on published 0.1.6 | cli | 1: 0.993934, 2: 1.051, 4: 1.04956, 10: 1.07723, 20: 1.06579 times | fitted | 0.1.6 | invalidated |
| Pass 1, per byte matched | i9 prices by stage, fitted on published 0.1.6 | streaming, fresh, cli | 0.1278 ns | fitted | 0.1.6 | invalidated |
| One pass, per literal | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.8064 ns | fitted | 0.1.8 | invalidated |
| One pass, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 7.779 ns | fitted | 0.1.8 | invalidated |
| One pass, more when literals precede the match | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 1.966 ns | fitted | 0.1.8 | invalidated |
| One pass, more for a match over 32 bytes long | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 10.95 ns | fitted | 0.1.8 | invalidated |
| One pass, building one block's tables | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 4.298 µs | fitted | 0.1.8 | invalidated |
| One pass, placing output in the vector | VM prices by stage, refitted on published 0.1.8 | fresh | 232.4 ns/kB | fitted | 0.1.8 | invalidated |
| One pass, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.08639 ns | fitted | 0.1.8 | invalidated |
| One pass, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 2.145 ns | fitted | 0.1.8 | invalidated |
| One pass, per compressed bit | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.2301 ns | fitted | 0.1.8 | invalidated |
| Pass 1, per literal | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 2.905 ns | fitted | 0.1.8 | invalidated |
| Pass 1, per match or run | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 6.967 ns | fitted | 0.1.8 | invalidated |
| Pass 1, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 5.56 ns | fitted | 0.1.8 | invalidated |
| Pass 1, more when literals precede the match | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 3.089 ns | fitted | 0.1.8 | invalidated |
| Pass 1, building one block's tables | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 3.68 µs | fitted | 0.1.8 | invalidated |
| Pass 1, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.2196 ns | fitted | 0.1.8 | invalidated |
| Pass 1, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 2.414 ns | fitted | 0.1.8 | invalidated |
| Pass 1, per byte matched | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.1877 ns | fitted | 0.1.8 | invalidated |
| Pass 1, more for a match over 8 KiB back | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 4.822 ns | fitted | 0.1.8 | invalidated |
| Replay, per literal | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.009431 ns | fitted | 0.1.8 | invalidated |
| Replay, per match or run | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 2.126 ns | fitted | 0.1.8 | invalidated |
| Replay, per byte matched | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.08053 ns | fitted | 0.1.8 | invalidated |
| Replay, more for a match under 32 bytes back | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 12.9 ns | fitted | 0.1.8 | invalidated |
| Replay, more when literals precede the match | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.1792 ns | fitted | 0.1.8 | invalidated |
| Replay, more for a match over 8 KiB back | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 1.989 ns | fitted | 0.1.8 | invalidated |
| Replay, per byte stored uncompressed | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.08255 ns | fitted | 0.1.8 | invalidated |
| Replay, per unpredictable turn between literals and matches | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.8325 ns | fitted | 0.1.8 | invalidated |
| Checksum | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 17.96 ns/kB | fitted | 0.1.8 | invalidated |
| One pass, handing output on | VM prices by stage, refitted on published 0.1.8 | streaming, cli | 0 ns/kB | fitted | 0.1.8 | invalidated |
| First use of output memory, in replay | VM prices by stage, refitted on published 0.1.8 | streaming, fresh | 291.4 ns/kB | fitted | 0.1.8 | invalidated |
| Searching one interval for a block start | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 4.555 µs | fitted | 0.1.8 | invalidated |
| Searching, per kB scanned | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 17.89 µs/kB | fitted | 0.1.8 | invalidated |
| Looking for a second member | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 0.1678 µs/kB | measured | 0.1.8 | invalidated |
| Handing one window on | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 16.39 µs | measured | 0.1.8 | invalidated |
| Starting a thread | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 28.43 µs | measured | 0.1.8 | invalidated |
| Waking a waiting thread | VM prices by stage, refitted on published 0.1.8 | streaming, fresh, cli | 32.32 µs | measured | 0.1.8 | invalidated |
| Starting and ending the process | VM prices by stage, refitted on published 0.1.8 | cli | 2.106 ms | measured | 0.1.8 | invalidated |
| Reading the compressed file, on one worker | VM prices by stage, refitted on published 0.1.8 | cli | 0.3633 ms/MB | fitted | 0.1.8 | invalidated |
| Freeing the compressed file | VM prices by stage, refitted on published 0.1.8 | cli | 0.02713 ms/MB | fitted | 0.1.8 | invalidated |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.8 | fresh | 1: 0.953871, 2: 0.973561, 4: 0.972713, 10: 1.14903, 20: 1.2076 times | fitted | 0.1.8 | invalidated |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.8 | streaming | 1: 0.952937, 2: 0.983329, 4: 1.00948, 10: 1.2257, 20: 1.29356 times | fitted | 0.1.8 | invalidated |
| What the stages leave out, by workers | VM prices by stage, refitted on published 0.1.8 | cli | 1: 0.942503, 2: 0.942847, 4: 1.03992, 10: 1.18851, 20: 1.30249 times | fitted | 0.1.8 | invalidated |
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
| Which branches are guessed wrongly | All contracts | The i9's counters say how often each stage guesses wrongly, not where in its code. A sampled profile of 0.1.7 would say. |
| Stages and counters for 0.1.8 | All contracts | The i9's run is of 0.1.6. 0.1.7 changed the search for block starts and the replay of matches, and 0.1.8 how two workers share a file and how the command reads one. The VM's prices have been fitted again on 0.1.8. The i9's haven't. |
| First use of the returned vector, timed by itself | Fresh whole-output API | It happens inside replay, one page at a time. The model has a price for it. The stage shares can't show it apart. |
| Traffic between the i9 and its memory | All contracts | Reading the memory controller's counters needs administrator rights. The i9's timing run counts the lines that reach each core instead. |
| A fresh forecast for Silesia on the i9 | Fresh whole-output API | Silesia was measured on the i9, but the forecast covers only the Wikidata file. |
| Large files joined into one, on the i9 | Fresh whole-output API | 0.1.3 was slower on them on a VM. No i9 run has timed them. |
| The build without x86-64-v3 | All contracts | Every i9 figure is for a build that targets x86-64-v3. The wheels and a plain cargo install don't. |
| 15 forecasts for the W5 experiment | Fresh whole-output API | They were written before the run, which was invalid. They have never been scored. |

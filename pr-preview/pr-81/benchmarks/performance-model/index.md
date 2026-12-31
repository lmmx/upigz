# Performance model

Before upigz changes how it decodes, a model counts the work that the new design would do on a set of files. It counts bytes moved, pages of memory first touched and threads kept waiting. It multiplies each count by a price, which is the time that work takes on one machine. The sum is a forecast of how long the design will take.

This page checks those forecasts against what the machines then measured.

The charts need JavaScript. The [tables](<#every-figure>) hold their main figures.

## How to read it

- **Forecast** means that the numbers were committed before the measurement, and haven't changed since. The build checks that in the repository's history.
- **Fitted** means that the model was adjusted to that measurement. Agreement there proves nothing.
- **Retrospective** means that the comparison was made, or can only be shown to have been made, after the fact.

The three contracts are timed differently, and [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-81/benchmarks/#what-the-clock-includes>) says how. A forecast for one is never scored against another.

A price is only as good as the code it was measured on. When that code changes, the price is marked **invalidated** until something measures it again. **Provisional** prices were assumed, never measured by themselves. A **stale** one has been contradicted by a later measurement, or prices work that upigz no longer does.

The VM is a shared 4-core cloud machine. Its results choose what to try next. The i9 decides.

## Every figure

The [full record](<https://lmmx.github.io/upigz/pr-preview/pr-81/assets/performance-model.json>) holds these figures and the rest, with their sources. Its format is [shared with mibz2](<https://lmmx.github.io/upigz/pr-preview/pr-81/assets/data/performance-model-schema.json>).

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

### Fresh whole-output API: 0.1.4-v2 against 0.1.3 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.003 \[0.995, 1.010\] | 1.002 | 1.0 to 1.0 | 296 to 296 | 65,528 to 65,527 |
| wd-256 | 2 | 0.988 \[0.977, 0.999\] | 0.990 | 2.0 to 2.0 | 302 to 302 | 67,134 to 67,072 |
| wd-256 | 4 | 0.992 \[0.986, 0.998\] | 0.992 | 3.8 to 3.8 | 306 to 305 | 68,200 to 68,118 |
| wd-256 | 10 | 1.014 \[0.994, 1.035\] | 1.014 | 9.4 to 9.4 | 305 to 304 | 68,114 to 68,093 |
| wd-256 | 20 | 1.004 \[0.995, 1.014\] | 1.006 | 17.6 to 17.6 | 313 to 310 | 70,280 to 70,270 |
| silesia | 1 | 1.007 \[1.001, 1.013\] | 1.007 | 1.0 to 1.0 | 269 to 269 | 51,752 to 51,751 |
| silesia | 2 | 0.994 \[0.986, 1.003\] | 0.996 | 2.0 to 2.0 | 278 to 277 | 53,911 to 53,887 |
| silesia | 4 | 1.000 \[0.995, 1.005\] | 1.003 | 3.8 to 3.8 | 284 to 283 | 55,716 to 55,614 |
| silesia | 10 | 1.013 \[0.993, 1.033\] | 1.009 | 9.1 to 9.0 | 281 to 280 | 55,066 to 55,018 |
| silesia | 20 | 1.008 \[1.003, 1.014\] | 1.007 | 16.6 to 16.6 | 290 to 288 | 57,496 to 57,618 |

### Bounded streaming API: 0.1.4-v2 against 0.1.3 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 1.001 \[0.993, 1.009\] | 1.001 | 1.0 to 1.0 | 40 to 40 | 45 to 44 |
| wd-256 | 4 | 0.989 \[0.983, 0.994\] | 0.974 | 3.9 to 3.8 | 80 to 65 | 10,307 to 6,583 |
| wd-256 | 10 | 0.991 \[0.971, 1.012\] | 0.994 | 9.3 to 9.4 | 70 to 59 | 7,772 to 5,496 |
| wd-256 | 20 | 0.820 \[0.808, 0.833\] | 0.746 | 17.3 to 15.8 | 99 to 68 | 15,568 to 9,102 |
| silesia | 1 | 0.992 \[0.986, 0.998\] | 0.992 | 1.0 to 1.0 | 67 to 67 | 45 to 44 |
| silesia | 4 | 0.999 \[0.996, 1.002\] | 0.995 | 3.8 to 3.8 | 122 to 102 | 14,104 to 13,488 |
| silesia | 10 | 0.990 \[0.979, 1.000\] | 0.995 | 9.1 to 9.1 | 107 to 94 | 10,395 to 10,305 |
| silesia | 20 | 1.007 \[1.001, 1.013\] | 0.919 | 16.1 to 14.7 | 131 to 105 | 16,819 to 14,352 |

### CLI end-to-end: 0.1.4-v2 against 0.1.3 on the i9

| File | Threads | Time ratio \[95% interval\] | CPU time ratio | CPUs busy | Peak memory, MiB | Page faults |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 1 | 0.987 \[0.980, 0.993\] | 0.987 | 1.0 to 1.0 | 40 to 40 | 9,913 to 9,912 |
| wd-256 | 4 | 0.982 \[0.978, 0.985\] | 0.969 | 3.3 to 3.3 | 80 to 65 | 20,175 to 16,412 |
| wd-256 | 10 | 0.993 \[0.983, 1.003\] | 0.994 | 6.5 to 6.5 | 69 to 59 | 17,563 to 15,378 |
| wd-256 | 20 | 0.879 \[0.870, 0.889\] | 0.755 | 11.7 to 10.1 | 100 to 68 | 25,448 to 18,630 |
| silesia | 1 | 1.000 \[0.995, 1.006\] | 1.000 | 1.0 to 1.0 | 67 to 67 | 16,784 to 16,784 |
| silesia | 4 | 0.988 \[0.986, 0.990\] | 0.990 | 3.2 to 3.2 | 121 to 101 | 30,802 to 30,224 |
| silesia | 10 | 0.998 \[0.987, 1.010\] | 0.999 | 6.4 to 6.4 | 107 to 94 | 27,145 to 27,055 |
| silesia | 20 | 0.988 \[0.982, 0.993\] | 0.918 | 10.6 to 9.8 | 131 to 105 | 33,666 to 30,982 |

### Prices

| Price | Set | Contract | Value | Kind | Measured on | Status |
| --- | --- | --- | --- | --- | --- | --- |
| One-pass decode, one thread | i9 anchors, from the newest release run | streaming | 0.6484 ms/MB | fitted | 0.1.3 | invalidated |
| Two-pass decode, thread time on 10 threads | i9 anchors, from the newest release run | streaming | 1.196 ms/MB | fitted | 0.1.3 | invalidated |
| Returning a new vector, one thread | i9 anchors, from the newest release run | fresh | 0.1866 ms/MB | fitted | 0.1.3 | invalidated |
| Returning a new vector, wall time on 10 threads | i9 anchors, from the newest release run | fresh | 0.02361 ms/MB | fitted | 0.1.3 | invalidated |
| Being a command, one thread | i9 anchors, from the newest release run | cli | 0.03812 ms/MB | fitted | 0.1.3 | invalidated |
| Being a command, wall time on 10 threads | i9 anchors, from the newest release run | cli | 0.06327 ms/MB | fitted | 0.1.3 | invalidated |
| One-pass decode | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.648 ms/MB | fitted | 0.1.2 | invalidated |
| Pass 1, to symbols | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.74 ms/MB | assumed | 0.1.2 | invalidated |
| Pass 2, replay and CRC | i9 prices behind the 0.1.3 fresh forecast | streaming, fresh | 0.42 ms/MB | assumed | 0.1.2 | invalidated |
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
| A fresh forecast for Silesia on the i9 | Fresh whole-output API | Silesia was measured on the i9, but the forecast covers only the Wikidata file. |
| Large files joined into one, on the i9 | Fresh whole-output API | 0.1.3 was slower on them on a VM. No i9 run has timed them. |
| The build without x86-64-v3 | All contracts | Every i9 figure is for a build that targets x86-64-v3. The wheels and a plain cargo install don't. |
| 15 forecasts for the W5 experiment | Fresh whole-output API | They were written before the run, which was invalid. They have never been scored. |

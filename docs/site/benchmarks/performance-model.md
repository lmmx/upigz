---
description: "What upigz's resource model forecast and what the i9-10900K measured, by contract, with the work it counts and the age of every price."
hide:
  - navigation
  - toc
---

# Performance model

Before upigz changes how it decodes, a model counts the work that the new design would do on a set of files. It counts
bytes moved, pages of memory first touched and threads kept waiting. It multiplies each count by a price, which is the time that
work takes on one machine. The sum is a forecast of how long the design will take.

This page checks those forecasts against what the machines then measured. It also shows
where the time goes inside each call, and how busy the threads are.

<div id="perf-model" class="pm-root" data-src="../../assets/performance-model.json" markdown>
The charts need JavaScript. The [tables](#every-figure) hold their main figures.
</div>

## How to read it

- **Forecast** means that the numbers were fixed before the measurement, and haven't changed since. The build
  checks that in the repository's history, or in the log of the run that wrote them.
- **Fitted** means that the model was adjusted to that measurement. Agreement there proves nothing.
- **Retrospective** means that the comparison was made, or can only be shown to have been made, after the fact.

The three contracts are timed differently, and [Benchmarks](index.md#what-the-clock-includes) says how. A
forecast for one is never scored against another.

A price is only as good as the code it was measured on. When that code changes, the price is marked
**invalidated** until something measures it again. **Provisional** prices were assumed, never measured by
themselves. A **stale** one has been contradicted by a later measurement, or prices work that upigz no longer does.

When newer code is priced again, the old price stays listed and names the one that replaced it.

**Stage shares** are of the time that you wait, not of processor time. Processor time added up over threads
is longer than the wait, and says little about what to speed up. Memory is forecast apart from time, in the
peak RSS studies above.

**Stage shares and counters** are the i9's, for 0.1.6. The VM is a shared 4-core cloud machine. Its results choose what to
try next. The i9 decides.

## Every figure

The [full record](../assets/performance-model.json) holds these figures and the rest, with their sources. Its format is
[shared with mibz2](../assets/data/performance-model-schema.json).

<details class="pm-tables" markdown>
<summary>Show the tables</summary>

--8<-- "docs/generated/performance-model.md"

</details>

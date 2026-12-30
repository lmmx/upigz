# Journals

## Benchmark archive

- [Workstation experiments and CI history](<https://lmmx.github.io/upigz/pr-preview/pr-65/journal/experiments/index.md>) brings together the physical i9 results, the attempt ledger and the paired changes on GitHub runners.
- [Prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-65/journal/prototype/index.md>) preserves the original four-core cloud measurements and interactive charts, including safe and unchecked builds.
- [CI alternatives](<https://lmmx.github.io/upigz/pr-preview/pr-65/benchmarks/alternatives/index.md>) compares commands on one GitHub runner.

For the published crate, see [release scaling](<https://lmmx.github.io/upigz/pr-preview/pr-65/benchmarks/history/index.md>).

## Early research journals

These entries record experiments on a shared 4-vCPU cloud VM. Their raw rounds are in [`runs/`](<https://github.com/lmmx/upigz/tree/master/runs>).

- [Does mibz2's interleaving idea work for gzip?](<https://lmmx.github.io/upigz/pr-preview/pr-65/journal/interleaved-inflate/index.md>): no, not within a thread; the parallelism that pays is across cores.
- [The single-thread kernel and the first parallel win](<https://lmmx.github.io/upigz/pr-preview/pr-65/journal/kernel-and-parallel/index.md>): the kernel within 4–12% of libdeflate, and a streaming parallel decoder ahead of rapidgzip on 4 cores.
- [Speculative decode: the theorem, checked before any proof](<https://lmmx.github.io/upigz/pr-preview/pr-65/journal/speculative-theorem/index.md>): the statement, a counterexample hunt that found none, and a plan for a Lean proof.

---
description: "upigz's research journals: where they are, and what each one records."
---

# Journals

## Benchmark archive

- [Workstation experiments and CI history](experiments.md) brings together the physical i9
  results, the attempt ledger and the paired changes on GitHub runners.
- [Prototype races](prototype.md) preserves the original four-core cloud measurements
  and interactive charts, including safe and unchecked builds.
- [CI alternatives](../benchmarks/alternatives.md) compares commands on one GitHub runner.

For the published crate, see [release scaling](../benchmarks/history.md).

## Early research journals

These entries record experiments on a shared 4-vCPU cloud VM. Their raw rounds are in
[`runs/`](https://github.com/lmmx/upigz/tree/master/runs).

- [Does mibz2's interleaving idea work for gzip?](interleaved-inflate.md): no, not within a
  thread; the parallelism that pays is across cores.
- [The single-thread kernel and the first parallel win](kernel-and-parallel.md): the kernel
  within 4–12% of libdeflate, and a streaming parallel decoder ahead of rapidgzip on 4 cores.
- [Speculative decode: the theorem, checked before any proof](speculative-theorem.md): the
  statement, a counterexample hunt that found none, and a plan for a Lean proof.

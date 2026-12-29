# Which history values may a wide copy overwrite?

**Origin** — ChatGPT Astra, Tuesday 29 December 2026, continuing the [11:55am London discussion](../2026-12-29-performance-interfaces/README.md) and the [Exo and Weft exchange](../2026-12-29-exo-and-weft/README.md). Louis relayed ChatGPT Dot’s comparison with work on storage folding, buffer reuse and sequential effects.

**Archive in mibz2** — [Verbatim reply](https://github.com/lmmx/mibz2/blob/7f19570d627d1b54eb83b7a4de963a7bf49fd1f4/docs/journal/2026-12-29-storage-effects/chat.md) · [Python prototype](https://github.com/lmmx/mibz2/blob/7f19570d627d1b54eb83b7a4de963a7bf49fd1f4/docs/journal/2026-12-29-storage-effects/tour_plan.py) · [Generated BWT Rust variants](https://github.com/lmmx/mibz2/blob/7f19570d627d1b54eb83b7a4de963a7bf49fd1f4/docs/journal/2026-12-29-storage-effects/tour_variants.rs) · [mibz2 implications](https://github.com/lmmx/mibz2/tree/master/docs/journal/2026-12-29-storage-effects)

**Status** — Proposed investigations. The Python function `upigz_check` exercises one history witness. It shares a version check with the BWT experiment. The generator currently emits only BWT code. The circular layout discussed below is a candidate for the [F2 first-pass comparison](../../team/research-charter/FRONTIER.md).

## Start with two successive matches

Take a full history of 32,768 distinct symbolic origins. Put X in the newest slot and a different value Y in slot 3. The next write in an exact-size ring is at slot 0. Emit a match of length 3 at distance 1, then a match of length 3 at distance 32,768.

In [fast.rs](../../../src/fast.rs), the distance-one route unconditionally writes four words. For 16-bit symbols that touches slots 0 through 15 while advancing by three. Slots 3 through 15 still represent history. The next match reads slot 3 first and can observe X where Y was required. The offending store need never straddle the end of the allocation.

The existing linear decoder has a future-output margin. The failure comes from applying the same permission to a new layout. Check origins as well as resolved bytes. Two equal bytes can hide a wrong reference to an earlier symbol.

## What transfers from the BWT case?

| Question | mibz2 | upigz |
|---|---|---|
| Who can still read the old value? | An alternative exit can retry the stock walk. | A later legal match can read any retained history position. |
| What invalidates it? | A code replaces a link. | A surplus store aliases a live origin. |
| What is the smallest useful unit? | The whole link table suffices for the first rejection. | Individual slots or intervals, with wraparound and ordered reads. |
| What requires a domain argument? | The marked cycle can finish by repetition. | Overlapping matches reproduce a periodic seed and preserve the required suffix. |

The shared operation asks whether a read still sees the version it requires. The decoder supplies the reads and their ordering. A whole-region version would reject every normal history update, so use an absolute logical position for each definition and a separate map from positions to physical slots. Track the position’s symbolic origin independently. Distinct positions may hold copies of one origin.

## Derive a capacity condition before choosing a layout

Let W be the history length, C the physical modulus in symbols, and t the next logical output position. A match advances by ℓ and stores p consecutive symbols. At the end of the match the retained interval is [t + ℓ − W, t + ℓ). Surplus writes occupy [t + ℓ, t + p). Their union spans W + p − ℓ consecutive positions. Reduction modulo C is injective on that union if

$$
C \ge W + (p-\ell).
$$

This is a sufficient condition for the surplus to miss the required final window. It assumes actual addressing modulo C. Extra allocation beyond a buffer still indexed modulo W does not establish it. The proof says nothing about a source read overtaken **during** the copy, vector accesses crossing the allocation end, or consumers retaining an older window.

The five-word path rounds up in groups of five times the symbols per word. Distinguish this from the four-word initial splat.

| Layout | Symbols per word | Worst five-word surplus | Capacity for that surplus | Physical bytes |
|---|---:|---:|---:|---:|
| Byte | 8 | 39 | 32,807 | 32,807 |
| Symbolic | 4 | 19 | 32,787 | 65,574 |

The 32,781-slot example in the transcript covers the 13 surplus symbols of the particular splat. For the five-word symbolic path, length 21 at distance 4 writes 40 symbols. That provides a second witness with surplus 19. Follow it by a maximum-distance match and compare capacities W + 18 and W + 19. At W + 18 the last surplus symbol aliases the oldest required position. Choose distinct origins to make that collision observable.

## First experiment — one schedule, two interpretations

1. Extract the lowering decisions already in `Sym` and the fast loop. Record word width, unroll count, source and destination positions, read-before-write order, logical advance and full store extent. Obtain independent expected symbols from [spec.rs](../../../src/spec.rs). Preserve absent-history checks near a member start.
2. Try exact stores, larger-modulus storage and a guarded wide path. Reject a plan at the first read whose required origin has been lost. Include both witnesses, boundary-straddling positions, distances one below and at a word width, and lengths one past a group. Changing from alternating loads and stores to a group of preloads needs a new overlap argument.
3. Use the same ordered sites to produce Rust and a model stream of loads and stores in bytes. Record splits, wasted stores, indexing work and retained capacity. Compare against an independent observation of the compiled candidate. The reference output checks semantics. The event comparison checks the cost description.
4. Keep the [speculative decode argument](../2026-11-22-speculative-theorem.md) as the source of the substitution obligation. Prove the logical copy law separately from the mapping of the last W symbols into slots. A ring with the right capacity still needs bounds and intra-copy ordering checks.

Freeze the comparison before timing. Price the F2 pass on verified identical boundaries, including wrap handling and tail work. Only a credible first-pass cost warrants comparing the entire F1 re-decode plan with marker resolution. Include the second parse, window publication, ordered output, validation, CRC and ISIZE. Keep build, worker placement and in-flight cap matched. Stop extending the generator if each schedule requires rewriting both the checker and the event interpreter.

## Second experiment — readiness and release are different events

The [November pipeline experiment](../2026-11-22-kernel-and-parallel.md) is an independent test of what the storage checker cannot decide. Queuing resolution in a way that delayed window handoff took 1.130 times the rapidgzip reference time. Publishing the next window separately took 0.677 times that reference time on the research host. Both organisations can read the right values.

In [par.rs](../../../src/par.rs), record when the symbolic chunk and incoming window become available, when the successor window is published, when resolution finishes, and when ordered delivery returns the slot. Give the handoff and resolver separate read requirements. Recycle the storage only after every outstanding observer of that allocation is done. A copied successor window can become usable well before the original chunk’s output is released.

Replay the two dependency orders with equal per-task service first. Ask whether the model exposes the additional serial dependency without changing byte counts. Then supply worker availability, queue limits and contention, and compare predicted blocked time with the recorded intervals. Keep the polars-genson [calibration result](https://github.com/lmmx/polars-genson/blob/master/docs/journal/2026-12-28-cfar-v2-2-projector-calibration-and-validation.md) as a precedent for held-out validation. Its fitted behaviour cannot establish a gzip speedup.

## Prior art and the limit of the analogy

[Halide’s circular storage example](https://halide-lang.org/docs/tutorial/lesson_08_scheduling_2.html) ties reuse to the moving set of required producer values. DEFLATE adds data-dependent overlap and surplus writes. [MLIR bufferization](https://mlir.llvm.org/docs/Bufferization/) gives a useful comparison for conflicts with subsequent reads. [Exo](https://www.cs.cornell.edu/~yuka/pdf/exo_pldi2022_full.pdf) motivates checking a composed rewrite. [Gordon’s effect quantales](https://csgordon.github.io/publications/toplas21/) address sequencing and iteration, while [Atkey’s resource analysis](https://arxiv.org/abs/1104.1998) connects heap assertions and resource use. The open question is how much of the legality check and access accounting can share code across schedules. Parallel readiness still needs an explicit dependency model.

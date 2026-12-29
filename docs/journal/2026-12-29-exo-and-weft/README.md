# Deriving DEFLATE match copies and their costs from one description

**Origin** — ChatGPT Astra, Tuesday 29 December 2026, continuing the [11:55am London discussion](../2026-12-29-performance-interfaces/README.md). The [Exo reply](https://github.com/lmmx/mibz2/blob/ec48cfa8824d760f77062a2c5dafcf342c5b79db/docs/journal/2026-12-29-exo-and-weft/01-exo.md) and [Weft reply](https://github.com/lmmx/mibz2/blob/ec48cfa8824d760f77062a2c5dafcf342c5b79db/docs/journal/2026-12-29-exo-and-weft/02-weft.md) are archived verbatim in mibz2. Louis relayed ChatGPT Dot’s observation that an intermediate’s consumers and lifetime could drive both a Rust implementation and its performance interface. See the [mibz2 investigation](https://github.com/lmmx/mibz2/blob/ec48cfa8824d760f77062a2c5dafcf342c5b79db/docs/journal/2026-12-29-exo-and-weft/README.md) for the corresponding BWT experiment.

**Status** — Proposed research. No new timing or verification result. The first experiment can start from the existing copy kernel without extending the dependency-rank census.

## A composition that the optimiser must reject

The [fast loop](../../../src/fast.rs) can write beyond a match’s logical end. Its linear output has room for those stores. Reusing that permission on a circular history of exactly 32,768 symbols can silently change the decoded stream, even when every access is within the allocation.

Take a full window with its next write at slot 0. Slot 32,767 holds X and slot 3 holds a different value Y.

| Step | Exact copy | Wide distance-one copy applied blindly to the ring |
|---|---|---|
| Emit length 3 at distance 1 | Slots 0–2 become X | The initial stores also replace slot 3 with X |
| Start a length-3 match at distance 32,768 | First source is slot 3, so the first symbol is Y | The first symbol is X |

The first store can be physically contiguous and far from the allocation boundary. A special tail path only at wraparound misses this case. The problem is the alias between future output and still-live history. The current linear implementation supplies the control.

**First deliverable.** A small executable reference for one match and a transformation that accepts the linear and exact circular cases, rejects the unsafe pair above, and reports the first protected slot it would overwrite. Keep the witness in terms of symbols so it applies to both bytes and unresolved history markers.

## What the author supplies

Use [Weft’s four decisions](https://arxiv.org/html/2612.40002v1#S3) to describe a match before choosing machine operations.

| Decision | upigz description | Consequence |
|---|---|---|
| Fields | Literals and history references are distinct. Distance and length count symbols. | The same request can target the byte or symbolic implementation of `Sym`. |
| Arithmetic | With output position p and distance d, emitted symbol k comes from p − d + (k mod d), for 0 ≤ k < length. | This gives an independent oracle for overlapping copies after distance validation. |
| Preparation | A distance-one match can reuse a single splat. A short repeating seed can serve multiple words. | Charge setup once per actual seed and count the words that consume it. |
| State | Keep the authorised history, current output position, valid extent and the next consumer’s window. | A physical slot is reusable only after the last read of its prior value. |

The [symbolic decoder](../../../src/spec.rs) provides a checked comparison. A candidate must preserve marker identity even when two markers happen to resolve to the same byte. Keep absent history at member start distinct from valid history and preserve rejection of invalid distances.

## What the transformation supplies

[Exo 2](https://arxiv.org/abs/2411.07211) suggests how to package each implementation choice. Refer to the match by its role in the decoder, inspect the available facts, and apply a small operation such as widening one copy, unrolling a group, or folding storage. Recheck earlier assumptions after each change.

Start with the eight-byte word in [fast.rs](../../../src/fast.rs). It holds eight byte symbols or four 16-bit symbols. The five-word route therefore covers 40 or 20 symbols at a time. Keep the distance-one splat and short-distance scalar loop separate.

- **Width.** For the existing ordered load-then-store sequence, a distance at least one word in symbols permits reading that word from already produced data. Hoisting five loads before their stores changes the dependency requirement. Test distances just below, at and just above one word, and a match that spans multiple groups.
- **Lifetime.** Compare the physical write footprint with every still-needed prior value in storage coordinates. Check each ordered read before reusing its slot. Preserve fallback inputs until fallback is impossible. Extra allocation after a ring does not fix writes still addressed modulo 32,768.
- **Layout.** Compare exact circular stores with a larger ring whose indexing actually reserves slack, or a guarded path with a proved dead region. Handle straddling reads and writes independently. Bound any surplus in symbols before converting to bytes.
- **Observation.** Emit the same logical length, next input position, final history and errors. Check output bounds and initialisation separately. A successful reference comparison does not establish the safety of an unchecked access.

Generate two outputs from each legal choice. One selects an ordinary Rust template. The other describes ordered reads, stores, dependencies, physical bytes touched, wrap splits and branch cases. Compare that prediction with independently recorded operations. Simply reducing the addresses of an old linear trace modulo the ring size cannot detect a destroyed source symbol.

A useful first Lean statement would show that resolving markers commutes with an exact match expansion, including overlap. A separate representation lemma should relate a circular implementation to the logical suffix after each match. Link these to the [speculative decode argument](../2026-11-22-speculative-theorem.md). The bit parser, validity of boundaries, actual Rust accesses and concurrent publication remain separate obligations.

## A second test at chunk scale

Use the same ownership and last-use description to price the [F2 and F1 questions](../../team/research-charter/FRONTIER.md). Hold the compressed input, accepted boundaries, worker count, in-flight cap, output contract and build constant.

| Plan | What survives the first pass | What the model must charge |
|---|---|---|
| Current marker resolution | Full symbolic output until both window handoff and resolution have used it | Symbol writes and reads, window construction, resolution and CRC |
| Ring and re-decode | Final symbolic window plus the information needed to restart | Circular copies, handoff, second parse, byte expansion and CRC |

In [Weft §4.3](https://arxiv.org/html/2612.40002v1#S4.SS3), preparation competes with repeated work per consumer. Here the successor needs only the suffix while the resolver reads the whole chunk. Counting two consumers and multiplying by a common price would overcharge the suffix. Derive each consumer’s range and release event, then account for overlapping service on the actual worker plan.

The [November pipeline result](../2026-11-22-kernel-and-parallel.md) supplies a falsifier. A model should distinguish queuing resolution so the next window waits for it from making the window available first. Both can do nearly identical byte work. Reconstruct which tasks are ready before modelling which workers can serve them. Use [par.rs](../../../src/par.rs) to identify window publication, resolution, ordered delivery and buffer recycling. Keep finder validation, CRC and ISIZE in the end-to-end comparison.

## When to keep the abstraction

First compare the predicted operations with the two symbol widths and the unsafe ring witness. Then ask whether another copy schedule can be expressed without separately editing the Rust path, the trace model and the safety argument. Record which facts carried over and what had to be re-established.

Before new timings, freeze a budget and a worthwhile effect. Compare the ring pass alone with the byte kernel, then compare full plans across worker counts. Report the choice of winner, wall time, peak live storage, measured traffic where available and time blocked on a missing window. A runtime selector may use only facts available at the point of choice, with their collection costs included.

Keep the generator if the next schedule requires less author and agent work and its predicted effects survive independent checking. If only the overwrite checker transfers, keep that checker. If the model gets traffic right and the winner wrong, investigate scheduling and exposed waits before adding more copy variants.

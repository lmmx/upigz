# How CFAR v5 prices one call

The forecast takes a pinned decoder revision, input bytes, thread limit, chunk
size, boundary and machine description. It has no argument for a prior wall
measurement, a previous prediction or a target speedup. The
[evaluation contract](../V5_PROTOCOL.md) separates the calibration labels from
the validation inputs. The [reproduction notes](README.md) give the commands.

## Three independent inputs to the calculation

1. The semantic pass supplies byte counts, work counts, actual chunk and search
   boundaries, and buffer sizes. For discarded candidates an additional isolated
   probe tries the parse at exactly the rejected bit until the next candidate.
   Partial tokens on error count too. The discarded P1 service uses the fraction
   of token bytes relative to the containing chunk, floored at one invocation.
   It gets no window, replay, CRC or output credit. This assumes the worker
   actually starts every speculative job. A worker can lose that race.
2. The hot price of a service on the analysis VM is the dot product of
   nonnegative unit costs and semantic counts. Work outside the timed primitive
   gets separate charges. The two layouts have one geometric-mean central price.
   The model does not predict an alignment winner. The two layouts remain
   separate tests.
3. Separate probes supply clock, page, memory and coordination rates. A trace of
   **calibration** kernels supplies processor transfer. The same stage can be
   executed in several kernels. Give each input a single vote by taking medians
   within input first. The physical hardware inputs and their qualifications
   are in [i9_primitives.json](i9_primitives.json). Only those hardware numbers
   are from the target machine.

## Core and critical path

Capture executed instruction addresses and accesses with Lackey and fold
them once in Rust. Preserve calls and indirect branches in the branch counts.
Sample up to eight 2,048-instruction windows per symbol per run with a seeded
reservoir. Clear incomplete windows upon leaving a symbol. Long uninterrupted
paths therefore have better coverage than call-heavy, short loops. No time
under instrumentation becomes a price. Store the retained PC sequences and
their disassembly so that the architecture calculation can be repeated.

For each window, LLVM MCA 19.1.7 estimates throughput and the latency of each
instruction on Zen 4, Skylake and a width-two Skylake thread. Jump destinations
become local assembly labels. Instructions remain in executed order. The
separate symbolic dependency checker walks the same sequence with register,
address, flags and provable store-forwarding edges, including the projector's
11-cycle failed-forward penalty. Backtracking retains the address producer
across loads. Conditional branches wait for flags, except the count-register
jumps. This fixes two limitations in the original walk. No branch is charged
a second recovery inside the interval calculation. Compute both the longest chain with unlimited
dispatch and the completion interval with finite dispatch and reorder buffer.
Use 320, 224 and 112 entries respectively, with dispatch widths 6, 4 and 2
micro-ops. These are architectural assumptions. LLVM's optimistic alias model
and the symbolic check cannot recover all dynamic aliases.

Let I be the issue floor in cycles per instruction. This takes the maximum
of dispatch after eligible compare/branch fusion, other limiting LLVM resources,
two loads, one store and one taken branch per core cycle. Let E be I plus
the excess of MCA execution time over the reported throughput bound. Let D
be the larger of the symbolic chain and finite interval. Core cost is
max(E, D). Charge only max(0, D − E) to the additional dependency constraint.
The raw chain is also reported. Branch cost uses the CP11 branch projectors,
TAGE for the guest, the Haswell-family predictor proxy for Comet Lake,
ITTAGE for indirects and RSB misses on returns. The VM conditional penalty
comes from the long-pattern probe. The i9 assumption is 16 cycles per miss.
A single recovery penalty covers the three classes.

## Memory, overlap and SMT

The same folded trace feeds three cache simulations. The i9 has 32 KiB L1D,
256 KiB L2 and 20 MiB last-level cache. The guest uses a 1 MiB L2 and a
32 MiB last-level proxy. A paired sibling gets half the i9 private capacities.
Use LRU, the stream prefetcher and the existing CFAR hierarchy. A miss with
no adjacent line seen within 128 instructions is classified as irregular.
Group irregular misses at the same level within 128 instructions, or 64
for a sibling. A fill group has at most 16, 12 or 6 concurrent lines on
the VM, solo i9 or paired i9 respectively. Charge one excess latency over
L1 per group, divided by the instruction count. The retained counts also
permit the counterfactual of one wave per miss. Grouping is an estimate
of overlap, not a measured dependence graph of cache misses.

For a measured hot service C in VM cycles and projected per-instruction
costs P, the target price of component j is

    C × P(target, j) / sum(P(VM, k) for every component k).

On the VM the components sum to exactly C. This avoids charging both the
observed service and a full analytical CPI. For a service without a suitable
symbol use the explicit source proxy in transfer.py or preserve solo cycles
and share issue bandwidth equally. In particular the window, initialization,
refill, CRC and concatenation primitives are cycle-neutral on transfer.
The first-pass price of a retained direct suffix is separated from the
prefix using its own feature terms and CPU profile.

At n active workers on 10 physical cores, assume spreading. The fraction
sharing a core is clamp(2(n−10)/n, 0, 1). If a solo thread needs S slots per
instruction on the limiting shared resource over a duration C, the occupancy
is u = S/C. Two independent occupancies collide for u² of the slots. Bound
the paired duration below by 2S and by the width-two computation. Add the
incremental private-cache cost of the paired simulation. The collision rule,
placement assumption and narrower buffer model are structural estimates.
Guest twin controls do not identify physical hyperthreading.

The event loop recomputes the active clock, occupancy and service demand after
every arrival and completion. For the i9, interpolate unloaded-to-loaded LLC
latency against outstanding-lines / measured-latency up to peak service.
Apply only the additional wait to uncovered LLC waves. Use the lines-per-ns
maximum as a separate ceiling. For irregular DRAM demand, interpolate the
pointer-chase bandwidth at the estimated number of independent chains per
worker. For streaming traffic, normalized capacity consumed is read bytes /
read GB/s + logical write bytes / write GB/s, in ns. The ordinary-write
primitive already includes the cost of acquiring lines for writing. Weight
first writes by the independent fresh/populated traffic ratio. Apply each
roof using max-min bandwidth sharing. Compute-limited tasks release unused
capacity to their peers. The roofs can overlap CPU and page service and
one another.

The footprint estimate includes the padded source payload, active rings,
word or token storage, output, saved history and retained tail backing.
A fresh barrier holds all intermediates. For reused slots use per-slot
high-water marks. Estimate the displaced fraction by max(0, 1 − LLC/footprint).
This uniform-reference approximation does not resolve exact LRU order or
which NUMA page was obtained. Add the retained input's cold fraction, real
initialized word lengths, compact-token traffic, replay zero-fill and writes.
Expected distinct history lines under uniform sampling are
512 × (1 − (511/512)^cross). No history byte is a second unit of decoded
output. This calculation is a traffic budget, not claimed PMU counts.

## Wall time, buffers and first touch

A phase launches workers with separate issue, readiness and join costs.
The caller can become available before all worker entry points have run.
Each task has predecessors, priority, thread eligibility and optional
credits for a token or output slot. P1 returns its credit at replay completion,
and the writer returns an output credit on ordered retirement. The event
loop runs to the next worker arrival or first completion and preserves each
job's unfinished fraction. Serial window commits, barriers, idle wakeups,
broadcast demand and cache-line transfers are priced independently.
A worker parked longer than the measured wake latency pays it on redispatch.
The broadcast surcharge spreads excess measured CPU service over sleepers.
Full lock convoying, kernel scheduling tails and adaptive placement remain
unmodeled.

| Path | Scope and dependency structure |
|---|---|
| W3 M0 | Search, then two parallel passes separated by the serial history chain. Streaming repeats the barrier per batch of t+2. |
| W3 M1 | Dry first pass, history resolution and a second decode. Streaming batches the latter two. |
| W3 M3a | Streaming uses t workers and a caller writer. Commit precedes replay. Fresh retains both pass barriers. |
| W5 high | Caller also decodes. All streaming chunks can produce tokens, with direct suffix work after marker extinction. The explicit fresh ablation disables extinction. The W5 selector retains W3 on high-thread fresh calls. |
| W6 | The streaming scope covers header stripes, block search, direct C0 on the caller and bounded replay. Retire surplus finder workers. Fresh uses W3 tokens with a parallel header and the stored-first finder. |
| Direct and split | Select by the frozen bypasses. Split overlaps prefix decode with a search and two serial tail parses, then overlaps the two replays. Stream retains a worker across superchunks. |
| BCE and master | Separate checksum after direct byte decode. |

Rings are priced by element count and element size. In particular the W5
allocation with the R192K label has 196,608 **u16 elements** plus slack.
W6 uses 98,304 u16 elements. A pooled output cleared by its writer needs
a zero refill on subsequent resize. A retained, already-long M0 output does
not. The byte-counting sink has no payload copy cost.

The W5 low-thread split path used by both W5 and W6 has a single 98,304-word
token ring. It uses the high-thread W5 token kernels as a service proxy.
Across streaming superchunks, retain one rolling C0 buffer and separate
high-water marks for the caller and worker slots. For a fresh split,
`lowthread/split_direct_2t.rs` creates the output with capacity and then
resizes it before spawning. The pinned default build has a call to
`memset` at `0x161996` before the first thread launch. Charge one serial
refill and all output first writes there. The two decode phases write to
populated storage. Require the preallocation bound to cover the entire
output on this grid. Base-page counts and release prices use payload bytes,
ignoring allocator alignment and the 322-byte copy margin.

For new backing, take the differential between first and populated writes.
Charge a 4 KiB page to the chunk containing its first byte. For THP, round
the mapping up to 2 MiB, following the aligned allocator. Split each job's
service in proportion to bytes written between page boundaries. Keep the
worker, its queue slots and dependencies throughout. Charge the first job
that reaches a page for installing it, regardless of its offset within the
page. Other workers can race until the first slice completes. They may
cause a fault and a discarded allocation, but never a second installed page.

The [two-worker probe](README.md#concurrent-first-writes) gives the extra
fault probability as a function of interarrival time relative to one
isolated first store. Interpolate at the simulated access gap. Scale the
window by the incremental THP cycles at current concurrency divided by
active GHz. Each attempt costs the measured relative service of a racing
store and offers a further 2 MiB of zero-write traffic at the streaming
transfer ceiling. Count the expected fraction of the attempt. The low
and high page perturbations move both the cost and the window. An additional
scenario removes all conflicting faults while retaining the installation.
Failed promotion, kernel-specific race behavior and TLB shootdowns remain
uncertain. Only the guest has a measured delay curve.

Token and word vector lifetimes supply auxiliary page counts and release
costs. Auxiliary teardown is inside the API. The observed boundary called
drop is **API plus output release**, using a separate per-byte price.
The THP and teardown transfer from the guest is provisional.

The critical-stage and critical-mechanism tables are two partitions of the
same realized wall. Walk backward from completion via the event that
made each dispatched job runnable. Sum the uncovered launch and join time
and the elapsed intervals on that chain. Assert that each partition adds
back to the wall. Report the dependency-only DAG bound at solo turbo and
the sum of hot work separately. A removal experiment reruns scheduling,
so marginal savings are not additive.

## Lower bounds on the price of a schedule

Also compute three lower bounds for every phase independently, using each
job's hot service in ns at single-worker turbo and solo core prices. Ignore
first writes, release, launch penalties, waits, constrained buffers, dynamic
frequency changes, contention and traffic ceilings. For a phase spawning
N workers on H logical CPUs, let U denote all hot work, C caller-only
work and W worker-only work.

1. The slot bound S is U / min(1+N, H).
2. The affinity bound A is the largest of S, C and W / min(N, H).
   Omit the last term in a phase with no workers.
3. The precedence bound P is the longest path of hot durations through
   the phase's actual dependency edges, assuming unlimited slots.

The phase needs at least max(A, P) under these prices. Sum the maxima
across barriers. To show overlap, list S, A−S and max(0, P−A) in that order.
These increments depend on the order. They form a lower bound separate
from the realized critical-path partition. Never add them to a wall.

Compare that bound with the measured API median and the upper end of
its matched resampling interval. If it already exceeds the observation,
removing all positive overhead cannot repair that cell while retaining
the same work, clocks, prices, roles and dependencies. A bound at least
1.15 times the observation rules out the strict error target on that
individual cell under those assumptions. Count these cases separately
from the target on the overall median.

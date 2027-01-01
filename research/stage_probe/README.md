# Released decoder stage measurements

**Review handoff, 0.1.5 only.** No physical measurement has been made with this recipe. This is
an independent diagnostic experiment. Nothing here gates 0.1.6, changes the release benchmarks,
installs a price, or requests workstation time. Keep the release queue clear.

[Run instructions and checks](HANDOFF.md) · [design and event encodings](design.py) ·
[source overlay](overlay.py) · [recorder](src/lib.rs) · [interval accounting](intervals.py) ·
[receipt reader](export.py).

## What gets measured

Build the published crate twice outside the checkout, offline, with its packaged lock, the
release toolchain, x86-64-v3, one codegen unit and fat LTO. The first build has untouched source.
The second uses a digest-specific overlay. Both API binaries have the same [caller](driver.rs).
The separate recorder has its own lock and uses safe rustix and perf-event interfaces. Production
sources, features, allocator, checks, chunk sizes and scheduling policy stay unchanged.
A new version needs a new archive pin, a reviewed mapping of its actual code paths, and new
exactness and coverage tests. Never relabel old counters with a new version.

Each row is one process, a cached named wd-256 input and the default automatic chunking. The
three contracts follow [release scaling v2](../../bench/scaling/driver.rs).

| Track | Primary elapsed interval | Other observations |
|---|---|---|
| fresh | first prepared Decoder::decode through Vec return, including allocation and first touch | output stays live until after the call clock |
| stream, exported as streaming | first prepared Decoder::decode_to through return, stdout locked to /dev/null | final external flush outside |
| cli | launch of upigz -p T FILE through process exit, stdout to /dev/null | observed builds additionally bracket decode_to inside the command |

The API clock excludes input preparation, decoder construction, external flush and destruction.
The CLI clock includes input, startup, final flush, destruction and, on observed builds, trace
serialization. CLI launch = before-call + call + after-call. The outer pieces include recorder
setup/reporting and process overhead. Only the stock CLI is a clean command control. The API
driver replaces the v2 Instant pair with paired monotonic and CPU clocks and a post-call
receipt. Its stock arm keeps these boundary costs. This schedule cannot replace a v2 receipt.

### Stage partition

Per-thread snapshots mark the **next** label. A guard restores its parent on return. Consecutive
snapshots allocate the entire interval to one label. The caller never becomes a second thread
when it helps. Fresh runs the worker loop on the caller and spawns T−1 helpers. Streaming can
spawn T workers plus the caller, which may replay the head itself. The finder has its own
short-lived helpers. The pinned single member and grid are checked for exactly these roles.
A smaller input, fallback or thread shortfall needs separate handling.

| Detailed label | Boundary and exclusions |
|---|---|
| startup, join, teardown | call setup, pool construction and spawning, scope join, pool recovery and return respectively. Helper boundaries bracket helper bodies. |
| finder | find_chunks and its searches, including false starts. Finder spawn and join are separate. |
| direct | single-thread direct decoding or a direct stretch. Literal and match production are fused. |
| pass1 | Pass1Scratch::start and go_on, including continuation history reload, symbolic match work and token growth |
| commit, window | ordered commit excluding nested phases, and Carry::try_pass history resolution and transfer |
| replay | replay and replay_to_sink including literal emission, match copies and output stores, exclusive of nested labels. Caller and worker roles remain distinct. |
| placement | explicit zeroed output allocation, selected resizes, history rewinds, pool selection/return, fresh slice carving and spill copying |
| checksum, combine | striped CRC updates, then combination, replay finalization and trailer verification in combine |
| delivery | caller Sink::write_all including the actual writer. Absent for fresh. |
| schedule, lock, idle | remaining coordination and job setup, explicit shared mutex acquisition, and Condvar wait including reacquisition |
| dose | injected interval only, including matching sham boundaries |

Placement cannot isolate page faults, implicit allocator work or stores fused into replay.
These remain charged where they happen. Pass 1 scratch setup can appear in schedule.
A lock interval can include spinning. An idle label describes waiting for work or output.
Only the scheduler trace distinguishes running, runnable off CPU and blocked. No per-symbol,
per-match or per-store clocks are inserted. Coarse profiles keep top-level lifecycle, finder,
direct, schedule, pass1 and replay labels. Inner operations stay in the enclosing phase.
Never add a coarse parent to detailed children.

### What reconciles

* Each call uses CLOCK_MONOTONIC and CLOCK_PROCESS_CPUTIME_ID. Every instrumented TID carries
  CLOCK_THREAD_CPUTIME_ID, endpoint CPU IDs and monotonic timestamps on the same clock domain.
  Launch CPU is the parent's child rusage delta. Call process CPU = sum of exclusive thread CPU
  + signed cpu_residual_ns. Thread creation, PMU setup, disposal and thread exit outside helper
  brackets, clock ordering and accounting granularity can all enter the residual. Preserve it.
* The caller spans the call. Sum of thread spans = call wall + overlap_ns, where overlap is
  the integral of live thread count minus one, including sleeping threads. The sweep counts a
  single non-wait label once even across many threads, simultaneous different labels as mixed
  and only lock/idle/join as wait_only. These disjoint wall buckets sum to the call. They
  describe concurrent labels, without assigning critical-path credit.
* For scheduler arms, perf switch-out R or R+ starts runnable time. A sleeping switch-out
  starts blocked time until wakeup. Switch-in ends runnable time. Require enclosing switch
  witnesses, monotonic transitions, a legal CPU map and no reported loss. Intersect the spans
  with every stage. Running + runnable + blocked = that stage's thread time. The running-width
  histogram, including zero, integrates to call wall. sibling_pair_ns sums time with both
  logical siblings running observed threads per core. It can exceed wall. Siblings executing
  unrelated tasks are outside this measure. sched_minus_cpu_ns exposes disagreement with
  thread clocks. A scheduled thread can stall, spin or handle unrelated overhead.
* For every usable event, the sum of exclusive deltas equals the sum of endpoint differences
  over the observed TIDs. Counters are per thread in user space. Kernel and hypervisor work,
  including fault handling, is excluded. The sequence is group read, thread CPU, logical CPU,
  monotonic timestamp. These reads are close but non-atomic. Very short stages are sensitive
  to read cost and timestamp skew. The counts include recorder instructions.

### Events and availability

One group per observed TID per pass. The group stays enabled. One read at each boundary returns
enabled and running nanoseconds plus all event values. Core uses Linux hardware cycles,
instructions, branches and branch misses. Every other group includes cycles.

| Pass | Intel events, in addition to cycles |
|---|---|
| cache | L1D.REPLACEMENT, L2_LINES_IN.ALL, L2_TRANS.L2_WB |
| loads | MEM_LOAD_RETIRED.L1_MISS, L2_MISS and L3_MISS |
| stall | instructions, CYCLE_ACTIVITY.STALLS_MEM_ANY and STALLS_L3_MISS |
| coarse_core, coarse_stall | same corresponding groups at coarse resolution |

Raw events use [Intel's family 6 model A5 mapping](https://github.com/intel/perfmon/blob/main/mapfile.csv)
to [SKL core V59](https://github.com/intel/perfmon/blob/main/SKL/events/skylake_core.json),
SHA-256 `1c79986fe874bd860f7b428b0660172d93b555ca40242edda36c4ae1cf489ce2`.
The stall masks include cmask 20 and 6 respectively. The machine gate also requires the release
host and exact CPU model name. Cache events count replacements, fills and writebacks, with
different populations from retired load misses. They do not measure DRAM bytes. Stall events
count no-execution cycles coincident with outstanding loads or L3 misses. The conditions
overlap, including across siblings. Never sum them, convert pipeline slots to elapsed time,
multiply miss counts by a fixed latency to infer wall, or treat occupied CPU as productive work.
Cachegrind remains a separate simulated count source.

A failed open, member index, enable or read carries its errno. Zero running time, zero cycles
or any multiplexing invalidates that call's group. No scaling or substitution. One incomplete
measured call makes that cell's event means null. See complete_groups, thread_group_status,
raw enabled/running deltas and provenance.missing_coverage. A failed group cannot establish
which other members would work alone. A missing scheduler preflight produces explicit gaps,
never an inference from CPU/wall. A trace failure after a successful preflight stops collection.
PMU and scheduler passes are separate observations under matched conditions.

## Estimands and decision rule for review

Use the release thread grid 1, 2, 4, 6, 8, 10, 12, 16 and 20. There are 346 arms. Block zero
is a complete warmup. Six blocks each run a deterministic hash order then its reverse,
4,498 planned rows including warmup. Pair by block and direction, excluding warmup. Report the
mean of six mirror means and descriptive two-sided 95% t intervals with five degrees of
freedom. Use logs for ratios and decimal GB/s, arithmetic for differences. Triples are
estimate, low, high. This assumes independent block means. Drift and multiple comparisons
limit interpretation. There is no adoption test.

1. Compare duplicate stock against stock at every unrestricted track and thread count.
   Require every A/A interval inside [0.95, 1.05] before using calibration_tracks. A failure
   suppresses those tracks. Keep the raw diagnostics and report the failure.
2. Compare coarse and detailed clock-only builds against stock. Compare PMU against its own
   clock resolution, and scheduler against detailed clocks. Also report total perturbation
   against stock. Use the paired ratio and delta_ns, call ratio and CPU delta where available.
   A probe is low impact for a contract only when its total interval stays inside the same
   band and the A/A passes. Otherwise use it to diagnose sensitivity only. Do not subtract a
   fixed overhead per marker. Code layout, lock contention, allocations, group-read allocation
   and wakeup patterns may all change. Compare coarse and fine counter totals for observer
   effects before interpreting small stages.
3. At 1, 10 and 20 threads in the APIs, inject 0, 25 or 75 microseconds of monotonic spin
   before each pass1 or replay job where present, or the first and every 32nd subsequent
   checksum update or delivery on each thread. Each arm targets one stage. Compare each
   nonzero dose with its same-binary zero-dose sham. Report delta call wall, delta aggregate
   measured dose and the mean of paired wall deltas divided by added thread time. Suppress
   the ratio for any nonpositive denominator. Check dose response and the serial control.
   A positive response estimates marginal exposure to added delay under this schedule.
   It includes changes to contention, placement, preemption and frequency. Negative values
   and values above one stay visible. The experiment cannot recover the absolute wall
   contribution of naturally occurring memory stalls.
4. On the 10-worker APIs compare a ten-CPU mask spanning ten cores against both siblings of
   five cores. Derive masks from physical IDs. Keep the process within the mask and let Linux
   schedule individual threads. Inspect actual overlap and the extra streaming caller. This
   contrast also changes physical capacity and cache sharing. It cannot isolate an SMT gain.

Treat incomplete receipts, bad hashes, unexpected order, lost traces or failed health as
invalid. Preserve the attempt, including slower cells, and stop. Do not rerun to obtain a
pass. Missing counters, imprecise controls or nonmonotonic intervention results leave the
corresponding attribution unresolved. No automatic price, forecast or release update follows.

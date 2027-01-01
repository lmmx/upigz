# Post-decision diagnostics

[History](data/history.txt) did not reproduce the instrumented 20-worker
Wikidata wall effect. D and J saved just 3.5% and 2.0%, with wide intervals,
despite similar minor-fault reductions. No qualification. The following
tests address mechanism and memory consequences only. They cannot reopen
the primary or establish a new performance winner.

* Randomly alternate child THP on and off with exactly the same hint-enabled
  executable. Measure wait4 user and system CPU outside the process with
  both drivers, layouts, corpora, 4 and 20 workers. Twelve mirrored pairs,
  seed 909. System time includes input and release. Report it separately from
  API wall, never as a component measured inside the API. Preserve all results.
* Holding four outputs across decoder reuse and then dropping the decoder
  left an unexpected high-water difference when growing a result. Compare
  mremap during a small caller growth and during spill stitching of a valid
  concatenation. Test a limit imposed **after** decoding for caller growth,
  isolating the return allocation from thread start. Do not generalize the
  result to all allocators. Keep findings even if they defeat the candidate.

**Extension after seeing EFAULT in unrestricted mremap traces.** Prepend
a valid 64 KiB member to each canonical file. Use the default
decoder with four workers. Probe seven child address-space limits from
680 to 1400 MiB, three launches on each of the three D builds. At 840 MiB
also run both layouts with and without the leading member, and D with
child THP disabled on the concatenation. Trace the first repetition at
840 MiB to distinguish rejection in the decoder from a failed worker
start or failure to open the file. A caller growing its returned vector
and spill stitching during a call have different memory budgets. The
latter tests whether advice can cause a new in-call error on valid input.

## Resolve scope in the cost account

The unused-capacity term is normalized to the machine or requested count.
Fresh includes the caller in that count. Streaming can run that many helpers
**plus the caller**, including active work in striped replay. At 20 the i9
has only 20 logical CPUs in either case. Neither the arithmetic difference
nor process-wide system time isolates work inside a call. Check the split
using two independent, descriptive probes on this VM.

* Save the existing two getrusage snapshots of the qualification driver's
  process counters, without injecting extra calls into the timed interval.
  Link this counter in a separate executable. Mirror eight triples of fresh,
  stream and advised fresh at 4 and 20, both inputs and layouts, seed 910.
  On arithmetic means partition the pairwise wall difference into user and
  system CPU divided by **four** available CPUs, plus residual wall. Include
  control gaps and all samples. Do not transfer those coefficients to an i9.
* Extend the separate diagnostic events to 0.1.5 streaming, counting helper
  and caller service separately. Include queued writes, caller replay,
  waits, retained byte capacities, CRC updates and join. Check both files
  including all output, at 4, 10, 16 and 20. Keep the first-touch and
  one-worker routes unchanged. These probes cannot change the decision.

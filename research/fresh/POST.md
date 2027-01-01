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

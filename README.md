# M3a fresh output, local research records

Local diagnostics on a quota-limited VM. These records are separate from the workstation evidence archive. No i9 qualification, approval or dispatch.

- [fb898e19659262cd5211a8b9c82a7a3371572540](https://github.com/lmmx/upigz/commit/fb898e19659262cd5211a8b9c82a7a3371572540) holds the initial false-end correction and report. Its archive includes raw prices, scripts and the explicitly invalid local dry check. The embedded head identifies the preceding dry-check commit. Verify the tarball against the adjacent SHA256SUMS and its contents against diagnostics/MANIFEST.sha256.

- Initial review and traces at fb898e1, including the independent decoder and methods checks, in [initial](initial). The instrumentation is in bench/fresh_climb at 55bec5e. Command from the source checkout with pinned toolchain, dependencies and inputs available:
  `taskset -c 0-3 python3 bench/fresh_climb/phases.py NEW_DIR fb898e1 18`.
  Each event is [label, job index, start ns, end ns, worker, size, detail]. Size is found jobs for finder/pass1 and output bytes for chunks. Detail is ring retained for p1job, command count for rjob, marker count for markers. The active counts refer to distinct workers that claimed work. Span is summed wall intervals divided by phase wall time, including scheduling delays. Marker census follows all phases. Do not use trace times for pricing.

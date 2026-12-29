# Decoder-free i9 calibration: result (2026-12-29)

**INVALID (quality). The run completed, but 9 stability and observer checks failed, so no calibration is released.** The one
attempt is spent, and it is not repeated under this protocol.

- **Protocol:** `research/perf_interface/independent_i9/README.md` at `a736602b9e44f22a28463681bbc039075b9be169` (#39, correcting
  #38), frozen and independently reviewed before any of its data.
- **Evidence:** `i9-independent/20261229T003531Z.tar.gz` on `evidence` at `9d39529146403dd95ab99f9babcebeff8c23f098`, SHA-256
  `8307b11a4dbbca760d7002584f6892d3560791d47d8265ca5d3eaafa5fac2adb`, checked.
- **Replay:** the frozen `recipe.py check`, from a clean checkout of that commit, reproduces `review.json` and the same
  refusal. A separate calculation from `raw.jsonl` finds the same nine failures.
- **Contrasts are withheld,** as the protocol says. None was worked out in this readback.

## The run itself was clean

All 2,040 samples in 24 blocks were recorded in 353 s, on the shared runner. The clock read 4,899 MHz or more before every
sample, the package reached 76 C, no core throttled, and every quiet check passed at its first reading. No sample missed the CPU
accounting rule. The machine did not hang.

## What failed

Limits: median absolute deviation 15%, half-to-half and alternating differences 20%, exit/plain ratio 0.85 to 1.15, CPU
coverage of the busy loop 0.85 to 2.

| cell | clock | failure |
|---|---|---|
| chase 128 KiB, 1 lane | wall, CPU | first and second halves differ by 21% |
| chase 128 KiB, 2 lanes, spread | wall | alternating pairs differ by 28% |
| chase 128 KiB, 4 lanes | wall | deviation 21% |
| chase 128 KiB, 10 lanes, spread | wall | deviation 15.2%, halves differ by 23% |
| signal, 4,096 multiplies, 20 workers | wall | alternating pairs differ by 22% |
| clock control, 4 workers, 2^18 iterations, plain | CPU | deviation 20%, coverage 0.47, exit/plain ratio 2.46 |

The control row is three of the nine failures: instability, coverage and the exit observer.

## What this does and does not say

- **The control did its job.** With 4 short-lived workers, process CPU time read without an exit read was about half the time
  their loops ran. With an exit read it covered them (1.17). At 2^22 iterations the gap was 9%, inside the limit. So process CPU
  time is not trustworthy for short parallel work on this machine unless each worker reads its own clock before it exits.
  Pending time of threads that are still exiting would explain it, but that was not tested.
- **The 128 KiB chase varies between processes,** from 2.7 to 5.5 ms at one lane for identical work. It fills half of the
  256 KiB L2. Different physical pages in each process would explain it, but that was not tested.
- **Nothing is known from this run about** the prices of wake-ups, shared-state work, cache footprint, SMT or first touch.

## What follows

- No probe table is frozen, and no prediction rule may cite this run. Production is unaffected.
- Measuring again needs a new protocol, a review and Louis's approval.
- The queue row is removed and the ready tag cleared.

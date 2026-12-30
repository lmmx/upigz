# Published upigz 0.1.0 · i9 release scaling v2

**VALID · 30 December 2026.** The [single registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8218301287)
passed all three control gates. This is the first measured release in
[History](https://lmmx.github.io/upigz/benchmarks/history/). [The earlier attempt](../2026-12-30-i9-release-0.1.0-result.md)
remains **INVALID (A/A)**. No sample from it enters these estimates.

## What the output contract costs

Ten requested workers match the physical core count and the registered duplicate
control. Each number below is a geometric mean with a pointwise 95% interval.
The [chart and tables](https://lmmx.github.io/upigz/benchmarks/history/) give all
nine worker counts, including the single-worker case.

| Measurement at 10 workers | upigz decoded GB/s | libdeflate 1.25 decoded GB/s, 1 thread | upigz throughput relative to libdeflate |
|---|---:|---:|---:|
| Fresh whole-output API | 2.956 [2.946, 2.966] | 1.403 [1.399, 1.408] | 2.107× [2.097, 2.116] |
| CLI end-to-end | 5.226 [5.190, 5.262] | 1.297 [1.292, 1.301] | 4.031× [4.002, 4.059] |
| Bounded streaming API | 7.908 [7.851, 7.965] | No matching API | — |

Fresh output includes allocating and first-touching the returned buffer. CLI includes
process startup through exit from a warm input file to /dev/null. The two commands
differ in memory use. Streaming measures the first ordered decode to a writer, with
input and decoder ready, using /dev/null. The relative estimates use the same-round
elapsed times before rounding. These measurements describe this one file and machine.
The intervals are descriptive and do not identify an optimal worker count.

## Precision and validation

| 10-worker A/A control | Mirrored pairs | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---:|---|
| Fresh whole-output API | 56 | 1.001610 | 0.996635–1.006610 | Yes |
| CLI end-to-end | 112 | 0.999267 | 0.990166–1.008452 | Yes |
| Bounded streaming API | 224 | 0.993704 | 0.984393–1.003103 | Yes |

All limits were evaluated before rounding. The 56-batch interval was wider than the
paired-block interval for both CLI and streaming controls. The two calculations
coincide for fresh output. Streaming had a log SD of 0.070146 across 224 pairs.
The duplicate is the same upigz configuration, separate from the libdeflate reference.

- The [registration](registration.md), [budget](budget.py), [independent review](review.md)
  and [queue admission](https://github.com/lmmx/upigz/pull/2#issuecomment-8218479758)
  apply at [the exact head](https://github.com/lmmx/upigz/commit/340695f2fa0e13f24197c3c345c0a48d7f68f680).
  All 14 pre-data checksums matched. The [workstation start](https://github.com/lmmx/upigz/pull/2#issuecomment-8218493369)
  was at 10:51:55 UTC. [The submission](https://github.com/lmmx/upigz/pull/2#issuecomment-8218883754)
  arrived at 11:07:43 UTC.
- Published crate VCS `51a749245555a530501068bec645f311b0f9a322` and both archive
  digests matched the [frozen pins](https://github.com/lmmx/upigz/blob/340695f2fa0e13f24197c3c345c0a48d7f68f680/bench/scaling/series.json).
  Rust 1.99.1 and GCC 13.3.0, x86-64-v3. All 14 recorded C compile commands passed
  the flag checks. The same gzip member expands to 268,385,295 bytes. All 32 complete
  outputs matched, followed by 32 warmup and 8,176 measured observations in order.
- Linux 6.8.0-57-generic, one Intel Core i9-10900K, 10 cores and SMT, all CPUs 0–19,
  no quota. All 8,209 health records passed. Sampled temperatures were 40–69 °C.
  The governor stayed at powersave, throttle counters never increased, sampled
  per-CPU frequencies ranged from 0.800 to 5.365 GHz and one-minute load from
  0.60 to 7.28. Frequencies include idle logical CPUs.
- [The archived bundle](https://github.com/lmmx/upigz/blob/1c953decc01452b6f5dbcdcd29101c721abc7359/i9-release-0-1-0-v2/20261230T105156Z.tar.gz)
  is 2,214,401 bytes at evidence revision `1c953decc01452b6f5dbcdcd29101c721abc7359`.
  The submission, sidecar and bytes all match SHA-256
  `f4f62c93d5eb23727827b6a3272ccab4d03909feeaaf1d241ff8db4f75ba20b6`. All internal hashes
  verified. The public reader replayed the report exactly. Independent review
  recomputed all 50 intervals from raw measurements and found them eligible for
  publication. The largest relative discrepancy was below 6 × 10⁻¹⁴.

## Replay without timing

From a checkout containing the reviewed head, fetch the evidence branch and replay
the public reader against this one receipt. This verifies the archive and recomputes
the 27 rates, 18 relative throughputs, two reference rates and three controls.
No decoder is run.

```sh
git fetch origin evidence:refs/remotes/origin/evidence
PYTHONPATH=docs/scripts python3 - <<'PY'
import json
import subprocess
from release_scaling import replay

receipt = {
    "head": "340695f2fa0e13f24197c3c345c0a48d7f68f680",
    "commit": "1c953decc01452b6f5dbcdcd29101c721abc7359",
    "bundle": "i9-release-0-1-0-v2/20261230T105156Z.tar.gz",
    "sha256": "f4f62c93d5eb23727827b6a3272ccab4d03909feeaaf1d241ff8db4f75ba20b6",
}
subprocess.run(
    ["git", "merge-base", "--is-ancestor", receipt["commit"], "origin/evidence"],
    check=True,
)

def read(commit, path):
    return subprocess.check_output(["git", "show", f"{commit}:{path}"])

print(json.dumps(replay("0.1.0", receipt, read), indent=2))
PY
```

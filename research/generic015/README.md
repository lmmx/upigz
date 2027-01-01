# 0.1.5 generic builds — independent review handoff

**HOLD for independent review.** Review the net source diff from
v0.1.5 through c5cd82d. The library target passed. The v3 command
control below remains unresolved.

Ordinary Cargo library consumers lose substantial time to out-of-line
copies. Preserving the fixed width in the Rust type recovers that time on
this EPYC VM. The packaged command already inlines these copies. The
[first version](FIRST.md) is held. The final version changes only
src/decode/replay.rs. No release, queue, direct decoder, flags or defaults
changed.

[Baseline investigation](BASELINE.md) · [Frozen predictions](PLAN.md)
· [Reproduction](METHODS.md) · [Raw results](evidence/)

## Final same-profile results

[Sixteen position-balanced pairs](evidence/wide/library.csv) per cell.
These are throughput changes in the normal generic Cargo consumer.
Rates are decimal GB of output per second. Descriptive 95% intervals
use paired log ratios. The two arms use the same driver, compiler,
dependency versions, layout policy, corpus, worker count and affinity.

| File | Mode | Workers | Before | After | Gain [95% interval] | Median peak MiB before → after |
|---|---|---:|---:|---:|---:|---:|
| Wikidata | Stream | 2 | 1.187 | 1.609 | +35.6% [+20.1%, +53.1%] | 53.2 → 53.1 |
| Wikidata | Stream | 4 | 2.042 | 2.619 | +28.2% [+19.3%, +37.8%] | 64.6 → 64.7 |
| Wikidata | Fresh vector | 4 | 1.555 | 2.023 | +30.1% [+18.8%, +42.4%] | 306.3 → 306.4 |
| Silesia | Stream | 2 | 0.617 | 0.913 | +47.9% [+36.1%, +60.7%] | 85.1 → 85.2 |
| Silesia | Stream | 4 | 1.008 | 1.341 | +33.0% [+19.9%, +47.6%] | 100.8 → 100.9 |
| Silesia | Fresh vector | 4 | 0.933 | 1.230 | +31.8% [+24.2%, +39.9%] | 283.0 → 283.2 |

The [forecast frozen at 8524442](https://github.com/lmmx/upigz/commit/8524442)
was +20% / +30% for four-worker stream and +15% / +20% for fresh.
Both exceeded the target. With 32-byte branch alignment, stream gained
40.1% / 33.7% at two workers and 30.2% / 42.9% at four. All four
intervals have lower bounds above +10%. The patch also helped the v3
consumer at four workers (+39.4% / +41.8%). Direct one-worker controls
were −0.6% [−2.4%, +1.3%] and −3.0% [−7.5%, +1.8%]. These noisy
controls cannot establish tight noninferiority.

## Registry confirmation

An independent build of the driver depending on exactly 0.1.5 from
crates.io, then using a local Cargo patch with the same lock versions,
gave these [four-worker stream results](evidence/wide/registry.csv).
The third arm in each block was the unmodified extracted path dependency.
Its throughput relative to the registry was 1.001 and 1.044 respectively,
both intervals spanning one. Twelve position-balanced blocks per file.

| File | Registry GB/s | Patched GB/s | Paired gain [95% interval] | Median peak MiB before → after |
|---|---:|---:|---:|---:|
| Wikidata | 2.027 | 2.839 | +40.0% [+19.2%, +64.4%] | 64.7 → 64.6 |
| Silesia | 1.044 | 1.498 | +43.5% [+33.3%, +54.4%] | 101.0 → 100.8 |

## Why this works

The upstream release profile has one codegen unit and fat LTO. Cargo
ignores a dependency's profile in favor of the consuming workspace's.
Under the consuming binary's default release profile, the compiler loses
the constant size in some copy_within ranges. Source offsets that differ
by exactly 16 symbols or 32 bytes become separate subtractions, dynamic
length checks and indirect memmove calls on the common match path.
The [prediction](PLAN.md) gives linked addresses. Compare
[before](evidence/asm.txt) with [after](evidence/wide/asm.txt).

The fix loads a complete `[T; N]` before storing it. In downstream generic
TokenDecoder::body, register-indirect calls fall from six to zero and
the function shrinks from 6518 to 6180 bytes. In replay they fall from
eight to zero, 4023 to 3568 bytes. XMM-bearing replay instructions rise
from 2 to 38. Larger, variable-size memory operations elsewhere remain.
There is no new CPU feature test, dependency or unsafe code. A v3 target
alone kept the indirect calls. This is a library optimization independent
of packaging.

## Packaged controls and hold

The [12-pair controls](evidence/wide/packaged.csv) do not support
advertising a wheel or cargo-install speedup. Automatic generic CLI
moved −1.8% [−5.3%, +1.8%] on Wikidata and +2.6% [−2.3%, +7.7%] on
Silesia. The native four-worker API moved +1.3% and +3.3%, both
intervals spanning zero. Some points exceeded the predicted ±3% band.
Median peak RSS changed by at most 0.2 MiB across the packaged controls.

**Keep one negative result open.** Four-worker v3 CLI on Silesia gave
−7.3% [−13.2%, −0.9%] despite the narrower change. The v3 streaming
API gave −1.1% [−7.6%, +5.9%]. This was the sole packaged interval
excluding zero. The first version had also flagged this cell. The
comparison is on a shared VM with multiple unadjusted intervals.

* The predicted [identical .text](evidence/wide/text.sha256.log) holds
  for generic, aligned generic and v3 commands and matched API drivers.
  Host native code differs. For the v3 CLI the entire executable segment
  matches. The [other loaded differences](evidence/wide/loaded.txt)
  are two section-table offset bytes, the build ID and 27 line numbers
  for replay.rs in source-location records. There is no observed new
  instruction or hot data change to explain that timing.
* A follow-up [same-executable control](evidence/wide/identical.csv)
  under both names gave 0.993 [0.943, 1.046] in 32 blocks. It neither
  explains nor cancels the original observation. Retain the guard.
  Before adoption, independently check this CLI cell and the consumer
  gain on a quiet machine, with order and binary identity blinded.
  Do not put this work on the current release path.

## Checks

* [CLI differential run](evidence/wide/parity.txt) passed 64 cases per
  artifact across 13 artifacts including the wheel. Each timing cell also
  compared all bytes with the registered reference in round zero.
* [Crate tests](evidence/wide/verify.txt) passed under generic default,
  no-default-features, all-features and v3. Each ran 28 library tests,
  7 CLI tests, 22 parity tests and 2 doctests. The published crate
  declares no optional features. The checked profile also passed the
  3,000-case randomized generator, seed 15, with overflow checks and
  debug assertions. It skips headers outside its oracle's scope.
* The existing exhaustive match test checks all distances 1–32,768 and
  lengths 3–258 for bytes and symbolic history. Writer failures, decoder
  reuse, truncation, member checks and defaults are covered by the suite.
* Rust 1.80 built the library and command. It warns about the existing
  autolib key in the normalized manifest. Clippy with warnings denied
  and cargo fmt --check passed on the pinned toolchain.

## Independent review

Review the whole change with
`git diff 82faf6d c5cd82d -- src Cargo.toml Cargo.lock`. The only production
diff is in [replay.rs](../../src/decode/replay.rs). The first patch also
changed the small-distance path. The follow-up restores it. Taking just
one of the two commits would give the wrong source.

1. **Check the recurrence.** In the changed branch distance is at least W.
   Each group reads exactly W elements before storing them. A later group
   can read data just produced by an earlier one, including at distance
   exactly W. For W=16 the two 16-symbol moves remain ordered. For W=32
   each move is 32 bytes. Distance is at most WINDOW. The greatest
   destination end is WINDOW + 288 at j=256 and every source end is
   earlier. The existing checked span covers both first_chunk calls.
   Only the declared match length advances the cursor. All smaller
   distances, spare writes, checksum and error behavior stay as before.
2. **Reproduce with the intended consumer profile.** Run the offline
   tables with `bash research/generic015/replay.sh`, then use
   [METHODS.md](METHODS.md). Check the installed binaries and the separate
   registry consumer. Verify the ordinary and aligned downstream hot
   loops with objdump. The pinned compiler's code generation can change
   on another compiler, target or consuming workspace.
3. **Check portability and scope.** AArch64 and i686 Linux are
   [compile-only](evidence/wide/cross.txt). Token-body memmove relocations
   fell from 5 to 2 on both, replay from 10 to 1 and 11 to 2 respectively.
   This guest rejected a 32-bit static executable with an exec format
   error. No ARM or 32-bit throughput was measured. The only runtime
   evidence here is x86-64 EPYC. No i9 time requested or consumed.
4. **Decide independently.** Treat the VM result as a reason to review
   a library improvement. Confirm the ordinary downstream profile on
   another machine and inspect the packaged controls before adoption.
   Reassess if those builds already inline the moves, if regression
   controls fail or if the compiler changes. No claim about release
   rankings, qualified defaults or readiness to merge.

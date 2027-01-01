# Reproduction on x86-64 Linux

This is a local screen. It does not submit a workstation job. Use Rust
1.99.1, GNU gzip and tar, Python 3.12, binutils, util-linux, curl and patch.
The **diagnostic** binaries require the features named below. Run the full
matrix only on a compatible machine. The default build has no such requirement.
Use a fresh directory outside any Cargo project. Allow several GiB of space.
The dated Wikidata URL can expire. Preserve data/ with the four file hashes
in inputs.sha256 for reuse. The scripts expect the repository at this commit.

```bash
R=$(realpath research/generic015)
mkdir ../generic-run && cd ../generic-run
export TMPDIR=$PWD
bash "$R/prepare.sh"
bash "$R/build.sh" g v n g-j v-j b a ab m
bash "$R/install.sh"
bash "$R/other.sh"
bash "$R/profiles.sh" one-g fat-g dep-g-j
bash "$R/probe.sh" g v a b
ln -s g-api same-api
sha256sum -c "$R/inputs.sha256"
for stage in base isa repeat dep profiles; do
    reps=12
    if [[ $stage = isa ]]; then reps=10; fi
    if [[ $stage = repeat ]]; then reps=16; fi
    python3 "$R/run.py" "$stage" "$reps" > "$stage.csv" || exit 1
    python3 "$R/report.py" "$stage" "$stage.csv" "$reps"
done
taskset -c 2 python3 "$R/phases.py" 5 g v a b > phases.csv
python3 "$R/phase_report.py" phases.csv
bash "$R/trial.sh"
python3 "$R/run.py" short 12 > short.csv
python3 "$R/report.py" short short.csv 12
taskset -c 2 python3 "$R/phases.py" 4 g short-g > short-phases.csv
python3 "$R/phase_report.py" short-phases.csv
```

## Scope and controls

* One KVM guest on AMD EPYC 9V74 (native resolves to znver4), five visible
  CPUs, quota 400000/100000, 16 GiB cgroup limit. CPU 2 for one worker,
  2 and 4 for two, 1–4 for four and automatic. If necessary adapt affinity
  in run.py to your host. The guest reports shared L2 on CPUs 2 and 3.
  Scheduling, frequency and first-touch costs vary. No hardware counters.
* Extracted crate and both tags point to 82faf6d60cc887c1d3dec695ffca30dd523f5ca1.
  Rust 1.99.1 (58cf8f9c3), LLVM 23.1.1, bytemuck 1.25.2, crc32fast 1.5.6,
  cfg-if 1.0.5. The shipped lockfile fixes dependency versions. An unlocked
  future install can resolve other versions. Worktree .cargo/config.toml
  sets v3. It is absent from the package and removed by wheel CI. The
  manylinux2014 x86-64 wheel from PyPI contains a stripped CLI (same rustc
  in .comment, different build environment). Only use that binary as an
  external packaging check. Compare locally built arms for causality.
* g is generic (empty RUSTFLAGS), v is x86-64-v3, n is host native.
  a enables AVX2, b BMI2, ab both, m v3 minus BMI2. Feature implications
  are rustc's, e.g. AVX2 implies AVX. Suffix -j applies both LLVM branch
  controls from bench/qual_0_1_5/build.sh. Match layout policy across
  arms. Instruction sizes, addresses and ASLR can still differ.
* Plain arms use the command's fat LTO and one codegen unit. driver.rs
  links the rlib with matching optimization and CPU flags. dep-* uses
  that driver as a normal Cargo binary depending on the same crate.
  The root's default release profile governs it. one-g sets only
  codegen-units=1 and fat-g adds fat LTO. No package flag changes ship.
  The profile comparison uses separate, interleaved arms on the same data.
* Both registered inputs are single-member gzip -6 -n. The benchmark
  never sets chunk size. The one-worker default uses direct. Two and four
  use the parallel path with 1 MiB compressed chunks. CLI p=0 omits -p.
  For fresh, time Decoder::decode through return, excluding output drop.
  For stream, time Decoder::decode_to to locked stdout. Both exclude
  input loading and decoder construction. CLI times the whole subprocess
  including load and teardown. Timed output goes to /dev/null. Every row
  carries whole-process wait4 peak RSS in KiB, CPU microseconds, minor
  faults and outer wall time. API CPU and wall clocks have different scope.
* Round zero compares full output with cmp before any timed round, using
  a temporary file. Ignore its times. Randomized complete blocks, fixed
  seed, no trimming. From repeat onwards, positions are balanced by
  cycling each shuffled group. same is a symlink to g-api. Ratios are
  geometric means of paired **reference time / arm time**, above one is
  faster. Intervals use Student t on paired log ratios. RSS is the median
  peak. Intervals are descriptive, unadjusted for multiple comparisons.
  Recompute from evidence/ by passing its CSV path to report.py.
* probe.sh adds an entry point to a disposable copy for attribution.
  It walks actual blocks at about 1 MiB compressed intervals without the
  finder, worker pipeline or output I/O. It times tokenization including
  finalize, window resolution, and replay including CRC separately.
  Iteration zero checks all output and counts matches. Medians use the
  next two passes per process. Counts are cumulative thresholds. These
  microbenchmarks cannot predict end-to-end gains by themselves.
* asm.py reads linked symbols and disassembles their exact spans. Its
  counts are static instructions mentioning an operand or matching an
  opcode. A memmove reference can load a register used by several calls.
  Register calls also include unrelated calls. Inspect objdump -Cd -Mintel
  at the offsets in the report for the specific copy sites. Binary hashes
  identify measured files, not reproducible-build promises across paths.

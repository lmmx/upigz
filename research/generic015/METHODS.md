# Reproduction on x86-64 Linux

This is a local screen. It does not submit a workstation job. Use Rust
1.99.1, GNU gzip and tar, Python 3.12, binutils, util-linux, curl and patch.
The **diagnostic** binaries require the features named below. Run the full
matrix only on a compatible machine. The default build has no such requirement.
Use a fresh directory outside any Cargo project. Allow several GiB of space.
If the dated Wikidata URL expires, prepare.sh uses the project's bench-data
mirror pinned at 9a76bfd. Both sources gave the same compressed SHA-256. The scripts expect the repository at this commit.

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

## Candidate and checks

The final matrix is under evidence/wide/. To replay the earlier, held
experiment in a separate scratch directory, point R at the scripts in a
worktree of 8524442. Use the same commands except for text.sh (added
later) and the registry timing (only run for the final candidate).
That version's library.csv and packaged.csv are directly in evidence/.
Run `bash research/generic015/replay.sh` on the final branch to read
back all the checked-in timings offline.

Use the same scratch directory after the baseline. The candidate is the
original crate plus just the checked-in replay.rs. The build checks every
source file against the checkout. dep-* and fix-dep-* use identical
consumer manifests, driver and dependency versions. All fix-* builds
use the original 64-element cadence. short-* is an independent trial.

```bash
bash "$R/candidate.sh"
bash "$R/text.sh" wide
cmp consumer/Cargo.lock candidate/consumer/Cargo.lock
python3 "$R/asm.py" {g,v,n,b,a,ab,m,g-j,v-j,dep-g,dep-g-j,dep-v,one-g,fat-g,short-g,short-v,short-g-j}-api
python3 "$R/asm.py" fix-*-api
python3 "$R/parity.py" g v n wheel b a ab m short-g fix-g fix-v fix-n fix-g-j
python3 "$R/run.py" library 16 > library.csv
python3 "$R/report.py" library library.csv 16
python3 "$R/run.py" packaged 12 > packaged.csv
python3 "$R/report.py" packaged packaged.csv 12

rustup target add --toolchain 1.99.1 aarch64-unknown-linux-gnu i686-unknown-linux-gnu
bash "$R/cross.sh"
rustup toolchain install 1.80.0 --profile minimal
(
    cd candidate
    RUSTFLAGS='' cargo +1.99.1 clippy --offline --locked --manifest-path upigz-0.1.5/Cargo.toml --all-targets -- -D warnings
    bash -x "$R/verify.sh"
)
```

The parity script requires identical success bytes and exit status plus
stderr for failures. Streaming may write a partial prefix before failure,
so it makes no cross-thread prefix guarantee. The crate tests supply the
independent miniz_oxide oracle and writer/reuse cases. There are no public
Cargo features in 0.1.5. The default, no-default-features and all-features
checks exercise the same feature set. The ISA matrix is separate. The
unpublished harness is outside the test subject.

## Registry confirmation

The main matrix builds the unpacked, hash-checked crate by path to keep
builds symmetric. A separate confirmation uses the registry directly
and changes only a Cargo source override to test the patch. Run this
after candidate.sh. Omit --offline if upigz is not in the Cargo cache.

```bash
bash "$R/registry.sh" --offline
python3 "$R/asm.py" reg-g-api fix-reg-g-api
python3 "$R/run.py" registry 12 > registry.csv
python3 "$R/report.py" registry registry.csv 12
```

cross.sh builds each source as a dependency with the same default release
profile. It reads relocations with readelf in the ordinary archive. An
initial diagnostic with --emit=asm produced just one codegen unit and
was discarded. The archives used here each have ten code objects.
Static memmove references indicate the compiler's choice, never call
frequency or elapsed time.

For the final v3 CLI control, loaded.py accounts for the differing
file-backed LOAD bytes of these x86-64 ELF binaries. It checks the
location records against the filename relocation and nine-line offset.
The last diagnostic uses two symlinks to the **same** released executable.
The CSV labels deliberately match the control, including fix-v. Neither
path in this diagnostic runs a candidate.

```bash
python3 "$R/loaded.py"
mkdir null
(
    cd null
    ln -s ../data
    ln -s ../v v
    ln -s ../v fix-v
    python3 "$R/run.py" identical 32 > identical.csv
    python3 "$R/report.py" identical identical.csv 32
)
```

# Reproduce the fresh experiment

Linux x86-64-v3, shared EPYC 9V74 VM. Five visible CPUs, four CPUs of
quota, benchmark children on 0–3 (isolated kernel comparison on CPU 2).
16 GiB cgroup memory limit. Kernel 6.18.64, 4096-byte base pages, 2 MiB
THP enabled for madvise with defrag on madvise, glibc 2.41, GCC 14.2.0,
pinned Rust 1.99.1, Python 3.12 with assertions, GNU tar, gzip and strace. The separate research
harness also needs CMake (here 3.31.6), make and Debian dpkg-deb. The i9 runs a different
kernel. No machine settings, workstation configuration or queue changes.

## Offline evidence

Run from the repository root on this branch with the v0.1.5 tag and
36319fb available. Use a history-preserving checkout because the experimental
source is in earlier commits of this branch. If necessary fetch
`git fetch origin 36319fbcd16c8531236ad18d2784dff86f743d81`.
The source check verifies the timed changes, test-only delta, and the
final restoration of **every tracked path outside research/fresh**.
The audit checks the hashes, regenerates the exact randomized schedules
and mirror order from their seeds, compares binary hashes across experiments,
counts full-output checks, and recomputes the score files and cost calculations.
It does not turn checks recorded during timing into new decoder invocations.

```sh
R=research/fresh
(cd "$R" && sha256sum -c SHA256SUMS)
python3 "$R/audit.py"
```

To independently verify both archived i9 runs, fetch the named evidence
history if absent. The release receipt includes the CPU comparison as its
parent. Keep a full history for the repository checks. Neither reader
executes anything from an archive.
published.py uses the unmodified site reader and appends the single
0.1.5 receipt from the later series. It checks the bundle, sidecar,
build flags, manifest, input and source pins, checks, machine, health
and score. receipt.py is for the earlier CPU comparison. Its reader
checks the complete archive SHA-256. Its 0.1.5 source tree is identical
to the release tag. Sample zero is warmup. Only arm cand is included.

```sh
git fetch --no-tags origin 509f83c0db0d60f2dc3ce58edef5df95eaf90d29
python3 "$R/published.py" | cmp - "$R/data/published.txt"
work=$(mktemp -d)
git show 093c6dd:i9-qual-0-1-5/20261231T183427Z.tar.gz > "$work/i9.tar.gz"
python3 "$R/receipt.py" "$work/i9.tar.gz" | cmp - "$R/data/i9.txt"
```

## Read or build the rejected candidate alone

The checkout itself contains the released code. Use a new directory
for a reproducible source snapshot. The two opt-ins are alternatives.
Shared touch implies large pages. These are experimental builds only.

```sh
work=$(mktemp -d)
bash "$R/extract.sh" timed "$work/timed"
bash "$R/extract.sh" tested "$work/tested"
git diff v0.1.5 31c2726 -- Cargo.lock Cargo.toml src
(cd "$work/timed" && cargo build --release --locked --features large-pages)
(cd "$work/tested" && cargo test --locked --features shared-touch pages::tests)
```

## Short reproduction of the blocking failure

This route checks the valid-input failure without running any timing
screen or writing into the checkout. Use the Linux environment above.
The compiler builds both layouts from the selected sources. The full
experiment below uses a separate, empty workspace.

```sh
set -eu
R=research/fresh
export LAB="$(mktemp -d)/lab"
unset FEATURES TOUCH BIN RUSTFLAGS
git fetch origin bench-data
bash "$R/prepare.sh"
python3 "$R/spill.py" run "$LAB/growth.jsonl"
python3 "$R/spill.py" score "$LAB/growth.jsonl"
```

Look at the 840 MiB rows first. The exact limits and fallback depend on
the kernel, allocator, architecture and address-space layout. Full
outputs are checked by the parent, outside the child address limit.

## New measurements

Use a disposable checkout of this branch and an unused absolute parent.
The measurement scripts write to research/fresh/data in that checkout. Keep
the committed records intact in the original. A new compiler, file paths,
memory state, CPU availability or build ID can change hashes and timings.
Do not compare a new run to old absolute VM times. Run one timed job at a time.
Use the release settings from Cargo.toml, both branch layouts from the 0.1.5
qualification recipe, and its same launcher, call metrics and CLI arguments.
Layout J is also applied to API executables. The launcher is compiled once.
The program sources tested are the unpacked release and cfeb1d2 with a
single feature selection. 31c2726 adds only private page tests. build.sh
chooses no opt-in feature unless FEATURES is set.

```sh
set -eu
export LAB=/absolute/unused/experiment/lab
unset FEATURES TOUCH BIN RUSTFLAGS
R=research/fresh
git fetch origin bench-data master
git rev-parse --verify 9a76bfdeeed84de68fa05a8dd64de30a084acd74^{commit}
mv "$R/data" "$R/original"
mkdir "$R/data"
bash "$R/prepare.sh"
OUT="$R/data/base.jsonl.gz" python3 "$R/trace.py"
python3 "$R/account.py" "$R/data/base.jsonl.gz" >"$R/data/base.txt"
python3 "$R/screen.py" "$R/data/ablation" 904 8 base,hint,share wd-256 4,10,16,20 fresh DJ
python3 "$R/mapping.py" base hint share >"$R/data/mapping.txt"
bash "$R/check.sh" base hint share
python3 "$R/pressure.py" hint share >"$R/data/pressure.jsonl"
python3 "$R/hints.py" >"$R/data/hints.txt"
python3 "$R/prefix.py" run
python3 "$R/prefix.py" score >"$R/data/prefix.txt"
python3 "$R/screen.py" "$R/data/confirm" 905 16 base,dup,hint wd-256 16,20 fresh DJ
"$LAB/disable" python3 "$R/screen.py" "$R/data/disabled" 907 8 base,hint wd-256 4,20 fresh DJ
python3 "$R/screen.py" "$R/data/breadth" 906 4 base,hint wd-256,silesia 1,2,4,6,8,10,12,16,20 fresh,stream,cli DJ
for screen in ablation confirm disabled breadth; do
  python3 "$R/score.py" "$R/data/$screen.jsonl" >"$R/data/$screen.txt"
done
python3 "$R/guards.py" >"$R/data/guards.md"
python3 "$R/boundaries.py" >"$R/data/boundaries.txt"
python3 "$R/transfer.py" >"$R/data/transfer.txt"
bash "$R/fold.sh" build
bash "$R/fold.sh" measure
python3 "$R/fold_score.py" >"$R/data/fold.txt"
bash "$R/find.sh"
python3 "$R/find_score.py" >"$R/data/find.txt"
python3 "$R/memory.py" >"$R/data/memory.txt"
python3 "$R/memory_score.py" >"$R/data/memory-summary.txt"
cp "$R/original/i9.txt" "$R/data/"
python3 "$R/finish.py" >"$R/data/finish.txt"
# Use the previously verified published denominator for the final sensitivity.
cp "$R/original/published.txt" "$R/data/"
python3 "$R/required.py" >"$R/data/required.txt"
rustup toolchain install 1.80.0 --profile minimal
bash "$R/tests.sh" >"$R/data/tests.txt"
```

The pressure script sets only child RLIMIT_AS and RLIMIT_CORE. The runtime
can abort and the raw record includes stderr. A clean error is different
from abort. disable.c applies PR_SET_THP_DISABLE only to its own process
and descendants. No privileges or changes to sysfs are required. The
mapping diagnostic reads Linux smaps and the kernel's 2048kB anonymous
fault counter. The latter is system-wide. The ordinary ownership test
needs unrestricted 64-bit virtual address space for a forged size hint.
The valid members, size hints, errors and retained-buffer checks are in
ownership.rs. Comparing the literal stdout files also checks messages.
The prefix test was added after the second pressure grid. It reuses the
original pressure binaries on the same valid file at two limits. A row
holds mode, workers, limit, launch and arm, followed by exit code,
stdout length, digest and a diagnostic excerpt. The offline scorer
reconstructs the reference from seed 731 and hashes the indicated prefix.

## File formats

* Screen JSONL starts with argv, then [cell, check, arm, [executable SHA-256,
  reference SHA-256]] and [cell, round, arm, vector]. cell is corpus, workers,
  contract, layout. Each vector starts with wall ns, CPU ns, wall through output
  drop ns, process high-water KiB, minor faults, decoder teardown ns, process
  wall ns and process CPU µs. API rows then have load ns, load CPU ns, RSS after
  load, RSS retained after output release, RSS after decoder release (KiB)
  and teardown CPU ns. CLI uses process wall for both wall fields and zero
  separate decoder teardown. Output delivery to /dev/null is inside the stream
  and CLI timers. There is no output delivery in fresh timing.
* The exact checks precede sampling and use cmp against decoded bytes verified
  by both corpus SHA-256 pins. Input and decoder construction, untimed exact
  checks and release are outside the established API boundary. Each measurement
  starts a new process. See [screen protocol](SCREEN.md) for paired estimates.
  In score files ratios are geometric. The absolute wall column is geometric,
  release-only, teardown and faults are medians and max is the largest call.
* Trace JSONL entries contain corpus, worker count, explicit-touch switch, driver
  fields (null for checks) and events [kind, start ns, end ns, id, x, y].
  See [instrumentation](probe.py) and [accounting](COST.md). Memory microtest
  values are ns before conversion, each write includes its worker lifecycle.
  Fold CSV columns are round, chunk, order, alternative flag and service ns.
  Finder rows are workers, pair, scan flag, chunk count and ns. The scan test
  changes only the flag passed to find_chunks for an ordinary input.

## Additional checks

Continue with the same LAB and original binaries, after the main
screens. Run from the repository root. The ISA-L packages for the legacy
harness are extracted under LAB, leaving system packages alone. The
resource witness generator uses a temporary checkout copy to avoid changing
its development lockfile. Its witnesses concern the inherited storage
mechanisms. The page-specific tests are in the tested snapshot's
src/decode/pages.rs. tests.sh creates that snapshot automatically.

```sh
bash "$R/extra.sh" >"$R/data/extra.txt"
bash "$R/history.sh"
python3 "$R/history.py" run
python3 "$R/history.py" score >"$R/data/history.txt"
```

History JSONL uses round −1 for checks. The five numeric fields are the
established call ns, whole process ns, process CPU µs, peak KiB and process
minor faults. For the CLI the first two fields coincide. The
[selection rule](HISTORY.md) distinguishes this timer check from promotion.

## Post-decision diagnostics

The [post-decision plan](POST.md) separates mechanism from comparison to
the release. These use the prepared binaries and corpora. For resize
and spill, strace must be able to trace its child. Python's prlimit
sets an address-space limit on a child owned by the same user.

```sh
bash "$R/live.sh" >"$R/data/live.txt"
python3 "$R/resize.py" >"$R/data/resize.jsonl"
python3 "$R/spill.py" run
python3 "$R/spill.py" score >"$R/data/spill.txt"
python3 "$R/cause.py" run
python3 "$R/cause.py" score >"$R/data/cause.txt"
bash "$R/split.sh"
python3 "$R/split.py" run
python3 "$R/split.py" score >"$R/data/split.txt"
bash "$R/flow.sh"
python3 "$R/flow.py" run
python3 "$R/flow.py" score >"$R/data/flow.txt"
python3 "$R/depend.py" >"$R/data/depend.txt"
```

* resize stores name, operation, limit flag, build, before, after, trace.
  Vector fields are label, length, capacity, VmSize, VmRSS and VmHWM, with
  the last three in KiB. spill stores cell, result, exit, byte count, stderr,
  selected syscalls and executable SHA-256. The first repetition at 840 MiB
  is traced. Traces record sizes and results, replacing process addresses.
* cause uses a checked child policy switch in the launcher. The disabled
  field is 0 for ordinary policy and 1 for disabled. Ratios divide enabled
  by disabled. Numeric fields start with call ns, process ns, process CPU,
  system and user µs, minor faults, voluntary and involuntary switches,
  and peak KiB. For the counter driver the remaining fields are as printed
  in bench/qual_0_1_4_v2/driver.rs following the first two numbers.
* split records call user and system µs, voluntary and involuntary switches,
  and faults from getrusage. The original driver's 12 fields follow. The
  last four are process ns, CPU µs, high-water KiB and minor faults.
  Intervals use the arithmetic difference of the two within-round means,
  eight rounds, 95% Student limits. A small offline audit and Git operations
  ran during this descriptive probe. No other benchmark ran alongside it.
* flow uses seed 911, two mirrored rounds after all checks, the ordinary
  layout, and no advice or explicit touch. The two added probe sources
  operate on a disposable copy of the crate. The time-weighted token and
  output counts use transitions under the same state lock, including zero
  at the ends. Output occupancy is for full intermediate destinations,
  excluding the caller's striped head. CRC update time is subtracted
  from replay. Head replay time already contains its writes and CRC.
  The report also shows those costs separately. Event timestamps precede
  acquisition of the diagnostic log lock. Wait time includes reacquiring
  the state lock. Each number is a separate median. The audit checks sums
  on individual traces before taking any medians.
* depend uses those same events. It checks monotonically committed
  prefixes, elapsed bounds and ordered CRC retirement. The first three
  values are the fraction of chunks finishing their first pass before
  an earlier chunk, average slots blocked per pool span, and the
  corresponding fraction for replay. The next three are fractions of
  summed worker wait time overlapping a full token pool, a blocked
  predecessor or both. The suffix is last first-pass completion to pool
  exit. It is also split at last commit, last replay and last hash
  retirement. The final column counts calls where an earlier file chunk
  finished replay last. See [the dependency account](COST.md).

## Rebuild comparison

The full hashes in [images.json](data/images.json) must agree with
the hashes recorded at exact-output checks across seven screens. The
[second build](data/rebuild.json) uses a different checkout and scratch
root. Compare its ELF loadable bytes, addresses, sizes, alignment and
permissions. The section table file offset and GNU build ID are the only
normalized bytes. Debug sections outside load segments are excluded.
This compares **each program to its own rebuild**. D and J are separate
programs and the baseline and candidate have different machine code.

After prepare.sh, history.sh and split.sh on the same toolchain, the
following works in the original evidence checkout, with LAB pointing at
the new binaries. An image change means the layout has not been reproduced.

```sh
python3 "$R/images.py" "$LAB"
```

For an offline comparison of the two recorded tables use
`python3 research/fresh/images.py recheck`. To export another table
use `python3 research/fresh/images.py archive "$LAB"` from a checkout
with its original data. The main audit is for the preserved evidence.
Do not regenerate the manifest to make a changed run agree.

Repeat the preparation in another disposable checkout and scratch root
to reproduce the second build. Repeat spill.py, check.sh, pressure.py,
hints.py, resize.py, tests.sh and extra.sh in that root. Those records are kept separately
under [data/recheck](data/recheck) here. The pressured children can
abort at different limits and frequencies. The comparison uses the
raw observed outcomes from each grid. [CHECKS.md](CHECKS.md) explains
which checks repeated and where exact frequencies diverged.

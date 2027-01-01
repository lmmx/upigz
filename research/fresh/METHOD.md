# Reproduce the fresh experiment

Linux x86-64-v3, shared EPYC 9V74 VM. Five visible CPUs, four CPUs of
quota, benchmark children on 0–3 (isolated kernel comparison on CPU 2).
16 GiB cgroup memory limit. Kernel 6.18.64, 4096-byte base pages, 2 MiB
THP enabled for madvise with defrag on madvise, glibc 2.41, GCC 14.2.0,
pinned Rust 1.99.1, Python 3.12 with assertions. The separate research
harness also needs CMake (here 3.31.6), make and Debian dpkg-deb. The i9 runs a different
kernel. No machine settings, workstation configuration or queue changes.

## Offline evidence

Run from the repository root on this branch with the v0.1.5 tag and
36319fb available. The source check verifies the timed changes and test-only
delta. The audit checks the hashes, regenerates the exact randomized schedules
and mirror order from their seeds, compares binary hashes across experiments,
counts full-output checks, and recomputes the score files and cost calculations.
It does not turn checks recorded during timing into new decoder invocations.

```sh
R=research/fresh
(cd "$R" && sha256sum -c SHA256SUMS)
python3 "$R/audit.py"
```

For the prior i9 comparison, fetch just the named evidence commit if absent.
Never execute programs from the archive. The reader checks its complete SHA-256.
The corresponding 0.1.5 source tree is identical to the release tag. Sample
zero is warmup. Only arm cand is the source under study.

```sh
git fetch origin 093c6dd4060f833d9cd312fd464e4a6b7091ac9a
git show 093c6dd:i9-qual-0-1-5/20261231T183427Z.tar.gz > "$LAB/i9.tar.gz"
python3 "$R/receipt.py" "$LAB/i9.tar.gz" | cmp - "$R/data/i9.txt"
```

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
python3 "$R/screen.py" "$R/data/confirm" 905 16 base,dup,hint wd-256 16,20 fresh DJ
"$LAB/disable" python3 "$R/screen.py" "$R/data/disabled" 907 8 base,hint wd-256 4,20 fresh DJ
python3 "$R/screen.py" "$R/data/breadth" 906 4 base,hint wd-256,silesia 1,2,4,6,8,10,12,16,20 fresh,stream,cli DJ
for screen in ablation confirm disabled breadth; do
  python3 "$R/score.py" "$R/data/$screen.jsonl" >"$R/data/$screen.txt"
done
python3 "$R/guards.py" >"$R/data/guards.md"
bash "$R/fold.sh" build
bash "$R/fold.sh" measure
python3 "$R/fold_score.py" >"$R/data/fold.txt"
bash "$R/find.sh"
python3 "$R/find_score.py" >"$R/data/find.txt"
python3 "$R/memory.py" >"$R/data/memory.txt"
python3 "$R/memory_score.py" >"$R/data/memory-summary.txt"
python3 "$R/finish.py" >"$R/data/finish.txt"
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
Its valid members, size hints, errors and retained-buffer checks are in
ownership.rs. Comparing the literal stdout files also checks messages.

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

Additional checks with the same LAB and original binaries, after the main
screens. Run from the repository root. The ISA-L packages for the legacy
harness are extracted under LAB, leaving system packages alone. The
resource witness generator uses a temporary checkout copy to avoid changing
its development lockfile. Its witnesses concern the inherited storage
mechanisms. The page-specific tests are in src/decode/pages.rs.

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

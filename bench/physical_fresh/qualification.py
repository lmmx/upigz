"""Held fresh qualification. Only a separate local machinery check is enabled."""

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path
from types import SimpleNamespace

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from receipt import (  # noqa: E402
    DRY,
    FULL,
    HERE,
    REGISTRATION,
    ROOT,
    check_child,
    check_plan,
    judge,
    layout_ok,
    m3a,
    panels,
    read,
    require,
    rows,
)

FREEZE = ROOT / "bench/i9-m3a-fresh.frozen"
CORPUS = ROOT / "target/i9-qual/corpus"
TARGET = ROOT / "target/i9-m3a-fresh"
SOURCES = (
    "research/m3a_repaired",
    "research/integration_candidate",
    ".cargo",
    "rust-toolchain.toml",
)
MACHINERY = (
    "bench/physical",
    "bench/physical_w5",
    "bench/physical_m3a",
    "bench/physical_fresh",
    "bench/fresh_followup/fresh.py",
    "bench/bundle.sh",
    "bench/qual_corpus.py",
    "bench/ci_corpus.py",
    "research/w5_candidate/scripts/w5_corpus.py",
    ".just/i9-m3a-fresh.just",
    "Justfile",
    REGISTRATION,
)
BASE = "-C target-cpu=x86-64-v3"
ALIGN = " -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
FLAGS = {"D": BASE, "J": BASE + ALIGN}


def sha(path):
    return m3a.run.digest(str(path))


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def machinery():
    paths = git("ls-files", "-z", "--", *MACHINERY).rstrip("\0").split("\0")
    require(
        all(any(n == k or n.startswith(k + "/") for n in paths) for k in MACHINERY),
        "missing pinned machinery",
    )
    lines = "".join(f"{sha(ROOT / n)}  {n}\n" for n in sorted(paths))
    return hashlib.sha256(lines.encode()).hexdigest()


def identity(dry):
    pin = read(FREEZE)
    require(pin["status"] in ("held", "frozen"), "unknown status")
    require(dry or pin["status"] == "frozen", "HOLD. No physical release or dispatch.")
    require(not git("status", "--porcelain", "--untracked-files=no"), "dirty checkout")
    require(
        not git(
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            *SOURCES,
            *MACHINERY,
            str(FREEZE),
        ),
        "untracked inputs",
    )
    require(
        pin["objects"] == {n: git("rev-parse", "HEAD:" + n) for n in SOURCES},
        "source drift",
    )
    require(pin["machinery"] == machinery(), "machinery drift")
    path = HERE / "plan.json"
    require(pin["plan"] == sha(path), "changed plan digest")
    check_plan(read(path), False)
    return dict(head=git("rev-parse", "HEAD"), pin=pin)


def clean_environment():
    permitted = r"(CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+)"
    overrides = [
        k for k in os.environ if k.startswith(("CARGO_", "RUST")) and not re.fullmatch(permitted, k)
    ]
    require(not overrides, "build overrides: " + ", ".join(sorted(overrides)))


def check_build(text, layout, compiler):
    """Check the actual commands on the three crates, including duplicate overrides."""
    linkers = set()
    for crate in ("child", *m3a.CRATES):
        (line,) = [r for r in text.splitlines() if f"--crate-name {crate} " in r]
        cmd = shlex.split(line.strip().removeprefix("Running `").removesuffix("`"))
        require(cmd[0] == compiler, "different compiler")
        opts = []
        args = iter(cmd[1:])
        for word in args:
            if word in ("-C", "--codegen"):
                opt = next(args, "")
            elif word.startswith("-C"):
                opt = word[2:]
            elif word.startswith("--codegen="):
                opt = word.split("=", 1)[1]
            else:
                continue
            if opt.partition("=")[0] not in {"metadata", "extra-filename"}:
                opts.append(opt)
        want = [
            "opt-level=3",
            "codegen-units=1",
            "debuginfo=line-tables-only",
            "target-cpu=x86-64-v3",
        ]
        want.append("lto=fat" if crate == "child" else "linker-plugin-lto")
        if layout == "J":
            want += ALIGN.split()[1::2]
        # #34's actual i9 cargo configuration adds exactly this option.
        # The local build uses rustc's default. Reject conflicting settings.
        clang = "linker=clang" in opts
        linkers.add(clang)
        if clang:
            want.append("linker=clang")
        require(sorted(opts) == sorted(want), f"wrong {layout} flags for {crate}")
        if crate == "child":
            deps = [cmd[i + 1].split("=")[0] for i, w in enumerate(cmd) if w == "--extern"]
            require(sorted(deps) == sorted(m3a.CRATES), "wrong child dependencies")
    require(len(linkers) == 1, "mixed linker settings")
    return linkers.pop()


def builds(out):
    version = (out / "toolchain.txt").read_text()
    (compiler,) = [
        line.removeprefix("compiler: ")
        for line in version.splitlines()
        if line.startswith("compiler: ")
    ]
    require(
        version.startswith("rustc 1.99.1 ")
        and "\nrelease: 1.99.1\n" in version
        and "\ncargo 1.99.1 " in version
        and Path(compiler).is_absolute()
        and compiler.endswith("/1.99.1-x86_64-unknown-linux-gnu/bin/rustc"),
        "compiler drift",
    )
    digests = {}
    linkers = set()
    for x in FLAGS:
        linkers.add(check_build((out / f"build-{x}.txt").read_text(), x, compiler))
        digests[x] = sha(out / "build" / x)
    require(len(linkers) == 1, "different linkers across layouts")
    require(digests["D"] != digests["J"], "identical builds")
    return digests


def inputs(plan):
    return {c["file"]: c["gz_sha256"] for c in plan["corpora"].values()}


def files(out):
    lines = []
    for path in sorted(out.rglob("*")):
        require(not path.is_symlink(), "symlink in receipt")
        if path.is_file() and path != out / "SHA256SUMS":
            require(path.stat().st_size < 49 * 1024**2, "file too large for bundle")
            lines.append(f"{sha(path)}  {path.relative_to(out)}\n")
    return "".join(lines)


def check_host(model, cpus, dry):
    require(cpus and len(cpus) == len(set(cpus)), "no CPU list")
    if not dry:
        require(
            "i9-10900K" in model and cpus == list(range(20)),
            "requires the unrestricted i9-10900K",
        )


def machine_record(out, meta, batches, timeline):
    """Match the independent pre-build and in-run records."""
    initial = read(out / "machine.json")
    fields = {
        k: v.strip()
        for k, v in (
            r.split(":", 1) for r in (out / "lscpu.txt").read_text().splitlines() if ":" in r
        )
    }
    cpus = meta["cpus"]
    require(
        fields["Model name"] == meta["model"]
        and fields["Architecture"] == "x86_64"
        and m3a.run.cpu_list(fields["On-line CPU(s) list"]) == cpus,
        "machine record mismatch",
    )
    require(timeline["affinity"] == cpus, "restricted runner")
    for batch in batches:
        m = batch["machine"]
        require(
            initial == {k: m[k] for k in m if k not in ("executables", "files")},
            "regime changed",
        )


def score_run(out, dry):
    run = out / "run"
    plan = read(run / "plan.json")
    check_plan(plan, dry)
    meta = read(out / "attempt.json")
    require(
        meta["id"] == out.name and re.fullmatch(r"\d{8}T\d{6}Z", out.name),
        "wrong attempt id",
    )
    require(
        meta["dry"] is dry and meta["source"] == identity(dry),
        "wrong source or run kind",
    )
    require(meta["files"] == inputs(plan), "wrong inputs")
    require(meta["builds"] == builds(out), "wrong build digests")
    check_host(meta["model"], meta["cpus"], dry)
    for arm in panels.ARMS:
        require(
            sha(run / "bin" / arm) == meta["builds"][arm[-1]],
            "last executable mismatch",
        )
    layout = read(run / "layout.json")
    layout_ok(layout)
    require(
        layout == {x: list(m3a.branches(out / "build" / x)) for x in FLAGS},
        "layout does not match built child",
    )
    require(not (run / "stopped.txt").exists(), "interrupted attempt")
    timeline = read(out / "timeline.json")
    require(
        read(out / "first-batch.json") == dict(id=out.name, first_batch=timeline["first_batch"]),
        "attempt boundary mismatch",
    )
    batches = rows(run / "batches.jsonl")
    machine_record(out, meta, batches, timeline)
    return judge(
        plan,
        dry,
        builds=meta["builds"],
        cpus=meta["cpus"],
        exact=rows(run / "exactness.jsonl"),
        samples=rows(run / "samples.jsonl"),
        batches=batches,
        complete=(run / "complete.txt").read_text(),
        timeline=timeline,
    )


def reports(result):
    return {
        "report.json": json.dumps(result, indent=1) + "\n",
        "report.md": m3a.markdown(result) + "\n",
        "outcome.txt": result["outcome"] + "\n",
    }


def replay(out, dry):
    require(
        (out / "SHA256SUMS").read_text() == files(out),
        "incomplete receipt or digest mismatch",
    )
    require(
        (out / "exit-status.txt").read_text() == "0\n",
        "incomplete or timed-out attempt",
    )
    require(
        read(out / "timeline.json")["elapsed"]
        <= read(out / "scored.json")["elapsed"]
        <= FULL["budget_seconds"],
        "late score",
    )
    result = score_run(out, dry)
    require(
        result["outcome"] in (out / "console.log").read_text().splitlines(),
        "missing console outcome",
    )
    for name, text in reports(result).items():
        require((out / name).read_text() == text, "score mismatch in " + name)
    print(result["outcome"])


def write(path, value):
    with path.open("x") as f:
        json.dump(value, f, indent=1)
        f.write("\n")


def prepare(out, dry):
    clean_environment()
    who = identity(dry)
    env = {**os.environ, "LC_ALL": "C"}

    def capture(*cmd):
        return subprocess.check_output(cmd, cwd=ROOT, text=True, env=env)

    compiler = capture("rustup", "which", "rustc").strip()
    version = capture("rustc", "-vV")
    require(capture(compiler, "-vV") == version, "inconsistent toolchain")
    require(version.startswith("rustc 1.99.1 "), "wrong toolchain")
    (out / "toolchain.txt").write_text(
        version
        + capture("cargo", "-V")
        + capture("rustup", "show", "active-toolchain")
        + f"compiler: {compiler}\n"
    )
    model = next(
        s.split(":", 1)[1].strip()
        for s in Path("/proc/cpuinfo").read_text().splitlines()
        if s.startswith("model name")
    )
    cpus = m3a.run.cpu_list(m3a.run.read(m3a.run.CPU + "online"))
    check_host(model, cpus, dry)
    if not dry:
        require(
            sorted(os.sched_getaffinity(0)) == cpus
            and m3a.run.quota() == "unlimited"
            and m3a.run.clock_mhz(cpus),
            "restricted or unobservable i9",
        )
    (out / "lscpu.txt").write_text(capture("lscpu"))
    write(out / "machine.json", m3a.run.machine(cpus))

    def python(script, *args):
        subprocess.run([sys.executable, "-I", script, *args], cwd=ROOT, env=env, check=True)

    python("bench/qual_corpus.py", "fetch", CORPUS, "wd-64", "wd-256", "source", "binary")
    python("research/w5_candidate/scripts/w5_corpus.py", "fetch", CORPUS, "heldout-docs")
    for name, digest in inputs(FULL).items():
        require(sha(CORPUS / name) == digest, "wrong compressed input")
    (out / "build").mkdir()
    temp = TARGET / "builds" / out.name
    temp.mkdir(parents=True)
    for tag, flags in FLAGS.items():
        dest = temp / tag
        with (out / f"build-{tag}.txt").open("x") as log:
            subprocess.run(
                [
                    "cargo",
                    "build",
                    "-v",
                    "--release",
                    "--locked",
                    "--manifest-path",
                    "bench/physical_m3a/child/Cargo.toml",
                    "--target-dir",
                    dest,
                ],
                cwd=ROOT,
                env={**env, "RUSTFLAGS": flags},
                stderr=log,
                check=True,
            )
        shutil.copy2(dest / "release/child", out / "build" / tag)
    meta = dict(
        id=out.name,
        dry=dry,
        cpus=cpus,
        model=model,
        files=inputs(FULL),
        source=who,
        builds=builds(out),
    )
    write(out / "attempt.json", meta)
    for suite in (
        "physical/test_physical.py",
        "physical_w5/test_w5.py",
        "physical_m3a/test_m3a.py",
        "physical_fresh/test_receipt.py",
        "physical_fresh/test_wrapper.py",
    ):
        python("bench/" + suite)


def measure(out, dry, start):
    plan = DRY if dry else FULL
    check_plan(plan, dry)
    deadline = start + plan["budget_seconds"]
    run = out / "run"
    (run / "bin").mkdir(parents=True)
    write(run / "plan.json", plan)
    layout = {x: list(m3a.branches(out / "build" / x)) for x in FLAGS}
    write(run / "layout.json", layout)
    layout_ok(layout)

    ends = []

    class Runner(m3a.run.Runner):
        children = 0
        first = None

        def child(self, p, arm, env=None, how=None):
            row = super().child(p, arm, env, how)
            self.children += 1
            try:
                check_child(p, arm, row, bool(env))
            except Exception:
                write(
                    run / "failed-child.json",
                    dict(panel=panels.name(p), arm=arm, **row),
                )
                raise
            return row

        def batch(self, p, index):
            if self.first is None:
                self.first = time.monotonic() - start
                marker = dict(id=out.name, first_batch=self.first)
                if not dry:
                    # This materialized attempt is spent even if the first batch fails.
                    write(TARGET / "spent.json", marker)
                write(out / "first-batch.json", marker)
            super().batch(p, index)
            ends.append(time.monotonic() - start)

    seconds = deadline - time.monotonic()
    require(seconds > 0, "preparation exhausted budget")
    runner = Runner(
        SimpleNamespace(out=str(run), bin=str(out / "build"), corpora=str(CORPUS), seconds=seconds),
        plan,
    )
    runner.deadline = deadline
    try:
        affinity = sorted(os.sched_getaffinity(0))
        require(affinity == runner.cpus, "restricted runner")
        runner.run()
        runner.left()
    except BaseException as exc:
        (run / "stopped.txt").write_text(str(exc) + "\n")
        raise
    finally:
        runner.samples.close()
        runner.batches.close()
        runner.spinner.close()
    write(
        out / "timeline.json",
        dict(
            first_batch=runner.first,
            affinity=affinity,
            batch_ends=ends,
            elapsed=time.monotonic() - start,
            waited=runner.waited,
            children=runner.children,
        ),
    )
    result = score_run(out, dry)
    require(time.monotonic() < deadline, "time ceiling reached before score")
    for name, text in reports(result).items():
        (out / name).write_text(text)
    print(result["outcome"], flush=True)
    write(out / "scored.json", dict(elapsed=time.monotonic() - start))
    require(time.monotonic() < deadline, "time ceiling reached during report")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["digest", "plan", "check", "attempt", "replay", "seal"])
    parser.add_argument("directory", type=Path, nargs="?")
    parser.add_argument("--dry", action="store_true")
    parser.add_argument("--start", type=float)
    a = parser.parse_args()
    if a.action == "digest":
        print(machinery())
    elif a.action == "plan":
        print(json.dumps(DRY if a.dry else FULL, indent=1))
    elif a.action == "check":
        print(json.dumps(identity(a.dry)))
    elif not a.directory:
        parser.error("supply an attempt directory")
    elif a.action == "seal":
        with (a.directory / "SHA256SUMS").open("x") as f:
            f.write(files(a.directory))
    elif a.action == "replay":
        replay(a.directory, a.dry)
    else:
        out = a.directory.resolve()
        require(
            out.parent == TARGET and re.fullmatch(r"\d{8}T\d{6}Z", out.name),
            "fresh timestamped directory required",
        )
        require(
            out.is_dir() and set(out.iterdir()) <= {out / "console.log"},
            "attempt directory already used",
        )
        require(
            a.start is not None and 0 <= time.monotonic() - a.start < FULL["budget_seconds"],
            "missing or expired budget",
        )
        require(a.dry or not (TARGET / "spent.json").exists(), "physical attempt spent")
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
        prepare(out, a.dry)
        measure(out, a.dry, a.start)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Measure for the timing model: builds, counted work, traces and plain times.

    measure.py build  WORK CRATE            the published crate's two programs, and the traced copy
    measure.py count  WORK FILES_DIR OUT    the work in every file, with nothing timed
    measure.py probe  WORK FILES_DIR OUT    one chunk at a time, one thread: price files only
    measure.py trace  WORK FILES_DIR OUT    timelines: price files only
    measure.py time   WORK FILES_DIR OUT --role price|heldout    the published crate's own time

A held-out file is never probed or traced, and `time --role heldout` refuses to run unless the
forecast is committed. Times are in nanoseconds.
"""

import argparse
import gzip
import hashlib
import json
import lzma
import os
import random
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CRATE = os.environ.get("TIMING_CRATE", "0.1.6")  # (which release: its files' roles, and how its work is counted)
_files = json.loads((HERE / "files.json").read_text())
FILES = {n: f | {"role": _files["roles"][CRATE].get(n, "unused")} for n, f in _files["files"].items()}
CONTRACTS = ("fresh", "stream", "cli")
WORKERS = (1, 2, 4, 10, 20)
LONG, SMALL_FROM = 6 << 20, 10  # (src/lib.rs: 256 KiB chunks from 10 threads and 6 MiB)
ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}


def chunk_kib(name, workers):
    return 256 if workers >= SMALL_FROM and FILES[name]["gzip_bytes"] >= LONG else 1024


def names(role):
    return [n for n, f in FILES.items() if f["role"] in ((role,) if role else ("price", "heldout"))]


def check_files(where, role=None):
    for n in names(role):
        h = hashlib.sha256((where / f"{n}.gz").read_bytes()).hexdigest()
        if h != FILES[n]["gzip_sha256"]:
            sys.exit(f"{n}: wrong digest")


def run(*cmd, **kw):
    return subprocess.run([str(c) for c in cmd], check=True, **kw)


def build(work, crate, counters=False):
    sys.path.insert(0, str(HERE / "trace"))
    import instrument

    env = os.environ | {"RUSTFLAGS": "-C target-cpu=x86-64-v3"}
    work.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        version = instrument.instrument(crate, tmp / "traced")
        cargo = ["cargo", "build", "--release", "--manifest-path"]
        run(
            *cargo, tmp / "traced/Cargo.toml", "--bin", "traced", "--target-dir", tmp / "a", env=env
        )
        shutil.copy(tmp / "a/release/traced", work / "traced")
        if counters:
            instrument.instrument(crate, tmp / "counting", counters=True)
            run(*cargo, tmp / "counting/Cargo.toml", "--bin", "traced", "--target-dir", tmp / "c", env=env)
            shutil.copy(tmp / "c/release/traced", work / "traced-pmc")
            shutil.copy(tmp / "counting/Cargo.lock", work / "counting-Cargo.lock")
        with tarfile.open(crate) as tar:
            tar.extractall(tmp, filter="data")
        run(
            *cargo,
            tmp / f"upigz-{version}/Cargo.toml",
            "--locked",
            "--target-dir",
            tmp / "b",
            env=env,
        )
        out = tmp / "b/release"
        shutil.copy(out / "upigz", work / "upigz")
        run(
            "rustc",
            "--edition=2021",
            "-O",
            "-C",
            "target-cpu=x86-64-v3",
            "-C",
            "lto=fat",
            "-C",
            "codegen-units=1",
            "-L",
            f"dependency={out}/deps",
            "--extern",
            f"upigz={out}/libupigz.rlib",
            ROOT / "bench/scaling/driver.rs",
            "-o",
            work / "upigz-api",
            env=env,
        )
        run("gcc", "-O2", ROOT / "bench/compete/launch.c", "-o", work / "launch")
    print("built", version)


def probe_text(text):
    head, scans, *rows = text.splitlines()
    chunk, starts, kept, recovered, size, several = map(int, head.split())
    rows = [list(map(int, r.split())) for r in rows]
    return {
        "chunk": chunk,
        "starts": starts,
        "kept": kept,
        "recovered": recovered,
        "several": several,
        "out": size,
        "scans": list(map(int, scans.split())),
        "chunks": rows[:kept],
        "segments": rows[kept:],
    }


def probe(work, where, out, role, reps):
    """Both chunk sizes, for every file that uses them."""
    got = {}
    for n in names(role):
        for kib in sorted({chunk_kib(n, w) for w in WORKERS}):
            text = run(
                work / "traced",
                where / f"{n}.gz",
                kib,
                "probe",
                reps,
                capture_output=True,
                text=True,
            ).stdout
            p = probe_text(text)
            if p["out"] != FILES[n]["decoded_bytes"]:
                sys.exit(f"{n}: the probe decoded {p['out']} bytes")
            got[f"{n}/{kib}"] = p
            print(n, kib, p["kept"], "chunks", flush=True)
    write(out, {"reps": reps, "fields": fields(), "files": got})


def fields():
    src = (HERE / "trace/probe.rs").read_text()
    return src.split('FIELDS: &str = "')[1].split('"')[0].replace("\\", " ").split()


def write(out, data):
    text = json.dumps(data, separators=(",", ":")) + "\n"
    if out.suffix == ".xz":
        out.write_bytes(lzma.compress(text.encode()))
    elif out.suffix == ".gz":
        with open(out, "wb") as f, gzip.GzipFile(fileobj=f, mode="wb", mtime=0, filename="") as g:
            g.write(text.encode())
    else:
        out.write_text(text)


def pack(events):
    """Columns, with each start as the step from the one before and each end as a length."""
    rows, was = [], 0
    for stage, thread, ident, t0, t1, *aux in events:
        rows.append([stage, thread, ident, t0 - was, t1 - t0, *aux])
        was = t0
    return [list(c) for c in zip(*rows)]


def unpack(columns):
    rows, was = [list(r) for r in zip(*columns)], 0
    for r in rows:
        r[3] += was
        r[4] += r[3]
        was = r[3]
    return rows


def trace(work, where, out, rounds, only):
    """Each timeline beside a plain run of the same cell, in a shuffled order."""
    rng, rows = random.Random(20270101), []
    with tempfile.TemporaryDirectory() as tmp:
        dest = Path(tmp) / "t"
        for rnd in range(rounds):
            cells = [(n, c, w) for n in only or names("price") for c in CONTRACTS for w in WORKERS]
            rng.shuffle(cells)
            for n, c, w in cells:
                r = run(
                    work / "launch",
                    "/dev/null",
                    Path(tmp) / "err",
                    work / "traced",
                    where / f"{n}.gz",
                    w,
                    c,
                    dest,
                    stdout=subprocess.PIPE,
                    text=True,
                    env=ENV,
                ).stdout
                head, *events = dest.read_text().splitlines()
                rows.append(
                    {
                        "file": n,
                        "contract": c,
                        "workers": w,
                        "round": rnd,
                        "wall": int(r.split()[1]),
                        "head": list(map(int, head.split())),
                        "events": pack([list(map(int, e.split())) for e in events]),
                    }
                )
                rows[-1]["plain"] = plain(work, where, n, c, w)
    write(
        out,
        {"rounds": rounds, "head": ["size", "call", "drop", "load", "freed", "main"], "runs": rows},
    )
    print(len(rows), "timelines")


def plain(work, where, n, c, w):
    """One run of the published crate: [time by the contract's clock, processor time, peak RSS KiB]."""
    gz = where / f"{n}.gz"
    cmd = [work / "upigz", "-p", w, gz] if c == "cli" else [work / "upigz-api", gz, w, c, "sample"]
    with tempfile.NamedTemporaryFile("r") as err:
        r = run(
            work / "launch", "/dev/null", err.name, *cmd, stdout=subprocess.PIPE, text=True, env=ENV
        ).stdout
        code, wall, cpu, rss = map(int, r.split())
        said = open(err.name).read()
    if code or (c == "cli") != (not said):
        sys.exit(f"{cmd}: exit {code}, {said!r}")
    if c != "cli":
        size, wall = map(int, said.split())
        if size != FILES[n]["decoded_bytes"]:
            sys.exit(f"{cmd}: {size} bytes")
    return [wall, cpu * 1000, rss]


def verify(work, where, role):
    """Exact output from every cell, before any of them is timed."""
    for n in names(role):
        for c in CONTRACTS:
            for w in WORKERS:
                gz = where / f"{n}.gz"
                cmd = (
                    [work / "upigz", "-p", w, gz]
                    if c == "cli"
                    else [work / "upigz-api", gz, w, c, "check"]
                )
                with subprocess.Popen([str(x) for x in cmd], stdout=subprocess.PIPE) as p:
                    h = hashlib.file_digest(p.stdout, "sha256").hexdigest()
                if p.returncode or h != FILES[n]["decoded_sha256"]:
                    sys.exit(f"{n} {c} {w}: wrong output")
                if c != "fresh":  # (the traced copy has nowhere to put a fresh vector)
                    cmd = [work / "traced", gz, w, c, os.devnull]
                    with subprocess.Popen([str(x) for x in cmd], stdout=subprocess.PIPE) as p:
                        h = hashlib.file_digest(p.stdout, "sha256").hexdigest()
                    if p.returncode or h != FILES[n]["decoded_sha256"]:
                        sys.exit(f"{n} {c} {w}: wrong output from the traced copy")
    print("exact:", len(names(role)) * len(CONTRACTS) * len(WORKERS), "cells", flush=True)


def time(work, where, out, role, rounds, forecast, frozen=None):
    """`frozen` names a forecast made in the same run (i9.py), in place of one that is on origin."""
    commit = frozen
    if role == "heldout" and not frozen:
        if not forecast:
            sys.exit("held-out files are timed only against a committed --forecast")
        commit = committed(forecast)
    verify(work, where, role)
    rng, rows = random.Random(f"{role}/20270101"), []
    cells = [(n, c, w) for n in names(role) for c in CONTRACTS for w in WORKERS]
    for rnd in range(rounds + 1):  # (round 0 warms up, and isn't kept)
        rng.shuffle(cells)
        for n, c, w in cells:
            r = plain(work, where, n, c, w)
            if rnd:
                rows.append([n, c, w, rnd, *r])
        print("round", rnd, flush=True)
    write(
        out,
        {
            "role": role,
            "rounds": rounds,
            "forecast_commit": commit,
            "columns": ["file", "contract", "workers", "round", "ns", "cpu_ns", "rss_kib"],
            "rows": rows,
        },
    )


def committed(path):
    """The commit on origin that holds exactly this forecast."""
    git = lambda *a: subprocess.run(
        ["git", "-C", str(ROOT), *a], capture_output=True, text=True, check=True
    ).stdout.strip()
    rel = Path(path).resolve().relative_to(ROOT).as_posix()
    commit = git("log", "-1", "--format=%H", "--", rel)
    if not commit or git("rev-parse", f"{commit}:{rel}") != git("hash-object", rel):
        sys.exit(f"{rel} isn't committed as it stands")
    if not git("branch", "-r", "--contains", commit):
        sys.exit(f"{commit} isn't pushed")
    return commit


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("what", choices=("build", "count", "probe", "trace", "time"))
    ap.add_argument("work", type=Path)
    ap.add_argument("where", type=Path)
    ap.add_argument("out", type=Path, nargs="?")
    ap.add_argument("--role", choices=("price", "heldout"))
    ap.add_argument("--rounds", type=int, default=7)
    ap.add_argument("--forecast")
    ap.add_argument("--only", nargs="*")
    a = ap.parse_args()
    if a.what == "build":
        return build(a.work, a.where)
    check_files(a.where, a.role if a.what == "time" else None if a.what == "count" else "price")
    if a.what == "count":
        probe(a.work, a.where, a.out, None, 0)
    elif a.what == "probe":
        probe(a.work, a.where, a.out, "price", 3)
    elif a.what == "trace":
        trace(a.work, a.where, a.out, a.rounds, a.only)
    else:
        time(a.work, a.where, a.out, a.role, a.rounds, a.forecast)


if __name__ == "__main__":
    main()

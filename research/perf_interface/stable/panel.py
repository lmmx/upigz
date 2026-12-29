"""Fresh-process VM panel and offline validation. No workstation collection command."""

import argparse
import hashlib
import fcntl
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from dataclasses import replace
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import interface as spec
from interface import old, require, canon, order, SOURCES, CLOCKS

FILES = [
    *SOURCES.values(),
    "cpu/trial.py",
    "signal/check.py",
    "audit39.py",
    "interface.py",
    "panel.py",
    "VALIDATION.md",
    "../independent_i9/recipe.py",
]


def inputs():
    return {f: old.sha(HERE / f) for f in FILES}


def build(path):
    for name, src in SOURCES.items():
        subprocess.run(["gcc", *old.FLAGS, HERE / src, "-o", path / name], check=True)
    return {k: old.sha(path / k) for k in SOURCES}


def machine():
    model = next(
        s.split(":", 1)[1].strip()
        for s in Path("/proc/cpuinfo").read_text().splitlines()
        if s.startswith("model name")
    )
    return dict(
        model=model,
        cpus=sorted(os.sched_getaffinity(0)),
        kernel=platform.release(),
        quota=old.text("/sys/fs/cgroup/cpu.max"),
        page=os.sysconf("SC_PAGE_SIZE"),
        thp=old.text("/sys/kernel/mm/transparent_hugepage/enabled"),
    )


def check_machine(m):
    require(
        "AMD EPYC" in m["model"]
        and m["cpus"][:4] == list(range(4))
        and m["quota"] == "400000 100000"
        and m["page"] == 4096
        and m["thp"] == "always [madvise] never"
        and m["kernel"],
        "analysis VM only",
    )


def counters():
    d = dict(s.split() for s in old.text("/sys/fs/cgroup/cpu.stat").splitlines())
    return [time.monotonic_ns(), int(d["nr_throttled"]), int(d["throttled_usec"])]


def write(path, obj):
    with path.open("x") as f:
        print(canon(obj), file=f)


def collect(out):
    m = machine()
    check_machine(m)
    require(
        not old.git("status", "--porcelain", "--", *[str(HERE / f) for f in FILES]),
        "uncommitted sources",
    )
    out.mkdir()
    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfarbench", "a") as lock:
        bins = build(Path(tmp))
        meta = dict(
            vm=m,
            sources=inputs(),
            revision=old.git("rev-parse", "HEAD"),
            compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
            flags=old.FLAGS,
            binaries=bins,
        )
        write(out / "manifest.json", meta)
        fcntl.flock(lock, fcntl.LOCK_EX)
        with (out / "raw.jsonl").open("x") as f:

            def emit(*fields):
                print(canon(fields), file=f, flush=True)

            for b in range(24):
                require(machine() == m, "host drift")
                emit(b, counters())
                for c, arm in order(b, False):
                    args = c.args(arm, [])
                    before = time.monotonic_ns()
                    result = subprocess.check_output(
                        [Path(tmp) / c.family, *args], timeout=20, text=True
                    )
                    elapsed = time.monotonic_ns() - before
                    raw = (
                        json.loads(result) if c.family == "cpu" else list(map(int, result.split()))
                    )
                    emit(b, c.key(), arm, args, raw, elapsed)
                emit(b, counters())
                print("block", b, flush=True)
    write(out / "complete.json", {k: old.sha(out / k) for k in ("manifest.json", "raw.jsonl")})
    write(out / "review.json", replay(out))


def tests(data, invalid=frozenset()):
    """Dimensionless, predeclared identities. No price extraction or training."""
    results = {}

    def series(c, metric):
        return [r["run"][metric] for r in data[c, "A"]]

    for c in spec.vm_cases():
        if c.family == "queue" and c.count == 9600:
            base = replace(c, count=6400)
        elif c.family == "cache" and c.seed == 6102:
            base = replace(c, count=spec.STEPS, seed=6101)
        elif c.family == "mix" and c.tours:
            base = replace(c, tours=0)
        else:
            continue
        for metric in CLOCKS:
            label = c.key() + "/" + metric
            if base in invalid or c in invalid:
                results[label] = None
                continue
            ref, target = series(base, metric), series(c, metric)
            if c.family == "mix":
                width = 1 if c.mode == "single" else c.n
                chain = spec.Case("cache", spec.BACKING, width, 128, spec.STEPS, seed=6101)
                if chain in invalid:
                    results[label] = None
                    continue
                chase = series(chain, metric)
                # Team chamber assumes one ready job per lane, even at the drain.
                fraction = c.tours * 2048 * c.count / (width * spec.STEPS)
                delta = [fraction * z for z in chase]
            else:
                delta = [x / 2 for x in ref]
            if min(ref + target) <= 0:
                results[label] = None
                continue
            residual = [(a + d - t) / t for a, d, t in zip(ref, delta, target, strict=True)]
            pairs = sorted((a + b) / 2 for a, b in zip(residual[::2], residual[1::2], strict=True))
            results[label] = dict(
                relative_residual=(median(ref) + median(delta)) / median(target) - 1,
                mirror=[pairs[2], median(pairs), pairs[9]],
                positive=sum(b > a for a, b in zip(ref, target, strict=True)),
            )
    return results


def read(path):
    raw = path.read_text()
    obj = json.loads(raw)
    require(canon(obj) + "\n" == raw, "encoding")
    return obj


def replay(out):
    meta = read(out / "manifest.json")
    check_machine(meta["vm"])
    require(
        meta["sources"] == inputs()
        and meta["flags"] == old.FLAGS
        and set(meta["binaries"]) == set(SOURCES)
        and meta["compiler"].startswith("gcc ")
        and all(re.fullmatch("[0-9a-f]{64}", d) for d in meta["binaries"].values())
        and re.fullmatch("[0-9a-f]{40}", meta["revision"]),
        "source or build",
    )
    for f, digest in inputs().items():
        path = (HERE / f).resolve().relative_to(old.ROOT)
        content = subprocess.check_output(
            ["git", "show", f"{meta['revision']}:{path}"], cwd=old.ROOT
        )
        require(hashlib.sha256(content).hexdigest() == digest, "revision mismatch")
    invalid = set()
    require(
        read(out / "complete.json")
        == {k: old.sha(out / k) for k in ("manifest.json", "raw.jsonl")},
        "completion",
    )
    data, errors, throttle, durations = defaultdict(list), [], [], []
    with (out / "raw.jsonl").open() as f:

        def take():
            line = f.readline()
            obj = json.loads(line)
            require(line == canon(obj) + "\n", "raw encoding")
            return obj

        previous = [0] * 3

        def boundary(b, before):
            index, counters = take()
            require(
                type(index) is int
                and index == b
                and len(counters) == 3
                and all(type(x) is int and x >= y for x, y in zip(counters, before, strict=True)),
                "block boundary",
            )
            return counters

        for b in range(24):
            start = boundary(b, previous)
            total = 0
            for c, arm in order(b, False):
                index, label, a, args, raw, elapsed = take()
                require(
                    canon([index, label, a, args]) == canon([b, c.key(), arm, c.args(arm, [])])
                    and type(elapsed) is int
                    and elapsed > 0,
                    "sample order",
                )
                total += elapsed
                try:
                    parsed = c.parse(arm, [], raw)
                    require(sum(r["mono"] for r in parsed.values()) <= elapsed, "enclosing wall")
                    data[c, arm].append(parsed)
                except ValueError as exc:
                    data[c, arm].append(None)
                    invalid.add(c)
                    errors.append([b, label, arm, str(exc)])
            previous = boundary(b, start)
            durations.append(previous[0] - start[0])
            require(0 < total <= durations[-1], "elapsed")
            if previous[1:] != start[1:]:
                throttle.append(b)
        require(not f.read(), "extra samples")
    result = dict(
        scope="VM diagnostics only",
        calibration={},
        paired={},
        errors=errors,
        throttled=throttle,
        block_ns=durations,
        quality_pass=False,
    )
    result.update(spec.assess(data, False, invalid))
    result["identities"] = tests(data, invalid)
    result["quality_pass"] &= not throttle
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["vm", "check"])
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    if args.action == "vm":
        collect(args.out)
    result = replay(args.out)
    require(canon(read(args.out / "review.json")) == canon(result), "review mismatch")
    print("VM replay matched", "quality_pass", result["quality_pass"])
    print("errors", result["errors"], "throttled", result["throttled"])
    for failure in result.get("failures", []):
        print(failure)
    print("No calibration")


if __name__ == "__main__":
    main()

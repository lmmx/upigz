"""VM-only clock experiment and reusable parser for the C probe. No decoder."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import resource
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
FLAGS = ["-O2", "-std=gnu11", "-pthread", "-Wall", "-Wextra", "-Werror"]
SHORT = 1 << 17
LONG = 1 << 21
SCALARS = (
    "wall mono cpu usage minor major voluntary involuntary "
    "issuer loops threads product jobs parked"
).split()
ARRAYS = ["spans", "entry", "leave", "processors"]


def require(condition, field):
    if not condition:
        raise ValueError(field)


def validate(row, boundary, observer, iterations, waves, workers, lanes):
    """Validate one raw response, including redundant counts and end clocks."""
    require(boundary in ("raw", "yield", "park"), "boundary")
    require(observer in ("plain", "exit", "both"), "observer")
    require(type(iterations) is int and 4096 <= iterations <= 1 << 24, "iterations")
    require(type(workers) is int and 0 <= workers <= 20, "workers")
    require(type(waves) is int and 1 <= waves <= 64, "waves")
    require(workers or boundary != "park", "cannot park caller")
    n = max(1, workers)
    lanes = list(lanes)
    require(
        len(lanes) == n
        and all(type(x) is int and 0 <= x < 1024 for x in lanes)
        and len(set(lanes)) == n,
        "lanes",
    )
    require(type(row) is dict and set(row) == set(SCALARS + ARRAYS), "fields")
    count = n * waves
    for field in ARRAYS:
        require(type(row[field]) is list and len(row[field]) == count, field)
    for field in SCALARS + ARRAYS:
        for x in row[field] if field in ARRAYS else [row[field]]:
            require(type(x) is int and 0 <= x < 1 << 64, field)
    require(row["jobs"] == count and row["processors"] == lanes * waves, "placement")
    require(row["parked"] == (count if boundary == "park" else 0), "park count")
    require(row["product"] == pow(3, 4 * iterations, 1 << 64), "product")
    require(row["major"] == 0, "major fault")
    require(min(row[k] for k in ("wall", "mono", "cpu", "usage", "issuer")) > 0, "zero")
    require(row["usage"] % 1000 == 0, "usage precision")
    require(abs(row["wall"] - row["mono"]) <= 3000 + 0.01 * row["wall"], "clocks")
    require(
        min(row["spans"]) > 0
        and sum(row["spans"]) == row["loops"] <= n * row["wall"]
        and sum(max(row["spans"][j : j + n]) for j in range(0, count, n)) <= row["wall"],
        "loop coverage",
    )
    for start, stop in zip(row["entry"], row["leave"], strict=True):
        require(bool(start) == (observer == "both"), "entry")
        require(stop > start if observer != "plain" else stop == 0, "leave")
    delta = sum(row["leave"]) - sum(row["entry"]) if observer == "both" else 0
    require(row["threads"] == delta, "thread sum")
    return row


def cells():
    for n in (0, 1, 4):
        for it, waves in [(SHORT, 2), (LONG, 2)] + ([(SHORT, 8)] if n == 4 else []):
            for boundary in (["raw", "yield", "park"] if n else ["raw", "yield"]):
                for obs in ("plain", "replica", "exit", "both"):
                    yield (boundary, obs, it, waves, n)


def canon(obj):
    return json.dumps(obj, sort_keys=True, allow_nan=False, separators=(",", ":"))


def order(block):
    def key(cell):
        return hashlib.sha256(canon([87619, block // 2, cell]).encode()).digest()

    return sorted(cells(), key=key, reverse=bool(block % 2))


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def identity():
    return {p: digest(HERE / p) for p in ("probe.c", "trial.py", "PLAN.md")}


def child_cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((r.ru_utime + r.ru_stime) * 1e6)


def throttle():
    d = dict(line.split() for line in Path("/sys/fs/cgroup/cpu.stat").read_text().splitlines())
    return [int(d["nr_throttled"]), int(d["throttled_usec"])]


def collect(binary, output):
    model = next(
        s.split(":", 1)[1].strip()
        for s in Path("/proc/cpuinfo").read_text().splitlines()
        if s.startswith("model name")
    )
    quota = Path("/sys/fs/cgroup/cpu.max").read_text().strip()
    cpus = sorted(os.sched_getaffinity(0))
    require(
        "AMD EPYC" in model and quota == "400000 100000" and len(cpus) >= 4,
        "analysis VM required",
    )
    subprocess.run(["gcc", *FLAGS, "probe.c", "-o", binary], cwd=HERE, check=True)
    header = dict(
        sources=identity(),
        binary=digest(binary),
        compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
        kernel=platform.release(),
        model=model,
        quota=quota,
        cpus=cpus,
    )
    with gzip.open(output, "xt", encoding="ascii") as stream:
        def emit(obj):
            print(canon(obj), file=stream)

        emit(header)
        for block in range(24):
            start = time.monotonic_ns()
            before = throttle()
            for cell in order(block):
                boundary, obs, it, waves, n = cell
                observer = "plain" if obs == "replica" else obs
                args = [binary, boundary, observer, it, waves, n, *cpus[: max(1, n)]]
                first = child_cpu()
                record = subprocess.check_output(list(map(str, args)), timeout=10)
                child = (child_cpu() - first) * 1000
                # Preserve every observation even if quality checks will fail.
                emit([block, cell, child, json.loads(record)])
            emit([block, time.monotonic_ns() - start, before, throttle()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    with tempfile.TemporaryDirectory() as tmp:
        collect(Path(tmp) / "probe", parser.parse_args().output)

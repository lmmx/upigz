"""Collect the separate four-worker wave-train experiment on the VM."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

if __package__:
    from . import trial
else:
    import trial

HERE = trial.HERE
OBSERVERS = ("plain", "replica", "exit", "both")


def groups():
    for arm in ("raw", "yield", "park"):
        for it, waves in ((trial.SHORT, 64), (trial.LONG, 16)):
            yield arm, it, waves, 4


def cells():
    for arm, it, waves, workers in groups():
        for observer in OBSERVERS:
            yield arm, observer, it, waves, workers


def order(block):
    def key(value):
        return hashlib.sha256(trial.canon([87620, block // 2, value]).encode()).digest()

    result = []
    for group in sorted(groups(), key=key):
        arm, it, waves, workers = group
        for obs in sorted(OBSERVERS, key=lambda name: key([group, name])):
            result.append((arm, obs, it, waves, workers))
    return result[::-1] if block % 2 else result


def identity():
    return {**trial.identity(), **{p: trial.digest(HERE / p) for p in ("TRAINS.md", "trains.py")}}


def collect(binary, output):
    model = next(
        s.split(":", 1)[1].strip()
        for s in Path("/proc/cpuinfo").read_text().splitlines()
        if s.startswith("model name")
    )
    quota = Path("/sys/fs/cgroup/cpu.max").read_text().strip()
    cpus = sorted(os.sched_getaffinity(0))
    trial.require(
        "AMD EPYC" in model and quota == "400000 100000" and len(cpus) >= 4,
        "analysis VM required",
    )
    subprocess.run(["gcc", *trial.FLAGS, "probe.c", "-o", binary], cwd=HERE, check=True)
    header = dict(
        sources=identity(),
        binary=trial.digest(binary),
        compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
        kernel=platform.release(),
        model=model,
        quota=quota,
        cpus=cpus,
    )
    with gzip.open(output, "xt", encoding="ascii") as stream:
        def emit(obj):
            print(trial.canon(obj), file=stream)

        emit(header)
        for block in range(24):
            start = time.monotonic_ns()
            before = trial.throttle()
            for cell in order(block):
                boundary, obs, it, waves, n = cell
                observer = "plain" if obs == "replica" else obs
                args = [binary, boundary, observer, it, waves, n, *cpus[:n]]
                first = trial.child_cpu()
                record = subprocess.check_output(list(map(str, args)), timeout=10)
                child = (trial.child_cpu() - first) * 1000
                emit([block, cell, child, json.loads(record)])
            emit([block, time.monotonic_ns() - start, before, trial.throttle()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    with tempfile.TemporaryDirectory() as tmp:
        collect(Path(tmp) / "probe", parser.parse_args().output)

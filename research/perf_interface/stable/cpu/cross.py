"""Collect once per new path on the analysis VM. Replay is separate."""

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
ARMS = "ABEX"
CELLS = [(schedule, it, waves) for schedule in ("grouped", "crossed")
         for it, waves in [(trial.SHORT, 24), (trial.LONG, 4)]]


def identity():
    return {**trial.identity(), **{p: trial.digest(HERE / p) for p in ("CROSS.md", "cross.c", "cross.py")}}


def rank(block, value):
    return hashlib.sha256(trial.canon([87621, block // 2, value]).encode()).digest()


def order(block):
    return sorted(CELLS, key=lambda c: rank(block, c), reverse=bool(block % 2))


def pattern(block, cell):
    schedule, it, waves = cell
    labels = sorted(ARMS, key=lambda arm: rank(block, [it, waves, arm]))
    if schedule == "grouped":
        seq = "".join(a * 8 for a in labels)
    else:
        seq = "".join(labels[int(i)] for i in "0132120323103021") * 2
    return seq[::-1] if block % 2 else seq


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
    subprocess.run(["gcc", *trial.FLAGS, "cross.c", "-o", binary], cwd=HERE, check=True)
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
            for cell in order(block):
                _, it, waves = cell
                arms = pattern(block, cell)
                args = list(map(str, [binary, it, waves, arms, *cpus[:4]]))
                with tempfile.TemporaryFile() as f:
                    before, start, first = trial.throttle(), time.monotonic_ns(), trial.child_cpu()
                    subprocess.run(args, stdout=f, timeout=20, check=True)
                    cpu = (trial.child_cpu() - first) * 1000
                    wall, after = time.monotonic_ns() - start, trial.throttle()
                    f.seek(0)
                    rows = [json.loads(line) for line in f]
                emit([block, cell, arms, wall, cpu, before, after, rows])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    with tempfile.TemporaryDirectory() as tmp:
        collect(Path(tmp) / "cross", parser.parse_args().output)

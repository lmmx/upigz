"""Offline signal experiment, not a calibration. Python 3.10+ and Linux x86-64."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "probe.c"
FLAGS = "-std=gnu11 -O2 -pthread -Wall -Wextra -Werror".split()
BLOCKS = 24
WORKERS = 20
LANES = [0, 1, 2, 3]
K = 4096
# (policy, number of fresh pools within one logical observation, jobs, warm)
ARMS = {
    "short": ("signal", 1, 800, 200),
    "cold": ("signal", 1, 6400, 0),
    "reset": ("signal", 4, 1600, 200),
    "steady": ("signal", 1, 6400, 800),
    "direct": ("direct", 1, 6400, 800),
    "broadcast": ("broadcast", 1, 6400, 800),
}
OBS = {"a": 0, "b": 0, "sparse": 1, "dense": 2}
SEED = 580521


def require(valid, text):
    if not valid:
        raise ValueError(text)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def canonical(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False)


def design():
    return dict(
        arms=ARMS, obs=OBS, blocks=BLOCKS, flags=FLAGS, workers=WORKERS,
        k=K, lanes=LANES, seed=SEED, source=sha(SOURCE), runner=sha(Path(__file__)),
    )


def order(block):
    cells = [(arm, tag) for arm in ARMS for tag in OBS
             if tag in ("a", "b") or arm in ("steady", "broadcast")]
    return sorted(
        cells, reverse=bool(block % 2),
        key=lambda c: hashlib.sha256(canonical([SEED, block // 2, c]).encode()).digest(),
    )


def arguments(cell):
    arm, tag = cell
    policy, _, count, warm = ARMS[arm]
    return list(map(str, [policy, K, WORKERS, count, warm, OBS[tag], *LANES]))


def vm():
    lines = Path("/proc/cpuinfo").read_text().splitlines()
    cpu = next(s.split(": ")[1] for s in lines if s.startswith("model name"))
    require("AMD EPYC" in cpu and any(
        "hypervisor" in s and s.startswith("flags") for s in lines
    ), "requires AMD analysis VM")
    affinity = sorted(os.sched_getaffinity(0))
    quota = Path("/sys/fs/cgroup/cpu.max").read_text().strip()
    require(affinity == [0, 1, 2, 3, 4] and quota == "400000 100000", "VM changed")
    return dict(cpu=cpu, quota=quota, affinity=affinity, kernel=platform.release(),
                gcc=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0])


def collect(path):
    host = vm()
    with tempfile.TemporaryDirectory() as d, path.open("x") as out:
        exe = Path(d) / "signal"
        subprocess.run(["gcc", *FLAGS, SOURCE, "-o", exe], check=True)

        def emit(row):
            print(canonical(row), file=out, flush=True)

        emit(dict(design=design(), host=host, exe=sha(exe)))
        start = time.monotonic_ns()
        for b in range(BLOCKS):
            with open("/tmp/cfarbench", "a") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                require(vm() == host, "VM drift")
                for cell in order(b):
                    for component in range(ARMS[cell[0]][1]):
                        line = subprocess.check_output(
                            [exe, *arguments(cell)], text=True, timeout=15
                        )
                        emit([b, *cell, component, list(map(int, line.split()))])
            print(f"{b + 1} blocks in {(time.monotonic_ns() - start) / 1e9:.1f}s", flush=True)
        emit(dict(elapsed_ns=time.monotonic_ns() - start))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fresh_output", type=Path)
    collect(parser.parse_args().fresh_output)

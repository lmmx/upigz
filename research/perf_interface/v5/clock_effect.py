"""Separate the effect of *reading* a clock from the work that it measures."""
import argparse
import csv
import itertools
import os
import random
import subprocess
import tempfile
from pathlib import Path
from statistics import median

import numpy as np

from .audit import columns
from .calibrate import host
from .cpu_clock import FLAGS
from .inputs import EVIDENCE, ROOT, read, sha, write
from .metrics import DRAWS, ci, generator
from .observe import need
from .scope_clock import child_us
from .validate_vm import cpu_stat

SOURCE = ROOT/"v5/checks/clock_effect.c"
BLOCKS, SEED = 32, 150186
MODES = ("none", "entry", "exit", "thread", "usage", "both", "process")
CASES = tuple(itertools.product((0, 1, 4), (65536, 262144, 1048576, 4194304)))
FIELDS = ("block", "mode", "workers", "loops", "wall_ns", "self_us", "process_ns",
          "loop_ns", "result", "child_us", "throttled_us")


def schedule():
    rng = random.Random(SEED)
    for b in range(BLOCKS):
        row = list(itertools.product(MODES, CASES))
        rng.shuffle(row)
        for mode, (workers, loops) in row:
            yield b, mode, workers, loops


def trial(binary, b, mode, workers, n):
    throttle = cpu_stat()["throttled_usec"]
    before = child_us()
    data = subprocess.check_output([binary, str(MODES.index(mode)), str(workers), str(n)], text=True)
    child = child_us()-before
    throttled = cpu_stat()["throttled_usec"]-throttle
    return dict(zip(FIELDS, (b, mode, workers, n, *map(int, data.split()), child, throttled), strict=True))


def contrast(x, y, indices):
    """Return the median of paired changes and an interval over shuffled blocks."""
    changes = np.asarray(x)-np.asarray(y)
    lo, hi = ci(np.median(changes[indices], axis=1))
    return float(np.median(changes)), lo, hi


def summarize(rows):
    data = {(r["workers"], r["loops"], r["mode"], r["block"]): r for r in rows}
    by = generator("clocks/paired").integers(BLOCKS, size=(DRAWS, BLOCKS))
    for workers, n in CASES:
        base = [data[workers, n, "none", b] for b in range(BLOCKS)]
        for mode in MODES:
            cells = [data[workers, n, mode, b] for b in range(BLOCKS)]
            info = dict(workers=workers, loops=n, mode=mode, samples=BLOCKS,
                        cpu_per_wall=median(1000*r["self_us"]/r["wall_ns"] for r in cells),
                        cpu_per_loop=median(1000*r["self_us"]/r["loop_ns"] for r in cells),
                        throttled=sum(r["throttled_us"] > 0 for r in cells))
            for name in ("self_us", "process_ns", "child_us", "wall_ns", "loop_ns"):
                key = name.split("_")[0]
                unit = 1e3 if name.endswith("_us") else 1e6
                values = [r[name]/unit for r in cells]
                ref = [r[name]/unit for r in base]
                info[key+"_ms"] = median(values)
                d, lo, hi = contrast(values, ref, by)
                info[key+"_change_ms"], info[key+"_lo"], info[key+"_hi"] = d, lo, hi
            yield info


def identity():
    return dict(seed=SEED, blocks=BLOCKS, flags=FLAGS, source_sha256=sha(SOURCE.read_bytes()),
                script_sha256=sha(Path(__file__).read_bytes()),
                host=read(EVIDENCE/"calibration/calibration.json")["host"])


def check(directory):
    meta, raw = read(directory/"run.json"), directory/"samples.tsv"
    need(all(meta[k] == v for k, v in identity().items()) and meta["sha256"] == sha(raw.read_bytes()),
         "changed clock experiment or samples")
    rows = []
    with raw.open(newline="") as f:
        reader = csv.DictReader(f, delimiter="\t")
        need(tuple(reader.fieldnames) == FIELDS, "unexpected clock fields")
        for key, fields in zip(schedule(), reader, strict=True):
            r = {k: v if k == "mode" else int(v) for k, v in fields.items()}
            need(tuple(r[k] for k in FIELDS[:4]) == key, "wrong order")
            need(r["result"] == pow(3, 2*r["loops"], 2**64) and min(r["wall_ns"], r["loop_ns"]) > 0,
                 "changed workload")
            rows.append(r)
    with tempfile.TemporaryDirectory() as td:
        table = Path(td)/"summary.tsv"
        columns(table, summarize(rows))
        need(table.read_bytes() == (directory/"summary.tsv").read_bytes(), "wrong clock comparison")
    print(len(rows), "clock reading trials verified", flush=True)


def collect(directory):
    meta = identity()
    need(host() == meta["host"] and "EPYC" in meta["host"]["cpu"], "original analysis VM required")
    directory.mkdir(parents=True)
    meta.update(compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
                affinity=sorted(os.sched_getaffinity(0)))
    with tempfile.TemporaryDirectory() as td:
        binary = Path(td)/"measure"
        subprocess.run([*FLAGS, SOURCE, "-o", binary], check=True)
        meta["binary_sha256"] = sha(binary.read_bytes())
        rows = [trial(binary, *key) for key in schedule()]
    raw = directory/"samples.tsv"
    columns(raw, rows)
    columns(directory/"summary.tsv", summarize(rows))
    write(directory/"run.json", dict(meta, sha256=sha(raw.read_bytes())))
    check(directory)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("collect", "check"))
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    (collect if args.action == "collect" else check)(args.directory)

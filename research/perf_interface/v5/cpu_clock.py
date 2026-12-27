"""Local post-freeze clock diagnostic. Uses integer work only, with no decoder or corpus."""
from __future__ import annotations

import argparse
import csv
import itertools
import os
import random
import statistics
import subprocess
import tempfile
from pathlib import Path

from .audit import columns
from .calibrate import host
from .inputs import EVIDENCE, read, sha, write
from .observe import need
from .validate_vm import cpu_stat

SOURCE = Path(__file__).parent/"checks/cpu.c"
FLAGS = ["gcc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-pthread"]
MODES = ("caller", "one", "four", "twice")
LENGTHS = tuple(2**n for n in range(16, 25, 2))
BLOCKS, SEED = 48, 150184
CLOCKS = ("wall_ns", "self_us", "process_ns", "thread_us", "thread_ns", "lane_wall_ns", "nivcsw", "result")
FIELDS = ("block", "mode", "loops", *CLOCKS, "throttled_us")


def schedule():
    rng = random.Random(SEED)
    for block in range(BLOCKS):
        keys = list(itertools.product(MODES, LENGTHS))
        rng.shuffle(keys)
        for mode, loops in keys:
            yield block, mode, loops


def row(block, mode, loops, fields, throttle):
    d = dict(block=block, mode=mode, loops=loops, **dict(zip(CLOCKS, fields, strict=True)),
             throttled_us=throttle)
    iterations = loops//2 if mode == "twice" else loops
    need(d["result"] == pow(3, 4*iterations, 2**64), "wrong work result")
    need(d["wall_ns"] > 0 and d["lane_wall_ns"] > 0 and d["thread_ns"] > 0, "missing work clock")
    return d


def run(binary):
    for block, mode, n in schedule():
        before = cpu_stat()["throttled_usec"]
        out = subprocess.check_output([binary, mode, str(n)], text=True)
        after = cpu_stat()["throttled_usec"]
        yield row(block, mode, n, map(int, out.split()), after-before)


def summarize(rows):
    """A process CPU total should cover timed thread CPU even though worker walls may overlap."""
    for mode, n in itertools.product(MODES, LENGTHS):
        group = [d for d in rows if d["mode"] == mode and d["loops"] == n]
        need(len(group) == BLOCKS, "unbalanced clock controls")

        def median(fn):
            return statistics.median(map(fn, group))

        yield dict(mode=mode, loops=n, samples=len(group),
                   elapsed_ms=median(lambda r: r["wall_ns"]*1e-6),
                   self_ms=median(lambda r: r["self_us"]*.001),
                   self_per_wall=median(lambda r: r["self_us"]*1000/r["wall_ns"]),
                   self_per_thread=median(lambda r: r["self_us"]*1000/r["thread_ns"]),
                   process_per_thread=median(lambda r: r["process_ns"]/r["thread_ns"]),
                   thread_ru_per_thread=median(lambda r: r["thread_us"]*1000/r["thread_ns"]),
                   thread_per_lane_wall=median(lambda r: r["thread_ns"]/r["lane_wall_ns"]),
                   self_below_threads=sum(r["self_us"]*1000+10_000 < r["thread_ns"] for r in group),
                   process_below_threads=sum(r["process_ns"]+10_000 < r["thread_ns"] for r in group),
                   self_below_wall=sum(r["self_us"]*1000 < r["wall_ns"] for r in group),
                   throttled=sum(r["throttled_us"] > 0 for r in group))


def identity():
    return dict(seed=SEED, blocks=BLOCKS, flags=FLAGS, source_sha256=sha(SOURCE.read_bytes()),
                script_sha256=sha(Path(__file__).read_bytes()),
                host=read(EVIDENCE/"calibration/calibration.json")["host"])


def check(directory):
    meta = read(directory/"run.json")
    raw = directory/"samples.tsv"
    need(all(meta[k] == v for k, v in identity().items()), "changed clock experiment")
    need(meta["sha256"] == sha(raw.read_bytes()), "changed clock readings")
    rows = []
    with raw.open(newline="") as f:
        reader = csv.DictReader(f, delimiter="\t")
        need(tuple(reader.fieldnames) == FIELDS, "changed clock fields")
        for r, (block, mode, n) in zip(reader, schedule(), strict=True):
            need((int(r["block"]), r["mode"], int(r["loops"])) == (block, mode, n),
                 "wrong clock sample order")
            rows.append(row(block, mode, n, [int(r[k]) for k in CLOCKS], int(r["throttled_us"])))
    with tempfile.TemporaryDirectory() as td:
        path = Path(td)/"replay.tsv"
        columns(path, summarize(rows))
        need(path.read_bytes() == (directory/"summary.tsv").read_bytes(), "wrong clock summary")
    print(len(rows), "clock controls verified", flush=True)


def collect(directory):
    meta = identity()
    need(host() == meta["host"] and "EPYC" in meta["host"]["cpu"], "requires the original analysis VM")
    directory.mkdir(parents=True)
    meta.update(compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
                affinity=sorted(os.sched_getaffinity(0)))
    with tempfile.TemporaryDirectory() as td:
        binary = Path(td)/"clocks"
        subprocess.run([*FLAGS, SOURCE, "-o", binary], check=True)
        meta["binary_sha256"] = sha(binary.read_bytes())
        rows = list(run(binary))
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

"""Check implicit Rust scope completion against explicit joins with the original clock reader."""
from __future__ import annotations

import argparse
import csv
import itertools
import os
import random
import resource
import subprocess
import tempfile
from pathlib import Path
from statistics import median

from .audit import columns
from .calibrate import host
from .inputs import EVIDENCE, PIN, ROOT, read, sha, write
from .observe import need
from .validate_vm import cpu_stat

SOURCE = ROOT/"v5/checks/scope.rs"
SYS = "research/integration_candidate/src/bin/upigz_qual/sys.rs"
DIGEST = "9a3a9ee0e2b9b25c04e6f740dd23aea5e8722ca1e591fe5729e39b47cceb9fc6"
FLAGS = ["rustc", "--edition=2021", "-C", "target-cpu=x86-64-v3", "-O"]
BLOCKS, SEED = 48, 150185
TREATMENTS = tuple(itertools.product(("scope", "join"), (1, 4), (262144, 1048576, 4194304)))
HEADER = ("block", "mode", "workers", "loops", "wall_ns", "immediate_us", "tasks", "alone_us",
          "delay_ns", "worker_walls_ns", "result", "child_us", "throttled_us")


def schedule():
    rng = random.Random(SEED)
    for block in range(BLOCKS):
        cases = list(TREATMENTS)
        rng.shuffle(cases)
        for case in cases:
            yield block, *case


def identity():
    return dict(seed=SEED, blocks=BLOCKS, flags=FLAGS, pin=PIN, sys_sha256=DIGEST,
                source_sha256=sha(SOURCE.read_bytes()), script_sha256=sha(Path(__file__).read_bytes()),
                host=read(EVIDENCE/"calibration/calibration.json")["host"])


def child_us():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((usage.ru_utime+usage.ru_stime)*1e6)


def run(binary):
    for block, mode, workers, loops in schedule():
        throttle = cpu_stat()["throttled_usec"]
        before = child_us()
        data = subprocess.check_output([binary, mode, str(workers), str(loops)], text=True)
        child = child_us()-before
        delta = cpu_stat()["throttled_usec"]-throttle
        yield dict(zip(HEADER, (block, mode, workers, loops, *map(int, data.split()), child, delta), strict=True))


def summary(rows):
    for mode, workers, loops in TREATMENTS:
        part = [r for r in rows if (r["mode"], r["workers"], r["loops"]) == (mode, workers, loops)]
        need(len(part) == BLOCKS, "unbalanced scope test")
        yield dict(mode=mode, workers=workers, loops=loops, n=len(part),
                   wall_ms=median(r["wall_ns"]/1e6 for r in part),
                   immediate_ms=median(r["immediate_us"]/1000 for r in part),
                   alone_ms=median(r["alone_us"]/1000 for r in part),
                   child_ms=median(r["child_us"]/1000 for r in part),
                   worker_wall_sum_ms=median(r["worker_walls_ns"]/1e6 for r in part),
                   cpu_per_wall=median(1000*r["immediate_us"]/r["wall_ns"] for r in part),
                   tasks_above_one=sum(r["tasks"] > 1 for r in part),
                   excess=sum(excess(r) for r in part),
                   throttled=sum(r["throttled_us"] > 0 for r in part))


def excess(r):
    """Both readings are inside the recorded delay. Even all five CPUs have a finite budget."""
    return (r["alone_us"]-r["immediate_us"])*1000 > 5*r["delay_ns"]+10_000


def check(directory):
    meta, raw = read(directory/"run.json"), directory/"samples.tsv"
    need(all(meta[k] == v for k, v in identity().items()) and meta["affinity"] == list(range(5)),
         "wrong scope experiment")
    need(meta["sha256"] == sha(raw.read_bytes()), "changed scope samples")
    rows = []
    with raw.open(newline="") as f:
        reader = csv.DictReader(f, delimiter="\t")
        need(tuple(reader.fieldnames) == HEADER, "changed fields")
        for case, item in zip(schedule(), reader, strict=True):
            r = {k: v if k == "mode" else int(v) for k, v in item.items()}
            need(tuple(r[k] for k in HEADER[:4]) == case, "wrong scope schedule")
            need(r["result"] == pow(81, r["loops"]//2, 2**64) and
                 min(r[k] for k in ("wall_ns", "tasks", "delay_ns", "worker_walls_ns", "child_us")) > 0,
                 "invalid scope result")
            rows.append(r)
    with tempfile.TemporaryDirectory() as td:
        path = Path(td)/"replay.tsv"
        columns(path, summary(rows))
        need(path.read_bytes() == (directory/"summary.tsv").read_bytes(), "changed scope summary")
    print(len(rows), "Rust scope controls verified", flush=True)


def collect(directory):
    os.environ["GIT_NO_LAZY_FETCH"] = "1"
    meta = identity()
    meta.update(affinity=sorted(os.sched_getaffinity(0)),
                compiler=subprocess.check_output(["rustc", "-Vv"], text=True).strip())
    need(meta["host"] == host() and "EPYC" in meta["host"]["cpu"] and meta["affinity"] == list(range(5))
         and meta["compiler"] == read(ROOT/"v5/reference_builds.json")["w3"]["rustc"],
         "requires the original analysis VM and toolchain")
    wrapper = subprocess.check_output(["git", "show", PIN+":"+SYS], cwd=ROOT)
    need(sha(wrapper) == DIGEST, "wrong clock wrapper")
    directory.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as td:
        src, binary = Path(td)/"scope.rs", Path(td)/"scope"
        src.write_bytes(SOURCE.read_bytes())
        (Path(td)/"sys.rs").write_bytes(wrapper)
        subprocess.run([*FLAGS, src, "-o", binary], check=True)
        meta["binary_sha256"] = sha(binary.read_bytes())
        rows = list(run(binary))
    raw = directory/"samples.tsv"
    columns(raw, rows)
    columns(directory/"summary.tsv", summary(rows))
    write(directory/"run.json", dict(meta, sha256=sha(raw.read_bytes())))
    check(directory)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("collect", "check"))
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    (collect if args.action == "collect" else check)(args.directory)

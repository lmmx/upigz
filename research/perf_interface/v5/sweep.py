"""Interleave training inputs to measure single-pass header scanning."""
from __future__ import annotations

import argparse
import shutil
import statistics
import subprocess
from collections import defaultdict
from pathlib import Path

from .calibrate import LAYOUTS, pricing_data
from .headers import body_offset, count
from .inputs import guard, manifest, read, sha
from .observe import compact, need

STAGES = ("header5", "header6", "header6_shared")


def collect(bins, data, output, cpu):
    build = read(bins / "sweep_build.json")
    allowed = guard(manifest(), data)
    paths = {k: data/allowed[k]["filename"] for k in sorted(allowed)}
    samples = {k: {layout: {s: [] for s in STAGES} for layout in LAYOUTS} for k in paths}
    for layout in LAYOUTS:
        exe = bins / ("sweep_" + layout)
        need(sha(exe.read_bytes()) == build["binaries"][layout]["sha256"], "probe ID mismatch")
        rows = subprocess.check_output(["taskset", "-c", str(cpu), exe, *paths.values()], text=True)
        for line in rows.splitlines():
            j, i, k, start, n, elapsed = map(int, line.split())
            key = list(paths)[i]
            current = samples[key][layout][STAGES[k]]
            need(n + start + 18 == allowed[key]["gz_bytes"] and j == len(current) and elapsed > 0,
                 "unexpected member sweep")
            current.append(elapsed)
    with output.open("x") as f:
        for name, ns in samples.items():
            gz = paths[name].read_bytes()
            n, flags = count(gz, body_offset(gz)+8, len(gz))
            print(compact(dict(corpus=name, digest=allowed[name]["raw_sha256"], ns=ns, bytes=n, flags=flags)),
                  file=f)
    shutil.copy2(bins/"sweep_build.json", output.with_name("sweep_build.json"))


def costs(path):
    for r in pricing_data(path):
        x = {"invocation": 1, "scanned": r["bytes"], "triggers": r["flags"]}
        for stage in STAGES:
            a, b = [r["ns"][layout][stage] for layout in LAYOUTS]
            need(len(a) == len(b) == 11 and min(a+b) > 0, "missing header sample")
            yield stage, r["corpus"], x, statistics.median(a), statistics.median(b)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("bins", type=Path)
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--cpu", type=int, default=4)
    args = p.parse_args()
    collect(args.bins, args.data, args.out, args.cpu)
    rows = defaultdict(list)
    for stage, name, x, a, b in costs(args.out):
        rows[name].append(round((a*b)**.5/x["scanned"], 4))
    for name, samples in rows.items():
        print(name, samples, "ns/B")

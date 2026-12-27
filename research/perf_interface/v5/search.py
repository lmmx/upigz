"""Disentangle repeated-interval warm bias from per-byte search service."""
from __future__ import annotations

import argparse
import random
import shutil
import statistics
import subprocess
from collections import defaultdict
from pathlib import Path

from .calibrate import LAYOUTS, pricing_data
from .inputs import guard, manifest, read, sha
from .observe import compact, need


def collect(bins, data, output, cpu):
    build = read(bins / "search_build.json")
    names = sorted(guard(manifest(), data).items())
    random.Random(51233).shuffle(names)
    with output.open("x") as f:
        for j, (name, m) in enumerate(names):
            for layout in LAYOUTS[::(-1 if j % 2 else 1)]:
                exe = bins / ("search_" + layout)
                need(sha(exe.read_bytes()) == build["binaries"][layout]["sha256"], "probe ID mismatch")
                rows = subprocess.check_output(["taskset", "-c", str(cpu), exe, data / m["filename"]], text=True)
                out = defaultdict(list)
                for line in rows.splitlines():
                    label, *values = line.split()
                    row = list(map(int, values))
                    need(len(row) == 7 and row[-1] > 0 and row[3] > 0, "unexpected search data")
                    out[label].append(row)
                print(compact(dict(corpus=name, digest=m["raw_sha256"], layout=layout, samples=out)),
                      file=f, flush=True)
            print("search", name, flush=True)
    shutil.copy2(bins / "search_build.json", output.with_name("search_build.json"))


def samples(path, ghz):
    rows = defaultdict(list)
    for trial in pricing_data(path):
        for stage, series in trial["samples"].items():
            for width, rotate, jobs, size, hits, loops, ns in series:
                x = {"scanned": size, "invocation": jobs, "hits": hits}
                rows[stage, bool(rotate)].append((trial["corpus"], x, ghz*ns/loops, (width, trial["layout"])))
    return rows


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("bins", type=Path)
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--cpu", type=int, default=4)
    args = p.parse_args()
    collect(args.bins, args.data, args.out, args.cpu)
    for k, rows in sorted(samples(args.out, 1).items()):
        print(k, statistics.median(y / x["scanned"] for _, x, y, _ in rows), "ns/B")

"""When the i9's clock falls under short decodes, and whether a pre-spin prevents it.

  python3 -I bench/physical/clock.py RUN_DIR [MIBZ2_CLONE]

RUN_DIR is the overnight run's (its e*-4.csv). It had no pre-spin. For each start that slowed on
`source` at 4 threads, this gives how long it had been decoding since the last heavier corpus.
MIBZ2_CLONE has mibz2's `evidence` branch fetched as origin/evidence: every archived i9
comparison that ran unpinned, back to back, after a 100 ms pre-spin, at 6 threads or fewer.
"""

import csv
import glob
import io
import json
import os
import subprocess
import sys
import tarfile
from collections import defaultdict
from statistics import median

SLOW = 1.5  # times the usual


def overnight(run):
    first, starts, usual = defaultdict(list), defaultdict(int), {}
    files = sorted(glob.glob(os.path.join(run, "e*-4.csv")))
    data = {}
    for path in files:
        with open(path, newline="") as f:
            data[path] = [i for i in csv.DictReader(f) if i["metric"] == "call_ms"]
    for track in ("stream", "fresh"):
        usual[track] = median(float(i["ms"]) for p in files if f"-{track}-" in p for i in data[p] if i["corpus"] == "source")
    for path in files:
        track = "stream" if "-stream-" in path else "fresh"
        blocks = []
        for i in data[path]:
            key = i["corpus"], i["alloc_mode"]
            if not blocks or blocks[-1][0] != key:
                blocks.append((key, []))
            blocks[-1][1].append(float(i["ms"]))
        for n, (key, ms) in enumerate(blocks):
            if key[0] != "source":
                continue
            before = blocks[n - 1][0][0] if n else "nothing"
            starts[track, before] += 1
            slow = next((k for k, v in enumerate(ms) if v > SLOW * usual[track]), None)
            if slow is not None:
                first[track, before].append(sum(ms[:slow]))
    print("| track | what the start decoded just before | blocks of `source` | that slowed | earliest slow decode, ms of decoding in |")
    print("|---|---|---:|---:|---:|")
    for k in sorted(starts):
        print(f"| {k[0]} | {k[1]} | {starts[k]} | {len(first[k])} | {min(first[k], default=float('nan')):.0f} |")


def mibz2(clone):
    def git(*a):
        return subprocess.run(["git", "-C", clone, *a], check=True, capture_output=True).stdout

    last = {}
    for name in sorted(git("ls-tree", "-r", "--name-only", "origin/evidence").decode().split()):
        if name.count("/") == 1 and "-batch-" in name and name.endswith(".tar.gz"):
            last[name.rsplit("-batch-", 1)[0]] = name  # (the last holds every batch)
    cells = defaultdict(list)
    runs = set()
    for name in last.values():
        with tarfile.open(fileobj=io.BytesIO(git("show", "origin/evidence:" + name))) as t:
            files = {m.name.split("/")[-1]: m for m in t.getmembers() if m.isfile()}
            if "plan.json" not in files:
                continue
            args = json.load(t.extractfile(files["plan.json"])).get("measure", {}).get("args", [])
            if "--unpinned" not in args or args[args.index("--settle") + 1 :][:1] != ["0"] or "--prespin-ms" not in args:
                continue
            for f, m in files.items():
                if f.startswith("batch-0") and f.endswith(".json"):
                    for s in json.load(t.extractfile(m))["samples"]:
                        if s["threads"] <= 6:
                            cells[name, s["file"], s["threads"], s["arm"]].append(s.get("api_s") or s["wall"])
                            runs.add(name)
    out = defaultdict(lambda: [0, 0, 0.0])
    for (_, _, threads, _), v in cells.items():
        mid = median(v)
        o = out[threads, "under 10 ms" if mid < 0.01 else "10 to 25 ms" if mid < 0.025 else "longer"]
        o[0] += len(v)
        o[1] += sum(x > SLOW * mid for x in v)
        o[2] = max(o[2], max(v) / mid)
    print(f"\n{len(runs)} comparisons\n\n| threads | a run takes | runs | over {SLOW} times their median | slowest, times the median |\n|---:|---|---:|---:|---:|")
    for k, (n, slow, most) in sorted(out.items()):
        print(f"| {k[0]} | {k[1]} | {n} | {slow} | {most:.2f} |")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    overnight(sys.argv[1])
    if len(sys.argv) == 3:
        mibz2(sys.argv[2])

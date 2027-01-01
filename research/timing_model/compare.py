#!/usr/bin/env python3
"""Another model of 0.1.5's time, fitted and scored on this study's files.

    compare.py count WALL COUNTS CORPUS OUT   its counted work, by its own reader
    compare.py score WALL WORK OUT            fitted on the 7 priced files, scored on the 8 held out

WALL is research/resource_model/wall at f171f119 (branch research/015-wall-time), used unchanged. COUNTS is the
reader that its build.sh makes. The rule is https://github.com/lmmx/upigz/pull/2#issuecomment-8281081700.
The held-out times were published before this ran, so this is a retrospective comparison of two forms.
"""

import gzip
import json
import math
import os
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
os.environ["TIMING_CRATE"] = "0.1.5"
PINNED = json.loads((HERE / "files.json").read_text())
FILES, ROLES = PINNED["files"], PINNED["roles"]["0.1.5"]
EVIDENCE = HERE / "evidence/0.1.5-vm"


def count(counts, corpus, out):
    work = {}
    for name, f in FILES.items():
        gz = Path(corpus) / f"{name}.gz"
        if ROLES.get(name) not in ("price", "heldout"):
            continue
        with tempfile.NamedTemporaryFile(dir=Path(out).parent) as raw:
            subprocess.run(["gzip", "-dc", gz], stdout=raw, check=True)
            rows = subprocess.run([counts, gz, raw.name], capture_output=True, text=True, check=True).stdout
        chunks = {}
        for line in rows.splitlines():
            size, members, *row = map(int, line.split())
            chunks.setdefault(str(size), []).append(row)
        data = gz.read_bytes()
        work[name] = {"c": len(data), "u": f["decoded_bytes"], "isize": int.from_bytes(data[-4:], "little"),
                      "members": members, "chunks": chunks}
        print(name, {k: len(v) for k, v in chunks.items()}, flush=True)
    with gzip.GzipFile(out, "wb", mtime=0) as o:
        o.write(json.dumps(work).encode())


def score(wall, work, out):
    sys.path.insert(0, wall)
    import model as other  # (its own model.py, which needs its inputs.py)

    with gzip.open(work, "rt") as f:
        work = json.load(f)
    times = {}
    for n, c, t, _, ns, *_ in json.loads((EVIDENCE / "time-price.json").read_text())["rows"]:
        times.setdefault((n, c, t), []).append(ns / 1e6)
    prices = other.fit(work, {k: statistics.median(v) for k, v in times.items()})
    cells = json.loads((HERE / "published/score-0.1.5-vm.json").read_text())["cells"]
    logs = {"stages": {}, "wall": {}}
    for k in cells:
        key = k["file"], k["contract"], k["workers"]
        logs["stages"][key] = math.log(k["stages"][0] / k["ns"])
        logs["wall"][key] = math.log(other.predict(work[key[0]], key[2], key[1], prices) * 1e6 / k["ns"])
    ape = lambda e: [100 * abs(math.exp(x) - 1) for x in e]  # noqa: E731
    names = list(dict.fromkeys(k["file"] for k in cells))
    data = {"cells": len(cells), "prices_ms": prices, "models": {
        m: {"median_ape": statistics.median(ape(v.values())), "mean_ape": statistics.mean(ape(v.values())),
            "bias": 100 * (math.exp(statistics.mean(v.values())) - 1),
            "by_workers": {t: statistics.median(ape(e for k, e in v.items() if k[2] == t)) for t in (1, 2, 4, 10, 20)},
            "by_contract": {c: statistics.median(ape(e for k, e in v.items() if k[1] == c)) for c in ("fresh", "stream", "cli")},
            "by_file": {n: statistics.mean(ape(e for k, e in v.items() if k[0] == n)) for n in names}}
        for m, v in logs.items()}}
    a, b = data["models"]["wall"], data["models"]["stages"]
    won = [n for n in names if a["by_file"][n] < b["by_file"][n]]
    data["wall_files_won"] = won
    data["carry"] = "wall" if a["median_ape"] < b["median_ape"] and len(won) >= 5 else "stages"
    data["wall_ms"] = {"/".join(map(str, k)): math.exp(e) for k, e in logs["wall"].items()}
    data["wall_over_measured"] = data.pop("wall_ms")
    Path(out).write_text(json.dumps(data, indent=1) + "\n")
    print(json.dumps({k: data[k] for k in ("models", "wall_files_won", "carry")}, indent=1))


if __name__ == "__main__":
    what, *paths = sys.argv[1:]
    {"count": lambda _wall, *p: count(*p), "score": score}[what](*paths)

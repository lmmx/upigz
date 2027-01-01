"""Interleaved exact-cut stage diagnostic. Separate from the public grid and price model."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import statistics
from screen import order, need
from score import interval

COLS = ("finder", "first", "pass", "worker", "striped", "crc", "combine")


def sample(work, arms, pairs, seed):
    """Collect complete checked stage calls in both orders."""
    data = []
    for f in ("wd-256", "silesia"):
        for r in range(pairs):
            for a in order(seed, f, arms, r):
                p = subprocess.run(
                    [
                        work / "bin" / ("stage-" + a),
                        work / "corpus" / (f + ".gz"),
                        work / "corpus" / (f + ".raw"),
                        "1",
                    ],
                    capture_output=True,
                    text=True,
                    check=True,
                )
                lines = p.stderr.splitlines()
                need(lines[0].startswith("exact ") and len(lines) == 2, "check or samples missing")
                times = list(map(int, re.findall(r"\d+", lines[1].split("finder1 ")[1])))
                need(len(times) == len(COLS), "wrong widths")
                data.append([f, r, a, times])
    return dict(
        arms=arms,
        seed=seed,
        pairs=pairs,
        cols=COLS,
        data=data,
        ids={a: (work / "bin" / (a + ".id")).read_text().split() for a in arms},
    )


def readback(data, ref):
    """Verify the sampling order and report per-phase service ratios."""
    arms = data["arms"]
    i = 0
    for f in ("wd-256", "silesia"):
        observations = {a: [] for a in arms}
        for r in range(data["pairs"]):
            for a in order(data["seed"], f, arms, r):
                file, pair, arm, ns = data["data"][i]
                i += 1
                need((file, pair, arm) == (f, r, a), "wrong order")
                observations[a].append(ns)
        metrics = {
            a: dict(zip(COLS, zip(*rows, strict=True), strict=True))
            for a, rows in observations.items()
        }
        for a in arms:
            print(
                f,
                a,
                "median ms",
                *(round(statistics.median(col) / 1e6, 3) for col in metrics[a].values()),
            )
            if a != ref:
                for k in ("first", "worker", "striped"):
                    print(a, "/", ref, k, *interval(metrics[a][k], metrics[ref][k]))
    need(len(data["data"]) == i, "extra data")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("--work", type=Path)
    p.add_argument("--arms", nargs="+")
    p.add_argument("--pairs", type=int, default=3)
    p.add_argument("--seed", type=int, default=1602)
    p.add_argument("--ref", default="base")
    a = p.parse_args()
    if a.work:
        with a.path.open("x") as stream:
            print(json.dumps(sample(a.work, a.arms, a.pairs, a.seed)), file=stream)
    else:
        readback(json.loads(a.path.read_text()), a.ref)

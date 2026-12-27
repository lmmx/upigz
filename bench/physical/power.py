"""The precision budget: how many balanced cycles each cell needs, from the INVALID screen alone.

  python3 bench/physical/power.py SCREEN_DIR [--write PLAN]    SCREEN_DIR has track_b_stream.csv
                                                               and track_a_fresh.csv

The gate is that every A/A interval of the grid lies inside [0.95, 1.05], in each layout. The
journal (docs/journal/2026-12-27-physical-method.md) gives the model and what it assumes.
"""

import argparse
import csv
import json
import math
import os
import random
import statistics
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import panels  # noqa: E402
from score import t95  # noqa: E402

M3A = ("m3a_lin_composed", "m3a_lin_composed_aa1", "m3a_lin_composed_aa2")
CTRL = "m0_branchless_composed"
EDGE = math.log(1.05)  # the nearer edge of [0.95, 1.05], on logarithms
# The planning case. `WIDER` stretches the screen's spread of single decodes: 33 decodes give a
# standard deviation to about 25%. `BETWEEN` is the spread between processes of one arm, which one
# process could not show: mibz2's paired i9 runs had 1.7 to 4.3% between two arms, so 1.2 to 3.0%
# for one. `ONESHOT` is the least spread assumed for a process that decodes once. For a decode of
# over 100 ms (either arm) it is 5.3%: mibz2's unpinned Wikidata pairs had 7.5% after a 2 s pause.
# A shorter one is given 8%, because mibz2 saw short unpinned runs spread further.
WIDER, BETWEEN = 1.5, 0.04
ONESHOT = {"long": 0.053, "short": 0.08}
# decodes in a row are alike: a streaming process's mean is worth half as many as it has
ALIKE = 2.0
MISS = 0.02  # the chance, in the planning case, that some interval of the grid misses
STREAM = {1: "2/3", 4: "4/6", 10: "8/8", 20: "8/8"}  # untimed/timed calls of a streaming process
START_MS = {"wd-256": 190, "wd-64": 150, "binary": 135, "source": 130}  # a process, less its decodes


def screen(path):
    """{(mode, backing, corpus, threads): (spread of one candidate decode, its ms, the control's)}"""
    got = defaultdict(lambda: defaultdict(list))
    for name in ("track_b_stream.csv", "track_a_fresh.csv"):
        with open(os.path.join(path, name), newline="") as f:
            for i in csv.DictReader(f):
                if i["metric"] == "call_ms" and i["round"] != "0":
                    mode = "stream" if i["track"] == "stream" else "oneshot"
                    got[mode, i["alloc_mode"], i["corpus"], int(i["threads"])][i["arm"]].append(float(i["ms"]))
    out = {}
    for k, arms in got.items():
        var = statistics.fmean(statistics.variance([math.log(v) for v in arms[a]]) for a in M3A)
        out[k] = math.sqrt(var), statistics.fmean(v for a in M3A for v in arms[a]), statistics.fmean(arms[CTRL])
    return out


def process_sd(mode, sd, timed, wider, between, alike, least):
    """The spread of one arm's sample: the logarithm of a process's (mean) time."""
    if mode == "oneshot":
        return max(least, math.hypot(wider * sd, between))
    return math.hypot(wider * sd * math.sqrt(alike / timed), between)


def rounds_for(sd, miss, step):
    """The fewest rounds, in whole batches, at which one A/A interval misses with chance `miss`."""
    z = statistics.NormalDist().inv_cdf(1 - miss / 2)
    n = 2 * step
    while math.sqrt(2) * sd / math.sqrt(n) * (t95(n // panels.CYCLE - 1) + z) > EDGE:
        n += step
    return n


def simulate(grid, runs, shared, seed=1):
    """The share of runs in which every A/A interval of both layouts passes. `shared` is the part
    of the paired spread that a whole batch has in common, so that its cycles are not independent."""
    rng, ok, step = random.Random(seed), 0, 24
    for _ in range(runs):
        good = True
        for sd, n in grid:
            s = math.sqrt(2) * sd
            own, common = s * math.sqrt((1 - shared) / panels.CYCLE), s * math.sqrt(shared)
            for _ in panels.LAYOUTS:
                x = []
                for _ in range(n // step):
                    b = rng.gauss(0, common)
                    x += [b + rng.gauss(0, own) for _ in range(step // panels.CYCLE)]
                half = t95(len(x) - 1) * statistics.stdev(x) / math.sqrt(len(x))
                good &= abs(statistics.fmean(x)) + half <= EDGE
            if not good:
                break
        ok += good
    return ok / runs


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("screen")
    ap.add_argument("--write", help="put the panels into this plan")
    ap.add_argument("--runs", type=int, default=400)
    a = ap.parse_args()
    data = screen(a.screen)
    miss = MISS / (len(data) * len(panels.LAYOUTS))
    out, seconds, keep = [], 0.0, []
    print("| cell | decode ms, candidate / control | spread of one decode | planned spread of a sample | rounds | cycles | minutes |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    for k in sorted(data):
        mode, backing, corpus, threads = k
        sd, ms, ctrl = data[k]
        how = STREAM[threads] if mode == "stream" else backing
        w, m = map(int, how.split("/")) if mode == "stream" else (0, 1)
        least = ONESHOT["long" if max(ms, ctrl) > 100 else "short"]
        planned = process_sd(mode, sd, m, WIDER, BETWEEN, ALIKE, least)
        n = rounds_for(planned, miss, 24)
        calls = w + m + 1 if mode == "stream" else 1
        s = (n + n // 24) * panels.CYCLE * (START_MS[corpus] + calls * (2 * ms + ctrl) / 3) / 1000 + 2.5 * n / 24
        seconds += s
        out.append({"mode": mode, "how": how, "corpus": corpus, "threads": threads, "batches": n // 24})
        keep.append((mode, sd, m, least, n))
        print(f"| {mode} {how} {corpus} {threads} | {ms:.1f} / {ctrl:.1f} | {sd:.1%} | {planned:.1%} | {n} | {n // panels.CYCLE} | {s / 60:.1f} |")
    print(f"\n{sum(n for *_, n in keep)} rounds, {sum(n for *_, n in keep) * panels.CYCLE} timed processes, about {seconds / 3600:.1f} hours")
    print("\n| single decodes | between processes | least one-shot spread, against the plan's | paired variance in common within a batch | runs with every A/A cell inside |")
    print("|---|---:|---:|---:|---:|")
    for wider, between, more, shared in (
        (1.0, 0.02, 1, 0), (1.5, 0.04, 1, 0), (1.5, 0.04, 1, 0.02), (1.5, 0.04, 1, 0.05), (1.5, 0.05, 1, 0), (1.5, 0.06, 1, 0),
        (2.0, 0.04, 1, 0), (1.5, 0.04, 1.25, 0), (1.5, 0.04, 1.5, 0), (2.0, 0.05, 1.25, 0.02),
    ):  # fmt: skip
        grid = [(process_sd(mode, sd, m, wider, between, ALIKE, more * least), n) for mode, sd, m, least, n in keep]
        print(f"| {wider:g} times | {between:.0%} | {more:g} times | {shared:.0%} | {simulate(grid, a.runs, shared):.0%} |")
    if a.write:
        with open(a.write) as f:
            plan = json.load(f)
        plan["panels"] = out
        text = json.dumps(plan, indent=1)
        with open(a.write, "w") as f:
            f.write(text + "\n")


if __name__ == "__main__":
    main()

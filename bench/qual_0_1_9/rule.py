"""Faster match replay (PR 119) against published 0.1.8 on the i9: the arms, their order, and how it is read.

Build `d` is the crate's own profile. `g` is an ordinary Cargo program that depends on the library. The
intervals, and the machine and health checks, are bench/qual_0_1_5's own code. Registered in
docs/journal/2027-01-01-i9-qual-0.1.9/.
"""

import hashlib
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "qual_0_1_5"))
from protocol import CORPORA as SHARED  # noqa: E402
from protocol import T975, interval, need  # noqa: E402

RECIPE = "bench-i9-qual-0-1-9"
PIN = json.loads((HERE / "pin.json").read_text())
# `long-runs` is made by i9.py: nearly every match has 33 to 40 literals before it, over the new loop's 32
CORPORA = {**SHARED, "wd-race": PIN["wd-race"], "long-runs": PIN["long-runs"]}
PRIMARY = ("wd-256", "wd-race")
BATCH = 2
PAIRS = 32
# As in 0.1.7's run: the ordinary build on wd-256 varies most at 10 workers. And `long-runs` has the tightest
# bound beside its forecast, with no re-run
MORE_PAIRS = {("wd-256", "g"): 64, ("long-runs", "d"): 64, ("long-runs", "g"): 64}
T975.setdefault(64, 1.9983405425)  # Student's t for 63 degrees of freedom
# (files, contracts, build, workers, workers of the A/A controls)
STEPS = (
    (("wd-256", "silesia"), ("stream", "fresh", "cli"), "d", (1, 2, 4, 10, 16, 20), (1, 10)),
    (("wd-256", "silesia"), ("stream", "fresh"), "g", (4, 10, 20), (4, 10)),
    (("wd-race",), ("stream",), "d", (20,), (20,)),
    (("long-runs",), ("stream", "fresh"), "d", (4, 10), (4,)),
    (("long-runs",), ("stream", "fresh"), "g", (4, 10), (4,)),
)
# The gain asked for: `stream` on wd-256, in both builds. {workers: the most the estimate may be}
GAIN = {4: 0.97, 10: 1}
# The most each file's estimate may be
BOUND = {"wd-256": 1.03, "wd-race": 1.03, "silesia": 1.05, "long-runs": 1.03}


def steps():
    """(file, contract, build, arms). An arm is (name, workers)."""
    for files, contracts, build, threads, controls in STEPS:
        arms = [(a, t) for a in ("base", "cand") for t in threads]
        arms += [("dup", t) for t in controls]
        for contract in contracts:
            for file in files:
                yield file, contract, build, tuple(arms)


def pairs(file, build):
    return MORE_PAIRS.get((file, build), PAIRS)


def schedule():
    """(file, contract, build, round, name, workers) in running order. Round 0 warms up, unscored.
    Each block is a shuffle fixed by its name, run forwards and then backwards: one mirrored pair."""
    for file, contract, build, arms in steps():

        def shuffled(block):
            key = f"qual-0.1.9/{file}/{contract}/{build}/{block}"
            return sorted(
                arms, key=lambda a: hashlib.sha256(f"{key}/{a[0]}/{a[1]}".encode()).digest()
            )

        for a in shuffled(0):
            yield (file, contract, build, 0, *a)
        for p in range(1, pairs(file, build) + 1):
            order = shuffled(p)
            for a in order:
                yield (file, contract, build, 2 * p - 1, *a)
            for a in reversed(order):
                yield (file, contract, build, 2 * p, *a)


def ratio(top, bottom):
    return interval([a / b for a, b in zip(top, bottom)], BATCH)


def show(r):
    return f"{r[0]:.4f} [{r[1]:.4f}, {r[2]:.4f}]"


def gates(cells):
    """What failed each gate. Times are the candidate's over 0.1.8's, so below 1 is faster."""
    names = ("primary_gain", "primary_no_loss", "long_runs", "secondary_bounded", "memory_bound")
    out = {g: [] for g in names}
    for c in cells:
        r, file, t = c["time"], c["file"], c["workers"]
        said = f"{file} {c['contract']} {t}T {c['build']}: {show(r)}"
        if c["rss_ratio"] > 1.10:
            out["memory_bound"].append(f"{said}, peak RSS {c['rss_ratio']:.4f}")
        if (file, c["contract"]) == ("wd-256", "stream") and t in GAIN:
            if r[0] > GAIN[t] or r[2] >= 1:
                out["primary_gain"].append(said)
        # One worker takes the direct route, which this change doesn't reach: no test of a tie
        tie_lost = file in PRIMARY and t > 1 and r[1] > 1
        if r[0] > BOUND[file] or tie_lost:
            gate = "primary_no_loss" if file in PRIMARY else "secondary_bounded"
            out["long_runs" if file == "long-runs" else gate].append(said)
    return out


def score(rows):
    """Rows are [*schedule() entry, ns, cpu_ns, peak RSS KiB], complete and in order, or refused."""
    expected = list(schedule())
    need(len(rows) == len(expected), f"incomplete: {len(rows)} of {len(expected)} rows")
    got = {}
    for row, key in zip(rows, expected):
        ok = tuple(row[:6]) == key and len(row) == 9 and all(type(x) is int for x in row[6:])
        need(ok and 0 < row[6] < 120e9 and row[7] >= 0 and row[8] > 0, f"bad row {row}")
        if key[3]:
            got.setdefault((*key[:3], *key[4:]), []).append(row[6:])

    cells, controls = [], {}
    for file, contract, build, arms in steps():

        def column(arm, t, i):
            return [x[i] for x in got[(file, contract, build, arm, t)]]

        for _, t in (a for a in arms if a[0] == "dup"):
            aa = ratio(column("dup", t, 0), column("base", t, 0))
            ok = aa[1] >= 0.95 and aa[2] <= 1.05
            controls[f"{file} {contract} {build} {t}T"] = {"aa": aa, "ok": ok}
        size = CORPORA[file]["decoded_bytes"]
        for t in (n for a, n in arms if a == "base"):
            cell = {"file": file, "contract": contract, "build": build, "workers": t}
            for arm in ("base", "cand"):
                ns = column(arm, t, 0)
                cell[arm] = {
                    "gbps": interval([size / x for x in ns], BATCH),
                    "cpus": sum(column(arm, t, 1)) / sum(ns),
                    "rss_mib": statistics.median(column(arm, t, 2)) / 1024,
                }
            cell["time"] = ratio(column("cand", t, 0), column("base", t, 0))
            cell["rss_ratio"] = cell["cand"]["rss_mib"] / cell["base"]["rss_mib"]
            cells.append(cell)

    bad = [k for k, v in controls.items() if not v["ok"]]
    report = {"valid": not bad, "controls": controls, "cells": cells}
    if bad:
        return {**report, "verdict": f"INVALID (A/A): {', '.join(bad)}", "release": None}
    report["gates"] = gates(cells)
    failed = [g for g, why in report["gates"].items() if why]
    # A primary loss alone gets the policy's one re-run. The registration says how that one is read
    release = "cand" if not failed else "re-run" if failed == ["primary_no_loss"] else None
    said = "PASS" if not failed else f"FAIL ({', '.join(failed)})"
    return {**report, "verdict": f"VALID: {said}", "release": release}

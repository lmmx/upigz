"""0.1.7's source against published 0.1.6 on the i9: the arms, their order, and how the run is read.

Two builds: `d` is the crate's own profile, as in every earlier qualification. `g` is an ordinary Cargo
program that depends on the library, which is where the match copies were slow. The intervals, and the
machine and health checks, are bench/qual_0_1_5's own code. Registered in
docs/journal/2027-01-01-i9-qual-0.1.7/.
"""

import hashlib
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "qual_0_1_5"))
from protocol import CORPORA, T975, interval, need  # noqa: E402

RECIPE = "bench-i9-qual-0-1-7"
PIN = json.loads((HERE / "pin.json").read_text())
THREADS = (1, 4, 10, 16, 20)
PAIRS = 32
# At 10 workers, two of them sometimes share a core. The ordinary build on wd-256 varies most with that, and
# with 32 pairs its A/A controls would end about 1 run in 6 on noise alone (attempt-2.md)
MORE_PAIRS = {("wd-256", "g"): 64}
T975.setdefault(64, 1.9983405425)  # Student's t for 63 degrees of freedom
BATCH = 2
# (contract, build, workers of its two A/A controls)
STEPS = (
    ("stream", "g", (4, 10)),
    ("fresh", "g", (4, 10)),
    ("stream", "d", (1, 10)),
    ("fresh", "d", (1, 10)),
    ("cli", "d", (1, 10)),
)
GAIN_AT = (4, 10)


def steps():
    """(file, contract, build, arms). An arm is (name, workers)."""
    for contract, build, controls in STEPS:
        arms = [(a, t) for a in ("base", "cand") for t in THREADS]
        arms += [("dup", t) for t in controls]
        for file in CORPORA:
            yield file, contract, build, tuple(arms)


def pairs(file, build):
    return MORE_PAIRS.get((file, build), PAIRS)


def schedule():
    """(file, contract, build, round, name, workers) in running order. Round 0 warms up, unscored.
    Each block is a shuffle fixed by its name, run forwards and then backwards: one mirrored pair."""
    for file, contract, build, arms in steps():

        def shuffled(block):
            key = f"qual-0.1.7/{file}/{contract}/{build}/{block}"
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
    """What failed each gate. Times are the candidate's over 0.1.6's, so below 1 is faster."""
    out = {"primary_gain": [], "primary_no_loss": [], "secondary_bounded": [], "memory_bound": []}
    for c in cells:
        r = c["time"]
        where = f"{c['file']} {c['contract']} {c['workers']}T {c['build']}"
        if c["rss_ratio"] > 1.10:
            out["memory_bound"].append(f"{where}: peak RSS {c['rss_ratio']:.4f}")
        if c["file"] == "wd-256":
            if c["build"] == "g" and c["workers"] in GAIN_AT and not r[2] < 1:
                out["primary_gain"].append(f"{where}: {show(r)}")
            # One worker takes the direct route, whose code this version doesn't change: no test of a tie
            if (r[1] > 1 and c["workers"] > 1) or r[0] > 1.03:
                out["primary_no_loss"].append(f"{where}: {show(r)}")
        elif r[0] > 1.05:
            out["secondary_bounded"].append(f"{where}: {show(r)}")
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
        for t in THREADS:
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

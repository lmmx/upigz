"""0.1.6 against published 0.1.5 on the i9: the arms, their order, and how the run is read.

Three sources meet in the same rounds: `base` (published 0.1.5), `direct` (the one-worker decoder alone)
and `cand` (what 0.1.6 would be: `direct` with the thread-start repair). The intervals, and the machine
and health checks, are bench/qual_0_1_5's own code. Registered in docs/journal/2027-01-01-i9-qual-0.1.6/.
"""

import hashlib
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "qual_0_1_5"))
from protocol import CORPORA, interval, need  # noqa: E402, F401

RECIPE = "bench-i9-qual-0-1-6"
PIN = json.loads((HERE / "pin.json").read_text())
THREADS = (1, 4, 10, 16, 20)
CONTRACTS = ("stream", "fresh", "cli")
BATCH = 2
# The same bytes as gzip members of 65,280 bytes each, BGZF's size (qual.py makes them)
SMALL = {"wd-256-64k": "wd-256", "silesia-64k": "silesia"}
# One-thread decoders, in the contracts they have. libdeflate has no streaming API
RIVALS = {
    "stream": ("isa-l", "gzippy"),
    "fresh": ("libdeflate", "isa-l", "gzippy"),
    "cli": ("libdeflate", "isa-l", "gzippy"),
}
RIVAL_CLI = {
    "libdeflate": "libdeflate-gzip -dc",
    "isa-l": "igzip -dc",
    "gzippy": "gzippy -p 1 -dc",
}
CHILD = ("base", "direct", "cand")


def steps():
    """(file, contract, layout, pairs, arms). An arm is (name, workers)."""
    out = []
    for contract in CONTRACTS:
        for file in CORPORA:
            arms = [(a, t) for a in CHILD for t in THREADS]
            arms += [("dup", 1), ("dup", 10), *((r, 1) for r in RIVALS[contract])]
            out.append((file, contract, "d", 24 if contract == "fresh" else 32, tuple(arms)))
    for file in SMALL:
        out.append((file, "stream", "d", 32, (*((a, 1) for a in CHILD), ("dup", 1))))
    for contract in CONTRACTS:
        for file in CORPORA:
            arms = [(a, t) for a in ("base", "cand") for t in THREADS]
            out.append((file, contract, "j", 24, (*arms, ("dup", 10))))
    return out


def schedule():
    """(file, contract, layout, round, name, workers) in running order. Round 0 warms up, unscored.
    Each block is a shuffle fixed by its name, run forwards and then backwards: one mirrored pair."""
    for file, contract, layout, pairs, arms in steps():

        def shuffled(block):
            key = f"qual-0.1.6/{file}/{contract}/{layout}/{block}"
            return sorted(
                arms, key=lambda a: hashlib.sha256(f"{key}/{a[0]}/{a[1]}".encode()).digest()
            )

        for a in shuffled(0):
            yield (file, contract, layout, 0, *a)
        for p in range(1, pairs + 1):
            order = shuffled(p)
            for a in order:
                yield (file, contract, layout, 2 * p - 1, *a)
            for a in reversed(order):
                yield (file, contract, layout, 2 * p, *a)


def ratio(top, bottom):
    return interval([a / b for a, b in zip(top, bottom)], BATCH)


def show(r):
    return f"{r[0]:.4f} [{r[1]:.4f}, {r[2]:.4f}]"


def gates(cells, arm):
    """The four gates for one source against 0.1.5, each a list of what failed it. Times are
    `arm` over `base`, so below 1 is faster. Layout j is read for memory alone."""
    out = {"primary_gain": [], "primary_no_loss": [], "secondary_bounded": [], "memory_bound": []}
    for c in cells:
        if arm not in c["over_base"]:
            continue
        r, rss = c["over_base"][arm], c["rss_over_base"][arm]
        where = f"{c['file']} {c['contract']} {c['workers']}T {c['layout']}"
        if rss > 1.10:
            out["memory_bound"].append(f"{where}: peak RSS {rss:.4f}")
        if c["layout"] != "d":
            continue
        if c["file"] == "wd-256":
            if c["workers"] == 1 and not r[2] < 1:
                out["primary_gain"].append(f"{where}: {show(r)}")
            if r[1] > 1 or r[0] > 1.03:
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

    def column(step, arm, i):
        return [x[i] for x in got[(*step, *arm)]]

    cells, controls = [], {}
    for file, contract, layout, _pairs, arms in steps():
        step = (file, contract, layout)
        size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
        for _, t in (a for a in arms if a[0] == "dup"):
            aa = ratio(column(step, ("dup", t), 0), column(step, ("base", t), 0))
            ok = aa[1] >= 0.95 and aa[2] <= 1.05
            controls[f"{file} {contract} {layout} {t}T"] = {"aa": aa, "ok": ok}
        for t in sorted({t for _, t in arms}):
            here = [a for a, n in arms if n == t and a != "dup"]
            ns = {a: column(step, (a, t), 0) for a in here}
            rss = {a: statistics.median(column(step, (a, t), 2)) for a in here}
            ours = [a for a in here if a in CHILD and a != "base"]
            cell = {
                "file": file,
                "contract": contract,
                "layout": layout,
                "workers": t,
                "gbps": {a: interval([size / x for x in ns[a]], BATCH) for a in here},
                "cpus": {a: sum(column(step, (a, t), 1)) / sum(ns[a]) for a in here},
                "rss_mib": {a: rss[a] / 1024 for a in here},
                "over_base": {a: ratio(ns[a], ns["base"]) for a in ours},
                "rss_over_base": {a: rss[a] / rss["base"] for a in ours},
                # Throughput of 0.1.6's source over each rival's, in the same rounds
                "over_rival": {a: ratio(ns[a], ns["cand"]) for a in here if a not in CHILD},
            }
            if "direct" in here:
                cell["cand_over_direct"] = ratio(ns["cand"], ns["direct"])
            cells.append(cell)

    bad = [k for k, v in controls.items() if not v["ok"]]
    report = {"valid": not bad, "controls": controls, "cells": cells}
    if bad:
        return {**report, "verdict": f"INVALID (A/A): {', '.join(bad)}", "release": None}
    report["gates"] = {arm: gates(cells, arm) for arm in ("cand", "direct")}
    failed = {arm: [g for g, why in gs.items() if why] for arm, gs in report["gates"].items()}
    # The combined source first. A source whose only failure is the primary no-loss gate gets the one re-run
    release = None
    for arm in ("cand", "direct"):
        if not failed[arm] or failed[arm] == ["primary_no_loss"]:
            release = "re-run" if failed[arm] else arm
            break
    said = [
        f"{arm} {'PASS' if not f else 'FAIL (' + ', '.join(f) + ')'}" for arm, f in failed.items()
    ]
    return {
        **report,
        "verdict": f"VALID: {'PASS' if release in CHILD else 'FAIL'}: {'; '.join(said)}",
        "release": release,
    }

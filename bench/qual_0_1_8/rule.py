"""The next release's source against published 0.1.7 on the i9: the arms, their order, and how it is read.

The candidate holds three changes. Each has an arm that is the candidate without it, in the cells whose
code it changes. That arm over `base` says whether the other two can be released alone, and the candidate
over that arm is the change's own effect. The intervals, and the machine and health checks, are
bench/qual_0_1_5's own code. Registered in docs/journal/2027-01-01-i9-qual-0.1.8/.
"""

import hashlib
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "qual_0_1_5"))
from protocol import CORPORA as SHARED  # noqa: E402
from protocol import interval, need  # noqa: E402

RECIPE = "bench-i9-qual-0-1-8"
PIN = json.loads((HERE / "pin.json").read_text())
CORPORA = {**SHARED, "wd-race": PIN["wd-race"]}
# The same bytes as gzip members of 65,280 bytes each, BGZF's size (i9.py makes them)
SMALL = {"wd-256-64k": "wd-256", "silesia-64k": "silesia"}
PRIMARY = ("wd-256", "wd-race")
PAIRS = 32
BATCH = 2
THREADS = (1, 2, 4, 10, 16, 20)
# The changes, by pull request, in the order that the candidate is tried without them
CHANGES = ("106", "107", "110")
OURS = ("cand", *(f"no{c}" for c in CHANGES))


def changed(contract, workers):
    """The changes whose code this contract runs with this many workers on a file of one long member."""
    out = []
    if contract in ("stream", "cli") and workers == 20:
        out.append("106")  # one streaming worker fewer, where they would take every processor
    if contract == "cli" and workers > 1:
        out.append("107")  # the command's file, read on the decoder's threads
    if workers == 2:
        out.append("110")  # two workers
    return out


def steps():
    """(file, contract, build, arms). An arm is (name, workers). Build `d` is the crate's own profile, `g`
    an ordinary program that depends on it. Contract `cold` is `cli` on a file dropped from the cache."""

    def arms(contract, threads, controls):
        out = [(a, t) for a in ("base", "cand") for t in threads]
        out += [(f"no{c}", t) for t in threads for c in changed(contract, t)]
        return (*out, *(("dup", t) for t in controls))

    for contract in ("stream", "fresh", "cli"):
        for file in SHARED:
            yield file, contract, "d", arms(contract, THREADS, (1, 10))
    for contract in ("stream", "fresh"):
        for file in SHARED:
            yield file, contract, "g", arms(contract, (2,), (2,))
    yield "wd-race", "stream", "d", arms("stream", (20,), (20,))
    for file in SMALL:
        # (each member is one chunk, which no change decodes differently, and the command reads the file)
        yield file, "stream", "d", (("base", 2), ("cand", 2), ("dup", 2))
        yield file, "cli", "d", (("base", 4), ("cand", 4), ("dup", 4))
    for file in SHARED:
        yield file, "cold", "d", (("base", 10), ("cand", 10), ("dup", 10))


def schedule():
    """(file, contract, build, round, name, workers) in running order. Round 0 warms up, unscored.
    Each block is a shuffle fixed by its name, run forwards and then backwards: one mirrored pair."""
    for file, contract, build, arms in steps():

        def shuffled(block):
            key = f"qual-0.1.8/{file}/{contract}/{build}/{block}"
            return sorted(
                arms, key=lambda a: hashlib.sha256(f"{key}/{a[0]}/{a[1]}".encode()).digest()
            )

        for a in shuffled(0):
            yield (file, contract, build, 0, *a)
        for p in range(1, PAIRS + 1):
            order = shuffled(p)
            for a in order:
                yield (file, contract, build, 2 * p - 1, *a)
            for a in reversed(order):
                yield (file, contract, build, 2 * p, *a)


def ratio(top, bottom):
    return interval([a / b for a, b in zip(top, bottom)], BATCH)


def show(r):
    return f"{r[0]:.4f} [{r[1]:.4f}, {r[2]:.4f}]"


def place(c):
    return f"{c['file']} {c['contract']} {c['workers']}T {c['build']}"


def own_gains(cells):
    """For each change, the cells where its own effect is not the gain it has to show."""
    out = {c: [] for c in CHANGES}
    for c in cells:
        if (c["file"], c["build"]) != ("wd-256", "d"):
            continue
        at = (c["contract"], c["workers"])
        for change, where, most in (
            ("106", at == ("stream", 20), 1),
            ("107", at in (("cli", 4), ("cli", 10)), 0.95),
            ("110", at in (("stream", 2), ("fresh", 2)), 0.95),
        ):
            if where:
                r = c["own"][change]
                if r[0] > most or r[2] >= 1:
                    out[change].append(f"{place(c)}: {show(r)}")
    return out


def losses(cells, arm):
    """What a source loses against 0.1.7, by gate. Where an arm wasn't timed it runs the candidate's code."""
    out = {"primary_no_loss": [], "secondary_bounded": [], "memory_bound": []}
    for c in cells:
        a = arm if arm in c["time"] else "cand"
        r, rss = c["time"][a], c["rss_ratio"][a]
        if rss > 1.10:
            out["memory_bound"].append(f"{place(c)}: peak RSS {rss:.4f}")
        if c["file"] in PRIMARY and c["contract"] != "cold":
            # A tie is tested only where the source's code differs from 0.1.7's
            runs = [x for x in changed(c["contract"], c["workers"]) if f"no{x}" != arm]
            if r[0] > 1.03 or (runs and r[1] > 1):
                out["primary_no_loss"].append(f"{place(c)}: {show(r)}")
        elif r[0] > 1.05:
            out["secondary_bounded"].append(f"{place(c)}: {show(r)}")
    return out


def decide(own, lost):
    """(what is released, or `re-run`, or None; why)."""
    lost = {arm: {g: why for g, why in gates.items() if why} for arm, gates in lost.items()}
    failed = [c for c in CHANGES if own[c]]
    if not failed and not lost["cand"]:
        return "cand", "every gate passes"
    if not failed and list(lost["cand"]) == ["primary_no_loss"]:
        return "re-run", "only primary_no_loss fails"
    return fallback(own, lost)


def fallback(own, lost):
    """The first source without one change whose other two show their gains and which loses nothing."""
    for c in CHANGES:
        if not any(own[x] for x in CHANGES if x != c) and not any(lost[f"no{c}"].values()):
            return f"no{c}", f"the candidate fails, and passes without {c}"
    return None, "the candidate fails, and so does each source without one change"


def score(rows, cold=True):
    """Rows are [*schedule() entry, ns, cpu_ns, peak RSS KiB], complete and in order, or refused. Without
    `cold`, the file couldn't be dropped from the cache, and those rows are absent."""
    expected = [k for k in schedule() if cold or k[1] != "cold"]
    need(len(rows) == len(expected), f"incomplete: {len(rows)} of {len(expected)} rows")
    got = {}
    for row, key in zip(rows, expected):
        ok = tuple(row[:6]) == key and len(row) == 9 and all(type(x) is int for x in row[6:])
        need(ok and 0 < row[6] < 120e9 and row[7] >= 0 and row[8] > 0, f"bad row {row}")
        if key[3]:
            got.setdefault((*key[:3], *key[4:]), []).append(row[6:])

    cells, controls = [], {}
    for file, contract, build, arms in steps():
        if contract == "cold" and not cold:
            continue

        def column(arm, t, i):
            return [x[i] for x in got[(file, contract, build, arm, t)]]

        for _, t in (a for a in arms if a[0] == "dup"):
            aa = ratio(column("dup", t, 0), column("base", t, 0))
            # (a disk's noise says nothing about the rest of the run)
            ok = contract == "cold" or (aa[1] >= 0.95 and aa[2] <= 1.05)
            controls[f"{file} {contract} {build} {t}T"] = {"aa": aa, "ok": ok}
        size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
        for t in sorted({t for _, t in arms}):
            here = [a for a, n in arms if n == t and a != "dup"]
            ns = {a: column(a, t, 0) for a in here}
            rss = {a: statistics.median(column(a, t, 2)) for a in here}
            cells.append(
                {
                    "file": file,
                    "contract": contract,
                    "build": build,
                    "workers": t,
                    "gbps": {a: interval([size / x for x in ns[a]], BATCH) for a in here},
                    "cpus": {a: sum(column(a, t, 1)) / sum(ns[a]) for a in here},
                    "rss_mib": {a: rss[a] / 1024 for a in here},
                    "time": {a: ratio(ns[a], ns["base"]) for a in here if a != "base"},
                    "rss_ratio": {a: rss[a] / rss["base"] for a in here if a != "base"},
                    # Each change's own effect: the candidate over the candidate without it
                    "own": {a[2:]: ratio(ns["cand"], ns[a]) for a in here if a[:2] == "no"},
                }
            )

    bad = [k for k, v in controls.items() if not v["ok"]]
    report = {"valid": not bad, "controls": controls, "cells": cells, "cold": cold}
    if bad:
        return {**report, "verdict": f"INVALID (A/A): {', '.join(bad)}", "release": None}
    report["own_gains"] = own = own_gains(cells)
    report["gates"] = lost = {arm: losses(cells, arm) for arm in OURS}
    release, why = decide(own, lost)
    report["without_one"] = fallback(own, lost)[0]
    verdict = {"cand": "PASS", "re-run": "RE-RUN", None: "FAIL"}.get(release, "PASS WITHOUT ONE")
    return {**report, "verdict": f"VALID: {verdict}: {why}", "release": release}

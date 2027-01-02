"""The next release's source against published 0.1.9 on the i9: the arms, their order, and how it is read.

The candidate holds two changes: direct-length tokens in the first pass (`p1`) and the command's file
read in slabs (`slab`). Each is also timed alone, where the other's code runs, so the candidate over
that source is the other change's own effect, and either can be released alone. The intervals, and the
machine and health checks, are bench/qual_0_1_5's own code. Registered in
docs/journal/2027-01-02-i9-qual-0.1.10-both/.
"""

import functools
import hashlib
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "qual_0_1_5"))
from protocol import CORPORA as SHARED  # noqa: E402
from protocol import T975, interval, need  # noqa: E402

RECIPE = "bench-i9-qual-0-1-10-both"
PIN = json.loads((HERE / "pin.json").read_text())
# The same bytes as `wd-256` or `silesia`: gzip members of this many bytes each, or one member that
# ISA-L wrote (i9.py makes them)
MEMBERS = {
    "wd-256-64k": ("wd-256", 65280),
    "silesia-64k": ("silesia", 65280),
    "wd-256-1m": ("wd-256", 1 << 20),
    "silesia-1m": ("silesia", 1 << 20),
}
SAME = {**{name: whole for name, (whole, _) in MEMBERS.items()}, "wd-256-isal": "wd-256"}
CORPORA = {**SHARED, "wd-race": PIN["wd-race"], "long-runs": PIN["long-runs"]}
CORPORA |= {name: {"class": "secondary", **PIN["made"][name]} for name in SAME}
for _name, _whole in SAME.items():
    CORPORA[_name] |= {k: CORPORA[_whole][k] for k in ("decoded_bytes", "decoded_sha256")}
PRIMARY = ("wd-256", "wd-race")
BATCH = 2
PAIRS = 32
# On 10 workers or more some commands are 20 to 40% slow, in any build, and a cold file varies more.
# With 32 pairs, two copies of 0.1.9 would often differ too much (registration.md)
NOISY_PAIRS = 96
# Student's t for 63 and 95 degrees of freedom
T975.update({64: 1.9983405425, 96: 1.9852510035})
ALL = (1, 2, 4, 10, 16, 20)
# (files, contracts, build, workers, workers of the A/A controls). Build `d` is the crate's own profile,
# `g` an ordinary program that depends on it. `cold` is `cli` on a file dropped from the cache.
STEPS = (
    (("wd-256", "silesia"), ("stream", "fresh"), "d", ALL, (1, 10)),
    (("wd-256", "silesia"), ("cli",), "d", (1, 2, 4, 16, 20), (1,)),
    (("wd-256", "silesia", "long-runs", "wd-256-1m", "silesia-1m"), ("cli",), "d", (10,), (10,)),
    (("wd-256-isal",), ("cli",), "d", (10,), (10,)),
    (("wd-256", "silesia"), ("stream", "fresh"), "g", (4, 10, 20), (4, 10)),
    (("wd-race",), ("stream", "cli"), "d", (20,), (20,)),
    (("long-runs",), ("stream", "fresh"), "d", (4, 10), (4,)),
    (("long-runs",), ("stream", "fresh"), "g", (4, 10), (4,)),
    (("wd-256-64k",), ("stream",), "d", (4,), (4,)),
    (("wd-256-64k", "silesia-64k"), ("cli",), "d", (4,), (4,)),
    (("wd-256-1m",), ("stream",), "d", (4,), (4,)),
    (("wd-256-isal",), ("cli",), "d", (4,), (4,)),
    (("wd-256", "silesia"), ("cold",), "d", (10,), (10,)),
)
# Streaming on wd-256 times both changes alone as well, though only `p1` runs there
BOTH_STREAM = (4, 10, 20)
# Each change, and the source with it alone. The order is the order of the fallback
ALONE = {"p1": "p1only", "slab": "slabonly"}
OTHER = {"p1": "slabonly", "slab": "p1only"}
CONFIRM = ("own_no_loss", "primary_no_loss")
# `p1`'s gain: `stream` on wd-256, in both builds. {workers: the most the estimate may be}
P1_GAIN = {4: 0.97, 10: 1, 20: 1}
# `slab`'s gain: `cli` on wd-256. Faster at these, or memory below MEMORY_GAIN at all of SLAB_AT
SLAB_FASTER = (4, 10)
SLAB_AT = (4, 10, 20)
MEMORY_GAIN = 0.90


def runs(change, contract, workers):
    """Whether this change's code runs."""
    if change == "p1":
        return workers > 1
    return contract in ("cli", "cold") and workers > 2


def alone(file, contract, workers):
    """The sources with one change that are timed here beside the candidate."""
    if contract in ("cli", "cold"):
        return [OTHER[c] for c in ALONE if runs(c, contract, workers)]
    both = (file, contract) == ("wd-256", "stream") and workers in BOTH_STREAM
    return list(OTHER.values()) if both else []


def steps():
    """(file, contract, build, arms). An arm is (name, workers)."""
    for files, contracts, build, threads, controls in STEPS:
        for contract in contracts:
            for file in files:
                arms = [(a, t) for a in ("base", "cand") for t in threads]
                arms += [(a, t) for t in threads for a in alone(file, contract, t)]
                yield file, contract, build, (*arms, *(("dup", t) for t in controls))


def pairs(file, contract, build, arms):
    noisy = contract == "cli" and all(t >= 10 for _, t in arms)
    if noisy or contract == "cold" or file == "long-runs":
        return NOISY_PAIRS
    return 64 if file == "wd-256" and contract != "cli" else PAIRS


@functools.cache
def schedule():
    """(file, contract, build, round, name, workers) in running order. Round 0 warms up, unscored.
    Each block is a shuffle fixed by its name, run forwards and then backwards: one mirrored pair."""
    out = []
    for file, contract, build, arms in steps():

        def shuffled(block):
            key = f"qual-0.1.10-both/{file}/{contract}/{build}/{len(arms)}/{block}"
            return sorted(
                arms, key=lambda a: hashlib.sha256(f"{key}/{a[0]}/{a[1]}".encode()).digest()
            )

        out += [(file, contract, build, 0, *a) for a in shuffled(0)]
        for p in range(1, pairs(file, contract, build, arms) + 1):
            order = shuffled(p)
            out += [(file, contract, build, 2 * p - 1, *a) for a in order]
            out += [(file, contract, build, 2 * p, *a) for a in reversed(order)]
    return tuple(out)


def ratio(top, bottom):
    return interval([a / b for a, b in zip(top, bottom)], BATCH)


def show(r):
    return f"{r[0]:.4f} [{r[1]:.4f}, {r[2]:.4f}]"


def place(c):
    return f"{c['file']} {c['contract']} {c['workers']}T {c['build']}"


def gains(cells, arm):
    """For each change in this source, why it doesn't show its gain. In the candidate that is the change's
    own effect, over the candidate without it. Alone, it is over 0.1.9."""
    has = [c for c, source in ALONE.items() if arm in ("cand", source)]
    out = {c: [] for c in has}
    faster, lighter = [], []
    for c in cells:
        if c["file"] != "wd-256":
            continue
        at, t = (c["contract"], c["build"]), c["workers"]
        if "p1" in has and at[0] == "stream" and t in P1_GAIN:
            r = c["own"]["p1"][0] if arm == "cand" else c["time"][arm]
            if r[0] > P1_GAIN[t] or r[2] >= 1:
                out["p1"].append(f"{place(c)}: {show(r)}")
        if "slab" in has and at == ("cli", "d") and t in SLAB_AT:
            r, rss = c["own"]["slab"] if arm == "cand" else (c["time"][arm], c["memory"][arm])
            if t in SLAB_FASTER and r[2] >= 1:
                faster.append(f"{place(c)}: {show(r)}")
            if rss[2] >= MEMORY_GAIN:
                lighter.append(f"{place(c)}: peak RSS {show(rss)}")
    if faster and lighter:  # (either is a gain, by the policy)
        out["slab"] = faster + lighter
    return out


def losses(cells, arm):
    """What a source loses, by gate. Where a source isn't timed, it runs the candidate's code and has the
    candidate's figure, or it runs 0.1.9's and has none."""
    names = ("own_no_loss", "primary_no_loss", "long_runs", "secondary_bounded", "memory_bound")
    out = {g: [] for g in names}
    for c in cells:
        t, a = c["workers"], arm
        primary = c["file"] in PRIMARY and c["contract"] != "cold"
        if arm not in c["time"]:
            if arm == "slabonly" and t > 1:
                continue
            a = "cand"
        r, rss = c["time"][a], c["rss_ratio"][a]
        if rss > 1.10:
            out["memory_bound"].append(f"{place(c)}: peak RSS {rss:.4f}")
        # A tie is tested only where the source's code differs from 0.1.9's
        changed = any(runs(x, c["contract"], t) for x in ALONE if arm in ("cand", ALONE[x]))
        most = 1.03 if primary or c["file"] == "long-runs" else 1.05
        if r[0] > most or (primary and changed and r[1] > 1):
            gate = "primary_no_loss" if primary else "secondary_bounded"
            out["long_runs" if c["file"] == "long-runs" else gate].append(f"{place(c)}: {show(r)}")
        if arm == "cand" and primary:
            # One change's gain must not hide the other's loss
            for change, (own, _) in c["own"].items():
                if own[0] > 1.03 or (runs(change, c["contract"], t) and own[1] > 1):
                    out["own_no_loss"].append(f"{place(c)}, {change}: {show(own)}")
    return out


def fallback(shown, lost):
    """The first change that, alone, shows its gain and loses nothing."""
    for source in ALONE.values():
        if not any(shown[source].values()) and not any(lost[source].values()):
            return source
    return None


def decide(shown, lost):
    """(what is released, or `re-run`, or None; why)."""
    if not any(shown["cand"].values()):
        failed = [g for g, why in lost["cand"].items() if why]
        if not failed:
            return "cand", "every gate passes"
        if set(failed) <= set(CONFIRM):
            return "re-run", f"only {' and '.join(failed)} fails"
    source = fallback(shown, lost)
    if source:
        return source, f"the candidate fails, and {source} passes"
    return None, "the candidate fails, and so does each change alone"


def score(rows, cold=True):
    """Rows are [*schedule() entry, ns, cpu_ns, peak RSS KiB], complete and in order, or refused. Without
    `cold`, a file couldn't be dropped from the cache, and those rows are absent."""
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
        size = CORPORA[file]["decoded_bytes"]
        for t in sorted({t for _, t in arms}):
            here = [a for a, n in arms if n == t and a != "dup"]
            ns = {a: column(a, t, 0) for a in here}
            kib = {a: column(a, t, 2) for a in here}
            rss = {a: statistics.median(kib[a]) for a in here}
            over = [a for a in here if a != "base"]
            own = {c: a for c, a in OTHER.items() if a in here}
            cells.append(
                {
                    "file": file,
                    "contract": contract,
                    "build": build,
                    "workers": t,
                    "gbps": {a: interval([size / x for x in ns[a]], BATCH) for a in here},
                    "cpus": {a: sum(column(a, t, 1)) / sum(ns[a]) for a in here},
                    "rss_mib": {a: rss[a] / 1024 for a in here},
                    "time": {a: ratio(ns[a], ns["base"]) for a in over},
                    "rss_ratio": {a: rss[a] / rss["base"] for a in over},
                    "memory": {a: ratio(kib[a], kib["base"]) for a in over},
                    # Each change's own effect on time and on memory: the candidate over the other alone
                    "own": {
                        c: (ratio(ns["cand"], ns[a]), ratio(kib["cand"], kib[a]))
                        for c, a in own.items()
                    },
                }
            )

    bad = [k for k, v in controls.items() if not v["ok"]]
    report = {"valid": not bad, "controls": controls, "cells": cells, "cold": cold}
    if bad:
        return {**report, "verdict": f"INVALID (A/A): {', '.join(bad)}", "release": None}
    sources = ("cand", *ALONE.values())
    report["gains"] = shown = {a: gains(cells, a) for a in sources}
    report["gates"] = lost = {a: losses(cells, a) for a in sources}
    release, why = decide(shown, lost)
    report["fallback"] = fallback(shown, lost)
    verdict = {"cand": "PASS", "re-run": "RE-RUN", None: "FAIL"}.get(release, "PASS, ONE CHANGE")
    return {**report, "verdict": f"VALID: {verdict}: {why}", "release": release}

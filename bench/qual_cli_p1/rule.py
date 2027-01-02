"""Physical CLI + p1-direct-tokens qualification against published 0.1.9 on the i9.

Compares four arms in mirrored blocks:
- `base`: published 0.1.9 from crates.io
- `nop1`: PR 122 bounded-slab CLI pipeline alone (`cli`)
- `nocli`: PR 123 Pass-1 direct-length token decoder alone (`p1`)
- `cand`: PR 122 + PR 123 combined (`cli + p1`)

Also supports standalone CLI qualification (`changes = ()`). Measures warm CLI, matched
`stream`/`fresh` controls, generic `g` builds, `wd-race`, `mincore`-verified cold input (`cold`),
regular-file stdin (`stdin`), first-byte latency (`ttfb`), and 64 KiB BGZF guards.

Intervals and machine/health checks reuse bench/qual_0_1_5's protocol module.
Registered in docs/journal/2027-01-02-i9-qual-cli-p1/.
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

RECIPE = "bench-i9-qual-cli-p1"
PIN = json.loads((HERE / "pin.json").read_text()) if (HERE / "pin.json").exists() else {}
CORPORA = {**SHARED, "wd-race": PIN["wd-race"]} if "wd-race" in PIN else dict(SHARED)
SMALL = {"wd-256-64k": "wd-256", "silesia-64k": "silesia"}
PRIMARY = ("wd-256", "wd-race")
CLI_CONTRACTS = ("cli", "cold", "stdin", "ttfb")
PAIRS = 32
BATCH = 2
THREADS = (1, 2, 4, 10, 16, 20)
CHANGES = tuple(PIN.get("changes", ()))

# (files, contracts, build, workers, A/A control workers)
STEPS = (
    (("wd-256", "silesia"), ("cli", "stream", "fresh"), "d", THREADS, (1, 10)),
    (("wd-256", "silesia"), ("cli", "stream", "fresh"), "g", (4, 10, 20), (4, 10)),
    (("wd-race",), ("cli", "stream"), "d", (20,), (20,)),
    (("wd-256", "silesia"), ("stdin",), "d", (4, 10, 20), (10,)),
    (("wd-256", "silesia"), ("ttfb",), "d", (4, 10, 20), (10,)),
    (("wd-256-64k", "silesia-64k"), ("cli",), "d", (4, 20), (4,)),
    (("wd-256", "silesia"), ("cold",), "d", (10, 20), (10,)),
)


def changed(contract, workers, changes=None):
    """Which changes' code runs in (contract, workers)."""
    active = CHANGES if changes is None else tuple(changes)
    if not active:
        return ["cli"] if contract in CLI_CONTRACTS and workers >= 2 else []
    out = []
    if "cli" in active and contract in CLI_CONTRACTS and workers >= 2:
        out.append("cli")
    if "p1" in active and workers >= 2:
        out.append("p1")
    return out


def steps(changes=None):
    """Yield (file, contract, build, arms). Each arm is (name, workers)."""
    active = CHANGES if changes is None else tuple(changes)

    def arms_for(contract, threads, controls):
        out = [(a, t) for a in ("base", "cand") for t in threads]
        if active:
            out += [(f"no{c}", t) for t in threads for c in changed(contract, t, active)]
        return (*out, *(("dup", t) for t in controls))

    for files, contracts, build, threads, controls in STEPS:
        for contract in contracts:
            arms = arms_for(contract, threads, controls)
            for file in files:
                yield file, contract, build, arms


def schedule(changes=None):
    """Yield (file, contract, build, round, name, workers) in running order.

    Round 0 warms up (unscored). Rounds 1..2*PAIRS are mirrored pairs of deterministic shuffles.
    """
    for file, contract, build, arms in steps(changes):

        def shuffled(block):
            key = f"qual-cli-p1/{file}/{contract}/{build}/{block}"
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


def gain_requirements(change):
    """Required (file, contract, build, workers, max_ratio) for `change`."""
    if change == "cli":
        return (
            ("wd-256", "cli", "d", 10, 0.95),
            ("wd-256", "cli", "d", 20, 0.95),
            ("wd-256", "stdin", "d", 10, 0.95),
            ("wd-256", "stdin", "d", 20, 0.95),
        )
    if change == "p1":
        # Matches PR 123's qual_0_1_10 gain thresholds on wd-256 stream in both builds.
        return (
            ("wd-256", "stream", "d", 4, 0.97),
            ("wd-256", "stream", "d", 10, 1.00),
            ("wd-256", "stream", "d", 20, 1.00),
            ("wd-256", "stream", "g", 4, 0.97),
            ("wd-256", "stream", "g", 10, 1.00),
            ("wd-256", "stream", "g", 20, 1.00),
        )
    return ()


def check_gain(cells, change, metric_fn):
    """Return unmet gain requirements for `change` using `metric_fn(cell)` -> [est, lo, hi]."""
    reqs = {(f, k, b, t): most for f, k, b, t, most in gain_requirements(change)}
    failed = []
    for c in cells:
        key = (c["file"], c["contract"], c["build"], c["workers"])
        if key not in reqs:
            continue
        r = metric_fn(c)
        if r[0] > reqs[key] or r[2] >= 1:
            failed.append(f"{place(c)}: {show(r)}")
    return failed


def own_gains(cells, changes=None):
    """Unmet gain requirements per change.

    In standalone CLI mode (`changes == ()`), tests `cand` directly over `base`.
    In two-change mode (`("cli", "p1")`), tests each change's own marginal effect (`cand / no<c>`).
    """
    active = CHANGES if changes is None else tuple(changes)
    if not active:
        return {"cli": check_gain(cells, "cli", lambda c: c["time"]["cand"])}
    return {ch: check_gain(cells, ch, lambda c, x=ch: c["own"][x]) for ch in active}


def losses(cells, arm, changes=None):
    """Gate violations for `arm` against published 0.1.9 (`base`).

    Where `arm` wasn't timed separately (because the excluded change doesn't run there),
    `arm` executes the same code as `cand` and uses `cand`'s measurement.
    """
    active = CHANGES if changes is None else tuple(changes)
    out = {
        "primary_no_loss": [],
        "ttfb_no_delay": [],
        "secondary_bounded": [],
        "memory_bound": [],
    }
    for c in cells:
        a = arm if arm in c["time"] else "cand"
        r, rss = c["time"][a], c["rss_ratio"][a]
        if rss > 1.10:
            out["memory_bound"].append(f"{place(c)}: peak RSS {rss:.4f}")
        runs = [x for x in changed(c["contract"], c["workers"], active) if f"no{x}" != arm]
        if c["contract"] == "ttfb":
            bound = 1.03 if c["file"] in PRIMARY else 1.05
            tie_lost = c["file"] in PRIMARY and bool(runs) and r[1] > 1
            if r[0] > bound or tie_lost:
                out["ttfb_no_delay"].append(f"{place(c)}: {show(r)}")
        elif c["file"] in PRIMARY and c["contract"] != "cold":
            if r[0] > 1.03 or (runs and r[1] > 1):
                out["primary_no_loss"].append(f"{place(c)}: {show(r)}")
        elif r[0] > 1.05:
            out["secondary_bounded"].append(f"{place(c)}: {show(r)}")
    return out


def fallback(cells, lost, changes=None):
    """In two-change mode, pick the first single-change arm (`no<c>`) whose remaining change shows
    its gain directly against `base` and passes every gate."""
    active = CHANGES if changes is None else tuple(changes)
    if not active:
        return None, "the candidate fails"
    for drop_c in active:
        arm = f"no{drop_c}"
        if any(lost[arm].values()):
            continue
        kept = [x for x in active if x != drop_c]
        if all(
            not check_gain(cells, x, lambda c, a=arm: c["time"].get(a, c["time"]["cand"]))
            for x in kept
        ):
            return arm, f"the combined candidate fails, and passes without {drop_c}"
    return None, "the combined candidate fails, and so does each single-change ablation"


def decide(own, lost, cells, changes=None):
    """Return (release_arm | 're-run' | None, reason)."""
    active = CHANGES if changes is None else tuple(changes)
    lost_clean = {arm: {g: why for g, why in gates.items() if why} for arm, gates in lost.items()}
    failed_own = [c for c, why in own.items() if why]
    if not failed_own and not lost_clean["cand"]:
        return "cand", "every gate passes"
    if not failed_own and list(lost_clean["cand"]) == ["primary_no_loss"]:
        return "re-run", "only primary_no_loss fails"
    if not active:
        why = ", ".join((["primary_gain"] if failed_own else []) + list(lost_clean["cand"].keys()))
        return None, f"failed gates: {why}"
    return fallback(cells, lost_clean, active)


def score(rows, cold=True, changes=None):
    """Score complete, in-order rows `[*schedule() entry, metric_ns, cpu_ns, peak_rss_kib]`.

    For `ttfb`, `metric_ns` is first-byte latency in nanoseconds; for all other contracts,
    `metric_ns` is wall time in nanoseconds.
    """
    active = CHANGES if changes is None else tuple(changes)
    ours = ("cand", *(f"no{c}" for c in active))
    expected = [k for k in schedule(active) if cold or k[1] != "cold"]
    need(len(rows) == len(expected), f"incomplete: {len(rows)} of {len(expected)} rows")
    got = {}
    for row, key in zip(rows, expected):
        ok = tuple(row[:6]) == key and len(row) == 9 and all(type(x) is int for x in row[6:])
        need(ok and 0 < row[6] < 120e9 and row[7] >= 0 and row[8] > 0, f"bad row {row}")
        if key[3]:
            got.setdefault((*key[:3], *key[4:]), []).append(row[6:])

    cells, controls = [], {}
    for file, contract, build, arms in steps(active):
        if contract == "cold" and not cold:
            continue

        def column(arm, t, i):
            return [x[i] for x in got[(file, contract, build, arm, t)]]

        for _, t in (a for a in arms if a[0] == "dup"):
            aa = ratio(column("dup", t, 0), column("base", t, 0))
            ok = contract == "cold" or (aa[1] >= 0.95 and aa[2] <= 1.05)
            controls[f"{file} {contract} {build} {t}T"] = {"aa": aa, "ok": ok}

        size = CORPORA[SMALL.get(file, file)]["decoded_bytes"]
        for t in sorted({t for _, t in arms}):
            here = [a for a, n in arms if n == t and a != "dup"]
            ns = {a: column(a, t, 0) for a in here}
            rss = {a: statistics.median(column(a, t, 2)) for a in here}
            cell = {
                "file": file,
                "contract": contract,
                "build": build,
                "workers": t,
                "ms": {a: interval([x / 1e6 for x in ns[a]], BATCH) for a in here},
                "gbps": (
                    {}
                    if contract == "ttfb"
                    else {a: interval([size / x for x in ns[a]], BATCH) for a in here}
                ),
                "cpus": {a: sum(column(a, t, 1)) / sum(ns[a]) for a in here},
                "rss_mib": {a: rss[a] / 1024 for a in here},
                "time": {a: ratio(ns[a], ns["base"]) for a in here if a != "base"},
                "rss_ratio": {a: rss[a] / rss["base"] for a in here if a != "base"},
                "own": {a[2:]: ratio(ns["cand"], ns[a]) for a in here if a[:2] == "no"},
            }
            cells.append(cell)

    bad = [k for k, v in controls.items() if not v["ok"]]
    report = {
        "valid": not bad,
        "controls": controls,
        "cells": cells,
        "cold": cold,
        "changes": list(active),
    }
    if bad:
        return {**report, "verdict": f"INVALID (A/A): {', '.join(bad)}", "release": None}
    report["own_gains"] = own = own_gains(cells, active)
    report["gates"] = lost = {arm: losses(cells, arm, active) for arm in ours}
    release, why = decide(own, lost, cells, active)
    if active:
        report["without_one"] = fallback(
            cells,
            {arm: {g: w for g, w in gs.items() if w} for arm, gs in lost.items()},
            active,
        )[0]
    verdict = {"cand": "PASS", "re-run": "RE-RUN", None: "FAIL"}.get(release, "PASS WITHOUT ONE")
    return {**report, "verdict": f"VALID: {verdict}: {why}", "release": release}

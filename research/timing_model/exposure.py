#!/usr/bin/env python3
"""How much of a stage's work the caller waits for: work is added to a stage, and the wait compared with the schedule's.

    exposure.py forecast EVIDENCE OUT                 what the schedule says, before any run
    exposure.py run WORK FILES_DIR FORECAST OUT       the same build with no work added, and with two doses
    exposure.py score FORECAST RUNS OUT

Every pass-1 or replay piece of a decode gets the same extra nanoseconds of spinning. A dose of 0 is the control,
so the build, the clock reads and the layout are the same on both sides. Adding work isn't removing it: this tests the
schedule that the page's "twice as fast" figures come from, and not those figures.
"""

import json
import math
import random
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import model  # noqa: E402
from measure import ENV, FILES, chunk_kib  # noqa: E402

USED = ("wd-256", "silesia", "r-src")
CONTRACTS = ("fresh", "stream")
WORKERS = (2, 4)
STAGES = {"pass1": 2, "replay": 4}  # (trace.rs's numbers)
DOSES = (0, 200_000, 600_000)  # (a piece of 1 MiB; a quarter of that when pieces are 256 KiB)
ROUNDS = 15


def each(name, workers, dose):
    """The nanoseconds that one piece gets."""
    return dose * chunk_kib(name, workers) // 1024


def cells(workers=WORKERS):
    return [(n, c, t, s) for n in USED for c in CONTRACTS for t in workers for s in STAGES]


def forecast(evidence, out, workers=WORKERS, raw=False):
    """`raw` leaves out the left-over factor, which has no reason to stretch added spinning. The VM's forecast had it."""
    fit = model.Fit(model.evidence(evidence), [n for n, f in FILES.items() if f["role"] == "price"])
    rows = []
    for n, c, t, s in cells(workers):
        was = fit.seconds(n, c, t, raw)
        # the calling thread's replays go by another name in the trace, and get no dose there
        rows.append([n, c, t, s, *(round(fit.seconds(n, c, t, raw, change={s + "+": each(n, t, d)}) - was) for d in DOSES[1:])])
    Path(out).write_text(json.dumps({"columns": ["file", "contract", "workers", "stage", *(f"added ns at {d}" for d in DOSES[1:])], "rows": rows}, indent=1) + "\n")
    for r in rows:
        print(*r[:4], *(f"{x / 1e6:.2f} ms" for x in r[4:]))


def run(work, where, said, out, rounds=ROUNDS):
    todo = [tuple(r[:4]) for r in json.loads(Path(said).read_text())["rows"]]
    rng, rows = random.Random(20270103), []
    with tempfile.NamedTemporaryFile("r") as t:
        for rnd in range(-1, rounds):  # (round -1 warms up, and is dropped)
            rng.shuffle(todo)
            for n, c, w, s in todo:
                doses = list(DOSES)
                rng.shuffle(doses)
                for d in doses:
                    subprocess.run([Path(work) / "traced", Path(where) / f"{n}.gz", str(w), c, t.name], check=True, stdout=subprocess.DEVNULL,
                                   env=ENV | {"UPIGZ_DOSE": f"{STAGES[s]},{each(n, w, d)}"})
                    t.seek(0)
                    head, *events = t.read().splitlines()
                    size, call, *_ = map(int, head.split())
                    if size != FILES[n]["decoded_bytes"]:
                        sys.exit(f"{n}: {size} bytes")
                    pieces = sum(e.split(" ", 1)[0] == str(STAGES[s]) for e in events)
                    if rnd >= 0:
                        rows.append([n, c, w, s, d, rnd, call, pieces])
    Path(out).write_text(json.dumps({"columns": ["file", "contract", "workers", "stage", "dose_ns", "round", "call_ns", "pieces"], "rows": rows}) + "\n")
    print(len(rows), "runs")


def score(said, runs, out):
    said = {tuple(r[:4]): r[4:] for r in json.loads(Path(said).read_text())["rows"]}
    got = {}
    for *k, d, rnd, call, pieces in model.load(runs)["rows"]:
        got.setdefault(tuple(k), {}).setdefault(rnd, {})[d] = call, pieces
    rows, misses = [], {d: [] for d in DOSES[1:]}
    for k, by_round in got.items():
        row = dict(zip(("file", "contract", "workers", "stage"), k))
        for d, want in zip(DOSES[1:], said[k]):
            diffs = [r[d][0] - r[0][0] for r in by_round.values()]
            seen, low, high = statistics.median(diffs), *model.median_interval(diffs)
            work = each(k[0], k[2], d) * statistics.median(r[d][1] for r in by_round.values())
            row[str(d)] = {"added_work_ns": work, "said_ns": want, "seen_ns": seen, "sure": [low, high],
                           "said_share": want / work, "seen_share": seen / work}
            misses[d].append(100 * abs(want / seen - 1) if seen > 0 else math.inf)
        rows.append(row)
    top = DOSES[-1]
    shares = [(r[str(top)]["said_share"], r[str(top)]["seen_share"]) for r in rows]
    data = {"cells": rows, "median_error": {str(d): statistics.median(v) for d, v in misses.items()},
            "even_split_error": statistics.median(100 * abs(r[str(top)]["added_work_ns"] / r["workers"] / r[str(top)]["seen_ns"] - 1) for r in rows),
            "said_share": statistics.median(a for a, _ in shares), "seen_share": statistics.median(b for _, b in shares)}
    data["holds"] = data["median_error"][str(top)] <= 20
    Path(out).write_text(json.dumps(data, indent=1) + "\n")
    for r in rows:
        v = r[str(top)]
        print(f"{r['file']:8} {r['contract']:6} {r['workers']} {r['stage']:6} said {v['said_ns'] / 1e6:6.2f} ms, seen {v['seen_ns'] / 1e6:6.2f} [{v['sure'][0] / 1e6:.2f}, {v['sure'][1] / 1e6:.2f}], of {v['added_work_ns'] / 1e6:.1f} added")
    print({k: v for k, v in data.items() if k != "cells"})


if __name__ == "__main__":
    what, *paths = sys.argv[1:]
    {"forecast": forecast, "run": run, "score": score}[what](*paths)

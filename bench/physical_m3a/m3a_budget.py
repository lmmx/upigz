"""The grid, and how many balanced cycles each of its cells needs, from #30's own i9 samples.

  python3 -I bench/physical_m3a/m3a_budget.py RUN_DIR [--write PLAN]

RUN_DIR is the `run` directory of the bench-i9-physical bundle. The A/A gate compares the candidate
with itself, so each cell is planned at the spread between processes that M3a had in the nearest cell
there, stretched, and at no less than a floor. The repaired decoder is M3a's engine with its stream's
bookkeeping rewritten, so the stream is stretched more.
"""

import argparse
import json
import math
import os
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import m3a  # noqa: E402  (it puts bench/physical_w5 and bench/physical on the path)

import power as base  # noqa: E402  (bench/physical/power.py)

panels = m3a.panels
WIDER, FLOOR = {"oneshot": 1.25, "stream": 2.0}, {"oneshot": 0.05, "stream": 0.04}
# M3a streaming in 256 KiB chunks, which #30 didn't run: the overnight run's, by W6's registration
QUARTER = {("wd-256", 10): 0.026, ("wd-256", 20): 0.017, ("wd-64", 10): 0.017, ("wd-64", 20): 0.017}
MISS, FITS = 0.02, 0.85
STREAM = {4: "4/6", 10: "8/8", 20: "8/8"}  # untimed/timed calls of a process
START_MS = {"wd-256": 190, "wd-64": 150, "source-32": 145, "binary-32": 145, "binary": 135, "source": 130, "heldout-docs": 145}
# the nearest corpus of #30's, and how many times its decode this one's is planned to take
LIKE = {"heldout-docs": ("binary", 2.5), "source-32": ("binary", 2), "binary-32": ("binary", 2.5)}


def grid():
    """The cells: (decision, mode, corpus, threads)."""
    out = [(r, "stream", c, t) for r, t in m3a.CHUNK_ROUTES.items() for c in ("wd-256", "wd-64", "source-32", "binary-32", "heldout-docs")]
    out += [("guard", "oneshot", c, t) for c in ("wd-256", "wd-64") for t in (4, 10, 20)]
    out += [("guard", "oneshot", c, t) for c in ("binary", "heldout-docs", "source") for t in (10, 20)]
    out += [("guard", "stream", c, t) for c in ("wd-256", "wd-64") for t in (4, 10, 20)]
    out += [("guard", "stream", c, t) for c in ("binary", "heldout-docs") for t in (10, 20)]
    return out


def panel(cell, batches):
    route, mode, c, t = cell
    same = m3a.CHUNK.get(c, 1024)
    cand, ctrl = (m3a.NEW_CHUNK, m3a.OLD_CHUNK) if route in m3a.CHUNK_ROUTES else (same, same)
    how = STREAM[t] if mode == "stream" else "calloc_4k"
    return {"route": route, "mode": mode, "how": how, "corpus": c, "threads": t, "cand": f"{m3a.CANDIDATE}:{t}:{cand}", "ctrl": f"{m3a.M3A}:{t}:{ctrl}", "batches": batches}


def observed(d):
    """{(mode, corpus, threads): (M3a's widest spread of a sample over arms and layouts, its decode's ms)}"""
    ms = {}
    for s in m3a.score.lines(os.path.join(d, "samples.jsonl")):
        mode, how, rest = s["panel"].split("-", 2)
        if how != "madv_hugepage" and s["arm"][:4] != "ctrl":
            corpus, threads = rest.rsplit("-", 1)
            for metric in ("api", "drop_inc") if mode == "oneshot" else ("api",):
                ms.setdefault((mode, corpus, int(threads)), {}).setdefault((s["arm"], metric), []).extend(m3a.score.times([s], metric))
    return {k: (max(statistics.stdev([math.log(x) for x in v]) for v in a.values()), statistics.fmean(a["cand-D", "api"])) for k, a in ms.items()}


def planned(cell, seen):
    """(the nearest spread, the planned one, the mean ms of a decode)"""
    route, mode, c, t = cell
    like, times = LIKE.get(c, (c, 1))
    widest, ms = seen[mode, like, t]
    if route in m3a.CHUNK_ROUTES:
        widest = max(widest, QUARTER.get((like, t), 0))
    return widest, max(FLOOR[mode], WIDER[mode] * widest), ms * times


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--write", help="put the panels into this plan")
    ap.add_argument("--runs", type=int, default=400)
    a = ap.parse_args()
    seen, cells = observed(a.run), grid()
    tests = len(panels.LAYOUTS) * sum(2 if c[1] == "oneshot" else 1 for c in cells)
    out, plan, seconds, rounds = [], [], 0.0, 0
    print("| cell | nearest spread on the i9 | planned | rounds | minutes |\n|---|---:|---:|---:|---:|")
    for cell in cells:
        route, mode, c, t = cell
        widest, sd, ms = planned(cell, seen)
        n = base.rounds_for(sd, MISS / tests, 24)
        p = panel(cell, n // 24)
        calls = sum(map(int, p["how"].split("/"))) + 1 if mode == "stream" else 1
        s = (n + n // 24) * panels.CYCLE * (START_MS[c] + calls * ms) / 1000 + 2.5 * n / 24
        seconds, rounds = seconds + s, rounds + n
        plan += [(sd, n)] * (2 if mode == "oneshot" else 1)  # (as two metrics are judged)
        out.append(p)
        print(f"| {route} {'fresh' if mode == 'oneshot' else mode} {c} {t} | {widest:.1%} | {sd:.1%} | {n} | {s / 60:.1f} |")
    print(f"\n{len(cells)} cells, {tests} A/A intervals, {rounds} rounds, {rounds * panels.CYCLE} timed processes, about {seconds / 3600:.1f} hours")
    print("\n| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |\n|---:|---:|---:|---:|")
    for more, shared, copies in ((1, 0, 0), (1, 0.02, 0), (1, 0, 0.01), (1.15, 0, 0), (1.25, 0, 0)):
        ok = base.simulate([(more * sd, n) for sd, n in plan], a.runs, shared, copies)
        print(f"| {more:g} times | {shared:.0%} | {copies:.0%} | {ok:.0%} |")
    if a.write:
        with open(a.write) as f:
            p = json.load(f)
        if seconds > FITS * p["budget_seconds"]:
            sys.exit(f"{seconds / 3600:.1f} hours don't fit the recipe's {p['budget_seconds'] / 3600:g} with room to spare")
        p["panels"] = out
        with open(a.write, "w") as f:
            f.write(json.dumps(p, indent=1) + "\n")


if __name__ == "__main__":
    main()

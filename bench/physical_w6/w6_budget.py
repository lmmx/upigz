"""W6's grid, and how many balanced cycles each of its cells needs, from #30's own i9 samples.

  python3 -I bench/physical_w6/w6_budget.py RUN_DIR [--write PLAN]

RUN_DIR is the `run` directory of the bench-i9-physical bundle. The A/A gate compares the candidate
with itself, so each cell is planned at the spread between processes that M3a, the candidate there,
had in the nearest cell, stretched, and at no less than a floor. (M0's spread, 8.4% in one cell, is
no guide.) W6's fresh decoder is M3a's with another finder. Its streaming decoder is new, so it is
stretched more. No i9 run has had a file with stored blocks, so those cells have a higher floor.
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
import w6  # noqa: E402  (it puts bench/physical_w5 and bench/physical on the path)

import power as base  # noqa: E402  (bench/physical/power.py)

panels = w6.panels
WIDER, FLOOR = {"oneshot": 1.25, "stream": 2.0}, {"oneshot": 0.05, "stream": 0.04}
WIDER_STORED, FLOOR_STORED = {"oneshot": 1.5, "stream": 2.5}, {"oneshot": 0.08, "stream": 0.06}
# M3a streaming in 256 KiB chunks, which #30 didn't run: the overnight run's, as a process of 8 calls
# would show it (the spread of means of 8 calls in a row, and of whole starts, added in quadrature).
# The same sum in 1 MiB gives 1.3, 0.6, 2.1 and 3.4% where #30's processes had 1.4, 0.5, 1.6 and 2.5%
QUARTER = {("wd-256", 10): 0.026, ("wd-256", 20): 0.017, ("wd-64", 10): 0.017, ("wd-64", 20): 0.017}
MISS, FITS = 0.02, 0.85  # (#30's hours were estimated the same way at 5.2, and it took 4.6)
STREAM = {4: "4/6", 10: "8/8", 20: "8/8"}  # untimed/timed calls of a process
START_MS = {"wd-256": 190, "wd-64": 150, "binary": 135, "source": 130, "heldout-docs": 145, "stored-6": 125, "mixed-6": 125, "inter-96": 165}
STORED = ("stored-6", "mixed-6", "inter-96")
MOST = ("wd-256", "wd-64", "binary", "heldout-docs")
# the nearest corpus of #30's
LIKE = {"heldout-docs": "binary", "stored-6": "binary", "mixed-6": "binary", "inter-96": "wd-64"}
HIGH, DIRECT, SPLIT = "w5_highthread", "w5_direct_1t", "w5_split_direct_2t"


# how many times M3a's decode of that corpus each decoder's is planned to take (cloud VM, rounded up)
TIMES = {
    "heldout-docs": {"": 2.5}, "stored-6": {"": 0.6, w6.M3A: 5, DIRECT: 0.3}, "mixed-6": {"": 0.7, w6.M3A: 3, DIRECT: 0.4},
    "inter-96": {"": 2.5, w6.M3A: 9, DIRECT: 1.5},
}  # fmt: skip


def grid():
    """The cells: (decision, corpus, threads, control, the control's threads, its chunk)."""
    many, chunk = (4, 10, 20), lambda c: w6.CHUNK.get(c, 1024)
    out = [("stream", c, t, w6.M3A, t, chunk(c)) for c in MOST for t in many]
    out += [("stream", c, t, HIGH, t, chunk(c)) for c in (*MOST, "mixed-6", "inter-96") for t in many]
    # the overnight run had M3a a fifth to a third faster in these chunks at 10 and 20 threads, and
    # ahead of M1 wherever M1 had been the stronger
    out += [("stream", c, t, a, t, 256) for a in (w6.M3A, HIGH) for c in ("wd-256", "wd-64") for t in many]
    out += [("single", c, t, DIRECT, 1, 1024) for c, t in (("mixed-6", 4), ("inter-96", 4), ("inter-96", 10), ("inter-96", 20))]
    out += [("stored", c, t, w6.M3A, t, 1024) for c in STORED for t in many]
    out += [("stored", c, t, DIRECT, 1, 1024) for c, t in (("stored-6", 4), ("mixed-6", 4), ("inter-96", 4), ("inter-96", 10), ("inter-96", 20))]
    out += [("stored", "inter-96", t, HIGH, t, 1024) for t in many] + [("stored", "inter-96", 4, SPLIT, 2, 1024)]
    out += [("guard", c, t, w6.M3A, t, chunk(c)) for c in MOST for t in many]
    out += [("guard", "source", t, w6.M3A, t, chunk("source")) for t in (10, 20)]
    # the fresh cells where the overnight run had M3a faster in a quarter of the usual chunk
    out += [("guard", "wd-64", 20, w6.M3A, 20, 256)] + [("guard", "source", t, w6.M3A, t, 16) for t in (10, 20)]
    return out


def panel(cell, batches):
    route, c, t, ctrl, ctrl_t, k = cell
    mode = w6.MODE[route]
    how = STREAM[t] if mode == "stream" else "calloc_4k"
    return {"route": route, "mode": mode, "how": how, "corpus": c, "threads": t, "cand": f"{w6.CANDIDATE}:{t}:{k}", "ctrl": f"{ctrl}:{ctrl_t}:{k}", "batches": batches}


def observed(d):
    """{(mode, corpus, threads): (M3a's widest spread of a sample over arms and layouts, its decode's ms)}"""
    ms = {}
    for s in w6.score.lines(os.path.join(d, "samples.jsonl")):
        mode, how, rest = s["panel"].split("-", 2)
        if how != "madv_hugepage" and s["arm"][:4] != "ctrl":
            corpus, threads = rest.rsplit("-", 1)
            for metric in ("api", "drop_inc") if mode == "oneshot" else ("api",):
                ms.setdefault((mode, corpus, int(threads)), {}).setdefault((s["arm"], metric), []).extend(w6.score.times([s], metric))
    return {k: (max(statistics.stdev([math.log(x) for x in v]) for v in a.values()), statistics.fmean(a["cand-D", "api"])) for k, a in ms.items()}


def planned(cell, seen):
    """(the nearest spread, the planned one, the mean ms of a decode over a round's processes)"""
    route, c, t, ctrl, ctrl_t, k = cell
    mode, like, times = w6.MODE[route], LIKE.get(c, c), TIMES.get(c, {"": 1})
    ms = lambda arm, n: seen[mode, like, n][1] * times.get(arm, times[""])  # noqa: E731
    widest = seen[mode, like, t][0]
    if (mode, k) == ("stream", 256):
        widest = max(widest, QUARTER.get((c, t), 0))
    wider, floor = (WIDER_STORED, FLOOR_STORED) if c in STORED else (WIDER, FLOOR)
    # (#30 had no 2 threads: planned as 1. W5 is planned as M3a.)
    return widest, max(floor[mode], wider[mode] * widest), (2 * ms("", t) + ms(ctrl, 1 if ctrl_t == 2 else ctrl_t)) / 3


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--write", help="put the panels into this plan")
    ap.add_argument("--runs", type=int, default=400)
    a = ap.parse_args()
    seen, cells = observed(a.run), grid()
    tests = len(panels.LAYOUTS) * sum(2 if w6.MODE[c[0]] == "oneshot" else 1 for c in cells)
    out, plan, seconds, rounds = [], [], 0.0, 0
    print("| cell | control | nearest spread on the i9 | planned | rounds | cycles | minutes |\n|---|---|---:|---:|---:|---:|---:|")
    for cell in cells:
        route, c, t, ctrl, _, k = cell
        widest, sd, ms = planned(cell, seen)
        n = base.rounds_for(sd, MISS / tests, 24)
        p = panel(cell, n // 24)
        calls = sum(map(int, p["how"].split("/"))) + 1 if p["mode"] == "stream" else 1
        s = (n + n // 24) * panels.CYCLE * (START_MS[c] + calls * ms) / 1000 + 2.5 * n / 24
        seconds, rounds = seconds + s, rounds + n
        plan += [(sd, n)] * (2 if p["mode"] == "oneshot" else 1)  # (as two metrics are judged)
        out.append(p)
        print(f"| {route} {c} {t} | {ctrl}{f', {k} KiB' if k != w6.CHUNK.get(c, 1024) else ''} | {widest:.1%} | {sd:.1%} | {n} | {n // panels.CYCLE} | {s / 60:.1f} |")
    print(f"\n{len(cells)} cells, {tests} A/A intervals, {rounds} rounds, {rounds * panels.CYCLE} timed processes, about {seconds / 3600:.1f} hours")
    print("\n| spread, against the plan's | shared by a batch | lasting difference between copies | runs with every A/A cell inside |\n|---:|---:|---:|---:|")
    for more, shared, copies in ((0.8, 0, 0), (1, 0, 0), (1, 0.02, 0), (1, 0.05, 0), (1, 0, 0.01), (1, 0, 0.02), (1.15, 0, 0), (1.25, 0, 0), (1.5, 0, 0)):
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

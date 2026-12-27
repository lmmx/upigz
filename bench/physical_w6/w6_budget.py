"""W6's grid, and how many balanced cycles each of its cells needs, from #30's own i9 samples.

  python3 -I bench/physical_w6/w6_budget.py RUN_DIR [--write PLAN]

RUN_DIR is the `run` directory of the bench-i9-physical bundle. As in bench/physical_w5/budget.py,
which reads it, each cell is planned at the widest spread that either of #30's programs had in the
nearest cells, stretched, and at no less than a floor. No i9 run has had a file with stored blocks,
and theirs are short decodes, so those cells are stretched further and have a higher floor.
"""

import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import w6  # noqa: E402  (it puts bench/physical_w5 and bench/physical on the path)

import budget as w5_budget  # noqa: E402  (bench/physical_w5/budget.py)
import power as base  # noqa: E402  (bench/physical/power.py)

panels = w6.panels
WIDER, FLOOR = 1.25, {"oneshot": 0.05, "stream": 0.03}
WIDER_STORED, FLOOR_STORED = 1.5, {"oneshot": 0.08, "stream": 0.05}
MISS, FITS = 0.02, 0.8
STREAM = {4: "4/6", 10: "8/8", 20: "8/8"}  # untimed/timed calls of a process
START_MS = {"wd-256": 190, "wd-64": 150, "binary": 135, "source": 130, "heldout-docs": 145, "stored-6": 125, "mixed-6": 125, "inter-96": 165}
CHUNK = {"binary": 256, "source": 64}  # KiB; 1024 for the others
STORED = ("stored-6", "mixed-6", "inter-96")
MOST = ("wd-256", "wd-64", "binary", "heldout-docs")
# the nearest corpus of #30's, and how many times as long a decode is planned to take
LIKE = {"heldout-docs": ("binary", 2), "stored-6": ("binary", 3), "mixed-6": ("binary", 2), "inter-96": ("wd-64", 4)}
HIGH, DIRECT = "w5_highthread", "w5_direct_1t"


def grid():
    """The cells: (decision, corpus, threads, control, the control's threads, its chunk)."""
    many, chunk = (4, 10, 20), lambda c: CHUNK.get(c, 1024)
    out = [("stream", c, t, w6.M3A, t, chunk(c)) for c in MOST for t in many]
    # where the overnight run had M1 level with M3a or ahead of it
    out += [("stream", c, t, w6.M1, t, chunk(c)) for c, t in (("wd-64", 10), ("wd-64", 20), ("wd-256", 20))]
    out += [("stream", c, t, HIGH, t, chunk(c)) for c in (*MOST, "mixed-6", "inter-96") for t in (10, 20)]
    out += [("stored", c, t, w6.M3A, t, 1024) for c in STORED for t in many]
    out += [("stored", c, t, DIRECT, 1, 1024) for c, t in (("stored-6", 4), ("mixed-6", 4), ("inter-96", 4), ("inter-96", 10), ("inter-96", 20))]
    out += [("stored", "inter-96", t, HIGH, t, 1024) for t in many]
    out += [("guard", c, t, w6.M3A, t, chunk(c)) for c in MOST for t in many]
    out += [("guard", "source", t, w6.M3A, t, chunk("source")) for t in (10, 20)]
    return out


def panel(cell, batches):
    route, c, t, ctrl, ctrl_t, k = cell
    mode = w6.MODE[route]
    how = STREAM[t] if mode == "stream" else "calloc_4k"
    return {"route": route, "mode": mode, "how": how, "corpus": c, "threads": t, "cand": f"{w6.CANDIDATE}:{t}:{k}", "ctrl": f"{ctrl}:{ctrl_t}:{k}", "batches": batches}


def planned(cell, seen):
    """(the nearest spread, the planned one, a decode's ms)"""
    route, c, t, _, ctrl_t, _ = cell
    mode, (like, times) = w6.MODE[route], LIKE.get(c, (c, 1))
    near = [seen[mode, like, n] for n in {t, ctrl_t}]
    widest, ms = max(s for s, _ in near), max(m for _, m in near) * times
    wider, floor = (WIDER_STORED, FLOOR_STORED) if c in STORED else (WIDER, FLOOR)
    return widest, max(floor[mode], wider * widest), ms


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--write", help="put the panels into this plan")
    ap.add_argument("--runs", type=int, default=400)
    a = ap.parse_args()
    seen, cells = w5_budget.observed(a.run), grid()
    tests = len(panels.LAYOUTS) * sum(2 if w6.MODE[c[0]] == "oneshot" else 1 for c in cells)
    out, plan, seconds, rounds = [], [], 0.0, 0
    print("| cell | control | nearest spread on the i9 | planned | rounds | cycles | minutes |\n|---|---|---:|---:|---:|---:|---:|")
    for cell in cells:
        route, c, t, ctrl, _, _ = cell
        widest, sd, ms = planned(cell, seen)
        n = base.rounds_for(sd, MISS / tests, 24)
        p = panel(cell, n // 24)
        calls = sum(map(int, p["how"].split("/"))) + 1 if p["mode"] == "stream" else 1
        s = (n + n // 24) * panels.CYCLE * (START_MS[c] + calls * ms) / 1000 + 2.5 * n / 24
        seconds, rounds = seconds + s, rounds + n
        plan += [(sd, n)] * (2 if p["mode"] == "oneshot" else 1)  # (as two metrics are judged)
        out.append(p)
        print(f"| {route} {c} {t} | {ctrl} | {widest:.1%} | {sd:.1%} | {n} | {n // panels.CYCLE} | {s / 60:.1f} |")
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

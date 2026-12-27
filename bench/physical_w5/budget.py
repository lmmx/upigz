"""W5's grid, and how many balanced cycles each of its cells needs, from #30's own i9 samples.

  python3 -I bench/physical_w5/budget.py RUN_DIR [--write PLAN]

RUN_DIR is the `run` directory of the bench-i9-physical bundle: W3's M3a on the same i9, by the same
method. It shows how much one process of an arm differs from the next. W5 has never run there, so each
of its cells is planned at the widest spread that M3a had in the nearest cells, stretched by WIDER, at
no less than FLOOR, and for no fewer than LEAST rounds. #30's control is left out: M0 is in no cell
here, and only the candidate's two arms decide an A/A interval.

The gate and the arithmetic are bench/physical/power.py's: every A/A interval, in each layout, lies
inside [0.95, 1.05], and the chance that any interval of the whole grid misses is MISS.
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
import w5  # noqa: E402  (it puts bench/physical on the path)

import power as base  # noqa: E402  (bench/physical/power.py)

panels, score = w5.panels, w5.score
# W5's own spread there is not known. On a 4-CPU VM its processes differed by up to 1.6 times as much as
# W3's in the same cell, and by 1.8 when the reviewer repeated it (30 of each; a rough figure)
WIDER = 1.8
LEAST = 96  # #30's own least: four batches, so that one bad batch isn't half of a cell
FLOOR = {"oneshot": 0.05, "stream": 0.03}
MISS = 0.02
FITS = 0.8  # the most of the recipe's time budget that the prediction may take
STREAM = {1: "2/3", 2: "3/4", 4: "4/6", 10: "8/8", 20: "8/8"}  # untimed/timed calls of a process
START_MS = {"wd-256": 190, "wd-64": 150, "binary": 135, "source": 130, "heldout-docs": 145}
M1, DIRECT, W3_DIRECT = "w3_m1_lin_composed", "w5_direct_1t", "w3_fast_bce_direct"
M3A, CHUNK = w5.M3A, w5.CHUNK
# M3a's faster chunks at 10 and 20 threads in the overnight run, a quarter of those it was qualified with
QUARTER = {"wd-256": 256, "wd-64": 256, "source": 16}
# what #30 measured in place of a cell it doesn't have
NEAR = {1: (1,), 2: (1, 4), 4: (4,), 10: (10,), 20: (20,)}
LIKE = {"heldout-docs": "binary"}


def grid():
    """The cells: (route, mode, corpus, threads, candidate's chunk, control)."""
    out = []
    for mode in ("oneshot", "stream"):
        for c in CHUNK:
            out.append(("direct", mode, c, 1, 1024, f"{W3_DIRECT}:1:1024"))
        for c in ("wd-256", "wd-64", "binary", "heldout-docs"):
            for ctrl in (f"{M3A}:2:{CHUNK[c]}", f"{DIRECT}:1:1024"):
                out.append(("split", mode, c, 2, CHUNK[c], ctrl))
        # the whole input is under two default chunks, so W5 decodes it on one thread
        for t in (10, 20):
            for chunk in (CHUNK["source"], QUARTER["source"]):
                out.append(("bypass", mode, "source", t, 1024, f"{M3A}:{t}:{chunk}"))
    for c in ("wd-256", "wd-64", "binary", "heldout-docs"):
        for t in (4, 10, 20):
            out.append(("high", "stream", c, t, CHUNK[c], f"{M3A}:{t}:{CHUNK[c]}"))
    # both decoders in the smaller chunks (`binary` has them already)
    for c in ("wd-256", "wd-64"):
        for t in (4, 10, 20):
            out.append(("high", "stream", c, t, QUARTER[c], f"{M3A}:{t}:{QUARTER[c]}"))
    # where the overnight run had M1 level with M3a or ahead of it
    for c, t in (("wd-64", 10), ("wd-64", 20), ("wd-256", 20)):
        out.append(("high", "stream", c, t, CHUNK[c], f"{M1}:{t}:{CHUNK[c]}"))
    return out


def observed(d):
    """{(mode, corpus, threads): (widest spread of a sample of M3a over layouts, its decode's ms)}"""
    ms = {}
    for s in score.lines(os.path.join(d, "samples.jsonl")):
        mode, how, rest = s["panel"].split("-", 2)
        if how != "madv_hugepage" and not s["arm"].startswith("ctrl"):
            corpus, threads = rest.rsplit("-", 1)  # (a corpus may have a dash)
            at = ms.setdefault((mode, corpus, int(threads)), {})
            for metric in ("api", "drop_inc") if mode == "oneshot" else ("api",):
                at.setdefault((s["arm"], metric), []).extend(score.times([s], metric))
    return {k: (max(statistics.stdev([math.log(x) for x in v]) for v in a.values()), statistics.fmean(a["cand-D", "api"])) for k, a in ms.items()}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--write", help="put the panels into this plan")
    ap.add_argument("--runs", type=int, default=400)
    a = ap.parse_args()
    seen, cells = observed(a.run), grid()
    tests = len(panels.LAYOUTS) * sum(2 if c[1] == "oneshot" else 1 for c in cells)
    out, plan, seconds, rounds = [], [], 0.0, 0
    print("| cell | control | nearest spread on the i9 | planned | rounds | cycles | minutes |\n|---|---|---:|---:|---:|---:|---:|")
    for route, mode, corpus, t, chunk, ctrl in cells:
        # (`bypass` meets a control on many threads with a decoder on one)
        near = [seen[mode, LIKE.get(corpus, corpus), n] for n in NEAR[t] + ((1,) if route == "bypass" else ())]
        widest, ms = max(s for s, _ in near), max(m for _, m in near) * (2 if corpus == "heldout-docs" else 1)
        sd = max(FLOOR[mode], WIDER * widest)
        n = max(LEAST, base.rounds_for(sd, MISS / tests, 24))
        how = STREAM[t] if mode == "stream" else "calloc_4k"
        calls = sum(map(int, how.split("/"))) + 1 if mode == "stream" else 1
        s = (n + n // 24) * panels.CYCLE * (START_MS[corpus] + calls * ms) / 1000 + 2.5 * n / 24
        seconds += s
        plan += [(sd, n)] * (2 if mode == "oneshot" else 1)  # (as two metrics are judged)
        rounds += n
        out.append({"route": route, "mode": mode, "how": how, "corpus": corpus, "threads": t, "cand": f"{w5.CANDIDATE}:{t}:{chunk}", "ctrl": ctrl, "batches": n // 24})
        print(f"| {route} {mode} {corpus} {t} | {ctrl} | {widest:.1%} | {sd:.1%} | {n} | {n // panels.CYCLE} | {s / 60:.1f} |")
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

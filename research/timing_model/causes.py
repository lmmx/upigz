#!/usr/bin/env python3
"""What the i9's counters say, by the registration's rules 2, 3 and 7, fixed before the data.

    causes.py COUNTERS ACCOUNT OUT

A rate is the median over the rounds, and each event is divided by the cycles of its own run, since groups are separate runs.
"""

import json
import lzma
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from model import ID  # noqa: E402

BOUND = 0.20  # of cycles for memory, of slots for branches
SHARED = 0.65  # ten workers on 5 cores, over ten on 10
# The closed first-pass cursor against 0.1.5, in pass 1: research/015-parallel-front, research/front/TRAFFIC.md
# (Cachegrind, Wikidata streaming, 16 workers, layout D). Taken as the most a subset could remove
REMOVED = {"instructions": 1 - 1809.19 / 1875.36, "stores": 1 - 153.08 / 198.27}
NEEDED = 0.03  # of the wait
STAGES = ("pass1", "replay", "direct")


def rates(rows, groups):
    """{file/contract/workers or place: {stage: {event: per cycle}}}"""
    seen = {}
    for name, contract, where, group, _, _, got in rows:
        for stage in STAGES:
            row = got.get(str(ID[stage]))
            if row and row[2]:
                cell = seen.setdefault(f"{name}/{contract}/{where}", {}).setdefault(stage, {})
                cell.setdefault("instructions", []).append(row[3] / row[2])
                for event, count in zip(groups[group], row[5:8]):
                    cell.setdefault(event, []).append(count / row[2])
                if group == "sharing" and row[6]:
                    cell.setdefault("alone", []).append(row[5] / row[6])
    return {k: {s: {e: statistics.median(v) for e, v in c.items()} for s, c in stages.items()} for k, stages in seen.items()}


def bound(r):
    """Rule 2 for one stage of one cell. Two threads at work on a core have half of its 4 slots each."""
    width = 4 * (r["alone"] + (1 - r["alone"]) / 2)
    bad = (r["uops_issued"] - r["retire_slots"]) / width + r["recovery_cycles"]
    return {"slots_per_cycle": width, "retiring": r["retire_slots"] / width, "bad_speculation": bad, "memory": r["stalls_l2_miss"],
            "memory_bound": r["stalls_l2_miss"] >= BOUND, "branch_bound": bad >= BOUND}


def sharing(times):
    """Rule 3, for each contract: the speed of ten workers on 5 cores over ten on 10."""
    got = {}
    for name, contract, place, _, ns, *_ in times:
        got.setdefault((contract, name), {}).setdefault(place, []).append(ns)
    out = {}
    for (contract, name), at in got.items():
        if {"10 on 10 cores", "10 on 5 cores"} <= set(at):
            speed = statistics.median(at["10 on 10 cores"]) / statistics.median(at["10 on 5 cores"])
            out.setdefault(contract, {"speed": {}})["speed"][name] = speed
    for row in out.values():
        row["interferes"] = sum(s < SHARED for s in row["speed"].values()) >= 4
    return out


def cursor(cells, account):
    """Rule 7: whether any part of the cursor could be worth a new test, on Wikidata streaming at 10 and 20 workers."""
    rows = {}
    for workers in (10, 20):
        r = cells[f"wd-256/stream/{workers}"]["pass1"]
        b = bound(r)
        wall = next(c["wall"] for c in account["cells"] if (c["file"], c["contract"], c["workers"]) == ("wd-256", "stream", workers))
        share = wall.get("huffman", 0) + wall.get("tables", 0)
        saves = {"instructions": REMOVED["instructions"] * share, "stores": r["stalls_stores"] * REMOVED["stores"] * share}
        rows[str(workers)] = {**b, "share": share, "stalls_stores": r["stalls_stores"], "saves": saves, "passes": {
            "instructions": not b["branch_bound"] and b["retiring"] >= 0.5 and saves["instructions"] >= NEEDED,
            "stores": not b["branch_bound"] and r["stalls_stores"] >= BOUND and saves["stores"] >= NEEDED}}
    return {"workers": rows, "earns_a_test": [k for k in REMOVED if all(r["passes"][k] for r in rows.values())]}


def main():
    counters, account, out = map(Path, sys.argv[1:4])
    d = json.loads(lzma.open(counters).read())
    cells = rates(d["workers"] + d["placed"], d["groups"])
    full = {"uops_issued", "recovery_cycles", "stalls_l2_miss", "alone"}
    got = {"rates": cells, "bound": {k: {s: bound(r) for s, r in c.items() if full <= set(r)} for k, c in cells.items()},
           "sharing": sharing(d["placed_times"])}
    got["cursor"] = None if d["soft"] else cursor(cells, json.loads(account.read_text()))
    out.write_text(json.dumps(got, indent=1) + "\n")
    print("CAUSES", json.dumps({"sharing": {c: v["interferes"] for c, v in got["sharing"].items()},
                                "cursor earns a test by": got["cursor"] and got["cursor"]["earns_a_test"]}), flush=True)


if __name__ == "__main__":
    main()

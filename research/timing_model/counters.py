#!/usr/bin/env python3
"""Hardware counters by stage, and two threads on one core against two cores. The i9 only.

    counters.py WORK_WITH_COUNTING_BUILD FILES_DIR OUT [--soft]

The counting copy of the crate reads each thread's own counters where a stage begins and ends. Three
events fit beside the three fixed ones, so each group below is its own run. Times come from elsewhere:
reading counters costs time. Only user-mode work is counted. Page faults stand for the kernel's part.

Event codes are Intel's own for this processor (perfmon, SKL/events/skylake_core.json V59, which its
mapfile gives for 06-A5H).
"""

import argparse
import json
import os
import random
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from measure import CONTRACTS, ENV, WORKERS, plain, write  # noqa: E402

FIXED = ["cycles", "instructions", "ref_cycles"]
# At most three to a group. A core shared by two threads has four general counters for each, and the kernel's
# watchdog, where it is on, holds the fixed cycle counter, so that `cycles` takes one of the four
GROUPS = {
    # execution stopped, and the deepest level that a demand load was waiting for
    "stalls": {"stalls_total": 0x40004A3, "stalls_mem_any": 0x140014A3, "stalls_l2_miss": 0x50005A3},
    "deep": {"stalls_l1d_miss": 0xC000CA3, "stalls_l3_miss": 0x60006A3, "stalls_stores": 0x40A6},
    # four issue slots a cycle: used, wasted, or not filled
    "slots": {"uops_issued": 0x10E, "fetch_bubbles": 0x19C, "retire_slots": 0x2C2},
    "branches": {"branches": 0xC4, "branch_misses": 0xC5, "recovery_cycles": 0x10D},
    # lines that moved, prefetches included
    "lines": {"l1d_lines_in": 0x151, "l2_lines_in": 0x1FF1, "l2_writebacks": 0x40F0},
    "l3": {"l3_demand_misses": 0x412E, "l3_miss_loads": 0x20D1, "reads_offcore": 0x8B0},
    # (the first two count the same slow clock: when this thread's sibling was halted, and all of it)
    "sharing": {"clock_alone": 0x23C, "clock": 0x13C, "all_offcore": 0x80B0},
}
PLACED = ("stalls", "slots", "branches", "sharing")
FILES_USED = ("wd-256", "silesia", "r-src", "web-google", "kafka-jars")  # (JSON, mixed, and the three worst-fitted)
# One core has processors n and n+10 (checked before use)
PLACES = {
    "5 on 5 cores": (5, "0-4"), "10 on 10 cores": (10, "0-9"), "10 on 5 cores": (10, "0-4,10-14"),
    "20 on 10 cores": (20, "0-19"),
}


def siblings():
    """Whether processors n and n+10 share a core, as PLACES assumes."""
    def said(n):
        return Path(f"/sys/devices/system/cpu/cpu{n}/topology/thread_siblings_list").read_text().strip()

    return all(said(n) == f"{n},{n + 10}" for n in range(10))


def counted(work, gz, contract, workers, group, cpus=None, soft=False):
    """One counted decode: {stage: [events, ns, fixed..., group..., page faults]}."""
    env = ENV | {"UPIGZ_PMC": ",".join(hex(e) for e in GROUPS[group].values())} | ({"UPIGZ_PMC_SOFT": "1"} if soft else {})
    with tempfile.NamedTemporaryFile("r") as out:
        cmd = (["taskset", "-c", cpus] if cpus else []) + [str(work / "traced-pmc"), str(gz), str(workers), contract, out.name]
        subprocess.run(cmd, check=True, env=env, stdout=subprocess.DEVNULL)
        head, *events = out.read().splitlines()
    got = {}
    for e in events:
        stage, _, _, t0, t1, *rest = map(int, e.split())
        row = got.setdefault(stage, [0] * 10)
        for i, x in enumerate([1, t1 - t0, *rest[4:12]]):
            row[i] += x
    return int(head.split()[1]), got


def check(work, where):
    """Every group once, before a long run depends on them. The program stops on one it can't have to itself."""
    for g in GROUPS:
        _, got = counted(work, where / "small-binary.gz", "fresh", 2, g)
        cycles = sum(row[2] for row in got.values())
        if cycles < 1e6 or not any(sum(row[i] for row in got.values()) for i in (5, 6, 7)):
            sys.exit(f"the counters of {g} read nothing")
    print("COUNTERS", len(GROUPS), "groups open and count", flush=True)


def pinned(work, gz, contract, workers, cpus, where):
    """The published crate's own time on those processors."""
    old = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {n for a, b in (p.split("-") for p in cpus.split(",")) for n in range(int(a), int(b) + 1)})
    try:
        return plain(work, where, gz, contract, workers)
    finally:
        os.sched_setaffinity(0, old)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("work", type=Path)
    ap.add_argument("where", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--soft", action="store_true", help="no hardware events: to test this script in a VM")
    a = ap.parse_args()
    places = PLACES if not a.soft else {"2 on 2": (2, "0-1")}
    if not a.soft and not siblings():
        sys.exit("processors n and n+10 don't share a core")
    rng, rows, placed, times = random.Random(20270102), [], [], []
    cells = [(n, c, t, g, None) for n in FILES_USED for c in CONTRACTS[:2] for t in WORKERS for g in GROUPS]
    cells += [(n, c, p, g, True) for n in FILES_USED for c in CONTRACTS[:2] for p in places for g in PLACED]
    for rnd in range(a.rounds):
        rng.shuffle(cells)
        for n, c, t, g, where in cells:
            workers, cpus = places[t] if where else (t, None)
            call, got = counted(a.work, a.where / f"{n}.gz", c, workers, g, cpus, a.soft)
            (placed if where else rows).append([n, c, t, g, rnd, call, got])
    timed = [(n, c, p) for n in FILES_USED for c in CONTRACTS[:2] for p in places]
    for rnd in range(a.rounds * 3):
        rng.shuffle(timed)
        times += [[n, c, p, rnd, *pinned(a.work, n, c, places[p][0], places[p][1], a.where)] for n, c, p in timed]
    write(a.out, {"fixed": FIXED, "groups": {g: {k: hex(v) for k, v in e.items()} for g, e in GROUPS.items()}, "soft": a.soft,
                  "columns": ["events", "ns", *FIXED, "group 0", "group 1", "group 2", "-", "page_faults"],
                  "workers": rows, "placed": placed, "placed_times": times})
    print(json.dumps({"counted": len(rows), "placed": len(placed), "timed": len(times)}))


if __name__ == "__main__":
    main()

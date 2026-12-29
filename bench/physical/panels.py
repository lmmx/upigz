"""The physical benchmark's plan, as mibz2's coop_measure reads one (bench/physical/README.md).

A panel is one cell of the grid: a mode, a corpus and a thread count. It has its own number of
batches, because the cells need very different numbers of repetitions. Each panel is a complete
`measure` plan of mibz2's: its order of runs and its refusal of a grid that departs from that
order are coop_measure's own code.
"""

import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(HERE, "mibz2"))
sys.dont_write_bytecode = True
import coop_measure  # noqa: E402

LAYOUTS = ("D", "J")
KINDS = ("cand", "same", "ctrl")  # the candidate, the candidate again (A/A), the control
ARMS = [f"{k}-{x}" for x in LAYOUTS for k in KINDS]
CYCLE = len(ARMS)  # rounds in which every arm takes every place once
# what must not change between a panel's batches, beside mibz2's own list
REGIME = ("cpus", "driver", "governor", "epp", "turbo", "quota", "thp")


def load(path):
    with open(path) as f:
        plan = json.load(f)
    problems = check(plan)
    if problems:
        raise ValueError(f"{path}: " + "; ".join(problems))
    return plan


def dry(plan):
    """The plan cut to its two smallest corpora at 4 threads, two short batches each: it checks
    the machinery on any machine, and measures nothing."""
    cells = [{**p, "batches": 2} for p in plan["panels"] if p["threads"] == 4 and p["corpus"] in ("source", "wd-64")]
    return {**plan, "rounds_per_batch": 2 * CYCLE, "panels": cells}


def name(p):
    how = p["how"].replace("/", "+")
    return f"{p['mode']}-{how}-{p['corpus']}-{p['threads']}"


def measure_plan(plan, p):
    """Panel `p` as a plan of coop_measure's."""
    c = plan["corpora"][p["corpus"]]
    return {
        "batches": p["batches"], "rounds_per_batch": plan["rounds_per_batch"], "budget_seconds": plan["budget_seconds"],
        "measure": {
            "ab": "bench/physical/run.py", "arms": ARMS, "threads": [p["threads"]],
            "files": {c["file"]: c["gz_sha256"]}, "regime": {"equal": list(REGIME)},
        },
    }  # fmt: skip


def check(plan):
    out = []
    if plan["rounds_per_batch"] % (2 * CYCLE):
        out.append(f"a batch is not whole pairs of {CYCLE}-round cycles, one forward and one reversed")
    names = [name(p) for p in plan["panels"]]
    if len(set(names)) != len(names):
        out.append("a panel appears twice")
    for p in plan["panels"]:
        out += coop_measure.validate_measure(measure_plan(plan, p))
        if p["mode"] not in ("oneshot", "stream") or p["batches"] < 2:
            out.append(f"{name(p)}: an unknown mode, or fewer than two batches")
    return out


def schedule(plan):
    """Every batch of every panel, (panel, index), in the order they run. Each panel's batches are
    spread evenly over the run, so that no cell is measured in one short stretch of it."""
    rng = random.Random(plan["seed"])
    at = []
    for p in plan["panels"]:
        shift = rng.random()
        at += [((i + shift) / p["batches"], name(p), i, p) for i in range(p["batches"])]
    return [(p, i) for _, _, i, p in sorted(at, key=lambda x: x[:3])]


def cells(plan, p, index):
    """The registered (round, file, threads, arm, position) of one batch, in order."""
    m = measure_plan(plan, p)
    return coop_measure.expected_cells(m, coop_measure.batch_rounds(m, index))

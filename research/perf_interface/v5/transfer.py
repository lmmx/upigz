"""Price target CPU work from the ratio of two projections of the same dynamic paths.

A hot VM service already includes issue, dependency, prediction and cache costs.
Split that service into fractions, then replace each numerator with the target
estimate. Never add an absolute simulated CPI to a measured hot duration.
"""
from __future__ import annotations

import math
from collections import defaultdict
from statistics import median

from .inputs import price_inputs
from .machine import clock
from .observe import need
from .trace import JOBS

# Additional CPI at each step, after overlap with the preceding steps.
PARTS = ("issue", "dependency", "backend", "branch", "l2", "l3", "dram", "smt")
DEMAND = ("lines", "uncovered", "random", "flights", "serialized", "extra_uncovered")
PROXY = {
    "dynamic3": "find3", "dynamic5": "dynamic", "header5": "header6",
    "header6_shared": "header6", "stored3": "stored5",
    # Identical source for W6 fresh and the two W5/W6 replay copies.
    "f6_p1": "m3_p1", "f6_replay": "m3_replay", "f5_replay": "ht5_replay",
    # M1 uses a dry u16 first pass and re-decodes with an initialized byte history.
    "m1_p1": "m0_p1", "m1_p2": "bce", "direct_prealloc": "direct",
}
UNTRACED = ("combine", "crc", "refill", "clone", "lut3", "lut5",
            "m3_win", "m0_win", "m1_win", "ht5_win", "f5_win", "ht6_win", "f6_win")


def microarchitecture(profile, m, paired=False):
    """Estimate an instruction's service decomposition, in cycles per instruction."""
    vm = m["arch"] == "vm"
    branch = profile["branch"]
    sample = profile["zen" if vm else "sibling" if paired else "skl"]
    cache = profile["vm" if vm else "smt" if paired else "i9"]
    ir, n = profile["ir"], sample["instructions"]
    ghz = clock(m, 1)
    width = 6 if vm else (2 if paired else 4)
    pairs = branch["fused_pairs"]/ir
    unfused = sample["uops"]/n/width
    # LLVM charges the compare and branch separately. A fusion can release a slot
    # on the dispatch path, but cannot buy back a saturated execution port.
    res = sample["resource_cycles"]/n
    ports = 2 if paired else 1
    issue = max(unfused-pairs/width, res if res > unfused+1/n else 0,
                ports*sum(cache["loads"])/(2*ir), ports*sum(cache["stores"])/ir,
                ports*branch["total_taken"]/ir)
    # Critical chain with symbolically proven forwarding edges, plus finite ROB.
    dep = max(sample["chain"]["cycles"], sample["chain"]["interval"])/n
    # Preserve LLVM's simulated port scheduling loss over its throughput bound.
    execution = issue + max(0., sample["cycles"]/n-res)
    misses = (branch["tage_cond_miss" if vm else "hsw_cond_miss"]
              + branch["ittage_ind_miss"] + branch["rsb_ret_miss"])
    waves = cache["waves"]
    l1 = m["l1_cycles"]
    l3 = m["l3_ns"][0]*ghz
    parts = dict(issue=issue, dependency=max(0., dep-execution), backend=execution-issue,
                 branch=misses/ir*m["branch_cycles"],
                 l2=waves[1]/ir*(m["l2_cycles"]-l1),
                 l3=waves[2]/ir*(l3-l1), dram=waves[3]/ir*(m["dram_ns"]*ghz-l1), smt=0.)
    # Aggregate lines include demand writes. The uncached streaming pass is
    # supplied separately by semantic bytes to cover prefetch and dirty victims.
    excess = [(k-v)/ir for k, v in zip(cache["irregular"], waves)]
    service = (0, m["l2_cycles"]-l1, l3-l1, m["dram_ns"]*ghz-l1)
    demand = dict(lines=(sum(cache["loads"][2:])+sum(cache["stores"][2:]))/ir,
                  uncovered=waves[2]/ir, random=cache["irregular"][3]/ir, flights=waves[3]/ir,
                  serialized=sum(x*y for x, y in zip(excess, service)), extra_uncovered=excess[2])
    return parts, demand


def siblings(single, double):
    """Symmetric cores share service slots and may hide each other's latency.

    If a worker uses a fraction u of the bottleneck, independent occupancies
    overlap u² of the time. Each collision costs a slot. The paired interval
    also obeys the width-two and shared-port floors. Preserve incremental private
    cache pressure from the second trace simulation.
    """
    cores = sum(single.values())
    shared = min(cores, max(single["issue"], double["issue"]/2))
    floor = sum(double[k] for k in ("issue", "dependency", "backend"))
    interval = max(floor, 2*shared, cores + shared**2/cores)
    return {**single, "smt": interval-cores,
            **{k: max(single[k], double[k]) for k in ("l2", "l3", "dram")}}


def project(profile, vm, i9):
    home, base = microarchitecture(profile, vm)
    target, demand = microarchitecture(profile, i9)
    joint, pressure = microarchitecture(profile, i9, True)
    joint = siblings(target, joint)
    norm = sum(home.values())
    need(norm > 0, "empty host service")
    record = {name: {k: v/norm for k, v in {**core, **load}.items()} for name, core, load in
              [("vm", home, base), ("i9", target, demand), ("smt", joint, pressure)]}
    record["host_cpi"] = norm
    return record


def aggregate(records):
    """Give each calibration input one vote, regardless of how many copies were traced."""
    combined = {}
    for arch in ("vm", "i9", "smt"):
        vectors = [r[arch] for r in records]
        middle = {k: median(p[k] for p in vectors) for k in PARTS + DEMAND}
        # Normalize the componentwise median to the median total. This matters
        # for the VM where the projected fractions must sum to exactly one.
        total = median(sum(p[k] for k in PARTS) for p in vectors)
        rescale = total/sum(middle[k] for k in PARTS)
        for k in PARTS:
            middle[k] *= rescale
        combined[arch] = middle
    combined["host_cpi"] = median(r["host_cpi"] for r in records)
    return combined


def none_profile():
    # No dynamic coverage of this service. Keep it cycle neutral in the solo
    # transfer. Conservatively give each sibling half of the issue bandwidth.
    zero = dict.fromkeys(PARTS + DEMAND, 0.)
    solo = {**zero, "issue": 1.}
    return {"vm": solo, "i9": solo, "smt": {**solo, "smt": 1.}, "host_cpi": None, "inputs": []}


def prices(trace, vm, i9, complete=True):
    observed = defaultdict(lambda: defaultdict(list))
    seen = set()
    for r in trace["rows"]:
        job = r["corpus"], r["route"]
        need(job in JOBS and job not in seen and job[0] in price_inputs(), "invalid trace source")
        seen.add(job)
        for name, p in r["profiles"].items():
            if not p["eligible"]:
                continue
            need(all(p[k]["instructions"] == 2048*min(p["eligible"], 8)
                     for k in ("zen", "skl", "sibling")), "window count")
            observed[name][job[0]].append(project(p, vm, i9))
    need(not complete or seen == set(JOBS), "missing trace jobs")
    book = {}
    for stage, by_input in observed.items():
        by_file = {name: aggregate(v) for name, v in by_input.items()}
        book[stage] = aggregate(list(by_file.values()))
        book[stage]["inputs"] = sorted(by_input)
        book[stage]["ratios"] = {
            k: {a: sum(v[a][j] for j in PARTS) for a in ("i9", "smt")} for k, v in by_file.items()}
    for label, source in PROXY.items():
        if source in book:
            book[label] = {**book[source], "proxy": source}
    for label in UNTRACED:
        book[label] = none_profile()
    for x in book.values():
        need(math.isclose(sum(x["vm"][k] for k in PARTS), 1.), "host cycle double-count")
        need(all(min(v.values()) >= 0 for v in (x["vm"], x["i9"], x["smt"])), "negative price")
    return book


def transfer_omissions(trace, vm, i9, central):
    """Recompute the architecture projection in every fold that removes a traced input."""
    sheets = {}
    for omitted in sorted({r["corpus"] for r in trace["rows"]}):
        remaining = {"rows": [r for r in trace["rows"] if r["corpus"] != omitted]}
        reduced = prices(remaining, vm, i9, complete=False)
        need(reduced.keys() <= central.keys(), "unexpected service after omission")
        for name, row in central.items():
            if name not in reduced:
                # The sole observation of this symbol was omitted. Apply the
                # same cycle-neutral assumption as for other untraced symbols.
                reduced[name] = {**none_profile(), "missing_after_omission": True}
            need(set(reduced[name]["inputs"]) == set(row["inputs"])-{omitted},
                 "removed trace survived in an architectural price")
        sheets[omitted] = reduced
    return sheets

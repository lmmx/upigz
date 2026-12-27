"""Derive service and contention parameters from primitive probes, without decoder wall times."""
from __future__ import annotations

import math
from collections import defaultdict
from pathlib import Path
from statistics import median

from .calibrate import pricing_data, read_machine
from .faults import collision
from .inputs import EVIDENCE, ROOT, MIB, read
from .observe import need

PAGE = 4096
HUGE_PAGE = 2*MIB
CAL = EVIDENCE / "calibration"


def interp(xs, ys, x):
    if x <= xs[0]:
        return ys[0]
    for a, b, c, d in zip(xs, xs[1:], ys, ys[1:]):
        if x <= b:
            return c+(d-c)*(x-a)/(b-a)
    return ys[-1]


def branch_costs(path, ghz):
    rows = defaultdict(dict)
    for line in path.read_text().splitlines():
        length, i, kind, n, ns = map(int, line.split())
        rows[length][i, kind] = ns/n
    # Random 50/50 outcomes and an equal-taken-rate predictable control.
    prices = {str(n): 2*ghz*median(r[i, 1]-r[i, 0] for i in range(11)) for n, r in rows.items()}
    return prices, median(x for n, x in prices.items() if int(n) >= 1 << 18)


def twin_control(path):
    pairs = defaultdict(dict)
    for trial in pricing_data(path):
        for j, group in enumerate(trial["ns"]):
            for idx, row in group.items():
                for k, ns in row.items():
                    pairs[trial["corpus"], idx, k][tuple(trial["cpus"]), j] = ns
    ratios = defaultdict(list)
    for (_, _, label), obs in pairs.items():
        if median(obs.values()) < 100_000:
            continue
        a = [v for (cpus, _), v in obs.items() if cpus in ((0, 1), (2, 3))]
        b = [v for (cpus, _), v in obs.items() if cpus in ((0, 2), (2, 4))]
        need(len(a) == len(b) == 4, "missing twin counterpart")
        ratios[label].append(median(a)/median(b))
    return {k: {"comparisons": len(v), "shared_over_separate": median(v)} for k, v in ratios.items()}


def micro(path):
    issue, ready, join, wakes, heap = [], [], [], defaultdict(list), defaultdict(list)
    for line in path.read_text().splitlines():
        kind, rep, key, *rest = line.split()
        row = list(map(int, rest))
        if kind == "launch":
            t = int(key)
            need(len(row) == 2+3*t, "invalid launch")
            if t <= 4:  # higher counts are oversubscribed in this guest
                issue.append(row[-3]/t)
                ready.append(row[3])
                join.append(row[1])
        elif kind == "wake":
            broadcast, count, wall, cpu, returns = row
            wakes[int(key), broadcast].append((wall/count, cpu/count, returns/count))
        elif kind == "heap":
            count, units, size, minor, alloc, drop = row
            heap[key, units].append((minor*PAGE/size, alloc/size, drop/size))
        else:
            raise ValueError(kind)

    def middle(seq):
        return list(map(median, zip(*seq)))

    prices = {k: middle(v) for k, v in wakes.items()}
    common = [1, 2, 3, 4, 6, 10, 20]
    # Signal plus the acknowledgement make two wakeups. A broadcast can win
    # wall time by waking the earliest sleeper while consuming extra task CPU.
    sync = {"issue_ns": median(issue), "first_ns": median(ready), "join_ns": median(join),
            "wake_ns": median(prices[t, 0][0] for t in common)/2,
            "wake_cpu_ns": median(prices[t, 0][1] for t in common)/2,
            "waiters": [0] + common,
            "broadcast_extra_cpu_ns": [0] + [max(0, prices[t, 1][1]-prices[t, 0][1]) for t in common],
            "broadcast_returns": [0] + [prices[t, 1][2] for t in common]}
    by_shape = {k: middle(v) for k, v in heap.items()}
    lifetime = {k: {label: median(x[i] for (mode, _), x in by_shape.items() if k == mode)
                    for i, label in enumerate(("pages_over_payload", "fill_ns_b", "release_ns_b"))}
                for k in ("word", "token")}
    return sync, lifetime


def probes(cal: Path = CAL):
    m = read_machine(cal/"machine.tsv")
    meta = read(cal/"calibration.json")
    ghz = median(value for r in m["clock", 1, 1] for value in r)
    sync, lifetime = micro(cal/"micro.tsv")
    sync["line_ns"] = median(x[0] for x in m["handoff", 0, meta["other_cpu"]])
    branch_table, branch = branch_costs(cal/"pattern.tsv", ghz)
    count = [1, 2, 3, 4]
    memory = {}
    for k in ("base", "thp"):
        # Peak per-worker wall over a symmetric partition. Compare first and
        # subsequent writes to the same backing. Exclude oversubscribed counts.
        arrays = defaultdict(list)
        for t in count:
            n = 96*MIB
            rows = m[k, 96, t]
            if k == "thp":
                rows = [x for x in rows if x[-1] <= n/HUGE_PAGE + 2*t]
            need(len(rows) >= 5, "insufficient memory measurements")
            arrays["read"].append(median(n/x[2] for x in rows))
            arrays["write"].append(median(n/x[1] for x in rows))
            arrays["drop_ns_b"].append(median(x[3]/n for x in rows))
            arrays["extra_cycles_4k"].append(median(max(0, x[0]-x[1])*t*ghz*PAGE/n for x in rows))
        memory[k] = dict(arrays)
    chase = {str(size): [median(row[0] for row in m["chase", size, k]) for k in (1, 2, 4, 8, 16)]
             for size in (16, 128, 1024, 8192, 65536)}
    overlap = collision(cal)
    overlap["window_over_increment"] = (overlap["solo_ns"]*ghz*PAGE/
                                        (HUGE_PAGE*memory["thp"]["extra_cycles_4k"][0]))
    return dict(sync=sync, lifetime=lifetime, branch=branch, branch_table=branch_table, ghz=ghz, collision=overlap,
                workers=count, memory=memory, chase=chase, paired=twin_control(cal/"twins.jsonl"))


def table(entries):
    keys = sorted(map(int, entries))
    return keys, [entries[str(x)] for x in keys]


def machines(raw, target=None):
    if target is None:
        target = read(ROOT / "v5/i9_primitives.json")["measurements"]
    vm_clock = raw["ghz"]
    ctr, mem = raw["workers"], raw["memory"]
    small, huge = mem["base"], mem["thp"]
    chase = raw["chase"]
    vm = dict(arch="vm", cores=4, workers=ctr, ghz=[vm_clock]*len(ctr), l2=MIB, llc=32*MIB,
              branch_cycles=raw["branch"], l1_cycles=chase["16"][0]*vm_clock,
              l2_cycles=chase["128"][0]*vm_clock, dram_ns=chase["65536"][0],
              l3_flight=[1], l3_ns=[chase["8192"][0]], mshr=16,
              read_workers=ctr, read=small["read"], write_workers=ctr, write=small["write"],
              random_lanes=[1, 2, 4, 8, 16], random_gbs=[64/x for x in chase["65536"]],
              fault_workers=ctr, small_cycles=small["extra_cycles_4k"], huge_cycles=huge["extra_cycles_4k"],
              small_drop=median(small["drop_ns_b"]), huge_drop=median(huge["drop_ns_b"]),
              schedule=raw["sync"], heap=raw["lifetime"], first_write_traffic=1.0, collision=raw["collision"])
    # For Comet Lake, use the independently measured busy-physical-core turbo curve.
    # Use published hardware parameters for the private levels (projectors/cache.rs).
    page = target["page"]
    incremental = [kernel+first-populated for kernel, first, populated in
                   zip(page["fresh_kernel_cycles"], page["fresh_copy_cycles"], page["populated_copy_cycles"])]
    l3, dram = target["l3"], target["dram"]
    rd, r = table(dram["read_gbs"])
    wd, w = table(dram["write_gbs"])
    lanes, random = table(dram["chase_gbs_10t"])
    # Carry local per-page teardown and Rust thread costs in cycles. A fixed transfer
    # is priced at one active core. Issue and join are normally serialized by the caller.
    factor = vm_clock / l3["ghz"][0]
    sync = {}
    for k, x in raw["sync"].items():
        if k in ("waiters", "broadcast_returns"):
            sync[k] = x
        else:
            sync[k] = [v*factor for v in x] if isinstance(x, list) else x*factor
    heap = {k: {label: v if label == "pages_over_payload" else v*factor for label, v in h.items()}
            for k, h in raw["lifetime"].items()}
    # No target THP probe. Preserve its measured ratio to base-page incremental
    # cycles in the unsaturated host runs. Enforce a separate memory bandwidth floor.
    thp_ratio = median(y/x for x, y in zip(small["extra_cycles_4k"], huge["extra_cycles_4k"]))
    traffic = sum(page["fresh_kib_per_page"])/sum(page["populated_kib_per_page"])
    i9 = dict(arch="i9", cores=10, workers=l3["workers"], ghz=l3["ghz"], l2=MIB//4, llc=20*MIB,
              branch_cycles=16, l1_cycles=5, l2_cycles=14, dram_ns=dram["chase1_ns_1t"],
              l3_flight=l3["inflight"], l3_ns=l3["ns"], mshr=12,
              read_workers=rd, read=r, write_workers=wd, write=w, random_lanes=lanes, random_gbs=random,
              random4_1t=dram["chase4_gbs_1t"], fault_workers=page["workers"], small_cycles=incremental,
              huge_cycles=[v*thp_ratio for v in incremental], small_drop=vm["small_drop"]*factor,
              huge_drop=vm["huge_drop"]*factor, schedule=sync, heap=heap, first_write_traffic=traffic,
              collision=raw["collision"])
    return vm, i9


def clock(m, active):
    return interp(m["workers"], m["ghz"], min(active, m["cores"]))


def pairing(m, active):
    """Fraction of active logical workers whose sibling is also active under spreading."""
    return max(0, min(1, 2*(active-m["cores"])/max(1, active))) if m["arch"] == "i9" else 0.


def l3_service(m, demand_per_ns):
    """Little's law at offered request rate, using only the stable rising service branch.

    Return ns/request and a throughput limit in lines/ns. A latency curve indexed by
    outstanding requests cannot be looked up directly by CPU count. At overload the
    caller must account for queueing against the service ceiling.
    """
    flights, ns = m["l3_flight"], m["l3_ns"]
    if len(flights) == 1:
        return ns[0], math.inf
    top = max(range(len(ns)), key=lambda i: flights[i]/ns[i])
    rates = [n/y for n, y in zip(flights[:top+1], ns)]
    return interp(rates, ns, demand_per_ns), rates[-1]


def random_rate(m, active, lanes):
    """Per-package irregular read roof in GB/s for a given number of independent chains per worker."""
    chains = min(m["mshr"], max(1, lanes))
    cores = min(active, m["cores"])
    read = interp(m["read_workers"], m["read"], active)
    if m["arch"] == "vm":
        single = interp(m["random_lanes"], m["random_gbs"], chains)
        return min(read, single*cores)
    # Connect unloaded pointer chase and four-chain measurements with the
    # ten-core saturation measurement. Interpolate service per active core.
    unloaded = 64/m["dram_ns"]
    single = interp([1, 4, m["mshr"]], [unloaded, m["random4_1t"], unloaded*m["mshr"]], chains)
    saturated = interp(m["random_lanes"], m["random_gbs"], chains)
    return min(read, single*cores, saturated)

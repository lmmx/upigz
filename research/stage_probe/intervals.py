"""Reduce one invocation. All spans are half-open on CLOCK_MONOTONIC."""

import re
from collections import Counter, defaultdict
from itertools import pairwise

from build import need

STAGES = set(
    "startup finder direct pass1 replay placement checksum delivery commit window combine "
    "schedule lock idle join teardown dose".split()
)


def read_trace(text, dry, nbytes, events):
    lines = iter(text.splitlines())
    kind, mode, n, process = next(lines).split()
    need((kind, mode, int(n)) == ("call", str(int(dry)), nbytes), "wrong call or length")
    need(int(process) == 0 if dry else int(process) > 0, "process clock")
    threads = {}
    active = None
    for line in lines:
        label, *rest = line.split()
        if label == "thread":
            tid, role, status = rest
            active = int(tid)
            need(active > 0 and active not in threads, "duplicate or invalid TID")
            need(role in ("caller", "worker", "finder"), "thread role")
            if not events or dry:
                need(status == "off", "unexpected counter")
            else:
                need(
                    re.fullmatch(r"ok|(?:open|member[0-3]|enable|read)_-?\d+", status),
                    "bad availability",
                )
            threads[active] = dict(role=role, status=status, points=[])
            continue
        need(active is not None and label in STAGES | {"end"}, "bad boundary")
        wall, cpu, logical, *data = map(int, rest)
        need(min(wall, cpu, logical, *data) >= 0, "negative sample")
        width = 2 + len(events)
        need(
            len(data) == (width if status == "ok" else 0)
            or (status.startswith("read_") and len(data) == width),
            "counter width",
        )
        threads[active]["points"].append((wall, cpu, logical, label, data))

    callers = [tid for tid, t in threads.items() if t["role"] == "caller"]
    need(len(callers) == 1, "caller count")
    caller = callers[0]
    trace = threads[caller]["points"]
    begin, end = trace[0][0], trace[-1][0]
    need(end > begin, "empty call")
    for thread in threads.values():
        p = thread["points"]
        need(p[0][3] == "startup" and p[-1][3] == "end", "missing lifecycle")
        need(begin <= p[0][0] < p[-1][0] <= end, "outside call")
        for a, b in pairwise(p):
            need(a[3] != "end" and b[0] >= a[0] and b[1] >= a[1], "clock regression")
            if thread["status"] == "ok":
                delta = [y - x for x, y in zip(a[4], b[4], strict=True)]
                need(min(delta) >= 0 and delta[1] <= delta[0], "invalid group read")
    return threads, caller, int(process)


# perf script --ns -F cpu,time,event,trace. Discard every unrelated TID and all comms.
LINE = re.compile(r"\s*\[?(\d+)\]?\s+(\d+)\.(\d{9}):\s+sched:(sched_\w+):\s+(.*)")


def switches(text, tids):
    result = {tid: [] for tid in tids}
    for line in text.splitlines():
        if not line.strip():
            continue
        m = LINE.fullmatch(line)
        need(m, "lost or unrecognised scheduler record")
        cpu, sec, ns, event, fields = m.groups()
        at = int(sec) * 10**9 + int(ns)
        if event == "sched_switch":
            match = re.search(r"prev_pid=(\d+) .*?prev_state=(\S+) .*?next_pid=(\d+)", fields)
            need(match, "switch fields")
            prev, state, nxt = match.groups()
            if int(prev) in result:
                action = "preempt" if state in ("R", "R+") else "sleep"
                result[int(prev)].append([at, action, int(cpu)])
            if int(nxt) in result:
                result[int(nxt)].append([at, "in", int(cpu)])
        else:
            need(event in ("sched_wakeup", "sched_wakeup_new"), "unexpected event")
            match = re.search(r"\bpid=(\d+)\s", fields)
            need(match, "wakeup fields")
            tid = int(match[1])
            if tid in result:
                result[tid].append([at, "wake", None])
    return result


def states(points, records):
    """Require switch-in/out witnesses enclosing the actual instrumented lifetime."""
    start, end = points[0][0], points[-1][0]
    need(all(a[0] <= b[0] for a, b in pairwise(records)), "unordered scheduler")
    before = [r for r in records if r[0] <= start]
    after = [r for r in records if r[0] >= end]
    need(
        before and before[-1][1] == "in" and after and after[0][1] in ("preempt", "sleep"),
        "incomplete scheduler coverage",
    )
    at, state, cpu = start, "running", before[-1][2]
    for t, event, logical in records:
        if t <= start or t >= end:
            continue
        if t > at:
            yield at, t, state, cpu
        at = t
        if event == "in":
            need(state == "runnable" and logical is not None, "missing wake or switch-out")
            state, cpu = "running", logical
        elif event == "wake":
            need(state == "blocked", "unexpected wake")
            state = "runnable"
        else:
            need(
                event in ("preempt", "sleep") and state == "running" and logical == cpu,
                "missing switch-in",
            )
            state, cpu = ("runnable" if event == "preempt" else "blocked"), None
    need(state == "running" and cpu == after[0][2], "incomplete final switch")
    yield at, end, state, cpu


def occupancy(running, cores):
    """Simultaneously scheduled probe threads, including the caller."""
    edges = []
    for a, b, logical in running:
        edges.extend([(a, 1, logical), (b, -1, logical)])
    active = set()
    hist = Counter()
    smt = 0
    last = min(edges)[0]
    for t, direction, logical in sorted(edges):
        need(logical in cores and (logical in active) == (direction < 0), "impossible placement")
        n = len(active)
        hist[n] += t - last
        smt += (n - len({cores[x] for x in active})) * (t - last)
        (active.add if direction > 0 else active.remove)(logical)
        last = t
    return dict(running_width_ns=dict(hist), sibling_pair_ns=smt)


def reduce_trace(parsed, events, sched=None, cores=None, emit=None):
    threads, caller, process = parsed
    p = threads[caller]["points"]
    wall = p[-1][0] - p[0][0]
    stages = defaultdict(Counter)
    coverage = Counter()
    running = []
    stage_edges = []
    for tid, thread in threads.items():
        points = thread["points"]
        role = thread["role"]
        status = thread["status"]
        if status == "ok":
            enabled, scheduled = [b - a for a, b in zip(points[0][4], points[-1][4], strict=True)][
                :2
            ]
            if not scheduled:
                status = "never_scheduled"
            elif enabled != scheduled:
                status = "multiplexed"
            elif "cycles" in events and points[-1][4][2] == points[0][4][2]:
                status = "zero_cycles"
        coverage[status] += 1
        if sched is not None:
            spans = iter(states(points, sched[tid]))
            left, right, state, logical = next(spans)
        for a, b in pairwise(points):
            stage = stages[role + "/" + a[3]]
            duration = b[0] - a[0]
            stage["segments"] += 1
            stage["thread_ns"] += duration
            stage["cpu_ns"] += b[1] - a[1]
            stage["cpu_endpoint_changes"] += a[2] != b[2]
            if duration:
                stage_edges.extend([(a[0], 1, a[3]), (b[0], -1, a[3])])
            if thread["status"] == "ok":
                for name, x, y in zip(
                    ["enabled_ns", "running_ns", *events], a[4], b[4], strict=True
                ):
                    stage[name] += y - x
            if sched is not None:
                pos = a[0]
                while pos < b[0]:
                    if pos == right:
                        left, right, state, logical = next(spans)
                    stop = min(right, b[0])
                    stage["sched_" + state + "_ns"] += stop - pos
                    if emit is not None:
                        emit([tid, role, a[3], pos, stop, state, logical])
                    if state == "running":
                        running.append((pos, stop, logical))
                    pos = stop

    # Disjoint wall buckets. Simultaneous labels have no arbitrary priority.
    last = p[0][0]
    labels, partition = Counter(), Counter()
    for t, sign, label in sorted(stage_edges):
        if t > last:
            live = [s for s in labels if labels[s] and s not in ("lock", "idle", "join")]
            key = "wait_only" if not live else live[0] if len(live) == 1 else "mixed"
            partition[key] += t - last
        labels[label] += sign
        last = t
    need(sum(partition.values()) == wall and not +labels, "wall reconciliation")
    total = sum(stages.values(), Counter())
    need(
        sum(v["thread_ns"] for k, v in stages.items() if k.startswith("caller/")) == wall,
        "caller partition",
    )
    usable = bool(events) and coverage["ok"] == len(threads)
    need(
        total["thread_ns"] == sum(t["points"][-1][0] - t["points"][0][0] for t in threads.values()),
        "thread partition",
    )
    if usable:
        for i, name in enumerate(events, start=2):
            need(
                total[name]
                == sum(t["points"][-1][4][i] - t["points"][0][4][i] for t in threads.values()),
                "counter partition",
            )
    if events and not usable:
        for stage in stages.values():
            for name in events:
                stage.pop(name, None)
    out = dict(
        boundaries=sum(len(t["points"]) for t in threads.values()),
        wall_ns=wall,
        process_cpu_ns=process,
        thread_ns=total["thread_ns"],
        cpu_residual_ns=process - total["cpu_ns"],
        overlap_ns=total["thread_ns"] - wall,
        wall_partition_ns=partition,
        stages=dict(stages),
        availability=coverage,
        full_group=usable,
    )
    if sched is not None:
        out.update(occupancy(running, cores))
        need(sum(out["running_width_ns"].values()) == wall, "occupancy reconciliation")
        out["sched_minus_cpu_ns"] = total["sched_running_ns"] - total["cpu_ns"]
        for stage in stages.values():
            need(
                sum(stage["sched_" + s + "_ns"] for s in ("running", "blocked", "runnable"))
                == stage["thread_ns"],
                "scheduler reconciliation",
            )
    return out

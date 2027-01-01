"""Derive ready time, feasible first-pass overlap and relock cost from actual fresh dispatches."""

import argparse
import gzip
import json
from pathlib import Path
import statistics as st

from screen import CORPORA, need


def summarize(wall, workers):
    """Reconstruct FIFO in mutex order, counting only jobs startable under the existing cap."""
    t = len(workers)
    n, requested, cap, _ = workers[0][-1][3:]
    need(t == requested and cap >= t, "missing helpers")
    events = []
    for log in workers:
        for i, cur in enumerate(log):
            if cur[0] == 1:
                events.append((cur, log[i + 1]))
    events.sort(key=lambda item: item[0][1])
    need(all(a[0][2] <= b[0][1] for a, b in zip(events, events[1:])), "locks overlap")
    q = 0
    arrivals = []
    delays = []
    lost = []
    dips = []
    ready_other = 0
    delayed = 0
    batches = []
    starts = 0
    first = None
    low = None
    for event, job in events:
        _, begin, end, next_index, pending, live, flight = event
        need(next_index == starts and live >= q, "queue not ordered")
        typ = job[0]
        if live > q:
            batches.append(live - q)
            arrivals.extend([end] * (live - q))
            q = live
        if typ == 4:
            i = len(delays)
            need(job[3] == i and q > 0, "wrong sequence")
            delays.append(end - arrivals[i])
            q -= 1
            if next_index < n and pending < cap and flight < cap:
                ready_other += 1
                if pending < t // 2 and low is None:
                    low = end
                if pending == 0:
                    delayed += 1
                    if first is None:
                        first = end
        if typ == 3:
            need(job[3] == starts, "wrong start")
            starts += 1
            if first is not None:
                lost.append(end - first)
                first = None
            if low is not None:
                dips.append(end - low)
                low = None
    need(
        first is None and low is None and starts == len(arrivals) == len(delays) == n and q == 0,
        "unconsumed jobs",
    )
    gaps = sum(
        curr[1] - prev[2]
        for log in workers
        for prev, curr in zip(log, log[1:])
        if prev[0] in (3, 4)
    )
    return [
        len(batches),
        sum(v > 1 for v in batches),
        max(batches),
        st.median(delays) / 1e3,
        st.quantiles(delays, n=10, method="inclusive")[8] / 1e3,
        sum(delays) / t / 1e6,
        gaps / t / 1e6,
        ready_other,
        delayed,
        len(lost),
        sum(lost) / 1e6,
        sum(lost) / wall * 100,
        len(dips),
        sum(dips) / 1e6,
    ]


def show(path):
    """Present independent medians, with delay and unassigned time kept separate."""
    with gzip.open(path, "rt") as s:
        x = json.load(s)
    print(*x["ids"])
    print(
        "file T releases multi peak wait50_us wait90_us wait_ms_per_worker return_ms_per_worker eligible empty choices empty_ms empty_pct low_choices low_ms"
    )
    for name in CORPORA:
        for t in (4, 10, 16, 20):
            rows = [summarize(w, logs) for f, tt, i, w, logs in x["data"] if (name, t) == (f, tt)]
            need(len(rows) == 6, "missing trial")
            print(name, t, *(round(st.median(v), 3) for v in zip(*rows, strict=True)))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("trace", type=Path)
    show(p.parse_args().trace)

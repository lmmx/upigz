"""Separate eligible first-pass gaps from sleeps, full slots and outstanding head work."""

import argparse
from pathlib import Path
import gzip
import json
from statistics import median

from fresh_trace import breakdown
from queues import summarize
from screen import CORPORA, need


def intersect(lo, hi, ranges):
    """Sum overlaps. Concurrent waiting workers contribute individually."""
    return sum(max(0, min(hi, right) - max(lo, left)) for left, right in ranges)


def explain(duration, workers):
    """Use only real starts, claims and sleeps of the original, no-recovery schedule."""
    n, t, cap, _ = workers[0][-1][3:]
    ref = breakdown(t, duration, workers)
    compare = summarize(duration, workers)
    waits = []
    finishes = {}
    timeline = []
    for w in workers:
        have = False
        for i, row in enumerate(w):
            if row[0] == 1:
                timeline.append((row, w[i + 1], have))
            if row[0] == 2:
                waits.append(row)
            if row[0] == 3:
                finishes[row[3]] = row[2]
                have = True
    timeline.sort(key=lambda item: item[0][1])
    slots = 0
    by_head = 0
    by_replay = 0
    work_done = 0
    blocked_done = 0
    for _, lo, hi, next_index, pending, flight, dispatched in waits:
        if dispatched:
            continue
        need(flight == cap and next_index < n and pending <= flight, "wait with a spare slot")
        slots += hi - lo
        if pending:
            head = next_index - pending
            by_head += min(hi - lo, max(0, finishes[head] - lo))
            work_done += max(0, hi - max(lo, finishes[head]))
            if any(finishes[k] <= lo for k in range(head + 1, next_index)):
                blocked_done += hi - lo
        else:
            by_replay += hi - lo
    unit = t * 1e6
    need(
        abs(slots / unit - ref[5]) < 1e-6 and by_head + by_replay + work_done == slots,
        "wait coverage",
    )
    result = [slots / unit, by_head / unit, by_replay / unit, work_done / unit, blocked_done / unit]
    sleep = [(row[1], row[2]) for row in waits if not row[6]]
    for threshold in (1, t // 2):
        start = None
        ranges = []
        eligible = 0
        local = 0
        modes = 0
        replay_choices = 0
        for event, job, has_scratch in timeline:
            _, begin, end, nx, pending, queued, flight = event
            if nx >= n or pending >= threshold or flight >= cap or queued == 0:
                continue
            need(job[0] in (3, 4), "no dispatch despite ready credit")
            eligible += 1
            if job[0] == 3:
                modes += 1
            else:
                replay_choices += 1
                local += int(has_scratch)
        for event, job, _ in timeline:
            _, _, end, nx, pending, queued, flight = event
            if job[0] == 4 and nx < n and pending < threshold and flight < cap and start is None:
                start = end
            if job[0] == 3 and start is not None:
                ranges.append((start, end))
                start = None
        need(start is None and modes + replay_choices == eligible, "unfinished interval")
        total = sum(b - a for a, b in ranges)
        slept = sum(intersect(a, b, sleep) for a, b in ranges)
        need(0 <= slept <= total * t, "overlap")
        target = compare[10] if threshold == 1 else compare[13]
        need(abs(target - total / 1e6) < 1e-6, "queue timing")
        result.extend([eligible, modes, local, total / 1e6, slept / unit])
    # Cold, successful first stretch. Tokens return only on replay finish.
    # A phi returns on drain, before replay. Each Start claims one of each.
    max_flight = max_pending = 0
    choices = acted = 0
    windows = []
    begin = None
    for event, job, have in timeline:
        _, _, end, nx, pending, queued, flight = event
        potential = (
            nx < n
            and pending < t // 2
            and queued
            and flight < cap
            and have
            and flight < max_flight
            and pending < max_pending
        )
        if potential:
            choices += 1
            need(job[0] in (3, 4), "dispatch")
            if job[0] == 3:
                acted += 1
            elif begin is None:
                begin = end
        if job[0] == 3:
            max_flight = max(max_flight, flight + 1)
            max_pending = max(max_pending, pending + 1)
            if begin is not None:
                windows.append((begin, end))
                begin = None
    need(begin is None, "late start missing")
    total = sum(b - a for a, b in windows)
    asleep = sum(intersect(a, b, sleep) for a, b in windows)
    need(0 <= asleep <= total * t, "overlap")
    result.extend([choices, acted, len(windows), total / 1e6, asleep / unit])
    return result


def show(path):
    """Report independent medians in milliseconds and raw choice counts."""
    with gzip.open(path, "rt") as f:
        trace = json.load(f)
    print(*trace["ids"])
    print(
        "file T capwait unfinished_head replay_only head_ended later_ready empty start local gap_ms asleep_ms low start local gap_ms asleep_ms reusable acted gaps gap_ms asleep_ms"
    )
    for f in CORPORA:
        for t in (4, 10, 16, 20):
            rows = [explain(d, w) for ff, tt, _, d, w in trace["data"] if (ff, tt) == (f, t)]
            need(len(rows) == 6, "missing decodes")
            print(f, t, *(round(median(v), 3) for v in zip(*rows, strict=True)))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("trace", type=Path)
    show(p.parse_args().trace)

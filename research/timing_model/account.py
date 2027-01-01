#!/usr/bin/env python3
"""Where the measured wall time went, on the price files.

    account.py EVIDENCE OUT

Every thread's timeline comes from the traced crate. At each instant the clock is shared evenly among
the threads that are at work, so the stages and the idle instants add up to the wall time exactly. A
stage's own processor time is kept beside it. The two differ where other threads work at the same time.

`halved` is another question: how much sooner the call would end if one stage took half as long. The
schedule answers it, by running again. Stages that are never what the others wait for come out near 0.
"""

import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import model  # noqa: E402
from measure import CONTRACTS, FILES, WORKERS  # noqa: E402
from model import STAGES  # noqa: E402

# What the page shows, in the order a byte meets it
SHOWN = ["startup", "search", "tables", "huffman", "one_pass", "handover", "replay", "checksum", "placement", "write",
         "teardown"]
KNOBS = {"search": ["find", "member"], "huffman": ["pass1"], "one_pass": ["direct"], "handover": ["commit", "wake"],
         "replay": ["replay"], "placement": ["place", "deliver"], "write": ["write"], "startup": ["process", "load", "spawn"],
         "teardown": ["free", "trim"]}
WHY = {1: "a free output buffer", 2: "a free token buffer", 3: "other threads to finish", 4: "the next piece in order", 6: "the front to move on"}


def parts(event):
    """One event's time by stage, or None if the thread isn't at work in it."""
    s, _, _, t0, t1, *aux = event
    d, name = t1 - t0, STAGES[s]
    if name in ("find", "member"):
        return {"search": d}
    if name == "pass1":
        return {"tables": min(aux[0], d), "huffman": max(0, d - aux[0])}
    if name == "replay":  # (`aux[1]`: the stream's replay without making its buffer ready. 0 in fresh)
        ready = d - aux[1] if aux[1] else 0
        return {"checksum": aux[0], "placement": ready, "replay": max(0, d - ready - aux[0])}
    if name in ("head", "direct"):
        crc, wrote, moved, last = aux[:4]
        tables = last if name == "direct" else 0
        rest = max(0, d - crc - wrote - moved - tables)
        return {"checksum": crc, "write": wrote, "placement": moved, "tables": tables,
                "one_pass" if name == "direct" else "replay": rest}
    one = {"commit": "handover", "write": "write", "alloc": "placement", "spawn": "startup",
           "trim": "teardown"}.get(name)
    return {one: d} if one else None


def timeline(run):
    """(from, to, {stage: share}) for each stretch of work, with the window that is being explained."""
    size, call, drop, load, freed, main = run["head"]
    work, window = [], None
    for e in run["events"]:
        if STAGES[e[0]] == "call":
            window = [e[3], e[4]]
        p = parts(e)
        if p and e[4] > e[3]:
            whole = sum(p.values()) or 1
            work.append((e[3], e[4], e[1], {k: v / whole for k, v in p.items() if v}))
    if run["contract"] == "cli":
        # main()'s own clock starts at 0. The process around it is added by account()
        window = [0, main]
        work.append((0, load, 0, {"startup": 1}))
        work.append((main - freed, main, 0, {"teardown": 1}))
    return window, work


def exposed(window, work):
    """The window divided among whoever was at work: {stage: ns}, idle ns, and the thread time at work."""
    lo, hi = window
    steps = []
    for i, (a, b, _, _) in enumerate(work):
        a, b = max(a, lo), min(b, hi)
        if b > a:
            steps += [(a, 1, i), (b, 0, i)]
    steps.sort()
    wall, cpu, idle, busy, now, on = {}, {}, 0, 0, lo, set()
    for t, start, i in steps + [(hi, 0, None)]:
        if t > now:
            if on:
                for j in on:
                    for s, part in work[j][3].items():
                        wall[s] = wall.get(s, 0) + (t - now) * part / len(on)
                        cpu[s] = cpu.get(s, 0) + (t - now) * part
                busy += (t - now) * len(on)
            else:
                idle += t - now
            now = t
        if start:
            on.add(i)
        elif i is not None:
            on.discard(i)
    return wall, cpu, idle, busy


def waits(run):
    got = {}
    for e in run["events"]:
        if STAGES[e[0]] == "wait":
            why = WHY.get(e[5], "other")
            got[why] = got.get(why, 0) + e[4] - e[3]
        elif STAGES[e[0]] == "join":
            got["the last thread to end"] = got.get("the last thread to end", 0) + e[4] - e[3]
        elif STAGES[e[0]] == "lock":  # (a thread stopped for the lock, or sent off the processor inside it)
            got["the lock"] = got.get("the lock", 0) + e[4] - e[3]
    return got


def cell(runs, plain, threads, process):
    """Medians over the rounds of one file, contract and worker count."""
    rows = []
    for r in runs:
        window, work = timeline(r)
        wall, cpu, idle, busy = exposed(window, work)
        whole = window[1] - window[0]
        assert abs(sum(wall.values()) + idle - whole) < 1e-6 * whole
        if r["contract"] == "cli":
            # (the process's start and end, from the one-thread runs: with many, writing the trace is in it)
            for d in (wall, cpu):
                d["startup"] = d.get("startup", 0) + process
            whole, busy = whole + process, busy + process
        rows.append((whole, wall, cpu, idle, busy, waits(r)))
    mid = lambda f: statistics.median(f(r) for r in rows)  # noqa: E731
    whole = mid(lambda r: r[0])
    shares = {s: statistics.mean(r[1].get(s, 0) / r[0] for r in rows) for s in SHOWN}
    return {
        "wall_ns": round(whole), "plain_ns": round(plain[0]), "cpu_ns": round(plain[1]),
        "wall": {s: round(v, 5) for s, v in shares.items() if v > 5e-6},
        "idle": round(statistics.mean(r[3] / r[0] for r in rows), 5),
        "thread_ns": {s: round(mid(lambda r: r[2].get(s, 0))) for s in SHOWN if mid(lambda r: r[2].get(s, 0))},
        "occupancy": round(mid(lambda r: r[4] / r[0]) / threads, 4),
        "waits_ns": {w: round(mid(lambda r: r[5].get(w, 0))) for w in sorted({w for r in rows for w in r[5]})},
    }


def off_core(runs):
    """Every thread's time by the scheduler: on a processor, queueing for one, or asleep. Needs trace.rs's schedstat."""
    sums = []
    for r in runs:
        caller = next(e for e in r["events"] if STAGES[e[0]] == "call")
        spans = [e for e in r["events"] if STAGES[e[0]] == "life" and e[1] != caller[1]] + [caller]
        on, queued = (sum(e[i] for e in spans) for i in (5, 6))
        sums.append((on, queued, sum(e[4] - e[3] for e in spans) - on - queued))
    if not any(s[0] for s in sums):
        return {}
    return {"scheduler_ns": {k: round(statistics.median(s[i] for s in sums)) for i, k in enumerate(("on_core", "queued", "asleep"))}}


def overlaps(ev, files):
    """Kernels with parts taken out, one chunk at a time: what each part's absence saves, alone and together."""
    f, out = ev["probe"]["fields"], {}
    for n in files:
        rows = [dict(zip(f, c)) for c in ev["probe"]["files"][f"{n}/1024"]["chunks"]]
        t = {k: sum(r[k] for r in rows) for k in f}
        per = lambda *ks: round((t[ks[0]] - sum(t[k] for k in ks[1:])) / t["out"], 4)  # noqa: E731
        out[n] = {
            "pass1": per("p1_ns"), "huffman_alone": per("p1_huffman_ns"), "tables": per("tables_ns"),
            "without_ring": per("p1_no_ring_ns"), "without_tokens": per("p1_no_tokens_ns"),
            "replay": per("replay_ns"), "replay_without_crc": per("replay_no_crc_ns"),
            "replay_without_matches": per("replay_no_match_ns"), "crc_alone": per("crc_ns"),
            "one_pass": per("direct_ns"),
        }
    return out


def account(where):
    ev = model.evidence(where)
    files = [n for n, f in FILES.items() if f["role"] == "price"]
    fit = model.Fit(ev, files)
    runs, paired = {}, {}
    for r in ev["trace"]["runs"]:
        runs.setdefault((r["file"], r["contract"], r["workers"]), []).append(r)
    process = {n: statistics.median(r["wall"] - r["head"][5] for r in runs[n, "cli", 1]) for n in files}
    cells, perturbed = [], {}
    for (n, c, t), rs in sorted(runs.items(), key=lambda x: (files.index(x[0][0]), CONTRACTS.index(x[0][1]), x[0][2])):
        plain = [statistics.median(r["plain"][i] for r in rs) for i in (0, 1)]
        # The threads that were started, which a small file keeps under the worker count, and the caller
        started = [e[2] for r in rs for e in r["events"] if STAGES[e[0]] == "spawn"]
        threads = 1 + (statistics.median_low(started) if started else 0)
        here = cell(rs, plain, threads, process[n])
        base = fit.seconds(n, c, t, raw=True)
        here["halved"] = {}
        # (on one thread the placement price is only what the one pass costs by the byte: one stage)
        knobbed = KNOBS if t > 1 else KNOBS | {"one_pass": ["direct", "place", "deliver"], "placement": []}
        for s, knobs in knobbed.items():
            gain = 1 - fit.seconds(n, c, t, raw=True, change={k: 0.5 for k in knobs}) / base
            if abs(gain) > 5e-5:
                here["halved"][s] = round(gain, 4)
        here |= off_core(rs)
        cells.append({"file": n, "contract": c, "workers": t, "threads": threads, **here})
        paired.setdefault((c, t), []).append(statistics.median(r["wall"] if c == "cli" else r["head"][1] for r in rs) / plain[0] - 1)
    for (c, t), v in paired.items():
        perturbed[f"{c}/{t}"] = round(statistics.median(v), 4)
    return {"schema": "upigz-stage-account/v1", "crate": model.CRATE, "machine": ev["machine"], "stages": SHOWN,
            "tracing_cost": perturbed, "cells": cells, "overlaps": overlaps(ev, files)}


if __name__ == "__main__":
    data = account(sys.argv[1])
    Path(sys.argv[2]).write_text(json.dumps(data, separators=(",", ":")) + "\n")
    for c in CONTRACTS:
        for t in WORKERS:
            v = [x for x in data["cells"] if (x["contract"], x["workers"]) == (c, t)]
            avg = {s: 100 * statistics.mean(x["wall"].get(s, 0) for x in v) for s in SHOWN}
            print(f"{c:6} {t:2} occ {statistics.mean(x['occupancy'] for x in v):.2f} idle {100 * statistics.mean(x['idle'] for x in v):4.1f}",
                  {s: round(a, 1) for s, a in avg.items() if a > 0.05},
                  "halved", {s: round(100 * statistics.mean(x["halved"].get(s, 0) for x in v), 1) for s in KNOBS})

"""The tail gate: is a candidate's latency less variable, and nothing else worse?

  python3 -I bench/tail/gate.py calibrate ROOT      on the archived i9 samples (ROOT holds #30's and W6's bundles, unpacked)
  python3 -I bench/tail/gate.py score SAMPLES.jsonl PANEL [CAND CTRL]

Input is bench/physical's samples.jsonl: a line for each process, with every timed call's `api_ms`.
Rounds are resampled in whole cycles of six, both arms together, so pairing, the calls of one process and
the order within a cycle all stay as they were.

A cell PASSES the gate if all of these hold, over both code layouts together:

  p95/p50   candidate / control, the 95% interval ends below 1, and the ratio is at or below BETTER
  p99       the same, in ms
  median    the interval ends at or below MEDIAN
  memory    median peak RSS, candidate / control, at or below MEMORY

and p95/p50 and p99 are below 1 in each layout alone. It is WORSE if the median, p95/p50 or p99 has its
interval wholly above 1 and its ratio above MEDIAN (TAIL for the last two), or memory is above MEMORY.
Otherwise NOT SHOWN.

`wider` marks a cell where the median, p95 and p99 in ms all fall beyond noise, and in each layout, while p95/p50
rises: every call is quicker, the usual one most of all. It changes nothing unless WIDER_COUNTS, which is Louis's to
set before the plan is frozen: then such a cell reads PASS.

DECISIONS is the plan's table: its cells by number, who decides, who guards and which holdout must agree.
"""

import glob
import json
import random
import sys
from collections import defaultdict

MEDIAN, TAIL, MEMORY, BETTER = 1.01, 1.02, 1.02, 0.99
WIDER_COUNTS = False
AA = (0.95, 1.05)  # as bench/physical/score.py: here the median, candidate / its copy, in each layout
DECISIONS = {  # one decider must PASS, every guard must hold, and the holdout must lean the same way
    "wake, 1 MiB": {"deciders": ["2"], "guards": ["8", "9", "10", "11"], "holdout": "15"},
    "wake, 256 KiB": {"deciders": ["4", "6"], "guards": ["5", "7", "12"], "holdout": "16"},
    "cap": {"deciders": ["1"], "guards": [], "holdout": "14"},
    "both": {"deciders": ["3"], "guards": [], "holdout": None, "needs": "wake, 1 MiB"},
    "fresh, 256 KiB": {"deciders": ["13 api"], "guards": ["13 drop_inc"], "holdout": None},
}
CYCLE, RESAMPLES = 6, 1000
NAMES = ("median", "p95/p50", "p99", "p95")


def quantile(v, q):
    """v is sorted; linear between ranks, as numpy's default."""
    x = q * (len(v) - 1)
    i = int(x)
    return v[i] + (x - i) * (v[min(i + 1, len(v) - 1)] - v[i])


def shape(v):
    v = sorted(v)
    a, b, c = (quantile(v, q) for q in (0.5, 0.95, 0.99))
    return a, b / a, c, b


def calls(r, metric):
    return (
        [a + r["drop_ms"] for a in r["api_ms"]]
        if metric == "drop_inc"
        else [r["drop_ms"]]
        if metric == "drop"
        else r["api_ms"]
    )


def cycles(rows, metric="api"):
    """layout -> cycle -> calls and memory, for one arm's rows"""
    out = defaultdict(lambda: defaultdict(lambda: ([], [])))
    for r in rows:
        c = out[r["arm"][-1]][r["batch"], r["round"] // CYCLE]
        c[0].extend(calls(r, metric))
        c[1].append(r["rss_kb"])
    return out


def compare(cand, ctrl, seed=1):
    """candidate over control: {name: (ratio, low, high)} pooled, the ratios of each layout, and memory"""
    rng = random.Random(seed)
    keys = sorted((x, k) for x in cand for k in cand[x])
    if keys != sorted((x, k) for x in ctrl for k in ctrl[x]):
        raise SystemExit("gate: the arms' cycles differ")

    def ratios(ks):
        a = shape([t for x, k in ks for t in cand[x][k][0]])
        b = shape([t for x, k in ks for t in ctrl[x][k][0]])
        return [p / q for p, q in zip(a, b)]

    boot = [ratios([keys[rng.randrange(len(keys))] for _ in keys]) for _ in range(RESAMPLES)]
    ends = [(quantile(s, 0.025), quantile(s, 0.975)) for s in map(sorted, zip(*boot))]
    pooled = {n: (r, *e) for n, r, e in zip(NAMES, ratios(keys), ends)}
    layouts = {x: dict(zip(NAMES, ratios([i for i in keys if i[0] == x]))) for x in cand}
    rss = [quantile(sorted(m for x, k in keys for m in arm[x][k][1]), 0.5) for arm in (cand, ctrl)]
    return pooled, layouts, rss[0] / rss[1]


def wider(pooled, layouts, memory):
    falls = all(pooled[n][2] < 1 and all(x[n] < 1 for x in layouts.values()) for n in ("median", "p95", "p99"))
    return memory <= MEMORY and falls and pooled["p95/p50"][0] > 1


def verdict(pooled, layouts, memory):
    if WIDER_COUNTS and wider(pooled, layouts, memory):
        return "PASS"
    tail = ("p95/p50", "p99")
    limits = (("median", MEDIAN), *((n, TAIL) for n in tail))
    if memory > MEMORY or any(pooled[n][1] > 1 and pooled[n][0] > most for n, most in limits):
        return "WORSE"
    better = all(pooled[n][2] < 1 and pooled[n][0] <= BETTER and all(x[n] < 1 for x in layouts.values()) for n in tail)
    return "PASS" if better and pooled["median"][2] <= MEDIAN else "NOT SHOWN"


def holds(got):
    """A guard holds if it isn't WORSE and its median is shown to be within MEDIAN"""
    return verdict(*got) != "WORSE" and got[0]["median"][2] <= MEDIAN


def valid(cand, same):
    """The A/A check: in each layout, the median's interval for the candidate over its copy lies inside AA"""
    each = [compare({x: cand[x]}, {x: same[x]})[0]["median"] for x in cand]
    return all(AA[0] <= lo and hi <= AA[1] for _, lo, hi in each)


def leans(got):
    return all(got[0][n][0] < 1 for n in (("p95", "p99") if WIDER_COUNTS else ("p95/p50", "p99")))


def decide(cells):
    """{decision: outcome} from {cell: compare's result, or None if its A/A check failed}"""
    out = {}
    for name, d in DECISIONS.items():
        used = [*d["deciders"], *d["guards"], *([d["holdout"]] if d["holdout"] else [])]
        reads = {c: cells[c] and verdict(*cells[c]) for c in used}
        if None in reads.values():
            out[name] = "INVALID"
        elif "WORSE" in reads.values():
            out[name] = "WORSE"
        elif (
            any(reads[c] == "PASS" for c in d["deciders"])
            and all(holds(cells[c]) for c in used)
            and (not d["holdout"] or leans(cells[d["holdout"]]))
            and out.get(d.get("needs"), "PASS") == "PASS"
        ):
            out[name] = "PASS"
        else:
            out[name] = "NOT SHOWN"
    return out


def show(label, got):
    pooled, _, memory = got
    text = "  ".join(f"{n} {r:.3f} [{lo:.3f}, {hi:.3f}]" for n, (r, lo, hi) in pooled.items())
    print(f"{label:38} {text}  memory {memory:.3f}  {verdict(*got)}{', every call quicker' if wider(*got) else ''}")


def load(path):
    out = defaultdict(lambda: defaultdict(list))
    with open(path) as f:
        for line in f:
            r = json.loads(line)
            out[r["panel"]][r["arm"][:-2]].append(r)
    return out


def calibrate(root):
    (a,), (b,) = (glob.glob(f"{root}/{x}*/*/run/samples.jsonl") for x in ("i9-physical_", "i9-w6_"))
    first, w6 = load(a), load(b)
    m3a = lambda corpus, t, k: next(
        v["ctrl"]
        for p, v in w6.items()
        if p.startswith("stream-stream") and p.endswith(f"-{corpus}-{t}-vs-w3_m3a_lin_composed_{t}_{k}")
    )  # noqa: E731
    print("## A program against itself: every PASS or WORSE is false")
    for name, run in (("#30", first), ("W6", w6)):
        n = defaultdict(int)
        for p, v in sorted(run.items()):
            for x, y in (("cand", "same"), ("same", "cand")):
                got = compare(cycles(v[x]), cycles(v[y]))
                n[verdict(*got)] += 1
                if verdict(*got) != "NOT SHOWN":
                    show(f"{p} {x}/{y}", got)
        print(name, len(run), "cells, both ways:", dict(n))
    print("## Fewer or no idle workers: M3a at 10 threads over 20 (across panels, so cycles are not paired in time)")
    pair = lambda x, y: compare(*trim(cycles(x), cycles(y)))  # noqa: E731
    for k in (1024, 256):
        for c in ("wd-64", "wd-256"):
            show(f"{c} {k} KiB, 10/20 threads", pair(m3a(c, 10, k), m3a(c, 20, k)))
    print("## 256 KiB over 1 MiB, M3a streaming (across panels)")
    for c in ("wd-64", "wd-256"):
        for t in (4, 10, 20):
            show(f"{c} {t} threads, 256/1024 KiB", pair(m3a(c, t, 256), m3a(c, t, 1024)))


def trim(a, b):
    """The cycles both have, for arms of different panels"""
    keep = {x: a[x].keys() & b[x].keys() for x in a}
    return tuple({x: {k: arm[x][k] for k in keep[x]} for x in arm} for arm in (a, b))


if __name__ == "__main__":
    if sys.argv[1] == "calibrate":
        calibrate(sys.argv[2])
    else:
        arms = load(sys.argv[2])[sys.argv[3]]
        cand, ctrl = sys.argv[4:] or ("cand", "ctrl")
        for metric in ("api", "drop", "drop_inc") if arms[cand][0]["drop_ms"] else ("api",):
            show(metric, compare(cycles(arms[cand], metric), cycles(arms[ctrl], metric)))

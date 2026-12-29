"""Re-score CFAR v5's abstentions as probabilities, and list its W5 forecasts.

Reads two files from the pinned research commit, with `git show`. Changes neither. Fit on the
VM's abstentions only: one slope through the origin, and one noise term, on log ratios.

    git fetch --depth 1 origin 8b80db90d5cf3f221465d4a47c6b30da5d4ed195
    python3 rescore.py

R = wall(B) / wall(A), so R above 1 favours A. This is exploratory and after the fact.
"""

import csv
import io
import json
import random
import subprocess
from collections import defaultdict
from math import erf, exp, log
from pathlib import Path

PIN = "8b80db90d5cf3f221465d4a47c6b30da5d4ed195"
V5 = "research/perf_interface/evidence/v5"
HERE = Path(__file__).resolve().parent


def show(path):
    return subprocess.run(
        ["git", "show", f"{PIN}:{V5}/{path}"], cwd=HERE, check=True, capture_output=True, text=True
    ).stdout


def phi(x):
    return 0.5 * (1 + erf(x / 2**0.5))


pairs = [
    r
    for r in csv.DictReader(io.StringIO(show("readback/pairs.tsv")), delimiter="\t")
    if r["verdict"] == "PREDICT_ABSTAIN" and r["producer_verdict"] != "INVALID"
]
frozen = [json.loads(line) for line in show("frozen/i9/pairs.jsonl").splitlines()]


def rows(study):
    return [(log(float(r["predicted"])), log(float(r["observed"])), r) for r in pairs if r["study"] == study]


vm, i9 = rows("vm"), rows("retained")
slope = sum(p * o for p, o, _ in vm) / sum(p * p for p, _, _ in vm)
noise = (sum((o - slope * p) ** 2 for p, o, _ in vm) / len(vm)) ** 0.5
print(f"fit on {len(vm)} VM abstentions: slope {slope:.3f}, noise {noise:.3f}\n")

for name, data in (("VM (in sample)", vm), ("i9 W6, valid routes", i9)):
    won = [o > 0 for _, o, _ in data]
    prob = [phi(slope * p / noise) for p, _, _ in data]
    hits = sum(int(r["forced_hit"]) for _, _, r in data)
    brier = sum((q - w) ** 2 for q, w in zip(prob, won)) / len(data)
    print(f"{name}: {hits}/{len(data)} signs right; majority {max(sum(won), len(won) - sum(won))}; Brier {brier:.3f}")
    for lo, hi in ((0.5, 0.6), (0.6, 0.7), (0.7, 0.8), (0.8, 0.9), (0.9, 1.01)):
        z = [(max(q, 1 - q), (q > 0.5) == w) for q, w in zip(prob, won) if lo <= max(q, 1 - q) < hi]
        if z:
            print(f"  stated {sum(c for c, _ in z) / len(z):.2f}: right {sum(h for _, h in z) / len(z):.2f} of {len(z)}")

by = defaultdict(list)
for _, _, r in i9:
    by[r["a"].split("/")[0]].append(int(r["forced_hit"]))
random.seed(0)
boot = []
for _ in range(5000):
    draw = [h for _ in by for h in by[random.choice(list(by))]]
    boot.append(sum(draw) / len(draw))
boot.sort()
print(f"  resampling its {len(by)} corpora: [{boot[125]:.2f}, {boot[4875]:.2f}]\n")

# The repaired M3a run of 28 December: 256 KiB against 1 MiB chunks, streaming, on the i9
cells = csv.DictReader((HERE.parent / "2026-12-28-i9-m3a-repaired-result" / "cells.csv").open())
measured = {
    (c["corpus"], c["threads"]): 1 / float(c["time_ratio"]) for c in cells if c["decision"].startswith("chunk")
}
xy = []
print("chunk size, not in the fit: forecast, shrunk, measured")
for r in frozen:
    corpus, arm, threads, chunk, mode = r["a"].split("/")
    if "quarter_vs_default_w3_m3a" in r["id"] and mode == "streaming" and chunk == "256":
        m = measured[corpus, threads]
        xy.append((log(r["central"]), log(m)))
        print(f"  {corpus} t{threads}: {r['central']:.3f} {r['central'] ** slope:.3f} {m:.3f}")
print(f"  slope on these four: {sum(x * y for x, y in xy) / sum(x * x for x, _ in xy):.2f}\n")

# W5's registered `direct` and `split` cells on which v5 abstained
with (HERE / "w5-forecasts.tsv").open("w") as out:
    print("id\ta\tb\tv5_ratio\tshrunk_ratio\tp_a_faster", file=out)
    for r in frozen:
        threads = r["a"].split("/")[2]
        if r["id"].startswith("registration_w5/") and r["verdict"] == "PREDICT_ABSTAIN" and threads in "12":
            s = slope * log(r["central"])
            print(r["id"], r["a"], r["b"], f"{r['central']:.4f}", f"{exp(s):.4f}", f"{phi(s / noise):.3f}", sep="\t", file=out)

"""Descriptive #34 diagnostics and fresh-only precision planning from the archived run/."""

import json
import math
import sys
from collections import defaultdict
from pathlib import Path
from statistics import geometric_mean as gm
from statistics import median, stdev

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "physical"))
sys.dont_write_bytecode = True
from power import rounds_for, simulate  # noqa: E402

run = Path(sys.argv[1])
old = json.loads((run / "plan.json").read_text())
rows = defaultdict(list)
for line in (run / "samples.jsonl").read_text().splitlines():
    s = json.loads(line)
    if s["panel"].startswith("guard-oneshot-"):
        rows[s["file"], s["threads"]].append(s)

total = 0
grid = []
for p in old["panels"]:
    if p["mode"] != "oneshot":
        continue
    key, t = p["corpus"], p["threads"]
    samples = rows[old["corpora"][key]["file"], t]
    assert len(samples) == p["batches"] * 24 * 6
    spreads = defaultdict(list)
    for r in samples:
        for drop in (0, 1):
            spreads[r["arm"], drop].append(math.log(r["api_ms"][0] + drop * r["drop_ms"]))
    widest = max(map(stdev, spreads.values()))
    sd = max(0.05, 1.25 * widest)
    n = rounds_for(sd, 0.02 / 48, 24)
    grid.extend([(sd, n)] * 2)
    seconds = (n + n // 24) * 6 * (
        0.1 + sum(s["wall"] for s in samples) / len(samples)
    ) + 2.5 * n / 24
    total += seconds
    print(key, t, f"{widest:.3%} -> {sd:.3%}", n, f"{seconds / 60:.2f} min")
    if key not in ("heldout-docs", "binary"):
        continue
    for layout in ("D", "J"):
        sets = [
            [s for s in samples if s["arm"] == a + "-" + layout] for a in ("cand", "ctrl", "same")
        ]
        for group in sets:
            print(
                group[0]["arm"],
                "medians API, CPU, CPU/API, faults, involuntary switches",
                *(
                    round(
                        median(s[k][0] if k else s["cpu_ms"][0] / s["api_ms"][0] for s in group), 3
                    )
                    for k in ("api_ms", "cpu_ms", None, "minflt", "nivcsw")
                ),
            )
        for metric in ("api_ms", "cpu_ms"):
            a, b = sets[:2]
            ratios = [
                gm(x[metric][0] for x in a if x["batch"] == i)
                / gm(x[metric][0] for x in b if x["batch"] == i)
                for i in range(p["batches"])
            ]
            print(
                layout,
                metric,
                "GM",
                round(gm(ratios), 4),
                "batches >1",
                sum(r > 1 for r in ratios),
                "/",
                len(ratios),
            )
print("rounds", sum(n for _, n in grid) // 2, "minutes", total / 60)
for factor, shared, copies in [(1, 0, 0), (1, 0.02, 0), (1, 0, 0.01), (1.25, 0, 0)]:
    print(
        factor, shared, copies, simulate([(sd * factor, n) for sd, n in grid], 1000, shared, copies)
    )

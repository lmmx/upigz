"""The ratios and A/A figures of the repaired M3a i9 result, from its raw samples, without the frozen scorer.

  python3 -I recheck.py RUN_DIR [CSV]

RUN_DIR is the `run` directory of i9-m3a/20261228T083714Z.tar.gz. It exits with an error if a ratio
differs from report.json's by over 1e-12. CSV gets one line per cell and metric.
"""

import collections
import csv
import json
import math
import os
import statistics
import sys

run = sys.argv[1]
report = json.load(open(os.path.join(run, "report.json")))
log = {m: collections.defaultdict(list) for m in ("api", "drop_inc")}
n = 0
for line in open(os.path.join(run, "samples.jsonl")):
    s = json.loads(line)
    n += 1
    assert s["termination"] == "success"
    arm, layout = s["arm"].split("-")
    ms = statistics.fmean(s["api_ms"])
    log["api"][s["panel"], arm, layout].append(math.log(ms))
    if "drop_ms" in s:
        log["drop_inc"][s["panel"], arm, layout].append(math.log(ms + s["drop_ms"]))


def ratio(metric, panel, a, b, layouts):
    mean = lambda arm: statistics.fmean(x for y in layouts for x in log[metric][panel, arm, y])  # noqa: E731
    return math.exp(mean(a) - mean(b))


rows, worst, reach = [], 0.0, []
for c in report["cells"]:
    ends = f"-{c['corpus']}-{c['threads']}-vs-{c['ctrl'].replace(':', '_')}"
    (panel,) = {p for p, _, _ in log["api"] if p.startswith(f"{c['route']}-{c['mode']}-") and p.endswith(ends)}
    got = ratio(c["metric"], panel, "cand", "ctrl", "DJ")
    worst = max(worst, abs(got - c["ab"]["pooled"][0]))
    for y in "DJ":
        worst = max(worst, abs(ratio(c["metric"], panel, "cand", "same", y) - c["aa"][y][0]))
        reach.append((max(abs(x - 1) for x in c["aa"][y][1:]), c["route"], c["corpus"], c["threads"], c["metric"], y))
    rows.append([c["route"], c["mode"], c["corpus"], c["threads"], c["ctrl"], c["metric"], f"{c['gb_s']['cand']:.3f}", f"{c['gb_s']['ctrl']:.3f}"]
                + [f"{x:.4f}" for k in ("pooled", "D", "J") for x in c["ab"][k]] + [f"{x:.4f}" for y in "DJ" for x in c["aa"][y]]
                + ["pass" if c["aa_pass"] else "fail", f"{c['rss_ratio']:.2f}"])  # fmt: skip
print(f"{n} samples, {len(rows)} comparisons, largest difference from the report {worst:.1e}")
print(f"A/A intervals {len(reach)}, outside [0.95, 1.05]: {[r for r in reach if r[0] > 0.05]}; next widest {max(r for r in reach if r[0] <= 0.05)}")
if len(sys.argv) > 2:
    with open(sys.argv[2], "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        three = lambda k: [k, k + "_low", k + "_high"]  # noqa: E731
        w.writerow(["decision", "mode", "corpus", "threads", "control", "metric", "repaired_gb_s", "control_gb_s", *three("time_ratio"), *three("ordinary"), *three("aligned"), *three("aa_ordinary"), *three("aa_aligned"), "aa", "memory_ratio"])
        w.writerows(rows)
sys.exit(worst > 1e-12)

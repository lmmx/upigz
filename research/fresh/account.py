"""Summarize per-phase diagnostics separately for each trial cell."""

import gzip
import json
import sys
from collections import defaultdict
from statistics import median

all_rows = defaultdict(list)
for name, n, touch, m, ev in map(json.loads, gzip.open(sys.argv[1])):
    if not m:
        continue
    v = defaultdict(float)
    for k, a, b, i, x, y in ev:
        v[k] += (b - a) / 1e6
        if k == "replay":
            v["crc"] += y / 1e6
        if k == "storage":
            v["MiB"] = (x + y) / 2**20
        if k == "pool":
            start, end = a, b
    v["work"] = sum(v[k] for k in ("first", "touch", "replay", "commit"))
    v["other"] = v["pool"] - (v["work"] + v["wait"]) / n
    v["tail"] = (end - max(b for k, a, b, *_ in ev if k in ("first", "replay"))) / 1e6
    v["wait"] /= n
    v["user+sys"] = m[3] / 1e6
    v["kfault"] = m[4] / 1000
    v["release"] = (m[2] - m[1]) / 1e6
    v["scratch"] = m[10] / 1e6
    v["finish"] = v["total"] - v["find"] - v["alloc"] - v["pool"]
    v["byte"] = v["replay"] - v["crc"]
    v["count"] = sum(k == "first" for k, *_ in ev)
    all_rows[name, n, touch].append(v)
keys = "count total find alloc pool finish first commit touch byte crc wait other tail MiB user+sys kfault release scratch".split()
print("name n pre", " ".join(keys))
for key, rows in all_rows.items():
    print(*key, *(f"{median(x[k] for x in rows):.3f}" for k in keys))

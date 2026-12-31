"""Summarize the mirrored isolated stage logs without pooling corpora."""

import json, sys
from collections import defaultdict
from statistics import median

groups = defaultdict(list)
for line in open(sys.argv[1]):
    if line.startswith("round "):
        groups[c, arm].append(json.loads(line.split("stages ")[1]))
    elif not line.startswith("exact "):
        arm, c = line.split()
for key, rows in groups.items():
    assert len(rows) == 10
    print(*key, *[round(median(x) / 1e6, 3) for x in zip(*rows)])

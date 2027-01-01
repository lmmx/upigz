"""Summarize separately clocked header, pair construction and body intervals."""
from collections import defaultdict
from statistics import median
import json, sys
groups = defaultdict(list)
for line in open(sys.argv[1]):
    if line.startswith('round '):
        groups[key].append(json.loads(line.split('phases ')[1]))
    elif not line.startswith('exact'):
        key = line.strip()
for k, rows in groups.items():
    assert len(rows) == 6
    print(k, *[round(median(x)/1e6,4) for x in zip(*rows, strict=True)])

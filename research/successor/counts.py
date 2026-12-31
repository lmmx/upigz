"""Aggregate Cachegrind by machine function, including inlined routines."""

import json
import sys
from collections import Counter, defaultdict

totals = defaultdict(Counter)
lines = defaultdict(Counter)
for line in open(sys.argv[1]):
    if line.startswith("events:"):
        keys = line.split()[1:]
    if line.startswith("fl="):
        src = line.strip().split("/")[-1]
    if line.startswith("fn="):
        fn = line[3:].strip()
    if line[0].isdigit():
        n, *values = map(int, line.split())
        row = dict(zip(keys, values, strict=True))
        totals[fn].update(row)
        totals["total"].update(row)
        if "TokenDecoder>::body" in fn:
            lines[f"{src}:{n}"].update(row)
print(
    json.dumps(
        dict(
            functions=dict(sorted(totals.items(), key=lambda x: -x[1]["Ir"])[:14]),
            branches=dict(sorted(lines.items(), key=lambda x: -x[1]["Bcm"])[:12]),
        ),
        indent=2,
    )
)

"""Read only the original published-source measurements, never execute archived code."""

import hashlib
import json
import sys
import tarfile
from collections import defaultdict
from pathlib import Path
from statistics import mean

p = Path(sys.argv[1])
assert (
    hashlib.sha256(p.read_bytes()).hexdigest()
    == "e532f7f206844b16ca2b8538697f934717db0c7b183a06c00347a48c76a285db"
)
rows = defaultdict(list)
with tarfile.open(p) as t:
    for name, contract, i, arm, n, w, d, c, peak, f, *others in map(
        json.loads, t.extractfile("20261231T183427Z/samples.jsonl")
    ):
        if arm == "cand" and i and contract in ("stream", "fresh"):
            rows[name, n, contract].append(
                (w / 1e6, c / 1e6, d / 1e6, (d - w) / 1e6, others[-2] / 1e6, f, peak / 1024)
            )
print("file n mode samples call cpu inclusive free decoder faults peakMiB busy vacant_ms")
for key, r in sorted(rows.items()):
    a = list(map(mean, zip(*r)))
    busy = a[1] / a[0]
    print(*key, len(r), *(f"{x:.3f}" for x in [*a, busy, a[0] - a[1] / key[1]]))

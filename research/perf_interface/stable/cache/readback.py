"""Dimensionless diagnostics from the pinned, spent #39 receipt. No prices."""

from collections import defaultdict
from hashlib import sha256
import io
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tarfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import audit39


def summarize(blob):
    audit39.require(sha256(blob).hexdigest() == audit39.DIGEST, "receipt")
    data = defaultdict(list)
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        for record in map(json.loads, archive.extractfile(f"{audit39.RUN}/raw.jsonl")):
            if len(record) == 6 and record[1][0] == "chase":
                b, (_, kib, n, layout), cpus, heat, mhz, values = record
                w, m, c, u, minor, major, vol, inv, steps = values
                audit39.require(steps == n << 20 and minor == 2 and not major, "work or faults")
                data[kib, n, layout].append((w, c, c / (n * w), inv))
    audit39.require(len(data) == 21 and all(len(rows) == 24 for rows in data.values()), "cells")
    ratios = {}
    for key, rows in sorted(data.items()):
        w, c, occupancy, inv = zip(*rows, strict=True)
        ratios["/".join(map(str, key))] = {
            "capacity_fraction": round(median(occupancy), 5),
            "relative_mad_pct": [round(100 * median(abs(x - median(v)) for x in v)
                                        / median(v), 3) for v in (w, c)],
        }
    single = sorted(data[128, 1, "spread"])
    return dict(cells=ratios, solo_involuntary_by_wall=[row[3] for row in single])


if __name__ == "__main__":
    path = f"{audit39.EVIDENCE}:i9-independent/{audit39.RUN}.tar.gz"
    source = subprocess.check_output(["git", "show", path], cwd=HERE)
    print(json.dumps(summarize(source), sort_keys=True, indent=2))

"""Extract complete public call costs on the VM for pricing. Do not estimate speedup from unpaired medians."""

import argparse
import gzip
import json
from pathlib import Path
import statistics

from score import replay
from screen import CORPORA, need


def report(path, arm):
    """Show resource scales across the two layouts on one source of a full, verified grid."""
    rows = replay(path)
    need(sum(r["arm"] == arm for r in rows) == 60, "full grid required")
    with gzip.open(path, "rt") as f:
        h = json.loads(next(f))
        obs = [
            r
            for line in f
            if isinstance(r := json.loads(line), list) and r[0] == "sample" and r[3] == arm
        ]
    print(*h["ids"][arm])
    print("file T contract wall_ms cpu_ms peak_MiB faults")
    for name in CORPORA:
        for t in (1, 4, 10, 16, 20):
            for call in ("stream", "fresh", "cli"):
                data = [row[4] for row in obs if row[1][:3] == [name, call, t]]
                need(len(data) == 4 * h["pairs"], "both layouts")
                print(
                    name,
                    t,
                    call,
                    *(
                        round(statistics.median(x[j] for x in data) / k, 2)
                        for j, k in enumerate([1e6, 1e6, 1024, 1])
                    ),
                )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("arm")
    a = p.parse_args()
    report(a.path, a.arm)

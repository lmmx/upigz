"""Summarize resource observations from the native screen."""

import json, statistics, sys
from collections import defaultdict
from pathlib import Path


def stats(d):
    """Group unconsumed calls by input and exact descriptor."""
    groups = defaultdict(list)
    for line in (Path(d) / "raw.jsonl").read_text().splitlines():
        row = json.loads(line)
        if not row["parity"]:
            groups[row["corpus"], row["arm"]].append(row)
    print("corpus arm N faults excess KiB-peak life-cpu-ms api-ms drop-ms")
    for (k, a), rows in sorted(groups.items()):
        med = lambda x: statistics.median(r[x] for r in rows)
        print(
            k,
            a,
            len(rows),
            med("life_fault"),
            med("life_fault") - (med("n") + 4095) // 4096,
            med("peak_kib"),
            round(med("life_us_cpu") / 1000, 2),
            round(med("api_ns") / 1e6, 2),
            round(med("drop_ns") / 1e6, 2),
        )


if __name__ == "__main__":
    stats(sys.argv[1])

"""Rebuild every paired VM result from the raw rows, including the A/A control."""

import json
from pathlib import Path
from random import Random
import statistics as st
import sys

from screen import score


HERE = Path(__file__).resolve().parent / "evidence"


def verify(path):
    """Check order, checks, counts and scores and yield one summary per arm and cell."""
    with path.open() as fp:
        records = list(map(json.loads, fp))
    meta = records.pop(0)
    assert meta["columns"] == ["call_ns", "life_ns", "life_cpu_us", "rss_kib", "faults"]
    assert meta["cpus"] == [0, 1, 2, 3]
    assert all(len(digest) == 64 for digest in meta["hashes"].values())
    random = Random(meta["seed"])
    cells = {}
    while records and isinstance(records[0], dict) and "check" in records[0]:
        check = records.pop(0)
        *key, arm = check["check"]
        assert check["equal"] and arm + "-" + key[-1] in meta["hashes"]
        names = cells.setdefault(tuple(key), [])
        assert arm not in names
        names.append(arm)
    assert cells
    rows = iter(records)
    for key, names in cells.items():
        assert names[0] == "base"
        names = names + ["dup"]
        points = {k: [] for k in names}
        for pair in range(meta["pairs"]):
            order = names.copy()
            random.shuffle(order)
            for j, name in enumerate(order + order[::-1]):
                cell, round_, index, arm, row = next(rows)
                assert (tuple(cell), round_, index, arm) == (key, pair, j, name)
                assert 0 < row[0] <= row[1] and len(row) == 5 and min(row[2:]) > 0
                points[arm].append(row)
        summary = next(rows)
        assert tuple(summary["cell"]) == key
        assert score(points) == summary["scores"]
        peaks = {arm: st.median(t[3] for t in ts) for arm, ts in points.items()}
        for arm, fields in summary["scores"].items():
            yield (
                path.stem,
                "/".join(map(str, key)),
                arm,
                *fields["call"],
                fields["lifetime"][0],
                fields["lifetime_cpu"][0],
                round(peaks[arm] / peaks["base"], 5),
            )
    assert next(rows, None) is None


if __name__ == "__main__":
    print("run cell arm call low high life cpu median_peak")
    for path in map(Path, sys.argv[1:]) if len(sys.argv) > 1 else sorted(HERE.glob("*.jsonl")):
        for result in verify(path):
            print(*result)

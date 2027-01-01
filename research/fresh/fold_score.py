"""Paired whole first-pass service and per-chunk medians, same binary."""

import csv
import gzip
import statistics
from collections import defaultdict
from pathlib import Path

from score import interval

for path in sorted((Path(__file__).parent / "data").glob("fold-*.csv.gz")):
    groups = defaultdict(lambda: defaultdict(list))
    rounds = defaultdict(lambda: [0, 0])
    for row in csv.reader(gzip.open(path, "rt")):
        r, i, j, arm, t = map(int, row)
        groups[i][arm].append(t)
        rounds[r][arm] += t / 2e6
    assert len(rounds) == 8
    assert sorted(groups) == list(range(len(groups)))
    for block in groups.values():
        assert len(block[0]) == len(block[1]) == 16
    service = [sum(statistics.median(row[a]) for row in groups.values()) / 1e6 for a in range(2)]
    result = interval([b / a for a, b in rounds.values()])
    print(
        path.name,
        len(groups),
        "round ratio lo hi",
        *(round(x, 5) for x in result),
        "summed chunk medians ms",
        *(round(x, 3) for x in service),
        "ratio",
        round(service[1] / service[0], 5),
    )

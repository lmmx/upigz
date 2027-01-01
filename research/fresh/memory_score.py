"""Summarize output provisioning, write bandwidth and release."""

from collections import defaultdict
from pathlib import Path
from statistics import median

from score import interval

cells = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
for row in (Path(__file__).parent / "data/memory.txt").read_text().splitlines()[1:]:
    size, t, shape, i, arm, *v = row.split()
    cells[int(size), int(t), shape][i][arm].append([int(x) / 1e6 for x in v])
print(
    "bytes threads first arm alloc_us advise_us cold_ms warm_ms repeat_ms free_ms repeat_GBps cold_ratio lo hi"
)
for k, pairs in sorted(cells.items()):
    assert len(pairs) == 6
    for arm in ("base", "hint"):
        assert all(len(v[arm]) == 2 for v in pairs.values())
        samples = [r for v in pairs.values() for r in v[arm]]
        a, b, c, d, e, f = map(median, zip(*samples))

        def pair(v, tag):
            """Combine a trial and its reverse in log space."""
            return (v[tag][0][2] * v[tag][1][2]) ** 0.5

        effect = interval([pair(v, arm) / pair(v, "base") for v in pairs.values()])
        print(
            *k,
            arm,
            *(f"{x:.4f}" for x in (a * 1000, b * 1000, c, d, e, f, k[0] / e / 1e6, *effect)),
        )

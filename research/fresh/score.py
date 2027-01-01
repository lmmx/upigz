"""Paired time ratios with untrimmed two-sided 95% Student limits on log scale."""

import json
import math
import sys
from collections import defaultdict
from statistics import geometric_mean as gm
from statistics import mean, median, stdev


def read(path):
    """Group raw observations by cell, pair and arm."""
    data = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    with open(path) as f:
        _, tag, seed, reps, tags, files, counts, modes, layouts = json.loads(next(f))
        checks = {}
        for key, i, arm, r in map(json.loads, f):
            key = tuple(key)
            if i == "check":
                checks[key, arm] = r
            else:
                assert (key, "base" if arm == "dup" else arm) in checks
                data[key][i][arm].append(r)
    return data, int(reps), tags.split(",")


def interval(v):
    """Return the geometric mean and Student limits on the original scale."""
    n = len(v)
    t = {
        2: 12.7062,
        3: 4.30265,
        4: 3.18245,
        5: 2.77645,
        6: 2.57058,
        8: 2.36462,
        10: 2.26216,
        12: 2.20099,
        16: 2.13145,
        20: 2.09303,
        24: 2.06866,
        32: 2.03952,
        48: 2.01175,
        64: 1.99835,
    }[n]
    z = list(map(math.log, v))
    m = mean(z)
    h = t * stdev(z) / math.sqrt(n)
    return [math.exp(x) for x in (m, m - h, m + h)]


def score(path, base="base"):
    """Print all timing ratios relative to the specified arm."""
    data, reps, tags = read(path)
    print(
        "file workers contract layout arm n wall lo hi CPU lo hi inclusive lo hi rss faults wall_ms release_ms teardown_ms max_ms"
    )
    for key, groups in sorted(data.items()):
        pairs = [g for g in groups.values() if all(len(g[a]) == 2 for a in tags)]
        assert len(pairs) == len(groups) == reps, (key, "incomplete mirrored group")
        for arm in tags:

            def ratio(i):
                return interval(
                    [gm(r[i] for r in g[arm]) / gm(r[i] for r in g[base]) for g in pairs]
                )

            samples = [r for g in pairs for r in g[arm]]
            metrics = [
                *ratio(0),
                *ratio(1),
                *ratio(2),
                ratio(3)[0],
                median(r[4] for r in samples),
                gm(r[0] for r in samples) / 1e6,
                median(r[2] - r[0] for r in samples) / 1e6,
                median(r[5] for r in samples) / 1e6,
                max(r[0] for r in samples) / 1e6,
            ]
            print(*key, arm, len(pairs), *(f"{x:.4f}" for x in metrics))


if __name__ == "__main__":
    score(*sys.argv[1:])

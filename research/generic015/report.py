"""Ratios above one favor the named arm. Check complete blocks before reporting."""

import csv
import math
import statistics as st
import sys
from collections import defaultdict

from run import CORPORA, cases

T = {8: 2.365, 10: 2.262, 12: 2.201, 16: 2.131, 20: 2.093, 24: 2.069, 32: 2.040}


def ratio(pairs):
    x = [math.log(a / b) for a, b in pairs]
    mean = st.mean(x)
    d = T[len(x)] * st.stdev(x) / math.sqrt(len(x))
    return " ".join(f"{math.exp(k):.3f}" for k in (mean, mean - d, mean + d))


def report(stage, path, reps):
    cells = defaultdict(dict)
    with open(path) as f:
        for row in csv.DictReader(f):
            key = row["corpus"], row["mode"], int(row["p"]), row["arm"]
            i = int(row["round"])
            assert i not in cells[key]
            cells[key][i] = row
    print("file mode p arm GB/s rss_MiB ratio low high cpu_ratio")
    for corpus, mode, p, arms in cases(stage):
        data = {}
        for arm in arms.split():
            block = cells.pop((corpus, mode, p, arm))
            assert sorted(block) == list(range(reps + 1))
            data[arm] = [block[i] for i in range(1, reps + 1)]
        ref = next(iter(data.values()))
        for arm, rows in data.items():
            speed = CORPORA[corpus]["decoded_bytes"] / st.geometric_mean(
                float(r["ns"]) for r in rows
            )
            rss = st.median(int(r["peak_kib"]) for r in rows) / 1024

            def relative(metric):
                return ratio((int(a[metric]), int(b[metric])) for a, b in zip(ref, rows))

            print(
                corpus,
                mode,
                p,
                arm,
                f"{speed:.3f} {rss:.1f}",
                relative("ns"),
                relative("cpu_us").split()[0],
            )
    assert not cells


if __name__ == "__main__":
    report(sys.argv[1], sys.argv[2], int(sys.argv[3]))

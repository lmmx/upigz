"""The spread of a fresh process in this benchmark's regime, from mibz2's own i9 rounds.

  python3 -I bench/physical/regime.py BATCH.json ...

The files are the four `batch-000N.json` of bench-strip-constructor-lb64-i9 (mibz2 #4111), on
mibz2's `evidence` branch. Its processes were fresh, decoded once into fresh output on 10
unpinned threads, and ran back to back after a 100 ms pre-spin, as this benchmark's do.
"""

import itertools
import json
import math
import sys
from collections import defaultdict
from statistics import fmean, median, stdev, variance

CYCLE = 8  # its arms


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    by, size = defaultdict(lambda: defaultdict(dict)), 0
    for path in sys.argv[1:]:
        with open(path) as f:
            samples = json.load(f)["samples"]
        size = len({s["round"] for s in samples})
        for s in samples:
            by[s["file"].split("/")[-1]][s["arm"].split("@")[0]][s["round"]] = math.log(s["api_s"])
    print("| input | ms | spread of one arm, from pairs: mean, worst | cycles' variance over independent rounds' | variance shared by a batch |")
    print("|---|---:|---:|---:|---:|")
    for name, arms in by.items():
        spread, cycles, shared = [], [], []
        for a, b in itertools.combinations(arms, 2):
            d = [arms[a][r] - arms[b][r] for r in sorted(arms[a])]
            spread.append(stdev(d) / math.sqrt(2))
            cycles.append(CYCLE * variance(fmean(d[i : i + CYCLE]) for i in range(0, len(d), CYCLE)) / variance(d))
            batches = [d[i : i + size] for i in range(0, len(d), size)]
            own = fmean(variance(x) for x in batches)
            shared.append((variance(fmean(x) for x in batches) - own / size) / own)
        ms = 1000 * math.exp(median(v for a in arms.values() for v in a.values()))
        print(f"| {name} | {ms:.1f} | {fmean(spread):.1%}, {max(spread):.1%} | {fmean(cycles):.2f} | {fmean(shared):+.1%} |")


if __name__ == "__main__":
    main()

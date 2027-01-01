"""Descriptive equal-cell means for navigation. See score.py for per-cell inference."""

import argparse
from pathlib import Path
from statistics import geometric_mean
from score import replay


def describe(path, ref, partial):
    """Summarize parallel cells without mixing files, contracts or layouts."""
    results = replay(path, ref, partial)
    for arm in dict.fromkeys(x["arm"] for x in results):
        data = [x for x in results if x["arm"] == arm]
        print(arm, "/", ref, "(wall, CPU)")
        for f in ["wd-256", "silesia"]:
            for c in ["stream", "fresh", "cli"]:
                print(f, c, end=" ")
                for layout in "dj":
                    rows = [
                        x
                        for x in data
                        if x["key"][0:2] == (f, c) and x["key"][2] != 1 and x["key"][3] == layout
                    ]
                    ratios = [
                        geometric_mean(x["ratios"][col][0] for x in rows)
                        for col in ["wall_ns", "cpu_ns"]
                        if rows
                    ]
                    print(layout, len(rows), *(round(r, 4) for r in ratios), end="  ")
                print()
        for col in ["wall_ns", "cpu_ns", "rss_kib", "faults"]:
            r = [x["ratios"][col] for x in data]
            print(
                col,
                len(r),
                "lower/upper separated",
                sum(v[2] < 1 for v in r),
                sum(v[1] > 1 for v in r),
                "extremes",
                min(v[0] for v in r),
                max(v[0] for v in r),
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("--ref", default="base")
    p.add_argument("--partial", action="store_true")
    a = p.parse_args()
    describe(a.path, a.ref, a.partial)

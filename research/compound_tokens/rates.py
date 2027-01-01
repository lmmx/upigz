"""Translate the archived full-call clocks into measured guest rates, with their paired ratios."""

from collections import defaultdict
import gzip
import json
import statistics as st
import argparse

from audit import DATA
from score import replay, pretty
from screen import COLS, SOURCES, need


def report(trials, arm):
    """Keep the timing and the rate reciprocal. Derive neither one from the i9 or a model."""
    print(f"# Recorded rates of {arm.upper()} on the four-CPU guest\n")
    print(
        "Decimal GB/s is decoded bytes divided by the geometric mean of the complete call in ns. The rate columns use the release / candidate order. Wall and CPU ratios use candidate divided by release. The centered release weights the two identical controls equally on the log scale. A time ratio below one favors the candidate. The launch column includes process start, input and teardown. CLI uses its entire process as the measured call. No physical projection.\n"
    )
    seen = {}
    for name in trials:
        path = DATA / (name + ".jsonl.gz")
        with gzip.open(path, "rt") as file:
            h = json.loads(next(file))
            values = defaultdict(list)
            for row in map(json.loads, file):
                if isinstance(row, list) and row[0] == "sample":
                    values[tuple(row[1]), row[3]].append(row[4][COLS.index("wall_ns")])
        for k in ["base", arm]:
            need(h["ids"][k] == seen.setdefault(k, h["ids"][k]), k)
        ref = "center" if "dup" in h["arms"] else "base"
        print(f"## [{name}](data/{name}.jsonl.gz) • {h['pairs']} mirrored pairs\n")
        print(
            "| Input | Call | Workers | Layout | ms | GB/s | Wall ratio [95%] | CPU ratio [95%] | Launch ratio [95%] |"
        )
        print("|---|---|---:|---|---|---|---|---|---|")
        for row in replay(path, ref):
            if row["arm"] != arm:
                continue
            key = row["key"]
            release = values[key, "base"]
            if ref == "center":
                release = release + values[key, "dup"]
            times = [st.geometric_mean(a) for a in (release, values[key, arm])]
            need([round(v * 1e-6, 3) for v in times] == row["ms"], key)
            rates = [SOURCES[key[0]]["decoded_bytes"] / v for v in times]
            ratios = [pretty(row["ratios"][k]) for k in ["wall_ns", "cpu_ns", "process_ns"]]
            cols = [
                *map(str, key),
                " → ".join(f"{v / 1e6:.2f}" for v in times),
                " → ".join(f"{v:.3f}" for v in rates),
                *ratios,
            ]
            print("| " + " | ".join(cols) + " |")
        print()
    print(f"Source revisions are `{seen['base'][0]}` and `{seen[arm][0]}`.")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("arm")
    p.add_argument("trials", nargs="+")
    args = p.parse_args()
    report(args.trials, args.arm)

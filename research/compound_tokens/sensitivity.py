"""Display every mirrored pair and the sensitivity to one pair in complete confirmation runs."""

import argparse
import gzip
import json
import math
from pathlib import Path
from statistics import mean, median

from screen import COLS, need
from score import replay, pretty

DATA = Path(__file__).resolve().parent / "data"


def summarize(trial, arm, ref, calls):
    """Reconcile an independent pair construction with score.py. No trimming or retries."""
    path = DATA / (trial + ".jsonl.gz")
    verified = {r["key"]: r for r in replay(path, ref) if r["arm"] == arm}
    with gzip.open(path, "rt") as src:
        h = json.loads(next(src))
        n = h["pairs"]
        rows = [row for row in map(json.loads, src) if isinstance(row, list) and row[0] == "sample"]
    need(verified and n >= 4, trial)
    print(f"## {trial} · {arm} / {ref}\n")
    print(
        "| Corpus | API | Workers | Layout | Metric | GM [95%] | Median | Favorable pairs | Leave-one-out range |"
    )
    print("|---|---|---:|---|---|---|---:|---:|---|")
    detailed = []
    for key, summary in verified.items():
        if calls and (key[1], key[2]) not in calls:
            continue
        by_pair = [{} for _ in range(n)]
        for _, cell, i, a, metrics in rows:
            if list(key) == cell:
                by_pair[i].setdefault(a, []).append(metrics)
        for metric in ("wall_ns", "cpu_ns"):
            col = COLS.index(metric)
            prices = []
            for pair in by_pair:

                def value(a):
                    need(len(pair[a]) == 2, "mirror")
                    return mean(math.log(row[col]) for row in pair[a])

                reference = (value("base") + value("dup")) / 2 if ref == "center" else value(ref)
                prices.append(value(arm) - reference)
            ratios = summary["ratios"][metric]
            need(abs(math.exp(mean(prices)) - ratios[0]) <= 0.00000051, "pair drift")
            sides = sum(x < 0 for x in prices)
            without = [math.exp(mean(prices[:i] + prices[i + 1 :])) for i in range(n)]
            label = metric.removesuffix("_ns")
            med = median(math.exp(x) for x in prices)
            cells = [
                *map(str, key),
                label,
                pretty(ratios),
                f"{med:.4f}",
                f"{sides} / {n}",
                f"{min(without):.4f}–{max(without):.4f}",
            ]
            print("| " + " | ".join(cells) + " |")
            detailed.append(
                " ".join(cells[:5]) + "  " + " ".join(f"{math.exp(x):.4f}" for x in prices)
            )
    need(detailed, "empty filter")
    print("\n<details><summary>Ratios in recorded pair order</summary>\n\n```")
    print(*detailed, sep="\n")
    print("```\n\n</details>")


def render(trial, arm, refs, calls=None):
    """Include both controls and direct parent comparisons."""
    print(f"# Paired sensitivity of {arm.upper()}\n")
    print(
        f"[Recorded calls](data/{trial}.jsonl.gz) · Each observation is the mean log ratio over a shuffled order and its mirror. GM is the exponentiated mean over all pairs. A favorable pair has ratio below one. The last column shows the smallest and largest geometric mean after leaving out exactly one pair at a time. It is a sensitivity diagnostic. All reported estimates and 95% intervals use the complete sample. These are cellwise intervals. No pooled percentages or selection of observations.\n"
    )
    print(
        "Center uses the geometric mean of both calls of the same release binary in each half of the observation. The increment uses the parent directly.\n"
    )
    for index, ref in enumerate(refs):
        if index:
            print()
        summarize(trial, arm, ref, calls)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("trial")
    p.add_argument("arm")
    p.add_argument("refs", nargs="+")
    p.add_argument("--targets", action="store_true", help="limit to streaming 16T and fresh 20T")
    a = p.parse_args()
    render(a.trial, a.arm, a.refs, {("stream", 16), ("fresh", 20)} if a.targets else None)

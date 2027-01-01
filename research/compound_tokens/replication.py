"""Summarize matched public calls for a given pair of immutable sources, with no pooling."""

import argparse
from functools import lru_cache
import gzip
import json
from pathlib import Path
from audit import DATA, RUNS
from score import replay
from screen import need


@lru_cache
def records(path, ref):
    """Use each raw experiment once for a particular denominator."""
    return {(r["key"], r["arm"]): r["ratios"] for r in replay(path, ref)}


def format_pair(observations, ref, arm, key, metric, layouts):
    """Show interval direction by layout without a second test over cells."""
    if ref is None:
        return "—"
    vals = []
    for layout in layouts:
        result = observations[ref][((*key, layout), arm)][metric]
        vals.append(f"{result[0]:.3f}" + ("↓" if result[2] < 1 else "↑" if result[1] > 1 else ""))
    return " / ".join(vals)


def report(arm, parent):
    """List every eligible run, including the disfavored results and each identical control."""
    print(f"# Replications of {arm.upper()} and the increment over {parent.upper()}\n")
    print(
        "Each row is a separate comparison on the same shuffled mirrored calls. D / J for the release layouts, G for the ordinary Cargo consumer. Ratios below one favor the named candidate. A down or up arrow means the paired 95% interval falls wholly below or above one. Intervals are per cell without a multiple-test correction. The row links to the complete records. No ratios have been combined across runs.\n"
    )
    print(
        "When a duplicate exists, use the geometric center of two calls of the same release executable within each observation. Otherwise use the single release. The last column gives the duplicate relative to the first release. Treat a shift greater than 3% as a warning. The increment always uses the indicated parent directly.\n"
    )
    seen = {}
    runs = []
    for name, (grid, _, pairs, arms) in RUNS.items():
        names = arms.split()
        if (
            arm not in names
            or parent not in names
            or grid not in ("all", "candidate", "ordinary", "wake", "probe", "threshold", "targets")
        ):
            continue
        path = DATA / (name + ".jsonl.gz")
        with gzip.open(path, "rt") as source:
            h = json.loads(next(source))
        for a in [arm, parent, "base"]:
            need(seen.setdefault(a, h["ids"][a]) == h["ids"][a], "revision changed")
        dup = "dup" in names
        ref = "center" if dup else "base"
        vals = {r: records(path, r) for r in set(["base", parent, ref])}
        runs.append((name, pairs, ref, vals, "g" if grid == "ordinary" else "dj"))
    need(runs, "no matching comparisons")
    for who, ident in seen.items():
        print(f"* {who} uses `{ident[0]}`, src `{ident[1]}`.")
    for f in ("wd-256", "silesia"):
        print(f"\n## {f}\n")
        print(
            "| Contract | Workers | Run | Pairs | Wall / release | CPU / release | Wall / parent | CPU / parent | Duplicate wall |"
        )
        print("|---|---:|---|---:|---:|---:|---:|---:|---:|")
        for c, t in [("stream", 16), ("fresh", 20), ("stream", 4), ("fresh", 4), ("cli", 16)]:
            for name, pairs, ref, vals, layouts in runs:
                key = (f, c, t)
                if ((*key, layouts[0]), arm) not in vals[ref]:
                    continue
                cols = [c, str(t), f"[{name}](data/{name}.jsonl.gz)", str(pairs)]
                for r in [ref, parent]:
                    for metric in ("wall_ns", "cpu_ns"):
                        cols.append(format_pair(vals, r, arm, key, metric, layouts))
                cols.append(
                    format_pair(
                        vals, "base" if ref == "center" else None, "dup", key, "wall_ns", layouts
                    )
                )
                print("| " + " | ".join(cols) + " |")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("arm")
    p.add_argument("parent")
    a = p.parse_args()
    report(a.arm, a.parent)

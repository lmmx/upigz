"""Check whether the same binaries repeat across different complete experiments.

Each within-experiment effect is one unit here, even when the number of pairs differs.
This is a retrospective sensitivity check, never a new set of independent samples.
"""

import argparse
from collections import defaultdict
import gzip
import json
import math
from pathlib import Path
import statistics as st

from score import pretty, replay, t_crit
from screen import GRIDS, need


def across(rows, field):
    """Equal weight per run, allowing for between-run dispersion."""
    log = [math.log(r["ratios"][field][0]) for r in rows]
    m = st.mean(log)
    d = st.stdev(log) * t_crit(len(log) - 1) / math.sqrt(len(log))
    return pretty([math.exp(m), math.exp(m - d), math.exp(m + d)])


def describe(arm, paths, parent="base"):
    """Require identical candidate/release source and executable hashes in each cell."""
    need(len(paths) == len(set(paths)) and len(paths) > 1, "inputs")
    need(parent != arm and parent not in ("center", "dup"), "distinct comparison sources")
    groups = defaultdict(list)
    previous = {}
    spans = []
    names = []
    for path in paths:
        with gzip.open(path, "rt") as stream:
            h = json.loads(next(stream))
            last = json.loads(list(stream)[-1])
        spans.append((h["start"], last["end"]))
        names.append(path.name.removesuffix(".jsonl.gz"))
        need(arm in h["ids"] and parent in h["ids"], "missing identity")
        ref = "center" if "dup" in h["arms"] and parent == "base" else parent
        rows = [r for r in replay(path, ref) if r["arm"] == arm]
        for row in rows:
            key = row["key"]
            f, c, t, l = key
            hashes = [
                h["hashes"][("" if c == "cli" else "api-") + a + "-" + l] for a in (parent, arm)
            ]
            identity = (
                [h[k] for k in ("cpu", "quota", "kernel", "model")],
                h["ids"][arm],
                h["ids"][parent],
                h["hashes"]["launch"],
                hashes,
            )
            need(previous.setdefault(key, identity) == identity, "different build or machine")
            groups[key].append(row)
    spans.sort()
    need(all(a[1] <= b[0] for a, b in zip(spans, spans[1:])), "overlapping recordings")
    need(set(groups) == {(*k, l) for k in GRIDS["all"] for l in "dj"}, "incomplete")
    print("# Same binaries across runs\n")
    label = "the release" if parent == "base" else parent.upper()
    print("Comparing", arm, "to", label, "in", ", ".join(names) + ".")
    if parent == "base":
        print(
            "A duplicate, when present, enters as the geometric center of its two identical controls.",
            end=" ",
        )
    print(
        "Equal weight per experiment on the log scale. The intervals use between-experiment variation. The lower count is the number of experiments with point estimate below parity. Explore consistency only.\n"
    )
    print(
        "| File | Call | T | Layout | Runs | Pairs | Wall [95%] | CPU [95%] | Peak | Lower wall / CPU |"
    )
    print("|---|---|---:|---|---:|---:|---|---|---:|---:|")
    for key, rows in sorted(groups.items()):
        lower = [sum(r["ratios"][k][0] < 1 for r in rows) for k in ["wall_ns", "cpu_ns"]]
        peak = st.geometric_mean(r["ratios"]["rss_kib"][0] for r in rows)
        print(
            "| "
            + " | ".join(
                [
                    *map(str, key),
                    str(len(rows)),
                    str(sum(r["pairs"] for r in rows)),
                    across(rows, "wall_ns"),
                    across(rows, "cpu_ns"),
                    f"{peak:.4f}",
                    f"{lower[0]} / {lower[1]}",
                ]
            )
            + " |"
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("arm")
    p.add_argument("names", nargs="+")
    p.add_argument("--parent", default="base")
    a = p.parse_args()
    describe(
        a.arm,
        [Path(__file__).resolve().parent / "data" / (name + ".jsonl.gz") for name in a.names],
        a.parent,
    )

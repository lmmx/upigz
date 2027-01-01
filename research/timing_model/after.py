#!/usr/bin/env python3
"""After the score: what literals cost in pass 1, and three counts that don't explain it.

    after.py

It reads evidence/0.1.5-vm-after/, measured once kafka-jars had been scored, so nothing here is a test
of revision 1. `probe-long-runs` is probe.rs with one more count, literals past the 16th of a run.
"""

import os
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
os.environ["TIMING_CRATE"] = "0.1.5"
sys.path.insert(0, str(HERE))
from model import SYMBOLS, load, nnls  # noqa: E402

WHERE = HERE / "evidence/0.1.5-vm-after"


def chunks():
    data = load(WHERE / "probe-long-runs.json.gz")
    out = {}
    for key, p in data["files"].items():
        for c in p["chunks"]:
            row = dict(zip(data["fields"], c))
            row["pass1"] = row["p1_ns"] - row["tables_ns"]
            row["lit_share"] = row["lits"] ** 2 / row["out"]
            out.setdefault(key.split("/")[0], []).append(row)
    return out


def spread(values):
    q = statistics.quantiles(values, n=20)
    return f"{len(values)} chunks, median {statistics.median(values):.2f}, 10th to 90th percentile {q[1]:.2f} to {q[17]:.2f}"


if __name__ == "__main__":
    by_file = chunks()
    print("pass 1 less its tables, ns per literal, chunks that are over 90% literals:")
    for n, rows in by_file.items():
        dense = [r["pass1"] / r["lits"] for r in rows if r["lits"] > 0.9 * r["out"]]
        if len(dense) > 3:
            print(f"  {n}: {spread(dense)}")
    print("  kafka-jars, every chunk:", spread([r["pass1"] / r["lits"] for r in by_file["kafka-jars"] if r["lits"]]))
    print("pass 1, error on each file with kafka-jars among the priced files:")
    for extra in (None, "in_bits", "long_run_lits", "lit_share"):
        fields = SYMBOLS + ([extra] if extra else [])
        rows = [r for v in by_file.values() for r in v]
        c = nnls([[r[f] for f in fields] for r in rows], [r["pass1"] for r in rows])
        miss = {n: 100 * (sum(x * r[f] for r in v for x, f in zip(c, fields)) / sum(r["pass1"] for r in v) - 1) for n, v in by_file.items()}
        print(f"  {extra or 'as it is'}:", ", ".join(f"{n} {v:+.0f}%" for n, v in miss.items()))

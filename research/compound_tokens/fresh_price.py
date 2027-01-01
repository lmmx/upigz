"""Count wait returns with no job. Calculate sensitivity to wake latency, not CPU saved."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import subprocess

from fresh_trace import breakdown
from screen import CORPORA, need

DATA = Path(__file__).resolve().parent / "data"


def prices():
    """Get the same pinned prices as the original pass estimate."""
    model = json.loads((DATA / "model16.json").read_text())
    path = "research/timing_model/published/prices-0.1.6-vm.json"
    value = subprocess.check_output(["git", "show", model["rev"] + ":" + path])
    need(hashlib.sha256(value).hexdigest() == model["sha256"][path], "different model")
    return json.loads(value)["prices"]


def row(t, ns, workers):
    """Classify each return by that worker’s very next action under the mutex."""
    totals = [0, 0, 0]
    for log in workers:
        for i, event in enumerate(log):
            if event[0] != 2:
                continue
            need(log[i + 1][0] == 1, "no drain after wait")
            k = log[i + 2][0]
            need(k in (0, 2, 3, 4), "unexpected dispatch")
            totals[{2: 0, 0: 1, 3: 2, 4: 2}[k]] += 1
    a = breakdown(t, ns, workers)
    need(sum(totals) == a[9], "lost wake")
    unassigned = a[0] - sum(a[1:5])
    need(unassigned >= 0, "overlap")
    return *totals, unassigned, unassigned / a[0] * 100


def report(raw, p):
    """Show medians of separately computed statistics and illustrative total latency."""
    with gzip.open(raw, "rt") as s:
        tr = json.load(s)
    print(*tr["ids"])
    print("file T no_job terminal got_job uncovered_ms uncovered_pct 60pct_10us_ms 85pct_model_ms")
    for f in CORPORA:
        for t in (4, 10, 16, 20):
            rows = {i: row(t, ns, w) for ff, tt, i, ns, w in tr["data"] if (ff, tt) == (f, t)}
            need(set(rows) == set(range(6)), "six trials per cell")
            y = [statistics.median(col) for col in zip(*rows.values(), strict=True)]
            print(
                f,
                t,
                *(
                    round(k, 3)
                    for k in [*y, y[0] * 0.60 * 10 / 1000, y[0] * 0.85 * p["wake_us"] / 1000]
                ),
            )


def widths():
    """Price grouping literal roots over the same complete corpus runs."""
    a = json.loads((DATA / "literal-runs.json").read_text())
    print("file width fewer_turns fewer_refills extra_proxy_misses price_ms")
    for f in CORPORA:
        count = a[f]["rolls"]
        errors = [sum(k[2] for k in v) for v in a[f]["br"]]
        for i in (1, 2):
            turns = count[0][0] - count[i][0]
            refills = turns - count[i][2]
            missed = errors[i] - errors[0]
            print(
                f,
                i + 2,
                turns,
                refills,
                missed,
                round((turns + 0.8 * refills - 4 * missed) / 1e6, 3),
            )


if __name__ == "__main__":
    args = argparse.ArgumentParser()
    args.add_argument("raw", type=Path)
    raw = args.parse_args().raw
    p = prices()
    print(
        "Intel VM",
        *(
            f"{k}={p[k]:.4f}"
            for k in (
                "wake_us",
                "spawn_us",
                "handover_us",
                "first_touch_ns_per_kb",
                "pass1_turn_ns",
            )
        ),
    )
    report(raw, p)
    widths()

"""This run's figures in the form that the Performance model page reads (docs/scripts/performance_model.py).

The page's earlier paired runs had two arms and bench/qual_0_1_5's report. Here `cand`, what was released,
is read against `base`, in the shipped layout. Page faults weren't recorded: they are None, never zero.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from plan import BATCH, CORPORA, interval, need, schedule, score  # noqa: E402, F401
from protocol import check_health as check_record  # noqa: E402
from protocol import check_machine  # noqa: E402, F401


def check_health(records):
    """Every reading on its own, and no throttle or governor change since the first."""
    need(len(records) == 1 + len(list(schedule())), "missing telemetry")
    first = records[0]
    for r in records:
        check_record([r], preflight=True)
        need(all(r[k] == first[k] for k in ("throttles", "governors")), "throttled")


def site_report(report, rows):
    cpu = {}
    for file, contract, layout, number, arm, workers, _ns, cpu_ns, _rss in rows:
        if number:
            cpu.setdefault((file, contract, layout, workers, arm), []).append(cpu_ns)
    cells = {}
    for c in report["cells"]:
        if c["layout"] != "d" or c["file"] not in CORPORA:
            continue
        key = (c["file"], c["contract"], "d", c["workers"])
        cells.setdefault(f"{c['file']}:{c['contract']}", []).append(
            {
                "threads": c["workers"],
                "ratio": c["over_base"]["cand"],
                "cpu_ratio": interval(
                    [a / b for a, b in zip(cpu[(*key, "cand")], cpu[(*key, "base")])], BATCH
                ),
                "rss_ratio": c["rss_over_base"]["cand"],
                "minflt_ratio": None,
                **{f"{a}_gbps": c["gbps"][a] for a in ("base", "cand")},
                **{f"{a}_cpus": c["cpus"][a] for a in ("base", "cand")},
                **{f"{a}_rss_med_mib": c["rss_mib"][a] for a in ("base", "cand")},
                **{f"{a}_minflt_med": None for a in ("base", "cand")},
            }
        )
    return {"valid": report["valid"], "verdict": report["verdict"], "cells": cells}

"""This run's figures in the form that the Performance model page reads (docs/scripts/performance_model.py).

The page compares versions in the crate's own build on two files, so it gets those `d` cells. The rest are in
the run's result.md. Page faults weren't recorded: they are None, never zero.
"""

import importlib.util
from pathlib import Path

# (by its path: the page reads 0.1.7's run in the same process, and its module is called `rule` too)
_spec = importlib.util.spec_from_file_location(
    "qual_0_1_8_rule", Path(__file__).resolve().parent / "rule.py"
)
rule = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(rule)

from protocol import check_health as check_record  # noqa: E402
from protocol import check_machine  # noqa: E402, F401

need, score = rule.need, rule.score


def check_health(records):
    """Every reading on its own, and no throttle or governor change since the first."""
    need(len(records) == 1 + len(list(rule.schedule())), "missing telemetry")
    first = records[0]
    for r in records:
        check_record([r], preflight=True)
        need(all(r[k] == first[k] for k in ("throttles", "governors")), "throttled")


def site_report(report, rows):
    cpu = {}
    for file, contract, build, number, arm, workers, _ns, cpu_ns, _rss in rows:
        if number and build == "d":
            cpu.setdefault((file, contract, workers, arm), []).append(cpu_ns)
    cells = {}
    for c in report["cells"]:
        if c["build"] != "d" or c["file"] not in rule.SHARED or c["contract"] == "cold":
            continue
        key = (c["file"], c["contract"], c["workers"])
        cells.setdefault(f"{c['file']}:{c['contract']}", []).append(
            {
                "threads": c["workers"],
                "ratio": c["time"]["cand"],
                "cpu_ratio": rule.ratio(cpu[(*key, "cand")], cpu[(*key, "base")]),
                "rss_ratio": c["rss_ratio"]["cand"],
                "minflt_ratio": None,
                **{f"{a}_gbps": c["gbps"][a] for a in ("base", "cand")},
                **{f"{a}_cpus": c["cpus"][a] for a in ("base", "cand")},
                **{f"{a}_rss_med_mib": c["rss_mib"][a] for a in ("base", "cand")},
                **{f"{a}_minflt_med": None for a in ("base", "cand")},
            }
        )
    return {"valid": report["valid"], "verdict": report["verdict"], "cells": cells}

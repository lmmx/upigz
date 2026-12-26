#!/usr/bin/env python3
"""Paired shuffled A/B statistical analyzer for qualification runs.

Implements the exact statistical conventions from docs/team/PERFORMANCE-POLICY.md
and the Wave 1-3 research programme (pure Python stdlib, zero external deps):
  - Drops warmup round 0.
  - Log-scale geometric mean ratio (candidate / control; < 1.00 = candidate faster).
  - Two-sided 95% Student's t confidence interval on the log scale.
  - A/A noise gate: passes iff 95% CI lies wholly inside [0.95, 1.05].
  - Keeps Track A (fresh call-only & drop-included) and Track B (streaming) strictly separate.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from collections import defaultdict
from pathlib import Path

# Two-sided 95% Student's t critical values (alpha = 0.05) for df = 1..30.
T_95 = {
    1: 12.706205, 2: 4.302653, 3: 3.182446, 4: 2.776445, 5: 2.570582,
    6: 2.446912, 7: 2.364624, 8: 2.306004, 9: 2.262157, 10: 2.228139,
    11: 2.200985, 12: 2.178813, 13: 2.160369, 14: 2.144787, 15: 2.131450,
    16: 2.119905, 17: 2.109816, 18: 2.100922, 19: 2.093024, 20: 2.085963,
    25: 2.059539, 30: 2.042272,
}


def t_crit_95(df: int) -> float:
    if df in T_95:
        return T_95[df]
    if df > 30:
        return 1.959964 + 2.372 / df  # Cornish-Fisher approximation for df > 30
    raise ValueError(f"Unsupported degrees of freedom: {df}")


def geom_mean_ci(ratios: list[float]) -> dict:
    if len(ratios) < 2:
        raise ValueError("Need at least 2 paired rounds for a 95% t-CI")
    if any(r <= 0.0 or not math.isfinite(r) for r in ratios):
        raise ValueError(f"All ratios must be finite and positive; got {ratios}")
    logs = [math.log(r) for r in ratios]
    n = len(logs)
    mean_log = sum(logs) / n
    var = sum((x - mean_log) ** 2 for x in logs) / (n - 1)
    se = math.sqrt(var / n)
    half = t_crit_95(n - 1) * se
    return {
        "n": n,
        "gm": math.exp(mean_log),
        "ci_low": math.exp(mean_log - half),
        "ci_high": math.exp(mean_log + half),
        "min_ratio": min(ratios),
        "max_ratio": max(ratios),
    }


def classify_primary_cell(stats: dict) -> str:
    if stats["ci_high"] < 1.0:
        return "GAIN_BEYOND_NOISE"
    if stats["ci_low"] > 1.0:
        return "LOSS_BEYOND_NOISE"
    return "WITHIN_NOISE"


def classify_secondary_cell(stats: dict) -> str:
    gm = stats["gm"]
    if stats["ci_high"] < 1.0:
        return "GAIN_BEYOND_NOISE"
    if gm <= 1.05:
        return "OK_LE_5PCT"
    if gm <= 1.10:
        return "NEEDS_2X_PRIMARY_GAIN_5_TO_10PCT"
    return "OVER_10PCT_NEEDS_SIGNOFF"


def check_aa_gate(stats: dict, low: float = 0.95, high: float = 1.05) -> bool:
    return stats["ci_low"] >= low and stats["ci_high"] <= high


def load_rows(csv_path: Path) -> list[dict]:
    rows = []
    with csv_path.open("r", newline="") as f:
        for row in csv.DictReader(f):
            rnd = int(row["round"])
            if rnd == 0:
                continue  # Mandatory warmup drop
            rows.append({
                "round": rnd,
                "track": row["track"],
                "corpus": row["corpus"],
                "threads": int(row["threads"]),
                "arm": row["arm"],
                "metric": row.get("metric", "call_ms"),
                "ms": float(row["ms"]),
            })
    return rows


def evaluate(
    rows: list[dict],
    candidate: str,
    control: str,
    aa_a: str | None = None,
    aa_b: str | None = None,
    primary_corpora: set[str] | None = None,
) -> dict:
    primary = primary_corpora or {"wikidata", "wd-race", "wd-256"}
    # Key: (track, corpus, threads, metric) -> {arm: {round: ms}}
    grid: dict[tuple[str, str, int, str], dict[str, dict[int, float]]] = defaultdict(lambda: defaultdict(dict))
    for r in rows:
        grid[(r["track"], r["corpus"], r["threads"], r["metric"])][r["arm"]][r["round"]] = r["ms"]

    aa_results = []
    aa_all_pass = True
    if aa_a and aa_b:
        for key, arms in sorted(grid.items()):
            if aa_a in arms and aa_b in arms:
                common = sorted(set(arms[aa_a]) & set(arms[aa_b]))
                if len(common) >= 2:
                    ratios = [arms[aa_a][rnd] / arms[aa_b][rnd] for rnd in common]
                    st = geom_mean_ci(ratios)
                    passed = check_aa_gate(st)
                    aa_all_pass = aa_all_pass and passed
                    aa_results.append({
                        "track": key[0], "corpus": key[1], "threads": key[2], "metric": key[3],
                        **st, "aa_pass": passed,
                    })

    comparisons = []
    for key, arms in sorted(grid.items()):
        if candidate not in arms or control not in arms:
            continue
        common = sorted(set(arms[candidate]) & set(arms[control]))
        if len(common) < 2:
            continue
        ratios = [arms[candidate][rnd] / arms[control][rnd] for rnd in common]
        st = geom_mean_ci(ratios)
        is_primary = key[1] in primary
        verdict = classify_primary_cell(st) if is_primary else classify_secondary_cell(st)
        comparisons.append({
            "track": key[0],
            "corpus": key[1],
            "threads": key[2],
            "metric": key[3],
            "class": "primary" if is_primary else "secondary",
            "candidate": candidate,
            "control": control,
            **st,
            "verdict": verdict,
        })

    # Overall PERFORMANCE-POLICY.md §2 decision (per track/metric reported separately).
    primary_rows = [c for c in comparisons if c["class"] == "primary"]
    secondary_rows = [c for c in comparisons if c["class"] == "secondary"]
    if not aa_all_pass:
        overall = "INVALID_AA_NOISE_GATE"
    elif any(c["verdict"] == "LOSS_BEYOND_NOISE" for c in primary_rows):
        overall = "VALID_FAIL_PRIMARY_LOSS"
    elif any(c["verdict"] == "OVER_10PCT_NEEDS_SIGNOFF" for c in secondary_rows):
        overall = "HOLD_SECONDARY_OVER_10PCT"
    elif any(c["verdict"] == "GAIN_BEYOND_NOISE" for c in primary_rows):
        overall = "VALID_PASS"
    else:
        overall = "INCONCLUSIVE_NO_PRIMARY_GAIN"

    return {
        "candidate": candidate,
        "control": control,
        "aa_gate_pass": aa_all_pass,
        "aa_results": aa_results,
        "comparisons": comparisons,
        "overall": overall,
    }


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("csv_path", type=Path, help="Input CSV (round,track,corpus,threads,arm,metric,ms)")
    ap.add_argument("--candidate", required=True)
    ap.add_argument("--control", required=True)
    ap.add_argument("--aa-a", default=None)
    ap.add_argument("--aa-b", default=None)
    ap.add_argument("--json-out", type=Path, default=None)
    args = ap.parse_args(argv)

    rows = load_rows(args.csv_path)
    res = evaluate(rows, args.candidate, args.control, args.aa_a, args.aa_b)
    text = json.dumps(res, indent=2)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(text + "\n")
    print(text)
    return 0 if res["overall"] in {"VALID_PASS", "INCONCLUSIVE_NO_PRIMARY_GAIN"} else 2


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Strict paired shuffled A/B statistical analyzer for qualification runs.

Implements the statistical conventions from docs/team/PERFORMANCE-POLICY.md
and the Wave 1-3 research programme (pure Python stdlib, zero external deps):
  - Drops warmup round 0 (`--expected-rounds` counts measured rounds, e.g. 1..=ROUNDS-1).
  - Log-scale geometric mean ratio (candidate / control; < 1.00 = candidate faster).
  - Two-sided 95% Student's t confidence interval on the log scale.
  - A/A noise gate: passes iff every A/A pair is present AND its 95% CI lies wholly inside [0.95, 1.05].
  - Keeps Track A (fresh call-only & drop-included, per alloc_mode) and Track B (streaming)
    strictly separate; hard-refuses mixed tracks, missing cells/rounds/arms, failed/non-exact
    rows, invalid alloc_modes, or madvise_rc != 0 on madv_hugepage.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
from collections import defaultdict
from pathlib import Path

VALID_TRACKS = {"stream", "fresh"}
VALID_ALLOC_MODES = {
    "stream": {"stream_bounded"},
    "fresh": {"calloc_4k", "madv_hugepage", "map_hugetlb"},
}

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


def _parse_bool(val: str | None) -> bool | None:
    if val is None or val == "":
        return None
    s = val.strip().lower()
    if s in {"true", "1", "yes"}:
        return True
    if s in {"false", "0", "no"}:
        return False
    return None


def load_rows(csv_path: Path) -> list[dict]:
    rows = []
    with csv_path.open("r", newline="") as f:
        for row in csv.DictReader(f):
            rnd = int(row["round"])
            if rnd == 0:
                continue  # Mandatory warmup drop
            track = row["track"].strip()
            alloc_mode = row.get("alloc_mode", "").strip()
            if not alloc_mode:
                alloc_mode = "stream_bounded" if track == "stream" else "calloc_4k"
            status_raw = row.get("status", "0")
            status = int(status_raw) if status_raw != "" else 0
            exact = _parse_bool(row.get("exact", "true"))
            madvise_raw = row.get("madvise_rc", "0")
            madvise_rc = int(madvise_raw) if madvise_raw != "" else 0
            rows.append({
                "round": rnd,
                "track": track,
                "corpus": row["corpus"].strip(),
                "threads": int(row["threads"]),
                "arm": row["arm"].strip(),
                "alloc_mode": alloc_mode,
                "metric": row.get("metric", "call_ms").strip(),
                "ms": float(row["ms"]),
                "status": status,
                "exact": exact,
                "madvise_rc": madvise_rc,
            })
    return rows


def evaluate(
    rows: list[dict],
    candidate: str,
    control: str,
    aa_a: str | None = None,
    aa_b: str | None = None,
    primary_corpora: set[str] | None = None,
    expected_track: str | None = None,
    expected_corpora: set[str] | None = None,
    expected_threads: set[int] | None = None,
    expected_rounds: int | None = None,
    expected_arms: set[str] | None = None,
    expected_alloc_modes: set[str] | None = None,
) -> dict:
    primary = primary_corpora or {"wikidata", "wd-race", "wd-256", "wd-64"}
    errors: list[str] = []

    if not rows:
        return {
            "candidate": candidate,
            "control": control,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": ["no measured rows after dropping warmup round 0"],
            "overall": "INVALID_MISSING_CELLS",
        }

    # 1. Track integrity & strict Track A / Track B separation.
    tracks_seen = {r["track"] for r in rows}
    if len(tracks_seen) > 1:
        errors.append(f"mixed tracks in single CSV: {sorted(tracks_seen)}")
        return {
            "candidate": candidate,
            "control": control,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": errors,
            "overall": "INVALID_MIXED_TRACKS",
        }
    track = next(iter(tracks_seen))
    if track not in VALID_TRACKS:
        errors.append(f"unknown track '{track}'")
        return {
            "candidate": candidate,
            "control": control,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": errors,
            "overall": "INVALID_TRACK",
        }
    if expected_track and track != expected_track:
        errors.append(f"expected track '{expected_track}', got '{track}'")
        return {
            "candidate": candidate,
            "control": control,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": errors,
            "overall": "INVALID_TRACK_MISMATCH",
        }

    # 2. Failed process / non-exact row checks.
    bad_rows = [r for r in rows if r.get("status", 0) != 0 or r.get("exact", True) is not True]
    if bad_rows:
        sample = bad_rows[0]
        errors.append(
            f"{len(bad_rows)} failed/non-exact row(s), e.g. corpus={sample['corpus']} "
            f"t={sample['threads']} arm={sample['arm']} status={sample.get('status')} exact={sample.get('exact')}"
        )
        return {
            "candidate": candidate,
            "control": control,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": errors,
            "overall": "INVALID_FAILED_OR_NON_EXACT",
        }

    # 3. Alloc mode & madvise_rc validity checks.
    allowed_alloc = VALID_ALLOC_MODES[track]
    for r in rows:
        am = r.get("alloc_mode", "stream_bounded" if track == "stream" else "calloc_4k")
        if am not in allowed_alloc:
            errors.append(
                f"invalid alloc_mode '{am}' for track '{track}' (allowed: {sorted(allowed_alloc)})"
            )
            return {
                "candidate": candidate,
                "control": control,
                "aa_gate_pass": False,
                "aa_results": [],
                "comparisons": [],
                "errors": errors,
                "overall": "INVALID_ALLOC_MODE",
            }
        if am == "madv_hugepage" and r.get("madvise_rc", 0) != 0:
            errors.append(
                f"madvise_rc={r.get('madvise_rc')} != 0 on madv_hugepage "
                f"(corpus={r['corpus']} t={r['threads']} arm={r['arm']})"
            )
            return {
                "candidate": candidate,
                "control": control,
                "aa_gate_pass": False,
                "aa_results": [],
                "comparisons": [],
                "errors": errors,
                "overall": "INVALID_MADVISE_FAILURE",
            }

    # Key: (track, corpus, threads, alloc_mode, metric) -> {arm: {round: ms}}
    grid: dict[tuple[str, str, int, str, str], dict[str, dict[int, float]]] = defaultdict(
        lambda: defaultdict(dict)
    )
    for r in rows:
        am = r.get("alloc_mode", "stream_bounded" if track == "stream" else "calloc_4k")
        grid[(r["track"], r["corpus"], r["threads"], am, r["metric"])][r["arm"]][r["round"]] = r["ms"]

    # 4. Strict completeness checks (missing cells / rounds / arms / alloc_modes).
    corpora_seen = {r["corpus"] for r in rows}
    threads_seen = {r["threads"] for r in rows}
    arms_seen = {r["arm"] for r in rows}
    alloc_seen = {
        r.get("alloc_mode", "stream_bounded" if track == "stream" else "calloc_4k")
        for r in rows
    }

    if expected_corpora:
        missing_c = sorted(expected_corpora - corpora_seen)
        if missing_c:
            errors.append(f"missing expected corpora: {missing_c}")
    if expected_threads:
        missing_t = sorted(expected_threads - threads_seen)
        if missing_t:
            errors.append(f"missing expected threads: {missing_t}")
    if expected_alloc_modes:
        missing_am = sorted(expected_alloc_modes - alloc_seen)
        if missing_am:
            errors.append(f"missing expected alloc_modes: {missing_am}")
    if expected_arms:
        missing_a = sorted(expected_arms - arms_seen)
        if missing_a:
            errors.append(f"missing expected arms: {missing_a}")

    req_arms = set(expected_arms) if expected_arms else {candidate, control}
    if aa_a and aa_b:
        req_arms.add(aa_a)
        req_arms.add(aa_b)

    exp_c = expected_corpora or corpora_seen
    exp_t = expected_threads or threads_seen
    exp_am = expected_alloc_modes or alloc_seen
    exp_metrics = {"call_ms", "drop_inc_ms"} if track == "fresh" else {"call_ms"}

    for c in sorted(exp_c):
        for t in sorted(exp_t):
            for am in sorted(exp_am):
                for met in sorted(exp_metrics):
                    key = (track, c, t, am, met)
                    if key not in grid:
                        errors.append(f"missing expected cell: {key}")
                        continue
                    arms_in_cell = grid[key]
                    for arm in sorted(req_arms):
                        if arm not in arms_in_cell:
                            errors.append(f"missing arm '{arm}' in cell {key}")
                        elif expected_rounds is not None and len(arms_in_cell[arm]) != expected_rounds:
                            errors.append(
                                f"round count mismatch for arm '{arm}' in {key}: "
                                f"expected {expected_rounds}, got {len(arms_in_cell[arm])}"
                            )

    if errors:
        return {
            "candidate": candidate,
            "control": control,
            "track": track,
            "aa_gate_pass": False,
            "aa_results": [],
            "comparisons": [],
            "errors": errors,
            "overall": "INVALID_MISSING_CELLS",
        }

    # 5. A/A noise gate (mandatory: missing A/A pair when requested -> INVALID!).
    aa_results = []
    aa_all_pass = True
    if aa_a and aa_b:
        for key, arms in sorted(grid.items()):
            if aa_a not in arms or aa_b not in arms:
                aa_all_pass = False
                errors.append(f"missing A/A arm pair ({aa_a}, {aa_b}) in cell {key}")
                continue
            common = sorted(set(arms[aa_a]) & set(arms[aa_b]))
            if len(common) < 2:
                aa_all_pass = False
                errors.append(f"insufficient paired A/A rounds ({len(common)}) in cell {key}")
                continue
            ratios = [arms[aa_a][rnd] / arms[aa_b][rnd] for rnd in common]
            st = geom_mean_ci(ratios)
            passed = check_aa_gate(st)
            aa_all_pass = aa_all_pass and passed
            aa_results.append({
                "track": key[0], "corpus": key[1], "threads": key[2],
                "alloc_mode": key[3], "metric": key[4],
                **st, "aa_pass": passed,
            })

    # 6. Candidate vs control paired comparisons.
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
            "alloc_mode": key[3],
            "metric": key[4],
            "class": "primary" if is_primary else "secondary",
            "candidate": candidate,
            "control": control,
            **st,
            "verdict": verdict,
        })

    # Overall PERFORMANCE-POLICY.md §2 decision.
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
        "track": track,
        "aa_gate_pass": aa_all_pass,
        "aa_results": aa_results,
        "comparisons": comparisons,
        "errors": errors,
        "overall": overall,
    }


def _parse_csv_set(spec: str | None) -> set[str] | None:
    if not spec:
        return None
    s = {p.strip() for p in spec.split(",") if p.strip()}
    return s or None


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("csv_path", type=Path, help="Input CSV (round,track,corpus,chunk_kib,threads,arm,alloc_mode,metric,ms,...)")
    ap.add_argument("--candidate", required=True)
    ap.add_argument("--control", required=True)
    ap.add_argument("--aa-a", default=None)
    ap.add_argument("--aa-b", default=None)
    ap.add_argument("--expected-track", default=None, choices=["stream", "fresh"])
    ap.add_argument("--expected-corpora", default=None, help="Comma-separated required corpus keys")
    ap.add_argument("--expected-threads", default=None, help="Comma-separated required thread counts")
    ap.add_argument("--expected-rounds", type=int, default=None, help="Expected number of measured rounds (after dropping round 0)")
    ap.add_argument("--expected-arms", default=None, help="Comma-separated required arm names")
    ap.add_argument("--expected-alloc-modes", default=None, help="Comma-separated required alloc_mode names")
    ap.add_argument("--json-out", type=Path, default=None)
    args = ap.parse_args(argv)

    exp_threads = None
    if args.expected_threads:
        exp_threads = {int(p.strip()) for p in args.expected_threads.split(",") if p.strip()}

    rows = load_rows(args.csv_path)
    res = evaluate(
        rows,
        args.candidate,
        args.control,
        args.aa_a,
        args.aa_b,
        expected_track=args.expected_track,
        expected_corpora=_parse_csv_set(args.expected_corpora),
        expected_threads=exp_threads,
        expected_rounds=args.expected_rounds,
        expected_arms=_parse_csv_set(args.expected_arms),
        expected_alloc_modes=_parse_csv_set(args.expected_alloc_modes),
    )
    text = json.dumps(res, indent=2)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(text + "\n")
    print(text)
    return 0 if res["overall"] in {"VALID_PASS", "INCONCLUSIVE_NO_PRIMARY_GAIN"} else 2


if __name__ == "__main__":
    raise SystemExit(main())

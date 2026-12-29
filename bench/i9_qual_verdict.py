"""The i9 qualification screen's outcome line, from the harness's two summaries.

  python3 bench/i9_qual_verdict.py summary_track_b.json summary_track_a.json

The rule is docs/journal/2026-12-26-i9-qual-screen-registration.md's. `analyze_qual.py` decides
the A/A gate and each track's verdict; this adds the two conditions of Track B's pass that it
does not compute, and never combines the tracks' figures.
"""

import json
import sys

STOP_THREADS = (4, 10, 20)


def track_b_problems(b):
    """Why Track B does not pass the registered rule (empty: it passes)."""
    problems = [] if b["overall"] == "VALID_PASS" else [b["overall"]]
    primary = [c for c in b["comparisons"] if c["class"] == "primary"]
    if not any(c["verdict"] == "GAIN_BEYOND_NOISE" and c["threads"] in STOP_THREADS for c in primary):
        problems.append("no Wikidata gain beyond noise at 4, 10 or 20 threads")
    for c in b["comparisons"]:
        if c["verdict"] != "NEEDS_2X_PRIMARY_GAIN_5_TO_10PCT":
            continue
        gain = min((1 - p["gm"] for p in primary if p["threads"] == c["threads"]), default=0)
        if gain < 2 * (c["gm"] - 1):
            problems.append(f"{c['corpus']} at {c['threads']} threads loses {c['gm'] - 1:.1%} against a Wikidata gain of {gain:.1%}")
    return problems


def outcome(b, a):
    tracks = f"Track B (streaming) {b['overall']}; Track A (fresh) {a['overall']}"
    if not (b["aa_gate_pass"] and a["aa_gate_pass"]):
        return f"INVALID: {tracks}"
    problems = track_b_problems(b)
    rule = "FAIL (" + "; ".join(problems) + ")" if problems else "PASS"
    return f"VALID: Track B's registered rule: {rule}. {tracks}"


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    print(outcome(*(json.load(open(p)) for p in sys.argv[1:])))

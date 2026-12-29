"""Paired search/overlap contrasts within one uninstrumented local executable per layout."""

import csv
import json
import statistics as st
import sys
from pathlib import Path

from analyze import analyze, paired

# All four variants retain the false finish and R1 recovery.
# "step": R1, "join": R3, "prev": R6, "cand": R7.
COMPARISONS = {
    "overlap_standard": ("join", "step"),
    "overlap_screen": ("prev", "cand"),
    "screen_after_search": ("cand", "step"),
    "screen_overlap": ("prev", "join"),
    "R3_to_qualified": ("join", "ctrl"),
    "R6_to_qualified": ("prev", "ctrl"),
    "R7_to_qualified": ("cand", "ctrl"),
    "R6_to_base": ("prev", "base"),
    "R7_to_base": ("cand", "base"),
    "copy": ("cand", "same"),
}


def prices(out):
    m = json.loads((out / "inputs.json").read_text())
    rows = list(csv.DictReader((out / "samples.csv").open()))
    data = {}
    for k, t in m["cells"]:
        key = f"{k}/{t}"
        records = {
            (r["layout"], int(r["pair"]), int(r["reverse"]), r["arm"]): r
            for r in rows
            if r["file"] == k and int(r["threads"]) == t
        }
        data[key] = {}
        for metric in ("api_ms", "incl"):

            def value(*idx):
                r = records[idx]
                return float(r["api_ms"]) + (float(r["drop_ms"]) if metric == "incl" else 0.0)

            result = data[key][metric] = {}
            for name, (x, y) in COMPARISONS.items():
                contrasts = result[name] = {}
                for layouts in ("D", "J", "DJ"):
                    units = [
                        st.geometric_mean(
                            value(l, p, r, x) / value(l, p, r, y) for r in (0, 1) for l in layouts
                        )
                        for p in range(m["pairs"])
                    ]
                    contrasts[layouts] = paired(units)
            if metric == "api_ms":
                print(key, *[f"{r['DJ'][0]:.4f}" for r in result.values()])
    return data


if __name__ == "__main__":
    out = Path(sys.argv[1])
    if analyze(out) != json.loads((out / "summary.json").read_text()):
        raise ValueError("different primary summary")
    print("API", *COMPARISONS)
    result = prices(out)
    (out / "interaction.json").write_text(json.dumps(result, indent=1) + "\n")

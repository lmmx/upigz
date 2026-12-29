"""Verify the local schedule and summarize mirrored price pairs. Not the i9 scorer."""

import csv
import json
import math
import statistics as st
import sys
from collections import defaultdict
from pathlib import Path

import extra
import lab
from measure import schedule

sys.path.insert(0, str(lab.HERE.parent / "physical"))
import score  # noqa: E402


def paired(values):
    # Each unit is a forward + reverse order, averaged across the two
    # layouts. Exploratory t intervals, with no adjustment for selection.
    logs = [math.log(x) for x in values]
    mid = st.mean(logs)
    half = score.t_at(len(logs) - 1) * st.stdev(logs) / math.sqrt(len(logs))
    return [round(math.exp(x), 5) for x in (mid, mid - half, mid + half)]


def analyze(out):
    m = json.loads((out / "inputs.json").read_text())
    if "extra_inputs" in m:
        extra.include(m["extra_inputs"])
    cells = m["cells"]
    arms = m["arms"]
    pairs = m["pairs"]
    if m["builds"]["D"] == m["builds"]["J"]:
        raise ValueError("identical layouts")
    expected = [(c, l, a) for c in cells for l in lab.FLAGS for a in arms]
    rows = [json.loads(s) for s in (out / "preflight.jsonl").read_text().splitlines()]
    for (c, l, a), r in zip(expected, rows, strict=True):
        if (r["cell"], r["layout"], r["arm"]) != (c, l, a) or r["sha256"] != lab.PLAN["corpora"][
            c[0]
        ]["raw_sha256"]:
            raise ValueError("incomplete or incorrect preflight")
        pin = lab.PLAN["corpora"][c[0]]
        if (r["hash"], r["out_bytes"], r["path"]) != (
            pin["hash"],
            pin["raw_bytes"],
            "w3_m3a_lin_composed" if a == "ctrl" else "m3a_repaired",
        ):
            raise ValueError("wrong path or data")
        if a != "ctrl" and not lab.route_ok(c[0], r):
            raise ValueError("unexpected candidate path")
    for c in cells:
        route = {
            (r["chunks_kept"], r["stretches"], r["fp_recoveries"])
            for r in rows
            if r["cell"] == c and r["arm"] != "ctrl"
        }
        if len(route) != 1:
            raise ValueError(("changed route", c, route))
    records = defaultdict(dict)
    with (out / "samples.csv").open() as f:
        expected = schedule(cells, pairs, arms, m["seed"])
        for spec, row in zip(expected, csv.DictReader(f), strict=True):
            file, t, l, p, rev, pos, a = spec
            if list(row.values())[:7] != list(map(str, spec)):
                raise ValueError("broken schedule")
            pin = lab.PLAN["corpora"][file]
            if row["hash"] != pin["hash"] or int(row["bytes"]) != pin["raw_bytes"]:
                raise ValueError("wrong output")
            x = {k: float(row[k]) for k in ("api_ms", "drop_ms", "rss_kib", "faults")}
            if any(not math.isfinite(v) or v <= 0 for v in x.values()):
                raise ValueError("invalid reading")
            x["incl"] = x["api_ms"] + x["drop_ms"]
            records[file, t][l, p, rev, a] = x
    print("file T comparison   API [95%]    with drop [95%]  D  J   A/A [95%]  peak")
    result = {}
    for (file, t), by in records.items():
        samples = {}
        for a in arms:
            samples[a] = {}
            for k in ("api_ms", "incl", "drop_ms", "rss_kib", "faults"):
                vs = [v[k] for r, v in by.items() if r[-1] == a]
                samples[a][k] = [
                    round(x, 4) for x in (st.median(vs), score.quantile(vs, 0.95), max(vs))
                ]
        cell = result[f"{file}/{t}"] = {"stats": samples, "ratios": {}}
        for a in ["same"] + [x for x in arms if x not in ["same", "cand"]]:

            def units(k, layouts="DJ"):
                return [
                    st.geometric_mean(
                        by[l, p, r, "cand"][k] / by[l, p, r, a][k] for l in layouts for r in (0, 1)
                    )
                    for p in range(pairs)
                ]

            comp = cell["ratios"][a] = {
                k: {l: paired(units(k, l)) for l in ("D", "J", "DJ")} for k in ("api_ms", "incl")
            }
            comp["rss"] = samples["cand"]["rss_kib"][0] / samples[a]["rss_kib"][0]
            if a != "same":
                print(
                    file,
                    t,
                    "cand/" + a,
                    *[comp[k]["DJ"] for k in ("api_ms", "incl")],
                    comp["api_ms"]["D"][0],
                    comp["api_ms"]["J"][0],
                    cell["ratios"]["same"]["api_ms"]["DJ"],
                    round(comp["rss"], 3),
                )
    return result


if __name__ == "__main__":
    out = Path(sys.argv[1])
    result = analyze(out)
    (out / "summary.json").write_text(json.dumps(result, indent=1, sort_keys=True) + "\n")

"""Replay the checkpoint and optionally export contract-specific cells."""
import argparse
import json
import subprocess
from collections import defaultdict
from pathlib import Path
from statistics import geometric_mean

import archives
from forecast import comparisons, freeze, sha
from inputs import HERE, TEST, TRAIN
from score import groups, interval, load, need, report

SUPPLEMENT = "b4eeab8dd91c967bbac60a6a439774f5166d4b55"


def read_json(name):
    return json.loads((HERE / name).read_text())


def supplement():
    f = read_json("archives.json")
    need(sha("archives.json") == "f3e9031935697f6d414a74fe4f5764087e7147ebea322042d077afb28fc5b24b",
         "supplement changed")
    need(archives.extend(f["inputs"]) == f, "parameters changed")
    stamp = int(subprocess.check_output(["git", "show", "-s", "--format=%ct", SUPPLEMENT], cwd=HERE))
    by_key = defaultdict(list)
    with (HERE / "archives.jsonl").open() as stream:
        header = json.loads(next(stream))
        need(header["forecast"] == sha("archives.json") and header["meta"] == load()["vm"]
             and header["start_ns"] > (stamp + 1)*10**9, "archive scope or chronology")
        for i, k in archives.sequence():
            block, token, ns = json.loads(next(stream))
            need(block == i and token == archives.key(k) and type(ns) == int and ns > 0,
                 "archive sample")
            by_key[token].append(ns / 1e6)
        need(not stream.read(), "extra samples")
    obs = {k: [geometric_mean(v[i:i+2]) for i in range(0, 10, 2)] for k, v in by_key.items()}
    rows = [dict(key=k, observed=interval(v), predicted=f["vm_ms"][k],
                 factor=f["bands"][k.split("/")[2]]) for k, v in obs.items()]
    pairs = []
    for kind, a, b in comparisons(archives.NAMES):
        if a in obs and b in obs:
            pairs.append(dict(key=a, base=b, contrast=kind,
                              observed=interval([x/y for x, y in zip(obs[a], obs[b])]),
                              predicted=[x/y for x, y in zip(f["vm_ms"][a], f["vm_ms"][b])]))
    return dict(freeze=SUPPLEMENT, receipt=sha("archives.jsonl"), absolute=groups(rows),
                ratios=groups(pairs, True), rows=rows, contrasts=pairs)


def export(dest, f, primary, extra):
    """Project the frozen inputs into the existing readout's cells/v1 shape.

    These are derived files. The dated evidence remains the two original freezes.
    Never use a new export's Git date to claim an earlier validation.
    """
    dest.mkdir()
    forecasts, measured = defaultdict(list), defaultdict(list)
    for machine, scope, table, results in (
        ("vm", "primary", f["vm_ms"], primary["prospective_vm"]),
        ("vm", "archives", read_json("archives.json")["vm_ms"], extra),
        ("i9", "scenario", f["i9_scenario_ms"], None),
        ("i9", "archives", read_json("archives.json")["i9_scenario_ms"], None),
    ):
        obs = {r["key"]: r["observed"] for r in results["rows"]} if results else {}
        for k, pred in table.items():
            name, build, contract, workers = k.split("/")
            if name in TRAIN:
                continue
            stem = "-".join((machine, scope, build, contract))
            cell = dict(workload=name, threads=int(workers))
            forecasts[stem].append(cell | dict(
                split="heldout" if name in TEST + archives.NAMES else "historical",
                predicted=pred[0] if isinstance(pred, list) else pred))
            if obs:
                center, lo, hi = obs[k]
                measured[stem].append(cell | dict(measured=center, ci95=[lo, hi]))
    for stem, cells in forecasts.items():
        raw = dict(schema="upigz-forecast-cells/v1", quantity="ms", cells=cells)
        (dest / (stem + "-forecast.json")).write_text(json.dumps(raw, indent=2) + "\n")
    for stem, cells in measured.items():
        raw = dict(schema="upigz-observed-cells/v1", machine=f["vm"]["cpu"], cells=cells)
        (dest / (stem + "-observed.json")).write_text(json.dumps(raw, indent=2) + "\n")


def replay(full=False):
    f = load()
    primary, extra = report(f), supplement()
    need(primary == read_json("report.json"), "primary replay differs")
    need(extra == read_json("transfer.json"), "archive replay differs")
    if full:
        need(freeze() == f, "calibration or deletion bands differ")
        for script in ("audit", "history", "exposure"):
            output = subprocess.check_output(["python3", script + ".py"], cwd=HERE)
            need(json.loads(output) == read_json(script + ".json"), script + " differs")
    return f, primary, extra


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--export", type=Path)
    args = parser.parse_args()
    f, primary, extra = replay(args.full)
    if args.export:
        export(args.export, f, primary, extra)
    for label, study in (("primary", primary["prospective_vm"]), ("supplement", extra)):
        print(label, json.dumps(study["absolute"]["all"], indent=2))
        print("ratios", study["ratios"]["all"]["work"])

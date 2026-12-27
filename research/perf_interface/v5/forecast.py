"""Recompute CFAR v5 predictions. No receipt path or empirical wall label is accepted."""
from __future__ import annotations

from collections import Counter
from pathlib import Path

from i9_calibration.grid import FROZEN, plan as scoring_plan

from .engine import Context
from .inputs import manifest, read, write
from .observe import compact, need
from .uncertainty import ABSTAIN, contrast, interval, metadata, scenarios
from .workload import build


def precision(value):
    """Keep portable evidence files. Do not round when constructing decisions."""
    if isinstance(value, dict):
        return {str(k): precision(x) for k, x in value.items()}
    if isinstance(value, (list, tuple)):
        return [precision(x) for x in value]
    if isinstance(value, float):
        return float(format(value, ".11g"))
    return value


def lines(dest: Path, records):
    with dest.open("x") as f:
        for r in records:
            print(compact(precision(r)), file=f)


def cp11(grid, cells, pairs):
    """Export a v5 price for every CP11 label. Copy only identities, never old prices or verdicts."""
    prior = read(FROZEN["v4"])
    aliases = grid.aliases["v4"]
    keys = ("cell", "label", "corpus", "raw_bytes", "chunk_kib", "impl", "arm", "family",
            "mode", "threads", "boundary")
    result = []
    for entry in prior["cells"]:
        label = entry["cell"]
        p = cells[aliases[label]]
        raw = entry["raw_bytes"]
        row = {k: entry[k] for k in keys}
        row.update(gbs_low=raw/p["high"], gbs_central=raw/p["central"], gbs_high=raw/p["low"],
                   actual_resolved_path=p["path"])
        result.append(row)
    decisions = {q["id"]: q for q in pairs}
    contrasts = []
    for item in prior["contrasts"]:
        d = decisions["v4/"+item["id"]]
        need((d["a"], d["b"]) == (aliases[item["cell_a"]], aliases[item["cell_b"]]), "alias error")
        pair = {k: item[k] for k in ("id", "group", "corpus", "boundary", "cell_a", "cell_b")}
        pair.update(verdict=d["verdict"], ratio_low=d["low"], ratio_central=d["central"], ratio_high=d["high"])
        contrasts.append(pair)
    out = {"schema": "upigz-i9-cal-frozen-predictions-v5", "n_cells": len(result),
           "n_contrasts": len(contrasts), "cells": result, "contrasts": contrasts,
           "refit_on_832366c2": False, "refit_on_269128ff": False}
    need(scoring_plan(out) == scoring_plan(prior), "CP11 process grid changed")
    return out


def predict(out: Path, grid, arch, hot, transfer, observations, transfer_folds):
    """All scenarios rerun the event loop. Price perturbations can change dispatch order."""
    name = arch["arch"]
    out.mkdir()
    inputs = manifest()
    scenarios_all, groups = scenarios(hot, transfer, name, any(c.thp for c in grid.cells))
    contexts = [Context(arch, transfer_folds.get(s.fold, transfer), s) for s in scenarios_all]
    info = metadata(scenarios_all, groups)
    write(out/"scenarios.json", precision(info))
    rows, explanations = {}, []
    calls = sorted({c.call for c in grid.cells})
    done = ""
    for cell in calls:
        meta = inputs[cell.corpus]
        if cell.corpus != done:
            print("predict", name, cell.corpus, flush=True)
            done = cell.corpus
        obs = observations[cell.geometry(meta["gz_bytes"])]
        plans = {}
        calls_ns, releases_ns = [], []
        for j, ctx in enumerate(contexts):
            s = ctx.s
            key = s.fold, s.spill, s.speculate
            if key not in plans:
                book = hot["leave_one_out"][s.fold] if s.fold else hot["cycles"]
                plans[key] = build(cell, obs, book, ctx)
            graph = plans[key]
            r = ctx.run(graph, explain=j == 0)
            if not j:
                explanations.append(dict(key=cell.key, path=graph.route, input=graph.metadata, **r))
            calls_ns.append(r["wall_ns"])
            releases_ns.append(r["wall_ns"]+r["release_ns"])
        arms = [cell]
        if cell.fresh:
            arms.append(cell.at(cell.boundary.replace("_call", "_drop")))
            need(all(a < b for j, (a, b) in enumerate(zip(calls_ns, releases_ns))
                     if j not in groups["diagnostic"]), "release boundary error")
        for c in arms:
            if c in grid.cells:
                values = releases_ns if c.drop else calls_ns
                rows[c.key] = {"key": c.key, "path": c.path(meta["gz_bytes"]), "raw_bytes": meta["raw_bytes"],
                               "scenario_ns": values, **interval(values, groups)}
    need(set(rows) == {c.key for c in grid.cells}, "missing predictions")
    pairs = []
    for q in grid.pairs:
        pair = contrast(*(rows[q[x]]["scenario_ns"] for x in ("a", "b")), groups)
        pairs.append({**q, **pair})
    lines(out/"walls.jsonl", (rows[k] for k in sorted(rows)))
    lines(out/"pairs.jsonl", pairs)
    lines(out/"paths.jsonl", explanations)
    summary = grid.summary()
    summary["directions"] = dict(Counter(q["verdict"] for q in pairs))
    summary["by_group_called"] = dict(Counter(q["group"] for q in pairs if q["verdict"] != ABSTAIN))
    summary["n_scenarios"] = len(scenarios_all)
    summary["n_diagnostics"] = len(groups["diagnostic"])
    summary["layouts"] = ["default", "jcc32"]
    write(out/"summary.json", summary)
    if name == "i9":
        write(out/"legacy_labels.json", grid.aliases)
        write(out/"cp11.json", precision(cp11(grid, rows, pairs)))
    return summary

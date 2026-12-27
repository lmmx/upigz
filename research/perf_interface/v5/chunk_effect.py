"""Compare the two W6 chunk sizes without refitting or modifying the sealed simulator."""
from __future__ import annotations

import argparse
import gzip
import tempfile
from collections import defaultdict
from pathlib import Path
from statistics import median

import numpy as np

from . import chunk_probe as cp
from .audit import columns
from .design import STREAM, VM_TIMED, W6, Cell
from .engine import Context
from .frozen import DEFAULT, Panel, records
from .geometry import features
from .inputs import EVIDENCE, PIN, ROOT, manifest, read, sha
from .metrics import DRAWS, ci, generator
from .observe import compact, need
from .validate_vm import W6_SHA, valid_result

REPORT_SHA = "557c9ba4c32aff14bdb50d294fbec1da9e7860aa17a015e62809262f15a694bc"
PARTS = ("api_us", "finder_us", "c0_us", "rest_us", "remainder_us")


class Watch(Context):
    """Keep references to the actual jobs. Do not alter dispatch, rates or timing."""
    def summary(self, phase, jobs, totals):
        super().summary(phase, jobs, totals)
        if phase.name == "epoch":
            self.jobs = jobs


def forecast(panel, *, schedule=False):
    from .workload import build

    vm = read(DEFAULT/"machines.json")["vm"]
    services = read(DEFAULT/"services.json")["cycles"]
    transfer = read(DEFAULT/"transfer.json")
    obs = features()
    for name in cp.ORIGINAL:
        for kib in cp.SIZES:
            c = Cell(name, W6, 4, kib, STREAM)
            ctx = Watch(vm, transfer)
            plan = build(c, obs[name, "w6", kib*1024], services, ctx)
            result = ctx.run(plan, explain=True)
            original = panel.cells[c.key]["central"]
            need(abs(result["wall_ns"]-original) < .05, "forecast changed on replay")
            publication, = [j for j in ctx.jobs if j.work.label == "plan_fence"]
            first, = [j for j in ctx.jobs if j.work.label == "first_chunk"]
            need(first.start == publication.finish and result["phase"].keys() == {"member_scan", "epoch"},
                 "W6 phase sequence changed")
            finder = result["phase"]["member_scan"]+publication.finish
            c0 = first.finish-first.start
            rest = result["wall_ns"]-finder-c0
            need(min(finder, c0, rest) > 0, "empty forecast phase")
            if schedule:
                # These are summed worker times. Only the last two columns are on the limiting path.
                def elapsed(label):
                    return sum(j.finish-j.start for j in ctx.jobs if j.work.label == label)/1000
                yield dict(name=name, kib=kib, window_work_us=elapsed("window"),
                           crc_work_us=elapsed("ordered_crc"), window_path_us=result["stages"].get("window", 0)/1000,
                           crc_path_us=result["stages"].get("ordered_crc", 0)/1000)
                continue
            yield dict(name=name, kib=kib, api_us=result["wall_ns"]/1000, finder_us=finder/1000,
                       c0_us=c0/1000, rest_us=rest/1000, remainder_us=0.)


def valid_phase(name, kib, row, exact):
    need(all(type(v) is int and v >= 0 for v in row), "invalid phase counter")
    p = dict(zip(cp.FIELDS, row, strict=True))
    n = p["chunks_kept"]
    need(n == exact["chunks_kept"] and p["fp_recoveries"] == exact["fp_recoveries"]
         and p["members"] == p["direct_c0_chunks"] == exact["direct_c0"] == 1
         and p["spawned_workers_max"] == 3 and p["prefix_bytes"]+p["tail_bytes"] == exact["out_bytes"],
         "pipeline or output changed")
    kind = name.split("-")[0]
    if kind in ("immediate", "delayed", "tokens"):
        prefix = {"immediate": 0, "delayed": 2*65526, "tokens": (kib//64)*65526}[kind]
        need(n == 6144//kib and p["prefix_bytes"] == prefix*(n-1)
             and p["extinct_by_stored"] == (0 if kind == "tokens" else n-1), "stored trigger changed")
    return p


def validate(directory, panel):
    meta = read(directory/"run.json")
    files = ("run.json", "exact.jsonl", "samples.jsonl")
    need(read(directory/"completion.json") == {k: sha((directory/k).read_bytes()) for k in files},
         "chunk receipt changed")
    need(meta["host"] == read(EVIDENCE/"calibration/calibration.json")["host"] and meta["seal"] == panel.seal
         and meta["script_sha256"] == sha(Path(cp.__file__).read_bytes()) and meta["seed"] == cp.ORDER
         and meta["blocks"] == cp.BLOCKS and meta["fields"] == list(cp.FIELDS)
         and meta["schedule_sha256"] == sha(compact(list(cp.schedule())).encode()), "wrong chunk study")
    base, report = meta["reference"], meta["report"]
    need(base == read(ROOT/"v5/reference_builds.json")["w6"] and report["pin"] == PIN
         and report["reference_sha256"] == W6_SHA and report["source_sha256"] == REPORT_SHA
         and report["rustc"] == base["rustc"] and all(report["binaries"][k]["flags"] == v["flags"]
         for k, v in base["binaries"].items()), "wrong chunk builds")
    inputs = meta["inputs"]
    known = manifest()
    need(set(inputs) == set(cp.LABELS) and all(all(known[k][f] == v for f, v in inputs[k].items())
                                               for k in cp.ORIGINAL), "changed original input")
    for name, data in cp.controls():
        x, raw = inputs[name], gzip.decompress(data)
        need(x["gz_bytes"] == len(data) and x["raw_bytes"] == len(raw) and x["gz_sha256"] == sha(data)
             and x["raw_sha256"] == sha(raw), "changed stored control")
    exact, hashes = {}, {}
    for key, row in zip(cp.CELLS, records(directory/"exact.jsonl"), strict=True):
        name, _, kib, _ = key
        r = row["result"]
        x = inputs[name]
        need(list(key) == row["cell"] and r["sha256"] == x["raw_sha256"] and r["out_bytes"] == x["raw_bytes"]
             and hashes.setdefault(r["sha256"], r["hash"]) == r["hash"] and r["path"] == "HighThread"
             and r["direct_c0"] == 1 and exact.setdefault((name, kib), r) == r, "wrong exact check")
        if name in cp.ORIGINAL:
            path = panel.explanations[Cell(name, W6, 4, kib, STREAM).key]["input"]
            need(r["chunks_kept"] == path["surviving"] and r["fp_recoveries"] == path["rejected"],
                 "wrong original geometry")
        else:
            need(r["chunks_kept"] == 6144//kib and not r["fp_recoveries"], "wrong control geometry")
    values = defaultdict(list)
    for task, row in zip(cp.schedule(), records(directory/"samples.jsonl"), strict=True):
        need(all(task[k] == row[k] for k in task) and row["throttled_us"] >= 0, "wrong chunk run order")
        k = name, layout, kib, binary = tuple(task[f] for f in ("name", "layout", "kib", "binary"))
        r = row["result"]
        valid_result(r, Cell(name, W6, 4, kib, STREAM).key, exact[name, kib])
        need(("phases" in r) == (binary == "report"), "wrong reporting treatment")
        for api, data in zip(r["api_ms"], r.get("phases", [None]*VM_TIMED), strict=True):
            item = dict(api_us=round(api*1000, 2))
            if binary == "report":
                item.update(valid_phase(name, kib, data, exact[name, kib]))
                item["rest_us"] = round(item["api_us"]-item["finder_us"]-item["c0_us"], 2)
                need(item["rest_us"] >= 0, "overlapping clocks")
            values[k].append(item)
    need(values.keys() == set(cp.CELLS) and all(len(x) == cp.BLOCKS*VM_TIMED for x in values.values()),
         "incomplete chunk controls")
    return values


def draws(values, indices):
    """One observation per point estimate, then matched cluster resamples."""
    a = np.asarray(values).reshape(cp.BLOCKS//2, 2*VM_TIMED)
    return np.r_[np.median(a), np.median(a[indices].reshape(len(indices), -1), axis=1)]


def estimate(key, v):
    lo, hi = ci(v[1:])
    return {key: float(v[0]), key+"_lo": lo, key+"_hi": hi}


def summarize(values):
    b = cp.BLOCKS//2
    idx = generator("w6/chunk-controls").integers(b, size=(DRAWS, b))
    wall, changes, comparisons, ratios = [], [], [], {}
    for name in cp.LABELS:
        for layout in cp.LAYOUTS:
            by = {}
            for kib in cp.SIZES:
                row = dict(name=name, layout=layout, kib=kib)
                for binary in cp.BUILDS:
                    runs = values[name, layout, kib, binary]
                    if binary == "reference":
                        v = draws([x["api_us"] for x in runs], idx)
                        by[kib, "reference_us"] = v
                        row.update(estimate("reference_us", v))
                        continue
                    for field in PARTS[:-1]:
                        v = draws([x[field] for x in runs], idx)
                        row.update(estimate(field, v))
                        by[kib, field] = v
                    residue = by[kib, "api_us"]-sum(by[kib, k] for k in PARTS[1:-1])
                    by[kib, "remainder_us"] = residue
                    row.update(estimate("remainder_us", residue))
                    row.update(estimate("report_over_reference", by[kib, "api_us"]/by[kib, "reference_us"]))
                    for field in cp.FIELDS[2:]:
                        row[field] = median(x[field] for x in runs)
                wall.append(row)
            ref = by[1024, "reference_us"]/by[256, "reference_us"]
            r = by[1024, "api_us"]/by[256, "api_us"]
            ratios[name, layout] = ref, r
            row = dict(name=name, layout=layout, **estimate("reference", ref), **estimate("report", r),
                       **estimate("report_over_reference", r/ref))
            for key in ("reference_us", *PARTS):
                row.update(estimate(key, by[256, key]-by[1024, key]))
            changes.append(row)
    for seed in cp.SEEDS:
        for layout in cp.LAYOUTS:
            for a, b in (("delayed", "immediate"), ("tokens", "immediate"), ("tokens", "delayed")):
                row = dict(seed=seed, layout=layout, a=a, b=b)
                for j, label in enumerate(cp.BUILDS):
                    row.update(estimate(label, ratios[f"{a}-{seed}", layout][j]/ratios[f"{b}-{seed}", layout][j]))
                comparisons.append(row)
    return wall, changes, comparisons


def export(directory, output):
    panel = Panel("vm")
    baseline = list(forecast(panel))
    data = validate(directory, panel)
    rows = summarize(data)
    output.mkdir(parents=True)
    for name, table in zip(("forecast", "walls", "changes", "encodings"), (baseline, *rows), strict=True):
        columns(output/(name+".tsv"), table)
    print(len(data), "W6 chunk cells,", sum(map(len, data.values())), "calls verified", flush=True)


def check(directory):
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)/"results"
        export(directory, root)
        actual = {p.name: p.read_bytes() for p in root.iterdir()}
        saved = {p.name: p.read_bytes() for p in (directory/"results").iterdir()}
        need(saved == actual, "chunk diagnostic tables differ")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", nargs="?", type=Path)
    options = parser.parse_args()
    if options.output is None:
        check(options.input)
    else:
        export(options.input, options.output)

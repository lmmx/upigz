"""Verify disjoint critical sections and measure the observer against both controls."""
from __future__ import annotations

import argparse
import csv
import tempfile
from collections import defaultdict
from pathlib import Path
from statistics import median

from . import sections as study
from .audit import columns
from .chunk_effect import draws, estimate, forecast, valid_phase
from .chunk_probe import BLOCKS, FIELDS, LAYOUTS, SIZES, STREAM, VM_TIMED, W6, Cell
from .frozen import Panel, records, verify
from .inputs import EVIDENCE, PIN, read, sha
from .metrics import DRAWS, generator
from .observe import compact, need
from .validate_vm import valid_result

PIPELINE = "ba25ddf509faabd7dc04c26aa4887955508b96722112ecfc9d288c628c33789d"
DRIVER = "6f7ed7b45d0fd0e948ed25dedefd460b075b283b7513a3dd62969aa1ce1dc196"


def section(row, name, kib, mode, api, exact):
    """Check a reported call and retain only elapsed-time components and counts."""
    p = valid_phase(name, kib, row[:len(FIELDS)], exact)
    fields = dict(zip(study.FIELDS, row[len(FIELDS):], strict=True))
    need(all(type(v) is int and v >= 0 for v in fields.values()), "invalid section data")
    span = fields.pop("span_ns") / 1000
    need(0 < span <= api-p["finder_us"]-p["c0_us"]+.1, "bad scope duration")
    if mode == "off":
        need(not any(fields.values()), "unexpected probe activity")
        return dict(api=api, span=span)
    need(mode == "on" and fields["commits"] == p["chunks_kept"]-1
         and fields["late_commits"] <= fields["commits"]
         and 0 < fields["late_visits"] <= fields["visits"], "section counts")
    held, drain, progress, wait = (fields[k+"_ns"]/1000 for k in ("held", "drain", "progress", "wait_sum"))
    need(0 <= progress <= drain <= held <= span, "overlapping sections")
    return dict(api=api, span=span, held=held, drain=drain, progress=progress,
                other_held=held-drain, outside=span-held, wait_sum=wait, share=held/span,
                visits=fields["late_visits"], commits=fields["late_commits"])


def validate(directory):
    files = ("run.json", "samples.jsonl", "exact.jsonl")
    need(read(directory/"completion.json") == {k: sha((directory/k).read_bytes()) for k in files},
         "changed section study")
    meta, prior = read(directory/"run.json"), EVIDENCE/"chunks"
    prev = read(prior/"run.json")
    trace = meta["trace"]
    need(meta["host"] == prev["host"] and meta["reference"] == prev["reference"] and meta["seal"] == verify()
         and meta["previous"] == {k: sha((prior/k).read_bytes()) for k in files}
         and meta["script_sha256"] == sha(Path(study.__file__).read_bytes())
         and meta["probe_sha256"] == sha(study.SOURCE.read_bytes())
         and meta["blocks"] == BLOCKS and meta["seed"] == study.SEED and meta["fields"] == list(study.FIELDS)
         and meta["schedule_sha256"] == sha(compact(list(study.schedule())).encode()), "wrong section study")
    need(trace["module_sha256"] == PIPELINE and trace["driver_sha256"] == DRIVER and trace["pin"] == PIN
         and trace["rustc"] == meta["reference"]["rustc"] and all(trace["binaries"][k]["flags"] == v["flags"]
         for k, v in meta["reference"]["binaries"].items()), "wrong section source or build")
    exact = {tuple(r["cell"][:3]): r["result"] for r in records(prior/"exact.jsonl")}
    for key, row in zip(study.CELLS, records(directory/"exact.jsonl"), strict=True):
        need(list(key) == row["cell"] and row["result"] == exact[key[:3]], "section exactness mismatch")
    values = defaultdict(list)
    for task, row in zip(study.schedule(), records(directory/"samples.jsonl"), strict=True):
        need(all(task[k] == row[k] for k in task) and row["throttled_us"] >= 0, "unordered section records")
        key = name, layout, kib, mode = tuple(task[k] for k in ("name", "layout", "kib", "mode"))
        r = row["result"]
        valid_result(r, Cell(name, W6, 4, kib, STREAM).key, exact[key[:3]])
        need(("phases" not in r) == (mode == "reference"), "wrong section mode")
        for api, data in zip(r["api_ms"], r.get("phases", [None]*VM_TIMED), strict=True):
            wall = round(api*1000, 2)
            item = (dict(api=wall) if mode == "reference" else
                    section(data, name, kib, mode, wall, exact[key[:3]]))
            values[key].append(item)
    need(values.keys() == set(study.CELLS) and all(len(x) == BLOCKS*VM_TIMED for x in values.values()),
         "incomplete section study")
    return values


def summarize(data):
    clusters = BLOCKS//2
    idx = generator("w6/sections").integers(clusters, size=(DRAWS, clusters))
    walls, changes = [], []
    for name in study.NAMES:
        for layout in LAYOUTS:
            values = {}
            for kib in SIZES:
                r = dict(name=name, layout=layout, kib=kib)
                for mode in study.BUILDS:
                    calls = data[name, layout, kib, mode]
                    for field in calls[0]:
                        key = mode+"_"+field if field in ("api", "span") else field
                        samples = [x[field] for x in calls]
                        if key in ("visits", "commits", "share", "wait_sum"):
                            r[key] = median(samples)
                        else:
                            v = values[kib, key] = draws(samples, idx)
                            r.update(estimate(key, v))
                for a, b in (("on", "off"), ("off", "reference"), ("on", "reference")):
                    r.update(estimate(a+"_over_"+b, values[kib, a+"_api"]/values[kib, b+"_api"]))
                walls.append(r)
            r = dict(name=name, layout=layout)
            delta = {}
            for kib, key in values:
                if kib == 256:
                    delta[key] = values[256, key]-values[1024, key]
                    r.update(estimate(key, delta[key]))
            r.update(estimate("remainder", delta["on_span"]-delta["held"]-delta["outside"]))
            ratios = {mode: values[1024, mode+"_api"]/values[256, mode+"_api"] for mode in study.BUILDS}
            for mode, v in ratios.items():
                r.update(estimate(mode, v))
            for a, b in (("on", "off"), ("off", "reference"), ("on", "reference")):
                r.update(estimate(a+"_over_"+b, ratios[a]/ratios[b]))
            r.update(estimate("added_span", delta["on_span"]-delta["off_span"]))
            changes.append(r)
    return walls, changes


def chart(changes, path):
    """Show two separate experiments on one common scale, always smaller minus larger."""
    from .figures import BLUE, FAINT, GREEN, INK, LINE, MUTED, PURPLE, RED, Plot

    def original(name, index):
        with (EVIDENCE/"chunks/results"/(name+".tsv")).open() as f:
            pairs = {r[index]: r for r in csv.DictReader(f, delimiter="\t") if r["name"] == "test5-noise"}
        need(len(pairs) == 2, "wrong chunk plot rows")
        return pairs

    old, pred = original("changes", "layout"), original("forecast", "kib")
    late = {r["layout"]: r for r in changes if r["name"] == "test5-noise"}
    p = Plot(1180, 804, "W6   /   why smaller chunks lose on test5-noise",
             "Four VM threads. Time at 256 KiB minus time at 1 MiB, in microseconds. Positive values favor 1 MiB.")
    for x, label, color in ((34, "Frozen forecast", BLUE), (212, "Default layout", GREEN), (390, "JCC32", PURPLE)):
        p.dot(x, 97, color, 5)
        p.label(x+13, 102, label)
    p.label(530, 102, "Whiskers show 95% intervals from matched block resampling.", color=MUTED)

    def x(v):
        return 366+1.45*v

    def grid(top, count, model):
        for i in range(0, count, 2):
            p.add("rect", x=22, y=top+i*44, width=1136, height=44, fill=FAINT)
        for tick in range(-100, 351, 50):
            p.rule(x(tick), top, x(tick), top+44*count, INK if tick == 0 else LINE, 1.4 if tick == 0 else 1)
            p.label(x(tick), top-12, tick, size=12, color=MUTED, anchor="middle")
        for pos, label, color in [(954, "v5", BLUE), (1046, "Default", GREEN), (1138, "JCC32", PURPLE)]:
            if model or label != "v5":
                p.label(pos, top-12, label, bold=True, color=color, anchor="end")

    def row(y, group, k, title, model=False):
        p.label(32, y+5, title, bold=k in ("api_us", "rest_us", "held"))
        if model:
            center = float(pred["256"][k])-float(pred["1024"][k])
            p.dot(x(center), y-10, BLUE, 4.2)
            p.label(954, y+5, f"{center:+.1f}", anchor="end", color=BLUE)
        for layout, color, offset, pos in (("default", GREEN, 0, 1046), ("jcc32", PURPLE, 10, 1138)):
            r = group[layout]
            mid, lo, hi = (float(r[k+s]) for s in ("", "_lo", "_hi"))
            need(-100 <= lo <= mid <= hi <= 350, "clipped diagnostic interval")
            yy = y+offset-(0 if model else 5)
            p.rule(x(lo), yy, x(hi), yy, color, 2)
            for v in (lo, hi):
                p.rule(x(v), yy-3, x(v), yy+3, color)
            p.dot(x(mid), yy, color, 4.4, stroke="white", stroke_width=.7)
            p.label(pos, y+5, f"{mid:+.1f}", anchor="end", color=color, bold=True)

    p.label(30, 141, "1   /   Existing decoder clocks in a reporting build", size=16, bold=True)
    grid(185, 4, True)
    for j, (k, title) in enumerate((("finder_us", "Find chunks"), ("c0_us", "First chunk (C0)"),
                                    ("rest_us", "Remaining API time"), ("api_us", "Whole call"))):
        row(207+44*j, old, k, title, True)
    p.label(30, 384, "A shorter search and first chunk save time. Completing the pipeline costs far more than forecast.", color=MUTED)
    p.label(30, 425, "2   /   Separate mutex experiment, from C0 completion to thread join", size=16, bold=True)
    grid(469, 6, False)
    for j, (k, title) in enumerate((("off_span", "Recording off"), ("on_span", "Recording on"),
                                    ("held", "Mutex held"), ("drain", "    Of which, queue drain"),
                                    ("outside", "Outside holds"), ("added_span", "Effect of recording"))):
        row(491+44*j, late, k, title)
    p.label(30, 761, "The recorder affects the span. Hold times include useful work and cannot be counted as avoidable delay.", color=RED)
    p.label(30, 783, "Each row is a difference of medians. Rows need not add. The two experiments have different builds and timing boundaries.", color=MUTED)
    p.save(path)


def export(directory, output):
    data = validate(directory)
    walls, changes = summarize(data)
    output.mkdir(parents=True)
    columns(output/"walls.tsv", walls)
    columns(output/"changes.tsv", changes)
    columns(output/"schedule.tsv", forecast(Panel("vm"), schedule=True))
    chart(changes, output/"reversal.svg")
    print(len(data), "mutex experiment cells,", sum(map(len, data.values())), "calls verified", flush=True)


def check(directory):
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)/"results"
        export(directory, root)
        actual = {p.name: p.read_bytes() for p in root.iterdir()}
        saved = {p.name: p.read_bytes() for p in (directory/"results").iterdir()}
        need(saved == actual, "section diagnostic tables differ")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("input", type=Path)
    p.add_argument("output", nargs="?", type=Path)
    args = p.parse_args()
    if args.output is None:
        check(args.input)
    else:
        export(args.input, args.output)

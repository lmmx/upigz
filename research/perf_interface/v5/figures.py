"""Deterministic SVG views of the complete W3 wall grid and all local stream triangles."""
from __future__ import annotations

import argparse
from collections import defaultdict
from math import ceil, log
from pathlib import Path
from statistics import median
from xml.etree import ElementTree as ET

from .design import CALL, DROP, HUGE, HUGE_DROP, STREAM, Cell
from .frozen import records
from .observe import need

INK = "#182e40"
MUTED = "#4f6372"
BLUE = "#075995"
RED = "#bc481f"
GREEN = "#007468"
PURPLE = "#804f98"
LINE = "#d6dfe4"
FAINT = "#f3f7f9"
OLD = "#8899a2"


class Plot:
    def __init__(self, w, h, title, subtitle):
        self.root = ET.Element("svg", xmlns="http://www.w3.org/2000/svg", width=str(w), height=str(h),
                               viewBox=f"0 0 {w} {h}", role="img")
        ET.SubElement(self.root, "title").text = title
        ET.SubElement(self.root, "desc").text = subtitle
        self.add("rect", x=0, y=0, width=w, height=h, fill="white")
        self.label(30, 40, title, size=23, bold=True)
        self.label(30, 66, subtitle, size=14, color=MUTED)

    def add(self, tag, parent=None, **attrs):
        root = self.root if parent is None else parent
        return ET.SubElement(root, tag, {k.replace("_", "-"): str(round(v, 3) if isinstance(v, float) else v)
                                         for k, v in attrs.items()})

    def label(self, x, y, text, size=13, color=INK, anchor="start", bold=False):
        self.add("text", x=x, y=y, font_family="DejaVu Sans, Arial, sans-serif", fill=color,
                 font_size=size, font_weight="bold" if bold else "normal", text_anchor=anchor).text = str(text)

    def rule(self, x, y, right, bottom, color=LINE, weight=1, **kw):
        return self.add("line", x1=x, y1=y, x2=right, y2=bottom, stroke=color, stroke_width=weight, **kw)

    def dot(self, x, y, color, size=4, **kw):
        return self.add("circle", cx=x, cy=y, r=size, fill=color, **kw)

    def save(self, path):
        ET.indent(self.root)
        with path.open("xb") as f:
            ET.ElementTree(self.root).write(f, encoding="utf-8", xml_declaration=True)
            f.write(b"\n")


def walls(old, new, path):
    """Two medians over the same 16 observed cell-layouts per row."""
    def index(panel):
        rows = list(panel)
        data = {(r["key"], r["layout"]): r for r in rows}
        need(len(rows) == len(data) == 320, "incomplete primary wall panel")
        return data
    before, after = index(old), index(new)
    need(before.keys() == after.keys(), "different primary wall grids")
    buckets = defaultdict(list)
    for key, b in after.items():
        a = before[key]
        need(a["observed_ns"] == b["observed_ns"], "different observations")
        buckets[b["t"], b["boundary"]].append((abs(a["wall_error_pct"]), abs(b["wall_error_pct"]),
                                               b["wall_error_pct"]))
    aggregated = {k: tuple(median(x) for x in zip(*rows)) for k, rows in buckets.items()}
    need(len(aggregated) == 20 and all(len(v) == 16 for v in buckets.values()), "unbalanced wall grid")

    p = Plot(1060, 766, "W3 on the i9   /   absolute wall error",
             "Each row covers four inputs, two decoders and both layouts. The last column shows v5 signed bias.")
    for x, title, color in [(34, "CP11 median", OLD), (193, "v5 median", BLUE)]:
        p.dot(x, 97, color, 5)
        p.label(x+12, 102, title)
    p.rule(337, 89, 337, 105, RED, 2, stroke_dasharray="4 2")
    p.label(349, 102, "15% target")
    p.label(585, 102, "Positive bias means a slower forecast", color=MUTED)
    left, right = 242, 790
    peak = max(max(v[:2]) for v in aggregated.values())
    step = next((s for s in (5, 10, 15, 20, 25, 30, 40, 50, 75, 100, 200, 500) if peak <= s*6), 1000)
    limit = max(20, step*ceil(peak/step))
    x = lambda v: left+v/limit*(right-left)
    for pos, label in [(30, "Threads"), (105, "Boundary"), (871, "CP11"), (946, "v5"), (1029, "Bias")]:
        p.label(pos, 138, label, color=MUTED, anchor="end" if pos > right else "start", bold=True)
    for i in range(4):
        if i % 2 == 0:
            p.add("rect", x=22, y=150+i*148, width=1016, height=146, fill=FAINT)
    for tick in range(0, limit+1, step):
        pos = x(tick)
        p.rule(pos, 150, pos, 740)
        p.label(pos, 138, f"{tick}%", anchor="middle", color=MUTED)
    p.rule(x(15), 150, x(15), 740, RED, 1.6, stroke_dasharray="4 4")
    order = [(STREAM, "Stream"), (CALL, "4K call"), (DROP, "4K total"), (HUGE, "THP call"), (HUGE_DROP, "THP total")]
    for j, t in enumerate([1, 4, 10, 20]):
        for k, (boundary, label) in enumerate(order):
            y = 166+j*148+k*28
            a, b, bias = aggregated[t, boundary]
            if k == 0:
                p.label(32, y+5, f"{t}", bold=True, size=15)
            p.label(105, y+5, label)
            p.rule(x(a), y, x(b), y, "#acbdc6", 2.5)
            p.dot(x(a), y, OLD, 5)
            p.dot(x(b), y, BLUE, 4, stroke="white", stroke_width=.8)
            p.label(871, y+5, f"{a:.1f}%", color=MUTED, anchor="end")
            p.label(946, y+5, f"{b:.1f}%", color=BLUE, anchor="end", bold=True)
            p.label(1029, y+5, f"{bias:+.1f}%", anchor="end")
    p.save(path)


SIDES = (
    ("w6_stream_vs_w5_ht", "W6 vs W5 high"),
    ("w5_ht_vs_w3_m3a", "W5 high vs W3 M3a"),
    ("w6_stream_vs_w3_m3a", "W6 vs W3 M3a"),
)


def deltas(pairs, path, familiar=False):
    by = defaultdict(dict)
    for r in pairs:
        if r["family"] == "stream_triangle":
            a, b = (Cell.decode(r[k]) for k in ("a", "b"))
            need((a.corpus, a.kib, a.t, a.boundary) == (b.corpus, b.kib, b.t, STREAM), "different conditions")
            entry = by[a.corpus, a.kib, a.t]
            ix = r["group"], r["layout"]
            need(ix not in entry and r["measured_ci95"], "duplicate or unbounded ratio")
            entry[ix] = r
    n = len(by)
    need(n == (6 if familiar else 17) and all(len(r) == 6 for r in by.values()), "missing stream comparisons")
    label = "familiar inputs" if familiar else "new inputs"
    top = 218
    pitch = 44
    end = top+n*pitch
    p = Plot(1260, end+58, "Streaming on the VM   /   "+label,
             "Left of 1 favors the second decoder. Right favors the first. Ratios use matched output sizes and a log scale.")
    for x, color, name in ((30, BLUE, "v5 call"), (178, OLD, "v5 abstention"),
                           (370, GREEN, "Default"), (523, PURPLE, "JCC32")):
        p.rule(x, 96, x+32, 96, color, 2)
        p.dot(x+16, 96, color, 4)
        p.label(x+44, 101, name)
    p.add("rect", x=708, y=86, width=38, height=19, fill="#ebf1f6")
    p.label(756, 101, "Within a factor of 1.10")
    p.label(30, 129, "Each row shows one forecast with its sensitivity band, then two observations with matched 95% bootstrap intervals.",
            color=MUTED)
    all_values = [v for row in by.values() for r in row.values()
                  for v in (r["low"], r["high"], r["observed"], *r["measured_ci95"])]
    extreme = max(abs(log(v)) for v in all_values)
    ratio = next((x for x in (1.1, 1.15, 1.2, 1.25, 1.4, 1.5, 1.75, 2, 2.5, 3, 4) if 2*log(x) >= extreme),
                 ceil(max(max(all_values), 1/min(all_values))**.5))
    half = 142
    scale = half/(2*log(ratio))
    for x, t in ((30, "Input"), (198, "KiB"), (245, "t")):
        p.label(x, 197, t, bold=True, anchor="start" if x == 30 else "end", color=MUTED)
    for i, (group, label) in enumerate(SIDES):
        mid = 427+i*325
        pos = lambda value: mid+scale*log(value)
        p.label(mid, 166, label, anchor="middle", size=15, bold=True)
        p.add("rect", x=pos(1/1.1), y=top, width=pos(1.1)-pos(1/1.1), height=pitch*n, fill="#ebf1f6")
        for tick in (-2, -1, 0, 1, 2):
            x = mid+half*tick/2
            p.rule(x, top, x, end, OLD if not tick else LINE, 1.5 if not tick else 1)
            p.label(x, 197, f"{ratio**tick:.3g}", anchor="middle", color=INK if not tick else MUTED, bold=not tick)
        for j, ((corpus, k, t), entry) in enumerate(sorted(by.items())):
            y = top+j*pitch
            if not i:
                p.rule(22, y, 1238, y)
                p.label(30, y+26, corpus.removeprefix("test5-"))
                p.label(198, y+26, k, anchor="end")
                p.label(245, y+26, t, anchor="end")
            a, b = entry[group, "default"], entry[group, "jcc32"]
            need(all(a[k] == b[k] for k in ("low", "predicted", "high", "verdict")), "layout-dependent prediction")
            points = [
                ("v5", BLUE if a["called"] else OLD, a["predicted"], (a["low"], a["high"])),
                ("D", GREEN, a["observed"], a["measured_ci95"]),
                ("J", PURPLE, b["observed"], b["measured_ci95"]),
            ]
            for index, (tag, color, rate, bounds) in enumerate(points):
                yy = y+11+index*11
                lo, hi = bounds
                p.rule(pos(lo), yy, pos(hi), yy, color, 2 if not index else 1.5)
                dot = p.dot(pos(rate), yy, color, 3.8 if not index else 3)
                ET.SubElement(dot, "title").text = f"{corpus}  {k} KiB  t{t}  {label}  {tag} {rate:.4f} [{lo:.4f}, {hi:.4f}]"
    p.rule(22, end, 1238, end)
    p.label(30, end+33, "The two layouts share a single prediction. A band touching 1 yields no call. Each input label gives the compressed chunk setting in KiB and thread count t.",
            size=12, color=MUTED)
    p.save(path)


def render(scores, baseline, out, selection="published"):
    need(selection in ("published", "all"), "unknown score selection")
    studies = ("vm", "matched_waves") if selection == "all" else ("vm",)
    for study in studies:
        need((scores/study/"pairs.jsonl").is_file(), f"missing {study}/pairs.jsonl for {selection}")
    out.mkdir(parents=True)
    walls(records(baseline/"walls.jsonl"), records(scores/"primary/walls.jsonl"), out/"walls.svg")
    for study in studies:
        deltas(records(scores/study/"pairs.jsonl"), out/(study+".svg"), study == "matched_waves")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for field in ("scores", "baseline", "out"):
        p.add_argument(field, type=Path)
    p.add_argument("--selection", choices=("published", "all"), default="published",
                   help="all adds the supplemental matched_waves triangle")
    render(**vars(p.parse_args()))

"""Factor W3 errors using only the two elapsed-time columns and the exact panel identities."""
from __future__ import annotations

import argparse
import csv
import math
from dataclasses import replace
from pathlib import Path
from statistics import fmean

import numpy as np

from .audit import columns
from .design import CALL, DROP, HUGE, HUGE_DROP, M0, M3, STREAM, Cell, experiment
from .inputs import EVIDENCE
from .metrics import DRAWS, ci, generator, groups
from .observe import need

BOUNDARIES = (STREAM, CALL, DROP, HUGE, HUGE_DROP)
PANELS = {"matched_w3": ((1, 4),), "primary": ((1, 4), (1, 10), (1, 20), (10, 20))}
READBACK = EVIDENCE/"readback"


def elapsed(rows, study, expected):
    """Ignore CPU, faults, verdicts, bands and all other columns."""
    out = {}
    for r in rows:
        if r["study"] != study:
            continue
        key = (Cell.decode(r["key"]), r["layout"])
        x, y = (float(r[k]) for k in ("predicted_ns", "observed_ns"))
        need(key not in out and all(math.isfinite(v) and v > 0 for v in (x, y)), "duplicate or invalid wall")
        out[key] = x, y
    need(out.keys() == expected, "wrong W3 grid for "+study)
    return out


def terms(grid, cell, layout, a, b):
    """Work within one corpus, implementation, chunk size and layout."""
    def at(t, mode):
        return grid[replace(cell, t=t, boundary=mode), layout]

    def error(pair):
        return 100*math.log(pair[0]/pair[1])

    first, last = at(a, cell.boundary), at(b, cell.boundary)
    x = first[0]/last[0]
    y = first[1]/last[1]
    base = error(at(a, STREAM))
    scale = error(at(b, STREAM))-base
    boundary = error(first)-base
    interaction = error(last)-error(at(b, STREAM))-boundary
    speed = 100*math.log(x/y)
    need(abs(base+scale+boundary+interaction-error(last)) < 1.e-8 and
         abs(speed+scale+interaction) < 1.e-8, "inconsistent scale partition")
    return dict(corpus=cell.corpus, forecast_speedup=x, observed_speedup=y, speed_error_log=speed,
                base=base, stream_scaling=scale, boundary_change=boundary, interaction=interaction,
                total_log=error(last))


def aggregate(rows, draws):
    by = groups(rows, "corpus")
    need(len(by) == 4 and len({len(v) for v in by.values()}) == 1, "unbalanced W3 panel")
    result = dict(n=len(rows))
    for key in ("forecast_speedup", "observed_speedup"):
        result[key] = math.exp(fmean(math.log(r[key]) for r in rows))
    for key in ("speed_error_log", "base", "stream_scaling", "boundary_change", "interaction", "total_log"):
        result[key] = fmean(r[key] for r in rows)
        if key in ("speed_error_log", "interaction"):
            means = np.array([fmean(r[key] for r in bucket) for bucket in by.values()])
            result[key+"_lo"], result[key+"_hi"] = ci(means[draws].mean(axis=1))
    return result


def table(ledgers=READBACK):
    # Use the same four-corpus draws across arms, transitions, modes and hosts.
    draws = generator("w3/elapsed-only").integers(4, size=(DRAWS, 4))
    anchors = {c for c in experiment("matched_w3").cells if c.t == 1 and c.stream}
    need(len(anchors) == 8, "changed W3 registration")
    for study, transitions in PANELS.items():
        source = ledgers/("matched/walls.tsv" if study == "matched_w3" else "walls.tsv")
        threads = sorted({t for pair in transitions for t in pair})
        expected = {(replace(c, t=t, boundary=m), d) for c in anchors for t in threads
                    for m in BOUNDARIES for d in ("default", "jcc32")}
        with source.open(newline="") as f:
            grid = elapsed(csv.DictReader(f, delimiter="\t"), study, expected)
        for a, b in transitions:
            for mode in BOUNDARIES:
                for label, arm in (("both", None), ("M3a", M3), ("M0", M0)):
                    rows = [terms(grid, c, d, a, b) for c, d in sorted(grid)
                            if c.t == a and c.boundary == mode and (arm is None or c.decoder == arm)]
                    yield dict(study=study, arm=label, t_from=a, t_to=b, boundary=mode,
                               **aggregate(rows, draws))


def chart(rows, path):
    """Five transitions times five boundaries. Keep the two arm-specific views in the table."""
    from xml.etree.ElementTree import SubElement

    from .figures import BLUE, FAINT, INK, LINE, MUTED, RED, Plot

    cases = [r for r in rows if r["arm"] == "both"]
    need(len(cases) == 25 and all(r["n"] == 16 for r in cases), "incomplete scaling plot")
    names = {STREAM: "Stream", CALL: "4 KiB call", DROP: "4 KiB inclusive",
             HUGE: "THP call", HUGE_DROP: "THP inclusive"}
    p = Plot(1170, 957, "W3   /   how the error changes as threads increase",
             "Speedup is lower-thread time divided by higher-thread time. Values are geometric means over both arms and layouts.")
    p.label(30, 101, "Horizontal lines show 95% whole-corpus resampling intervals for the speedup error.", color=MUTED)
    p.label(439, 130, "Too little speedup", color=BLUE, bold=True)
    p.label(1015, 130, "Too much speedup", color=RED, anchor="end", bold=True)

    def x(v):
        return 727+9.5*v

    for j in range(5):
        if j % 2 == 0:
            p.add("rect", x=20, y=169+145*j, width=1130, height=145, fill=FAINT)
    for v in range(-30, 31, 10):
        p.label(x(v), 155, str(v), size=12, color=INK if v == 0 else MUTED, bold=v == 0, anchor="middle")
        p.rule(x(v), 169, x(v), 894, MUTED if v == 0 else LINE, 1.6 if v == 0 else 1)
    for col, text in ((28, "Host"), (87, "Threads"), (177, "Boundary")):
        p.label(col, 155, text, color=MUTED, bold=True)
    for col, text in ((340, "Forecast"), (421, "Observed"), (1130, "Log error")):
        p.label(col, 155, text, color=MUTED, bold=True, anchor="end")
    for i, r in enumerate(cases):
        y = 184+29*i
        if i % 5 == 0:
            p.rule(20, y-15, 1150, y-15)
            p.label(28, y+4, "VM" if r["study"] == "matched_w3" else "i9", bold=True)
            p.label(87, y+4, f"{r['t_from']} → {r['t_to']}", bold=True)
        p.label(177, y+4, names[r["boundary"]])
        p.label(340, y+4, f"{r['forecast_speedup']:.2f}×", anchor="end")
        p.label(421, y+4, f"{r['observed_speedup']:.2f}×", anchor="end")
        value, lo, hi = (r["speed_error_log"+k] for k in ("", "_lo", "_hi"))
        color = BLUE if value < 0 else RED
        need(-30 <= lo <= value <= hi <= 30, "clipped interval")
        p.rule(x(lo), y, x(hi), y, color, 2)
        for limit in (lo, hi):
            p.rule(x(limit), y-3, x(limit), y+3, color, 1.5)
        dot = p.dot(x(value), y, color, 4.5, stroke="white", stroke_width=.7)
        SubElement(dot, "title").text = f"{value:+.3f} [{lo:+.3f}, {hi:+.3f}]"
        p.label(1130, y+4, f"{value:+.1f}", color=color, anchor="end", bold=True)
    p.rule(20, 894, 1150, 894)
    p.label(28, 928, "Log error = 100 × ln(forecast speedup / observed speedup). Each row uses 16 comparisons on four inputs. No CPU counter enters.",
            color=MUTED)
    p.save(path)


def export(path):
    rows = list(table())
    need(len(rows) == 75 and sum(r["n"] for r in rows if r["arm"] == "both") == 400,
         "wrong scaling comparison size")
    path.mkdir(parents=True)
    columns(path/"effects.tsv", rows)
    chart(rows, path/"effects.svg")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    export(p.parse_args().output)

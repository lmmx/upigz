"""Post-freeze cross-machine readback. Reread only completed studies and original forecasts."""
from __future__ import annotations

import argparse
import math
import os
from collections import Counter
from pathlib import Path

from . import w6
from .audit import columns
from .design import Cell
from .evaluate import local_measurements
from .frozen import Panel, records
from .inputs import EVIDENCE, read, sha
from .metrics import DRAWS, TIE, ci, sign
from .observe import need
from .receipts import primary
from .residuals import index, matched_errors
from .uncertainty import A, B
from .validate_vm import repetitions

STUDIES = ("matched_w3", "matched_waves")


def same(a, b):
    # Detailed scores were saved at 11 significant digits.
    need(math.isclose(a, b, rel_tol=5e-9, abs_tol=5e-9), f"inconsistent readback {a}, {b}")


def log_pct(ratio):
    return 100*math.log(ratio)


class Samples:
    """Reuse the original cluster seed inside one host and panel. Hosts use independent keys."""

    def __init__(self, measurements):
        self.raw = measurements
        self.cache = {}

    def lookup(self, key, layout):
        k = layout, key, False
        if k not in self.cache:
            need(self.raw.matched and k in self.raw.data, "missing matched observations")
            series = self.raw.data[k]
            c = Cell.decode(key)
            draws = series.draws(f"{self.raw.name}/{c.corpus}/{c.call.boundary}")
            need(draws is not None and len(draws) == DRAWS, "insufficient clusters")
            self.cache[k] = series.summary()["ns"], draws, series.structure()
        return self.cache[k]

    def checked(self, r):
        if "key" in r:
            center, draws, _ = self.lookup(r["key"], r["layout"])
            same(center, r["observed_ns"])
        else:
            a, x, left = self.lookup(r["a"], r["layout"])
            b, y, right = self.lookup(r["b"], r["layout"])
            need(r["matched"] and left == right, "broken within-host pairing")
            center, draws = b/a, y/x
            same(center, r["observed"])
        lo, hi = ci(draws)
        if "key" not in r:
            resolved = A if lo > 1 else B if hi < 1 else None
            need(resolved == r["resolved"] and sign(center) == r["observed_direction"], "direction mismatch")
        for x, y in zip((lo, hi), r["measured_ci95"], strict=True):
            same(x, y)
        return center, draws


def compare(vm, i9, predicted):
    """Divide the independently drawn host medians or within-host ratios."""
    a, x = vm
    b, y = i9
    measured = b/a
    lo, hi = ci(y/x)
    return dict(predicted_i9_over_vm=predicted, measured_i9_over_vm=measured,
                ci_lo=lo, ci_hi=hi, forecast_in_measurement_ci=lo <= predicted <= hi,
                log_error=log_pct(predicted/measured))


def contributions(r, api):
    """Log error in busy time plus inverse concurrency plus inclusive uplift."""
    x, y = api["predicted_ns"], api["observed_ns"]
    cpu, slots = api["counters"]["cpu_ns"], api["predicted_busy"]
    work = log_pct(slots*x/cpu)
    concurrency = log_pct((cpu/y)/slots)
    release = log_pct((r["predicted_ns"]/x)/(r["observed_ns"]/y))
    same(work+concurrency+release, log_pct(r["predicted_ns"]/r["observed_ns"]))
    return work, concurrency, release


def transfers(vm, i9, local, physical):
    by_vm, by_i9 = index(vm), index(i9)
    need(local.raw.name != physical.raw.name, "shared cross-host bootstrap seed")
    for row in matched_errors(vm, i9):
        key, layout = row["key"], row["layout"]
        call = Cell.decode(key).call.key
        a, b = by_vm[key, layout], by_i9[key, layout]
        x = contributions(a, by_vm[call, layout])
        y = contributions(b, by_i9[call, layout])
        terms = [v-u for u, v in zip(x, y, strict=True)]
        change = compare(local.checked(a), physical.checked(b), row["predicted_i9_over_vm"])
        same(change["measured_i9_over_vm"], row["measured_i9_over_vm"])
        # Two 11-digit wall medians can move the log residual by 1e-8 points.
        need(abs(change["log_error"]-sum(terms)) < 2.e-8, "transfer components do not sum")
        yield dict(row, **change, work_log=terms[0], concurrency_log=terms[1], release_log=terms[2])


def join(vm, i9):
    """Each comparison must be direct, with the two endpoints in their original order."""
    def lookup(rows):
        rows = list(rows)
        out = {(r["a"], r["b"], r["layout"]): r for r in rows}
        need(len(out) == len(rows), "ambiguous opponent or layout")
        return out
    right = lookup(i9)
    for key, a in lookup(vm).items():
        if key in right:
            yield a, right[key]


def portability(study, vm, i9, local, physical):
    for a, b in join(vm, i9):
        cell = Cell.decode(a["a"])
        matched = study == "matched_w3"
        if not matched:
            need(b["producer_verdict"] != "INVALID" and b["producer_aa_pass"], "invalid W6 control")
        target = physical[0 if matched else b["panel"]]
        need(local.raw.name != target.raw.name, "shared cross-host bootstrap seed")
        vm_timing, i9_timing = local.checked(a), target.checked(b)
        change = compare(vm_timing, i9_timing, b["predicted"]/a["predicted"])
        left, right = sign(vm_timing[0]), sign(i9_timing[0])
        resolved = bool(a["resolved"] and b["resolved"])
        flip = TIE not in (left, right) and left != right
        forecasts = a["direction"], b["direction"]
        warm, timed = repetitions(study, cell)
        yield dict(study=study, vm_id=a["id"], i9_id=b["id"], group=a["group"], layout=a["layout"],
                   a=a["a"], b=a["b"], vm_stream=f"{warm}/{timed}" if cell.stream else "-",
                   i9_stream=(f"{warm}/{timed}" if matched else b["how"]) if cell.stream else "-",
                   vm_prediction=a["predicted"], i9_prediction=b["predicted"],
                   vm_observation=vm_timing[0], i9_observation=i9_timing[0],
                   resolved_both=resolved, observed_flip=flip,
                   resolved_flip=resolved and a["resolved"] != b["resolved"],
                   forecast_flip=TIE not in forecasts and forecasts[0] != forecasts[1],
                   called_both=a["called"] and b["called"], **change)


def transfer_plot(rows, path):
    """Log factors add. The diagonal band is the target on the original i9 percentage scale."""
    from xml.etree.ElementTree import SubElement

    from .design import M0, M3
    from .figures import BLUE, INK, LINE, MUTED, RED, Plot
    from .metrics import WALL_TARGET

    data = [(r, log_pct(1+r["vm_error_pct"]/100), r["log_error"]) for r in rows]
    need(Counter(r["t"] for r, _, _ in data) == {1: 80, 4: 80}, "unbalanced thread panels")
    # Use a common square scale with room around the extrema and zero axes.
    values = [v for _, x, y in data for v in (x, y)]+[0]
    step = 10
    low = step*math.floor((min(values)-2)/step)
    high = step*math.ceil((max(values)+2)/step)
    span = 424
    scale = span/(high-low)
    p = Plot(1160, 684, "W3 wall errors   /   local forecast and transfer to the i9",
             "Each point is a matched wall and layout. Add the two log errors to obtain the i9 log error.")
    colors = {M3: BLUE, M0: RED}
    p.dot(35, 99, BLUE, 4.5)
    p.label(47, 104, "M3a", bold=True)
    p.add("rect", x=115, y=95, width=8, height=8, fill=RED)
    p.label(135, 104, "M0", bold=True)
    shade = "#deefe6"
    p.add("rect", x=202, y=92, width=32, height=14, fill=shade)
    p.label(245, 104, "Less than 15% absolute i9 wall error")
    p.rule(585, 99, 620, 99, MUTED, 1.4, stroke_dasharray="5 4")
    p.label(632, 104, "Exact cancellation of the two errors")
    p.label(30, 661, "Units are 100 × ln(forecast / measurement). Negative values indicate a forecast that is too fast.",
            size=13, color=MUTED)

    for t, x0 in ((1, 108), (4, 670)):
        top = 157
        mid = span/2
        x1, y1 = x0+span, top+span
        p.label(x0+mid, top-16, f"{t} thread"+("s" if t > 1 else ""), 16, anchor="middle", bold=True)
        group = p.add("g", transform=f"translate({x0-61} {top+mid}) rotate(-90)")
        p.add("text", group, text_anchor="middle", font_size=14, fill=INK,
              font_family="DejaVu Sans, sans-serif").text = "Transfer error"
        p.label(x0+mid, y1+40, "VM wall error", 14, anchor="middle")

        def point_at(a, b):
            return x0+scale*(a-low), top+scale*(high-b)

        clip = p.add("clipPath", id=f"axes-{t}")
        p.add("rect", clip, x=x0, y=top, width=span, height=span)
        mask = f"url(#axes-{t})"
        lower = log_pct(1-WALL_TARGET/100)
        upper = log_pct(1+WALL_TARGET/100)
        points = [point_at(x, total-x) for x, total in
                  ((low, lower), (low, upper), (high, upper), (high, lower))]
        p.add("polygon", points=" ".join(f"{x:.2f},{y:.2f}" for x, y in points), fill=shade, clip_path=mask)
        for mark in range(low, high+1, step):
            x, y = point_at(mark, mark)
            color, weight = (MUTED, 1.2) if mark == 0 else (LINE, .9)
            p.rule(x, top, x, y1, color, weight)
            p.rule(x0, y, x1, y, color, weight)
            p.label(x, y1+18, mark, 12, anchor="middle")
            p.label(x0-10, y+4, mark, 12, anchor="end")
        p.rule(*point_at(low, -low), *point_at(high, -high), MUTED, 1.4, stroke_dasharray="5 4", clip_path=mask)
        for r, a, b in data:
            if r["t"] != t:
                continue
            x, y = point_at(a, b)
            label = dict(fill=colors[r["arm"]], fill_opacity=.78, stroke="white", stroke_width=.6)
            if r["arm"] == M3:
                point = p.add("circle", cx=x, cy=y, r=4.5, **label)
            else:
                point = p.add("rect", x=x-4, y=y-4, width=8, height=8, **label)
            SubElement(point, "title").text = (f"{r['key']}  {r['layout']}  VM {a:+.2f}, transfer {b:+.2f}, "
                                                f"i9 {r['i9_error_pct']:+.2f}%")
    p.save(path)


def local_samples(scores, study):
    """Check this is the completed, fixed-build session and its published machine."""
    receipt = EVIDENCE/study
    experiment = read(receipt/"experiment.json")
    provenance = read(scores/study/"provenance.json")
    need(provenance["original_build"] and experiment["machine"] == read(
         EVIDENCE/"calibration/calibration.json")["host"], "different VM environment")
    need(provenance["receipt_sha256"] == sha((receipt/"completion.json").read_bytes()),
         "score and receipt disagree")
    data, _ = local_measurements(Panel(study), receipt)
    return Samples(data)


def export(scores, out):
    """Recreate the supplementary ledgers in an empty directory, with no benchmark."""
    from .figures import deltas
    from .readback import endpoints

    panel = Panel("i9")
    published = endpoints(scores, STUDIES)
    expected = {"walls": (160, 228), "pairs": (80, 186), "aa": (80, 36)}
    for name, items in published.items():
        need(Counter(r["study"] for r in items) == dict(zip(STUDIES, expected[name], strict=True)),
             "incomplete familiar-input "+name)
        for r in items:
            # These are all local rows. Remove three constant archive-only columns.
            for k in ("panel", "producer_verdict", "producer_aa"):
                need(r.pop(k) == "-", "unexpected archive row")
    changes = []
    for study, archive in zip(STUDIES, ("primary", "retained"), strict=True):
        local = local_samples(scores, study)
        if study == "matched_w3":
            remote = [Samples(primary(panel))]
            transfer = list(transfers(list(records(scores/study/"walls.jsonl")),
                                      list(records(scores/archive/"walls.jsonl")), local, remote[0]))
            need(len(transfer) == 160, "wrong transfer sample")
        else:
            _, _, panels, _, _ = w6.load(panel)
            remote = [Samples(m) for m in panels]
        changes.extend(portability(study, records(scores/study/"pairs.jsonl"),
                                   records(scores/archive/"pairs.jsonl"), local, remote))
    need(Counter(r["group"] for r in changes) == {"w3_m3a_vs_m0": 80, "w6_stream_vs_w3_m3a": 10,
         "w6_stream_vs_w5_ht": 10, "w6_fresh_vs_w3": 12}, "incorrect cross-machine overlap")

    out.mkdir(parents=True)
    for name, items in (published | {"transfer": transfer, "directions": changes}).items():
        columns(out/(name+".tsv"), items)
    deltas(records(scores/"matched_waves/pairs.jsonl"), out/"stream.svg", familiar=True)
    transfer_plot(transfer, out/"transfer.svg")


if __name__ == "__main__":
    os.environ["GIT_NO_LAZY_FETCH"] = "1"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scores", type=Path)
    parser.add_argument("out", type=Path)
    export(**vars(parser.parse_args()))

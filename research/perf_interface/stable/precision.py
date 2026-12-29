"""Build the A/A error figure using only dimensionless CP62 diagnostics."""

from html import escape
import json
from math import log
from pathlib import Path


def label(key):
    family, mode, n, k, jobs, _, _, tours, _, arm, phase = key.split("/")
    if family == "cache":
        return f"{n} lane{'s' if n != '1' else ''} · {k} KiB · {int(jobs) // 1048576} Mi steps"
    if family == "cpu":
        who = "caller" if n == "0" else n + " worker" + ("s" if n != "1" else "")
        return f"{who} · {jobs} waves × {int(k):,}"
    if family == "mix":
        return f"{mode.title()} · {n} workers · {tours} tour{'s' if tours != '1' else ''}"
    if family == "queue":
        return f"{mode.title()} · {int(jobs):,} tickets"
    return f"{mode.title()} · {'striped' if k == '1' else 'contiguous'} · {phase}"


def chart():
    d = json.loads((Path(__file__).parent / "panel-vm/review.json").read_text())
    rows = sorted((k, v) for k, v in d["diagnostics"].items() if "/B/" in k)
    if len(rows) != 42 or d["quality_pass"]:
        raise ValueError("unexpected CP62 result")
    navy = "#162c42"
    pale = "#e1e8ed"
    grey = "#4a6375"
    red = "#ae4022"
    blue = "#086865"
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1160" height="1472" viewBox="0 0 1160 1472">',
        "<title>CP62 absolute repeat error on identical work</title>",
        "<desc>Median absolute B over A error exceeded 8.5 percent for 34 wall and 19 CPU series. Segments reach the 90th percentile on logarithmic axes.</desc>",
        '<rect width="1160" height="1472" fill="white"/>',
        '<g font-family="DejaVu Sans, sans-serif">',
    ]

    def text(x, y, s, size=14, color=navy, bold=False, anchor="start"):
        weight = "bold" if bold else "normal"
        parts.append(
            f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" font-weight="{weight}" text-anchor="{anchor}">{escape(s)}</text>'
        )

    def line(x, y, x2, y2, color, width=1, dash="none"):
        parts.append(
            f'<path d="M{x} {y} L{x2} {y2}" stroke="{color}" stroke-width="{width}" stroke-dasharray="{dash}"/>'
        )

    def marker(x, y, color):
        parts.append(f'<circle cx="{x}" cy="{y}" r="4.6" fill="{color}"/>')

    def xval(base, val):
        return round(base + 342 * log(val / 2) / log(100), 2)

    text(32, 38, "CP62   /   VM DIAGNOSTICS", 14, grey, True)
    text(32, 78, "How different were identical launches?", 30, navy, True)
    text(
        32,
        108,
        "Absolute B/A error across 24 blocks for each of 42 paired phases. Both columns use a logarithmic scale.",
        16,
    )
    marker(38, 137, blue)
    text(50, 142, "Median ≤8.5%", 14)
    marker(184, 137, red)
    text(196, 142, "Median above gate", 14)
    line(361, 137, 396, 137, grey, 2)
    line(396, 132, 396, 142, grey, 2)
    text(407, 142, "90th percentile", 14)
    text(1120, 142, "QUALITY FAILED   /   NO CALIBRATION", 14, red, True, "end")
    axes = [(370, "Elapsed time", "wall"), (780, "Process CPU", "cpu")]
    for base, title, metric in axes:
        fails = sum(r[metric + "_vs_A"]["mad_from_one"] > 0.085 for _, r in rows)
        text(base, 181, title, 18, navy, True)
        text(base + 342, 181, f"{fails} above gate", 14, red, True, "end")
        for v in [2, 4, 8.5, 15, 30, 60, 100, 200]:
            x = xval(base, v)
            c = red if v == 8.5 else grey
            text(x, 209, f"{v}%", 12, c, v == 8.5, "middle")
            line(x, 219, x, 1405, red if v == 8.5 else pale, 1, "4 4" if v == 8.5 else "none")
    groups = {
        "cache": "PRIVATE WALK",
        "cpu": "THREAD CONTROLS",
        "mix": "MIXED SERVICE",
        "pages": "PAGE PHASES",
        "queue": "20-WORKER HANDOFF",
    }
    y = 220
    last = None
    for key, row in rows:
        family = key.split("/")[0]
        if family != last:
            parts.append(f'<rect x="22" y="{y}" width="1116" height="25" fill="#ecf1f5"/>')
            text(32, y + 18, groups[family], 13, grey, True)
            y += 28
            last = family
        y += 25
        text(32, y - 5, label(key), 14)
        for base, title, metric in axes:
            pair = row[metric + "_vs_A"]
            a, b = pair["mad_from_one"] * 100, pair["p90"] * 100
            if not 2 <= a <= b <= 200:
                raise ValueError("axis limits")
            x1, x2 = xval(base, a), xval(base, b)
            color = red if a > 8.5 else blue
            line(x1, y - 10, x2, y - 10, grey, 1.6)
            line(x2, y - 14, x2, y - 6, grey, 1.6)
            marker(x1, y - 10, color)
    line(32, 1426, 1128, 1426, pale)
    text(
        32,
        1453,
        "A and B run the same binary and arguments. Error = 100 × |B/A − 1|. Tails above 15% are warnings.",
        14,
        grey,
    )
    return "\n".join(parts + ["</g>", "</svg>"])


if __name__ == "__main__":
    print(chart())

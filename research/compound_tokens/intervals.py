"""Draw the five prespecified contrasts from the same 24-pair guest comparison."""

from xml.etree.ElementTree import Element, SubElement, indent, tostring

from audit import DATA
from score import pretty, replay
from screen import need

INK, MUTED, LINE = "#1c2c40", "#4b6278", "#d8e0e7"
COLORS = {"d": "#006d63", "j": "#6636ae"}
ROWS = [
    ("Both changes", "C8 / #100", "c8", "center"),
    ("Replay alone", "R1 / #100", "r1", "center"),
    ("Staging alone", "S1 / #100", "s1", "center"),
    ("Add replay", "C8 / S1", "c8", "s1"),
    ("Add staging", "C8 / R1", "c8", "r1"),
]


def mark(group, layout, x, y):
    """Distinguish builds by both color and marker shape."""
    if layout == "d":
        SubElement(group, "circle", cx=str(x), cy=str(y), r="5", fill=COLORS[layout])
    else:
        SubElement(group, "path", d=f"M{x} {y - 6} l6 6 -6 6 -6 -6 Z", fill=COLORS[layout])


def text(svg, x, y, value, size=15, weight=400, color=INK, align="start"):
    """Place a label in the shared view box."""
    tag = SubElement(svg, "text", x=str(x), y=str(y), fill=color)
    tag.set("font-size", str(size))
    tag.set("font-weight", str(weight))
    tag.set("text-anchor", align)
    tag.text = value


def line(svg, x1, x2, y1, y2, color=LINE, width=1):
    """Draw an interval or reference line."""
    tag = SubElement(svg, "path", d=f"M{x1} {y1} L{x2} {y2}", stroke=color)
    tag.set("stroke-width", str(width))
    return tag


def panel(svg, ratios, file, call, t, x, y):
    """Use a shared ratio axis and interval scale on all panels."""

    def at(v):
        need(0.85 <= v <= 1.10, "extend interval axis")
        return round(x + (v - 0.85) * 1420, 2)

    for tick in (0.85, 0.90, 0.95, 1.00, 1.05, 1.10):
        ink = INK if tick == 1 else MUTED
        rule = line(
            svg,
            at(tick),
            at(tick),
            y + 4,
            y + 258,
            ink if tick in (0.95, 1.0) else LINE,
            1.5 if tick == 1 else 1,
        )
        if tick == 0.95:
            rule.set("stroke-dasharray", "4,5")
        text(svg, at(tick), y - 4, f"{tick:.2f}", 13, 700 if tick == 1 else 400, ink, "middle")
    for i, (_, label, a, b) in enumerate(ROWS):
        for layout, off in [("d", 19), ("j", 39)]:
            center = y + i * 52 + off
            value, lo, hi = ratio = ratios[(a, b, (file, call, t, layout))]
            group = SubElement(svg, "g")
            SubElement(
                group, "title"
            ).text = f"{file} {call} {t}T {layout.upper()} {label} · {pretty(ratio)}"
            ink = COLORS[layout]
            line(group, at(lo), at(hi), center, center, ink, 2.3)
            for cap in (lo, hi):
                line(group, at(cap), at(cap), center - 4, center + 4, ink, 1.8)
            mark(group, layout, at(value), center)
            text(group, x + 426, center + 5, f"{value:.3f}", 15, 700 if i == 0 else 400, ink, "end")


def render():
    """Read all ratios from the immutable records and emit a self-contained SVG."""
    ratios = {}
    for ref in ("center", "s1", "r1"):
        for r in replay(DATA / "c8-targets.jsonl.gz", ref):
            need(r["pairs"] == 24, "target design")
            ratios[(r["arm"], ref, r["key"])] = r["ratios"]["wall_ns"]
    svg = Element(
        "svg",
        xmlns="http://www.w3.org/2000/svg",
        viewBox="0 0 1180 865",
        width="1180",
        height="865",
        role="img",
    )
    svg.set("font-family", "DejaVu Sans, sans-serif")
    SubElement(
        svg, "title"
    ).text = "Paired elapsed ratios for staging and replay on the four-CPU guest"
    SubElement(
        svg, "desc"
    ).text = "Both changes improve Wikidata streaming in both builds. Fresh output depends on layout. Adding replay to staging improves Wikidata streaming. The staging increment over replay remains uncertain."
    SubElement(svg, "rect", width="1180", height="865", fill="white")
    text(svg, 28, 38, "upigz 0.1.6  ·  Staging and replay on four guest CPUs", 27, 700)
    text(
        svg,
        28,
        68,
        "Elapsed time ratio     /     24 mirrored pairs per cell     /     Individual 95% intervals",
        16,
        400,
        MUTED,
    )
    mark(svg, "d", 944, 27)
    text(svg, 960, 32, "D    Standard v3", 15, 700, COLORS["d"])
    mark(svg, "j", 944, 54)
    text(svg, 960, 59, "J     Aligned jumps", 15, 700, COLORS["j"])
    for j, (file, name) in enumerate([("wd-256", "Wikidata"), ("silesia", "Silesia")]):
        y = 152 + j * 341
        line(svg, 28, 1152, y - 66, y - 66, LINE)
        text(svg, 28, y - 34, name, 21, 700)
        for i, (desc, label, _, _) in enumerate(ROWS):
            top = y + i * 52 + 3
            if i == 0:
                SubElement(
                    svg,
                    "rect",
                    x="18",
                    y=str(top),
                    width="1144",
                    height="51",
                    rx="4",
                    fill="#eef6f6",
                )
            if i == 3:
                line(svg, 25, 1152, top, top, LINE)
            text(svg, 28, top + 22, desc, 16, 700 if i == 0 else 400)
            text(svg, 28, top + 42, label, 14, 400, MUTED)
        for x, title, call, t in [
            (221, "Streaming  ·  16 workers", "stream", 16),
            (718, "Fresh output  ·  20 workers", "fresh", 20),
        ]:
            text(svg, x, y - 34, title, 18, 700)
            panel(svg, ratios, file, call, t, x, y)
    line(svg, 28, 1152, 775, 775, LINE)
    for i, s in enumerate(
        [
            "Left of 1.00 is faster. The dashed line marks 5% less elapsed time. Bars that cross 1.00 include parity.",
            "#100 centers two identical release controls. R1 changes replay, S1 changes token staging and C8 combines them.",
            "All five contrasts use the same rounds. The measurements include the full API call on loaded input.",
        ]
    ):
        text(svg, 28, 801 + 23 * i, s, 15, 400, MUTED)
    indent(svg)
    print(tostring(svg, encoding="unicode"))


if __name__ == "__main__":
    render()

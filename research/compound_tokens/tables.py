"""Regenerate or verify a specific contrast from a complete checked public grid."""

import argparse
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

from factor import report
from score import replay, show
from screen import GRIDS, LAYOUTS, need

DATA = Path(__file__).resolve().parent / "data"


def make(name, grid, contrasts, interaction, check, more=()):
    """Refuse incomplete grids, missing arms or a drift in the archived Markdown."""
    raw = DATA / (name + ".jsonl.gz")
    for contrast in contrasts:
        arm, ref = contrast.split("/")
        res = replay(raw, ref)
        if arm != "all":
            res = [r for r in res if r["arm"] == arm]
        need(
            {r["key"] for r in res} == {(*k, l) for k in GRIDS[grid] for l in LAYOUTS[grid]},
            "incomplete contrast",
        )
        write(name + "-" + arm + "-" + ref, check, show, res)
    if interaction:
        write(name + "-interaction", check, report, raw, *interaction)
    for key, prior, isolated, both, origin in more:
        write(f"{name}-interaction-{key}", check, report, raw, prior, isolated, both, origin)


def write(name, check, fn, *args):
    """Write or replay a derived file using only the retained raw records."""
    path = DATA / (name + ".md")
    buf = StringIO()
    with redirect_stdout(buf):
        fn(*args)
    value = buf.getvalue()
    if check:
        need(path.read_text() == value, path)
    else:
        path.write_text(value)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("name")
    p.add_argument("grid", choices=GRIDS)
    p.add_argument("contrasts", nargs="+")
    p.add_argument("--interaction", nargs=3)
    p.add_argument(
        "--more",
        nargs=5,
        action="append",
        default=[],
        metavar=("NAME", "PRIOR", "ISOLATED", "BOTH", "ORIGIN"),
    )
    p.add_argument("--check", action="store_true")
    a = p.parse_args()
    make(a.name, a.grid, a.contrasts, a.interaction, a.check, a.more)

"""Check a four-arm factorial and measure the interaction from the actual paired calls."""

import argparse
import gzip
import json
from pathlib import Path
import subprocess

from score import interval, replay, pretty
from screen import COLS, ROOT, need


def files(rev):
    """Pin each source blob, even if unrelated evidence commits sit between arms."""
    rows = subprocess.check_output(
        ["git", "ls-tree", "-r", rev, "--", "src", "Cargo.toml", "Cargo.lock"], cwd=ROOT, text=True
    )
    return {r.split("\t")[1]: r.split("\t")[0] for r in rows.splitlines()}


def verify_composition(ids, prior, isolated, both, origin="base"):
    """Prove isolated changes are disjoint and applied verbatim to the parent."""
    trees = {a: files(ids[a][0]) for a in (origin, prior, isolated, both)}
    merged = {}
    touched = {prior: [], isolated: []}
    for path in sorted(set().union(*trees.values())):
        old = trees[origin].get(path)
        edits = [a for a in touched if trees[a].get(path) != old]
        need(len(edits) <= 1, ("overlap", path))
        if edits:
            touched[edits[0]].append(path)
        value = trees[edits[0]].get(path) if edits else old
        if value is not None:
            merged[path] = value
    need(all(touched.values()) and merged == trees[both], "wrong combined source")
    return touched


def report(path, prior, isolated, both, origin="base"):
    """Compute the ratio of ratios for elapsed time and CPU with matched controls."""
    rows = replay(path)
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt") as f:
        h = json.loads(next(f))
        measured = [r for r in map(json.loads, f) if isinstance(r, list) and r[0] == "sample"]
    need(len(rows) > 0 and all(a in h["arms"] for a in (origin, prior, isolated, both)), "arms")
    edits = verify_composition(h["ids"], prior, isolated, both, origin)
    for name, paths in edits.items():
        print("Added by", name, "•", ", ".join(paths))
    print()
    print(
        f"Interaction is ({both} / {prior}) / ({isolated} / {origin}). A value below one favors the combination."
    )
    print()
    print("| File | Call | T | Layout | Wall [95%] | CPU [95%] |")
    print("|---|---|---:|---|---|---|")
    for key in h["keys"]:
        values = {a: [] for a in h["arms"]}
        for _, k, _, a, v in measured:
            if k == key:
                values[a].append(v)
        need(all(len(x) == 2 * h["pairs"] for x in values.values()), "cell size")

        def product(a, b, col):
            i = COLS.index(col)
            return [x[i] * y[i] for x, y in zip(values[a], values[b], strict=True)]

        ratios = [
            interval(product(both, origin, k), product(prior, isolated, k))
            for k in ("wall_ns", "cpu_ns")
        ]
        print("| " + " | ".join([*map(str, key), *map(pretty, ratios)]) + " |")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("prior")
    p.add_argument("isolated")
    p.add_argument("both")
    p.add_argument("--origin", default="base")
    a = p.parse_args()
    report(a.path, a.prior, a.isolated, a.both, a.origin)

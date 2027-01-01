"""Verify all checked-in paired experiments and reports against their raw records."""

from collections import Counter
import gzip
import json
from pathlib import Path
from score import replay, show
from screen import GRIDS, LAYOUTS, need
from tables import make, write

DATA = Path(__file__).resolve().parent / "data"
RUNS = {
    "c1-grid": ("all", 1601, 4, "base c1"),
    "c2-grid": ("all", 1602, 4, "base c1 c2"),
    "c2-confirm": ("probe", 21602, 12, "base c2 dup"),
    "c3-grid": ("all", 1603, 4, "base c2 r1 c3"),
    "c3-confirm": ("probe", 21603, 16, "base c2 r1 c3 dup"),
    "c4-grid": ("all", 1604, 4, "base c3 c4"),
    "c5-grid": ("all", 1605, 4, "base c3 c5"),
    "c6-grid": ("all", 1606, 4, "base c3 c6 c6r"),
    "c6-confirm": ("threshold", 21606, 12, "base c3 c6r dup"),
    "c7-grid": ("all", 1607, 4, "base c3 f1 c7"),
}
INTERACTIONS = {
    "c3-grid": ("c2", "r1", "c3"),
    "c3-confirm": ("c2", "r1", "c3"),
    "c7-grid": ("c3", "f1", "c7"),
}
LEGACY = {
    "c1-grid": [("c1", "c1", "base")],
    "c2-grid": [("c2-base", "c2", "base"), ("c2-c1", "c2", "c1")],
    "c2-confirm": [("c2-confirm-" + ref, "all", ref) for ref in ("base", "dup", "center")],
}


def check(name, specs, ids, bins):
    """Enforce the registered grid, verify manifests and replay every tabulated contrast."""
    grid, seed, n, names = specs
    path = DATA / (name + ".jsonl.gz")
    with gzip.open(path, "rt") as file:
        h = json.loads(next(file))
    need((h["seed"], h["pairs"], h["arms"]) == (seed, n, names.split()), name)
    expected = [[*k, l] for k in GRIDS[grid] for l in LAYOUTS[grid]]
    need(h["keys"] == expected, "cell coverage " + name)
    for who, values in h["ids"].items():
        need(values == ids.setdefault(who, values), who)
    for f, d in h["hashes"].items():
        need(bins.setdefault(f, d) == d, "binary drift " + f)
    if name in LEGACY:
        for table, arm, ref in LEGACY[name]:
            result = [r for r in replay(path, ref) if arm == "all" or r["arm"] == arm]
            write(table, True, show, result)
    else:
        files = sorted(f.stem[len(name) + 1 :] for f in DATA.glob(name + "-*.md"))
        interaction = INTERACTIONS.get(name)
        need(bool(files) and bool(interaction) == ("interaction" in files), "reports " + name)
        contrasts = [key.replace("-", "/") for key in files if key != "interaction"]
        make(name, grid, contrasts, interaction, True)
    return Counter(
        grids=1,
        cells=len(expected),
        checks=len(expected) * len(h["ids"]),
        samples=len(expected) * n * 2 * len(h["arms"]),
    )


def run():
    """Require all registered files, with no unregistered grid or duplicate arm IDs."""
    seen = {
        f.name.removesuffix(".jsonl.gz")
        for f in DATA.glob("*.jsonl.gz")
        if not f.name.endswith("-guards.jsonl.gz")
    }
    need(seen == set(RUNS), ("run list", seen ^ set(RUNS)))
    counts = Counter()
    ids = {}
    bins = {}
    for name, spec in RUNS.items():
        stats = check(name, spec, ids, bins)
        print(name, dict(stats))
        counts.update(stats)
    print(len(ids), "exact source arms", dict(counts))


if __name__ == "__main__":
    run()

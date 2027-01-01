"""Verify all checked-in paired experiments and reports against their raw records."""

from collections import Counter
from contextlib import redirect_stdout
from io import StringIO
import gzip
import json
import re
import subprocess
from pathlib import Path
from score import replay, show
from screen import GRIDS, LAYOUTS, ROOT, need
from tables import make, write
from service import COLS, readback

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
    "c7-confirm": ("wake", 21607, 12, "base c3 f1 c7 dup"),
    "c8-grid": ("all", 1608, 4, "base r1 s1 c8 c3"),
    "c8-confirm": ("candidate", 21608, 12, "base r1 s1 c8 c3 dup"),
    "c7-one": ("one", 31601, 12, "base c3 c7 dup"),
    "c9-grid": ("all", 1609, 4, "base r1 c8 f2 r9 c9"),
    "c10-grid": ("all", 1610, 4, "base r1 s1 c8 s10 c10 c3"),
    "c11-grid": ("all", 1611, 4, "base r1 s1 c8 s11 c11 c3 c10"),
    "c8-targets": ("targets", 22608, 24, "base r1 s1 c8 dup"),
    "c12-grid": ("all", 1612, 4, "base r1 s1 c8 s12 c12"),
    "c13-grid": ("all", 1613, 4, "base r1 s1 c8 s13 c13"),
    "c8-one": ("one", 31601, 12, "base r1 c8 dup"),
    "c8-members": ("members", 31602, 12, "base r1 c8 dup"),
    "c8-ordinary": ("ordinary", 31603, 8, "base r1 c8 dup"),
    "c7-members": ("members", 31602, 12, "base c3 c7 dup"),
    "c7-ordinary": ("ordinary", 31603, 8, "base c3 c7 dup"),
}
INTERACTIONS = {
    "c3-grid": ("c2", "r1", "c3"),
    "c3-confirm": ("c2", "r1", "c3"),
    "c7-grid": ("c3", "f1", "c7"),
    "c7-confirm": ("c3", "f1", "c7"),
    "c8-grid": ("r1", "s1", "c8"),
    "c8-confirm": ("r1", "s1", "c8"),
    "c9-grid": ("c8", "f2", "c9"),
    "c10-grid": ("r1", "s10", "c10"),
    "c11-grid": ("r1", "s11", "c11"),
    "c8-targets": ("r1", "s1", "c8"),
    "c12-grid": ("r1", "s12", "c12"),
    "c13-grid": ("r1", "s13", "c13"),
}
MORE = {
    "c13-grid": [("table", "c8", "s13", "c13", "s1")],
    "c12-grid": [("table", "c8", "s12", "c12", "s1")],
    "c11-grid": [("table", "c8", "s11", "c11", "s1")],
    "c10-grid": [("table", "c8", "s10", "c10", "s1")],
    "c9-grid": [("replay", "r1", "f2", "r9", "base"), ("staging", "c8", "r9", "c9", "r1")],
}
LEGACY = {
    "c1-grid": [("c1", "c1", "base")],
    "c2-grid": [("c2-base", "c2", "base"), ("c2-c1", "c2", "c1")],
    "c2-confirm": [("c2-confirm-" + ref, "all", ref) for ref in ("base", "dup", "center")],
}


def scope(identities):
    """Check #98, manifest, CLI and direct-decoder boundaries in all measured revisions."""
    base, tree = identities["base"]
    need(tree == "297929210319aeb2d6a4fe4e47e8048b3249a6d7", "wrong source")

    def git(*args):
        return subprocess.check_output(["git", *args], text=True, cwd=ROOT)

    direct = "src/decode/direct.rs"
    original = git("show", base + ":" + direct)
    visible = original
    for prefix in ("const DEXTRA: ", "fn build_direct_lit("):
        visible = visible.replace("\n" + prefix, "\npub(super) " + prefix)
    for name, (commit, src) in identities.items():
        changes = git(
            "diff", "--name-only", base, commit, "--", "src", "Cargo.lock", "Cargo.toml"
        ).splitlines()
        allowed = {direct, "src/decode/tokens.rs", "src/decode/replay.rs", "src/decode/fresh.rs"}
        need(set(changes) <= allowed, (name, changes))
        actual = git("show", commit + ":" + direct)
        need(actual in (original, visible), (name, direct))
        if name in ("r1", "s1", "c8", "f1", "c9", "r9", "f2", "s12", "c12", "s13", "c13"):
            need(actual == original, name + " direct changes")
        added = git("diff", "--unified=0", base, commit, "--", "src")
        need(not re.search(r"^\+.*\bunsafe\b", added, re.M), name + " unsafe")
        need(git("rev-parse", commit + ":src").strip() == src, name + " tree")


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
        extra = MORE.get(name, ())
        need(
            {key for key in files if key.startswith("interaction-")}
            == {"interaction-" + x[0] for x in extra},
            "extra interactions",
        )
        contrasts = [key.replace("-", "/") for key in files if not key.startswith("interaction")]
        make(name, grid, contrasts, interaction, True, extra)
    return Counter(
        grids=1,
        cells=len(expected),
        checks=len(expected) * len(h["ids"]),
        samples=len(expected) * n * 2 * len(h["arms"]),
    )


def stages():
    """Verify every interleaved stage diagnostic against the full-contract run's pins and order."""
    total = 0
    for path in sorted(DATA.glob("*-service.json")):
        key = path.name.removesuffix("-service.json") + "-grid"
        need(key in RUNS and RUNS[key][0] == "all", "no matching full run")
        with gzip.open(DATA / (key + ".jsonl.gz"), "rt") as f:
            source = json.loads(next(f))
        d = json.loads(path.read_text())
        need(d["ids"] == source["ids"] and d["arms"] == source["arms"], "stage IDs")
        need((d["seed"], d["pairs"], d["cols"]) == (source["seed"], 3, list(COLS)), "stage design")
        need(
            all(
                len(cols) == len(COLS) and all(type(x) == int and x > 0 for x in cols)
                for *_, cols in d["data"]
            ),
            "stage times",
        )
        with redirect_stdout(StringIO()):
            readback(d, "base")
        total += len(d["data"])
    print(total, "separate stage decodes verified")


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
    scope(ids)
    stages()
    print(len(ids), "exact source arms", dict(counts))


if __name__ == "__main__":
    run()

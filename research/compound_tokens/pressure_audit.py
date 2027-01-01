"""Verify archived error, writer, growth and pressure evidence, including the failed attempts."""

from collections import Counter
from contextlib import redirect_stdout
from io import StringIO
import gzip
import json

import contention
import overlap
import prefix
import spill
from screen import need
from verify_guards import DATA, checked, audit, growth, transcript


def render(expected, function, *args):
    """Check a saved report without overwriting it."""
    s = StringIO()
    with redirect_stdout(s):
        function(*args)
    need(s.getvalue() == (DATA / expected).read_text(), expected)


def simultaneous(name, ids):
    """Preserve the original two-success requirement. Separately check every observed outcome."""
    path = DATA / (name + "-overlap.jsonl")
    with path.open() as f:
        pins = json.loads(next(f))
        need(all(ids[a] == v for a, v in pins.items()), "overlap IDs")
        names = list(pins)
        denied = Counter()
        total = Counter()
        for layout in "dj":
            label, bins = json.loads(next(f))
            need(
                label == layout
                and list(bins) == names
                and all(len(bytes.fromhex(v)) == 32 for v in bins.values()),
                "overlap builds",
            )
            for i, (file, t, cap) in enumerate(overlap.cases()):
                for who in names if i % 2 == 0 else names[::-1]:
                    row = json.loads(next(f))
                    need(row[:6] == [layout, file, t, cap, who, 0] and not row[7], "overlap trial")
                    statuses = {
                        4096: ["ok ok"],
                        1152: ["ok ok", "ok oom", "oom oom"],
                        200: ["oom oom"],
                    }
                    need(row[6] in statuses[cap], row)
                    if cap == 1152:
                        total[who] += 2
                        denied[who] += row[6].count("oom")
        need(not f.read() and set(total.values()) == {40}, "overlap coverage")
    print(
        name,
        "strict 1152 MiB",
        "FAILED" if sum(denied.values()) else "passed",
        "• refusals per 40",
        {a: denied[a] for a in names},
    )
    render(
        name + "-repeat-limit.txt",
        contention.summarize,
        DATA / (name + "-repeat-limit.jsonl"),
        path,
    )


def initial_failure(ids):
    """Verify the exact first failed call separately from the strict replication."""
    with (DATA / "c8-growth-first.jsonl").open() as f:
        pins = json.loads(next(f))
        need(
            list(pins) == ["base", "c8", "r1"] and all(ids[a] == v for a, v in pins.items()),
            "first failure IDs",
        )
        for label, i, who in [
            ("wd-256", 0, ["base", "c8", "r1"]),
            ("wd-256-prefix", 0, ["base", "c8", "r1"]),
            ("wd-256-prefix", 1, ["r1", "c8"]),
        ]:
            for a in who:
                result = (
                    prefix.SUCCESS
                    if label.endswith("-prefix")
                    else [0, 268385295, "capacity 268385618"]
                )
                if i == 1 and a == "c8":
                    result = prefix.REFUSED
                need(
                    json.loads(next(f)) == ["d", label, 4, 840, i, a, *result],
                    "first growth record",
                )
        need(not f.read(), "strict run did not stop at C8")
    print("c8 strict 840 MiB first attempt FAILED • D round 1, 4T, clean OutOfMemory")
    probes = []
    for file, seed, pairs in [("c8-prefix", 51608, 24), ("c8-spill", 61608, 4)]:
        path = DATA / (file + ".jsonl")
        with path.open() as f:
            h = json.loads(next(f))
        need((h["seed"], h["pairs"], h["pins"]) == (seed, pairs, pins), "replication recipe")
        probes.append(h["input"])
    need(probes[0] == probes[1], "prefix bytes differ")
    render("c8-prefix.txt", prefix.audit, DATA / "c8-prefix.jsonl", DATA / "c8-growth-first.sha256")
    render("c8-spill.txt", spill.audit, DATA / "c8-spill.jsonl")


def run():
    """Link all archived outcomes to the same measured source IDs as the timing comparison."""
    transcript()
    ids = {}
    for trial in DATA.glob("*-grid.jsonl.gz"):
        with gzip.open(trial, "rt") as f:
            for name, pin in json.loads(next(f))["ids"].items():
                need(ids.setdefault(name, pin) == pin, name)
    covered = Counter()
    totals = Counter()
    concurrent = {f"c{i}" for i in range(7, 14)}
    need(
        {p.name.split("-")[0] for p in DATA.glob("*-overlap.jsonl")} == concurrent,
        "overlap series",
    )
    for path in sorted(DATA.glob("*-guards.jsonl.gz")):
        name = path.name.split("-")[0]
        with gzip.open(path, "rt") as f:
            arms = json.loads(next(f))["arms"]
        need(all(ids[a] == v for a, v in arms.items()), "different guard source")
        outcome = checked(name, [a for a in arms if a not in ("base", name)])
        totals.update(audit(name, outcome))
        totals["growth"] += growth(name, outcome)
        covered.update(arms.keys())
        if name in concurrent:
            simultaneous(name, ids)
    need(len(ids) == 24 and set(covered) == set(ids), "missing guard source")
    need(all(n == 1 for a, n in covered.items() if a != "base"), "repeated source")
    need(covered["base"] == 10, "missing release control")
    need(
        totals == Counter(failures_recovered=3960, success=4752, clean_oom=594, growth=1188),
        "matrix counts",
    )
    print("Completed matrices on 23 variants and 10 release controls", dict(totals))
    initial_failure(ids)


if __name__ == "__main__":
    run()

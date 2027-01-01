"""Compare normalized direct functions from the unmodified generic consumer binaries."""

import json
from pathlib import Path
import sys

from direct_shape import digest, functions
from screen import need


def read(work):
    """Keep all functions including changed and missing entries, plus executable pins."""
    names = ["base", "r1", "c8", "c3", "c7"]
    rows = {}
    for a in names:
        p = work / "bin" / ("api-" + a + "-g")
        rows[a] = dict(
            ids=(work / "bin" / (a + ".id")).read_text().split(),
            sha256=digest(p),
            symbols=functions(p),
        )
    return rows


def compare(rows, ids, binaries):
    """Check coverage and report differences against the same release binary."""
    reference = rows["base"]["symbols"]
    need(set(rows) == {"base", "r1", "c8", "c3", "c7"}, "ordinary consumer set")
    for a, r in rows.items():
        key = "api-" + a + "-g"
        need(ids[a] == r["ids"] and r["sha256"] == binaries[key], key)
        symbols = r["symbols"]
        for name, (size, count, sha) in symbols.items():
            need(
                size > 0
                and count > 0
                and len(bytes.fromhex(sha)) == 32
                and "upigz::decode::direct::" in name,
                name,
            )
        diff = [
            k for k in sorted(set(symbols) | set(reference)) if symbols.get(k) != reference.get(k)
        ]
        changed = [
            "<upigz::decode::direct::DirectScratch>::tables_opt",
            "upigz::decode::direct::build_direct_lit",
            "upigz::decode::direct::build_direct_lit_slow",
        ]
        need(len(symbols) == 18 and diff == (changed if a in ("c3", "c7") else []), key)
        print(key, len(symbols), "direct listings, changed or missing", diff)
    need(rows["c3"]["symbols"] == rows["c7"]["symbols"], "negative G controls differ")


if __name__ == "__main__":
    print(json.dumps(read(Path(sys.argv[1]).resolve()), indent=2, sort_keys=True))

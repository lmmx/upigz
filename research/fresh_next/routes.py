"""Summarize native resources by observed split, with every process retained."""

from collections import defaultdict
import json
from pathlib import Path
from statistics import median
import sys

from selected import audit_native, signature, require


def spread(seq):
    """Return observed endpoints and the median, with no outlier filtering."""
    vals = list(seq)
    return [min(vals), median(vals), max(vals)]


def describe(d):
    """Keep old and new cut geometry separate, and W3 internals explicitly opaque."""
    _, groups = audit_native(d)
    out = []
    for (k, a), cases in sorted(groups.items()):
        name, t, chunk = a.split(":")
        if k not in ("wd-64", "wd-256", "heldout-docs", "binary") or int(t) not in (10, 20):
            continue
        known = name in ("po", "next")
        by_split = defaultdict(list)
        n = cases[0]["n"]
        pages = (n + 4095) // 4096
        for r in cases[1:]:
            require(not r["parity"], "unexpected consumer")
            by_split[signature(r) if known else None].append(r)
        rows = []
        for sig, measurements in sorted(by_split.items()):
            q = measurements[0]
            row = dict(
                reps=[r["rep"] for r in measurements],
                signature={
                    m: q[m] for m in ("path", "front", "eff", "chunks", "members", "fp", "spills")
                }
                if known
                else None,
                major=[r["major"] for r in measurements if r["major"]],
            )
            for field in (
                "life_fault",
                "api_fault",
                "peak_kib",
                "life_us_cpu",
                "api_us_cpu",
                "api_ns",
                "drop_ns",
            ):
                row[field] = spread(r[field] for r in measurements)
            row["life_ns"] = spread(r["api_ns"] + r["drop_ns"] for r in measurements)
            row["excess"] = [v - pages for v in row["life_fault"]]
            rows.append(row)
        require(sorted(i for r in rows for i in r["reps"]) == list(range(15)), "exclusion")
        out.append(
            dict(
                corpus=k,
                decoder=name,
                threads=int(t),
                requested_kib=int(chunk),
                n=n,
                nominal_pages=pages,
                by_split=rows,
                excess=spread(r["life_fault"] - pages for r in cases[1:]),
            )
        )
    require(len(out) == 23, "native coverage")
    return dict(columns="minimum, median, maximum", opaque_signature=None, results=out)


if __name__ == "__main__":
    print(json.dumps(describe(Path(sys.argv[1] if len(sys.argv) > 1 else "data/chosen")), indent=2))

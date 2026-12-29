"""Compare two already captured, structurally matched constructor/full screens."""

import json
import sys
from pathlib import Path

from paired import check

FIELDS = ("Ir", "Dw", "Bcm", "DLmr", "DLmw")
IDENTITY = (
    "arm",
    "cb",
    "key",
    "mode",
    "compressed",
    "bytes",
    "chunks",
    "literals",
    "cmd_bytes",
    "peak_token",
    "slot_capacity",
)


def measurements(d):
    """Read a complete pair of build and full observations for each cut."""
    points = {}
    for path in Path(d).glob("*.json"):
        r = json.loads(path.read_text())
        k = r["key"], r["cb"], r["mode"]
        check(r["exact"] is True and k not in points and r["arm"] == "next", str(path))
        points[k] = r
    check(len({r["binary"] for r in points.values()}) == 1, "missing or mixed build")
    check({k[2] for k in points} == {"full", "build"}, "missing stage")
    for (k, cb, mode), r in points.items():
        other = points[k, cb, "build" if mode == "full" else "full"]
        check(all(r[t] == other[t] for t in IDENTITY if t != "mode"), "stage mismatch")
    return points


def compare(d0, d1):
    """Print signed changes with the first build as denominator."""
    a, b = measurements(d0), measurements(d1)
    check(set(a) == set(b), "different cuts")
    print("file KiB scope Ir/B-before Ir/B-after", *(f"delta-{k}%" for k in FIELDS))
    for k in sorted(a):
        x, y = a[k], b[k]
        check(x["binary"] != y["binary"], "identical builds")
        check(all(x[t] == y[t] for t in IDENTITY), "different input, output or tokens")
        changes = [100 * (y[f] / x[f] - 1) for f in FIELDS]
        print(*k, *(f"{r['Ir'] / r['bytes']:.5f}" for r in (x, y)), *(f"{n:+.3f}" for n in changes))


if __name__ == "__main__":
    compare(*sys.argv[1:])

"""Weigh disassembly routes using exact counts from the two unmodified algorithms."""

from pathlib import Path
import argparse
import json
from screen import need, digest
from paths import PATHS, count
from hot_mix import NAMES

DATA = Path(__file__).parent / "data"
END8 = [0x182, 0x252, 0x354, 0x447, 0xC97]
EDGES = {
    "c8": [
        PATHS["c8", "batch"][1],
        [0x10D, *END8],
        [0x10D, 0x161, 0x1D7, *END8],
        [0x10D, 0x161, 0x1B2, 0xB12, 0xC97],
    ],
    "c12": [PATHS["c12", "batch"][1]] * 3 + [[0x21C, 0x2AC, 0xD0C]],
}


def report(work, arms, detail):
    """The route counts exclude special symbols, large runs, mid-refills and batch exits."""
    ref = None
    for a in arms:
        d = json.loads((work / "results" / (a + "-hot.json")).read_text())
        ids = (work / "bin" / (a + ".id")).read_text().split()
        need(d.pop("ids") == ids, "source identity")
        if ref is None:
            ref = d
        need(d == ref, "route frequencies")
        name = "api-" + a + "-d"
        binary = work / "bin" / name
        print(a, *ids, name, digest(binary))
        start = PATHS[a, "batch"][0]
        measures = []
        for index, taken in enumerate(EDGES[a]):
            print(NAMES[index], end=" ")
            measures.append(count(binary, "batch", start, taken, detail))
        print("file paths covered turns instructions jumps rsp_references")
        for f in ("wd-256", "silesia"):
            routes = [d[f][k][0] for k in NAMES[:4]]
            total = sum(d[f][k][0] for k in NAMES[4:])
            scaled = [
                sum(n * m for n, m in zip(routes, col, strict=True))
                for col in zip(*measures, strict=True)
            ]
            print(f, routes, sum(routes), total, *scaled)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("--arms", nargs="+", default=["c8", "c12"])
    p.add_argument("--detail", action="store_true")
    args = p.parse_args()
    report(args.work.resolve(), args.arms, args.detail)

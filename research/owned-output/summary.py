"""Summarize recorded observations. Run from repository root."""
from collections import defaultdict
import json
import os
from pathlib import Path
from statistics import median
import sys

data = Path(os.environ.get("OWNED_RESULTS", Path(__file__).parent / "data"))


def rows(name):
    for line in (data / (name + ".jsonl")).read_text().splitlines():
        yield json.loads(line)


def price():
    cells = defaultdict(list)
    for r in rows("price"):
        if r["i"] >= 0:
            cells[r["case"], r["w"], r["mode"]].append(r)
    print("case w mode n ms cpu_ms flt peakMiB capMiB alloc_us prep_ms spillMiB grow_ms copy_ms free_ms drop_ms")
    for key, group in cells.items():
        def fields(r):
            stitch = r.get("stitch", [])
            return [r["ns"]/1e6, r["cpu_ns"]/1e6, r["faults"], r["VmHWM"]/1024,
                    r["capacity"]/2**20, r["alloc"][0]/1e3, r.get("prep", [0,0])[1]/1e6,
                    sum(s[1] for s in stitch)/2**20,
                    *(sum(s[j] for s in stitch)/1e6 for j in (5, 6, 7)),
                    (r["incl_ns"]-r["ns"])/1e6]
        print(*key, len(group), *(round(median(col), 3) for col in zip(*map(fields, group))))


if __name__ == "__main__":
    globals()[sys.argv[1]]()

#!/usr/bin/env python3
"""What the i9 would save, by removing some of pass 1's misses and adding instructions.

    price.py BUNDLE COUNTS_DIR      an unpacked i9-timing bundle, and count's output as wd-256.json and silesia.json

A miss costs the slots the i9 lost to wrong guesses, shared among all the misses it counted. An added instruction costs one slot.
(C12's frozen forecast shared them among the simulated misses only, which leave out table building. So it is slightly kinder to C12.)
"""

import json
import lzma
import statistics
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import model  # noqa: E402
from causes import bound, rates  # noqa: E402
from measure import FILES  # noqa: E402

# C12's added instructions, millions, by its own published routes, scaled from those to every turn
C12 = {"wd-256": 435.54 / 0.8925, "silesia": 770.03 / 0.9290}
# The probe without the test, by Callgrind: millions of instructions added, and of misses removed
PROBE = {"wd-256": (3950.10 - 2156.33, 13.859 - 4.269), "silesia": (5895.76 - 3119.02, 15.542 - 2.166)}
BRANCHES = {"the literal tests": (0, 1, 2), "the copy's length": (9, 11, 13), "the copy's distance": (8, 10, 12), "the refill": (6, 7)}


def main():
    bundle, counts = Path(sys.argv[1]), Path(sys.argv[2])
    d = json.loads(lzma.open(bundle / "counters.json.xz").read())
    fit = model.Fit(model.evidence(bundle / "evidence"), [n for n, f in FILES.items() if f["role"] == "price"])
    cells = rates(d["workers"], d["groups"])
    for f in C12:
        c = json.loads((counts / f"{f}.json").read_text())
        now, folded = (sum(s["miss"]) for s in c["sims"][:2])
        for w in (4, 10):
            at = cells[f"{f}/stream/{w}"]["pass1"]
            cycles = statistics.median(r[6][str(model.ID["pass1"])][2] for r in d["workers"] if r[:3] == [f, "stream", w])
            b = bound(at)
            slots = b["slots_per_cycle"] * cycles / 1e6
            miss = b["bad_speculation"] * slots / (at["branch_misses"] * cycles / 1e6)
            base = fit.seconds(f, "stream", w, raw=True)

            def less(cut):
                return 100 * (1 - fit.seconds(f, "stream", w, raw=True, change={"pass1": 1 - cut}) / base)

            need = next(x / 1000 for x in range(1000) if less(x / 1000) >= 5)
            counted = at["branch_misses"] * cycles
            saves = (now - folded) / counted * b["bad_speculation"]
            print(f"{f}, {w} workers: {miss:.0f} slots a miss. 5% less wait needs {100 * need:.1f}% off pass 1")
            for name, which in BRANCHES.items():
                part = sum(c["sims"][0]["miss"][i] for i in which) / counted * b["bad_speculation"]
                print(f"  {name}: at most {less(part):.1f}% less wait")
            print(f"  C12: {less(saves):.1f}% before its cost, {less(saves - C12[f] / slots):.1f}% after. "
                  f"It may add {(saves - need) * slots / (c['turns'] / 1e6):.0f} instructions a turn, and adds {C12[f] / (c['turns'] / 1e6):.0f}")
            added, gone = PROBE[f]
            print(f"  No test at all: pass 1 takes {1 + (added - gone * miss) / slots:.2f} times as long")


if __name__ == "__main__":
    main()

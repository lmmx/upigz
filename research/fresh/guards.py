"""Display the entire contract screen, including unfavorable results.

No pooling across corpora or layouts for a decision.
"""

from pathlib import Path
from statistics import geometric_mean as gm

from score import interval, read

data, reps, arms = read(Path(__file__).parent / "data/breadth.jsonl")
assert reps == 4 and len(data) == 108 and arms == ["base", "hint"]
counts = [1, 2, 4, 6, 8, 10, 12, 16, 20]


def effect(k, idx):
    """Compute the paired interval for a single cell and metric."""
    groups = list(data[k].values())
    assert len(groups) == 4
    return interval([gm(x[idx] for x in g["hint"]) / gm(x[idx] for x in g["base"]) for g in groups])


def table(idx, title):
    """Write a grid with every tested cell."""
    print("## " + title + "\n")
    print("| Corpus | API | Layout | " + " | ".join(map(str, counts)) + " |")
    print("|---|---|---|" + "---:|" * len(counts))
    for name in ("wd-256", "silesia"):
        for api in ("fresh", "stream", "cli"):
            for layout in "DJ":
                row = []
                for t in counts:
                    m, lo, hi = effect((name, t, api, layout), idx)
                    row.append(f"{m:.3f}" + (" ↑" if lo > 1 else " ↓" if hi < 1 else ""))
                print("| " + " | ".join([name, api, layout, *row]) + " |")
    print()


print("""# Contract screen

[Raw vectors](breadth.jsonl) · [Full intervals, CPU, release, high-water memory and counters](breadth.txt)

Interior advice divided by the exact release. Each cell uses four mirrored pairs. Above one
is slower. Arrows mark pointwise 95% intervals excluding one. No multiplicity correction.
A wide interval is inconclusive. CLI measures the process. API measures the call.
Both layouts include the exact same one-worker direct source. The screen has little power
to distinguish small regressions or to establish equivalence.
""")
table(0, "Elapsed")
table(1, "CPU")
table(2, "Through release for fresh, same as elapsed otherwise")
print("## Slower wall intervals and large point estimates\n")
print(
    "Every lower wall limit above 1 or wall point estimate above 1.05 is listed. This is a descriptive index only.\n"
)
print("| Corpus | Workers | API | Layout | Wall [95%] | CPU [95%] |")
print("|---|---:|---|---|---:|---:|")
for k in sorted(data):
    w, c = effect(k, 0), effect(k, 1)
    if w[1] > 1 or w[0] > 1.05:
        print(
            "| "
            + " | ".join(map(str, k))
            + " | "
            + " | ".join(f"{m:.3f} [{lo:.3f}, {hi:.3f}]" for m, lo, hi in (w, c))
            + " |"
        )

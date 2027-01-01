"""Post-data sensitivities, not an i9 prediction interval or a promotion test."""

from pathlib import Path
from statistics import geometric_mean as gm
from score import interval, read

data = Path(__file__).parent / "data"
rows, _, _ = read(data / "confirm.jsonl")
size = 268385295 / 1e6
wall = size / 9.284
target = size / 11.0
cpu = 514.765
diff = cpu - 397.716
print("published_ms target_ms delta_ms time_fraction occupancy_fixed_cpu_ratio")
print(*(f"{x:.6f}" for x in [wall, target, wall - target, 1 - target / wall, target / wall]))
print(
    "Required proportional reduction of total CPU if unused ms fixed",
    round((wall - target) * 20 / cpu, 5),
)
print(
    "Required reduction in differential with 0.35 ms added idle",
    round((wall - target + 0.35) * 20 / diff, 5),
)
print(
    "layout reference metric lo ratio hi implied_differential_fraction fixed_occupancy_GBps fixed_idle_GBps added_idle_GBps"
)
for layout in "DJ":
    groups = rows["wd-256", 20, "fresh", layout]
    for ref in ("base", "dup"):
        for idx in [0, 1]:
            lohi = interval(
                [
                    gm(x[idx] for x in g["hint"]) / gm(x[idx] for x in g[ref])
                    for g in groups.values()
                ]
            )
            mid, lo, hi = lohi
            if idx == 0:
                print(layout, ref, "elapsed", *(f"{x:.5f}" for x in [lo, mid, hi]), "- - - -")
                continue
            saved_cpu = cpu * (1 - mid)
            ideal = wall * mid
            fixed = wall - saved_cpu / 20
            print(
                layout,
                ref,
                "CPU",
                *(
                    f"{x:.5f}"
                    for x in [
                        lo,
                        mid,
                        hi,
                        saved_cpu / diff,
                        size / ideal,
                        size / fixed,
                        size / (fixed + 0.35),
                    ]
                ),
            )

"""Post-decision scale test. No additional measurements or changes to the gate."""

from collections import defaultdict
from pathlib import Path
from statistics import median
from finish import calibrated, run

data = Path(__file__).parent / "data"
physical = {}
for line in (data / "i9.txt").read_text().splitlines()[1:]:
    f, n, m, _, wall, cpu, *_ = line.split()
    physical[f, int(n), m] = float(wall), float(cpu)
needed = float((data / "published.txt").read_text().splitlines()[-1].split()[1])
results = defaultdict(list)
free = []
for jobs, base, cpu, residual in calibrated("wd-256", 20, physical):
    # Counterfactual: free commit, byte reconstruction and all CRC service.
    # Leave the incremental fresh service and the entire first pass unchanged.
    span, _ = run(jobs, 20, [1, 0, 0, 0, 0, 1])
    free.append(base - span)
    for relief in (0, 45, 65, 85):
        costs = []
        for cut in range(61):
            alt, _ = run(jobs, 20, [1 - cut / 100, 1, 1, 1, 1, 1 - relief / 100])
            costs.append(base - alt - (0.35 if relief else 0))
        stable = 1 + max((i for i, v in enumerate(costs) if v < needed), default=-1)
        # Confirm endpoints at the chosen resolution. No monotonicity assumption.
        assert stable <= 60 and all(v >= needed for v in costs[stable:])
        if stable:
            assert costs[stable - 1] < needed
        first = next(i for i, v in enumerate(costs) if v >= needed)
        results[relief].append((first, stable, costs[0], costs[7], costs[10], costs[30]))

print("target saving ms", needed)
print("free commit, reconstruction and CRC ms min/median/max, crossings of", len(free))
print(*(f"{x:.4f}" for x in (min(free), median(free), max(free))), sum(x >= needed for x in free))
print(
    "relief_pct scenarios meet_without_first_pass_change earliest_median_pct stable_min_pct stable_median_pct stable_max_pct saved_ms_median_at_0_7_10_30_pct"
)
for relief, rows in results.items():
    first, stable, *v = zip(*rows)
    assert len(stable) == 54
    print(
        relief,
        len(rows),
        sum(x == 0 for x in first),
        median(first),
        min(stable),
        median(stable),
        max(stable),
        *(f"{median(x):.4f}" for x in v),
    )

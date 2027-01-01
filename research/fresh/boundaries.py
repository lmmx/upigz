"""Report absolute API costs with output release and later teardown separated."""

from pathlib import Path
from statistics import geometric_mean, median

from score import read

root = Path(__file__).parent / "data"
print(
    "experiment corpus workers layout arm n call_ms inclusive_ms cpu_ms release_ms teardown_ms faults max_peak_MiB"
)
for tag in ("ablation", "confirm", "disabled", "breadth"):
    rows, pairs, arms = read(root / (tag + ".jsonl"))
    for (name, t, mode, layout), groups in sorted(rows.items()):
        if mode != "fresh":
            continue
        for arm in arms:
            v = [sample for pair in groups.values() for sample in pair[arm]]
            assert len(v) == 2 * pairs
            values = [geometric_mean(x[j] for x in v) / 1e6 for j in (0, 2, 1)]
            values += [
                median(x[2] - x[0] for x in v) / 1e6,
                median(x[5] for x in v) / 1e6,
                median(x[4] for x in v),
                max(x[3] for x in v) / 1024,
            ]
            print(tag, name, t, layout, arm, len(v), *(f"{x:.4f}" for x in values))

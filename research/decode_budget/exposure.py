"""Apply the pre-specified sensitivity analysis to the mirrored service probe."""

import csv
import json
import statistics as st
from pathlib import Path

from price import estimate


HERE = Path(__file__).resolve().parent / "evidence"
KEYS = ("p1", "pass", "replay", "head", "crc", "combine")


def paired(corpus):
    """Estimate stage ratios after matching the exact chunk and token sequences."""
    invariant = {}
    work = {}
    for arm in ("base", "ship"):
        obs = {}
        for run in (1, 2):
            with (HERE / f"{corpus}-{arm}-m{run}.csv").open() as src:
                for row in csv.DictReader(src):
                    key = int(row["chunk"])
                    signature = tuple(int(row[k]) for k in ("out", "lits", "cmds", "markers"))
                    assert signature == invariant.setdefault(key, signature)
                    obs.setdefault(key, []).append([int(row[k + "_ns"]) for k in KEYS])
        assert set(obs) == set(range(len(invariant)))
        assert all(len(rows) == 10 for rows in obs.values())
        work[arm] = [[st.median(col) / 1e6 for col in zip(*obs[k])] for k in range(len(invariant))]
    sums = {arm: list(map(sum, zip(*rows))) for arm, rows in work.items()}
    ratios = [b / a for a, b in zip(sums["base"], sums["ship"])]
    report = {
        "chunks": len(invariant),
        "out": sum(row[0] for row in invariant.values()),
        "columns": KEYS,
        "sum_of_chunk_medians_ms": sums,
        "ratios": ratios,
    }
    if corpus == "wd-256":
        phys = json.loads((HERE / "physical.json").read_text())
        costs = [r[:4] + r[-1:] for r in work["base"]]
        a, b, c = ratios[:3]
        variants = {
            "p1": [a, 1, 1],
            "pass": [1, b, 1],
            "replay": [1, 1, c],
            "both_copies": [a, 1, c],
            "full": [a, b, c],
            "half": [(1 + x) / 2 for x in (a, b, c)],
            "one_third": [(2 + x) / 3 for x in (a, b, c)],
        }
        report["saved_ms_min_median_max"] = estimate(costs, phys, variants)
    return report


if __name__ == "__main__":
    print(json.dumps({c: paired(c) for c in ("wd-256", "silesia")}, indent=2))

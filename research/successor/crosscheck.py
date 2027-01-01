"""Rebuild each ratio from paired geometric means without importing either scorer."""

from collections import defaultdict
from pathlib import Path
import json
import math

# scipy.stats.t.ppf(0.975, df), SciPy 1.17.0. The original VM scripts use a
# three-decimal table. A cross-check with more digits does not change its rule.
t95 = {
    5: 2.5705818356363146,
    7: 2.364624251592784,
    11: 2.200985160091639,
    15: 2.131449545559776,
    23: 2.0686576104190486,
}
data = Path(__file__).resolve().parent / "data"


def paired(batches, arm, col, quantile):
    """Compute one log ratio of geometric means for each whole mirrored pair."""

    def center(batch, name):
        left, right = [v[col] for k, v in batch if k == name]
        return math.sqrt(left * right)

    logs = [math.log(center(b, arm) / center(b, "base")) for b in batches]
    n = len(logs)
    mu = math.fsum(logs) / n
    error = math.sqrt(math.fsum((x - mu) ** 2 for x in logs) / (n * (n - 1)))
    return [math.exp(mu + s * quantile * error) for s in (0, -1, 1)]


def records(name):
    """Read a single stream of archived observations."""
    return map(json.loads, (data / name).read_text().splitlines())


def cells():
    """Separate the History launcher records from the qualification-driver records."""
    for tag in ("root", "packet", "combo", "confirm", "emit"):
        rows = records(tag + ".jsonl")
        count = next(rows)["pairs"]
        grouped = defaultdict(list)
        for row in rows:
            if isinstance(row, list):
                key, i, _, arm, vector = row
                grouped[tuple(key), i].append((arm, vector))
            elif "scores" in row:
                key = tuple(row["cell"])
                batches = [grouped[key, i] for i in range(count)]
                for arm, scores in row["scores"].items():
                    for i, field in enumerate(
                        ("call", "lifetime", "lifetime_cpu", "peak", "minflt")
                    ):
                        yield tag, key, batches, arm, i, field, scores[field]
    grouped = defaultdict(list)
    for row in records("samples.jsonl"):
        if isinstance(row, list):
            grouped[tuple(row[0])].append(row[1])
        elif "scores" in row:
            key = tuple(row["cell"])
            for i, field in enumerate(("wall", "drop", "cpu", "rss")):
                yield "breadth", key, grouped[key], "cand", i, field, row["scores"][field]


def validate():
    """Check rounding error and report any change in a comparison with parity."""
    gaps = []
    near = []
    for tag, key, batches, arm, i, field, saved in cells():
        q = t95[len(batches) - 1]
        registered = paired(batches, arm, i, round(q, 3))
        assert [round(z, 5) for z in registered] == saved, (tag, key, arm, field)
        full = paired(batches, arm, i, q)
        gaps.append(max(abs(r - v) for r, v in zip(saved, full, strict=True)))
        if any((r > 1) != (v > 1) for r, v in zip(saved, full, strict=True)):
            near.append((tag, key, arm, field))
            print("Rounding at parity", key, field, saved, [round(z, 8) for z in full])
    assert len(gaps) == 350
    assert near == [("breadth", ("wd-256", "fresh", 1), "cand", "rss")]
    print(len(gaps), "ratios with limits verified. Maximum absolute change", round(max(gaps), 8))
    for item in records("flags.log"):
        batches = item["rows"]
        for arm in ("cand", "dup"):
            r = paired(batches, arm, 0, t95[len(batches) - 1])
            print("Recheck", item["cell"], arm, [round(z, 8) for z in r])


if __name__ == "__main__":
    assert __debug__
    validate()

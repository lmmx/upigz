"""Re-score the screens and all ordinary and control guard measurements."""

from pathlib import Path
from random import Random
import json
import sys

here = Path(__file__).resolve().parent
data = here / "data"
tools = Path(sys.argv[1])
sys.path.insert(0, str(tools / "research/decode_budget"))
from screen import score


def screen(path):
    """Check the corpus cells and mirrored observations against the saved seed."""
    rows = list(map(json.loads, path.read_text().splitlines()))
    meta = rows.pop(0)
    assert meta["cpus"] == [0, 1, 2, 3]
    rng = Random(meta["seed"])
    cells = {}
    while isinstance(rows[0], dict) and "check" in rows[0]:
        r = rows.pop(0)
        *cell, name = r["check"]
        assert r["equal"] and len(meta["hashes"][name + "-" + cell[-1]]) == 64
        cells.setdefault(tuple(cell), []).append(name)
    it = iter(rows)
    for key, names in cells.items():
        assert names[0] == "base"
        if "dup" in next(
            r["scores"] for r in rows if isinstance(r, dict) and tuple(r["cell"]) == key
        ):
            names.append("dup")
        points = {name: [] for name in names}
        for i in range(meta["pairs"]):
            order = names.copy()
            rng.shuffle(order)
            for j, arm in enumerate(order + order[::-1]):
                k, x, y, a, vals = next(it)
                assert (tuple(k), x, y, a) == (key, i, j, arm)
                assert 0 < vals[0] <= vals[1] and len(vals) == 5 and min(vals[2:]) > 0
                points[a].append(vals)
        summary = next(it)
        assert tuple(summary["cell"]) == key and summary["scores"] == score(points)
        for a, z in summary["scores"].items():
            print(path.stem, *key, a, *z["call"], z["lifetime_cpu"][0], z["peak"][0])
    assert next(it, None) is None


if __name__ == "__main__":
    assert __debug__
    for p in sorted(data.glob("*.jsonl")):
        if p.name not in ("samples.jsonl", "checks.jsonl"):
            screen(p)

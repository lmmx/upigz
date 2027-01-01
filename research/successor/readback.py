"""Recompute the updated exposure and check every archived forecast as a subset."""

from pathlib import Path
from statistics import median
import subprocess
import sys
import json

here = Path(__file__).parent
data = here / "data"


def estimate(*scales):
    """Compute physical scenarios without reading VM wall-clock results."""
    return json.loads(
        subprocess.check_output([sys.executable, here / "price.py", sys.argv[1], *map(str, scales)])
    )


def check(want, observed):
    """Check the values of a frozen subset even when later variants have been added."""
    if isinstance(want, dict):
        for k, v in want.items():
            check(v, observed[k])
    else:
        assert want == observed


def ratios():
    """Use separately matched first-pass and replay services. Leave all other work unchanged."""
    rows = {"base": [], "combo": []}
    for line in (data / "confirm-stages.txt").read_text().splitlines():
        if line.endswith(" silesia"):
            break
        if line.endswith(" wd-256"):
            arm = line.split()[0]
        elif line.startswith("round"):
            rows[arm].append(json.loads(line.split("stages ")[1]))
    assert len(rows["base"]) == len(rows["combo"]) == 10
    return [
        median(x[i] for x in rows["combo"]) / median(x[i] for x in rows["base"]) for i in (0, 2)
    ]


if __name__ == "__main__":
    assert __debug__
    for name in ["forecast", "packet-model", "broadcast-model"]:
        check(json.loads((data / (name + ".json")).read_text()), estimate())
    check(json.loads((data / "root-model.json").read_text()), estimate(233.163 / 200.231))
    check(json.loads((data / "emit-model.json").read_text()), estimate(0.88, 0.866))
    p, r = ratios()
    print("P1", p, "replay", r)
    score = estimate(p, r)
    check(json.loads((data / "updated.json").read_text()), score)
    for key, record in score.items():
        if key == "service_ms":
            continue
        wall = record["wall_ms"]
        delta = record["ranges"]["measured"]
        print(
            key,
            "saved ms",
            delta,
            "ratio",
            round(1 - delta[1] / wall, 4),
            "GB/s",
            round(268.385295 / (wall - delta[1]), 3),
            "target share",
            round(delta[1] / record["target_delta_ms"], 3),
        )

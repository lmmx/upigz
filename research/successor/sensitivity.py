"""Test transfer sensitivity against the stored stage blocks and a service grid."""

import json
from pathlib import Path
from statistics import median
import sys

from readback import ratios


data = Path(__file__).resolve().parent / "data"


def blocks():
    """Keep the two forward and reverse comparisons in their original order."""
    stages = []
    arms = []
    for line in (data / "confirm-stages.txt").read_text().splitlines():
        if line.endswith(" silesia"):
            break
        if line.endswith(" wd-256"):
            stages.append([])
            arms.append(line.split()[0])
        elif line.startswith("round "):
            assert int(line.split(",")[0].split()[-1]) == len(stages[-1]) + 1
            stages[-1].append(json.loads(line.split("stages ")[1]))
    assert arms == ["base", "combo", "combo", "base"]
    assert all(len(block) == 5 for block in stages)
    return stages


def effect(x, y):
    """Calculate the first-pass and replay service ratios for these blocks."""
    return [median(b[i] for b in y) / median(a[i] for a in x) for i in (0, 2)]


def scenarios(schedule, tools, record):
    """Use the same accepted cases as the original 16-worker projection."""
    work = schedule.services(tools / "evidence/wd-256-ship-m1.csv")
    sums = [sum(xs) for xs in zip(*work, strict=True)]
    wall = record["wall_ms"]
    cases = []
    for active in record["active"]:
        for fraction in (0.83, 0.91, 0.96):
            for pressure in (0.9, 1, 1.2):
                scale = (
                    wall * active * fraction / (sums[0] + sums[1] + pressure * sums[2] + sums[4])
                )
                adjusted = [
                    [x * scale * (pressure if i in (2, 3) else 1) for i, x in enumerate(row)]
                    for row in work
                ]
                for assist in (False, True):
                    t, _ = schedule.run(adjusted, 16, [1, 1, 1], assist)
                    if t <= wall:
                        cases.append((adjusted, assist, t))
    assert len(cases) == record["cases"]
    return cases


def analyze(schedule, tools):
    """Report original projections, order split, deletion checks and frontier."""
    record = json.loads((data / "updated.json").read_text())["16"]
    wall, target = record["wall_ms"], record["target_delta_ms"]
    cases = scenarios(schedule, tools, record)
    a, b, c, d = blocks()
    p, r = effect(a + d, b + c)
    assert [p, r] == ratios()

    def project(first_pass, replay):
        savings = [
            t - schedule.run(work, 16, [first_pass, 1, replay], assist)[0]
            for work, assist, t in cases
        ]
        return {
            "first_pass": round(first_pass, 6),
            "replay": round(replay, 6),
            "saved_ms": [round(f(savings), 4) for f in (min, median, max)],
            "median_GBps": round(268.385295 / (wall - median(savings)), 4),
            "at_least_5pct": sum(t >= 0.05 * wall for t in savings),
            "at_least_12GBps": sum(t >= target for t in savings),
        }

    result = {
        "cases": len(cases),
        "target_ms": target,
        "complete": project(p, r),
        "first_two_blocks": project(*effect(a, b)),
        "last_two_blocks": project(*effect(d, c)),
        "omit_corresponding_rounds": [],
    }
    assert result["complete"]["saved_ms"] == record["ranges"]["measured"]
    for i in range(5):
        small = [block[:i] + block[i + 1 :] for block in (a, b, c, d)]
        result["omit_corresponding_rounds"].append(
            project(*effect(small[0] + small[3], small[1] + small[2]))
        )
    grids = {
        "p1_alone": [project(1 - i / 100, 1) for i in range(31)],
        "p1_with_observed_replay": [project(1 - i / 100, r) for i in range(31)],
        "replay_with_observed_p1": [project(p, 1 - i / 100) for i in range(71)],
    }
    for n in (10, 12, 13, 14, 15, 16, 18):
        assert (
            grids["p1_with_observed_replay"][n]["saved_ms"]
            == record["ranges"][f"p1_{n}_with_replay"]
        )
    result["grids"] = grids
    return result


if __name__ == "__main__":
    assert __debug__
    path = Path(sys.argv[1])
    sys.path.insert(0, str(path))
    import price as schedule

    assert Path(schedule.__file__).resolve() == (path / "price.py").resolve()
    print(json.dumps(analyze(schedule, path), indent=2))

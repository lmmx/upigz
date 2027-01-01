"""Trace the chain that sets the final timestamp in the frozen event model."""

import json
import math
from pathlib import Path
from statistics import median
import sys

from readback import ratios

data = Path(__file__).resolve().parent / "data"
stages = ("first_pass", "handoff", "worker_replay", "head_replay", "combine", "write")


class Clock(float):
    """Carry a breakdown of elapsed time through the unmodified scheduler.

    Comparisons and heap order are those of the scalar clock. Adding service to
    a timestamp extends the chain ending there. max retains the chosen chain,
    including the original tie break. The only nonzero scalar add is the
    scheduler's one microsecond cost per worker write.
    """

    def __new__(cls, value, costs):
        """Keep the same floating-point value for all scheduler comparisons."""
        result = super().__new__(cls, value)
        result.costs = tuple(costs)
        return result

    @classmethod
    def service(cls, value, index):
        """Attribute one service duration to a single stage."""
        return cls(value, (value if i == index else 0 for i in range(len(stages))))

    def __mul__(self, factor):
        """Apply a service ratio before dispatch."""
        return Clock(float(self) * factor, (x * factor for x in self.costs))

    def __add__(self, other):
        """Append service to the timestamp of the event that enabled dispatch."""
        if not isinstance(other, Clock):
            assert other in (0, 0.001)
            other = self.service(other, 5)
        return Clock(
            float(self) + float(other),
            (a + b for a, b in zip(self.costs, other.costs, strict=True)),
        )

    __radd__ = __add__


def charge(schedule, adjusted, threads, speeds, assist):
    """Check every annotated event run against the original scalar final time and head count."""
    stamped = [[Clock.service(x, i) for i, x in enumerate(row)] for row in adjusted]
    end, heads = schedule.run(stamped, threads, speeds, assist)
    assert (end, heads) == schedule.run(adjusted, threads, speeds, assist)
    assert math.isclose(sum(end.costs), end, abs_tol=1e-10)
    return end


def trace(schedule, work, threads, record):
    """Rebuild exactly the cases used for the saved prediction and its service readback."""
    wall = record["wall_ms"]
    p, r = ratios()
    sums = [sum(xs) for xs in zip(*work, strict=True)]
    rows = []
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
                    before = charge(schedule, adjusted, threads, [1, 1, 1], assist)
                    if before > wall:
                        continue
                    after = charge(schedule, adjusted, threads, [p, 1, r], assist)
                    row = dict(residual_ms=wall - before, measured=before - after)
                    for label, end in (("base", before), ("candidate", after)):
                        for k, v in zip(stages, end.costs, strict=True):
                            row[label + "_" + k] = v
                        row[label + "_replay"] = end.costs[2] + end.costs[3]
                        row[label + "_path"] = float(end)
                    # Counterfactual only. Keep the baseline chain fixed and
                    # compare with the fully rescheduled response in this case.
                    row["frozen_path_saved"] = before.costs[0] * (1 - p) + row["base_replay"] * (
                        1 - r
                    )
                    row["change_due_to_path_switch"] = row["measured"] - row["frozen_path_saved"]
                    rows.append(row)
    assert len(rows) == record["cases"]
    summary = {k: [round(f(x[k] for x in rows), 4) for f in (min, median, max)] for k in rows[0]}
    for key in ("residual_ms", "measured"):
        assert summary[key] == record["ranges"][key]
    return summary


if __name__ == "__main__":
    assert __debug__
    tools = Path(sys.argv[1])
    sys.path.insert(0, str(tools))
    import price as schedule

    assert Path(schedule.__file__).resolve() == (tools / "price.py").resolve()
    work = schedule.services(tools / "evidence/wd-256-ship-m1.csv")
    scenarios = json.loads((data / "updated.json").read_text())
    print(
        json.dumps({t: trace(schedule, work, t, scenarios[str(t)]) for t in (10, 16, 20)}, indent=2)
    )

"""Independent CP64 CPU fixture review. Never launches a measurement."""

import copy
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from test_protocol import MS, REVISION, fixture, p

MACHINERY = "ccb11d5b213bb4268e4c02d377e051f8ba111cbddd490069d081dc834a38e6ca"


def review():
    """Verify the complete synthetic pass and independently perturb six CPU conditions."""
    p.require(p.digest() == MACHINERY, "this review covers CP64 only")
    controls = [c for c in p.proposal() if c.family == "cpu"]
    p.require(
        {(c.mode, c.n, c.k, c.count, c.arms()) for c in controls}
        == {
            ("yield" if n else "raw", n, it, waves, "ABEX")
            for n in (0, 1, 4)
            for it, waves in ((131072, 64), (2097152, 16))
        },
        "scope",
    )
    meta, original = fixture()
    observed = 0
    for c in controls:
        for arm in c.arms():
            observed += sum(len(row) == 8 and row[1:3] == [c.key(), arm] for row in original)
    p.require(observed == 576, "coverage")
    baseline = p.validate(meta, original, REVISION, MACHINERY)
    p.require(
        baseline["quality_pass"] and baseline["status"] == "HOLD" and baseline["release"] is False,
        "positive fixture",
    )
    for key in ("calibration", "paired"):
        p.require(baseline[key] and not any("cpu/" in k for k in baseline[key]), "control escaped")

    def change(n, arm, mutate, reason, structural=False):
        edited = list(original)
        case = next(c for c in controls if c.n == n and c.k == 131072)
        hits = 0
        for i, row in enumerate(original):
            if len(row) == 8 and row[1:3] == [case.key(), arm]:
                edited[i] = copy.deepcopy(row)
                mutate(edited[i][6], row[0])
                hits += 1
        p.require(hits == 24, "expected series")
        try:
            result = p.validate(meta, edited, REVISION, MACHINERY)
        except ValueError as exc:
            p.require(structural and reason in str(exc), str(exc))
            return
        p.require(
            not structural
            and not result["quality_pass"]
            and result["calibration"] == result["paired"] == {}
            and any(reason in s for s in result["failures"]),
            reason,
        )

    def observer(r, block):
        r["wall"] = r["mono"] = int(MS * 1.16)

    def precision(r, block):
        r["wall"] = r["mono"] = MS + (90000 if block % 2 else -90000)
        # Keep the synthetic per-wave span within both enclosing walls.
        r["spans"] = [13500] * r["jobs"]
        r["loops"] = sum(r["spans"])

    def missing(r, block):
        r["cpu"] = r["usage"] = 2 * MS

    def stale(r, block):
        if block == 0:
            r["leave"][0] += r["cpu"]

    def issuer(r, block):
        r["issuer"] = r["cpu"] + 1

    def overlap(r, block):
        r["entry"][1] -= 1
        r["threads"] += 1

    change(4, "E", observer, "wall observer")
    change(4, "B", precision, "wall A/A precision")
    change(4, "A", missing, "loops coverage")
    change(4, "E", stale, "exit accounting")
    change(4, "A", issuer, "issuer accounting", structural=True)
    change(0, "X", overlap, "overlapping caller", structural=True)
    print("CP64 HOLD, 576 CPU fixtures, six mutation checks")


if __name__ == "__main__":
    review()

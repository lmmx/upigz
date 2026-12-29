"""Offline tests, including independent replay of both VM studies."""

import copy
from collections import Counter
import json
import unittest

if __package__:
    from . import cross, cross_score, score, trains, trial
else:
    import cross
    import cross_score
    import score
    import trains
    import trial


def synthetic(cell):
    """Build an exact-work synthetic row with nested process and worker clocks."""
    arm, obs, iterations, waves, n = cell
    width = max(1, n)
    count = width * waves
    measured = obs in ("both", "exit")
    entry = [5000 if obs == "both" else 0] * count
    leave = [1005000 if measured else 0] * count
    cpu = 1025000 * count
    return dict(
        wall=1200000 * waves,
        mono=1200000 * waves,
        cpu=cpu,
        usage=cpu,
        minor=1,
        major=0,
        voluntary=count,
        involuntary=0,
        issuer=10000 * count if n else cpu - 1000,
        loops=1000000 * count,
        threads=1000000 * count if obs == "both" else 0,
        product=pow(3, iterations * 4, 1 << 64),
        jobs=count,
        parked=count if arm == "park" else 0,
        spans=[1000000] * count,
        entry=entry,
        leave=leave,
        processors=list(range(width)) * waves,
    )


def panel(study):
    """Return a complete quality-passing panel of invented counters."""
    return {
        cell: [dict(synthetic(cell), child=100000000) for _ in range(24)] for cell in study.cells()
    }


class TestExperiment(unittest.TestCase):
    """Exercise the grouped launch controls and their frozen gates."""

    def test_schedule(self):
        """Require complete mirrored orders and disjoint study cells."""
        self.assertTrue(set(trial.cells()).isdisjoint(trains.cells()))
        for protocol, total in [(trial, 76), (trains, 24)]:
            cells = set(protocol.cells())
            self.assertEqual(len(cells), total)
            for b in range(0, 24, 2):
                order = protocol.order(b)
                self.assertEqual(order, protocol.order(b + 1)[::-1])
                self.assertEqual(set(order), cells)
                self.assertEqual(len(order), total)
                if protocol is trains:
                    for j in range(0, total, 4):
                        self.assertEqual(len({(c[0], *c[2:]) for c in order[j : j + 4]}), 1)

    def test_schema_and_corruption(self):
        """Reject wrong counters, aliases, observer modes and impossible occupancy."""
        cell = ("park", "both", trial.SHORT, 2, 4)
        row = synthetic(cell)
        args = (*cell, [0, 1, 2, 3])
        trial.validate(row, *args)
        for field in trial.SCALARS + trial.ARRAYS:
            bad = copy.deepcopy(row)
            if field in trial.ARRAYS:
                bad[field][0] = False
            else:
                bad[field] = True
            with self.subTest(field=field), self.assertRaises(ValueError):
                trial.validate(bad, *args)
        for bad in (
            dict(row, mono=1),
            dict(row, major=1),
            dict(row, loops=row["loops"] + 1),
            dict(row, jobs=7),
            dict(row, product=2),
            dict(row, leave=[0] * 8),
            dict(row, threads=1),
            dict(row, processors=[0] * 8),
            dict(row, entry=[]),
            dict(row, usage=0),
            dict(row, parked=7),
            dict(row, extra=0),
        ):
            with self.assertRaises(ValueError):
                trial.validate(bad, *args)
        with self.assertRaises(ValueError):
            trial.validate(row, *cell, [0, 1, 2, 2])

    def test_caller_never_double_counted(self):
        """Test interval coverage without adding the issuer to itself."""
        cell = ("raw", "both", trial.LONG, 2, 0)
        row = synthetic(cell)
        trial.validate(row, *cell, [0])
        self.assertFalse(score.quality(cell, [row] * 24)[0])
        bad = dict(row, issuer=row["threads"] - 1)
        self.assertIn("issuer_below_loop_sum", score.quality(cell, [bad] + [row] * 23)[0])

    def test_measured_exit_and_coverage(self):
        """Distinguish residual, busy-span and elapsed-clock failures."""
        cell = ("yield", "exit", trial.SHORT, 2, 4)
        row = synthetic(cell)
        trial.validate(row, *cell, [0, 1, 2, 3])
        missing = dict(row, cpu=4000000, usage=4000000)
        failures, _ = score.quality(cell, [missing] * 24)
        self.assertEqual(failures, ["coverage", "process_below_exit_sum"])
        bad = dict(row, mono=row["wall"] * 2)
        self.assertIn("clocks", score.quality(cell, [bad] + [row] * 23)[0])

    def test_frozen_limits(self):
        """Exercise the exact MAD, split and joint accounting boundaries."""
        self.assertFalse(score.stability([85000, 115000] * 12)[0])
        self.assertTrue(score.stability([84999, 115001] * 12)[0])
        self.assertTrue(score.stability([89999] * 12 + [110001] * 12)[0])
        self.assertTrue(score.stability([89999, 89999, 110001, 110001] * 6)[0])
        cell = ("yield", "plain", trial.SHORT, 2, 4)
        row = synthetic(cell)
        bad = dict(row, usage=row["usage"] * 2)
        self.assertFalse(score.quality(cell, [bad] * 2 + [row] * 22)[0])
        self.assertEqual(score.quality(cell, [bad] * 3 + [row] * 21)[0], ["accounting"])

    def test_precision_and_failure_attribution(self):
        """Refuse imprecision even when the median ratio is exactly one."""
        data = panel(trains)
        self.assertFalse(any(r[0] for r in score.score(data, trains)[1]))
        cell = ("yield", "replica", trial.SHORT, 64, 4)
        for j, r in enumerate(data[cell]):
            # The median ratio is 1. A/A precision must still refuse.
            r["wall"] = r["mono"] = r["wall"] * (90 if j % 2 else 110) // 100
        files, ranking = score.score(data, trains)
        self.assertIn(b"wall_precision", files["train-controls.tsv"])
        self.assertEqual(ranking[-1], (1, 0, "yield"))

    def test_replay(self):
        """Check frozen evidence and recompute every summary."""
        for study, source, stamp in (
            (trial, score.EVIDENCE, "vm.sha256"),
            (trains, score.TRAIN_EVIDENCE, "trains.sha256"),
        ):
            self.assertEqual(trial.digest(source), (trial.HERE / stamp).read_text().strip())
            data, _, _ = score.read(source, study)
            files, _ = score.score(data, study)
            self.assertEqual(len(data), len(list(study.cells())))
            for path, content in files.items():
                self.assertEqual(content, (trial.HERE / path).read_bytes())


class TestCrossover(unittest.TestCase):
    """Verify the order comparison and nested process accounting."""

    def test_balanced_orders(self):
        """Check Williams position and immediate-predecessor balance."""
        for block in range(0, 24, 2):
            self.assertEqual(cross.order(block), cross.order(block + 1)[::-1])
            for cell in cross.CELLS:
                arms = cross.pattern(block, cell)
                self.assertEqual(arms, cross.pattern(block + 1, cell)[::-1])
                self.assertEqual(Counter(arms), {k: 8 for k in cross.ARMS})
                if cell[0] == "grouped":
                    self.assertTrue(all(len(set(arms[j : j + 8])) == 1 for j in range(0, 32, 8)))
                else:
                    edges = Counter(arms[j : j + 2] for j in range(32) if j % 4 < 3)
                    self.assertEqual(
                        edges, {a + b: 2 for a in cross.ARMS for b in cross.ARMS if a != b}
                    )
                    for col in range(4):
                        self.assertEqual(Counter(arms[col::4]), {k: 2 for k in cross.ARMS})

    def test_nested_accounts(self):
        """Reject missing CPU at the whole process and at a single worker."""
        cell = cross.CELLS[0]
        pattern = cross.pattern(0, cell)
        windows = [
            synthetic(("yield", {"E": "exit", "X": "both"}.get(a, "plain"), cell[1], cell[2], 4))
            for a in pattern
        ]
        outer = {k: sum(r[k] for r in windows) for k in ("wall", "mono", "cpu", "usage", "major")}
        raw = [0, cell, pattern, outer["mono"], outer["cpu"], [0, 0], [0, 0], windows + [outer]]
        by_arm, _ = cross_score.parse(raw, 0, cell, range(4))
        self.assertEqual(
            cross_score.total(by_arm["X"])["threads"], 8 * windows[pattern.index("X")]["threads"]
        )
        outer["cpu"] -= 1
        with self.assertRaisesRegex(ValueError, "containment"):
            cross_score.parse(raw, 0, cell, range(4))
        outer["cpu"] += 1
        windows[pattern.index("E")]["leave"][0] += outer["cpu"]
        with self.assertRaisesRegex(ValueError, "window exit residual"):
            cross_score.parse(raw, 0, cell, range(4))

    def test_replay(self):
        """Check frozen evidence and recompute every summary."""
        self.assertEqual(
            trial.digest(cross_score.DATA), (trial.HERE / "cross.sha256").read_text().strip()
        )
        report = cross_score.assess(cross_score.read(cross_score.DATA))
        self.assertEqual(report, json.loads((trial.HERE / "cross-report.json").read_text()))


if __name__ == "__main__":
    unittest.main()

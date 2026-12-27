import math
import unittest
from collections import Counter, defaultdict

from .design import M0, REPEATS, STREAM, STUDIES, Cell, experiment, physical
from .uncertainty import A, ABSTAIN, B, FLOOR, contrast, direction, interval, quantile
from .validate_vm import cells, command, repetitions, schedule, valid_result


class BandTests(unittest.TestCase):
    groups = {"frequency": [1, 2], "diagnostic": [3]}

    def test_units_and_equality(self):
        self.assertEqual(direction(1., 1.2), ABSTAIN)
        self.assertEqual(direction(.7, 1.), ABSTAIN)
        self.assertEqual(direction(1.00001, 1.1), A)
        self.assertEqual(direction(.7, .8), B)
        for lo, hi in ((-1, 1), (2, 1), (0, 0), (.9, math.inf), (.8, math.nan)):
            with self.assertRaises(ValueError):
                direction(lo, hi)
        self.assertEqual(quantile([0, 2, 3, 8, 9], .25), 2)
        self.assertEqual(quantile([4, 2], .5), 3)

    def test_paired_common_and_differential(self):
        base = [100, 200, 50, 1]
        b = [125, 250, 62.5, 10000]
        band = contrast(base, b, self.groups)
        self.assertAlmostEqual(band["central"], 1.25)
        self.assertAlmostEqual(band["low"], (1-FLOOR)*1.25)
        self.assertEqual(band["verdict"], A)
        self.assertEqual(band["components"]["frequency"], 0.)
        self.assertNotIn("diagnostic", band["components"])
        inverse = contrast(b, base, self.groups)
        self.assertEqual(inverse["verdict"], B)
        self.assertAlmostEqual(inverse["high"], 1/band["low"])
        self.assertEqual(contrast(base, [125, 160, 62.5, 1], self.groups)["verdict"], ABSTAIN)
        self.assertEqual(contrast(base, base, self.groups)["verdict"], ABSTAIN)
        self.assertGreater(interval(b, self.groups)["high"], 200)
        self.assertEqual(contrast([100], [108], {})["verdict"], ABSTAIN)
        with self.assertRaises(ValueError):
            contrast([1], [1, 2], {})
        with self.assertRaises(ValueError):
            interval([1, 0., 1., 1.], self.groups)


class DesignTests(unittest.TestCase):
    def test_same_inputs(self):
        base = physical()
        for study, n, copies in zip(STUDIES[1:], (1728, 2112), (576, 288), strict=True):
            series = list(schedule(study))
            self.assertEqual(len(series), n)
            self.assertEqual(sum(r["aa"] for r in series), copies)
            self.assertTrue(experiment(study).cells.isdisjoint(experiment("vm").cells))
            for c in cells(study):
                self.assertLessEqual(c.t, 4)
                args = command("child", c, False, "path", 100, False, study)
                self.assertEqual(args[-4:], [str(c.t), str(c.kib), "path", "100"])
                self.assertEqual(args[1], "stream" if c.stream else "oneshot")
                if study == "matched_w3":
                    self.assertIn(c, base.cells)
                    self.assertEqual(args[2], "ctrl" if c.decoder == M0 else "cand")
                    if c.fresh:
                        self.assertEqual(args[3], "madv_hugepage" if c.thp else "calloc_4k")
                    else:
                        n, m = repetitions(study, c)
                        self.assertEqual(args[3], f"{n}/{m}")
                        self.assertEqual((n, m), (2, 3) if c.t == 1 or c.corpus == "source" else (4, 6))
                else:
                    self.assertFalse(c.thp)
                    self.assertEqual(args[3].split(",")[1:], [c.spec]*2)

    def test_mirrored(self):
        sequence = list(schedule())
        self.assertEqual(sequence, list(schedule()))
        counts = Counter((t["key"], t["aa"], t["layout"]) for t in sequence)
        self.assertEqual(set(counts.values()), {REPEATS})
        self.assertEqual((len(sequence), sum(q["aa"] for q in sequence)), (4080, 288))
        grouped = defaultdict(list)
        for t in sequence:
            c = Cell.decode(t["key"])
            grouped[c.corpus, c.boundary, t["block"]].append((t["key"], t["layout"], t["aa"]))
        for (name, mode, block), jobs in grouped.items():
            self.assertEqual(jobs, grouped[name, mode, block ^ 1][::-1])

    def test_no_runner(self):
        for c in cells():
            argv = command("child", c, True, "file", 1, False)
            self.assertEqual(argv[0], "child")
            self.assertEqual(argv[1], "stream" if c.boundary == STREAM else "oneshot")
            self.assertEqual(argv[2], "same")
            self.assertEqual(argv[3].split(",")[1:], [c.spec]*2)
        result = dict(hash="abcd", out_bytes=100, api_ms=[1., 2., 3.], minflt=[1]*3, cpu_ms=[1.]*3,
                      nivcsw=[0]*3, warm_ms=[3., 4.], process_ns=2_000_000, drop_ms=0.)
        key = next(c.key for c in cells() if c.stream)
        valid_result(result, key, result)
        for bad in (dict(hash="x"), dict(out_bytes=101), dict(drop_ms=.1), dict(api_ms=[1.]),
                    dict(api_ms=[.1, .2, math.nan])):
            with self.assertRaises(ValueError):
                valid_result({**result, **bad}, key, result)


if __name__ == "__main__":
    unittest.main()

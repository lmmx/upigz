"""Clock diagnostics cannot change a forecast or import a process counter into scaling."""
import math
import unittest
from dataclasses import replace

import numpy as np

from .clock_effect import contrast
from .cpu_clock import row as clock_row
from .design import CALL, M3, STREAM, Cell
from .scope_clock import excess
from .wall_only import aggregate, elapsed, terms


class ClockChecks(unittest.TestCase):
    def test_cpu_coverage_threshold(self):
        r = dict(immediate_us=500, alone_us=610, delay_ns=20000)
        self.assertFalse(excess(r))
        self.assertTrue(excess(dict(r, alone_us=611)))

    def test_ordinary_clock_integrity(self):
        fields = [90, 10, 23, 10, 5, 70, 0, pow(3, 8, 2**64)]
        self.assertEqual(clock_row(0, "twice", 4, fields, 0)["self_us"], 10)
        with self.assertRaisesRegex(ValueError, "wrong work"):
            clock_row(0, "four", 4, fields, 0)

    def test_matched_resampling(self):
        # Any difference of matched positions is identical despite changing the level.
        change = contrast([1., 101., 401.], [3., 103., 403.], np.array([[0, 1, 2], [0, 0, 0], [2, 2, 2]]))
        self.assertEqual(change, (-2., -2., -2.))


class WallOnly(unittest.TestCase):
    def setUp(self):
        self.cell = Cell("corpus", M3, 1, 256, CALL)
        self.grid = {}
        for t, m, x, y in [(1, STREAM, 10, 10), (4, STREAM, 5, 5), (1, CALL, 15, 12), (4, CALL, 5, 6)]:
            self.grid[replace(self.cell, t=t, boundary=m), "default"] = x, y

    def test_separate_interaction(self):
        out = terms(self.grid, self.cell, "default", 1, 4)
        self.assertEqual((out["base"], out["stream_scaling"]), (0., 0.))
        self.assertEqual((out["forecast_speedup"], out["observed_speedup"]), (3., 2.))
        self.assertAlmostEqual(out["boundary_change"], 100*math.log(1.25))
        self.assertAlmostEqual(out["interaction"], -100*math.log(1.5))
        self.assertAlmostEqual(out["total_log"], 100*math.log(5/6))
        self.assertAlmostEqual(out["speed_error_log"], 100*math.log(1.5))

    def test_inputs(self):
        rows = [dict(key=c.key, layout=layout, study="primary", predicted_ns=x, observed_ns=y,
                     api_cpu_ns=None, occupied_slots=object()) for (c, layout), (x, y) in self.grid.items()]
        self.assertEqual(elapsed(rows, "primary", set(self.grid)), self.grid)
        with self.assertRaisesRegex(ValueError, "wrong W3 grid"):
            elapsed(rows[1:], "primary", set(self.grid))
        with self.assertRaisesRegex(ValueError, "duplicate or invalid"):
            elapsed(rows+rows[:1], "primary", set(self.grid))
        with self.assertRaisesRegex(ValueError, "duplicate or invalid"):
            elapsed([dict(r, observed_ns=math.nan) for r in rows], "primary", set(self.grid))

    def test_equal_corpus_weights(self):
        out = terms(self.grid, self.cell, "default", 1, 4)
        data = [dict(out, corpus=str(i)) for i in range(4)]
        draws = np.array([[0, 1, 2, 3], [1, 1, 3, 3]])
        result = aggregate(data, draws)
        self.assertAlmostEqual(result["interaction_lo"], out["interaction"])
        self.assertAlmostEqual(result["interaction_hi"], out["interaction"])
        with self.assertRaisesRegex(ValueError, "unbalanced"):
            aggregate(data+data[:1], draws)


if __name__ == "__main__":
    unittest.main()

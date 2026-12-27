"""Manufactured durations only. Validate loss, direction, clustering and missingness."""
from __future__ import annotations

import unittest
from types import SimpleNamespace

from .design import CALL, DROP, M0, M3, W6, Cell
from .evaluate import Measurements, alignment_summary, boundaries, sensitivity
from .metrics import (A, ABSTAIN, B, TIE, Series, cluster_interval, paired, panel_report,
                      rank_summary, sign, wall_summary, wilson)


class MetricTests(unittest.TestCase):
    def test_denominators(self):
        a = [dict(wall_error_pct=15., speed_error_pct=-100*15/115, covered=False, corpus="a")]
        r = wall_summary(a)
        self.assertEqual(r["status"], "FAIL")
        self.assertAlmostEqual(r["throughput_mape_pct"], 13.0434782609)
        self.assertIsNone(cluster_interval(a, "only", False))
        self.assertIsNone(wilson(0, 0))
        self.assertAlmostEqual(wilson(80, 100)[0], .7111708344)
        self.assertEqual(sign(1.), TIE)
        self.assertEqual(sign(.93), B)
        self.assertEqual(rank_summary([], 18)["missing"], 18)
        self.assertEqual(rank_summary([])["status"], "UNMEASURED")

    def test_cluster(self):
        a = [dict(corpus=name, wall_error_pct=error) for name, error in
             (("a", 1.), ("a", 1.), ("b", -9.), ("b", -9.))]
        self.assertEqual(cluster_interval(a, "test", False), [1., 9.])
        self.assertEqual(cluster_interval([dict(corpus="a", hit=False), dict(corpus="b", hit=True)],
                                          "test", True), [0., 1.])

    def test_paired_resample(self):
        a, b = Series(), Series()
        for j in range(8):
            a.add(j//2, j%2, [j+1, j+2])
            b.add(j//2, j%2, [2*(j+1), 2*(j+2)])
        info = paired(a, b, "test")
        self.assertEqual(info["measured_ci95"], [2., 2.])
        self.assertEqual(info["resolved"], A)
        self.assertIsNone(paired(a, a, "test")["resolved"])
        with self.assertRaises(ValueError):
            a.add(0, 0, [100])
        b.add(4, 0, [9])
        with self.assertRaises(ValueError):
            paired(a, b, "test")

    def test_unmatched_or_single_cluster(self):
        a, b = Series(), Series()
        a.add(0, 0, [1, 2])
        b.add(1, 0, [3, 4])
        self.assertIsNone(paired(a, b, "test", matched=False)["measured_ci95"])
        with self.assertRaises(ValueError):
            paired(a, b, "test", matched=True)
        with self.assertRaises(ValueError):
            b.add(0, 0, [0])

    def test_evaluation(self):
        a, b, c = [Cell("file", k, 4, 1024, CALL) for k in (M3, M0, W6)]
        p = SimpleNamespace(seal="dummy", target="vm", cells={}, explanations={}, pairs={},
                            scenarios={"scenarios": [{"name": "central"}, {"name": "no_launch"}]})
        queries = []
        for cell in (a, b, c):
            p.explanations[cell.key] = dict(totals=dict(busy_ns=2e6, small_output_pages=128,
                huge_output_4k=0, aux_pages=12, dag_hot_ns=2e5), mechanism={"issue": 1.},
                stages={"pass1": 1.}, wall_ns=1e6, release_ns=2e5)
            for x in boundaries(cell):
                t = 2e6 if cell == a else 3e6
                if x.drop:
                    t += 2e5
                p.cells[x.key] = dict(low=.9*t, high=1.1*t, central=t, scenario_ns=[t, .95*t],
                                      raw_bytes=1_000_000, path=x.decoder)
        for k, bb, call in (("a", b, A), ("b", b.at(DROP), ABSTAIN), ("c", c, A)):
            p.pairs[k] = dict(id=k, group="w3_m3a_vs_m0", a=a.at(bb.boundary).key, b=bb.key, low=.9 if
                              call == ABSTAIN else 1.2, high=1.65, central=1.5, source="v4", verdict=call)
            queries.append(k)
        observations = Measurements(p, "test", ("default", "jcc32"))
        for d in observations.layouts:
            for j in range(6):
                for cell, v, same in [(a, 1., False), (b, 2., False), (a, 1., True)]:
                    observations.process(cell, d, dict(api_ms=[v], drop_ms=.5, cpu_ms=[v*3.]), j, 0, same)
        keys = [x.key for arm in (a, b) for x in boundaries(arm)]
        rows, pairs, controls, missing = observations.evaluate(queries, keys, [a.key, a.at(DROP).key])
        self.assertEqual((len(rows), len(pairs), len(controls), len(missing)), (8, 4, 4, 2))
        item = next(r for r in rows if r["key"] == a.key)
        self.assertEqual((item["wall_error_pct"], item["speed_error_pct"]), (100., -50.))
        self.assertEqual(next(r for r in rows if r["key"] == a.at(DROP).key)["observed_ns"], 1.5e6)
        r = panel_report(rows, pairs, "test", len(missing))["rank"]
        self.assertEqual((r["missing"], r["correct"], r["called"], r["abstain"]), (2, 2, 2, 2))
        self.assertEqual(alignment_summary(rows)["median_signed_pct"], 0)
        self.assertAlmostEqual(sensitivity(rows)["no_launch"]["median_fraction_pct"], 5.)
        for hit in controls:
            self.assertEqual(hit["observed_direction"], TIE)


if __name__ == "__main__":
    unittest.main()

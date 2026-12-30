"""Offline tests for bench/qual_0_1_1/protocol.py (schedule, intervals, A/A gate, adoption policy)."""

import math
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import protocol as p  # noqa: E402


def synth_rows(ratio_fn, aa_factor=1.0, rss_fn=None):
    """Build a complete synthetic sample trace matching full_plan()."""
    rows = []
    for i, (f, ct, rnd, arm, t) in enumerate(p.full_plan()):
        base_ns = 200_000_000 if t == 1 else 60_000_000
        # Tiny deterministic jitter (+/- 0.2%) so stdev > 0
        jitter = 1.0 + 0.002 * (((i * 17 + rnd * 13) % 7) - 3) / 3.0
        if arm == "base":
            ns = int(base_ns * jitter)
            rss = 40_000 if ct == "stream" else 300_000
        elif arm == "dup":
            ns = int(base_ns * jitter / aa_factor)
            rss = 40_000 if ct == "stream" else 300_000
        else:
            ns = int(base_ns * ratio_fn(f, ct, t) * jitter)
            if rss_fn is not None:
                rss = int(rss_fn(f, ct, t))
            else:
                base_rss = 40_000 if ct == "stream" else 300_000
                rss = int(base_rss * (0.70 if t == 1 and ct in ("stream", "cli") else 0.99))
        rows.append([f, ct, rnd, arm, t, ns, ns * min(t, 4), rss])
    return rows


class TestQualProtocol(unittest.TestCase):
    def test_passing_candidate(self):
        rows = synth_rows(
            lambda f, ct, t: 0.55 if (t == 1 and ct != "fresh") else (0.80 if t == 1 else 0.99)
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])
        self.assertEqual(rep["verdict"], "VALID: PASS")

    def test_aa_failure_invalidates_whole_run(self):
        rows = synth_rows(lambda f, ct, t: 0.55 if t == 1 else 1.0, aa_factor=1.08)
        rep = p.score(rows)
        self.assertFalse(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertTrue(rep["verdict"].startswith("INVALID (A/A)"))

    def test_primary_1t_insufficient_gain_fails(self):
        rows = synth_rows(lambda f, ct, t: 0.90 if t == 1 else 1.0)
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_1t_gain"]["ok"])

    def test_primary_parallel_regression_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.04
                if (f == "wd-256" and ct == "stream" and t == 10)
                else (0.55 if t == 1 else 1.0)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])

    def test_secondary_parallel_over_5pct_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.06
                if (f == "silesia" and ct == "stream" and t == 20)
                else (0.55 if t == 1 else 1.0)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["secondary_bounded"]["ok"])

    def test_secondary_parallel_under_5pct_passes(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.03
                if (f == "silesia" and ct == "stream" and t == 20)
                else (0.55 if (t == 1 and ct != "fresh") else (0.85 if t == 1 else 1.0))
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])

    def test_memory_growth_over_10pct_fails(self):
        rows = synth_rows(
            lambda f, ct, t: 0.55 if t == 1 else 1.0,
            rss_fn=lambda f, ct, t: (
                50_000
                if (f == "wd-256" and ct == "stream" and t == 4)
                else (25_000 if t == 1 else 40_000)
            ),
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["memory_bound"]["ok"])

    def test_missing_or_reordered_row_refused(self):
        rows = synth_rows(lambda f, ct, t: 0.6 if t == 1 else 1.0)
        with self.assertRaises(ValueError):
            p.score(rows[:-1])
        swapped = list(rows)
        swapped[10], swapped[11] = swapped[11], swapped[10]
        with self.assertRaises(ValueError):
            p.score(swapped)

    def test_interval_matches_manual_t_formula(self):
        vals = [math.exp(0.1 * ((i % 4) - 1.5)) for i in range(48)]
        got = p.interval(vals, batch=2)
        self.assertAlmostEqual(got[0], 1.0, places=12)
        self.assertLess(got[1], 1.0)
        self.assertGreater(got[2], 1.0)

    def test_health_rejects_throttle_or_heat(self):
        good = {
            "temp_mc": 55000,
            "throttles": [0] * 20,
            "governors": ["performance"],
            "load": 0.2,
            "khz": [4800000] * 20,
            "quota": [],
        }
        p.check_health([good], preflight=True)
        hot = {**good, "temp_mc": 90000}
        with self.assertRaises(ValueError):
            p.check_health([hot], preflight=True)


if __name__ == "__main__":
    unittest.main()

"""Offline tests for bench/qual_0_1_2/protocol.py (schedule, intervals, A/A gate, adoption policy)."""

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
        # Zero-mean pair jitter (+/- 0.2%) so stdev > 0 while true ratio 1.0 straddles 1.0
        sign = 1.0 if ((rnd - 1) // 2 + (1 if arm == "cand" else 0)) % 2 == 0 else -1.0
        jitter = 1.0 + 0.002 * sign * (1.0 if (i % 3) != 0 else 0.5)
        if arm == "base":
            ns = int(base_ns * jitter)
            rss = 40_000 if ct in ("stream", "cli", "pipe") else 300_000
        elif arm == "dup":
            ns = int(base_ns * jitter / aa_factor)
            rss = 40_000 if ct in ("stream", "cli", "pipe") else 300_000
        else:
            ns = int(base_ns * ratio_fn(f, ct, t) * jitter)
            if rss_fn is not None:
                rss = int(rss_fn(f, ct, t))
            else:
                rss = 40_000 if ct in ("stream", "cli", "pipe") else 300_000
        rows.append([f, ct, rnd, arm, t, ns, ns * min(t, 4), rss])
    return rows


GOOD_WRITES = {"base": 500_000, "cand": 161}


def good_ratio(f, ct, t):
    if f == "sync-500k" and t == 1:
        return 0.30 if ct == "pipe" else 0.65
    return 1.0


class TestQual012Protocol(unittest.TestCase):
    def test_passing_candidate(self):
        rows = synth_rows(good_ratio)
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])
        self.assertEqual(rep["verdict"], "VALID: PASS")

    def test_aa_failure_invalidates_whole_run(self):
        rows = synth_rows(good_ratio, aa_factor=1.08)
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertFalse(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertTrue(rep["verdict"].startswith("INVALID (A/A)"))

    def test_sync_1t_insufficient_pipe_gain_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                0.60 if (f == "sync-500k" and ct == "pipe" and t == 1) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["sync_1t_gain"]["ok"])

    def test_sync_1t_write_count_gate_fails(self):
        rows = synth_rows(good_ratio)
        for bad in ({"base": 500_000, "cand": 5000}, None, {"base": 500_000, "cand": True}):
            rep = p.score(rows, write_counts=bad)
            self.assertTrue(rep["valid"])
            self.assertFalse(rep["adopted"])
            self.assertFalse(rep["gates"]["sync_1t_gain"]["ok"])

    def test_primary_regression_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.015 if (f == "wd-256" and ct == "stream" and t == 1) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])

    def test_secondary_over_5pct_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.06 if (f == "silesia" and ct == "stream" and t == 20) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["secondary_bounded"]["ok"])

    def test_secondary_under_5pct_passes(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.03 if (f == "silesia" and ct == "stream" and t == 20) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])

    def test_memory_growth_over_10pct_fails(self):
        rows = synth_rows(
            good_ratio,
            rss_fn=lambda f, ct, t: (
                50_000
                if (f == "wd-256" and ct == "stream" and t == 1)
                else (40_000 if ct in ("stream", "cli", "pipe") else 300_000)
            ),
        )
        rep = p.score(rows, write_counts=GOOD_WRITES)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["memory_bound"]["ok"])

    def test_missing_or_reordered_row_refused(self):
        rows = synth_rows(good_ratio)
        with self.assertRaises(ValueError):
            p.score(rows[:-1], write_counts=GOOD_WRITES)
        swapped = list(rows)
        swapped[10], swapped[11] = swapped[11], swapped[10]
        with self.assertRaises(ValueError):
            p.score(swapped, write_counts=GOOD_WRITES)

    def test_interval_matches_manual_t_formula(self):
        vals = [math.exp(0.1 * ((i % 4) - 1.5)) for i in range(32)]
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

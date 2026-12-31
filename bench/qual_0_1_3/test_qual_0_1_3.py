"""Offline tests for bench/qual_0_1_3/protocol.py (schedule, intervals, A/A gate, adoption policy)."""

import math
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import protocol as p  # noqa: E402


def synth_rows(ratio_fn, aa_factor=1.0, rss_fn=None, drop_extra=1.02):
    """Build a complete synthetic sample trace matching full_plan()."""
    rows = []
    for i, (f, ct, rnd, arm, t) in enumerate(p.full_plan()):
        base_ns = 200_000_000 if t == 1 else 60_000_000
        sign = 1.0 if ((rnd - 1) // 2 + (1 if arm == "cand" else 0)) % 2 == 0 else -1.0
        jitter = 1.0 + 0.002 * sign * (1.0 if (i % 3) != 0 else 0.5)
        base_rss = 350_000 if ct == "fresh" else 50_000
        if arm == "base":
            call_ns = int(base_ns * jitter)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            rss = base_rss
            minflt = 80_000 if ct == "fresh" else 10_000
        elif arm == "dup":
            call_ns = int(base_ns * jitter / aa_factor)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            rss = base_rss
            minflt = 80_000 if ct == "fresh" else 10_000
        else:
            call_ns = int(base_ns * ratio_fn(f, ct, t) * jitter)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            if rss_fn is not None:
                rss = int(rss_fn(f, ct, t))
            else:
                rss = int(base_rss * (0.80 if ct == "fresh" and t >= 4 else 1.0))
            minflt = 60_000 if ct == "fresh" else 10_000
        rows.append([f, ct, rnd, arm, t, call_ns, drop_ns, call_ns * min(t, 4), rss, minflt])
    return rows


def good_ratio(f, ct, t):
    if ct == "fresh" and t in (10, 20):
        return 0.48
    return 1.0


class TestQual013Protocol(unittest.TestCase):
    def test_passing_candidate(self):
        rows = synth_rows(good_ratio)
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])
        self.assertEqual(rep["verdict"], "VALID: PASS")
        self.assertIn("cli_layout_d_vs_j", rep["diagnostics"])
        self.assertIn("t2_tradeoff", rep["diagnostics"])

    def test_aa_failure_invalidates_whole_run(self):
        rows = synth_rows(good_ratio, aa_factor=1.08)
        rep = p.score(rows)
        self.assertFalse(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertTrue(rep["verdict"].startswith("INVALID (A/A)"))

    def test_primary_fresh_insufficient_gain_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                0.80
                if (f == "wd-256" and ct == "fresh" and t in (10, 20))
                else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_fresh_gain"]["ok"])

    def test_primary_2t_regression_flagged_not_waived(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.15 if (f == "wd-256" and ct == "fresh" and t == 2) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])

    def test_primary_ordinary_cli_layout_d_regression_flagged_even_when_layout_j_neutral(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.04 if (f == "wd-256" and ct == "cli" and t == 1) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])
        d_vs_j = rep["diagnostics"]["cli_layout_d_vs_j"]["wd-256:1t"]
        self.assertGreater(d_vs_j["layout_d_ratio"][0], 1.03)
        self.assertAlmostEqual(d_vs_j["layout_j_ratio"][0], 1.0, places=3)

    def test_secondary_over_5pct_fails(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.06 if (f == "silesia" and ct == "stream" and t == 10) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["secondary_bounded"]["ok"])

    def test_memory_growth_over_10pct_fails(self):
        rows = synth_rows(
            good_ratio,
            rss_fn=lambda f, ct, t: (
                60_000
                if (f == "wd-256" and ct == "stream" and t == 4)
                else (280_000 if ct == "fresh" else 50_000)
            ),
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["memory_bound"]["ok"])

    def test_missing_or_reordered_row_refused(self):
        rows = synth_rows(good_ratio)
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

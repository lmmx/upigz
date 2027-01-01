"""Offline tests for bench/qual_group/protocol.py (schedule, intervals, A/A gate, adoption policy, target)."""

import math
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import protocol as p  # noqa: E402


def synth_rows(ratio_fn, aa_factor=1.0, rss_ratio_fn=None, drop_extra=1.02):
    """Build a complete synthetic sample trace matching full_plan()."""
    rows = []
    for i, (f, ct, rnd, arm, t) in enumerate(p.full_plan()):
        base_ns = 200_000_000 if t == 1 else 60_000_000
        sign = 1.0 if ((rnd - 1) // 2 + (1 if arm == "cand" else 0)) % 2 == 0 else -1.0
        jitter = 1.0 + 0.002 * sign * (1.0 if (i % 3) != 0 else 0.5)
        rss_jitter = 1.0 + 0.001 * sign
        if ct == "fresh":
            base_rss = 350_000
        else:
            base_rss = 100_000 if t == 20 else (70_000 if t == 10 else 80_000)
        if arm == "base":
            call_ns = int(base_ns * jitter)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            rss = int(base_rss * rss_jitter)
            minflt = 80_000 if ct == "fresh" else 20_000
        elif arm == "dup":
            call_ns = int(base_ns * jitter / aa_factor)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            rss = int(base_rss * rss_jitter)
            minflt = 80_000 if ct == "fresh" else 20_000
        else:
            call_ns = int(base_ns * ratio_fn(f, ct, t) * jitter)
            drop_ns = int(call_ns * drop_extra) if ct == "fresh" else call_ns
            if rss_ratio_fn is not None:
                rf = rss_ratio_fn(f, ct, t)
            elif ct in ("stream", "cli", "cli-jcc") and t == 20:
                rf = 0.70 if f == "wd-256" else 0.83
            elif ct in ("stream", "cli", "cli-jcc") and t == 10:
                rf = 0.80 if f == "wd-256" else 0.87
            elif ct in ("stream", "cli", "cli-jcc") and t == 4:
                rf = 0.76 if f == "wd-256" else 0.80
            else:
                rf = 1.0
            rss = int(base_rss * rf * rss_jitter)
            minflt = int((80_000 if ct == "fresh" else 20_000) * rf)
        load_kib = 40_000 if ct in ("stream", "fresh") else 0
        ret_kib = rss if ct == "stream" else (48_000 if ct == "fresh" else 0)
        after_drop = load_kib if ct in ("stream", "fresh") else 0
        load_ns = 12_000_000 if ct in ("stream", "fresh") else 0
        td_ns = 500_000 if ct in ("stream", "fresh") else 0
        rows.append(
            [
                f,
                ct,
                rnd,
                arm,
                t,
                call_ns,
                drop_ns,
                call_ns * min(t, 4),
                rss,
                minflt,
                load_kib,
                ret_kib,
                after_drop,
                load_ns,
                load_ns,
                td_ns,
                td_ns,
            ]
        )
    return rows


def good_ratio(f, ct, t):
    if ct in ("stream", "cli", "cli-jcc") and t == 16 and f == "wd-256":
        return 0.92
    return 1.0


class TestGroupProtocol(unittest.TestCase):
    def test_20_alone_cannot_qualify_16(self):
        rep = p.score(synth_rows(lambda f, ct, t: 0.8 if t == 20 else 1.0))
        self.assertFalse(rep["gates"]["primary_stream_gain"]["ok"])

    def test_release_target_is_twelve(self):
        self.assertEqual(p.TARGET_GBPS, 12.0)
        self.assertEqual(sum(len(x[2]) for x in p.STEPS), 42)
        rep = p.score(synth_rows(lambda f, ct, t: 0.4 if t == 16 else 1.0))
        self.assertTrue(rep["adopted"])
        self.assertTrue(rep["target"].startswith("NOT MET"))

    def test_marginal_gain_does_not_qualify(self):
        rows = synth_rows(lambda f, ct, t: 0.978 if (f, ct, t) == ("wd-256", "stream", 16) else 1.0)
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_stream_gain"]["ok"])

    def test_grid_size_and_pins(self):
        self.assertEqual(len(synth_rows(good_ratio)), 5212)
        self.assertEqual(p.BASELINE["source"], p.load_pin()["baseline_vcs"])
        self.assertEqual(p.BASELINE["crate_sha256"], p.load_pin()["baseline_crate_sha256"])
        self.assertEqual(
            p.load_pin()["candidate_commit"], "7e6f5214d44bc61c26e9f1a74f3c7d019be71d46"
        )

    def test_new_16t_breadth_is_binding(self):
        for key in [("silesia", "fresh", 16), ("wd-256", "cli", 16), ("wd-256", "fresh", 16)]:
            with self.subTest(key=key):
                rows = synth_rows(
                    lambda f, ct, t: 1.06 if (f, ct, t) == key else good_ratio(f, ct, t)
                )
                self.assertFalse(p.score(rows)["adopted"])

    def test_passing_candidate(self):
        rows = synth_rows(good_ratio)
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertTrue(rep["adopted"])
        self.assertEqual(rep["verdict"], "VALID: PASS")
        self.assertIn("cli_layout_d_vs_j", rep["diagnostics"])
        self.assertIn("stream_scaling", rep["diagnostics"])
        c10 = next(c for c in rep["cells"]["wd-256:stream"] if c["threads"] == 10)
        self.assertGreater(c10["base_load_rss_med_mib"], 35.0)
        self.assertLess(c10["retained_ratio"], 0.85)

    def test_aa_failure_invalidates_whole_run(self):
        rows = synth_rows(good_ratio, aa_factor=1.08)
        rep = p.score(rows)
        self.assertFalse(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertTrue(rep["verdict"].startswith("INVALID (A/A)"))

    def test_no_16t_stream_gain_fails(self):
        rep = p.score(synth_rows(lambda f, ct, t: 1.0))
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_stream_gain"]["ok"])

    def test_target_is_reported_and_never_gates(self):
        # 268 MB in 60 ms is 4.47 GB/s: a gain that passes the gates and misses the target
        rep = p.score(synth_rows(good_ratio))
        self.assertTrue(rep["adopted"])
        self.assertTrue(rep["target"].startswith("NOT MET"))
        fast = p.score(
            synth_rows(lambda f, ct, t: 0.32 if (f, ct, t) == ("wd-256", "stream", 16) else 1.0)
        )
        self.assertTrue(fast["adopted"])
        self.assertTrue(fast["target"].startswith("MET beyond noise"))
        slow = p.score(
            synth_rows(
                lambda f, ct, t: (
                    0.32
                    if (f, ct, t) == ("wd-256", "stream", 16)
                    else (1.06 if (f, ct, t) == ("silesia", "stream", 10) else 1.0)
                )
            )
        )
        self.assertFalse(slow["adopted"])

    def test_primary_fresh_regression_fails_not_waived(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.05 if (f == "wd-256" and ct == "fresh" and t == 10) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])

    def test_primary_ordinary_cli_layout_d_regression_flagged_even_when_layout_j_neutral(self):
        rows = synth_rows(
            lambda f, ct, t: (
                1.04 if (f == "wd-256" and ct == "cli" and t == 10) else good_ratio(f, ct, t)
            )
        )
        rep = p.score(rows)
        self.assertTrue(rep["valid"])
        self.assertFalse(rep["adopted"])
        self.assertFalse(rep["gates"]["primary_no_loss"]["ok"])
        d_vs_j = rep["diagnostics"]["cli_layout_d_vs_j"]["wd-256:10t"]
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
        for growth, ok in ((1.09, True), (1.11, False)):
            rep = p.score(
                synth_rows(
                    good_ratio,
                    rss_ratio_fn=lambda f, ct, t: (
                        growth if (f == "wd-256" and ct == "fresh" and t == 4) else 1.0
                    ),
                )
            )
            self.assertTrue(rep["valid"])
            self.assertEqual(rep["gates"]["memory_bound"]["ok"], ok)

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

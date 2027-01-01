"""Offline tests of bench/qual_0_1_7/rule.py: the schedule, the gates and the decision."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rule  # noqa: E402


def rows(change=lambda *_: 1.0, grow=lambda *_: 1.0):
    """A whole run: the dependency build 20% faster above one worker, times `change`, memory times `grow`."""
    out = []
    for key in rule.schedule():
        file, contract, build, n, arm, t = key
        gain = 0.8 if (arm, build) == ("cand", "g") and t > 1 else 1
        ns = 2e8 / t * gain * (1 + 0.001 * (n * 7 % 5 - 2))  # (the same in every arm)
        where = (file, contract, build, arm, t)
        out.append([*key, int(ns * change(*where)), int(ns), int(1e5 * grow(*where))])
    return out


def at(*cell, by):
    return lambda *where: by if where == cell else 1.0


class Rule(unittest.TestCase):
    def test_passes(self):
        r = rule.score(rows(at("silesia", "cli", "d", "cand", 10, by=0.99)))
        self.assertEqual(len(r["cells"]), 50)
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS"))

    def test_pairs(self):
        rounds = {}
        for file, _contract, build, n, *_ in rule.schedule():
            rounds[file, build] = max(n, rounds.get((file, build), 0))
        few = 2 * rule.PAIRS
        self.assertEqual(
            rounds,
            {
                ("wd-256", "g"): 128,
                ("silesia", "g"): few,
                ("wd-256", "d"): few,
                ("silesia", "d"): few,
            },
        )
        self.assertEqual(len(list(rule.schedule())), 9336)

    def test_every_cell_can_fail_its_time_gate(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name != "cand":
                    continue
                by = 1.07 / (0.8 if build == "g" and t > 1 else 1)
                r = rule.score(rows(at(file, contract, build, name, t, by=by)))
                primary = file == "wd-256"
                gate = "primary_no_loss" if primary else "secondary_bounded"
                self.assertEqual(len(r["gates"][gate]), 1, (file, contract, build, t))
                gain = primary and build == "g" and t in rule.GAIN_AT
                self.assertEqual(len(r["gates"]["primary_gain"]), int(gain))
                self.assertEqual(r["release"], "re-run" if primary and not gain else None)

    def test_no_gain_in_the_dependency_build_is_refused(self):
        for contract in ("stream", "fresh"):
            for t in rule.GAIN_AT:
                r = rule.score(rows(at("wd-256", contract, "g", "cand", t, by=1.25)))
                self.assertEqual(len(r["gates"]["primary_gain"]), 1)
                self.assertIsNone(r["release"])

    def test_a_small_loss_counts_only_where_the_changed_code_runs(self):
        for t in rule.THREADS:
            r = rule.score(rows(at("wd-256", "cli", "d", "cand", t, by=1.01)))
            self.assertEqual(len(r["gates"]["primary_no_loss"]), int(t > 1))

    def test_the_time_bounds_are_three_and_five_percent(self):
        for file, gate, bound in (
            ("wd-256", "primary_no_loss", 1.03),
            ("silesia", "secondary_bounded", 1.05),
        ):
            for by, failures in ((bound - 0.01, 0), (bound + 0.01, 1)):
                r = rule.score(rows(at(file, "cli", "d", "cand", 1, by=by)))
                self.assertEqual(len(r["gates"][gate]), failures, (file, by))

    def test_a_second_failure_leaves_no_re_run(self):
        r = rule.score(
            rows(lambda f, c, b, a, t: 1.07 if (c, b, a, t) == ("cli", "d", "cand", 4) else 1.0)
        )
        self.assertEqual(
            [len(r["gates"][g]) for g in ("primary_no_loss", "secondary_bounded")], [1, 1]
        )
        self.assertIsNone(r["release"])

    def test_memory_is_bounded_in_both_builds(self):
        for build in "dg":
            for by, failures in ((1.095, 0), (1.105, 1)):
                r = rule.score(rows(grow=at("silesia", "fresh", build, "cand", 16, by=by)))
                self.assertEqual(len(r["gates"]["memory_bound"]), failures)

    def test_a_control_out_of_range_is_invalid(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name == "dup":
                    for by in (0.94, 1.06):
                        r = rule.score(rows(at(file, contract, build, name, t, by=by)))
                        self.assertFalse(r["valid"])
                        self.assertIsNone(r["release"])

    def test_a_short_or_reordered_run_is_refused(self):
        whole = rows()
        with self.assertRaises(ValueError):
            rule.score(whole[:-1])
        whole[3], whole[4] = whole[4], whole[3]
        with self.assertRaises(ValueError):
            rule.score(whole)


if __name__ == "__main__":
    unittest.main()

"""Offline tests of bench/qual_0_1_8/rule.py: the schedule, the gates and the choice of source."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rule  # noqa: E402

GAIN = {"106": 0.96, "107": 0.8, "110": 0.85}


def rows(*changes, grow=None, cold=True):
    """A whole run in which each change gains where its code runs. Each of `changes` is (cell, factor):
    the cell is (file, contract, build, arm, workers), with None for any."""
    out = []
    for i, key in enumerate(k for k in rule.schedule() if cold or k[1] != "cold"):
        file, contract, build, _round, arm, t = key
        ns = 2e8 / t * (1 + 0.001 * (i * 7 % 5 - 2))
        if arm not in ("base", "dup") and file not in rule.SMALL and contract != "cold":
            for c in rule.changed(contract, t):
                ns *= GAIN[c] if arm != f"no{c}" else 1
        where = (file, contract, build, arm, t)

        def factor(edits):
            by = 1
            for cell, x in edits:
                by *= x if all(a in (None, b) for a, b in zip(cell, where)) else 1
            return by

        out.append([*key, int(ns * factor(changes)), int(ns), int(1e5 * factor(grow or ()))])
    return out


def undo(change, arm="cand"):
    """`change` gains nothing in `arm`, wherever its code runs."""
    return [
        ((f, k, b, arm, t), 1 / GAIN[change])
        for f, k, b, arms in rule.steps()
        for a, t in arms
        if a == arm and f not in rule.SMALL and k != "cold" and change in rule.changed(k, t)
    ]


class Rule(unittest.TestCase):
    def test_the_schedule(self):
        arms = sum(len(s[3]) for s in rule.steps())
        self.assertEqual((len(list(rule.steps())), arms), (17, 142))
        self.assertEqual(len(list(rule.schedule())), arms * (2 * rule.PAIRS + 1))

    def test_passes(self):
        r = rule.score(rows())
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS: every gate passes"))

    def test_passes_without_the_cold_cells(self):
        self.assertEqual(rule.score(rows(cold=False), cold=False)["release"], "cand")

    def test_each_change_is_the_candidate_over_the_candidate_without_it(self):
        for c in rule.score(rows())["cells"]:
            for change, r in c["own"].items():
                self.assertAlmostEqual(r[0], GAIN[change], places=2)

    def test_a_change_without_its_gain_is_left_out_and_the_others_released(self):
        for change in rule.CHANGES:
            r = rule.score(rows(*undo(change)))
            self.assertTrue(r["own_gains"][change], change)
            self.assertEqual(r["release"], f"no{change}")

    def test_two_changes_without_their_gains_release_nothing(self):
        # `own` of each is then flat, whatever the third does
        for a, b in (("106", "107"), ("107", "110"), ("106", "110")):
            self.assertIsNone(rule.score(rows(*undo(a), *undo(b)))["release"], (a, b))

    def test_the_gains_asked_for(self):
        for change, contract, t, most in (
            ("106", "stream", 20, 1),
            ("107", "cli", 4, 0.95),
            ("107", "cli", 10, 0.95),
            ("110", "stream", 2, 0.95),
            ("110", "fresh", 2, 0.95),
        ):
            for own, failures in ((most - 0.01, 0), (most + 0.01, 1)):
                cell = ("wd-256", contract, "d", "cand", t)
                r = rule.score(rows((cell, own / GAIN[change])))
                self.assertEqual(len(r["own_gains"][change]), failures, (change, t, own))

    def test_every_cell_can_fail_its_time_gate(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name != "cand":
                    continue
                by = 1.07
                if file not in rule.SMALL and contract != "cold":
                    for c in rule.changed(contract, t):
                        by /= GAIN[c]
                r = rule.score(rows(((file, contract, build, name, t), by)))
                primary = file in rule.PRIMARY and contract != "cold"
                gate = "primary_no_loss" if primary else "secondary_bounded"
                self.assertEqual(len(r["gates"]["cand"][gate]), 1, (file, contract, build, t))
                self.assertNotEqual(r["release"], "cand")

    def test_only_a_primary_loss_is_re_run(self):
        loss = (("wd-256", "fresh", "d", "cand", 4), 1.04)
        r = rule.score(rows(loss))
        self.assertEqual((r["release"], r["without_one"]), ("re-run", None))
        r = rule.score(rows(loss, (("silesia", "fresh", "d", "cand", 4), 1.07)))
        self.assertIsNone(r["release"])

    def test_a_loss_that_goes_with_one_change_releases_the_rest(self):
        # Silesia on 2 workers loses only with 110
        cell = ("silesia", "stream", "d", "cand", 2)
        r = rule.score(rows((cell, 1.07 / GAIN["110"])))
        self.assertEqual(r["release"], "no110")
        self.assertEqual(r["verdict"][:24], "VALID: PASS WITHOUT ONE:")

    def test_a_small_loss_counts_only_where_the_changed_code_runs(self):
        for t, code in ((1, 0), (10, 0), (20, 1)):
            by = 1.01 / (GAIN["106"] if code else 1)
            r = rule.score(rows((("wd-256", "stream", "d", "cand", t), by)))
            self.assertEqual(len(r["gates"]["cand"]["primary_no_loss"]), code, t)

    def test_memory_is_bounded(self):
        for by, failures in ((1.095, 0), (1.105, 1)):
            r = rule.score(rows(grow=[(("silesia", "fresh", "g", "cand", 2), by)]))
            self.assertEqual(len(r["gates"]["cand"]["memory_bound"]), failures)

    def test_a_control_out_of_range_is_invalid_except_on_the_disk(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name == "dup":
                    for by in (0.94, 1.06):
                        r = rule.score(rows(((file, contract, build, name, t), by)))
                        self.assertEqual(r["valid"], contract == "cold")
                        self.assertEqual(r["release"], "cand" if contract == "cold" else None)

    def test_a_short_or_reordered_run_is_refused(self):
        whole = rows()
        with self.assertRaises(ValueError):
            rule.score(whole[:-1])
        whole[3], whole[4] = whole[4], whole[3]
        with self.assertRaises(ValueError):
            rule.score(whole)


if __name__ == "__main__":
    unittest.main()

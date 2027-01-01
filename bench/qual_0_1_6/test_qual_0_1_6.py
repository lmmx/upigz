"""Offline tests of bench/qual_0_1_6/plan.py: the schedule, the gates and the choice of source."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import plan  # noqa: E402

GAIN = {"cand": 0.8, "direct": 0.8}


def rows(change=lambda *_: 1.0, grow=lambda *_: 1.0):
    """A whole run: both sources 20% faster at one worker, times `change`, memory times `grow`."""
    out = []
    for i, key in enumerate(plan.schedule()):
        file, contract, layout, _round, arm, t = key
        ns = 2e8 / t * (GAIN.get(arm, 1) if t == 1 else 1) * (1 + 0.001 * (i * 7 % 5 - 2))
        where = (file, contract, layout, arm, t)
        out.append([*key, int(ns * change(*where)), int(ns), int(1e5 * grow(*where))])
    return out


def at(*cell, by):
    return lambda *where: by if where == cell else 1.0


class Plan(unittest.TestCase):
    def test_passes_and_releases_the_combined_source(self):
        r = plan.score(rows())
        self.assertEqual(r["release"], "cand")
        self.assertTrue(r["verdict"].startswith("VALID: PASS"))
        self.assertEqual(len(r["cells"]), 6 * 5 + 2 + 6 * 5)

    def test_every_gated_time_cell_can_fail_its_gate(self):
        for arm in ("cand", "direct"):
            for file, contract, layout, _, arms in plan.steps():
                for name, t in arms:
                    if name != arm or layout != "d":
                        continue
                    by = 1.07 / (GAIN[arm] if t == 1 else 1)
                    r = plan.score(rows(at(file, contract, layout, name, t, by=by)))
                    gate = "primary_no_loss" if file == "wd-256" else "secondary_bounded"
                    self.assertEqual(len(r["gates"][arm][gate]), 1, (arm, file, contract, t))
                    if arm == "direct":
                        self.assertEqual(r["release"], "cand")
                    else:
                        again = gate == "primary_no_loss" and not r["gates"]["cand"]["primary_gain"]
                        self.assertEqual(r["release"], "re-run" if again else "direct")

    def test_no_gain_at_one_worker_fails_each_contract(self):
        for contract in plan.CONTRACTS:
            r = plan.score(rows(at("wd-256", contract, "d", "cand", 1, by=1.25)))
            self.assertEqual(len(r["gates"]["cand"]["primary_gain"]), 1)

    def test_a_primary_loss_alone_asks_for_the_rerun(self):
        r = plan.score(rows(at("wd-256", "fresh", "d", "cand", 16, by=1.04)))
        self.assertEqual(r["release"], "re-run")
        self.assertTrue(r["verdict"].startswith("VALID: FAIL"))

    def test_both_failing_releases_nothing(self):
        r = plan.score(
            rows(
                lambda f, c, y, a, t: 1.1 if a in GAIN and (f, c, t) == ("silesia", "cli", 4) else 1
            )
        )
        self.assertTrue(r["valid"])
        self.assertIsNone(r["release"])
        self.assertTrue(r["verdict"].startswith("VALID: FAIL"))

    def test_memory_is_bounded_in_both_layouts(self):
        for layout in "dj":
            for by, failures in ((1.09, 0), (1.11, 1)):
                where = ("silesia", "fresh", layout, "cand", 16)
                r = plan.score(rows(grow=at(*where, by=by)))
                self.assertEqual(len(r["gates"]["cand"]["memory_bound"]), failures)

    def test_layout_j_never_decides_time(self):
        r = plan.score(rows(at("wd-256", "stream", "j", "cand", 20, by=1.2)))
        self.assertEqual(r["release"], "cand")

    def test_a_control_out_of_range_is_invalid(self):
        for file, contract, layout, _, arms in plan.steps():
            for name, t in arms:
                if name == "dup":
                    r = plan.score(rows(at(file, contract, layout, name, t, by=1.06)))
                    self.assertFalse(r["valid"])
                    self.assertIsNone(r["release"])

    def test_a_short_or_reordered_run_is_refused(self):
        whole = rows()
        with self.assertRaises(ValueError):
            plan.score(whole[:-1])
        whole[3], whole[4] = whole[4], whole[3]
        with self.assertRaises(ValueError):
            plan.score(whole)


if __name__ == "__main__":
    unittest.main()

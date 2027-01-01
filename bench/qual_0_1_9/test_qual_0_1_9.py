"""Offline tests of bench/qual_0_1_9/rule.py: the schedule, the gates and the decision."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rule  # noqa: E402

GAIN = 0.95


def rows(change=lambda *_: 1.0, grow=lambda *_: 1.0):
    """A whole run: the candidate 5% faster above one worker, but level on long runs, times `change`."""
    out = []
    for key in rule.schedule():
        file, contract, build, n, arm, t = key
        gain = GAIN if arm == "cand" and t > 1 and file != "long-runs" else 1
        ns = 2e8 / t * gain * (1 + 0.001 * (n * 7 % 5 - 2))  # (the same in every arm)
        where = (file, contract, build, arm, t)
        out.append([*key, int(ns * change(*where)), int(ns), int(1e5 * grow(*where))])
    return out


def at(*cell, by):
    """`cell`'s time times `by`, over what it would be with no gain."""
    flat = GAIN if cell[3] == "cand" and cell[4] > 1 and cell[0] != "long-runs" else 1
    return lambda *where: by / flat if where == cell else 1.0


def candidates():
    return [(f, c, b, "cand", t) for f, c, b, arms in rule.steps() for a, t in arms if a == "cand"]


class Rule(unittest.TestCase):
    def test_passes(self):
        r = rule.score(rows())
        self.assertEqual((len(r["cells"]), len(r["controls"])), (57, 25))
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS"))

    def test_pairs(self):
        rounds = {}
        for file, _contract, build, n, *_ in rule.schedule():
            rounds[file, build] = max(n, rounds.get((file, build), 0))
        for more in (("wd-256", "g"), ("long-runs", "d"), ("long-runs", "g")):
            self.assertEqual(rounds.pop(more), 128)
        self.assertEqual(set(rounds.values()), {2 * rule.PAIRS})
        self.assertEqual(len(list(rule.schedule())), 11339)

    def test_every_cell_can_fail_its_time_gate(self):
        for cell in candidates():
            file, contract, _build, _, t = cell
            bound = rule.BOUND[file]
            gate = {"silesia": "secondary_bounded", "long-runs": "long_runs"}.get(
                file, "primary_no_loss"
            )
            r = rule.score(rows(at(*cell, by=bound + 0.01)))
            gain = (file, contract) == ("wd-256", "stream") and t in rule.GAIN
            failed = {g for g, why in r["gates"].items() if why}
            self.assertEqual(failed, {gate} | ({"primary_gain"} if gain else set()), cell)
            again = gate == "primary_no_loss" and not gain
            self.assertEqual(r["release"], "re-run" if again else None, cell)
            r = rule.score(rows(at(*cell, by=bound - 0.01)))
            tie_lost = gate == "primary_no_loss" and t > 1
            self.assertEqual(bool(r["gates"][gate]), tie_lost, cell)

    def test_the_gain_asked_for_in_both_builds(self):
        for build in "dg":
            for t, most in rule.GAIN.items():
                for by, failures in ((most - 0.005, 0), (most + 0.005, 1)):
                    r = rule.score(rows(at("wd-256", "stream", build, "cand", t, by=by)))
                    self.assertEqual(len(r["gates"]["primary_gain"]), failures, (build, t, by))
                    self.assertEqual(r["release"] == "cand", not failures)

    def test_memory_is_bounded(self):
        for cell in candidates():
            for by, failures in ((1.095, 0), (1.105, 1)):
                r = rule.score(rows(grow=lambda *w, c=cell, b=by: b if w == c else 1.0))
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

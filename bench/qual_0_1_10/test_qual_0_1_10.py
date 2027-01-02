"""Offline tests of bench/qual_0_1_10/rule.py: schedule, gates, composability, and decision."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rule  # noqa: E402

GAIN_P1 = 0.94
GAIN_REPLAY = 0.95


def rows(change=lambda *_: 1.0, grow=lambda *_: 1.0):
    """A whole run: base (0.1.9) 5% faster than 0.1.8, cand 6% faster than 0.1.9 above 1T."""
    out = []
    for key in rule._expected():
        file, contract, build, n, arm, t = key
        scale = 1.0
        if t > 1:
            if arm == "cand":
                scale = GAIN_P1
            elif arm == "base018":
                scale = 1.0 / GAIN_REPLAY
            elif arm == "cand018":
                scale = GAIN_P1 / GAIN_REPLAY
        # Scale so wd-256 20T base is ~11.8 GB/s and cand is ~12.55 GB/s
        ns = 4.54e8 / t * scale * (1 + 0.001 * (n * 7 % 5 - 2))
        where = (file, contract, build, arm, t)
        out.append([*key, int(ns * change(*where)), int(ns), int(1e5 * grow(*where))])
    return out


def at(*cell, by):
    """`cell`'s time times `by`, over what it would be with no gain."""
    flat = GAIN_P1 if cell[3] == "cand" and cell[4] > 1 else 1.0
    return lambda *where: by / flat if where == cell else 1.0


def candidates():
    return [(f, c, b, "cand", t) for f, c, b, arms in rule.steps() for a, t in arms if a == "cand"]


class Rule(unittest.TestCase):
    def test_passes_and_composability(self):
        r = rule.score(rows())
        self.assertEqual((len(r["cells"]), len(r["controls"])), (69, 25))
        self.assertEqual(len(r["composability"]), 12)
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS"))
        self.assertTrue(r["target"]["met"])
        for e in r["composability"]:
            self.assertAlmostEqual(e["replay_only"][0], GAIN_REPLAY, places=3)
            self.assertAlmostEqual(e["pass1_only"][0], GAIN_P1, places=3)
            self.assertAlmostEqual(e["combined"][0], GAIN_REPLAY * GAIN_P1, places=3)
            self.assertAlmostEqual(e["interaction"], 1.0, places=3)

    def test_pairs_and_schedule_size(self):
        rounds = {}
        for file, contract, build, n, *_ in rule.schedule():
            rounds[file, contract, build] = max(n, rounds.get((file, contract, build), 0))
        for key in (("wd-256", "stream", "g"), ("wd-256", "fresh", "g")):
            self.assertEqual(rounds.pop(key), 96)
        for key in (("wd-256", "cli", "d"), ("silesia", "cli", "d")):
            self.assertEqual(rounds.pop(key), 128)
        self.assertEqual(set(rounds.values()), {2 * rule.PAIRS})
        self.assertEqual(len(list(rule.schedule())), 15227)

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

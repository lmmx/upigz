"""Offline tests of bench/qual_0_1_10_both/rule.py: the schedule, the gates and the choice of source."""

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import i9  # noqa: E402
import rule  # noqa: E402

GAIN = {"p1": 0.94, "slab": 0.8}
LIGHT = 0.5
HAS = {"cand": ("p1", "slab"), "p1only": ("p1",), "slabonly": ("slab",), "base": (), "dup": ()}


def gain(arm, contract, t):
    by = 1
    for c in HAS[arm]:
        by *= GAIN[c] if rule.runs(c, contract, t) else 1
    return by


def rows(*changes, grow=(), cold=True):
    """A whole run in which each change gains where its code runs. Each of `changes` is (cell, factor):
    the cell is (file, contract, build, arm, workers), with None for any."""
    out = []
    for i, key in enumerate(k for k in rule.schedule() if cold or k[1] != "cold"):
        file, contract, build, _round, arm, t = key
        ns = 2e8 / t * (1 + 0.001 * (i * 7 % 5 - 2)) * gain(arm, contract, t)
        rss = 1e5 * (LIGHT if "slab" in HAS[arm] and rule.runs("slab", contract, t) else 1)
        where = (file, contract, build, arm, t)

        def factor(edits):
            by = 1
            for cell, x in edits:
                by *= x if all(a in (None, b) for a, b in zip(cell, where)) else 1
            return by

        out.append([*key, int(ns * factor(changes)), int(ns), int(rss * factor(grow))])
    return out


def undo(change, *arms):
    """`change` gains no time in these sources, wherever its code runs."""
    return [
        ((f, k, b, arm, t), 1 / GAIN[change])
        for f, k, b, all_arms in rule.steps()
        for arm, t in all_arms
        if arm in arms and rule.runs(change, k, t)
    ]


# `slab` saves no memory
HEAVY = [
    ((f, k, b, arm, t), 1 / LIGHT)
    for f, k, b, all_arms in rule.steps()
    for arm, t in all_arms
    if "slab" in HAS[arm] and rule.runs("slab", k, t)
]


class Rule(unittest.TestCase):
    def test_the_schedule(self):
        steps = list(rule.steps())
        arms = sum(len(s[3]) for s in steps)
        want = sum(len(s[3]) * (2 * rule.pairs(*s) + 1) for s in steps)
        self.assertEqual((len(steps), arms), (29, 225))
        self.assertEqual((len(rule.schedule()), want), (22689, 22689))
        self.assertEqual(len(set(rule.schedule())), 22689)

    def test_the_noisy_cells_have_the_most_pairs(self):
        noisy = {s[:3] for s in rule.steps() if rule.pairs(*s) == rule.NOISY_PAIRS}
        self.assertEqual(sum(k == "cold" for _, k, _ in noisy), 2)
        # every control of the command on 10 workers or more
        for s in rule.steps():
            if s[1] == "cli" and any(a == "dup" and t >= 10 for a, t in s[3]):
                self.assertEqual(rule.pairs(*s), rule.NOISY_PAIRS, s[:3])
        self.assertIn(("wd-race", "cli", "d"), noisy)

    def test_passes(self):
        r = rule.score(rows())
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS: every gate passes"))
        for source in rule.ALONE.values():
            self.assertFalse(any(r["gains"][source].values()) or any(r["gates"][source].values()))

    def test_passes_without_the_cold_cells(self):
        self.assertEqual(rule.score(rows(cold=False), cold=False)["release"], "cand")

    def test_each_change_is_the_candidate_over_the_other_alone(self):
        for c in rule.score(rows())["cells"]:
            for change, (r, rss) in c["own"].items():
                on = rule.runs(change, c["contract"], c["workers"])
                self.assertAlmostEqual(r[0], GAIN[change] if on else 1, places=2)
                self.assertAlmostEqual(rss[0], LIGHT if on and change == "slab" else 1, places=3)

    def test_a_change_runs_where_it_is_timed_beside_the_other(self):
        for file, contract, _, arms in rule.steps():
            for t in {n for _, n in arms}:
                timed = {a for a, n in arms if n == t} & set(rule.ALONE.values())
                if contract in ("cli", "cold"):
                    want = {rule.OTHER[c] for c in rule.ALONE if rule.runs(c, contract, t)}
                    self.assertEqual(timed, want)
                elif timed:
                    self.assertEqual((file, contract, len(timed)), ("wd-256", "stream", 2))

    def test_one_change_without_its_gain_leaves_the_other(self):
        r = rule.score(rows(*undo("p1", "cand", "p1only")))
        self.assertTrue(r["gains"]["cand"]["p1"])
        self.assertEqual((r["release"], r["fallback"]), ("slabonly", "slabonly"))
        r = rule.score(rows(*undo("slab", "cand", "slabonly"), grow=HEAVY))
        self.assertTrue(r["gains"]["cand"]["slab"])
        self.assertEqual((r["release"], r["verdict"][:24]), ("p1only", "VALID: PASS, ONE CHANGE:"))

    def test_neither_gain_releases_nothing(self):
        flat = (*undo("p1", "cand", "p1only"), *undo("slab", "cand", "slabonly"))
        r = rule.score(rows(*flat, grow=HEAVY))
        self.assertEqual((r["release"], r["fallback"]), (None, None))

    def test_slabs_gain_is_time_or_memory(self):
        self.assertEqual(rule.score(rows(*undo("slab", "cand", "slabonly")))["release"], "cand")
        self.assertEqual(rule.score(rows(grow=HEAVY))["release"], "cand")
        for t, failures in ((4, 1), (10, 1), (20, 0)):
            slow = (("wd-256", "cli", "d", "cand", t), 1.005 / GAIN["slab"])
            r = rule.score(rows(slow, grow=HEAVY))
            self.assertEqual(bool(r["gains"]["cand"]["slab"]), bool(failures), t)

    def test_p1s_gain(self):
        for build in "dg":
            for t, most in rule.P1_GAIN.items():
                for own, failures in ((most - 0.01, 0), (most + 0.01, 1)):
                    cell = ("wd-256", "stream", build, "cand", t)
                    r = rule.score(rows((cell, own / GAIN["p1"])))
                    self.assertEqual(len(r["gains"]["cand"]["p1"]), failures, (build, t, own))

    def test_every_cell_can_fail_its_time_gate(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name != "cand":
                    continue
                by = 1.07 / gain("cand", contract, t)
                r = rule.score(rows(((file, contract, build, name, t), by)))
                primary = file in rule.PRIMARY and contract != "cold"
                gate = "primary_no_loss" if primary else "secondary_bounded"
                gate = "long_runs" if file == "long-runs" else gate
                self.assertEqual(len(r["gates"]["cand"][gate]), 1, (file, contract, build, t))
                self.assertNotEqual(r["release"], "cand")

    def test_one_changes_gain_does_not_hide_the_others_loss(self):
        # The slab path costs 4% of the command at 16 workers, and the first pass gains more than that
        cells = [(("wd-256", "cli", "d", a, 16), 1.04 / GAIN["slab"]) for a in ("cand", "slabonly")]
        r = rule.score(rows(*cells))
        self.assertFalse(r["gates"]["cand"]["primary_no_loss"])
        self.assertEqual(len(r["gates"]["cand"]["own_no_loss"]), 1)
        self.assertEqual((r["release"], r["fallback"]), ("re-run", "p1only"))

    def test_only_a_primary_loss_is_re_run(self):
        loss = (("wd-256", "fresh", "d", "cand", 4), 1.04 / GAIN["p1"])
        self.assertEqual(rule.score(rows(loss))["release"], "re-run")
        r = rule.score(rows(loss, (("silesia", "fresh", "d", "cand", 4), 1.07 / GAIN["p1"])))
        # (streaming and whole output on `slabonly` are 0.1.9's code, so this is no loss of its own)
        self.assertEqual(r["release"], "slabonly")

    def test_a_loss_that_goes_with_one_change_releases_the_other(self):
        for change, source in rule.OTHER.items():
            alone = rule.ALONE[change]
            cells = [
                (("silesia", "cli", "d", a, 10), 1.07 / gain(a, "cli", 10)) for a in ("cand", alone)
            ]
            r = rule.score(rows(*cells))
            self.assertEqual(r["release"], source, change)

    def test_a_small_loss_counts_only_where_the_changed_code_runs(self):
        for t, code in ((1, 0), (2, 1), (10, 1)):
            by = 1.01 / gain("cand", "fresh", t)
            r = rule.score(rows((("wd-256", "fresh", "d", "cand", t), by)))
            self.assertEqual(len(r["gates"]["cand"]["primary_no_loss"]), code, t)

    def test_memory_is_bounded(self):
        for by, failures in ((1.095, 0), (1.105, 1)):
            r = rule.score(rows(grow=[(("silesia", "fresh", "g", "cand", 4), by)]))
            self.assertEqual(len(r["gates"]["cand"]["memory_bound"]), failures)

    def test_a_control_out_of_range_is_invalid_except_on_the_disk(self):
        for file, contract, build, arms in rule.steps():
            for name, t in arms:
                if name == "dup":
                    for by in (0.94, 1.06):
                        r = rule.score(rows(((file, contract, build, name, t), by)))
                        self.assertEqual(r["valid"], contract == "cold")
                        self.assertEqual(r["release"], "cand" if contract == "cold" else None)

    def test_a_file_that_stays_in_the_cache_costs_only_the_cold_cells(self):
        made = {tuple(r[:6]): r[6:] for r in rows()}
        cold = [k for k in rule.schedule() if k[1] == "cold"]
        for stays in (cold[0], cold[100]):

            def sample(_bins, _files, key, _err):
                return None if key == stays else made[key]

            with (
                tempfile.TemporaryDirectory() as tmp,
                mock.patch.object(i9, "sample", sample),
                mock.patch.object(i9.q5, "health", dict),
                mock.patch.object(i9.q6, "steady"),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                got, measured = i9.measure(Path(tmp), None, None, None, True)
            self.assertFalse(measured)
            report = rule.score(got, measured)
            self.assertEqual(report["release"], "cand")
            self.assertNotIn("cold", {c["contract"] for c in report["cells"]})

    def test_the_summary_prints(self):
        for made in (rows(), rows(*undo("p1", "cand", "p1only"))):
            with contextlib.redirect_stdout(io.StringIO()) as said:
                i9.summary(rule.score(made))
            self.assertIn("release:", said.getvalue())

    def test_a_short_or_reordered_run_is_refused(self):
        whole = rows()
        with self.assertRaises(ValueError):
            rule.score(whole[:-1])
        whole[3], whole[4] = whole[4], whole[3]
        with self.assertRaises(ValueError):
            rule.score(whole)


if __name__ == "__main__":
    unittest.main()

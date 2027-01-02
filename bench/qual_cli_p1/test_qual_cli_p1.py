"""Offline tests of bench/qual_cli_p1/rule.py, pin.json overlay wiring, and launch_cli.c.

Covers the default two-change individual + combined mode (`changes=('cli', 'p1')`), standalone CLI
mode (`changes=()`), and live compilation/execution of `launch_cli.c`.
"""

import hashlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import rule  # noqa: E402

GAIN = {"cli": 0.85, "p1": 0.93}


def make_rows(*edits, grow=None, cold=True, changes=("cli", "p1")):
    """Synthesize a complete schedule where each active change speeds up its code paths."""
    out = []
    for i, key in enumerate(k for k in rule.schedule(changes) if cold or k[1] != "cold"):
        file, contract, build, _round, arm, t = key
        ns = (2e7 if contract == "ttfb" else 2e8) / t * (1 + 0.001 * (i * 7 % 5 - 2))
        if arm not in ("base", "dup") and file not in rule.SMALL:
            for c in rule.changed(contract, t, changes):
                if arm != f"no{c}":
                    ns *= GAIN[c]
        where = (file, contract, build, arm, t)

        def factor(items):
            by = 1.0
            for cell, x in items:
                if all(a in (None, b) for a, b in zip(cell, where)):
                    by *= x
            return by

        out.append([*key, int(ns * factor(edits)), int(ns), int(1e5 * factor(grow or ()))])
    return out


def flat_factor(file, contract, arm, t, changes):
    f = 1.0
    if arm not in ("base", "dup") and file not in rule.SMALL:
        for c in rule.changed(contract, t, changes):
            if arm != f"no{c}":
                f *= GAIN[c]
    return f


def undo(change, arm="cand", changes=("cli", "p1")):
    return [
        ((f, k, b, arm, t), 1 / GAIN[change])
        for f, k, b, arms in rule.steps(changes)
        for a, t in arms
        if a == arm and f not in rule.SMALL and change in rule.changed(k, t, changes)
    ]


class CombinedCliAndP1Rule(unittest.TestCase):
    CHANGES = ("cli", "p1")

    def test_pin_and_schedule_counts(self):
        self.assertEqual(rule.CHANGES, self.CHANGES)
        steps = list(rule.steps())
        arms = sum(len(s[3]) for s in steps)
        self.assertEqual((len(steps), arms), (22, 293))
        self.assertEqual(len(list(rule.schedule())), arms * (2 * rule.PAIRS + 1))

    def test_combined_passes_with_and_without_cold(self):
        r = rule.score(make_rows(changes=self.CHANGES), cold=True, changes=self.CHANGES)
        self.assertEqual((r["release"], r["verdict"]), ("cand", "VALID: PASS: every gate passes"))
        for c in r["cells"]:
            for ch, ratio_ci in c["own"].items():
                expected = 1.0 if c["file"] in rule.SMALL else GAIN[ch]
                self.assertAlmostEqual(ratio_ci[0], expected, places=2)
        r_no_cold = rule.score(
            make_rows(cold=False, changes=self.CHANGES), cold=False, changes=self.CHANGES
        )
        self.assertEqual(r_no_cold["release"], "cand")
        self.assertFalse(r_no_cold["cold"])

    def test_p1_no_gain_falls_back_to_cli_alone(self):
        r = rule.score(
            make_rows(*undo("p1", "cand", self.CHANGES), changes=self.CHANGES),
            changes=self.CHANGES,
        )
        self.assertTrue(r["own_gains"]["p1"])
        self.assertEqual(r["release"], "nop1")

    def test_cli_no_gain_falls_back_to_p1_alone(self):
        r = rule.score(
            make_rows(*undo("cli", "cand", self.CHANGES), changes=self.CHANGES),
            changes=self.CHANGES,
        )
        self.assertTrue(r["own_gains"]["cli"])
        self.assertEqual(r["release"], "nocli")

    def test_p1_regression_on_silesia_falls_back_to_cli_alone(self):
        edits = [
            (
                ("silesia", "stream", "d", arm, 10),
                1.08 / flat_factor("silesia", "stream", arm, 10, self.CHANGES),
            )
            for arm in ("cand", "nocli")
        ]
        r = rule.score(make_rows(*edits, changes=self.CHANGES), changes=self.CHANGES)
        self.assertEqual(r["release"], "nop1")

    def test_cli_ttfb_regression_falls_back_to_p1_alone(self):
        edits = [
            (
                ("wd-256", "ttfb", "d", arm, 10),
                1.04 / flat_factor("wd-256", "ttfb", arm, 10, self.CHANGES),
            )
            for arm in ("cand", "nop1")
        ]
        r = rule.score(make_rows(*edits, changes=self.CHANGES), changes=self.CHANGES)
        self.assertEqual(len(r["gates"]["cand"]["ttfb_no_delay"]), 1)
        self.assertEqual(r["release"], "nocli")

    def test_both_failing_releases_nothing(self):
        r = rule.score(
            make_rows(
                *undo("cli", "cand", self.CHANGES),
                *undo("p1", "cand", self.CHANGES),
                *undo("cli", "nop1", self.CHANGES),
                *undo("p1", "nocli", self.CHANGES),
                changes=self.CHANGES,
            ),
            changes=self.CHANGES,
        )
        self.assertIsNone(r["release"])

    def test_aa_controls_and_short_rows(self):
        bad_warm = (("wd-256", "cli", "d", "dup", 10), 1.06)
        self.assertFalse(
            rule.score(make_rows(bad_warm, changes=self.CHANGES), changes=self.CHANGES)["valid"]
        )
        noisy_cold = (("wd-256", "cold", "d", "dup", 10), 1.12)
        self.assertTrue(
            rule.score(make_rows(noisy_cold, changes=self.CHANGES), changes=self.CHANGES)["valid"]
        )
        whole = make_rows(changes=self.CHANGES)
        with self.assertRaises(ValueError):
            rule.score(whole[:-1], changes=self.CHANGES)
        whole[2], whole[3] = whole[3], whole[2]
        with self.assertRaises(ValueError):
            rule.score(whole, changes=self.CHANGES)


class StandaloneCliRule(unittest.TestCase):
    def test_standalone_mode_gates_and_rerun(self):
        r = rule.score(make_rows(changes=()), cold=True, changes=())
        self.assertEqual(r["release"], "cand")
        loss = (("wd-256", "stream", "d", "cand", 10), 1.04)
        self.assertEqual(rule.score(make_rows(loss, changes=()), changes=())["release"], "re-run")
        cell = ("wd-256", "cli", "d", "cand", 10)
        self.assertIsNone(
            rule.score(make_rows(grow=[(cell, 1.11)], changes=()), changes=())["release"]
        )


class LaunchCliHelper(unittest.TestCase):
    @unittest.skipUnless(shutil.which("gcc"), "gcc required")
    def test_launch_cli_io_and_ttfb(self):
        with tempfile.TemporaryDirectory() as tmp:
            tdir = Path(tmp)
            exe = tdir / "launch_cli"
            subprocess.run(
                [
                    "gcc",
                    "-O2",
                    "-Wall",
                    "-Wextra",
                    "-Wpedantic",
                    str(HERE / "launch_cli.c"),
                    "-o",
                    str(exe),
                ],
                check=True,
            )
            src = tdir / "in.bin"
            payload = b"hello world\n" * 4096
            src.write_bytes(payload)
            out_io, out_ttfb, err = tdir / "out_io", tdir / "out_ttfb", tdir / "err"

            res_io = subprocess.run(
                [str(exe), "io", str(src), str(out_io), str(err), "/bin/cat"],
                stdout=subprocess.PIPE,
                text=True,
                check=True,
            )
            fields_io = [int(x) for x in res_io.stdout.split()]
            self.assertEqual(len(fields_io), 5)
            self.assertEqual(fields_io[0], 0)
            self.assertGreater(fields_io[1], 0)
            self.assertEqual(
                hashlib.sha256(out_io.read_bytes()).hexdigest(),
                hashlib.sha256(payload).hexdigest(),
            )

            res_ttfb = subprocess.run(
                [str(exe), "ttfb", str(src), str(out_ttfb), str(err), "/bin/cat"],
                stdout=subprocess.PIPE,
                text=True,
                check=True,
            )
            fields_t = [int(x) for x in res_ttfb.stdout.split()]
            self.assertEqual(len(fields_t), 7)
            status, ttfb, wall, _cpu, rss, _flt, n_out = fields_t
            self.assertEqual((status, n_out), (0, len(payload)))
            self.assertTrue(0 < ttfb <= wall)
            self.assertGreater(rss, 0)
            self.assertEqual(out_ttfb.read_bytes(), payload)


if __name__ == "__main__":
    unittest.main()

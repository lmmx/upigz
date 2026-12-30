"""bench/compete: the schedule, the interval and the verdict, on made-up times. Decodes nothing."""

import json
import math
import random
import statistics
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "compete"))
import contracts as p  # noqa: E402
import measure  # noqa: E402


class Compete(unittest.TestCase):
    def test_critical_values(self):
        # scipy.stats.t.ppf
        for q, df, want in (
            (0.975, 7, 2.3646242516),
            (0.975, 55, 2.0040447833),
            (0.99875, 7, 4.5946382),
        ):
            self.assertAlmostEqual(p.t_quantile(q, df), want, places=5)

    def test_every_round_is_whole_and_mirrored(self):
        arms = p.arms("cli", "wd-256", [1, 2, 4])
        by = {}
        for r, a in p.rounds("t", arms, 3):
            by.setdefault(r, []).append(a)
        self.assertEqual(sorted(by), list(range(7)))
        for r in by.values():
            self.assertEqual(sorted(r), sorted(arms))
        for b in (1, 3, 5):
            self.assertEqual(by[b], by[b + 1][::-1])
        self.assertNotEqual(by[1], by[3])

    def test_serial_arms_are_asked_for_one_worker(self):
        parallel = {*p.PARALLEL_CLI, *p.PARALLEL_API, "duplicate"}
        for f in p.FILES:
            for c in p.CONTRACTS:
                for _, name, t in p.arms(c, f, [1, 4, 10, 20]):
                    self.assertTrue(t == 1 or name in parallel, (c, name, t))
        self.assertNotIn("rust-djinn", {a[1] for a in p.arms("cli", "wd-race", [1])})

    def test_every_arm_is_pinned_and_checks_unless_it_says_not(self):
        names = {a[1] for f in p.FILES for c in p.CONTRACTS for a in p.arms(c, f, [1])}
        known = {"gzfast-marker": "gzfast", "pigz-helpers": "pigz", "duplicate": "upigz"}
        for n in names:
            pin = p.PINS["candidates"][known.get(n, n)]
            self.assertTrue(pin.get("commit") or pin.get("sha256"), n)
        self.assertIn("--verify", p.PARALLEL_CLI["rapidgzip"])
        self.assertNotIn("--no-verify", " ".join(p.PARALLEL_CLI.values()))

    def test_interval_is_the_textbook_one_and_cancels_drift(self):
        rng = random.Random(1)
        r = [math.exp(rng.gauss(0.1, 0.05)) for _ in range(16)]
        pairs = [(math.log(a) + math.log(b)) / 2 for a, b in zip(r[::2], r[1::2])]
        m, h = statistics.mean(pairs), 2.3646242516 * statistics.stdev(pairs) / math.sqrt(8)
        for got, want in zip(p.interval(r), (m, m - h, m + h)):
            self.assertAlmostEqual(got, math.exp(want), places=6)
        self.assertGreater(p.interval(r, 20)[2], p.interval(r)[2])
        drift = [math.exp(x) for x in (0.1, -0.1) * 4]
        for x in p.interval(drift):
            self.assertAlmostEqual(x, 1)

    def test_verdict(self):
        for ratio, want in (
            ((1.2, 1.1, 1.3), "ahead"),
            ((0.8, 0.7, 0.9), "behind"),
            ((1, 0.97, 1.03), "level"),
            ((1.02, 1.01, 1.03), "level"),
            ((1.2, 0.9, 1.5), "unresolved"),
            ((1.04, 1.01, 1.07), "unresolved"),
        ):
            self.assertEqual(p.verdict(ratio), want, ratio)

    def test_a_run_is_read_whole_or_refused(self):
        threads, pairs = [1, 4], 2
        arms = p.arms("stream", "wd-256", threads)
        rows = [
            [r, *a, 10**9 * (2 if a[1] == "zlib-ng" else 1), 10**9, 1024]
            for r, a in p.rounds("t/wd-256", arms, pairs)
        ]
        head = {
            "file": "wd-256",
            "threads": threads,
            "pairs": pairs,
            "tag": "t",
            "contracts": "stream",
            "host": "h",
            "kernel": "k",
            "cpus": 4,
            "bins": {},
        }

        def read(rows):
            with tempfile.TemporaryDirectory() as d:
                f = Path(d) / "x.jsonl"
                f.write_text("\n".join(map(json.dumps, [head, *rows])))
                return measure.read(f)

        got = {(x["arm"], x["workers"]): x for x in read(rows)["points"]}
        self.assertAlmostEqual(got["zlib-ng", 1]["upigz_over"][0], 2)
        self.assertEqual(got["zlib-ng", 1]["verdict"], "ahead")
        self.assertAlmostEqual(got["duplicate", 4]["aa"][0], 1)
        self.assertAlmostEqual(got["upigz", 1]["gbps"][0], 0.268385295)
        slow = [[*r[:4], r[4] * 2 if r[2] == "duplicate" else r[4], *r[5:]] for r in rows]
        got = read(slow)
        self.assertFalse(got["valid"]["stream"])
        self.assertEqual({x["verdict"] for x in got["points"] if "verdict" in x}, {"withheld"})
        for bad in (rows[:-1], rows + rows[-1:], [rows[1], rows[0], *rows[2:]]):
            with self.assertRaises(ValueError):
                read(bad)

    def test_batches_only_ever_widen(self):
        drift = [
            math.exp(x) for x in (0, 0, 0, 0, 0.1, 0.1, 0.1, 0.1, 0, 0, 0, 0, 0.1, 0.1, 0.1, 0.1)
        ]
        self.assertGreater(p.interval(drift, 1, 2)[2], p.interval(drift)[2])
        with self.assertRaises(ValueError):
            p.interval(drift, 1, 3)

    def test_the_i9_plan(self):
        """Every step has upigz at each worker count, its control at 10, and only registered rivals."""
        i9 = json.loads((Path(p.__file__).parent / "i9.json").read_text())
        programs = {"launch"}
        self.assertEqual({s["file"] for s in i9["plan"]}, set(p.FILES))
        for s in i9["plan"]:
            self.assertEqual(s["pairs"] % s["batch"], 0)
            for c in s["contract"].split(","):
                arms = p.arms(c, s["file"], s["threads"], s["roster"])
                programs |= {Path(p.command(Path("/b"), Path("/f"), a)[0]).name for a in arms}
                rivals = {a[1] for a in arms} - {"upigz", "duplicate"}
                self.assertEqual(rivals, set(s["roster"][c]))
                self.assertNotIn("lean-zip", rivals)
                if c in p.CONTRACTS:
                    self.assertEqual([a[2] for a in arms if a[1] == "duplicate"], [10])
                    self.assertEqual([a[2] for a in arms if a[1] == "upigz"], s["threads"])
        self.assertEqual(programs, set(i9["bins"]))


if __name__ == "__main__":
    unittest.main()

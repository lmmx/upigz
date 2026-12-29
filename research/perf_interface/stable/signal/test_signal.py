"""Readback and fault-injection tests. Compile a tiny synthetic smoke case."""

import fcntl
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

if __package__:
    from . import check, length, read39, vm
else:
    import check
    import length
    import read39
    import vm


class Signal(unittest.TestCase):
    def test_frozen_limits(self):
        self.assertTrue(check.stability([1000]*24)["ok"])
        self.assertFalse(check.stability([999]*24)["ok"])
        for fit, gap in [(True, 200), (False, 201)]:
            group = [2000-gap]*12 + [2000+gap]*12
            self.assertEqual(check.stability(group)["ok"], fit)
            alt = [2000-gap]*2 + [2000+gap]*2
            self.assertEqual(check.stability(alt*6)["ok"], fit)
        for fit, gap in [(True, 300), (False, 301)]:
            self.assertEqual(check.stability([2000-gap, 2000+gap]*12)["ok"], fit)
        for valid, v in [(True, 850), (True, 1150), (False, 849), (False, 1151)]:
            self.assertEqual(check.ratios([1000]*24, [v]*24)["ok"], valid)
        m = dict(cpu=1_150_000, usage=1_285_000, wall=1_000_000)
        self.assertEqual(check.misses([m]*24, 1), 0)
        self.assertEqual(check.misses([m, dict(m, wall=999_999), dict(m, usage=1_285_001)], 1), 2)
        with self.assertRaises(ValueError):
            check.misses([dict(m, cpu=0)], 1)

    def test_synthetic_pair_sensitivity(self):
        v = [800, 800, 1200, 1200]*6
        raw = read39.sensitivity(v)
        self.assertEqual(raw["assignments"], 924)
        self.assertEqual(raw["alternate_pct"], 40)
        self.assertEqual(raw["chrono_pct"], 0)

    def test_negative_witnesses(self):
        raw = [100000, 104000, 50000, 50000, 2, 0, 50, 1, 3, 3, 3, 18, 1, 90000, 1, 2]
        args = ["direct", 1, 2, 3, 1, 1]
        self.assertEqual(check.parse(raw, *args)["claims"], [1, 2])
        for i, v in [(1, 104001), (4, False), (5, 1), (7, -1), (8, 2), (9, 2),
                     (10, 2), (11, 19), (12, 2), (13, 100001), (14, 2)]:
            with self.subTest(field=i), self.assertRaises(ValueError):
                check.parse(raw[:i] + [v] + raw[i+1:], *args)
        with self.assertRaises(ValueError):
            check.parse(raw[:-2] + [2, 1], *args)
        with self.assertRaises(ValueError):
            check.parse(raw[:-1], *args)

    def test_order(self):
        for b in range(0, 24, 2):
            for fn in [vm.order, length.order]:
                self.assertEqual(fn(b), fn(b+1)[::-1])
                self.assertEqual(len(fn(b)), len(set(fn(b))))

    def test_initial_replay(self):
        report = check.replay(vm.HERE / "vm.jsonl")
        self.assertEqual(report["sha256"], "d774d7e6c964bcafe94ddadd432a132cfd4b82619407ef1ba651a4f76ef29e2f")
        self.assertEqual(report["failures"], ["reset.0/a/wall/stability", "reset.2/b/wall/stability"])
        self.assertEqual(report["ratios"]["steady/b"]["wall"]["abs_pct"], [4.77, 31.588, 45.265])

    def test_length_replay(self):
        report = length.replay(vm.HERE / "length.jsonl")
        self.assertEqual(report["sha256"], "5605ea7007d607f24ff9c3491401d8234d1da37b85602b20c4c8e32891389c45")
        self.assertEqual(report["recommendation"], 12800)
        self.assertEqual(report["throttles"], 0)
        self.assertTrue(all(not x["failures"] for x in report["results"].values()))

    def test_bad_archive(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "bad.jsonl"
            rows = (vm.HERE / "vm.jsonl").read_text().splitlines(keepends=True)
            changed = json.loads(rows[1])
            changed[-1][11] += 1
            for bad in (rows[:-1], rows + rows[-1:], rows[:1] + rows[2:],
                        rows[:1] + [vm.canonical(changed)+"\n"] + rows[2:]):
                p.write_text("".join(bad))
                with self.assertRaises(ValueError):
                    check.replay(p)
            with self.assertRaises(ValueError):
                read39.read(p)

    def test_binary(self):
        with tempfile.TemporaryDirectory() as d, open("/tmp/cfarbench", "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            exe = Path(d) / "probe"
            subprocess.run(["gcc", *vm.FLAGS, vm.SOURCE, "-o", exe], check=True)
            cpu = str(min(os.sched_getaffinity(0)))
            for policy in ("signal", "broadcast", "direct"):
                for obs in range(3):
                    args = (policy, 17, 3, 221, 7, obs)
                    line = subprocess.check_output([exe, *map(str, args), cpu], text=True, timeout=5)
                    row = check.parse(list(map(int, line.split())), *args)
                    self.assertEqual(row["stamps"], [0, 2, 221][obs])
            for args in [
                ["wrong", "1", "2", "1", "0", "0", cpu],
                ["signal", "1", "2", "1", "0", "0", cpu, cpu],
                ["signal", "1", "21", "1", "0", "0", cpu],
                ["signal", "1", "2", "65537", "0", "0", cpu],
                ["signal", "1", "2", "1", "-1", "0", cpu],
                ["signal", "1", "2", "1", "0", "3", cpu],
                ["signal", "1", "2", "1", "0", "0", cpu+"x"],
            ]:
                proc = subprocess.run([exe, *args], text=True, capture_output=True, timeout=5)
                self.assertNotEqual(proc.returncode, 0)
                self.assertEqual(proc.stdout, "")


if __name__ == "__main__":
    unittest.main()

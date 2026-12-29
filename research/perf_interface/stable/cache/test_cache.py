"""Offline checks for cache probe mechanics, scoring and retained VM data."""

from importlib.util import module_from_spec, spec_from_file_location
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = spec_from_file_location("chase_study", HERE / "study.py")
study = module_from_spec(SPEC)
SPEC.loader.exec_module(study)
SPEC = spec_from_file_location("chase_stress", HERE / "stress.py")
stress = module_from_spec(SPEC)
SPEC.loader.exec_module(stress)


def fixture(change=lambda key, row: None):
    for cell in study.schedule():
        _, mode, power, n, arm = cell
        w = 1000000
        c = n * w
        spans = c if arm == "O" else 0
        row = [w, w, c, c, 0, 0, 0, 0, n << power,
               n * 2048 if mode == "huge" else 0, spans, spans]
        change(cell, row)
        yield study.encode([cell, row]) + "\n"


class TestStudy(unittest.TestCase):
    def test_counterbalance(self):
        cells = list(study.schedule())
        self.assertEqual(len(cells), 24 * 36)
        for b in range(0, 24, 2):
            fwd = [x[1:] for x in cells if x[0] == b]
            rev = [x[1:] for x in cells if x[0] == b + 1]
            self.assertEqual(len(set(fwd)), 36)
            self.assertEqual(fwd, rev[::-1])
        a = (0, "base", 20, 2, "A")
        self.assertEqual(study.arguments(a, [2, 3]),
                         study.arguments((*a[:-1], "B"), [2, 3]))
        self.assertEqual(study.score("".join(fixture()))["choice"], "base-20")

    def test_incomplete_reordered_extra(self):
        rows = list(fixture())
        for bad in [rows[:-1], rows + rows[:1], rows[::-1]]:
            with self.assertRaises(ValueError):
                study.score("".join(bad))

    def test_counters(self):
        key = (1, "huge", 23, 1, "O")
        good = [1000000] * 4 + [0] * 4 + [1 << 23, 2048, 999000, 997000]
        study.validate(key, good)
        for i, value in enumerate([0, 1013001, 0, 0, -1, 1, True, 1.0,
                                   (1 << 23) + 1, 0, 1000001, 0]):
            bad = good.copy()
            bad[i] = value
            with self.assertRaises(ValueError, msg=str(i)):
                study.validate(key, bad)
        with self.assertRaises(ValueError):
            study.validate((*key[:-1], "A"), good)

    def test_two_accounting_misses_and_third(self):
        def bad_usage(key, row):
            if key[0] < count:
                row[3] //= 2
        for count, expected in [(2, "base-20"), (3, None)]:
            report = study.score("".join(fixture(bad_usage)))
            self.assertEqual(report["choice"], expected)

    def test_aa_observer_and_coverage_refusal(self):
        def perturb(key, row):
            if key[-1] == "B":
                row[0] = row[1] = 1200000
            if key[-1] == "O":
                row[2] = row[3] = row[2] // 2
        report = study.score("".join(fixture(perturb)))
        self.assertIsNone(report["choice"])
        one = report["cases"]["base-20"]["widths"]["1"]
        self.assertEqual(set(one["failures"]),
                         {"B_over_A_wall", "O_over_A_cpu", "coverage_wall", "coverage_cpu"})
        self.assertEqual(one["B_over_A_wall"], [1.2, .2, .2])

    def test_separate_stability_dimensions(self):
        samples = [10] * 12 + [20] * 12
        _, mad, chrono, alt = study.dispersion(samples)
        self.assertGreater(mad, .15)
        self.assertGreater(chrono, .20)
        self.assertEqual(alt, 0)
        _, _, chrono, alt = study.dispersion([10, 10, 20, 20] * 6)
        self.assertEqual(chrono, 0)
        self.assertGreater(alt, .20)

    def test_ordering_stress(self):
        for b in range(24):
            block = stress.block(b)
            self.assertEqual(len(set(block)), 36)
            self.assertEqual([c[1:] for c in block],
                             [c[1:] for c in reversed(stress.block(b ^ 1))])
            for power, n in stress.CASES:
                for mode, allowed in [("grouped", (1, 2)), ("separated", (6, 12))]:
                    i, j = (block.index((b, mode, power, n, arm)) for arm in "AB")
                    self.assertIn(abs(j - i), allowed)

    def test_retained_stress(self):
        stress.check(HERE / "stress-vm")

    def test_retained_study(self):
        study.check(HERE / "vm")


def legacy_cycle(kib):
    """Mirror the construction in CP56 distillate/src/probe.rs, without timing."""
    lines = kib * 16
    perm = list(range(lines))
    x = 0x5150_C4A5_E001_0001 ^ kib
    for i in range(lines - 1, 0, -1):
        x ^= (x << 13) % 2**64
        x ^= x >> 7
        x ^= (x << 17) % 2**64
        j = x % i
        perm[i], perm[j] = perm[j], perm[i]
    buf = [0] * lines
    cur = 0
    for nxt in perm:
        if nxt != cur:
            buf[cur] = nxt
            cur = nxt
    buf[cur] = 0
    seen = set()
    cur = 0
    while cur not in seen:
        seen.add(cur)
        cur = buf[cur]
    return len(seen)


class TestChase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.exe = Path(cls.tmp.name) / "chase"
        study.build(cls.exe)
        cls.cpu = str(min(os.sched_getaffinity(0)))

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_legacy_coverage(self):
        rs = HERE.parents[1] / "distillate/src/probe.rs"
        self.assertEqual(sha256(rs.read_bytes()).hexdigest(),
                         "146bd72c8896e23437d12f22ab3be1cf97e738229dd5a982a8c9f9d3458d912a")
        self.assertEqual([legacy_cycle(kib) for kib in (128, 1024, 8192)],
                         [692, 5901, 9774])

    def test_new_cycle_and_early_closure(self):
        # Exercise setup and the pre-clock check only. A truncated cycle must fail.
        harness = Path(self.tmp.name) / "cover"
        source = r'''
#define main cli
#include "chase.c"
#undef main

int main(int argc, char **argv) {
    seed = 5721;
    team[0].cpu = atoi(argv[1]);
    for (U kib = 128; kib <= 8192; kib *= 8) {
        bytes = kib * 1024;
        nodes = bytes / 64;
        build(team);
        if (argc > 2) team[0].chain[0] = 0;
        warm(team);
        CHECK(!munmap(team[0].reservation, bytes + 3 * HP));
    }
    return 0;
}
'''
        subprocess.run(["gcc", *study.FLAGS, "-x", "c", "-", "-o", harness],
                       input=source, text=True, cwd=HERE, check=True)
        subprocess.run([harness, self.cpu], check=True)
        p = subprocess.run([harness, self.cpu, "truncate"], capture_output=True)
        self.assertEqual(p.returncode, 2)
        self.assertIn(b"i == nodes", p.stderr)

    def test_arguments(self):
        args = ["base", "128", "1048576", "5721", "0", self.cpu]
        for i, value in enumerate(["silent", "120", "1048577", "0", "2", "-1"]):
            bad = args.copy()
            bad[i] = value
            self.assertEqual(subprocess.run([self.exe, *bad], capture_output=True).returncode, 2)
        for extra in [[self.cpu], ["1024"], ["1x"]]:
            self.assertEqual(subprocess.run([self.exe, *args, *extra],
                                            capture_output=True).returncode, 2)


if __name__ == "__main__":
    unittest.main()

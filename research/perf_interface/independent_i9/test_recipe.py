"""Synthetic receipt tests only. Never start a benchmark from CI."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import recipe as r  # noqa: E402

HOST = dict(
    model="Intel i9-10900K CPU",
    host="synthetic",
    kernel="fixture",
    pairs=[[x, x + 10] for x in range(10)],
    turbo="0",
    thp="always [madvise] never",
    page=4096,
    policy=["intel_pstate", "powersave", "balance_performance"],
)


def sample(cell):
    mode, k, n, _ = cell
    phase = [1000000, 1000010, 1000000, 1000000, 0, 0, 1, 0]
    if mode in ("plain", "exit"):
        return [1000000, 1000, 1000000, 990000, pow(3, 2 * k, r.MASK)]
    if mode in ("base", "huge"):
        hp = mode == "huge"
        return (
            phase[:4]
            + [40 if hp else 20480]
            + phase[5:]
            + phase * 2
            + [81920 * hp] * 2
            + [160 * r.MIB]
        )
    if mode == "chase":
        return phase + [n * r.MIB]
    return phase + [
        800,
        800 if mode in ("signal", "broadcast") else 800 // n,
        800,
        320400 * pow(3, k, r.MASK) % r.MASK,
    ]


class Contract(unittest.TestCase):
    def test_grid(self):
        unique = set(r.cells())
        self.assertEqual(len(unique), 85)
        self.assertEqual(
            len(set(tuple(r.command(Path("."), c, r.placement(HOST["pairs"], c))) for c in unique)),
            85,
        )
        for b in range(0, r.BLOCKS, 2):
            self.assertEqual(r.order(b), r.order(b + 1)[::-1])
            self.assertEqual(set(r.order(b)), unique)
        self.assertEqual(r.placement(HOST["pairs"], ("chase", 128, 2, "packed")), [0, 10])

    def test_corrupt(self):
        for c in r.cells():
            for a in [
                sample(c)[:-1],
                sample(c) + [0],
                [False] + sample(c)[1:],
                sample(c)[:-1] + [17],
            ]:
                with self.assertRaises(ValueError):
                    r.parse(c, a)
        for index in [1, 4, 5, 12, 24]:
            c = ("huge", 0, 4, "spread")
            raw = sample(c)
            raw[index] = 123456
            with self.assertRaises(ValueError):
                r.parse(c, raw)

    def test_separate_gates(self):
        data = {c: [r.parse(c, sample(c)) for b in range(r.BLOCKS)] for c in r.cells()}
        self.assertTrue(r.assess(data)["valid"])
        for key, other in [("wall", "cpu"), ("cpu", "wall")]:
            c = ("exit", 1 << 18, 4, "spread")
            for row in data[c]:
                row["clock"][key] *= 2
            result = r.assess(data)
            self.assertFalse(result["calibration"])
            self.assertTrue(result[key + "_failures"])
            self.assertFalse(result[other + "_failures"])
            for row in data[c]:
                row["clock"][key] //= 2

    def test_drift_and_contrasts(self):
        data = {c: [r.parse(c, sample(c)) for b in range(r.BLOCKS)] for c in r.cells()}
        rows = data["inside", 4096, 4, "spread"]
        for row in rows:
            row["run"]["wall"] += 800
        self.assertEqual(r.assess(data)["paired"]["inside/4096/4/spread/outside/wall"]["median"], 1)
        for row in rows[:12]:
            row["run"]["wall"] *= 2
        self.assertTrue(r.assess(data)["wall_failures"])
        self.assertFalse(r.assess(data)["paired"])

    def test_environment(self):
        for fn, args in [
            (r.quality, ([0] * 19 + [510], 1)),
            (r.quality, ([0] * 20, r.QUIET + 1)),
            (r.check_heat, ([55000, 8], 9)),
            (r.check_heat, ([0, 9], 9)),
            (r.check_clock, ([800] * 43 + [4900] * 42,)),
            (r.check_clock, ([4900] * 84 + [0],)),
            (r.validate_host, ({**HOST, "pairs": [[0, 1]] * 10},)),
            (r.check_effort, ([0] * 3, [100, 800, 100])),
        ]:
            with self.assertRaises(ValueError):
                fn(*args)
        self.assertEqual(r.check_heat([95000, 10], 9), 10)
        r.check_clock([1210] * 40 + [4900] * 45)

    def test_accounting_misses(self):
        data = {c: [r.parse(c, sample(c)) for b in range(r.BLOCKS)] for c in r.cells()}
        rows = data["base", 1, 4, "spread"]
        for i in range(r.MISSES + 1):
            self.assertTrue(r.assess(data)["valid"])
            rows[i]["first"]["usage"] *= 2
        self.assertEqual(r.assess(data)["cpu_failures"], ["base/1/4/spread/first accounting"])
        rows[r.MISSES]["first"]["usage"] = 1000000
        self.assertTrue(r.assess(data)["valid"])
        rows[5]["first"]["usage"] = 0
        self.assertFalse(r.assess(data)["valid"])

    def test_replay(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            meta = dict(
                identity=r.identity(),
                bins=r.build(out),
                compiler="gcc fixture",
                machine=HOST,
                throttle=0,
            )
            (out / "commit.txt").write_text(meta["identity"]["revision"] + "\n")
            (out / "manifest.json").write_text(r.canon(meta) + "\n")
            lines = []
            for b in range(r.BLOCKS):
                lines.append([b, HOST, [0] * 20, 1, [0] * 3])
                for c in r.order(b):
                    lines.append([b, c, r.placement(HOST["pairs"], c), [50000, 0], 4900, sample(c)])
                lines.append([b, [55000, 0], [100, 500, 450]])

            def write(rows):
                (out / "raw.jsonl").write_text("".join(r.canon(row) + "\n" for row in rows))
                (out / "complete.json").write_text(
                    r.canon({x: r.sha(out / x) for x in ("manifest.json", "raw.jsonl")}) + "\n"
                )

            write(lines)
            self.assertTrue(r.replay(out)["valid"])
            # A throttle in HOT blocks is reported. One more refuses the run.
            for hot in (r.HOT, r.HOT + 1):
                rows = []
                for row in lines:
                    row = list(row)
                    if len(row) == 3:
                        row[1] = [55000, min(row[0] + 1, hot)]
                    elif len(row) == 6:
                        row[3] = [91000, min(row[0], hot)]
                    rows.append(row)
                write(rows)
                if hot == r.HOT:
                    got = r.replay(out)
                    self.assertTrue(got["valid"])
                    self.assertEqual(got["throttled_blocks"], list(range(hot)))
                    self.assertEqual(got["hottest"], 91000)
                else:
                    with self.assertRaises(ValueError):
                        r.replay(out)
            for broken in [lines[:-1], lines + [lines[-1]], lines[:1] + lines[2:3] + lines[2:]]:
                write(broken)
                with self.assertRaises(ValueError):
                    r.replay(out)


if __name__ == "__main__":
    unittest.main()

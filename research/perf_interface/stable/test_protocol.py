"""Invented counter fixtures. No decoder, physical run or accuracy evidence."""

import copy
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import protocol as p
import panel

PAIRS = [[i, i + 10] for i in range(10)]
HOST = dict(
    host="synthetic",
    kernel="test",
    model="i9-10900K fixture",
    pairs=PAIRS,
    policy=["intel_pstate", "powersave", "balance_performance"],
    turbo="0",
    thp="always [madvise] never",
    page=4096,
    quota="unlimited",
    affinity=list(range(20)),
    online=list(range(20)),
)
REVISION = "a" * 40
MS = 1_000_000


def raw(c, a, pairs):
    n = max(1, c.n)
    cpu = MS * n
    header = [MS, MS, cpu, cpu, 0, 0, 0, 0]
    if c.family == "pages":
        thp = 81920 if c.mode == "huge" else 0
        first = header.copy()
        first[4] = 40 if thp else 20480
        return first + header + [MS, MS, MS, MS, 0, 0, 0, 0] + [thp, thp, 160 << 20]
    if c.family == "cache":
        return header + [
            c.count * n,
            n * max(c.k, 2048) if c.mode == "huge" else 0,
            cpu if a == "O" else 0,
            cpu if a == "O" else 0,
        ]
    if c.family == "cpu":
        jobs = n * c.count
        span = 920000 // c.count
        starts = [1000 if c.n else 10000 + j * span for j in range(jobs)]
        return dict(
            zip(p.old.FIELDS, header, strict=True),
            issuer=10000 if c.n else MS,
            product=pow(3, 4 * c.k, 1 << 64),
            loops=jobs * span,
            threads=jobs * span if a == "X" else 0,
            jobs=jobs,
            parked=0,
            spans=[span] * jobs,
            processors=c.lanes(pairs) * c.count,
            entry=starts if a == "X" else [0] * jobs,
            leave=[s + span for s in starts] if a in "EX" else [0] * jobs,
        )
    jobs = c.count
    offset = 0 if c.family == "queue" else c.warm
    product = jobs * (jobs + 1 + 2 * offset) // 2 * pow(3, c.k, 1 << 64) % (1 << 64)
    claims = [jobs // n] * n
    if c.family == "queue":
        return (
            header
            + [
                jobs,
                jobs,
                jobs,
                product,
                (jobs + 199) // 200 if a == "O" else 0,
                32000 if a == "O" else 0,
            ]
            + claims
        )
    return (
        header
        + [
            jobs,
            jobs if c.mode == "single" else jobs // n,
            jobs,
            product,
            jobs * c.tours * 2048,
            2048 * n,
        ]
        + claims
    )


def fixture():
    meta = dict(
        machine=HOST,
        bins={k: "b" * 64 for k in p.SOURCES},
        compiler="gcc synthetic",
        flags=p.old.FLAGS,
        throttle=0,
        machinery=p.digest(),
        revision=REVISION,
    )
    lines = []
    for b in range(24):
        start = b * 40 * 10**9
        lines.append([b, HOST, [1] * 20, 1, [start, start, start]])
        for c, a in p.order(b, True):
            lines.append(
                [b, c.key(), a, c.args(a, PAIRS), [50000, 0], 4900, raw(c, a, PAIRS), 5 * MS]
            )
        lines.append([b, [50000, 0], [start + 30 * 10**9] * 3])
    return meta, lines


class Protocol(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.meta, cls.lines = fixture()

    def check(self, lines):
        return p.validate(self.meta, lines, REVISION, self.meta["machinery"])

    def test_full_panel(self):
        r = self.check(self.lines)
        self.assertEqual(r["failures"], [])
        self.assertFalse(r["release"])
        self.assertEqual((len(r["calibration"]), len(r["paired"])), (101, 96))
        self.assertEqual(len(r["diagnostics"]), 261)
        self.assertTrue(all(v == [0, 0, 0] for v in r["paired"].values()))
        self.assertEqual(p.plan()["children"], 4920)

    def test_nonzero_contrasts(self):
        data = {}
        for c, a in p.order(0, True):
            rows = data[c, a] = [c.parse(a, PAIRS, raw(c, a, PAIRS)) for _ in range(24)]
            for r in rows:
                if c.mode == "broadcast":
                    r["run"]["wall"] -= c.count
                if c.mode == "inside":
                    r["run"]["wall"] += c.count
                if c.family == "pages":
                    r["first"]["wall"] += 81920
        result = p.summarize(data)
        self.assertTrue(result["quality_pass"])
        for name, v in result["paired"].items():
            expected = 0
            if name.endswith("/wall"):
                if name.startswith(("queue/broadcast/", "mix/allocate/")):
                    expected = -1
                if name.startswith("mix/inside/"):
                    expected = 1
                if name.endswith("/rewrite/wall"):
                    expected = 1 / 1024
            self.assertEqual(v, [expected] * 3, name)

    def test_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            def emit(name, value):
                (root / name).write_text(p.canon(value) + "\n")

            meta = copy.deepcopy(self.meta)
            for k in p.SOURCES:
                (root / k).write_bytes(b"synthetic fixture " + k.encode())
                meta["bins"][k] = p.old.sha(root / k)
            emit("manifest.json", meta)
            (root / "raw.jsonl").write_text("".join(p.canon(r) + "\n" for r in self.lines))
            emit("complete.json", {k: p.old.sha(root / k) for k in ("manifest.json", "raw.jsonl")})
            pin = p.old.sha(root / "complete.json")
            emit("review.json", self.check(self.lines))

            def replay():
                return p.readback(root, REVISION, meta["machinery"], pin)

            self.assertTrue(replay()["quality_pass"])
            emit("review.json", {})
            with self.assertRaisesRegex(ValueError, "review mismatch"):
                replay()
            (root / "cache").write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "binary hashes"):
                replay()
            (root / "raw.jsonl").write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "completion hash"):
                replay()
            emit("complete.json", {})
            with self.assertRaisesRegex(ValueError, "external completion"):
                replay()

    def test_order(self):
        for physical in (True, False):
            ref = set(p.order(0, physical))
            for i in range(0, 24, 2):
                cells = p.order(i, physical)
                self.assertEqual(ref, set(cells))
                self.assertEqual(len(ref), len(cells))
                self.assertEqual(cells[::-1], p.order(i + 1, physical))
                for c, a in cells:
                    self.assertEqual(c.args("A", PAIRS), c.args("B", PAIRS))
        self.assertFalse(set(panel.spec.vm_cases()) & set(p.proposal()))

    def test_pin_and_structure(self):
        with self.assertRaises(ValueError):
            p.validate(self.meta, self.lines, "c" * 40, self.meta["machinery"])
        for lines in (
            self.lines[1:],
            self.lines[:-1],
            self.lines + [[]],
            self.lines[:1] + self.lines[2:4] + self.lines[1:],
        ):
            with self.assertRaises(ValueError):
                self.check(lines)
        for i, j, value in [
            (0, 2, [501] * 20),
            (0, 3, 11),
            (1, 0, False),
            (1, 3, ["-1"]),
            (1, 4, [0, 0]),
            (1, 5, 0),
            (1, 7, 1),
            (206, 2, [1, 2, 3]),
        ]:
            lines = self.lines.copy()
            lines[i] = lines[i].copy()
            lines[i][j] = value
            with self.assertRaises(ValueError):
                self.check(lines)

    def test_quiet_and_issuer(self):
        lines = self.lines.copy()
        lines[207] = lines[207].copy()
        lines[207][3] = 6
        with self.assertRaisesRegex(ValueError, "quiet duration"):
            self.check(lines)
        lines = self.lines.copy()
        i = next(
            i
            for i, r in enumerate(lines)
            if len(r) == 8 and r[1].startswith("cpu/") and r[2] == "A"
        )
        lines[i] = copy.deepcopy(lines[i])
        lines[i][6]["issuer"] = lines[i][6]["cpu"] + 1
        with self.assertRaisesRegex(ValueError, "issuer accounting"):
            self.check(lines)

    def test_bad_frequency_and_throttle(self):
        lines = copy.deepcopy(self.lines)
        for row in lines[1:120]:
            row[5] = 3400
        with self.assertRaisesRegex(ValueError, "frequency"):
            self.check(lines)
        lines = copy.deepcopy(self.lines)
        for row in lines:
            if len(row) == 8:
                row[4][1] = min(5, row[0] + 1)
            elif len(row) == 3:
                row[1][1] = min(5, row[0] + 1)
        with self.assertRaisesRegex(ValueError, "throttle"):
            self.check(lines)

    def test_corruption(self):
        for c, a in p.order(0, True):
            v = raw(c, a, PAIRS)
            for field in (
                ("product", "major", "jobs", "processors")
                if c.family == "cpu"
                else (5, 24, 26)
                if c.family == "pages"
                else (5, 8, 9 if c.family == "cache" else 11)
            ):
                bad = copy.deepcopy(v)
                bad[field] = 1 if field == "processors" else bad[field] + 1
                with self.assertRaises((ValueError, TypeError), msg=(c, a, field)):
                    c.parse(a, PAIRS, bad)

    def test_vm_contract(self):
        data = {}
        for c, a in p.order(0, False):
            data[c, a] = [c.parse(a, [], raw(c, a, [])) for _ in range(24)]
        self.assertEqual(len(panel.tests(data)), 24)
        self.assertFalse(p.assess(data, False)["quality_pass"])  # 20 workers on four lanes
        key = next(c for c, a in data if c.family == "queue")
        self.assertIn(None, panel.tests(data, {key}).values())

    def test_quality_refuses_everything(self):
        lines = self.lines.copy()
        for i, row in enumerate(lines):
            if len(row) == 8 and row[1].startswith("cache/") and row[2] == "B":
                lines[i] = copy.deepcopy(row)
                lines[i][6][0:2] = [1_090_000] * 2
        r = self.check(lines)
        self.assertFalse(r["quality_pass"])
        self.assertTrue(any("A/A precision" in s for s in r["failures"]))
        self.assertEqual((r["calibration"], r["paired"]), ({}, {}))

    def test_thresholds(self):
        data = {}
        for c, a in p.order(0, True):
            data[c, a] = [c.parse(a, PAIRS, raw(c, a, PAIRS)) for _ in range(24)]
        key = next(c for c, a in data if c.family == "cpu" and c.n == 4)
        rows = data[key, "A"]

        def failures():
            return p.assess(data, True)["failures"]

        for r in rows[:2]:
            r["run"]["usage"] = 1000
        self.assertEqual(failures(), [])
        rows[2]["run"]["usage"] = 1000
        self.assertTrue(any("accounting" in f for f in failures()))
        for r in rows:
            r["run"]["cpu"] = r["run"]["usage"] = MS
        self.assertTrue(any("coverage" in f for f in failures()))
        self.assertTrue(any("observer" in f for f in failures()))
        data[key, "E"][0]["run"]["issuer"] = 10 * MS
        self.assertTrue(any("exit accounting" in f for f in failures()))
        for i, r in enumerate(rows):
            r["run"]["wall"] = MS if i < 12 else 2 * MS
        self.assertTrue(any("stability" in f for f in failures()))


if __name__ == "__main__":
    unittest.main()

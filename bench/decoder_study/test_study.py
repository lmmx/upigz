"""Synthetic fixtures only. No decoder execution or physical dispatch."""

import gzip
import hashlib
import json
import tempfile
import unittest
from collections import Counter, defaultdict
from pathlib import Path

import adapters
import host
import plan
import report
import study
from inputs import PINS, check, sha

STATE = dict(max_mc=54000, max_khz=4800000, throttle=0)


def fake(c):
    pin = PINS[c["corpus"]]
    ns = 2000000 if c["arm"].startswith("rapidgzip") else 1000000
    return {
        **c,
        "host": STATE,
        "ns": ns,
        "wall_ns": ns,
        "cpu_us": 800,
        "process_us": 800,
        "bytes": pin["raw_bytes"],
        "stdout_bytes": pin["raw_bytes"],
        "sha256": pin["raw_sha256"],
        "release_ns": 0,
        "peak_kib": 5000,
        "threads_seen": 0,
        "status": 0,
        "chunks": 3,
        "span_ns": 3000000,
        "other_s": 0,
    }


def rows(path, items):
    with gzip.open(path, "wt") as f:
        for item in items:
            f.write(json.dumps(item) + "\n")


def fixture(root):
    files = study.machine_files()
    manifest = dict(
        host=dict(
            profile="i9",
            cpus=list(range(20)),
            topology={i: [0, i % 10] for i in range(20)},
            model="Intel i9-10900K",
            quota={".": "max 100000"},
            hypervisor=False,
        ),
        commit="a" * 40,
        build={k: files.get(k, "b" * 64) for k in host.build_names()},
        initial=STATE,
        machinery=files,
        commands=study.commands("i9"),
        inputs=PINS,
    )
    study.write(root / study.PAYLOAD[0], manifest)

    def good(c):
        r = fake(c)
        if c["mode"] == "fresh":
            r.update(release_ns=50000, wall_ns=r["ns"] + 100000)
        return r

    rows(root / study.PAYLOAD[1], map(good, adapters.exact_cells("i9")))

    def bad(c, fault):
        cli = c["mode"] == "cli" and c["arm"] in (
            "rapidgzip",
            "rapidgzip-512",
            "pigz",
            "gzip",
            "igzip",
            "libdeflate-gunzip",
        )
        msg = {
            "isal": "ISA-L gzip",
            "libdeflate": "libdeflate gzip",
            "zlib": "zlib gzip",
            "zlib-ng": "zlib gzip",
            "libdeflate-gunzip": "file corrupt or not in gzip format",
            "igzip": "Error encountered while decompressing",
        }
        return {
            **c,
            "host": STATE,
            "status": 1 if cli else 2,
            "input_sha256": adapters.FAULTS[fault],
            "fault": fault,
            "stderr": msg.get(
                c["arm"],
                dict(crc="CRC-32 mismatch", isize="ISIZE mismatch", short="truncated")[fault],
            ),
        }

    rows(
        root / study.PAYLOAD[2],
        (bad(c, f) for f in adapters.FAULTS for c in adapters.controls("i9")),
    )
    rows(root / study.PAYLOAD[3], map(good, plan.schedule("i9")))
    (root / study.PAYLOAD[4]).write_bytes(gzip.compress(b"test fixture"))
    seal(root)


def seal(root):
    study.write(
        root / "complete.json",
        dict(hashes={n: sha(root / n) for n in study.PAYLOAD}, seconds=20, final=STATE),
    )


class Study(unittest.TestCase):
    def test_member(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "data.gz"
            raw = b"one" * 10000
            gz = gzip.compress(raw)
            for suffix in (b"", b"x", gzip.compress(b"")):
                path.write_bytes(gz + suffix)
                pin = dict(
                    gz_bytes=path.stat().st_size,
                    gz_sha256=sha(path),
                    raw_bytes=len(raw),
                    raw_sha256=hashlib.sha256(raw).hexdigest(),
                )
                if suffix:
                    with self.assertRaises(ValueError):
                        check(path, pin)
                else:
                    check(path, pin)
                with self.assertRaises(ValueError):
                    check(path, {**pin, "raw_sha256": "0" * 64})

    def test_schedule(self):
        for profile, total in (("local", 1224), ("i9", 2226)):
            data = list(plan.schedule(profile))
            self.assertEqual(len(data), total)
            by_round = defaultdict(list)
            for r in data:
                item = tuple(r[k] for k in ("corpus", "cpus", "mode", "arm"))
                by_round[r["round"]].append(item)
            for i in range(0, len(by_round), 2):
                self.assertEqual(by_round[i], by_round[i + 1][::-1])
            counts = Counter(item for rnd in by_round.values() for item in rnd)
            for cell in plan.panels(profile):
                _, n, m = cell
                self.assertEqual(
                    plan.command("repaired", m, n, "p", 5), plan.command("duplicate", m, n, "p", 5)
                )
                for a in plan.arms(m, n):
                    self.assertEqual(counts[(*cell, a)], 48 if cell == plan.PRIMARY else 6)
                    if n > 1:
                        self.assertNotIn(
                            a,
                            (
                                "igzip",
                                "isal",
                                "libdeflate",
                                "libdeflate-gunzip",
                                "gzip",
                                "zlib",
                                "zlib-ng",
                            ),
                        )
                    if a.startswith("rapidgzip") and m == "cli":
                        self.assertIn("--verify", plan.command(a, m, n, "p", 5))

    def test_paired(self):
        self.assertEqual(report.ratio([3, 1] * 3, [1, 3] * 3), (1, 1, 1))
        self.assertEqual(report.ratio([2] * 48, [1] * 48), (2, 2, 2))
        self.assertIn("VM", report.decision("local", {}, []))

    def test_replay(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            fixture(root)
            _, health, seen, samples = report.verify(root)
            table = list(report.summarize("i9", seen, samples))
            self.assertIn("less time", report.decision("i9", health, table))
            self.assertIn("INVALID", report.decision("i9", {"quality": False}, table))
            primary = [
                r
                for r in table
                if (r["corpus"], r["cpus"], r["mode"]) == plan.PRIMARY
                and r["arm"].startswith("rapidgzip")
            ]
            primary[0]["hi"] = primary[0]["lo"] = 0.7
            self.assertIn("inconclusive", report.decision("i9", health, table))
            primary[1]["hi"] = primary[1]["lo"] = 0.7
            self.assertIn("Both rapidgzip", report.decision("i9", health, table))
            primary[0]["aa_ok"] = False
            self.assertIn("INVALID", report.decision("i9", health, table))
            mutations = [
                (0, lambda x: x.pop("commit")),
                (0, lambda x: x["host"].update(quota={"nested": "100000 100000"})),
                (0, lambda x: x["commands"].pop()),
                (1, lambda x: x[0].update(sha256="0" * 64)),
                (2, lambda x: x[0].update(stderr="No such file or directory")),
                (2, lambda x: x[0].update(status=0)),
                (3, lambda x: x.pop()),
                (3, lambda x: x.append(x[0])),
                (3, lambda x: x[0].update(round=999)),
                (3, lambda x: x[0].update(process_us=1000000000)),
                (3, lambda x: x[0]["host"].update(throttle=1)),
            ]
            for i, mutate in mutations:
                with self.subTest(mutate=mutate):
                    p = root / study.PAYLOAD[i]
                    orig = p.read_bytes()
                    data = list(report.lines(p)) if i else json.loads(orig)
                    mutate(data)
                    (rows if i else study.write)(p, data)
                    seal(root)
                    with self.assertRaises((KeyError, ValueError)):
                        report.verify(root)
                    p.write_bytes(orig)
            with self.assertRaises(ValueError):
                report.verify(root)
            (root / "complete.json").unlink()
            with self.assertRaises(FileNotFoundError):
                report.verify(root)

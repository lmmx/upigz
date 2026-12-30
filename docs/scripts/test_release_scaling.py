"""Synthetic receipts only. Never time a decoder in these tests."""

import hashlib
import io
import json
import subprocess
import sys
import tarfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs/scripts"))
import release_scaling as public  # noqa: E402
from release_scaling import v1  # noqa: E402

VERSION = "0.1.0"


def samples():
    return [
        [r, track, arm, t, 200_000_000 if arm == "libdeflate" else 600_000_000 // t]
        for r, track, arm, t in v1.plan()
    ]


def lines(records):
    return b"".join(json.dumps(row).encode() + b"\n" for row in records)


def receipt(changes):
    """Model the exact one-directory bundle with rehashed contents for negative tests."""
    head, stamp = "1" * 40, "20300101T000000Z"
    p = v1.pin(VERSION)
    machine = dict(
        host=p["host"],
        cpu=p["cpu"],
        virtual=False,
        quota=[],
        cores=10,
        sockets=1,
        logical=20,
        affinity=list(range(20)),
    )
    identity = dict(head=head, pin=p, machine=machine, dry=False)
    health = dict(
        temp_mc=50000,
        throttles=[0] * 20,
        khz=[4500000] * 20,
        governors=["powersave"],
        quota=[],
        load=0.5,
    )
    commands = [
        {"file": f, "command": "gcc -march=x86-64-v3 -O2 -DNDEBUG"}
        for f in ("gzip.c", "gzip_decompress.c", "deflate_decompress.c")
    ]
    rows = samples()
    files = {n: b"test" for n in (*v1.MANIFEST, "toolchain.txt", "console.log")}
    files.update(
        {
            "outcome.txt": b"VALID\n",
            "identity.json": json.dumps(identity).encode(),
            "compile_commands.json": json.dumps(commands).encode(),
            "samples.jsonl": lines(rows),
            "checks.jsonl": lines([*a, p["decoded_sha256"]] for a in v1.arms()),
            "health.jsonl": lines([health] * (len(rows) + 1)),
            "report.json": json.dumps(v1.score(rows)).encode(),
        }
    )
    changes(files, identity)
    files["identity.json"] = json.dumps(identity).encode()
    files["SHA256SUMS"] = "".join(
        f"{hashlib.sha256(files[n]).hexdigest()}  {n}\n" for n in v1.MANIFEST
    ).encode()
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name, content in files.items():
            info = tarfile.TarInfo(stamp + "/" + name)
            info.size = len(content)
            tar.addfile(info, io.BytesIO(content))
    data = buf.getvalue()
    sha = hashlib.sha256(data).hexdigest()
    path = f"i9-release-0-1-0/{stamp}.tar.gz"
    return dict(commit="2" * 40, head=head, sha256=sha, bundle=path), {
        path: data,
        path + ".sha256": f"{sha}  {stamp}.tar.gz\n".encode(),
    }


class ReleaseScaling(unittest.TestCase):
    def test_registration(self):
        # The freeze applies to the ready commit. Adding a receipt or registering another
        # version later changes the series file, never the frozen historical head.
        if len(v1.SERIES["releases"]) == 1 and v1.SERIES["releases"][0]["receipt"] is None:
            subprocess.run(
                ["sha256sum", "-c", "bench/i9-release-0.1.0.frozen"], cwd=ROOT, check=True
            )
        self.assertEqual(v1.pin(VERSION)["source"], "51a749245555a530501068bec645f311b0f9a322")
        self.assertEqual(v1.SERIES["libdeflate"], "1.25")

    def test_extend_series_without_research_fallback(self):
        first = {**v1.SERIES["releases"][0], "receipt": None}
        second = {**first, "version": "0.2.0", "source": "3" * 40}
        with patch.dict(v1.SERIES, releases=[first, second]):
            data, table = public.build(lambda *_: self.fail("must not search research bundles"))
            self.assertEqual([r["tracks"] for r in data["releases"]], [None, None])
            self.assertEqual(table.count("Awaiting verified"), 2)
        for seq in ([second], [first, first], [first, second, first]):
            with patch.dict(v1.SERIES, releases=seq), self.assertRaises(ValueError):
                public.build(None)
        with (
            patch.dict(v1.SERIES, releases=[first, {**second, "libdeflate": "1.24"}]),
            self.assertRaisesRegex(ValueError, "override"),
        ):
            public.build(None)

    def test_exclusion_explains_only_the_matching_gap(self):
        first = {**v1.SERIES["releases"][0], "receipt": None}
        second = {**first, "version": "0.2.0", "source": "3" * 40}
        note = {"reason": "control", "url": "https://example.org/journal"}
        excluded = {(VERSION, first["source"]): note, ("0.2.0", "2" * 40): note}
        with patch.dict(v1.SERIES, releases=[first, second]):
            data, table = public.build(None, exclusions=excluded)
            a, b = data["releases"]
            self.assertEqual(a["exclusion"], note)
            self.assertIsNone(a["tracks"])
            self.assertIsNone(a["receipt"])
            self.assertNotIn("exclusion", first)
            self.assertNotIn("exclusion", b)
            self.assertEqual(table.count("Invalid · control check failed"), 1)
            self.assertEqual(table.count("Awaiting verified"), 1)

    def test_publication_precedes_measurement(self):
        first = {**v1.SERIES["releases"][0], "receipt": None}
        src = "3" * 40
        date = "2030-01-01"

        def git(*cmd):
            if cmd[0] == "for-each-ref":
                return "\n".join(
                    f"refs/tags/v{s} {date}" for s in ("0.0.1", "0.10.0", "0.2.0", "1.0.0-rc.1")
                )
            if cmd[0] == "rev-parse":
                if cmd[1].startswith("refs/tags/"):
                    return src if cmd[1].startswith("refs/tags/v0.2.") else "4" * 40
                return "5" * 40
            self.assertEqual(cmd[0], "show")
            version = "0.2.0" if cmd[1].startswith(src) else "0.10.0"
            if cmd[1].endswith(":Cargo.toml"):
                return f'[package]\nname = "upigz"\nversion = "{version}"'
            self.assertTrue(cmd[1].endswith(f":bench/releases/{version}.toml"))
            return (
                f'version = "{version}"\nqualified = true\nevidence = ["research"]\n[source]\n'
                + "".join(f'"{p}" = "{"5" * 40}"\n' for p in ("src", "Cargo.toml", "Cargo.lock"))
            )

        tags = list(public.published_tags(git))
        with patch.dict(v1.SERIES, releases=[first]):
            data, table = public.build(None, [*tags, (VERSION, first["source"], date)])
            self.assertEqual([r["version"] for r in data["releases"]], [VERSION, "0.2.0", "0.10.0"])
            self.assertEqual(data["releases"][0]["date"], first["date"])
            self.assertIsNone(data["releases"][1]["crate_sha256"])
            self.assertTrue(all(r["tracks"] is None for r in data["releases"]))
            self.assertEqual(table.count("awaiting archive pin"), 2)
            self.assertNotIn("research", table)
            with self.assertRaisesRegex(ValueError, "differs"):
                public.build(None, [(VERSION, src, date)])

    def test_design(self):
        grid = list(v1.arms())
        self.assertEqual(
            [k for k in grid if k[1] == "libdeflate"],
            [("fresh", "libdeflate", 1), ("cli", "libdeflate", 1)],
        )
        self.assertEqual(len(grid), 32)
        rows = samples()
        self.assertEqual(len(rows), 1056)
        for b in range(1, 33, 2):
            self.assertEqual(
                [row[1:] for row in rows if row[0] == b],
                [row[1:] for row in reversed(rows) if row[0] == b + 1],
            )
        rows[0][-1] = 1  # warmup has no weight
        tracks = v1.score(rows)
        self.assertIsNone(tracks["stream"]["baseline"])
        for track, result in tracks.items():
            for point in result["points"]:
                t = point["threads"]
                self.assertAlmostEqual(point["gbps"][0], 268385295 / (600000000 // t))
                if track == "stream":
                    self.assertIsNone(point["relative"])
                else:
                    self.assertAlmostEqual(point["relative"][0], 200000000 / (600000000 // t))

    def test_reject_partial_noisy_or_reordered(self):
        rows = samples()
        for bad in [rows[:-1], rows[::-1], rows + rows[:1]]:
            with self.assertRaises(ValueError):
                v1.score(bad)
        for row in rows:
            if row[1:3] == ["stream", "duplicate"]:
                row[-1] *= 2
        with self.assertRaisesRegex(ValueError, "stream A/A"):
            v1.score(rows)

    def test_replay(self):
        rec, store = receipt(lambda *_: None)
        read = lambda commit, name: store[name]
        self.assertEqual(public.replay(VERSION, rec, read), v1.score(samples()))
        with self.assertRaises(ValueError):
            public.replay(VERSION, {**rec, "sha256": "0" * 64}, read)
        store[rec["bundle"] + ".sha256"] += b"bad"
        with self.assertRaises(ValueError):
            public.replay(VERSION, rec, read)

    def test_reject_incompatible_evidence(self):
        for change in [
            lambda f, i: i.update(dry=True),
            lambda f, i: i["machine"].update(virtual=True),
            lambda f, i: i["machine"].update(quota=["400000 100000"]),
            lambda f, i: i["pin"].update(libdeflate="1.23"),
            lambda f, i: i["pin"].update(source="d669270d"),
            lambda f, i: i["pin"].update(gzip_sha256="0" * 64),
            lambda f, i: f.update({"outcome.txt": b"INVALID\n"}),
            lambda f, i: f.update({"checks.jsonl": b""}),
            lambda f, i: f.update({"samples.jsonl": b""}),
            lambda f, i: f.update({"compile_commands.json": b"[]"}),
            lambda f, i: f.update({"report.json": b"{}"}),
        ]:
            rec, store = receipt(change)
            with self.assertRaises(ValueError):
                public.replay(VERSION, rec, lambda commit, name: store[name])

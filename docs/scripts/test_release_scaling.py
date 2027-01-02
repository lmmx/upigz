"""Release pin checks and synthetic receipts. Never time a decoder in these tests."""

import hashlib
import io
import json
import math
import subprocess
import sys
import tarfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs/scripts"))
import release_scaling as public  # noqa: E402
from release_scaling import protocol  # noqa: E402

VERSION = "0.1.0"


def samples():
    return [
        [r, track, arm, t, 200_000_000 if arm == "libdeflate" else 600_000_000 // t]
        for r, track, arm, t in protocol.plan()
    ]


def lines(records):
    return b"".join(json.dumps(row).encode() + b"\n" for row in records)


def receipt(changes):
    """Model the exact one-directory bundle with rehashed contents for negative tests."""
    head, stamp = "1" * 40, "20300101T000000Z"
    p = protocol.pin(VERSION)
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
    files = {n: b"test" for n in (*protocol.MANIFEST, "toolchain.txt", "console.log")}
    files.update(
        {
            "outcome.txt": b"VALID\n",
            "identity.json": json.dumps(identity).encode(),
            "commits.txt": f"head {head}\ncrate {p['source']}\n".encode(),
            "inputs.txt": "".join(
                f"{p[k]}  {k}\n"
                for k in ("crate_sha256", "lib_sha256", "gzip_sha256", "decoded_sha256")
            ).encode(),
            "compile_commands.json": json.dumps(commands).encode(),
            "samples.jsonl": lines(rows),
            "checks.jsonl": lines([*a, p["decoded_sha256"]] for a in protocol.arms()),
            "health.jsonl": lines([health] * (len(rows) + 1)),
            "report.json": json.dumps(protocol.score(rows)).encode(),
        }
    )
    changes(files, identity)
    files["identity.json"] = json.dumps(identity).encode()
    files["SHA256SUMS"] = "".join(
        f"{hashlib.sha256(files[n]).hexdigest()}  {n}\n" for n in protocol.MANIFEST
    ).encode()
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name, content in files.items():
            info = tarfile.TarInfo(stamp + "/" + name)
            info.size = len(content)
            tar.addfile(info, io.BytesIO(content))
    data = buf.getvalue()
    sha = hashlib.sha256(data).hexdigest()
    path = f"i9-release-0-1-0-v2/{stamp}.tar.gz"
    return dict(commit="2" * 40, head=head, sha256=sha, bundle=path), {
        path: data,
        path + ".sha256": f"{sha}  {stamp}.tar.gz\n".encode(),
    }


class ReleaseScaling(unittest.TestCase):
    def check_frozen(self, head, filename, digest):
        # New receipts and later releases change the live series. Check the
        # original files at the reviewed head, including its unfilled series.
        manifest = (ROOT / filename).read_bytes()
        self.assertEqual(hashlib.sha256(manifest).hexdigest(), digest)
        for line in manifest.decode().splitlines():
            expected, path = line.split()
            original = subprocess.check_output(["git", "show", f"{head}:{path}"], cwd=ROOT)
            self.assertEqual(hashlib.sha256(original).hexdigest(), expected, path)

    def test_first_attempt_stays_frozen_at_its_own_head(self):
        self.check_frozen(
            "37c2b57525b73422aea9e03d32c63f8026dab7ac",
            "bench/i9-release-0.1.0.frozen",
            "a98375b033642c3d7bd2dd45120b7375457ec1c7ca09e102e87f085333e0eff6",
        )

    def test_registration(self):
        head = "340695f2fa0e13f24197c3c345c0a48d7f68f680"
        self.check_frozen(
            head,
            "bench/i9-release-0.1.0-v2.frozen",
            "cc4272789368c0002af7765867b0ae4a83ca0686da84080b829627d758983b0f",
        )
        registered = json.loads(
            subprocess.check_output(["git", "show", f"{head}:bench/scaling/series.json"], cwd=ROOT)
        )
        first = protocol.SERIES["releases"][0]
        self.assertEqual({**protocol.SERIES, "releases": [{**first, "receipt": None}]}, registered)
        self.assertEqual(first["receipt"]["head"], head)
        self.assertEqual(
            first["receipt"]["sha256"],
            "f4f62c93d5eb23727827b6a3272ccab4d03909feeaaf1d241ff8db4f75ba20b6",
        )
        self.check_frozen(
            "c38c30cc72b95aeabadc92863904755ad2499ef8",
            "bench/i9-release-0.1.1-v2.frozen",
            "37a9cc5bd0355c12ab3be93b86733f456f35672674886cd012796a0c4a3209bd",
        )
        self.check_frozen(
            "2eefaca242742b226f6a6745f517e99cecaf2bfa",
            "bench/i9-release-0.1.2-v2.frozen",
            "779dc8fcab33bdba8018ca028e03d1df6a4e1252a71c31b72f5a25d2e5027a5c",
        )
        self.check_frozen(
            "d48545cddd940aae970b865d893a214b80562062",
            "bench/i9-release-0.1.3-v2.frozen",
            "cd0509df276c0937486e5a900f5b0caba0dcff634995b67ab3492476d44c69e6",
        )
        self.check_frozen(
            "6c75134e61914845b2ec67beafe997afaa8ad880",
            "bench/i9-release-0.1.4-v2.frozen",
            "07519f6cecbaca2266360c811ae2b3f182d63985ae7af6690b806350f6942874",
        )
        self.check_frozen(
            "bc22f3622fc168cf8e7f092427e03078575892bc",
            "bench/i9-release-0.1.5-v2.frozen",
            "17ce1f7bc31257e28d66e0ddce6f382b108d7a39907f651f4914020920d22c94",
        )
        self.check_frozen(
            "328ab1574930053aa63c4f2eb4ec47792f9f47b3",
            "bench/i9-release-0.1.6-v2.frozen",
            "524bc3b6a2cbcc0f950e53745230397d50a2aec519691bfbce29bc46b3e9518d",
        )
        self.check_frozen(
            "05ee04331a17437a423ae2168136331d13120ae5",
            "bench/i9-release-0.1.7-v2.frozen",
            "7deebc3899ef46e611a347c0fa6c79ff7dab13b32b3677aef184e974b9a228d7",
        )
        self.check_frozen(
            "61faa5e7fd0f7c57e195298fd277bdb6d23b7daa",
            "bench/i9-release-0.1.8-v2.frozen",
            "d61104887e06c8edd456600e7a1d7fe8aa5b3f48460e5bf8a418df0e7c03cf09",
        )
        self.check_frozen(
            "bc6a58ec9000511825764d208348ebdc23139827",
            "bench/i9-release-0.1.9-v2.frozen",
            "1442b55af9be0fab2526e038a4cdabcfd14eca61538296cbe2f87c3b88ccbb01",
        )
        self.check_frozen(
            "04bfad560737058f0d5e0855ef69764a3d41e9b6",
            "bench/i9-release-0.1.10-v2.frozen",
            "db0f7bb1cecc721a11a3e2a1e840c66facb942e227909bb0653876963a35a0ae",
        )
        self.assertEqual(protocol.recipe(VERSION), "bench-i9-release-0-1-0-v2")
        self.assertEqual(protocol.SERIES["protocol"], "wd256-i9-v2")
        self.assertEqual(
            protocol.pin(VERSION)["source"], "51a749245555a530501068bec645f311b0f9a322"
        )
        self.assertEqual(protocol.SERIES["libdeflate"], "1.25")

    def test_extend_series_without_research_fallback(self):
        first = {**protocol.SERIES["releases"][0], "receipt": None}
        second = {**first, "version": "0.2.0", "source": "3" * 40}
        with patch.dict(protocol.SERIES, releases=[first, second]):
            data, table = public.build(lambda *_: self.fail("must not search research bundles"))
            self.assertEqual([r["tracks"] for r in data["releases"]], [None, None])
            self.assertEqual(table.count("Awaiting verified"), 2)
        for seq in ([second], [first, first], [first, second, first]):
            with patch.dict(protocol.SERIES, releases=seq), self.assertRaises(ValueError):
                public.build(None)
        with (
            patch.dict(protocol.SERIES, releases=[first, {**second, "libdeflate": "1.24"}]),
            self.assertRaisesRegex(ValueError, "override"),
        ):
            public.build(None)

    def test_exclusion_explains_only_the_matching_gap(self):
        first = {**protocol.SERIES["releases"][0], "receipt": None}
        second = {**first, "version": "0.2.0", "source": "3" * 40}
        note = {"reason": "control", "url": "https://example.org/journal"}
        excluded = {(VERSION, first["source"]): note, ("0.2.0", "2" * 40): note}
        with patch.dict(protocol.SERIES, releases=[first, second]):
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
        first = {**protocol.SERIES["releases"][0], "receipt": None}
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
        with patch.dict(protocol.SERIES, releases=[first]):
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
        grid = list(protocol.arms())
        self.assertEqual(
            [k for k in grid if k[1] == "libdeflate"],
            [("fresh", "libdeflate", 1), ("cli", "libdeflate", 1)],
        )
        self.assertEqual(len(grid), 32)
        schedule = json.dumps(list(protocol.plan()), separators=(",", ":")).encode()
        self.assertEqual(
            hashlib.sha256(schedule).hexdigest(),
            "be49c91328fbbb9c0f8a3a7ac981d72afcbe8c3ee9e05769e08f15ae22542d6e",
        )
        rows = samples()
        self.assertEqual(len(rows), 8208)
        rounds = [[] for _ in range(449)]
        for r, *rest in rows:
            rounds[r].append(tuple(rest[:3]))
        self.assertCountEqual(rounds[0], grid)
        for batch in range(56):
            for slot in range(4):
                r = 8 * batch + 2 * slot + 1
                self.assertEqual(rounds[r], rounds[r + 1][::-1])
                active = ({"fresh"}, {"cli"}, set(), {"cli"})[(slot - batch) % 4]
                expected = [a for a in grid if a[0] in active | {"stream"}]
                self.assertCountEqual(rounds[r], expected)
        rows[0][-1] = 1  # warmup has no weight
        tracks = protocol.score(rows)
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
                protocol.score(bad)
        for row in rows:
            if row[1:3] == ["stream", "duplicate"]:
                row[-1] *= 2
        with self.assertRaisesRegex(ValueError, "stream A/A"):
            protocol.score(rows)

    def test_wider_of_block_and_batch_intervals(self):
        # Constant within each batch gives independent units of four blocks.
        # Alternating within every batch makes the batch error vanish. The
        # block floor prevents that from turning noise into perfect precision.
        for run, n, critical in [(8, 56, 2.0040447833), (2, 224, 1.9706589609)]:
            ratios = [math.exp(0.08 * (-1) ** (r // run)) for r in range(448)]
            mean, low, high = protocol.interval("stream", ratios)
            half = critical * 0.08 / math.sqrt(n - 1)
            self.assertAlmostEqual(mean, 1)
            self.assertAlmostEqual(low, math.exp(-half))
            self.assertAlmostEqual(high, math.exp(half))
        with self.assertRaises(ValueError):
            protocol.interval("stream", [1] * 32)

    def test_control_interval_must_fit_even_when_center_is_one(self):
        for track in ["fresh", "cli", "stream"]:
            rows = samples()
            for row in rows:
                if row[0] and row[1:3] == [track, "duplicate"]:
                    # The mean is one. A block-only interval would pass for
                    # streaming, but the batch half-width exceeds log(1.05).
                    batch = (row[0] - 1) // 8
                    row[4] = round(row[4] * math.exp(0.2 * (-1) ** batch))
            with self.assertRaisesRegex(ValueError, track + " A/A"):
                protocol.score(rows)

    def test_fixed_five_percent_limits(self):
        for ratio in [0.9499, 0.9501, 1.0499, 1.0501]:
            rows = samples()
            for row in rows:
                if row[0] and row[1:3] == ["stream", "duplicate"]:
                    row[4] = round(row[4] / ratio)
            if 0.95 <= ratio <= 1.05:
                self.assertAlmostEqual(protocol.score(rows)["stream"]["aa"][0], ratio)
            else:
                with self.assertRaisesRegex(ValueError, "stream A/A"):
                    protocol.score(rows)

    def test_replay(self):
        rec, store = receipt(lambda *_: None)
        read = lambda commit, name: store[name]
        self.assertEqual(public.replay(VERSION, rec, read), protocol.score(samples()))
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
            lambda f, i: i["pin"].update(protocol="wd256-i9-v1"),
            lambda f, i: i["pin"].update(source="d669270d"),
            lambda f, i: i["pin"].update(gzip_sha256="0" * 64),
            lambda f, i: f.update({"outcome.txt": b"INVALID\n"}),
            lambda f, i: f.update({"inputs.txt": b"wrong"}),
            lambda f, i: f.update({"commits.txt": b"wrong"}),
            lambda f, i: f.update({"checks.jsonl": b""}),
            lambda f, i: f.update({"samples.jsonl": b""}),
            lambda f, i: f.update({"compile_commands.json": b"[]"}),
            lambda f, i: f.update({"report.json": b"{}"}),
        ]:
            rec, store = receipt(change)
            with self.assertRaises(ValueError):
                public.replay(VERSION, rec, lambda commit, name: store[name])

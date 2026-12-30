#!/usr/bin/env python3
"""bench/release.py against scratch repositories and a stand-in for crates.io: every refusal."""

import hashlib
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

import release

ROOT = Path(__file__).resolve().parents[1]
CARGO = """[package]
description = "x"
edition = "2021"
license = "MIT"
name = "upigz"
version = "0.1.0"
"""
LOCK = 'version = 4\n\n[[package]]\nname = "upigz"\nversion = "0.1.0"\n'
CHANGES = "# Changelog\n\n## [0.1.0] - 2026-12-30\n\nFirst.\n\n## [0.0.9] - x\n\nOld.\n"


class Repo(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = Path(self.dir.name)
        self.git("init", "-q", "-b", "master")
        self.git("config", "user.name", "t")
        self.git("config", "user.email", "t@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        self.write("bundle.tar.gz", "evidence")
        self.evidence = self.commit()
        self.git("branch", "evidence")
        self.write("Cargo.toml", CARGO)
        self.write("Cargo.lock", LOCK)
        self.write("CHANGELOG.md", CHANGES)
        self.write("src/lib.rs", "//! x\n")
        self.write("journal.md", "decided")
        self.commit()
        self.record()
        self.head = self.commit()

    def git(self, *a):
        return release.git(*a, root=self.root)

    def write(self, path, text):
        p = self.root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)

    def edit(self, path, a, b):
        text = (self.root / path).read_text()
        self.assertIn(a, text)
        self.write(path, text.replace(a, b))
        return self.commit()

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "x")
        return self.git("rev-parse", "HEAD")

    def record(self):
        digest = hashlib.sha256(b"evidence").hexdigest()
        ids = "".join(
            f'"{p}" = "{self.git("rev-parse", f"HEAD:{p}")}"\n'
            for p in ("src", "Cargo.toml", "Cargo.lock")
        )
        self.write(
            "bench/releases/0.1.0.toml",
            'version = "0.1.0"\nqualified = true\ndecision = "journal.md"\n'
            f'[source]\n{ids}[[evidence]]\ncommit = "{self.evidence}"\n'
            f'bundle = "bundle.tar.gz"\nsha256 = "{digest}"\nverdict = "PASS"\n',
        )

    def verify(self, commit=None, version="0.1.0"):
        commit = commit or self.head
        release.verify(version, commit, self.root, ci=False, master="master", evidence="evidence")

    def refused(self, why, *a, **k):
        with self.assertRaisesRegex(release.Refused, why):
            self.verify(*a, **k)

    def test_a_qualified_commit_passes_and_its_own_tag_is_no_obstacle(self):
        self.verify()
        self.git("tag", "v0.1.0", self.head)
        self.verify()

    def test_a_tag_elsewhere_or_a_commit_off_master_is_refused(self):
        self.git("tag", "v0.1.0", self.evidence)
        self.refused("already a tag")
        self.git("checkout", "-qb", "side")
        self.write("x", "x")
        self.refused("not on master", self.commit())
        self.refused("full SHA", "master")

    def test_a_version_that_differs_anywhere_is_refused(self):
        self.refused("not a version", version="0.1")
        self.refused("Cargo.toml has 0.1.0", version="0.2.0")
        self.refused("Cargo.lock has", self.edit("Cargo.lock", '"0.1.0"', '"0.1.1"'))
        self.edit("Cargo.lock", '"0.1.1"', '"0.1.0"')
        self.refused("no section", self.edit("CHANGELOG.md", "[0.1.0]", "[Unreleased]"))

    def test_a_crate_that_may_not_be_published_is_refused(self):
        self.refused(
            "doesn't allow", self.edit("Cargo.toml", "version =", "publish = false\nversion =")
        )

    def test_source_changed_after_qualification_is_refused(self):
        self.refused("the record is of src", self.edit("src/lib.rs", "x", "y"))
        self.edit("src/lib.rs", "y", "x")
        self.refused("the record is of Cargo.toml", self.edit("Cargo.toml", '"x"', '"y"'))

    def test_a_record_that_is_not_qualified_is_refused(self):
        path = "bench/releases/0.1.0.toml"
        self.refused("not qualified", self.edit(path, "qualified = true", "qualified = false"))

    def test_evidence_that_is_not_what_was_recorded_is_refused(self):
        path = "bench/releases/0.1.0.toml"
        digest = hashlib.sha256(b"evidence").hexdigest()
        self.refused("not the bundle recorded", self.edit(path, digest, "0" * 64))
        self.edit(path, "0" * 64, digest)
        self.refused("not on the evidence", self.edit(path, self.evidence, self.head))

    def test_the_notes_are_the_version_s_section_alone(self):
        self.assertEqual(release.notes(CHANGES, "0.1.0"), "First.")
        with self.assertRaises(release.Refused):
            release.notes(CHANGES, "0x1.0")

    def test_the_package_is_the_commit_s_whatever_the_working_tree_holds(self):
        self.write("src/lib.rs", "//! uncommitted\n")
        name, _, files = release.package(self.head, self.root)
        self.assertEqual(name, "upigz-0.1.0.crate")
        self.assertEqual(files["src/lib.rs"], b"//! x\n")

    def test_published_tells_the_four_states_apart(self):
        ours = release.package(self.head, self.root)[1]
        other = release.package(self.edit("src/lib.rs", "x", "y"), self.root)[1]

        def registry(versions, crate=None):
            def get(url):
                if "/api/" in url:
                    known = {"versions": [{"num": v} for v in versions or []]}
                    return None if versions is None else json.dumps(known).encode()
                return crate

            return lambda: release.published("0.1.0", self.head, get, self.root)

        self.assertEqual(registry(None)(), 4)
        self.assertEqual(registry(["0.0.1"])(), 3)
        self.assertEqual(registry(["0.1.0"], ours)(), 0)
        with self.assertRaisesRegex(release.Refused, "src/lib.rs"):
            registry(["0.1.0"], other)()


class Workflow(unittest.TestCase):
    """.github/workflows/release.yml can't publish or tag unless someone means it to."""

    text = (ROOT / ".github/workflows/release.yml").read_text()

    def test_it_starts_by_hand_only_from_master_in_the_trusted_environment(self):
        on = re.search(r"^on:\n(.*?)^\S", self.text, re.M | re.S).group(1)
        self.assertEqual(re.findall(r"^  (\w+):", on, re.M), ["workflow_dispatch"])
        master = self.text.index('[ "$GITHUB_REF" = refs/heads/master ] ||')
        self.assertLess(master, self.text.index("checkout@"))
        self.assertIn("    environment: crates-io\n", self.text)
        self.assertIn("needs: check", self.text)

    def test_no_other_workflow_publishes_or_tags_a_version(self):
        for p in (ROOT / ".github/workflows").glob("*.yml"):
            if p.name != "release.yml":
                text = p.read_text()
                self.assertNotIn("cargo publish", text, p.name)
                self.assertNotIn("crates-io-auth-action", text, p.name)


class ThisRepository(unittest.TestCase):
    def test_the_version_being_prepared_has_its_record_and_notes(self):
        version = release.tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
        record = release.tomllib.loads((ROOT / f"bench/releases/{version}.toml").read_text())
        self.assertEqual(record["version"], version)
        self.assertTrue((ROOT / record["decision"]).is_file())
        release.notes((ROOT / "CHANGELOG.md").read_text(), version)


if __name__ == "__main__":
    subprocess.run(["cargo", "--version"], check=True)
    unittest.main()

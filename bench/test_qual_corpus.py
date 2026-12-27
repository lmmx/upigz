"""bench/qual_corpus.py against a scratch origin with small files: python3 bench/test_qual_corpus.py"""

import gzip
import hashlib
import os
import subprocess
import tempfile
import unittest
from unittest import mock

import qual_corpus as q


def pins(name, raw, gz):
    return (name, len(gz), hashlib.sha256(gz).hexdigest(), len(raw), hashlib.sha256(raw).hexdigest())


class Corpus(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.dir, self.out = d.name, os.path.join(d.name, "out")
        self.origin = os.path.join(d.name, "origin")
        self.raw = b"some source\n" * 500
        self.gz = gzip.compress(self.raw, mtime=0)
        self.git("init", "-q", "-b", q.BRANCH, self.origin)
        self.publish("source.tar.gz", self.gz)
        clone = os.path.join(d.name, "clone")
        self.git("clone", "-q", self.origin, clone)
        for p in (
            mock.patch.object(q, "HERE", clone),
            mock.patch.dict(q.CORPORA, source=pins("source.tar.gz", self.raw, self.gz)),
        ):
            p.start()
            self.addCleanup(p.stop)

    def git(self, *a):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True)

    def publish(self, name, data):
        with open(os.path.join(self.origin, name), "wb") as f:
            f.write(data)
        self.git("-C", self.origin, "add", name)
        self.git("-C", self.origin, "commit", "-qm", name)

    def path(self):
        return os.path.join(self.out, "source.tar.gz")

    def test_fetches_then_uses_the_cache(self):
        os.makedirs(self.out)
        self.assertEqual(q.ensure(self.out, "source"), "fetched")
        self.assertEqual(q.ensure(self.out, "source"), "cached")
        self.assertEqual(q.main(["check", self.out, "source"]), 0)

    def test_a_truncated_cache_is_fetched_again(self):
        os.makedirs(self.out)
        with open(self.path(), "wb") as f:
            f.write(self.gz[:50])
        self.assertEqual(q.main(["check", self.out, "source"]), 1)
        self.assertEqual(q.ensure(self.out, "source"), "fetched")

    def test_an_unpublished_file_is_refused_by_name(self):
        os.makedirs(self.out)
        with self.assertRaisesRegex(SystemExit, "binary.tar.gz is not on origin's bench-data"):
            q.ensure(self.out, "binary")

    def test_a_wrong_published_file_is_refused(self):
        self.publish("source.tar.gz", gzip.compress(b"other", mtime=0))
        os.makedirs(self.out)
        with self.assertRaisesRegex(SystemExit, "not the pinned file: compressed"):
            q.ensure(self.out, "source")

    def test_the_decoded_digest_is_checked_too(self):
        os.makedirs(self.out)
        with mock.patch.dict(q.CORPORA, source=(*pins("source.tar.gz", self.raw, self.gz)[:4], "0" * 64)):
            with self.assertRaisesRegex(SystemExit, "not the pinned file: decoded"):
                q.ensure(self.out, "source")


if __name__ == "__main__":
    unittest.main()

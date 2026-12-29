#!/usr/bin/env python3
"""Self-tests for w5_corpus.py."""

import hashlib
import tempfile
import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import w5_corpus


class TestW5Corpus(unittest.TestCase):
    def test_all_18_keys_and_splits(self):
        self.assertEqual(len(w5_corpus.CORPORA), 18)
        self.assertEqual(len(w5_corpus.MAIN_KEYS), 12)
        self.assertEqual(len(w5_corpus.CG_KEYS), 6)
        cal = [k for k, v in w5_corpus.CORPORA.items() if v[1] == "calibration"]
        ho = [k for k, v in w5_corpus.CORPORA.items() if v[1] == "heldout"]
        self.assertEqual(len(cal), 8)
        self.assertEqual(len(ho), 10)

    def test_stored_generator_pinned(self):
        import random, zlib
        rng = random.Random(0x5354_4F52_4544_0001)
        raw = rng.randbytes(4 * 1024 * 1024)
        cobj = zlib.compressobj(level=0, wbits=31)
        gz = cobj.compress(raw) + cobj.flush()
        pin = w5_corpus.CORPORA["heldout-stored"]
        self.assertEqual(len(gz), pin[3])
        self.assertEqual(hashlib.sha256(gz).hexdigest(), pin[4])
        self.assertEqual(len(raw), pin[5])
        self.assertEqual(hashlib.sha256(raw).hexdigest(), pin[6])

    def test_check_file_detects_tampering(self):
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "bad.gz"
            p.write_bytes(b"corrupt")
            pin = w5_corpus.CORPORA["heldout-stored"]
            err = w5_corpus.check_file(p, pin[3], pin[4], pin[5], pin[6])
            self.assertIsNotNone(err)
            self.assertIn("gz mismatch", err)

    def test_no_hardcoded_home_paths(self):
        txt = (Path(__file__).resolve().parent / "w5_corpus.py").read_text()
        self.assertNotIn("/home/", txt)


if __name__ == "__main__":
    unittest.main()

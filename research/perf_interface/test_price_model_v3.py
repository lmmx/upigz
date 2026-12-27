#!/usr/bin/env python3
"""Unit tests for v3 triple zero-leakage guard and provenance invariants."""
from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from price_model_v3 import assert_calibration_only_v3


class TestPriceModelV3LeakageGuard(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.v1 = json.loads((ROOT / "corpus_split.json").read_text())
        cls.v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())
        cls.v3 = json.loads((ROOT / "corpus_split_v3.json").read_text())
        cls.cal = sorted(n for n, m in cls.v1["corpora"].items() if m["split"] == "calibration")

    def test_accepts_calibration_only(self) -> None:
        gz = {n: self.v1["corpora"][n]["gz_sha256"] for n in self.cal}
        rw = {n: self.v1["corpora"][n]["raw_sha256"] for n in self.cal if self.v1["corpora"][n].get("raw_sha256")}
        assert_calibration_only_v3(self.cal, self.v1, self.v2, self.v3, gz, rw)

    def test_rejects_v1_validation_name_and_hashes(self) -> None:
        v1_val = next(n for n, m in self.v1["corpora"].items() if m["split"] != "calibration")
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([v1_val], self.v1, self.v2, self.v3)
        c0 = self.cal[0]
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, {c0: self.v1["corpora"][v1_val]["gz_sha256"]})
        if self.v1["corpora"][v1_val].get("raw_sha256"):
            with self.assertRaises(ValueError):
                assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, None, {c0: self.v1["corpora"][v1_val]["raw_sha256"]})

    def test_rejects_v2_validation_name_and_hashes(self) -> None:
        v2_val = next(iter(self.v2["corpora"].keys()))
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([v2_val], self.v1, self.v2, self.v3)
        c0 = self.cal[0]
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, {c0: self.v2["corpora"][v2_val]["gz_sha256"]})
        if self.v2["corpora"][v2_val].get("raw_sha256"):
            with self.assertRaises(ValueError):
                assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, None, {c0: self.v2["corpora"][v2_val]["raw_sha256"]})

    def test_rejects_v3_validation_name_and_hashes(self) -> None:
        v3_val = next(iter(self.v3["corpora"].keys()))
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([v3_val], self.v1, self.v2, self.v3)
        c0 = self.cal[0]
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, {c0: self.v3["corpora"][v3_val]["gz_sha256"]})
        with self.assertRaises(ValueError):
            assert_calibration_only_v3([c0], self.v1, self.v2, self.v3, None, {c0: self.v3["corpora"][v3_val]["raw_sha256"]})

    def test_frozen_v3_provenance_flags(self) -> None:
        p = ROOT / "evidence" / "frozen_primitive_prices_v3.json"
        if not p.exists():
            self.skipTest("frozen_primitive_prices_v3.json not yet generated")
        d = json.loads(p.read_text())
        self.assertTrue(d["calibration_only"])
        self.assertFalse(d["validation_v1_touched"])
        self.assertFalse(d["validation_v2_touched"])
        self.assertFalse(d["validation_v3_touched"])
        self.assertFalse(d["refit_on_832366c2"])
        self.assertFalse(d["refit_on_269128ff"])
        self.assertEqual(len(d["arm_prices"]), 16)
        self.assertEqual(len(d["validation_v3_corpora_excluded"]), 10)


if __name__ == "__main__":
    unittest.main()

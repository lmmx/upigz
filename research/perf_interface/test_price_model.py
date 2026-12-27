#!/usr/bin/env python3
"""Unit tests for calibration-only double zero-leakage guards & dispatch mapping in price_model.py."""
from __future__ import annotations

import json
import unittest
from pathlib import Path

from price_model import (
    ROOT,
    assert_calibration_only,
    predict_ir,
    resolve_w5_candidate_family,
)


class PriceModelV2Tests(unittest.TestCase):
    def setUp(self) -> None:
        self.v1 = json.loads((ROOT / "corpus_split.json").read_text())
        self.v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())

    def test_calibration_passes_double_guard(self) -> None:
        cal = [n for n, m in self.v1["corpora"].items() if m["split"] == "calibration"]
        shas = {n: self.v1["corpora"][n]["gz_sha256"] for n in cal}
        assert_calibration_only(cal, self.v1, self.v2, shas)

    def test_v1_validation_name_rejected(self) -> None:
        with self.assertRaises(ValueError):
            assert_calibration_only(["wd-64"], self.v1, self.v2)

    def test_v2_validation_name_rejected(self) -> None:
        with self.assertRaises(ValueError):
            assert_calibration_only(["val2-docs-12"], self.v1, self.v2)

    def test_v2_sha256_collision_rejected(self) -> None:
        v2_sha = next(iter(self.v2["corpora"].values()))["gz_sha256"]
        with self.assertRaises(ValueError):
            assert_calibration_only(["cal_wd-2"], self.v1, self.v2, {"cal_wd-2": v2_sha})

    def test_w5_candidate_dispatch_retains_w3_fresh_ht(self) -> None:
        self.assertEqual(resolve_w5_candidate_family(1, 5_000_000, 1048576, "stream"), "w5_direct_1t")
        self.assertEqual(resolve_w5_candidate_family(2, 500_000, 1048576, "stream"), "w5_direct_1t")
        self.assertEqual(resolve_w5_candidate_family(2, 1_500_000, 1048576, "stream"), "w5_split_direct_2t")
        self.assertEqual(resolve_w5_candidate_family(4, 1_500_000, 1048576, "stream"), "w5_direct_1t")
        self.assertEqual(resolve_w5_candidate_family(4, 5_000_000, 1048576, "stream"), "w5_highthread")
        # Fresh high-thread MUST retain W3 m3a_lin_composed (NOT w5_highthread!)
        self.assertEqual(resolve_w5_candidate_family(4, 5_000_000, 1048576, "fresh"), "w3_m3a_lin_composed")

    def test_predict_ir_additive_and_finder_sensitive(self) -> None:
        prices = {
            "measured_primitives": {
                "ir_per_stored_plus_crc_byte": 1.0,
                "ir_per_dyn_block": 1000.0,
                "ir_per_fixed_block": 100.0,
                "ir_per_finder_scan_byte_w3": 170.0,
                "ir_per_finder_scan_byte_repaired": 2.0,
            },
            "arm_prices": {
                "w5_highthread": {
                    "ir_call_base": 500.0,
                    "ir_per_spawned_worker": 10000.0,
                    "ir_per_extra_chunk": 5000.0,
                    "ir_per_extra_member": 0.0,
                    "ir_per_lit": 10.0,
                    "ir_per_match": 20.0,
                    "ir_per_match_byte": 1.5,
                    "ir_per_token_cmd": 5.0,
                    "ir_per_token_lit_byte": 0.0,
                    "ir_per_ring_rewind": 16000.0,
                    "ir_per_crc_byte_extra": 0.0,
                }
            },
        }
        ops = {
            "lit_syms": 100, "match_syms": 50, "match_bytes": 400, "stored_bytes": 1000, "blocks_dynamic": 1,
            "blocks_fixed": 0, "ring_rewinds": 0, "token_cmds": 0, "token_lit_bytes": 0,
            "crc_bytes": 1000, "finder_scan_bytes": 10000, "chunks": 4, "members": 1,
        }
        p_w3 = predict_ir(ops, "w5_highthread", prices, 4, "w3_lut")
        p_w5 = predict_ir(ops, "w5_highthread", prices, 4, "w5_repaired")
        self.assertAlmostEqual(p_w3 - p_w5, 10000 * (170.0 - 2.0))


if __name__ == "__main__":
    unittest.main()

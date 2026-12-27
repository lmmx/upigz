#!/usr/bin/env python3
"""Unit tests for the calibration-only primitive-price model."""
from __future__ import annotations

import json
import unittest
from pathlib import Path

from price_model import assert_calibration_only, predict_ir

ROOT = Path(__file__).resolve().parent
SPLIT_PATH = ROOT / "corpus_split.json"
FROZEN_PATH = ROOT / "evidence" / "frozen_primitive_prices.json"


class PriceModelTests(unittest.TestCase):
    def setUp(self) -> None:
        self.split = json.loads(SPLIT_PATH.read_text())

    def test_leakage_guard_rejects_validation_corpora(self) -> None:
        cal_names = [n for n, m in self.split["corpora"].items() if m["split"] == "calibration"]
        assert_calibration_only(cal_names, self.split)
        for val_name in ("wd-64", "w3_source", "heldout-wd-tail", "cg_heldout-docs-8"):
            with self.assertRaises(ValueError):
                assert_calibration_only([val_name], self.split)
        with self.assertRaises(ValueError):
            assert_calibration_only(["cg_wd-16", "wd-64"], self.split)

    def test_predict_ir_additivity_and_nonneg(self) -> None:
        prices = {
            "shared_primitives": {
                "ir_per_match_byte": 0.0,
                "ir_per_stored_byte": 1.1,
                "ir_per_dyn_block": 1000.0,
                "ir_per_fixed_block": 500.0,
                "ir_per_ring_rewind": 16000.0,
                "ir_per_token_cmd": 12.0,
                "ir_per_token_lit_byte": 0.5,
                "ir_per_replay_match_copy": 10.0,
                "ir_per_u16_aux_byte": 1.5,
                "ir_per_crc_byte": 0.45,
                "ir_per_finder_scan_byte": 0.65,
            },
            "arm_prices": {
                "direct_1t": {"ir_fixed_overhead": 0.0, "ir_per_lit": 10.0, "ir_per_match": 20.0, "ir_per_out_byte_resid": 0.0},
            },
        }
        a = {
            "lit_syms": 100, "match_syms": 50, "match_bytes": 500, "stored_bytes": 0,
            "blocks_dynamic": 1, "blocks_fixed": 0, "ring_rewinds": 0,
            "token_cmds": 0, "token_lit_bytes": 0, "replay_match_copies": 0,
            "crc_bytes": 600, "finder_scan_bytes": 0, "output_bytes": 600,
            "handoff_bytes": 0, "win_composes": 0,
        }
        b = {k: v * 2 for k, v in a.items()}
        pa = predict_ir(a, "direct_1t", prices)
        pb = predict_ir(b, "direct_1t", prices)
        self.assertGreater(pa, 0.0)
        self.assertAlmostEqual(pb, 2.0 * pa, places=6)

    def test_frozen_prices_metadata_and_monotonicity(self) -> None:
        if not FROZEN_PATH.exists():
            self.skipTest("frozen_primitive_prices.json not generated yet")
        fp = json.loads(FROZEN_PATH.read_text())
        self.assertTrue(fp["calibration_only"])
        self.assertFalse(fp["validation_touched"])
        self.assertEqual(len(fp["calibration_corpora"]), 5)
        self.assertEqual(len(fp["validation_corpora_excluded"]), 12)
        for fam, p in fp["arm_prices"].items():
            self.assertGreaterEqual(p["ir_per_lit"], 0.0, fam)
            self.assertGreaterEqual(p["ir_per_match"], 0.0, fam)
        # Ensure zero validation corpora appear in retained calibration rows
        for row in fp["calibration_measurements"]:
            self.assertEqual(self.split["corpora"][row["corpus"]]["split"], "calibration")


if __name__ == "__main__":
    unittest.main()

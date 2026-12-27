#!/usr/bin/env python3
"""Unit tests for score_i9_cal.py using synthetic mock i9 bundles."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from score_i9_cal import parse_perf_stat_kv, parse_probe_tsv, score_bundle


class ScoreI9CalTests(unittest.TestCase):
    def test_parse_probe_and_perf(self) -> None:
        probe_txt = "\n".join([
            "ghz\t5.1200",
            "chase\tkib=2048\tmin_ns=11.000\tmed_ns=12.900",
            "chase\tkib=65536\tmin_ns=78.000\tmed_ns=82.500",
            "coherence_pingpong\troundtrip_half_ns=42.300",
            "alloc_drop\tmib=32\tthreads=10\ttouch_ns_b=0.0720\tdrop_ns_b=0.0410\ttotal_ns_b=0.1130",
        ])
        p = parse_probe_tsv(probe_txt)
        self.assertAlmostEqual(p["ghz"], 5.12)
        self.assertAlmostEqual(p["chase"][2048]["med_ns"], 12.9)
        self.assertAlmostEqual(p["coherence_ns"], 42.3)
        self.assertAlmostEqual(p["alloc_drop"][10]["drop_ns_b"], 0.041)

        perf_txt = "\n".join([
            "# started on Sat Dec 26",
            "1000000,,cycles",
            "2500000,,instructions",
            "5000,,LONGEST_LAT_CACHE.MISS",
            "20000,,LONGEST_LAT_CACHE.REFERENCE",
            "1200,,branch-misses",
            "<not supported>,,uncore_imc/data_reads/",
        ])
        ev = parse_perf_stat_kv(perf_txt)
        self.assertEqual(ev["cycles"], 1000000.0)
        self.assertNotIn("uncore_imc/data_reads/", ev)

    def test_score_bundle_mock(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            (b / "probe_idle.tsv").write_text(
                "ghz\t5.10\nchase\tkib=2048\tmin_ns=11.0\tmed_ns=12.5\n"
                "chase\tkib=65536\tmin_ns=79.0\tmed_ns=83.0\n"
                "coherence_pingpong\troundtrip_half_ns=40.0\n"
                "alloc_drop\tmib=32\tthreads=4\ttouch_ns_b=0.08\tdrop_ns_b=0.04\ttotal_ns_b=0.12\n"
            )
            (b / "probe_l3_k1.tsv").write_text("chase\tkib=2048\tmin_ns=11.0\tmed_ns=11.2\n")
            (b / "probe_l3_k10.tsv").write_text("chase\tkib=2048\tmin_ns=22.0\tmed_ns=24.6\n")
            (b / "perf_w3_m3a_t10_default.csv").write_text("1000000,,cycles\n2500000,,instructions\n10000,,LONGEST_LAT_CACHE.MISS\n50000,,LONGEST_LAT_CACHE.REFERENCE\n")
            (b / "perf_w3_m3a_t10_jcc32.csv").write_text("1040000,,cycles\n2500000,,instructions\n10100,,LONGEST_LAT_CACHE.MISS\n50200,,LONGEST_LAT_CACHE.REFERENCE\n")
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps({"schema": "i9-cal-frozen-v1", "cells": [{"id": "c1"}]}))

            res = score_bundle(b, frozen)
            self.assertEqual(res["status"], "SCORED")
            self.assertEqual(len(res["derived_parameters"]["l3_loaded_curve"]), 2)
            self.assertFalse(res["alignment_checks"]["w3_m3a_t10"]["sensitive"])
            self.assertAlmostEqual(res["perf_summaries"]["w3_m3a_t10_default"]["ipc"], 2.5)

    def test_score_against_frozen_predictions(self) -> None:
        frozen_path = Path(__file__).parent / "predictions_frozen.json"
        if not frozen_path.exists():
            self.skipTest("predictions_frozen.json not yet generated")
        frozen = json.loads(frozen_path.read_text())
        fc = next(c for c in frozen["cells"] if c["cell"] == "w5_cand_stream_t10")
        target_gbs = fc["gbs_call_central"]
        cyc_for_target = (67098931.0 / (target_gbs * 1e9)) * (4.9 * 1e9)
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            (b / "probe_idle.tsv").write_text(
                "ghz\t4.90\nchase\tkib=2048\tmin_ns=11.0\tmed_ns=12.5\n"
                "chase\tkib=65536\tmin_ns=79.0\tmed_ns=82.0\n"
                "coherence_pingpong\troundtrip_half_ns=40.0\n"
            )
            (b / "perf_w5_cand_stream_t10_default.csv").write_text(
                f"{cyc_for_target:.0f},,cycles\n{cyc_for_target * 2.5:.0f},,instructions\n"
                "50000,,LONGEST_LAT_CACHE.MISS\n200000,,LONGEST_LAT_CACHE.REFERENCE\n"
            )
            (b / "perf_w5_cand_stream_t6_default.csv").write_text(
                "50000000,,cycles\n120000000,,instructions\n40000,,LONGEST_LAT_CACHE.MISS\n"
            )
            (b / "perf_w5_cand_stream_t7_default.csv").write_text(
                "58000000,,cycles\n135000000,,instructions\n80000,,LONGEST_LAT_CACHE.MISS\n"
            )
            res = score_bundle(b, frozen_path)
            self.assertEqual(res["status"], "SCORED")
            self.assertTrue(res["band_checks"]["w5_cand_stream_t10"]["in_band"])
            if frozen.get("schema") == "upigz-i9-cal-frozen-predictions-v2":
                by_c = {c["cell"]: c for c in frozen["cells"]}
                self.assertEqual(by_c["w5_cand_fresh_t10"]["actual_resolved_path"], "w3/m3a_lin_composed")
                self.assertEqual(by_c["w5_cand_fresh_t10"]["dispatch_role"], "selected")
                self.assertEqual(by_c["w5_ht_fresh_ablation_t10"]["dispatch_role"], "ablation")
                self.assertEqual(res["band_checks"]["w5_cand_stream_t10"]["dispatch_role"], "selected")
            self.assertIsNotNone(res["dram_exposed_estimate"])
            self.assertGreater(res["dram_exposed_estimate"]["exposed_fraction"], 0.0)


if __name__ == "__main__":
    unittest.main()

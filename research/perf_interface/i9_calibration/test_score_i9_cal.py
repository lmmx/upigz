#!/usr/bin/env python3
"""Unit tests for hardened score_i9_cal.py (actual wall time, PMU gating, zero-cell, 10-worker regression)."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from score_i9_cal import (
    MIN_PMU_SCHEDULED_PCT,
    parse_perf_stat_detailed,
    parse_perf_stat_kv,
    parse_probe_tsv,
    score_bundle,
)


def _valid_perf_csv(cycles: float = 588_000_000.0, insns: float = 1_100_000_000.0, pct: float = 100.0, running_ns: float = 12_000_000.0) -> str:
    return "\n".join([
        "# started on Sun Dec 27",
        f"{cycles:.0f},,cycles,{running_ns:.0f},{pct:.2f}",
        f"{insns:.0f},,instructions,{running_ns:.0f},{pct:.2f}",
        f"180000000,,branches,{running_ns:.0f},{pct:.2f}",
        f"4500000,,branch-misses,{running_ns:.0f},{pct:.2f}",
        f"900000,,LONGEST_LAT_CACHE.REFERENCE,{running_ns:.0f},{pct:.2f}",
        f"120000,,LONGEST_LAT_CACHE.MISS,{running_ns:.0f},{pct:.2f}",
        "<not supported>,,uncore_imc/data_reads/,0,0.00",
    ])


def _write_idle_probe(b: Path, ghz: float = 4.90) -> None:
    (b / "probe_idle.tsv").write_text(
        f"ghz\t{ghz:.2f}\n"
        "chase\tkib=2048\tmin_ns=11.0\tmed_ns=12.5\n"
        "chase\tkib=65536\tmin_ns=79.0\tmed_ns=82.0\n"
        "coherence_pingpong\troundtrip_half_ns=40.0\n"
        "alloc_drop\tmib=32\tthreads=10\ttouch_ns_b=0.07\tdrop_ns_b=0.04\ttotal_ns_b=0.11\n"
    )


class ScoreI9CalTests(unittest.TestCase):
    def test_parse_probe_and_perf_detailed(self) -> None:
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

        perf_txt = _valid_perf_csv()
        ev = parse_perf_stat_kv(perf_txt)
        self.assertEqual(ev["cycles"], 588_000_000.0)
        self.assertNotIn("uncore_imc/data_reads/", ev)
        det = parse_perf_stat_detailed(perf_txt)
        self.assertEqual(det["cycles"]["pct_running"], 100.0)
        self.assertEqual(det["uncore_imc/data_reads/"]["status"], "<not supported>")

    def test_synthetic_10_worker_regression_actual_wall_vs_cycles_ghz(self) -> None:
        """10-worker wd-64: aggregate cycles = 10 * 0.012s * 4.9GHz = 588M.

        Dividing cycles by 4.9 GHz would give bogus 0.559 GB/s (10x too slow!).
        Actual wall time gives 5.592 GB/s call and 4.473 GB/s drop-included.
        """
        raw_b = 67098931
        call_s = 0.0120
        drop_s = 0.0030
        frozen_data = {
            "schema": "synthetic-10w-test",
            "hardware_priors": {"ghz_all_core": 4.9, "ghz_1core": 5.2},
            "cells": [
                {
                    "cell": "w3_m3a_stream_t10",
                    "corpus": "wd-64",
                    "raw_bytes": raw_b,
                    "mode": "stream",
                    "threads": 10,
                    "dispatch_role": "control",
                    "actual_resolved_path": "w3/m3a_lin_composed",
                    "gbs_call_low": 5.0,
                    "gbs_call_central": 5.6,
                    "gbs_call_high": 6.2,
                    "gbs_drop_low": 4.0,
                    "gbs_drop_central": 4.5,
                    "gbs_drop_high": 5.0,
                }
            ],
        }
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b, 4.90)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps(frozen_data))
            (b / "perf_w3_m3a_stream_t10_default.csv").write_text(_valid_perf_csv(cycles=588_000_000.0))

            # (a) Without wall_*.json AND without duration_time -> MUST REJECT (no cycles/GHz!)
            res_no_wall = score_bundle(b, frozen)
            self.assertEqual(res_no_wall["status"], "INVALID")
            self.assertIn(
                "missing_actual_wall_time_no_cycles_ghz_fallback",
                res_no_wall["rejection_reasons"]["w3_m3a_stream_t10"],
            )

            # (b) With actual call/drop wall_*.json -> SCORED accurately at ~5.592 / ~4.473 GB/s
            (b / "wall_w3_m3a_stream_t10_default.json").write_text(
                json.dumps({
                    "boundary": "streaming",
                    "raw_bytes": raw_b,
                    "call_wall_s": call_s,
                    "drop_wall_s": drop_s,
                    "drop_inc_wall_s": call_s + drop_s,
                    "source": "binary_stats_call_drop_us",
                })
            )
            res = score_bundle(b, frozen)
            self.assertEqual(res["status"], "SCORED")
            self.assertFalse(res["cycles_ghz_fallback_used"])
            bc = res["band_checks"]["w3_m3a_stream_t10"]
            self.assertAlmostEqual(bc["obs_gbs_call"], 5.5916, places=3)
            self.assertAlmostEqual(bc["obs_gbs_drop"], 4.4733, places=3)
            self.assertTrue(bc["in_band"])
            self.assertTrue(bc["in_band_drop"])
            self.assertEqual(res["gates"]["G4_boundary_monotonicity"]["status"], "PASS")

    def test_rejects_missing_and_poorly_scheduled_pmu_events(self) -> None:
        frozen_data = {
            "schema": "pmu-gate-test",
            "cells": [{"cell": "c1", "corpus": "wd-64", "mode": "stream", "threads": 4, "gbs_call_low": 1.0, "gbs_call_high": 9.0}],
        }
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps(frozen_data))
            (b / "wall_c1_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.02, "drop_wall_s": 0.0}))

            # Missing required branch-misses event
            (b / "perf_c1_default.csv").write_text(
                "1000000,,cycles,1000,100.0\n2000000,,instructions,1000,100.0\n"
                "500000,,branches,1000,100.0\n"
                "100000,,LONGEST_LAT_CACHE.REFERENCE,1000,100.0\n"
                "10000,,LONGEST_LAT_CACHE.MISS,1000,100.0\n"
            )
            r_miss = score_bundle(b, frozen)
            self.assertEqual(r_miss["status"], "INVALID")
            self.assertIn("missing_pmu_event:branch-misses", r_miss["rejection_reasons"]["c1"])

            # `<not counted>` required event
            (b / "perf_c1_default.csv").write_text(
                "1000000,,cycles,1000,100.0\n2000000,,instructions,1000,100.0\n"
                "500000,,branches,1000,100.0\n10000,,branch-misses,1000,100.0\n"
                "100000,,LONGEST_LAT_CACHE.REFERENCE,1000,100.0\n"
                "<not counted>,,LONGEST_LAT_CACHE.MISS,0,0.0\n"
            )
            r_nc = score_bundle(b, frozen)
            self.assertEqual(r_nc["status"], "INVALID")
            self.assertTrue(any("LONGEST_LAT_CACHE.MISS" in x for x in r_nc["rejection_reasons"]["c1"]))

            # Poorly scheduled PMU event (`pct_running=42.5 < 80.0`)
            (b / "perf_c1_default.csv").write_text(_valid_perf_csv(pct=42.5))
            r_sched = score_bundle(b, frozen)
            self.assertEqual(r_sched["status"], "INVALID")
            self.assertTrue(any(f"<{MIN_PMU_SCHEDULED_PCT:.1f}" in x for x in r_sched["rejection_reasons"]["c1"]))

    def test_rejects_zero_cell_score(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps({"schema": "empty-match", "cells": [{"cell": "nonexistent"}]}))
            (b / "perf_other_default.csv").write_text(_valid_perf_csv())
            res = score_bundle(b, frozen)
            self.assertEqual(res["status"], "INVALID")
            self.assertEqual(res["reason"], "zero_cells_scored")

    def test_rank_and_abstention_gates(self) -> None:
        frozen_data = {
            "schema": "gates-test",
            "cells": [
                {"cell": "a", "corpus": "wd-64", "mode": "stream", "threads": 10, "gbs_call_low": 4.0, "gbs_call_high": 8.0},
                {"cell": "b", "corpus": "wd-64", "mode": "stream", "threads": 10, "gbs_call_low": 2.0, "gbs_call_high": 6.0},
            ],
            "contrasts": [
                {"id": "c_ok", "cell_a": "a", "cell_b": "b", "boundary": "streaming", "verdict": "PREDICT_A_FASTER"},
                {"id": "c_abs", "cell_a": "a", "cell_b": "b", "boundary": "streaming", "verdict": "PREDICT_ABSTAIN"},
            ],
        }
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps(frozen_data))
            (b / "perf_a_default.csv").write_text(_valid_perf_csv())
            (b / "perf_b_default.csv").write_text(_valid_perf_csv())
            (b / "wall_a_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.010}))
            (b / "wall_b_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.020}))
            res = score_bundle(b, frozen)
            self.assertEqual(res["status"], "SCORED")
            self.assertEqual(res["gates"]["G2_directional_rank"]["status"], "PASS")
            self.assertEqual(res["gates"]["G3_abstention_accounting"]["n_abstained"], 1)

            # Invert actual order -> G2 FAIL
            (b / "wall_a_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.025}))
            (b / "wall_b_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.010}))
            res_inv = score_bundle(b, frozen)
            self.assertEqual(res_inv["gates"]["G2_directional_rank"]["status"], "FAIL")

    def test_fresh_requires_drop_wall_s(self) -> None:
        frozen_data = {
            "schema": "fresh-drop-test",
            "cells": [{"cell": "f1", "corpus": "wd-64", "mode": "fresh", "threads": 10, "gbs_call_low": 2.0, "gbs_call_high": 8.0}],
        }
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps(frozen_data))
            (b / "perf_f1_default.csv").write_text(_valid_perf_csv())
            (b / "wall_f1_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.015}))
            r = score_bundle(b, frozen)
            self.assertEqual(r["status"], "INVALID")
            self.assertIn("missing_drop_wall_s", r["rejection_reasons"]["f1"])

    def test_null_call_wall_and_negative_pmu_and_g4_violation(self) -> None:
        frozen_data = {
            "schema": "edge-cases",
            "cells": [{"cell": "e1", "corpus": "wd-64", "mode": "fresh", "threads": 4, "gbs_call_low": 1.0, "gbs_call_high": 9.0}],
        }
        with tempfile.TemporaryDirectory() as td:
            b = Path(td)
            _write_idle_probe(b)
            frozen = b / "frozen.json"
            frozen.write_text(json.dumps(frozen_data))
            # null call_wall_s must return INVALID cleanly (no TypeError)
            (b / "perf_e1_default.csv").write_text(_valid_perf_csv())
            (b / "wall_e1_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": None, "drop_wall_s": 0.002}))
            r_null = score_bundle(b, frozen)
            self.assertEqual(r_null["status"], "INVALID")
            self.assertIn("invalid_call_wall_s", r_null["rejection_reasons"]["e1"])

            # negative branch-misses rejected
            (b / "wall_e1_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.015, "drop_wall_s": 0.002}))
            (b / "perf_e1_default.csv").write_text(
                "1000000,,cycles,1000,100.0\n2000000,,instructions,1000,100.0\n"
                "500000,,branches,1000,100.0\n-10,,branch-misses,1000,100.0\n"
                "100000,,LONGEST_LAT_CACHE.REFERENCE,1000,100.0\n10000,,LONGEST_LAT_CACHE.MISS,1000,100.0\n"
            )
            r_neg = score_bundle(b, frozen)
            self.assertEqual(r_neg["status"], "INVALID")
            self.assertTrue(any("negative_pmu_event:branch-misses" in x for x in r_neg["rejection_reasons"]["e1"]))

            # G4 monotonicity violation when drop_inc_wall_s < call_wall_s -> rejected cleanly
            (b / "perf_e1_default.csv").write_text(_valid_perf_csv())
            (b / "wall_e1_default.json").write_text(json.dumps({"raw_bytes": 67098931, "call_wall_s": 0.015, "drop_wall_s": 0.0, "drop_inc_wall_s": 0.010}))
            r_mono = score_bundle(b, frozen)
            self.assertEqual(r_mono["status"], "INVALID")
            self.assertIn("drop_inc_wall_lt_call_wall", r_mono["rejection_reasons"]["e1"])


if __name__ == "__main__":
    unittest.main()

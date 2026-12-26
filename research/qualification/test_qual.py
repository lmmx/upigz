#!/usr/bin/env python3
"""Unit tests for research/qualification/{analyze_qual.py,preflight.py}."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze_qual as aq  # noqa: E402
import preflight as pf  # noqa: E402


def make_rows(track, corpus, threads, cand_ms, ctrl_ms, aa_drift=1.0, rounds=12, metric="call_ms"):
    rows = []
    for rnd in range(rounds):
        rows.append({"round": rnd, "track": track, "corpus": corpus, "threads": threads,
                     "arm": "cand", "metric": metric, "ms": cand_ms * (1.0 + 0.005 * ((rnd % 3) - 1))})
        rows.append({"round": rnd, "track": track, "corpus": corpus, "threads": threads,
                     "arm": "ctrl", "metric": metric, "ms": ctrl_ms})
        rows.append({"round": rnd, "track": track, "corpus": corpus, "threads": threads,
                     "arm": "aa1", "metric": metric, "ms": cand_ms})
        rows.append({"round": rnd, "track": track, "corpus": corpus, "threads": threads,
                     "arm": "aa2", "metric": metric, "ms": cand_ms * aa_drift})
    return rows


class TestQualificationHelpers(unittest.TestCase):
    def test_valid_pass_with_clean_aa(self):
        rows = (
            make_rows("stream", "wikidata", 10, 80.0, 100.0, aa_drift=1.01)
            + make_rows("stream", "source", 10, 10.3, 10.0, aa_drift=1.01)
        )
        # Drop round 0 explicitly as load_rows does
        rows = [r for r in rows if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertTrue(res["aa_gate_pass"])
        self.assertEqual(res["overall"], "VALID_PASS")
        self.assertEqual(res["comparisons"][0]["verdict"], "OK_LE_5PCT")
        self.assertEqual(res["comparisons"][1]["verdict"], "GAIN_BEYOND_NOISE")

    def test_aa_gate_failure_marks_invalid(self):
        rows = [r for r in make_rows("stream", "wikidata", 10, 80.0, 100.0, aa_drift=1.08) if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertFalse(res["aa_gate_pass"])
        self.assertEqual(res["overall"], "INVALID_AA_NOISE_GATE")

    def test_primary_loss_fails(self):
        rows = [r for r in make_rows("fresh", "wikidata", 10, 110.0, 100.0, aa_drift=1.0) if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(res["overall"], "VALID_FAIL_PRIMARY_LOSS")

    def test_secondary_over_10pct_holds(self):
        rows = (
            make_rows("fresh", "wikidata", 10, 80.0, 100.0, aa_drift=1.0)
            + make_rows("fresh", "binary", 10, 115.0, 100.0, aa_drift=1.0)
        )
        rows = [r for r in rows if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(res["overall"], "HOLD_SECONDARY_OVER_10PCT")

    def test_preflight_detects_unconditional_isal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "build.rs").write_text('fn main() { cc::Build::new().file("csrc/isal_shim.c"); }')
            (root / "Cargo.toml").write_text('[package]\nname = "upigz"\n')
            res = pf.check_build_rs_isal_gate(root)
            self.assertEqual(res["status"], "FAIL_UNCONDITIONAL_ISAL")

    def test_preflight_accepts_gated_isal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "build.rs").write_text(
                'fn main() { if std::env::var_os("CARGO_FEATURE_ISAL").is_some() '
                '{ cc::Build::new().file("csrc/isal_shim.c"); } }'
            )
            (root / "Cargo.toml").write_text('[package]\nname = "upigz"\n[features]\nisal = []\n')
            res = pf.check_build_rs_isal_gate(root)
            self.assertEqual(res["status"], "OK")

    def test_preflight_pinned_corpora_digests_are_hex64(self):
        for key, spec in pf.PINNED_CORPORA.items():
            self.assertEqual(len(spec["sha256"]), 64, key)
            if "raw_sha256" in spec:
                self.assertEqual(len(spec["raw_sha256"]), 64, key)


if __name__ == "__main__":
    unittest.main(verbosity=2)

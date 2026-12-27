"""Unit tests for docs/scripts/figures.py and docs/scripts/bench_history.py."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs" / "scripts"))

import bench_history  # noqa: E402
import figures  # noqa: E402


class TestFigures(unittest.TestCase):
    def test_results_json_exact_identity(self):
        built = figures.build()
        data = json.loads(built["docs/site/assets/data/results.json"])

        # Parallel thread sweep (unchecked)
        par = data["parallel"]
        self.assertEqual(par["source"], "runs/race-big4.txt")
        self.assertEqual(par["build"], "unchecked")
        self.assertEqual(par["arms"]["upigz-P4-1M"]["gbps"], 1.209)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["ratio"], 0.677)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["lo"], 0.616)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["hi"], 0.744)
        self.assertEqual(par["arms"]["upigz-P4-1M"]["rounds"], 6)

        # Separate safe vs unchecked race
        safe = data["parallel_safe"]
        self.assertEqual(safe["source"], "runs/race-safe.txt")
        self.assertEqual(safe["arms"]["upigz-P4-safe"]["gbps"], 1.148)
        self.assertEqual(safe["arms"]["upigz-P4-safe"]["ratio"], 0.75)
        self.assertEqual(safe["arms"]["upigz-P4-unchecked"]["ratio"], 0.722)

        # zbMATH 10.77 GB single-member race
        zb = data["zbmath"]
        self.assertEqual(zb["source"], "runs/zbmath-race.txt")
        self.assertEqual(zb["bytes"], 10765271040)
        self.assertEqual(zb["arms"]["upigz-P4"]["build"], "safe")
        self.assertEqual(zb["arms"]["upigz-P4"]["gbps"], 1.487)
        self.assertEqual(zb["arms"]["upigz-P4"]["ratio"], 0.766)
        self.assertEqual(zb["arms"]["upigz-P4"]["ratio_vs_igzip"], [0.972, 0.951, 0.993])
        self.assertEqual(zb["arms"]["upigz-P4"]["cpu_s"], 26.1)
        self.assertEqual(zb["arms"]["upigz-P4"]["rss_mib"], 1882.3)
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["build"], "unchecked")
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["ratio"], 0.695)
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["ratio_vs_igzip"], [0.883, 0.859, 0.907])
        self.assertEqual(zb["arms"]["upigz-unchecked-P4"]["cpu_s"], 23.4)
        self.assertEqual(zb["arms"]["igzip-1t"]["cpu_s"], 7.4)
        self.assertEqual(zb["arms"]["igzip-1t"]["rss_mib"], 13.4)
        self.assertEqual(zb["arms"]["rapidgzip-P4"]["cpu_s"], 33.7)
        self.assertEqual(zb["arms"]["rapidgzip-P4"]["rss_mib"], 596.2)

        # Single-thread round counts match raw files (round 0 dropped)
        self.assertEqual(data["single_thread"]["wikidata"]["arms"]["fast"]["rounds"], 11)
        self.assertEqual(
            data["single_thread_now"]["unchecked"]["wikidata"]["arms"]["fast"]["rounds"], 10
        )
        self.assertEqual(
            data["single_thread_now"]["release"]["wikidata"]["arms"]["fast"]["rounds"], 10
        )
        self.assertEqual(
            data["single_thread_now"]["unchecked"]["wikidata"]["arms"]["fast"]["ratio"], 1.0
        )

    def test_generated_files_up_to_date(self):
        for rel, content in figures.build().items():
            path = ROOT / rel
            self.assertTrue(path.exists(), f"missing {rel}")
            self.assertEqual(path.read_text(), content, f"stale {rel}")

    def test_parallel_svg_marks_unchecked(self):
        svg = figures.build()["docs/figures/parallel.svg"]
        self.assertIn("unchecked, 1 MiB", svg)
        self.assertIn("unchecked, 2 MiB", svg)


class TestBenchHistory(unittest.TestCase):
    def test_empty_store_and_pending_i9(self):
        data, latest = bench_history.build(
            lambda _path: None, "HEAD", evidence_ref=None, evidence_store=Path("/nonexistent")
        )
        self.assertIsNone(latest)
        self.assertEqual(data["commits"], [])
        self.assertEqual(data["links"], [])
        self.assertEqual(data["build"], "safe")
        self.assertEqual(data["i9_qualification"]["status"], "pending")
        self.assertEqual(data["i9_qualification"]["runs"], [])
        self.assertEqual(data["i9_qualification"]["attempts"][0]["outcome"], "REFUSED")

    def test_real_bench_results_ref(self):
        data, latest = bench_history.build(
            bench_history.reader(None, "origin/bench-results"),
            "origin/master",
            evidence_ref="origin/evidence",
        )
        self.assertIsNotNone(latest)
        self.assertEqual(len(data["commits"]), 13)
        self.assertEqual(len(data["links"]), 13)
        self.assertEqual(len(data["gaps"]), 0)
        self.assertEqual(data["default_cpu"], "EPYC 9V74")
        self.assertEqual(data["i9_qualification"]["status"], "pending")
        self.assertEqual(data["i9_qualification"]["runs"], [])
        self.assertEqual(data["i9_qualification"]["attempts"][0]["outcome"], "REFUSED")

        # Verify PR #16 and #21 exact paired log ratios
        by_pr = {link["pr"]: i for i, link in enumerate(data["links"])}
        idx16 = by_pr[16]
        idx21 = by_pr[21]
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["wall"][idx16][0], 0.045016, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|4"]["wall"][idx16][0], 0.061871, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["wall"][idx21][0], -0.153972, places=5)
        self.assertAlmostEqual(data["changes"]["wikidata|1"]["rss"][idx21][0], 1.430585, places=5)

        alt = bench_history.alternatives_data(latest, data)
        self.assertIsNotNone(alt)
        assert alt is not None
        self.assertEqual(alt["build"], "safe")
        self.assertTrue(alt["parallel"]["upigz"])
        self.assertTrue(alt["parallel"]["rapidgzip"])
        for st in ("igzip", "libdeflate", "pigz", "gzip"):
            self.assertFalse(alt["parallel"][st])

    def test_i9_qualification_strict_gate(self):
        good = {
            "id": "i9-qual-test",
            "host_class": "physical_i9",
            "valid": True,
            "kind": "qualification",
            "tracks": [],
        }
        bad_invalid = {
            "id": "i9-invalid",
            "host_class": "physical_i9",
            "valid": False,
            "kind": "qualification",
        }
        bad_cloud = {
            "id": "cloud-vm-dryrun",
            "host_class": "cloud_vm",
            "valid": True,
            "kind": "qualification",
        }
        bad_forecast = {
            "id": "w5-model",
            "host_class": "physical_i9",
            "valid": True,
            "kind": "model_forecast",
        }
        self.assertTrue(bench_history.is_verified_physical_i9_run(good))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_invalid))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_cloud))
        self.assertFalse(bench_history.is_verified_physical_i9_run(bad_forecast))

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            for name, obj in [
                ("good.json", good),
                ("invalid.json", bad_invalid),
                ("cloud.json", bad_cloud),
                ("forecast.json", bad_forecast),
            ]:
                (td / name).write_text(json.dumps(obj))
            iq = bench_history.i9_qualification(evidence_ref=None, evidence_store=td)
            self.assertEqual(iq["status"], "verified")
            self.assertEqual([r["id"] for r in iq["runs"]], ["i9-qual-test"])


if __name__ == "__main__":
    unittest.main()

"""Integration tests with the shipped grids. No perf, workstation or real run required."""
import json
import os
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

from collect_grid import child_wall, dry_run, fixture
from grid import CORPORA, FROZEN, GATES, HERE, LAYOUTS, index_cells, plan, validate_contrasts
from score_i9_cal import parse_perf_stat_detailed, score_bundle, validate_pmu_events


class GridTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.tmp.name)
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.bundle = cls.root / "v4"
        cls.frozen = json.loads(FROZEN["v4"].read_text())
        # Fail even if someone later introduces a setup probe or an external binary dependency.
        with mock.patch("subprocess.run", side_effect=AssertionError("dry run launched command")):
            cls.summary = {v: dry_run(cls.root / v, v) for v in FROZEN}

    def test_whole_grid(self):
        for v, n, runs in (("v2", 20, 40), ("v3", 208, 252), ("v4", 223, 294)):
            result = self.summary[v]
            self.assertEqual(result["alignment_pairs"], n)
            self.assertEqual(result["processes"], runs)
            for layout in LAYOUTS:
                layout_result = result["layouts"][layout]
                self.assertEqual(layout_result["cells"], n)
                self.assertEqual(layout_result["unmeasured"], 0)
                if v == "v4":
                    self.assertEqual(layout_result["contrasts"], 149)
                    self.assertEqual(layout_result["abstentions"], 39)
                    self.assertEqual(layout_result["directions_exercised"], 110)
                    self.assertEqual(layout_result["central_roundtrip"]["all_four_gates"], "PASS")
                    self.assertEqual(layout_result["gate_status"]["G2_directional_rank"], "FAIL")

    def test_v5_must_retain_every_directed_cp11_contrast(self):
        forecast = self.root / "altered.json"
        for case in ("drop", "reverse", "reclassify"):
            grid = json.loads(FROZEN["v4"].read_text())
            pair = grid["contrasts"][0]
            if case == "drop":
                grid["contrasts"].pop()
                grid["n_contrasts"] -= 1
            elif case == "reverse":
                pair["cell_a"], pair["cell_b"] = pair["cell_b"], pair["cell_a"]
            else:
                pair["group"] = "other"
            forecast.write_text(json.dumps(grid))
            with self.subTest(case=case), self.assertRaisesRegex(ValueError, "contrasts differ"):
                dry_run(self.root / case, "v5", forecast)

    def test_cli_dry_run_and_protocol(self):
        env = dict(os.environ, PATH=os.environ["PATH"])
        result = subprocess.check_output(["bash", str(HERE / "run_i9_cal.sh"), "--dry-run"], env=env)
        self.assertEqual(json.loads(result), self.summary)
        report = json.loads(subprocess.check_output([
            "python3", str(HERE / "score_i9_cal.py"), self.bundle, FROZEN["v4"], GATES]))
        self.assertEqual(report["kind"], "synthetic")
        self.assertFalse(report["cycles_ghz_fallback_used"])
        self.assertEqual(set(report["band_checks"]), set(index_cells(self.frozen)))
        self.assertEqual(set(report["jcc32_band_checks"]), set(index_cells(self.frozen)))
        for key, check in report["band_checks"].items():
            value = check["obs_gbs_drop" if key.endswith("_drop") else "obs_gbs_call"]
            self.assertEqual(check["obs_gbs"], value)
            if key.endswith("_drop"):
                self.assertLess(value, check["obs_gbs_call"])

    def invalid(self):
        result = score_bundle(self.bundle, FROZEN["v4"], GATES)
        self.assertEqual(result["status"], "INVALID", result.get("reason"))

    def test_missing_or_ambiguous(self):
        f = self.bundle / "perf_w3_m3a_source_64k_t4_streaming_jcc32.csv"
        for name in ["other.csv", "perf_unknown_default.csv", "perf_w3_m3a_stream_source_64k_t4_jcc32.csv"]:
            with self.subTest(name=name):
                path = f.rename(self.bundle / name)
                try:
                    self.invalid()
                finally:
                    path.rename(f)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            index_cells({"cells": self.frozen["cells"] * 2})
        with self.assertRaisesRegex(ValueError, "disagree"):
            validate_contrasts(self.frozen, {"contrasts": []}, index_cells(self.frozen))

    def test_reject_corrupted_both_layouts(self):
        for layout in LAYOUTS:
            f = self.bundle / f"wall_w6_fresh_w3_swar_wd-64_1024k_t4_fresh_4k_drop_{layout}.json"
            original = f.read_text()
            try:
                for k, v in (("boundary", "streaming"), ("raw_bytes", 1), ("chunk_bytes", 262144),
                             ("call_wall_s", "NaN"), ("drop_wall_s", None), ("drop_inc_wall_s", 1),
                             ("threads", 10), ("raw_sha256", "wrong"), ("layout", "wrong")):
                    with self.subTest(layout=layout, field=k):
                        f.write_text(json.dumps(dict(json.loads(original), **{k: v})))
                        self.invalid()
                f.write_text("{")
                self.invalid()
            finally:
                f.write_text(original)
            f = self.bundle / f"perf_w6_stream_ht_wd-256_256k_t20_streaming_{layout}.csv"
            original = f.read_text()
            try:
                for v in ("NaN", "79.99", "", "oops", "inf"):
                    f.write_text(original.replace("98.50", v))
                    self.invalid()
            finally:
                f.write_text(original)

    def test_reject_invalid_child_stats_and_pmu(self):
        r = next(r for r in plan(self.frozen) if r.backing == "calloc_4k")
        stdout, csv = fixture(r)
        for k, v in (("call_ns", 0), ("drop_ns", None), ("raw_sha256", ""), ("decoder", "master")):
            with self.assertRaises(ValueError):
                child_wall(r, json.dumps(dict(json.loads(stdout), **{k: v})), "synthetic")
        with self.assertRaises(ValueError):
            parse_perf_stat_detailed(csv + csv)
        for v in ("nan", "inf", "0", "abc", "<not counted>"):
            lines = csv.splitlines()
            lines[1] = v + ",," + lines[1].split(",,")[1]
            self.assertTrue(validate_pmu_events(parse_perf_stat_detailed("\n".join(lines))))

    def test_v2_dispatch(self):
        runs = plan(json.loads(FROZEN["v2"].read_text()))
        decoders = {key: r.decoder for r, cells in runs.items() for key, _ in cells}
        self.assertEqual(decoders["w5_cand_fresh_t10"], "w5_candidate")
        self.assertEqual(decoders["w5_ht_fresh_ablation_t10"], "w5_highthread")
        self.assertEqual(decoders["w3_fast_bce_direct_stream_t1"], "w3_fast_bce_direct")


@unittest.skipUnless(os.getenv("CFAR_CHILD_DIR") and os.getenv("CFAR_CORPORA"), "optional local decoder check")
class CalibrationChildTest(unittest.TestCase):
    def test_calibration_input_and_control_handshake(self):
        """Run every path on cg_wd-16. Fake the perf acknowledgement, never invoke perf."""
        corpus = json.loads((HERE.parent / "corpus_split.json").read_text())["corpora"]["cg_wd-16"]
        path = Path(os.environ["CFAR_CORPORA"]) / corpus["filename"]
        cases = set()
        for version in ("v2", "v4"):
            for r in plan(json.loads(FROZEN[version].read_text())):
                cases.add((r.layout, r.decoder, r.backing, min(r.threads, 4)))
        for layout, arm, mode, t in sorted(cases):
            with self.subTest(layout=layout, arm=arm, mode=mode, threads=t), tempfile.TemporaryDirectory() as td:
                fifo = Path(td)
                for name in ("ctl", "ack"):
                    os.mkfifo(fifo / name)
                commands = []

                def control():
                    with (fifo / "ctl").open() as tx, (fifo / "ack").open("w") as rx:
                        for msg in tx:
                            commands.append(msg.strip())
                            rx.write("ack\n")
                            rx.flush()

                listener = threading.Thread(target=control, daemon=True)
                listener.start()
                child = Path(os.environ["CFAR_CHILD_DIR"]) / f"child_{layout}"
                data = json.loads(subprocess.check_output(
                    [child, arm, mode, str(t), "1048576", path, str(corpus["raw_bytes"])],
                    env=dict(os.environ, CFAR_CONTROL=td), timeout=30))
                listener.join(timeout=1)
                self.assertEqual(commands, ["enable", "disable"])
                self.assertEqual(data["raw_sha256"], corpus["raw_sha256"])
                self.assertGreater(data["call_ns"], 0)
                self.assertEqual(data["drop_ns"] > 0, mode != "stream")


if __name__ == "__main__":
    unittest.main()

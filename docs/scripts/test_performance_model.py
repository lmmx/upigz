"""The Performance model exporter: scores, classes, price currency and missing results.

    uv run --no-project -p 3.13 --with jsonschema==4.25.1 python -m unittest docs/scripts/test_performance_model.py

They read the repository's own evidence, and time nothing. The i9 tests need the evidence branch.
"""

import copy
import importlib.util
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import jsonschema

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs/scripts"))
import performance_model as pm  # noqa: E402

V012, V013 = "6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a", "5da1c63d41af36b8a8ddac9334f08cb102606c7e"


def registry():
    return tomllib.loads((ROOT / pm.REGISTRY).read_text())


class Readout(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = pm.build("HEAD")
        cls.studies = {e["id"]: e for e in cls.data["evaluations"]}

    def test_schema_and_determinism(self):
        schema = json.loads(
            (ROOT / "docs/site/assets/data/performance-model-schema.json").read_text()
        )
        jsonschema.validate(self.data, schema)
        again = pm.build("HEAD")
        self.assertEqual(json.dumps(self.data), json.dumps(again))
        self.assertEqual(pm.tables(self.data), pm.tables(again))

    def test_scores_match_the_journals(self):
        """The research journals scored these before the page existed."""
        vm = self.studies["vm-fresh-0.1.3"]["summary"]
        self.assertAlmostEqual(vm["median_ape_pct"], 13.06, delta=0.01)
        self.assertAlmostEqual(vm["heldout_median_ape_pct"], 13.37, delta=0.01)
        writes = self.studies["vm-writes-0.1.2"]["summary"]
        self.assertEqual((writes["exact"], writes["n_measured"]), (13, 13))
        first = self.studies["vm-stream-0.1.1"]["cells"] + self.studies["vm-fresh-0.1.1"]["cells"]
        apes = sorted(abs(c["error_pct"]) for c in first)
        self.assertEqual(len(apes), 48)
        self.assertAlmostEqual((apes[23] + apes[24]) / 2, 5.27, delta=0.01)

    def test_i9_forecast_is_the_frozen_one(self):
        """The page's curve is the file's, and the file is what its script still computes."""
        curve = pm.load(pm.MODEL + "fresh_forecasts_frozen.json")["i9_10900k_wd256_forecast"]
        cells = self.studies["i9-fresh-0.1.3"]["cells"]
        self.assertEqual(
            [(c["threads"], c["predicted"]) for c in cells],
            [(r["threads"], r["F1_direct_carve_gbs"]) for r in curve["curve"]],
        )
        measured = self.data["machine_observations"]["release_curves"]["0.1.3"]["tracks"]["fresh"]
        self.assertEqual([c["measured"] for c in cells], [p["gbps"][0] for p in measured])
        spec = importlib.util.spec_from_file_location(
            "price_fresh", ROOT / "research/resource_model/scripts/price_fresh.py"
        )
        price_fresh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(price_fresh)
        rows = pm.load(pm.MODEL + "fresh_model_0_1_2.json")
        self.assertEqual(json.loads(json.dumps(price_fresh.forecast_i9_scaling(rows))), curve)

    def test_classes(self):
        for e in self.studies.values():
            with self.subTest(e["id"]):
                if e["validation_class"] == "frozen_prediction":
                    self.assertIsNotNone(e["frozen"])
                    if e["measured"] is not None:
                        self.assertLess(e["frozen"], e["measured"])
                else:
                    self.assertEqual(e["id"], "i9-fresh-0.1.2-fit")
                    self.assertEqual(e["validation_class"], "calibration_fit")

    def test_old_receipts_keep_their_own_versions(self):
        """The counts and the fresh forecast's run are 0.1.3's, whatever was paired since."""
        ext = self.data["extensions"]
        for kind in ("cachegrind_counters", "system_calls"):
            self.assertEqual((ext[kind]["baseline"], ext[kind]["candidate"]), ("0.1.2", "0.1.3"))
        run = ext["fresh_forecast_run"]
        self.assertEqual(run["candidate"], "0.1.3")
        self.assertTrue(run["verdict"].startswith("VALID: FAIL"))
        self.assertIn("0.1.3", run["result"])

    def test_no_study_mixes_contracts(self):
        for e in self.studies.values():
            self.assertIn(e["contract"], pm.CONTRACTS)
            self.assertIn(self.data["scopes"][e["scope_id"]]["route"], pm.CONTRACTS[e["contract"]])
        gaps = {m["id"] for m in self.data["provenance"]["missing_coverage"]}
        self.assertNotIn("i9-cli-forecast", gaps)
        self.assertNotIn("i9-fresh-forecast", gaps)
        self.assertNotIn("i9-streaming-forecast", gaps)

    def test_work_adds_up(self):
        rows = {
            (r["workload"], r["threads"], r["strategy"]): r
            for r in pm.load(pm.MODEL + "fresh_model_0_1_2.json")
        }
        for w in self.data["resource_counts"]["workloads"]:
            key = w["workload"], w["threads"]
            for variant, strategy in (
                ("fresh-0.1.2", "F0_v012_baseline"),
                ("fresh-0.1.3", "F1_direct_carve"),
            ):
                total = rows[(*key, strategy)]["total_fresh_physical_bytes"]
                self.assertEqual(sum(w["variants"][variant].values()), total)

    def test_every_forecast_price_is_registered(self):
        """A price that the forecast used can't be left off the page."""
        for group in registry()["price_set"]:
            if "pointer" not in group:
                continue
            table = pm.load(group["source"])
            for key in group["pointer"]:
                table = table[key]
            numbers = {k for k, v in table.items() if isinstance(v, (int, float, dict))}
            named = {p["id"] for p in group["price"] if "source" not in p}
            with self.subTest(group["id"]):
                self.assertEqual(numbers - named, set(group.get("not_prices", [])))


class Stages(unittest.TestCase):
    def test_shares_add_up_to_the_clock(self):
        account = pm.stages()
        self.assertEqual(len(account["cells"]), 10 * 3 * 5)
        for c in account["cells"]:
            with self.subTest(c["file"], contract=c["contract"], workers=c["workers"]):
                self.assertAlmostEqual(sum(c["wall"].values()) + c["idle"], 1, delta=2e-3)
                self.assertLessEqual(c["occupancy"], 1)

    def test_a_forecast_from_inside_a_run_is_the_runs_own(self):
        study = next(s for s in registry()["study"] if s.get("frozen_in_run"))
        frozen, measured, _ = pm.frozen_in_run(study)
        self.assertLess(frozen, measured)
        run = study["frozen_in_run"] | {"sha256": "0" * 64}
        with self.assertRaises(ValueError):
            pm.frozen_in_run(study | {"frozen_in_run": run})
        other = "research/timing_model/forecasts/0.1.6-vm.json"
        with self.assertRaises(ValueError):
            pm.frozen_in_run(study | {"forecast": other})

    def test_the_rule_is_applied_as_posted(self):
        """Lower median than both baselines, and lower mean error on 7 of 8 files (#2, 8282227974)."""
        done = pm.stages()["score"]
        m = done["models"]
        rest = {k: v["all"]["median_ape"] for k, v in m.items() if k != "stages"}
        strong = min(rest, key=rest.get)
        won = [
            f
            for f, v in m["stages"]["by_file"].items()
            if v["mean_ape"] < m[strong]["by_file"][f]["mean_ape"]
        ]
        self.assertEqual(won, done["verdict"]["files_won"])
        better = m["stages"]["all"]["median_ape"] < rest[strong] and len(won) >= 7
        self.assertEqual(done["verdict"]["better"], better)


class Currency(unittest.TestCase):
    def test_changed_code_invalidates(self):
        self.assertEqual(pm.live(V012, V013, ["src/decode/finder.rs"]), ("applies", []))
        self.assertEqual(
            pm.live(V012, V013, ["src/decode/direct.rs", "src/decode/finder.rs"]),
            ("INVALIDATED", ["src/decode/direct.rs"]),
        )
        self.assertEqual(pm.live(V012, V012, ["src/decode/direct.rs"]), ("applies", []))
        self.assertEqual(pm.live(V012, V013, []), ("applies", []))

    def test_unknown_is_never_current(self):
        reg, curves = registry(), pm.release_curves()
        for p in reg["price_set"][1]["price"]:
            p["valid_at"] = "0" * 40
        got = pm.price_entries(reg, curves, V013)
        named = [p for p in got if p["set"] == "i9-fresh-forecast" and p["live_state"] == "UNKNOWN"]
        self.assertTrue(named)
        self.assertLessEqual({p["effective_status"] for p in named}, {"unknown", "stale"})

    def test_assumed_is_never_current(self):
        for p in pm.price_entries(registry(), pm.release_curves(), V013):
            if p["kind"] == "assumed":
                self.assertNotEqual(p["effective_status"], "current", p["price"])

    def test_followup_is_due_until_recorded(self):
        reg, curves = registry(), pm.release_curves()
        newest = list(curves.values())[-1]["source"]  # (the anchors are fitted on its run)
        prices = pm.price_entries(reg, curves, newest)
        self.assertEqual(pm.due(reg, curves, prices)["anchors_moved"], [])
        reg["followup"] = []
        self.assertEqual(pm.due(reg, curves, prices)["status"], "due")


class Studies(unittest.TestCase):
    """A new study's life, on files committed to a scratch repository."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        old = pm.ROOT
        pm.ROOT = self.root
        self.addCleanup(setattr, pm, "ROOT", old)
        self.git("init", "-q")
        self.study = {
            "id": "s", "title": "S", "contract": "streaming", "machine": "m", "note": "",
            "adapter": "cells", "state": "planned",
        }  # fmt: skip

    def git(self, *args, date="2030-01-01T00:00:00Z"):
        env = {
            "PATH": "/usr/bin:/bin:/usr/local/bin", "HOME": str(self.root),
            "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com", "GIT_AUTHOR_DATE": date,
            "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.com",
            "GIT_COMMITTER_DATE": date,
        }  # fmt: skip
        return subprocess.run(
            ["git", "-C", str(self.root), *args], env=env, check=True, capture_output=True
        ).stdout.decode()

    def commit(self, name, value, date):
        (self.root / name).write_text(json.dumps(value))
        self.git("add", name)
        self.git("commit", "-qm", name, date=date)
        return self.git("rev-parse", "HEAD").strip()

    def forecast(self, date="2030-01-02T00:00:00Z"):
        cells = [{"workload": w, "threads": 1, "predicted": 0.9} for w in "ab"]
        sha = self.commit(
            "f.json",
            {"schema": "upigz-forecast-cells/v1", "quantity": "ratio", "cells": cells},
            date,
        )
        self.study |= {"state": "frozen", "forecast": "f.json", "frozen_at": sha}

    def observe(self, date, workload="a"):
        cells = [{"workload": workload, "threads": 1, "measured": 0.8, "ci95": [0.7, 0.85]}]
        self.commit("o.json", {"schema": "upigz-observed-cells/v1", "cells": cells}, date)
        self.study |= {"state": "measured", "observed": "o.json"}

    def test_planned_has_no_figure(self):
        got = pm.evaluate(self.study, {}, "HEAD")
        self.assertEqual((got["cells"], got["validation_class"]), ([], "none"))

    def test_frozen_then_measured(self):
        self.forecast()
        got = pm.evaluate(self.study, {}, "HEAD")
        self.assertEqual(got["validation_class"], "frozen_prediction")
        self.assertEqual([c["measured"] for c in got["cells"]], [None, None])
        self.assertEqual(got["summary"], {"n_cells": 2, "n_measured": 0})
        self.observe("2030-01-03T00:00:00Z")
        got = pm.evaluate(self.study, {}, "HEAD")
        self.assertEqual(got["validation_class"], "frozen_prediction")
        self.assertEqual(got["summary"]["n_measured"], 1)
        self.assertIsNone(got["cells"][1]["measured"])
        self.assertNotIn("error_pct", got["cells"][1])
        self.assertEqual(got["summary"]["direction_right"], 1)

    def test_a_forecast_after_its_measurement_is_retrospective(self):
        self.observe("2030-01-01T12:00:00Z")
        self.forecast("2030-01-02T00:00:00Z")
        self.study["state"] = "measured"
        got = pm.evaluate(self.study, {}, "HEAD")
        self.assertEqual(got["validation_class"], "retrospective_replay")

    def test_an_edited_forecast_is_refused(self):
        self.forecast()
        value = json.loads((self.root / "f.json").read_text())
        value["cells"][0]["predicted"] = 0.8
        self.commit("f.json", value, "2030-01-04T00:00:00Z")
        with self.assertRaises(Exception):
            pm.evaluate(self.study, {}, "HEAD")

    def test_an_unknown_freeze_is_retrospective(self):
        self.forecast()
        self.study["frozen_at"] = "0" * 40
        got = pm.evaluate(self.study, {}, "HEAD")
        self.assertEqual(got["validation_class"], "retrospective_replay")

    def test_a_result_nobody_forecast_is_refused(self):
        self.forecast()
        self.observe("2030-01-03T00:00:00Z", workload="c")
        with self.assertRaises(Exception):
            pm.evaluate(self.study, {}, "HEAD")


class Receipt(unittest.TestCase):
    def test_a_changed_bundle_is_refused(self):
        entry = copy.deepcopy(registry()["paired"][-1])
        blob = pm.read_evidence(entry["commit"], entry["bundle"])
        sidecar = pm.read_evidence(entry["commit"], entry["bundle"] + ".sha256")
        with self.assertRaisesRegex(Exception, "wrong evidence digest"):
            pm.replay_paired(entry, blob + b"\0", sidecar)
        with self.assertRaisesRegex(Exception, "wrong head"):
            pm.replay_paired(entry | {"head": "0" * 40}, blob, sidecar)


if __name__ == "__main__":
    unittest.main()

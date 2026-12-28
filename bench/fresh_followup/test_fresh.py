"""Check the narrower design without spending an attempt."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import fresh  # noqa: E402
import test_physical as phys  # noqa: E402


class Fresh(unittest.TestCase):
    def test_only_same_chunk_fresh(self):
        plan = fresh.plan()
        fresh.check(plan)
        old = fresh.m3a.load(fresh.m3a.PLAN)
        cells = [p for p in old["panels"] if p["mode"] == "oneshot"]
        self.assertEqual(
            [{**p, "batches": 0} for p in cells], [{**p, "batches": 0} for p in plan["panels"]]
        )
        self.assertEqual(len(cells), 12)
        self.assertEqual(sum(p["batches"] for p in plan["panels"]), 83)
        self.assertEqual(set(plan["corpora"]), {p["corpus"] for p in cells})
        fresh.check(fresh.dry(plan))
        with self.assertRaises(ValueError):
            fresh.check(old)
        for change in [{"mode": "stream"}, {"ctrl": "m3a_repaired:4:1024"}, {"batches": 1}]:
            altered = copy.deepcopy(plan)
            altered["panels"][0].update(change)
            with self.assertRaises(ValueError):
                fresh.check(altered)
        with self.assertRaises(SystemExit):
            fresh.main(["run"])

    def test_both_metrics_and_all_guards(self):
        for key, verdict in [
            (None, "PASS"),
            ("binary", "LOSS"),
            ("heldout-docs", "LOSS"),
            ("wd-64", "LOSS"),
        ]:
            plan = fresh.plan()

            def ms(panel, arm):
                return 11 if panel["corpus"] == key and not arm.startswith("ctrl") else 10

            samples, batches = phys.synthetic(plan, ms, 0.002)
            r = fresh.m3a.judge_all(plan, samples, batches)
            self.assertEqual(set(r["decisions"]), {"guard oneshot"})
            self.assertEqual(r["decisions"]["guard oneshot"]["verdict"], verdict)
            self.assertEqual(len(r["cells"]), 24)
            self.assertEqual({c["metric"] for c in r["cells"]}, {"api", "drop_inc"})
            self.assertIn("INVALID", fresh.m3a.judge_all(plan, samples[:-1], batches)["outcome"])

    def test_release_alone_can_lose_and_a_bad_copy_invalidates(self):
        plan = fresh.plan()
        samples, batches = phys.synthetic(plan, 10, 0.002)
        for s in samples:
            if (
                s["file"] == "binary.tar.gz"
                and s["threads"] == 20
                and not s["arm"].startswith("ctrl")
            ):
                s["drop_ms"] += 1

        def judge():
            return fresh.m3a.judge_all(plan, samples, batches)["decisions"]["guard oneshot"]

        result = judge()
        self.assertEqual(result["verdict"], "LOSS")
        self.assertEqual([v["verdict"] for v in result["against"].values()], ["PASS", "LOSS"])
        for s in samples:
            if s["arm"] == "same-J":
                s["api_ms"] = [12]
        self.assertEqual(judge()["verdict"], "INVALID")


if __name__ == "__main__":
    unittest.main()

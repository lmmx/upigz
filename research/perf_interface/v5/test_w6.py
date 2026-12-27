"""Manufactured W6 clocks exercise the full registered join without reading any archive."""
import copy
import unittest
from unittest.mock import patch

from . import w6
from .design import HT, M3, STREAM, Cell
from .evaluate import Measurements
from .frozen import DEFAULT, Panel
from .inputs import ROOT, read
from .receipts import LAYOUTS
from .uncertainty import A, B


def manufacture(panel, plans):
    reports, decisions, data = [], {}, []
    for i, p in enumerate(plans):
        fresh = p["mode"] != "stream"
        decisions[p["route"]+" "+p["mode"]] = dict(verdict="LOSS")
        for metric in (("api", "drop_inc") if fresh else ("api",)):
            reports.append(dict(p, aa_pass=True, metric=metric))
        observed = Measurements(panel, f"made-up/{i}", tuple(LAYOUTS.values()))
        data.append(observed)
        # Give the very same W6 key two different values. The reversal of
        # the unpaired control sign through the common reference is intentional.
        high = p["ctrl"].split(":")[0] == HT
        for arm, ms in [("cand", 4 if high else 1), ("same", 4 if high else 1), ("ctrl", 3 if high else 2)]:
            for layout in LAYOUTS:
                api = [ms] if fresh else [ms]*int(p["how"].split("/")[1])
                sample = dict(panel=w6.name(p), arm=arm+"-"+layout, threads=p["threads"], termination="success",
                              api_ms=api, drop_ms=.25 if fresh else 0, cpu_ms=api, minflt=[1]*len(api),
                              nivcsw=[0]*len(api), mhz=[4234], rss_kb=100)
                for batch in range(p["batches"]):
                    for repeat in range(24):
                        sample.update(batch=batch, round=24*batch+repeat)
                        w6.observe(panel, i, p, sample, observed)
    return data, dict(cells=reports, decisions=decisions)


@unittest.skipUnless((DEFAULT/"seal.json").is_file(), "requires the completed forecast")
class Retained(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.panel = Panel("i9")
        cls.plans = read(ROOT/"v5/registration_w6.json")["panels"]
        cls.data, cls.published = manufacture(cls.panel, cls.plans)
        with patch("v5.metrics.DRAWS", 32):
            cls.walls, cls.pairs, cls.aa = w6.read_panels(cls.panel, cls.plans, cls.published, cls.data)

    def test_two_layouts_and_repeated_keys(self):
        self.assertEqual((len(self.walls), len(self.pairs), len(self.aa)), (464, 232, 232))
        self.assertTrue(all(r["observed"] == 1 for r in self.aa))
        self.assertTrue(all(r["matched"] for r in self.pairs))
        self.assertEqual(len(list(w6.unique(self.walls, False))), 372)
        distinct = list(w6.unique(self.walls))
        self.assertEqual(len(distinct), 374)
        self.assertTrue(any(r["observed_ns"] == 2_500_000 for r in distinct if r["boundary"] == STREAM))
        for r in self.pairs:
            high = Cell.decode(r["b"]).decoder == HT
            drop = .25 if Cell.decode(r["a"]).drop else 0
            self.assertEqual(r["observed"], (3+drop)/(4+drop) if high else (2+drop)/(1+drop))
            self.assertEqual(r["measured_ci95"], [r["observed"]]*2)

    @patch("v5.metrics.DRAWS", 32)
    def test_independent_batch_estimands(self):
        direct, bridge, quarter, double, missing = w6.independent(self.panel, self.plans, self.data, self.pairs)
        self.assertEqual(tuple(map(len, (direct, bridge, quarter, double, missing))), (30, 30, 24, 30, 6))
        self.assertFalse(any(r["matched"] for r in direct+bridge+quarter))
        self.assertTrue(all(r["observed"] == 2/3 and r["resolved"] == B for r in direct))
        self.assertTrue(all(r["observed"] == 8/3 and r["resolved"] == A and r["sign_change"]
                            and r["reference_drift"] == 4 for r in bridge))
        self.assertTrue(all(r["resolved_loss"] and not r["measured_both"] for r in double))

    def test_wrong_panel_or_route(self):
        p = self.plans[0]
        self.assertEqual(w6.name(p), "stream-stream-4+6-wd-256-4-vs-"+M3+"_4_1024")
        wrong = copy.deepcopy(self.published)
        wrong["cells"][0]["ctrl"] = wrong["cells"][0]["cand"]
        with self.assertRaisesRegex(ValueError, "wrong producer row"):
            w6.read_panels(self.panel, self.plans, wrong, self.data)
        with self.assertRaisesRegex(ValueError, "incorrect W6 control route"):
            w6.check_route(self.panel, p, dict(arm="ctrl-J", path=HT))
        record = dict(arm="same-D", path="HighThread", chunks_kept=4, direct_c0=0)
        with self.assertRaisesRegex(ValueError, "incorrect W6 path"):
            w6.check_route(self.panel, p, record)
        record.update(direct_c0=1, fp_recoveries=-1)
        self.assertIn("fp_recoveries", {r["counter"] for r in w6.check_route(self.panel, p, record)})
        with self.assertRaisesRegex(ValueError, "pooled unlike settings"):
            list(w6.unique([self.walls[0], dict(self.walls[0], role="unknown")]))


if __name__ == "__main__":
    unittest.main()

"""Deterministic tests using just the split manifest, evidence, and pinned registration refs."""
from __future__ import annotations

import math
import unittest
from collections import Counter
from unittest.mock import patch

from .calibrate import load_data
from .design import Cell, DIRECT, HT, M3, SPLIT, STREAM, CALL, W5, W6, local, physical
from .geometry import features
from .inputs import MIB, VALIDATION, guard, manifest, price_inputs
from .machine import clock, l3_service, machines, pairing, probes, random_rate
from .services import CAL, branch_mix, cycles, fit, search_cycles


class PricingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.prices = fit(CAL)
        cls.vm, cls.i9 = machines(probes())

    def test_price_source(self):
        h = self.prices
        self.assertEqual(set(h["calibration"]), set(guard(manifest())) - {"source-small"})
        self.assertEqual(set(h["calibration"]), set(price_inputs()))
        self.assertEqual(set(h["calibration"]), h["leave_one_out"].keys())
        for stage, check in h["checks"].items():
            self.assertGreater(check["n"], 0)
            self.assertEqual(stage in h["cycles"], not stage.endswith("_repeated"))
            self.assertLessEqual(set(check["input_totals_signed"]), set(h["calibration"]))
        for book in [h["cycles"], *h["leave_one_out"].values()]:
            self.assertEqual(book.keys(), h["cycles"].keys())
            for coeff in book.values():
                self.assertTrue(min(coeff.values()) >= 0 and math.isfinite(sum(coeff.values())) and
                                sum(coeff.values()) > 0)

    def test_excluded_rows_supply_no_price(self):
        def censored(path):
            for r in load_data(path):
                if r.get("observation", r)["corpus"] == "source-small":
                    yield {"corpus": "source-small"}  # omit every service, coefficient and time
                else:
                    yield r
        with patch("v5.calibrate.load_data", censored):
            self.assertEqual(fit(CAL), self.prices)
            self.assertEqual(machines(probes()), (self.vm, self.i9))

    def test_machine(self):
        self.assertEqual(self.i9["small_cycles"], [3359, 3190])
        self.assertAlmostEqual(self.vm["ghz"][0], self.prices["ghz"])
        self.assertGreater(clock(self.i9, 1), clock(self.i9, 8))
        self.assertEqual(clock(self.i9, 10), clock(self.i9, 20))
        self.assertEqual([pairing(self.i9, k) for k in (1, 10, 16, 20)], [0, 0, .75, 1])
        self.assertEqual(pairing(self.vm, 5), 0)
        for m in (self.vm, self.i9):
            self.assertLess(random_rate(m, 1, 1), random_rate(m, 1, 4))
            self.assertLessEqual(random_rate(m, 10, 4), max(m["read"]))
            self.assertGreater(min(m["small_cycles"]), max(m["huge_cycles"]))
            self.assertLess(m["huge_drop"], m["small_drop"])
        a, cap = l3_service(self.i9, 0)
        b, high = l3_service(self.i9, 20)
        self.assertEqual((a, cap), (11.02, high))
        self.assertGreater(b, a)
        self.assertLess(cap, 4)
        self.assertGreater(cap, 3)

    def test_features(self):
        self.assertEqual(branch_mix(0, 0), 0)
        self.assertEqual(branch_mix(100, 200), 100)
        self.assertEqual(branch_mix(200, 200), 0)
        obs = features()
        self.assertEqual(len(obs), 101)
        book = self.prices["cycles"]
        rejected = [(o["corpus"], s["hit"]) for o in obs.values() for s in o["scans"] if s["squash"]]
        self.assertEqual((len(rejected), len(set(rejected))), (15, 11))
        for (_, route, _), o in obs.items():
            for i, c in enumerate(o["chunks"]):
                self.assertEqual(c["full"]["raw"], c["raw"])
                for stage in ("m3_p1", "m3_replay", "m3_win", "refill"):
                    self.assertGreater(cycles(book, stage, o, i), 0)
                if route == "w3":
                    self.assertGreater(cycles(book, "m0_p1", o, i), 0)
                    self.assertGreater(cycles(book, "m0_resolve", o, i), 0)
                    self.assertGreaterEqual(c["m0_init"], 2*(c["raw"] + 32768))
                for path in ("ht5", "f5", "ht6"):
                    if path in c:
                        self.assertGreater(cycles(book, path+"_p1", o, i), 0)
                        self.assertGreaterEqual(cycles(book, path+"_replay", o, i), 0)
            if route in ("w5", "w6"):
                self.assertGreater(cycles(book, "header"+route[1], o, 0), 0)
            for scan in o["scans"]:
                k = "find5" if route == "split" else "find"+route[1]
                self.assertGreater(sum(x for _, x in search_cycles(book, k, scan)), 0)


class PanelTests(unittest.TestCase):
    def test_design(self):
        p, vm = physical(), local()
        self.assertEqual(p.summary()["legacy_labels"], {"v2": 20, "v3": 208, "v4": 223})
        self.assertEqual((len(p.cells), len(vm.cells)), (641, 227))
        self.assertEqual({c.corpus for c in vm.cells}, set(VALIDATION))
        self.assertFalse({c.corpus for c in p.cells} & set(VALIDATION))
        self.assertEqual(Counter(q["source"] for q in p.pairs), dict(
            v4=149, secondary=80, triangle=54, registration_w5=72, registration_w6=116,
            qualification_chunks=72))
        for panel in (p, vm):
            for c in panel.cells:
                self.assertEqual(c, Cell.decode(c.key))
                if c.drop:
                    self.assertIn(c.call, panel.cells)
            for q in panel.pairs:
                a, b = [Cell.decode(q[k]) for k in ("a", "b")]
                self.assertEqual((a.corpus, a.boundary), (b.corpus, b.boundary))
                self.assertIn(a, panel.cells)
                self.assertIn(b, panel.cells)

    def test_routing(self):
        for d in (W5, W6):
            self.assertEqual(Cell("c", d, 2, 256, CALL).path(MIB-1), DIRECT)
            self.assertEqual(Cell("c", d, 2, 256, CALL).path(MIB), SPLIT)
            self.assertEqual(Cell("c", d, 4, 256, STREAM).path(MIB//2-1), DIRECT)
        self.assertEqual(Cell("c", W5, 4, 256, STREAM).path(MIB//2), HT)
        self.assertEqual(Cell("c", W5, 4, 256, CALL).path(MIB), M3)
        self.assertEqual(Cell("c", W6, 4, 256, CALL).path(MIB), W6)


if __name__ == "__main__":
    unittest.main()

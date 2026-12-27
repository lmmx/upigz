"""Check that hot service is paid once and overlap mechanisms have physical limits."""
from __future__ import annotations

import copy
import unittest

from .audit import profile_ledger
from .engine import Context, Plan, Scenario, Work
from .machine import machines, probes
from .transfer import PARTS, microarchitecture, prices, project, transfer_omissions


def example():
    branch = dict(fused_pairs=500, total_taken=600, tage_cond_miss=45, hsw_cond_miss=50,
                  ittage_ind_miss=1, rsb_ret_miss=1)
    cache = dict(loads=[2400, 520, 192, 72], stores=[1320, 42, 21, 0],
                 waves=[0, 150, 80, 10], irregular=[0, 300, 160, 40])
    def code(cycles, floor):
        return dict(instructions=2048., cycles=cycles, resource_cycles=floor, uops=2200.,
                    chain=dict(cycles=590, interval=max(600, floor)))
    return dict(branch=branch, eligible=1, ir=10000, zen=code(540, 410), skl=code(595, 550),
                sibling=code(1101, 1100), vm=cache, i9=cache, smt=cache)


class TransferTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.vm, cls.i9 = machines(probes())

    def test_dependency_bound(self):
        p = example()
        cpu, demands = microarchitecture(p, self.vm)
        self.assertAlmostEqual(sum(cpu[k] for k in ("issue", "dependency", "backend")), 600/2048)
        self.assertEqual(demands["random"]/demands["flights"], 4)
        p["zen"]["chain"]["cycles"] = 1124
        cpu, _ = microarchitecture(p, self.vm)
        self.assertAlmostEqual(sum(cpu[k] for k in ("issue", "dependency", "backend")), 1124/2048)

    def test_charges_ledger(self):
        item = dict(corpus="cal5-prose", route="w3", profiles={"m3_p1": example(), "short": {"eligible": 0}})
        rows = list(profile_ledger({"rows": [item]}, self.vm, self.i9))
        self.assertEqual([r["machine"] for r in rows], ["vm", "i9", "smt"])
        self.assertAlmostEqual(rows[0]["cycles_per_vm_cycle"], 1.)
        self.assertAlmostEqual(rows[0]["raw_core_cpi"], 600/2048)
        for r in rows:
            self.assertAlmostEqual(r["total_paid_cpi"], sum(r[k+"_paid_cpi"] for k in PARTS))
            self.assertGreater(r["serial_fill_extra_cpi"], 0.)
            self.assertEqual((r["dram_irregular"], r["dram_waves"]), (40, 10))

    def test_normalization(self):
        p = project(example(), self.vm, self.i9)
        self.assertAlmostEqual(sum(p["vm"][k] for k in PARTS), 1)
        self.assertGreater(sum(p["smt"][k] for k in PARTS), sum(p["i9"][k] for k in PARTS))
        plan = Plan()
        plan.serial(Work("test").add("stage", 2000))
        base = Context(self.vm, {"stage": p}).run(plan)
        t = base["wall_ns"]
        self.assertAlmostEqual(t, 2000/self.vm["ghz"][0])
        serial = Context(self.vm, {"stage": p}, Scenario(serialize=1.)).run(plan)
        self.assertAlmostEqual(serial["wall_ns"]/t, 1+p["vm"]["serialized"])
        self.assertGreater(serial["wall_ns"], t)
        no_transfer = Context(self.i9, {"stage": p}, Scenario(transfer=0.)).run(plan)
        self.assertAlmostEqual(no_transfer["wall_ns"], 2000/self.i9["ghz"][0])

    def test_traced_omissions_remove_proxies_and_sole_sources(self):
        a, b = example(), example()
        b["skl"]["chain"]["interval"] *= 3
        trace = {"rows": [dict(corpus="cal5-prose", route="w3", profiles={"m3_p1": a, "find3": a}),
                          dict(corpus="cal5-index", route="w3", profiles={"m3_p1": b})]}
        center = prices(trace, self.vm, self.i9, complete=False)
        folds = transfer_omissions(trace, self.vm, self.i9, center)
        for removed, remaining in (("cal5-index", "cal5-prose"), ("cal5-prose", "cal5-index")):
            for stage in ("m3_p1", "f6_p1"):
                self.assertEqual(folds[removed][stage]["inputs"], [remaining])
                self.assertEqual(folds[removed][stage]["i9"], folds[removed]["m3_p1"]["i9"])
        for stage in ("find3", "dynamic3"):
            missing = folds["cal5-prose"][stage]
            self.assertTrue(missing["missing_after_omission"])
            self.assertEqual(missing["inputs"], [])
            self.assertEqual(missing["i9"], missing["vm"])
        self.assertNotEqual(folds["cal5-prose"]["m3_p1"]["i9"], folds["cal5-index"]["m3_p1"]["i9"])
        self.assertEqual(center["m3_p1"]["inputs"], ["cal5-index", "cal5-prose"])

    def test_trace_guards(self):
        item = dict(corpus="cal5-prose", route="w3", profiles={"m3_p1": example()})
        trace = {"rows": [item]}
        prices(trace, self.vm, self.i9, complete=False)
        with self.assertRaises(ValueError):
            prices(trace, self.vm, self.i9)
        for bad in ("test5-events", "wd-256", "source-small"):
            with self.assertRaises(ValueError):
                prices({"rows": [dict(item, corpus=bad)]}, self.vm, self.i9, complete=False)
        bad = copy.deepcopy(item)
        bad["profiles"]["m3_p1"]["zen"]["instructions"] -= 1
        for sample in ([item, item], [bad]):
            with self.assertRaises(ValueError):
                prices({"rows": sample}, self.vm, self.i9, complete=False)


if __name__ == "__main__":
    unittest.main()

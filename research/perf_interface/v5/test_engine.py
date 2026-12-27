"""Small graphs with known solutions, independent of the decoder and wall labels."""
from __future__ import annotations

import math
import unittest

from .engine import ANY, CALLER, WORKER, REPLAY, START, WRITE, Context, Phase, Plan, Scenario, Work, extents, share
from .faults import probability
from .machine import HUGE_PAGE, machines, probes
from .transfer import none_profile, siblings


def rigid(label, t):
    return Work(label, other_ns=t)


class ResourceTests(unittest.TestCase):
    def test_extents(self):
        self.assertEqual(list(extents(HUGE_PAGE//2, 2*HUGE_PAGE)), [(0, .25), (1, .5), (2, .25)])
        self.assertEqual(list(extents(HUGE_PAGE, HUGE_PAGE)), [(1, 1.)])
        self.assertAlmostEqual(probability([0., 1.], [1., .25], .5), .625)
        self.assertEqual(probability([.01, 1.], [1., .05], 1.1), 0.)

    def test_distribution(self):
        def run(times, demand):
            t = times.copy()
            share(t, demand)
            self.assertLessEqual(sum(x/y for x, y in zip(demand, t)), 1.000001)
            return t
        self.assertEqual(run([50, 50], [10, 10]), [50, 50])
        self.assertEqual(run([1, 1, 1], [10, 10, 10]), [30, 30, 30])
        self.assertEqual(run([10, 1, 1], [0, 2, 3]), [10, 4, 6])
        self.assertEqual(run([8, 2], [4, 4]), [8, 8])

    def test_smt_bounds(self):
        solo = dict(issue=.2, dependency=.1, backend=.02, branch=.3, l2=.05, l3=.03, dram=0., smt=0.)
        for pressure in (0., .1, .5):
            paired = siblings(solo, {**solo, "issue": .4, "l2": pressure})
            self.assertGreaterEqual(sum(paired.values()), sum(solo.values()))
            self.assertGreaterEqual(sum(paired.values()), 2*solo["issue"])
            self.assertGreaterEqual(paired["l2"], pressure)
            self.assertAlmostEqual(paired["smt"], .2**2/sum(solo.values()))


class TimelineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.vm, cls.i9 = machines(probes())
        cls.book = {"basic": none_profile()}
        cls.fast = Context(cls.vm, cls.book, Scenario(launch=0, dispatch=0))
        cls.standard = Context(cls.vm, cls.book)

    def verify(self, plan, engine=None):
        c = engine or self.fast
        explained = c.run(plan, True)
        self.assertEqual(explained["wall_ns"], c.run(plan)["wall_ns"])
        for column in ("stages", "mechanism", "phase", "active_ns"):
            self.assertAlmostEqual(sum(explained[column].values()), explained["wall_ns"], places=5)
        return explained

    def test_chain_and_width(self):
        plan = Plan()
        p = plan.phase("fan", 2)
        a = p.add(rigid("root", 3), role=CALLER)
        b = p.add(rigid("short", 2), [a], WORKER)
        c = p.add(rigid("long", 7), [a], WORKER)
        p.add(rigid("sum", 1), [b, c])
        r = self.verify(plan)
        self.assertEqual(r["wall_ns"], 11)
        self.assertEqual(r["totals"]["busy_ns"], 13)
        self.assertEqual(r["stages"]["long"], 7)
        self.assertNotIn("short", r["stages"])
        self.assertEqual(r["active_ns"][2], 2)
        p.spawn = 1
        self.assertEqual(self.verify(plan)["wall_ns"], 13)

    def test_phase_bounds_take_max_before_barrier_sum(self):
        ghz = self.vm["ghz"][0]
        def hot(n):
            return Work("unit").add("basic", n*ghz)
        plan = Plan()
        p = plan.phase("caller_limited", 2)
        p.add(hot(4), role=CALLER)
        p.add(hot(5), role=CALLER)
        p.add(hot(3), role=WORKER)
        q = plan.phase("dependency_limited", 2)
        root = q.add(hot(3))
        q.add(hot(6), [root])
        r = plan.phase("worker_limited", 1)
        r.add(hot(5), role=WORKER)
        r.add(hot(3), role=WORKER)
        result = self.verify(plan)
        cost = result["totals"]
        self.assertAlmostEqual(cost["slot_floor_ns"], 4+3+4)
        self.assertAlmostEqual(cost["affinity_increment_ns"], 5+0+4)
        self.assertAlmostEqual(cost["precedence_increment_ns"], 0+6+0)
        self.assertAlmostEqual(cost["dag_hot_ns"], 5+9+5)
        self.assertAlmostEqual(cost["phase_bound_ns"], 9+9+8)
        self.assertAlmostEqual(cost["phase_bound_ns"], result["wall_ns"])

    def test_join_overlap(self):
        plan = Plan()
        p = plan.phase("pair", 2)
        p.add(rigid("a", 200_000), role=WORKER)
        p.add(rigid("b", 500), role=WORKER)
        c = self.standard
        self.assertAlmostEqual(self.verify(plan, c)["wall_ns"], c.first+200_000+c.join)
        p.add(rigid("c", 300_000), role=CALLER)
        self.assertAlmostEqual(self.verify(plan, c)["wall_ns"], 2*c.issue+300_000+c.join)

    def test_capacity_and_order(self):
        def bound(cap):
            plan = Plan()
            p = plan.phase("ring", 2, cap, "one")
            writes = []
            for i in range(3):
                a = p.add(rigid("start", 7), role=WORKER, pool=START)
                b = p.add(rigid("replay", 3), [a], WORKER, order=1, pool=REPLAY)
                writes.append(p.add(rigid("emit", 1), [b, *writes[-1:]], CALLER, pool=WRITE))
            return self.verify(plan)["wall_ns"]
        self.assertEqual(bound(1), 31)
        self.assertEqual(bound(2), 21)
        self.assertEqual(bound(3), 21)
        plan = Plan()
        plan.phase("bad", 1, 1).add(rigid("leak", 1), pool=START)
        with self.assertRaises(ValueError):
            self.fast.run(plan)

    def test_cpu_and_pages(self):
        plan = Plan(output=4096)
        plan.serial(Work("one", aux=1, small=1, release=8).add("basic", 3000))
        vm = self.vm
        expected = 8+(3000+2*vm["small_cycles"][0])/vm["ghz"][0]
        r = self.verify(plan)
        self.assertAlmostEqual(r["wall_ns"], expected)
        self.assertAlmostEqual(r["mechanism"]["first_touch_aux"], r["mechanism"]["first_touch_4k"])
        self.assertEqual(r["release_ns"], 4096*vm["small_drop"])

    def test_active_frequency(self):
        plan = Plan()
        p = plan.phase("change", 3)
        for n in (1, 1, 1, 2):
            p.add(Work("active").add("basic", n*100000))
        r = self.verify(plan, Context(self.i9, self.book, Scenario(launch=0)))
        self.assertAlmostEqual(r["wall_ns"], 100000/4.992+100000/5.294)
        self.assertAlmostEqual(r["totals"]["dag_hot_ns"], 200000/5.294)
        self.assertAlmostEqual(r["totals"]["solo_hot_ns"], 500000/5.294)

    def test_concurrent_first_touch(self):
        # Two disjoint writes in one mapping, with the second half accessed first.
        half = HUGE_PAGE//2
        plan = Plan(output=HUGE_PAGE, huge=True)
        p = plan.phase("writes", 1)
        p.add(Work("second", extent=(half, half), other_ns=300_000), role=WORKER)
        p.add(Work("first", extent=(0, half), huge=512, other_ns=500_000), role=CALLER)
        synthetic = dict(self.vm, collision=dict(window_over_increment=1., relative_cost=.75,
                                                gap_fraction=[0., 1.], probability=[1., 0.]))
        engine = Context(synthetic, self.book, Scenario(launch=0.))
        r = self.verify(plan, engine)
        self.assertEqual(r["totals"]["huge_collisions"], 1.)
        self.assertEqual(r["totals"]["huge_installed"], 1)
        self.assertGreater(r["mechanism"]["thp_collision"], 0.)
        free = Context(synthetic, self.book, Scenario(launch=0., collision=0.))
        cheaper = self.verify(plan, free)
        self.assertGreater(r["wall_ns"], cheaper["wall_ns"])
        self.assertEqual(cheaper["totals"]["huge_collisions"], 0)
        p.items[1].after = (0,)
        p.items[0].children.append(1)
        ordered = self.verify(plan, engine)
        self.assertEqual(ordered["totals"]["huge_collisions"], 0)
        self.assertAlmostEqual(ordered["wall_ns"], 800_000 + 512*self.vm["huge_cycles"][0]/self.vm["ghz"][0])

    def test_cross_page_duration(self):
        plan = Plan(output=HUGE_PAGE+1, huge=True)
        plan.serial(Work("both", extent=(0, HUGE_PAGE+1), huge=1024, other_ns=1e6))
        r = self.verify(plan)
        self.assertEqual(r["totals"]["huge_installed"], 2)
        self.assertEqual(r["totals"]["huge_collisions"], 0)
        self.assertAlmostEqual(r["wall_ns"], 1e6 + 1024*self.vm["huge_cycles"][0]/self.vm["ghz"][0])
        plan.huge = False
        with self.assertRaises(ValueError):
            self.fast.run(plan)

    def test_shared_bandwidth_and_mlp(self):
        m = self.vm
        plan = Plan()
        p = plan.phase("saturate", 3)
        for _ in range(4):
            p.add(Work("read", read=1e7))
        r = self.verify(plan)
        self.assertAlmostEqual(r["wall_ns"], 4e7/m["read"][-1])
        for item in p.items:
            item.work.random = 1e7
        r = self.verify(plan)
        self.assertAlmostEqual(r["wall_ns"], 1e7/m["random_gbs"][0])
        self.assertTrue(math.isclose(r["mechanism"]["capacity"], r["wall_ns"], rel_tol=1e-9))

    def test_reject(self):
        with self.assertRaises(ValueError):
            Phase("bad").add(Work("bad"), [0], ANY)
        with self.assertRaises(ValueError):
            Phase("bad").add(Work("bad"), role=WORKER)


if __name__ == "__main__":
    unittest.main()

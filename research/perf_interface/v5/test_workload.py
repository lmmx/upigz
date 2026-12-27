"""Source-level scheduling invariants. These tests require no validation times."""
from __future__ import annotations

import unittest

from .design import BCE, CALL, DIRECT, HT, HUGE, M0, M1, M3, SPLIT, STREAM, W5, W6, Cell, local, physical
from .engine import CALLER, WORKER, Context, START, REPLAY, WRITE, WASTE
from .geometry import features
from .inputs import manifest
from .machine import HUGE_PAGE, PAGE, machines, probes
from .services import CAL, fit
from .stages import RINGS, ROLL, W, pages, token_bytes
from .transfer import PROXY, UNTRACED, none_profile
from .workload import build


class BuilderTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.observations = features()
        cls.m = manifest()
        cls.book = fit(CAL)["cycles"]
        labels = set(cls.book) | set(PROXY) | set(UNTRACED) | {"ht5_tail", "ht6_tail", "ht6_replay"}
        cls.ctx = Context(machines(probes())[1], {k: none_profile() for k in labels})

    def make(self, arm, t=4, cb=1024, boundary=STREAM, name="wd-64"):
        cell = Cell(name, arm, t, cb, boundary)
        o = self.observations[cell.geometry(self.m[name]["gz_bytes"])]
        return build(cell, o, self.book, self.ctx)

    def test_conservation(self):
        for backing in (PAGE, HUGE_PAGE):
            for pieces in ((1, 4095, 1024, 4 << 20), (HUGE_PAGE, 1), (4033, 128, 12)):
                total = sum(pages(sum(pieces[:i]), n, backing) for i, n in enumerate(pieces))
                self.assertEqual(total, pages(0, sum(pieces), backing))
        for arm in (M0, M1, M3, W6, HT):
            for boundary in (STREAM, CALL, HUGE):
                p = self.make(arm, boundary=boundary)
                r = self.ctx.run(p, True)
                if boundary == STREAM:
                    self.assertEqual(r["totals"]["small_output_pages"]+r["totals"]["huge_output_4k"], 0)
                    self.assertEqual(r["release_ns"], 0)
                else:
                    out = self.m["wd-64"]["raw_bytes"]
                    self.assertEqual(p.output, out)
                    unit = PAGE if boundary == CALL else HUGE_PAGE
                    key = "small_output_pages" if boundary == CALL else "huge_output_4k"
                    self.assertEqual(r["totals"][key], pages(0, out, unit))
                    self.assertGreater(r["release_ns"], 0)
                    self.assertGreater(r["totals"]["aux_pages"], 0)

    def test_pipeline(self):
        for d in (W6, HT, M3):
            plan = self.make(d)
            p = plan.phases[-1]
            n = plan.metadata["surviving"]
            self.assertEqual((p.cap, p.spawn), (6, 4 if d == M3 else 3))
            for k in (START, REPLAY, WRITE):
                self.assertEqual(sum(q.pool == k for q in p.items), n-int(d == W6))
            writes = [j for j, q in enumerate(p.items) if q.pool == WRITE]
            self.assertTrue(all(p.items[j].role == CALLER for j in writes))
            for a, b in zip(writes, writes[1:]):
                self.assertIn(a, p.items[b].after)
            self.assertEqual(p.signal, "one" if d == W6 else "all")
            if d == W6:
                self.assertEqual(p.name, "epoch")
                self.assertIn("first_chunk", [x.work.label for x in p.items])
                self.assertEqual(sum(x.spawn for x in plan.phases), 3)
            if d == M3:
                self.assertTrue(all(x.role == WORKER for x in p.items if x.pool != WRITE))
        self.assertGreater(RINGS["ht5"], RINGS["ht6"])

    def test_barrier_shapes(self):
        for d in (M0, M1, M3):
            f = self.make(d, boundary=CALL)
            self.assertEqual([p.name for p in f.phases if p.spawn], ["chunk_search", "pass1", "replay"])
            self.assertEqual(sum(x.spawn for x in f.phases), 12)
        for d in (M0, M1):
            s = self.make(d, t=4, cb=256, name="wd-256")
            n = s.metadata["surviving"]
            k = (n+5)//6
            self.assertEqual(sum(x.name == "pass1" for x in s.phases), k if d == M0 else 1)
            self.assertEqual(sum(x.name == "replay" for x in s.phases), k)
        self.assertFalse(any(x.spawn for x in self.make(M0, 1).phases))
        self.assertEqual(sum(x.spawn for x in self.make(M3, 1).phases), 1)

    def test_split_first_write_and_reuse(self):
        for d in (W6, W5, SPLIT):
            p = self.make(d, t=2, boundary=CALL)
            self.assertEqual(p.route, SPLIT)
            first = p.phases[0].items[0].work
            self.assertEqual((first.label, first.cold, first.write), ("split_zero", p.output, p.output))
            self.assertEqual(first.small, pages(0, p.output, PAGE))
            self.assertEqual(first.hot[0][0], "refill")
            self.assertFalse(any(x.work.small for phase in p.phases[1:] for x in phase.items))
            self.assertEqual(self.ctx.run(p, True)["totals"]["small_output_pages"], first.small)
        # A single rolling buffer and a single low-thread ring are retained.
        plan = self.make(SPLIT, t=2, name="wd-256")
        o = self.observations["wd-256", "split", 8*1024*1024]
        self.assertGreater(len(o["splits"]), 1)
        expected = o["gz"]+ROLL+192*1024
        for side in (1, 2):
            tokens = [c["ht5"] for c in o["chunks"][side::3]]
            expected += max(token_bytes(t)+t["raw"]+t.get("tail_alloc", 0)+3*W for t in tokens)
        self.assertEqual(plan.metadata["live_bytes"], expected)
        self.assertFalse(any(x.work.small for phase in plan.phases for x in phase.items))

    def test_selection(self):
        for arm in (W5, W6):
            self.assertEqual(self.make(arm, t=2).route, SPLIT)
            self.assertEqual(self.make(arm, t=1).route, DIRECT)
        self.assertEqual(self.make(W5, boundary=CALL).route, M3)
        self.assertEqual(self.make(W5).route, HT)
        self.assertEqual(len(self.make(BCE, 1).phases), 2)
        self.assertEqual(len(self.make(DIRECT, 1).phases), 1)
        self.assertEqual(sum(x.spawn for x in self.make(SPLIT, t=2).phases), 1)
        self.assertEqual(sum(x.spawn for x in self.make(SPLIT, t=2, boundary=CALL).phases), 2)

    def test_rejected_parse(self):
        p = self.make(W6, cb=256, name="binary")
        self.assertEqual(p.metadata["rejected"], 1)
        wasted = [x for x in p.phases[-1].items if x.pool == WASTE]
        self.assertEqual(len(wasted), 1)
        self.assertGreater(sum(x for _, x in wasted[0].work.hot), 0)
        self.assertEqual(sum(x.pool == WRITE for x in p.phases[-1].items), p.metadata["surviving"]-1)

    def test_all_shapes(self):
        for c in sorted({c.call for grid in (local(), physical()) for c in grid.cells}):
            with self.subTest(cell=c.key):
                p = self.make(c.decoder, c.t, c.kib, c.boundary, c.corpus)
                self.assertEqual(p.output, 0 if c.stream else self.m[c.corpus]["raw_bytes"])
                self.assertTrue(all(ph.items for ph in p.phases))
                for ph in p.phases:
                    for job in ph.items:
                        for label, n in job.work.hot:
                            self.assertIn(label, self.ctx.prices)
                            self.assertGreater(n, 0.)


if __name__ == "__main__":
    unittest.main()

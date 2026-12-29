"""Tests of the repaired M3a's grid, path check and rule.

  python3 bench/physical_m3a/test_m3a.py

bench/physical and bench/physical_w5 have their own. These cover what m3a.py and the child add.
"""

import copy
import json
import os
import re
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [HERE, os.path.join(ROOT, "bench"), os.path.join(ROOT, "research", "w5_candidate", "scripts")]
sys.dont_write_bytecode = True
import m3a  # noqa: E402

import m3a_budget as budget  # noqa: E402
import test_physical as phys  # noqa: E402  (its synthetic runs, not its tests)
import w5_corpus  # noqa: E402

panels = m3a.panels
FULL = m3a.load(m3a.PLAN)
CHUNKS = ["chunk10 stream", "chunk20 stream"]
CHUNK, FRESH, STREAM = CHUNKS[0], "guard oneshot", "guard stream"


def result(ratio, **k):
    """A synthetic run in which the candidate takes `ratio(cell)` times the control's time."""
    plan = copy.deepcopy(FULL)
    plan["panels"] = [{**p, "batches": 2} for p in FULL["panels"]]
    ms = lambda p, a: 10.0 if a.startswith("ctrl") else 10.0 * ratio(p)  # noqa: E731
    return m3a.judge_all(plan, *phys.synthetic(plan, ms, k.pop("sd", 0.004), **k))


def verdicts(r):
    return {k: d["verdict"] for k, d in r["decisions"].items()}


def at(route, corpus, x, other=0.99, threads=None):
    """`x` in these cells, a quarter less time in every other Wikidata cell of `chunk`, else `other`."""

    def ratio(p):
        if p["route"].startswith(route) and p["corpus"] == corpus and threads in (None, p["threads"]):
            return x
        return 0.75 if p["route"].startswith("chunk") and p["corpus"].startswith("wd") else other

    return ratio


class Plan(unittest.TestCase):
    def test_the_grid_is_the_registered_one(self):
        self.assertEqual([{**p, "batches": 0} for p in FULL["panels"]], [budget.panel(c, 0) for c in budget.grid()])
        self.assertEqual(len({m3a.name(p) for p in FULL["panels"]}), len(FULL["panels"]))

    def test_the_corpora_are_w5s(self):
        with open(os.path.join(ROOT, "bench", "physical_w5", "plan.json")) as f:
            old = json.load(f)["corpora"]
        new = ("source-32", "binary-32")
        self.assertEqual({k: v for k, v in FULL["corpora"].items() if k not in new}, old)
        for k in new:
            c, (file, _, _, _, gz, raw_bytes, raw, _) = FULL["corpora"][k], w5_corpus.CORPORA[k]
            self.assertEqual((c["file"], c["gz_sha256"], c["raw_bytes"], c["raw_sha256"], c["primary"]), (file, gz, raw_bytes, raw, False))

    def test_every_corpus_is_used(self):
        self.assertEqual({p["corpus"] for p in FULL["panels"]}, set(FULL["corpora"]))

    def test_the_dry_plan_has_every_decision(self):
        plan = m3a.dry(FULL)
        self.assertEqual(panels.check(plan) + m3a.check(plan), [])
        self.assertEqual([(p["route"], p["mode"]) for p in plan["panels"]], [("chunk10", "stream"), ("chunk20", "stream"), ("guard", "oneshot"), ("guard", "stream")])

    def test_bad_cells_are_refused(self):
        good = budget.panel(("guard", "oneshot", "binary", 10), 4)
        self.assertEqual(m3a.check({"panels": [good]}), [])
        for change in ({"route": "x"}, {"route": "chunk10"}, {"ctrl": "m3a_repaired:10:256"}, {"cand": "m3a_repaired:10:1024"}, {"ctrl": "w3_m3a_lin_composed:4:256"}, {"threads": 4}, {"how": "madv_hugepage"}):
            self.assertTrue(m3a.check({"panels": [{**good, **change}]}), change)
        for route, cand in (("chunk10", "m3a_repaired:10:1024"), ("chunk20", "m3a_repaired:10:256")):
            self.assertTrue(m3a.check({"panels": [{**budget.panel((route, "stream", "wd-64", 10), 4), "cand": cand}]}))


class Rule(unittest.TestCase):
    def test_a_gain_on_wikidata_and_no_loss_passes(self):
        r = result(at("chunk", "heldout-docs", 1.0))
        self.assertEqual(verdicts(r), {**dict.fromkeys(CHUNKS, "PASS"), FRESH: "PASS", STREAM: "PASS"})
        self.assertIn("## chunk10 stream: PASS", m3a.markdown(r))
        self.assertNotIn("W5", m3a.markdown(r))

    def test_a_loss_elsewhere_leaves_wikidata_only(self):
        for corpus in ("heldout-docs", "binary-32", "source-32"):
            for ratio, want in ((1.03, "PASS"), (1.08, "PASS"), (1.2, "WIKIDATA ONLY")):
                self.assertEqual(verdicts(result(at("chunk", corpus, ratio)))[CHUNK], want, (corpus, ratio))

    def test_a_loss_on_wikidata_is_a_loss_at_that_thread_count_alone(self):
        for corpus in ("wd-256", "wd-64"):
            v = verdicts(result(at("chunk", corpus, 1.04, threads=10)))
            self.assertEqual([v[k] for k in CHUNKS], ["LOSS", "PASS"], corpus)

    def test_memory_is_named_beside_wikidata_only(self):
        self.assertIn("memory +50%", m3a.said({"verdict": "WIKIDATA ONLY", "memory": 1.5}))

    def test_no_gain_is_a_stop(self):
        self.assertEqual(verdicts(result(lambda p: 1.0))[CHUNK], "STOP")

    def test_the_guards(self):
        for corpus, ratio, want in (("wd-64", 1.01, "PASS"), ("wd-64", 1.06, "LOSS"), ("wd-256", 1.06, "LOSS"), ("binary", 1.03, "PASS"), ("binary", 1.07, "LOSS"), ("source", 1.07, "LOSS")):
            v = verdicts(result(at("guard", corpus, ratio)))
            self.assertEqual((v[CHUNK], v[FRESH]), ("PASS", want), (corpus, ratio))
        self.assertEqual(verdicts(result(at("guard", "wd-64", 1.06)))[STREAM], "LOSS")

    def test_a_guard_too_blurred_to_show_anything_is_no_pass(self):
        c = {"route": "guard", "primary": True, "corpus": "wd-64", "threads": 4, "ab": {"D": [1.01, 0.96, 1.06], "J": [1.01, 0.96, 1.06], "pooled": [1.01, 0.96, 1.06]}}
        self.assertEqual(m3a.versus([c], m3a.M3A)["verdict"], "STOP")

    def test_guard_endpoints_and_no_speed_credit(self):
        def cell(primary, interval, ordinary=None):
            return {
                "route": "guard",
                "primary": primary,
                "corpus": "wd-64" if primary else "binary",
                "threads": 10,
                "ab": {"D": ordinary or interval, "J": interval, "pooled": interval},
            }

        def guard(*cells):
            return m3a.versus(cells, m3a.M3A)["verdict"]

        within = cell(True, [1.02, 1.01, 1.03])
        uncertain = cell(True, [1.04, 1.03, 1.05])
        self.assertEqual(guard(within, cell(False, [1.05, 1.04, 1.06])), "PASS")
        self.assertEqual(guard(uncertain), "STOP")
        self.assertEqual(guard(within, cell(True, [1.04, 1.0301, 1.05])), "LOSS")
        self.assertEqual(guard(uncertain, cell(False, [1, 0.99, 1.01], [1.051, 1, 1.10])), "LOSS")
        v = verdicts(result(lambda p: 1.02 if p["route"] == "guard" else 1.0))
        self.assertEqual(v, {**dict.fromkeys(CHUNKS, "STOP"), FRESH: "PASS", STREAM: "PASS"})

    def test_a_noisy_decision_voids_itself_only(self):
        noisy = lambda p, a: 0.3 if (p["route"], p["mode"]) == ("guard", "oneshot") else 0.004  # noqa: E731
        self.assertEqual(verdicts(result(at("chunk", "heldout-docs", 1.0), sd=noisy)), {**dict.fromkeys(CHUNKS, "PASS"), FRESH: "INVALID", STREAM: "PASS"})


class Path(unittest.TestCase):
    def test_what_ran_is_checked(self):
        p = budget.panel(("chunk10", "stream", "wd-64", 10), 4)
        good = {"path": m3a.CANDIDATE, "chunks_kept": 9, "stretches": 1}
        for arm, rec, ok in (
            ("cand-D", good, True), ("same-J", {**good, "chunks_kept": 1}, False), ("cand-D", {**good, "stretches": 2}, False),
            ("cand-D", {"path": m3a.M3A}, False), ("ctrl-D", {"path": m3a.M3A}, True), ("ctrl-D", good, False),
        ):  # fmt: skip
            self.assertEqual(m3a.misrouted(p, arm, rec) is None, ok, (arm, rec))

    def test_w5s_runner_uses_these_rules(self):
        for f in ("check", "misrouted", "against", "versus", "decide", "hold", "said", "markdown"):
            self.assertIs(getattr(m3a.w5, f), getattr(m3a, f))
        self.assertIs(m3a.run.branches, m3a.branches)


class Child(unittest.TestCase):
    def test_it_times_and_hashes_as_the_first_child_does(self):
        text = []
        for d in ("physical", "physical_m3a"):
            with open(os.path.join(ROOT, "bench", d, "child", "src", "main.rs")) as f:
                text.append(f.read())
        for start, end in (("/// mibz2's output hash", "\n}\n\nenum Backing|\n}\n\nfn ms"), ("fn ms(t: Instant)", "\n}\n\nfn main|\n}\n\n/// Which decoder ran")):
            a, b = (re.search(re.escape(start) + ".*?(?=" + end + ")", t, re.DOTALL)[0] for t in text)
            self.assertEqual(a, b)


if __name__ == "__main__":
    unittest.main()

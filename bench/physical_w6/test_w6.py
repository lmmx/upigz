"""Tests of W6's grid, path check, rule and corpora.

  python3 bench/physical_w6/test_w6.py

bench/physical and bench/physical_w5 have their own. These cover what w6.py and the child add.
"""

import copy
import json
import os
import re
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [HERE, os.path.join(ROOT, "bench")]
sys.dont_write_bytecode = True
import w6  # noqa: E402

import test_physical as phys  # noqa: E402  (its synthetic runs, not its tests)
import w6_budget as budget  # noqa: E402
import w6_corpus  # noqa: E402

panels = w6.panels
FULL = w6.load(w6.PLAN)


def small(*routes):
    """Every cell of these decisions, in the fewest batches."""
    plan = copy.deepcopy(FULL)
    plan["panels"] = [{**p, "batches": 2} for p in FULL["panels"] if p["route"] in routes]
    return plan


def result(ratio, *routes, **k):
    """A synthetic run in which the candidate takes `ratio(cell)` times the control's time."""
    plan = small(*(routes or w6.MODE))
    ms = lambda p, a: 10.0 if a.startswith("ctrl") else 10.0 * ratio(p)  # noqa: E731
    return w6.judge_all(plan, *phys.synthetic(plan, ms, k.pop("sd", 0.004), **k))


def verdicts(r):
    return {k.split()[0]: d["verdict"] for k, d in r["decisions"].items()}


class Plan(unittest.TestCase):
    def test_the_grid_is_the_registered_one(self):
        self.assertEqual([{**p, "batches": 0} for p in FULL["panels"]], [budget.panel(c, 0) for c in budget.grid()])
        self.assertEqual(len({w6.name(p) for p in FULL["panels"]}), len(FULL["panels"]))
        self.assertEqual({p["route"] for p in FULL["panels"]}, set(w6.MODE))

    def test_both_decoders_get_the_same_chunk(self):
        for p in FULL["panels"]:
            self.assertEqual(w6.decoder(p["cand"])[2], w6.decoder(p["ctrl"])[2])

    def test_the_guard_leaves_out_no_file_without_a_reason(self):
        got = {(p["corpus"], p["threads"]) for p in FULL["panels"] if p["route"] == "guard"}
        every = {(c, t) for c in FULL["corpora"] if c not in budget.STORED for t in (4, 10, 20)}
        self.assertEqual(every - got, {("source", 4)})

    def test_the_older_pins_are_w5s_and_the_new_ones_the_makers(self):
        with open(os.path.join(ROOT, "bench", "physical_w5", "plan.json")) as f:
            old = json.load(f)["corpora"]
        self.assertEqual({k: v for k, v in FULL["corpora"].items() if k not in w6_corpus.CORPORA}, old)
        for k, pins in w6_corpus.CORPORA.items():
            c = FULL["corpora"][k]
            self.assertEqual((c["file"], c["gz_sha256"], c["raw_bytes"], c["raw_sha256"]), (pins[0], *pins[2:]))

    def test_the_dry_plan_has_every_decision(self):
        plan = w6.dry(FULL)
        self.assertEqual(panels.check(plan) + w6.check(plan), [])
        self.assertEqual([p["route"] for p in plan["panels"]], list(w6.MODE))

    def test_bad_cells_are_refused(self):
        good = budget.panel(("guard", "binary", 4, w6.M3A, 4, 256), 4)
        self.assertEqual(w6.check({"panels": [good]}), [])
        for change in ({"route": "x"}, {"route": "stream"}, {"ctrl": "w6_retained:4:256"}, {"cand": "w5_candidate:4:256"}, {"threads": 10}, {"how": "madv_hugepage"}):
            self.assertTrue(w6.check({"panels": [{**good, **change}]}), change)
        self.assertTrue(w6.check({"panels": [budget.panel(("guard", "binary", 2, w6.M3A, 2, 256), 4)]}))


class Rule(unittest.TestCase):
    def test_faster_everywhere_passes(self):
        r = result(lambda p: 0.8)
        self.assertTrue(r["outcome"].startswith("VALID: 4 of 4 decided"), r["outcome"])
        self.assertEqual(verdicts(r), {"stream": "PASS", "single": "PASS", "stored": "PASS", "guard": "PASS"})
        self.assertIn("## stream stream: PASS", w6.markdown(r))
        self.assertNotIn("W5", w6.markdown(r))

    def test_streaming_must_beat_both_w3_and_w5(self):
        for loser in (w6.M3A, budget.HIGH):
            self.assertEqual(verdicts(result(lambda p: 1.0 if p["ctrl"].startswith(loser) else 0.8, "stream")), {"stream": "STOP"})
            one = lambda p: 1.1 if p["ctrl"].startswith(loser) and (p["corpus"], p["threads"]) == ("wd-64", 10) else 0.8  # noqa: E731
            self.assertEqual(verdicts(result(one, "stream")), {"stream": "LOSS"})

    def test_streaming_must_also_win_in_the_chunks_that_suit_w3_best(self):
        for ctrl in (w6.M3A, budget.HIGH):
            at = lambda p: 1.002 if p["ctrl"].startswith(ctrl) and p["ctrl"].endswith(":256") and p["corpus"] != "binary" else 0.8  # noqa: E731
            r = result(at, "stream")
            self.assertEqual(verdicts(r), {"stream": "STOP"})
            got = {k: v["verdict"] for k, v in r["decisions"]["stream stream"]["against"].items()}
            self.assertEqual({k for k, v in got.items() if v != "PASS"}, {f"{ctrl} in 256 KiB chunks, api"})

    def test_one_thread_ahead_on_stored_files_is_said_and_costs_streaming_nothing(self):
        for ratio, want in ((1.0, "STOP"), (1.5, "LOSS")):
            r = result(lambda p: ratio if (p["route"], p["corpus"]) == ("single", "mixed-6") else 0.8, "stream", "single")
            self.assertEqual(verdicts(r), {"stream": "PASS", "single": want})

    def test_streaming_meets_w3_and_w5_in_the_same_cells(self):
        cells = lambda x: {(p["corpus"], p["threads"]) for p in FULL["panels"] if p["route"] == "stream" and p["ctrl"].startswith(x)}  # noqa: E731
        self.assertEqual(cells(w6.M3A) - cells(budget.HIGH), set())

    def test_stored_files_beside_a_faster_control_are_a_repair(self):
        one = lambda x: lambda p: x if p["ctrl"].startswith(budget.DIRECT) and p["corpus"] == "stored-6" else 0.8  # noqa: E731
        for ratio in (1.0, 2.0):
            self.assertEqual(verdicts(result(one(ratio), "stored", "guard")), {"stored": "REPAIR", "guard": "PASS"})

    def test_stored_files_must_beat_w3_in_every_cell(self):
        for ratio, want in ((1.0, "STOP"), (1.1, "LOSS")):
            r = result(lambda p: ratio if (p["ctrl"][:6], p["corpus"], p["threads"]) == ("w3_m3a", "mixed-6", 10) else 0.8, "stored", "guard")
            self.assertEqual(verdicts(r)["stored"], want)

    def test_the_guard(self):
        at = lambda corpus, x: lambda p: x if p["route"] == "guard" and p["corpus"] == corpus else 0.99  # noqa: E731
        for corpus, ratio, want in (("wd-64", 1.03, "LOSS"), ("wd-256", 1.03, "LOSS"), ("binary", 1.03, "PASS"), ("binary", 1.07, "LOSS"), ("source", 1.07, "LOSS")):
            v = verdicts(result(at(corpus, ratio), "stored", "guard"))
            self.assertEqual((v["guard"], v["stored"]), (want, "PASS" if want == "PASS" else "HELD"), (corpus, ratio))

    def test_the_guard_in_smaller_chunks_is_judged_apart(self):
        at = lambda x: lambda p: x if p["ctrl"].endswith(":16") else 0.99  # noqa: E731
        for ratio, want in ((0.99, "PASS"), (1.03, "PASS"), (1.07, "LOSS")):
            r = result(at(ratio), "guard")
            self.assertEqual(verdicts(r), {"guard": want})
            self.assertEqual(r["decisions"]["guard oneshot"]["against"][f"{w6.M3A} in 16 KiB chunks, api"]["verdict"], want)

    def test_a_guard_too_blurred_to_show_anything_is_no_pass(self):
        c = {"route": "guard", "primary": True, "corpus": "wd-64", "threads": 4, "ab": {"D": [1.01, 0.96, 1.06], "J": [1.01, 0.96, 1.06], "pooled": [1.01, 0.96, 1.06]}}
        self.assertEqual(w6.versus([c], w6.M3A)["verdict"], "STOP")

    def test_stored_without_its_guard_is_held(self):
        self.assertEqual(verdicts(result(lambda p: 0.5, "stored")), {"stored": "HELD"})
        noisy = lambda p, a: 0.3 if p["route"] == "guard" else 0.004  # noqa: E731
        self.assertEqual(verdicts(result(lambda p: 0.5, sd=noisy)), {"stream": "PASS", "single": "PASS", "stored": "HELD", "guard": "INVALID"})

    def test_a_void_run_has_no_passes_in_it(self):
        r = result(lambda p: 0.8, others=1.4)
        self.assertTrue(r["outcome"].startswith("INVALID (ENVIRONMENT)"), r["outcome"])
        self.assertEqual(set(verdicts(r).values()), {"INVALID"})

    def test_memory_is_named_beside_a_repair(self):
        plan = small("stored", "guard")
        slow = lambda p, a: 10.0 if a.startswith("ctrl") or p["corpus"] == "stored-6" and "direct" in p["ctrl"] else 8.0  # noqa: E731
        samples, batches = phys.synthetic(plan, slow, 0.004)
        for s in samples:
            s["rss_kb"] = 100_000 if s["arm"][:4] == "ctrl" else 150_000
        self.assertIn("stored oneshot REPAIR (peak memory +50%, to be weighed)", w6.judge_all(plan, samples, batches)["outcome"])


class Path(unittest.TestCase):
    def test_what_the_candidate_ran_is_checked(self):
        stream, fresh = (budget.panel((r, "binary", 4, w6.M3A, 4, 256), 4) for r in ("stream", "guard"))
        good = {"path": "HighThread", "chunks_kept": 9, "direct_c0": 1}
        for p, arm, rec, ok in (
            (stream, "cand-D", good, True),
            (stream, "same-J", {**good, "direct_c0": 0}, False),
            (fresh, "cand-D", {**good, "direct_c0": 0}, True),
            (fresh, "cand-J", {**good, "chunks_kept": 1}, False),
            (fresh, "cand-D", {**good, "path": "Direct1t"}, False),
            (fresh, "cand-D", {}, False),
            (stream, "ctrl-D", {"path": w6.M3A}, True),
            (stream, "ctrl-D", good, False),
        ):
            self.assertEqual(w6.misrouted(p, arm, rec) is None, ok, (arm, rec))

    def test_w5s_runner_uses_these_rules(self):
        for f in ("check", "misrouted", "against", "versus", "decide", "hold", "markdown"):
            self.assertIs(getattr(w6.w5, f), getattr(w6, f))
        self.assertIs(w6.run.Runner, w6.w5.Runner)
        self.assertIs(w6.run.branches, w6.branches)


class Child(unittest.TestCase):
    def test_it_times_and_hashes_as_the_first_child_does(self):
        text = []
        for d in ("physical", "physical_w6"):
            with open(os.path.join(ROOT, "bench", d, "child", "src", "main.rs")) as f:
                text.append(f.read())
        for start, end in (("/// mibz2's output hash", "\n}\n\nenum Backing|\n}\n\nfn ms"), ("fn ms(t: Instant)", "\n}\n\nfn main|\n}\n\n/// What the dispatcher")):
            a, b = (re.search(re.escape(start) + ".*?(?=" + end + ")", t, re.DOTALL)[0] for t in text)
            self.assertEqual(a, b)


if __name__ == "__main__":
    unittest.main()

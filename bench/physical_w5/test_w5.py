"""Tests of W5's grid, runner and rule on bench/physical's machinery.

  python3 bench/physical_w5/test_w5.py

bench/physical has its own tests. These cover what w5.py and the timed process add or change.
"""

import copy
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import w5  # noqa: E402

import budget  # noqa: E402
import test_physical as phys  # noqa: E402  (its synthetic runs, not its tests)

panels, score = w5.panels, w5.score
FULL = w5.load(w5.PLAN)
W3 = "w3_m3a_lin_composed"


def cell(route, mode, corpus, threads, ctrl, batches=4):
    how = "calloc_4k" if mode == "oneshot" else "2/3"
    return {"route": route, "mode": mode, "how": how, "corpus": corpus, "threads": threads, "cand": f"w5_candidate:{threads}:1024", "ctrl": ctrl, "batches": batches}


def small():
    """Two routes: `split` in both modes against both of its controls, and `high`."""
    plan = copy.deepcopy(FULL)
    plan["panels"] = [cell("split", m, c, 2, x) for m in ("oneshot", "stream") for c in ("wd-256", "binary") for x in (f"{W3}:2:{w5.CHUNK[c]}", "w5_direct_1t:1:1024")]
    plan["panels"] += [cell("high", "stream", c, 10, f"{W3}:10:{w5.CHUNK[c]}") for c in ("wd-256", "binary")]
    return plan


def result(ms, plan=None, sd=0.01, **k):
    plan = plan or small()
    return w5.judge_all(plan, *phys.synthetic(plan, ms, sd, **k))


def speed(ratio):
    """Milliseconds for (panel, arm), the candidate at `ratio(panel)` times the control."""
    return lambda p, a: 10.0 if a.startswith("ctrl") else 10.0 * ratio(p)


class Plan(unittest.TestCase):
    def test_the_grid_is_the_registered_one(self):
        want = [(r, m, c, t, f"w5_candidate:{t}:{k}", x) for r, m, c, t, k, x in budget.grid()]
        got = [(p["route"], p["mode"], p["corpus"], p["threads"], p["cand"], p["ctrl"]) for p in FULL["panels"]]
        self.assertEqual(got, want)
        self.assertEqual(len({w5.name(p) for p in FULL["panels"]}), len(got))
        self.assertEqual({(p["route"], p["mode"]) for p in FULL["panels"]}, {(r, m) for r in w5.ROUTES for m in ("oneshot", "stream")} - {("high", "oneshot")})

    def test_a_cell_and_its_control_are_asked_for_the_same_chunk(self):
        """Except where W5 decodes on one thread, which has no chunks."""
        for p in FULL["panels"]:
            chunk = [w5.decoder(p[k])[2] for k in ("cand", "ctrl")]
            if p["route"] == "high" or W3 in p["ctrl"] and p["route"] == "split":
                self.assertEqual(*chunk, w5.name(p))

    def test_the_older_pins_are_unchanged(self):
        with open(os.path.join(ROOT, "bench", "physical", "plan.json")) as f:
            old = json.load(f)["corpora"]
        for k, c in old.items():
            self.assertEqual({**c, "chunk_kib": 0}, FULL["corpora"][k])

    def test_the_new_corpus_is_w5s_own_pin(self):
        with open(os.path.join(ROOT, "research", "w5_candidate", "scripts", "w5_corpus.py")) as f:
            text = f.read()
        c = FULL["corpora"]["heldout-docs"]
        self.assertIn(c["gz_sha256"], text)
        self.assertIn(f'{c["raw_bytes"]}, "{c["raw_sha256"]}"', text)

    def test_the_dry_plan_has_every_route_and_mode(self):
        plan = w5.dry(FULL)
        self.assertEqual(panels.check(plan) + w5.check(plan), [])
        self.assertEqual(len(plan["panels"]), 7)

    def test_bad_cells_are_refused(self):
        good = cell("direct", "oneshot", "binary", 1, "w3_fast_bce_direct:1:1024")
        self.assertEqual(w5.check({"panels": [good]}), [])
        for change in ({"route": "x"}, {"ctrl": "w5_candidate:1:1024"}, {"cand": "w5_highthread:1:1024"}, {"threads": 2}, {"how": "madv_hugepage"}, {"route": "high"}):
            self.assertTrue(w5.check({"panels": [{**good, **change}]}), change)


class Rule(unittest.TestCase):
    def test_faster_everywhere_passes(self):
        r = result(speed(lambda p: 0.8))
        self.assertTrue(r["outcome"].startswith("VALID: 3 of 3 decided"), r["outcome"])
        self.assertEqual({k: d["verdict"] for k, d in r["decisions"].items()}, {"split oneshot": "PASS", "split stream": "PASS", "high stream": "PASS"})
        self.assertIn("## split stream: PASS", w5.markdown(r))

    def test_a_route_must_beat_every_control(self):
        r = result(speed(lambda p: 1.1 if p["ctrl"].startswith("w5_direct") and p["mode"] == "stream" else 0.8))
        d = r["decisions"]
        self.assertEqual((d["split stream"]["verdict"], d["split oneshot"]["verdict"], d["high stream"]["verdict"]), ("STOP", "PASS", "PASS"))

    def test_no_difference_stops(self):
        self.assertEqual({d["verdict"] for d in result(speed(lambda p: 1.0))["decisions"].values()}, {"STOP"})

    def test_a_gain_at_two_threads_counts(self):
        r = result(speed(lambda p: 0.9 if p["corpus"] == "wd-256" else 1.03))
        self.assertEqual(r["decisions"]["split stream"]["verdict"], "PASS")
        self.assertTrue(r["decisions"]["split stream"]["against"][f"{W3}, api"]["accepted_losses"])

    def test_a_large_secondary_loss_is_a_loss(self):
        r = result(speed(lambda p: 0.95 if p["corpus"] == "wd-256" else 1.12))
        self.assertEqual({d["verdict"] for d in r["decisions"].values()}, {"LOSS"})

    def test_m1_need_not_be_beaten_but_must_not_win(self):
        plan = small()
        plan["panels"].append(cell("high", "stream", "wd-64", 10, "w3_m1_lin_composed:10:1024"))
        for ratio, want in ((1.0, "PASS"), (1.05, "LOSS")):
            r = result(speed(lambda p: ratio if "m1" in p["ctrl"] else 0.8), plan)
            self.assertEqual(r["decisions"]["high stream"]["verdict"], want)

    def test_other_chunks_are_a_control_of_their_own(self):
        """W5 must gain on M3a's faster setting too: a gain in 1 MiB chunks doesn't cover it."""
        plan = small()
        plan["panels"].append({**cell("high", "stream", "wd-64", 10, f"{W3}:10:256"), "cand": "w5_candidate:10:256"})
        for ratio, want in ((0.9, "PASS"), (1.0, "STOP"), (1.05, "STOP")):
            r = result(speed(lambda p: ratio if p["ctrl"].endswith(":10:256") else 0.8), plan)
            d = r["decisions"]["high stream"]
            self.assertEqual((d["verdict"], len(d["against"])), (want, 2))
            self.assertIn(f"against {W3} in 256 KiB chunks: {want}".replace("chunks:", "chunks, api:"), w5.markdown(r))

    def test_a_run_with_unchecked_output_names_no_pass(self):
        plan = small()
        samples, batches = phys.synthetic(plan, speed(lambda p: 0.8), 0.01)
        with tempfile.TemporaryDirectory() as d:
            for file, rows in (("samples.jsonl", samples), ("batches.jsonl", batches), ("exactness.jsonl", [])):
                with open(os.path.join(d, file), "w") as f:
                    f.writelines(json.dumps(x) + "\n" for x in rows)
            with open(os.path.join(d, "plan.json"), "w") as f:
                json.dump(plan, f)
            r = w5.judge(d, plan)
        self.assertTrue(r["outcome"].startswith("INVALID (MACHINERY)"), r["outcome"])
        self.assertNotIn("PASS", r["outcome"])

    def test_the_bypass_must_win_every_cell(self):
        plan = small()
        plan["panels"] = [cell("bypass", "stream", "source", t, f"{W3}:{t}:64") for t in (10, 20)]
        for at20, want in ((0.8, "PASS"), (1.0, "STOP"), (1.05, "LOSS")):
            r = result(speed(lambda p: 0.8 if p["threads"] == 10 else at20), plan)
            self.assertEqual(r["decisions"]["bypass stream"]["verdict"], want)

    def test_a_failed_a_a_voids_its_own_decision_only(self):
        noisy = lambda p, a: 0.3 if p["route"] == "high" else 0.01  # noqa: E731
        r = result(speed(lambda p: 0.8), sd=noisy)
        self.assertTrue(r["outcome"].startswith("VALID: 2 of 3"), r["outcome"])
        self.assertEqual((r["decisions"]["high stream"]["verdict"], r["decisions"]["split stream"]["verdict"]), ("INVALID", "PASS"))
        self.assertIn("nothing is decided", w5.markdown(r))

    def test_a_biased_program_voids_the_run(self):
        r = result(lambda p, a: 11.0 if a.startswith("same") and p["route"] == "high" else 10.0)
        self.assertTrue(r["outcome"].startswith("INVALID (BIAS)"), r["outcome"])

    def test_no_cell_passing_is_invalid(self):
        self.assertTrue(result(speed(lambda p: 0.8), sd=0.3, seed=2)["outcome"].startswith("INVALID (A/A)"))

    def test_other_work_voids_the_run(self):
        self.assertTrue(result(speed(lambda p: 0.8), others=1.4)["outcome"].startswith("INVALID (ENVIRONMENT)"))

    def test_a_void_run_has_no_passes_in_it(self):
        for r in (result(speed(lambda p: 0.8), others=1.4), result(lambda p, a: 11.0 if a.startswith("same") and p["route"] == "high" else 10.0)):
            self.assertEqual({d["verdict"] for d in r["decisions"].values()}, {"INVALID"})
            self.assertNotIn(": PASS\n", w5.markdown(r))

    def test_memory_is_named_beside_a_pass(self):
        plan = small()
        samples, batches = phys.synthetic(plan, speed(lambda p: 0.8), 0.01)
        for s in samples:
            if s["panel"].startswith("high") and s["arm"][:4] != "ctrl":
                s["rss_kb"] = 150_000
        r = w5.judge_all(plan, samples, batches)
        self.assertIn("high stream PASS (peak memory +50%, to be weighed)", r["outcome"])
        self.assertIn("split stream PASS;", r["outcome"])

    def test_two_routes_are_held_unless_direct_passes(self):
        plan = small()
        plan["panels"] += [cell("direct", "stream", "wd-256", 1, "w3_fast_bce_direct:1:1024"), cell("bypass", "stream", "source", 10, f"{W3}:10:64")]
        for ratio, want in ((0.8, "PASS"), (1.0, "HELD"), (1.1, "HELD")):
            d = result(speed(lambda p: ratio if p["route"] == "direct" else 0.8), plan)["decisions"]
            self.assertEqual([d[k]["verdict"] for k in ("split stream", "bypass stream", "high stream", "split oneshot")], [want, want, "PASS", "PASS"])

    def test_every_control_group_of_the_plan(self):
        groups = {(p["route"], w5.against(p)) for p in FULL["panels"] if p["mode"] == "stream"}
        quarter = {("high", f"{W3} in 256 KiB chunks"), ("bypass", f"{W3} in 16 KiB chunks")}
        first = {("direct", "w3_fast_bce_direct"), ("split", W3), ("split", "w5_direct_1t"), ("high", W3), ("high", "w3_m1_lin_composed"), ("bypass", W3)}
        self.assertEqual(groups, first | quarter)

    def test_a_broken_grid_is_not_scored(self):
        plan = small()
        samples, batches = phys.synthetic(plan, 10.0)
        self.assertTrue(w5.judge_all(plan, samples[:-1], batches)["outcome"].startswith("INVALID (MACHINERY)"))

    def test_an_unsteady_candidate_is_not_blamed_on_the_clock(self):
        """#30's third review: a few slow control processes made a clock of W5's own unsteadiness."""
        plan = small()
        for share, want in ((0.2, "DECODER"), (0.03, None)):
            samples, batches = phys.synthetic(plan, 10.0, 0.01)
            n = 0
            for s in samples:
                n += 1
                if n % 100 < 100 * (share if s["arm"][:4] != "ctrl" else 0.03):
                    s["api_ms"], s["cpu_ms"] = [3 * v for v in s["api_ms"]], [3 * v for v in s["cpu_ms"]]
            kinds = {c["why"]["kind"] for c in w5.judge_all(plan, samples, batches)["cells"] if not c["aa_pass"]}
            if want:
                self.assertIn(want, kinds)
                self.assertNotIn("CLOCK", kinds)
            else:
                self.assertIn("CLOCK", kinds)


class Routing(unittest.TestCase):
    def test_what_the_dispatcher_chose_is_checked(self):
        split = cell("split", "stream", "binary", 2, f"{W3}:2:256")
        for arm, rec, ok in (
            ("cand-D", {"path": "SplitDirect2t", "split_hits": 1}, True),
            ("same-J", {"path": "SplitDirect2t", "split_hits": 0}, False),
            ("cand-D", {"path": "Direct1t"}, False),
            ("cand-D", {}, False),
            ("ctrl-D", {"path": W3}, True),
            ("ctrl-D", {"path": "SplitDirect2t", "split_hits": 1}, False),
        ):
            self.assertEqual(w5.misrouted(split, arm, rec) is None, ok, (arm, rec))
        high = cell("high", "stream", "binary", 4, f"{W3}:4:256")
        for kept in (0, 1, 2):
            self.assertEqual(w5.misrouted(high, "cand-D", {"path": "HighThread", "chunks_kept": kept}) is None, kept == 2)

    def test_every_arm_has_arguments_of_one_length(self):
        seen = []

        class Popen:
            def __init__(self, cmd, **_):
                seen.append(cmd)
                raise InterruptedError

        r = object.__new__(w5.Runner)
        r.plan, r.exe = FULL, {a: "/bin/" + a for a in panels.ARMS}
        r.a = type("A", (), {"corpora": "/c"})
        r.left = lambda: 9.0
        real, w5.run.subprocess.Popen = subprocess.Popen, Popen
        try:
            for p in FULL["panels"]:
                for arm in panels.ARMS:
                    with self.assertRaises(InterruptedError):
                        r.child(p, arm)
        finally:
            w5.run.subprocess.Popen = real
        for i in range(0, len(seen), 6):
            self.assertEqual(len({tuple(map(len, c)) for c in seen[i : i + 6]}), 1)


class Child(unittest.TestCase):
    def test_it_times_and_hashes_as_the_first_child_does(self):
        text = []
        for d in ("physical", "physical_w5"):
            with open(os.path.join(ROOT, "bench", d, "child", "src", "main.rs")) as f:
                text.append(f.read())
        for start, end in (("/// mibz2's output hash", "\n}\n\nenum Backing|\n}\n\nfn ms"), ("fn ms(t: Instant)", "\n}\n\nfn main|\n}\n\n/// What the dispatcher")):
            a, b = (re.search(re.escape(start) + ".*?(?=" + end + ")", t, re.DOTALL)[0] for t in text)
            self.assertEqual(a, b)

    def test_the_new_crate_is_the_reviewed_one(self):
        """The W5 crate is the closure's with its two distance checks fixed, byte for byte as reviewed."""
        tree = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD:research/w5_candidate"], capture_output=True, text=True)
        if tree.returncode:
            self.skipTest("not a git checkout")
        self.assertEqual(tree.stdout.strip(), "2489e911ca014cb21ed9cf23f42ccc74ce19f220")


if __name__ == "__main__":
    unittest.main()

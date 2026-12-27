"""Tests of the physical benchmark's plan, runner and scorer, on synthetic data and stand-ins.

  python3 bench/physical/test_physical.py

The scorer's cases are whole grids: valid ones with a known answer, and ones broken in the ways
mibz2's and upigz's own runs have been. The runner's cases use a stand-in for the timed process.
"""

import argparse
import copy
import hashlib
import json
import math
import os
import random
import subprocess
import sys
import tempfile
import textwrap
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(1, os.path.dirname(HERE))
sys.dont_write_bytecode = True
import panels  # noqa: E402
import power  # noqa: E402
import qual_corpus  # noqa: E402
import run  # noqa: E402
import score  # noqa: E402

VENDORED = "1ae4a4443ae4ab8eec59407f727f9fc3121613516419854d1b957cdbac07547d"
FULL = panels.load(os.path.join(HERE, "plan.json"))


def small(**changes):
    """The registered plan cut to one Wikidata and one source cell of each mode."""
    plan = copy.deepcopy(FULL)
    plan["panels"] = [
        {"mode": m, "how": h, "corpus": c, "threads": 4, "batches": 4}
        for m, h in (("oneshot", "calloc_4k"), ("stream", "4/6"))
        for c in ("wd-256", "source")
    ]
    plan.update(changes)
    return plan


MACHINE = {
    "host": "h", "kernel": "k", "machine": "x86_64", "cpus": [0, 1], "driver": "intel_pstate",
    "governor": "powersave", "epp": "performance", "turbo": True, "quota": "unlimited", "thp": "madvise",
    "executables": {a: "build " + a[-1] for a in panels.ARMS},
}  # fmt: skip


def synthetic(plan, ms, sd=0.02, seed=1, others=0.0, rss=100_000):
    """(samples, batches) of a complete run. `ms` and `sd` take (panel, arm) or are numbers."""
    rng = random.Random(seed)
    of = lambda x, p, a: x(p, a) if callable(x) else x  # noqa: E731
    samples, batches = [], []
    for p, index in panels.schedule(plan):
        c = plan["corpora"][p["corpus"]]
        warm, timed = map(int, p["how"].split("/")) if p["mode"] == "stream" else (0, 1)
        for r, f, t, arm, pos in panels.cells(plan, p, index):
            usual = of(ms, p, arm)
            v = usual * math.exp(rng.gauss(0, of(sd, p, arm)))
            samples.append({
                "panel": panels.name(p), "batch": index, "round": r, "file": f, "threads": t, "arm": arm,
                "position": pos, "termination": "success", "hash": c["hash"], "out_bytes": c["raw_bytes"],
                "api_ms": [v] * timed, "cpu_ms": [4 * usual] * timed, "warm_ms": [v] * warm, "drop_ms": 0.1, "wall": 1 + v * 20 / 1000,
                "cpu": 1.0, "others_s": others * (1 + v * 20 / 1000), "rss_kb": rss,
            })  # fmt: skip
        mach = {**MACHINE, "files": {c["file"]: c["gz_sha256"]}}
        batches.append({
            "panel": panels.name(p), "index": index, "machine": mach, "effort_seconds": 60.0,
            "package_c": 60.0, "core_throttles": 0,
        })  # fmt: skip
    return samples, batches


def speed(cand, ctrl=10.0):
    return lambda _, a: ctrl if a.startswith("ctrl") else cand


class Plan(unittest.TestCase):
    def test_the_vendored_file_is_mibz2s(self):
        self.assertEqual(run.digest(os.path.join(HERE, "mibz2", "coop_measure.py")), VENDORED)

    def test_the_pins_are_the_corpora(self):
        for k, c in FULL["corpora"].items():
            pins = qual_corpus.CORPORA[k]
            self.assertEqual((c["file"], c["gz_sha256"], c["raw_bytes"], c["raw_sha256"]), (pins[0], *pins[2:]))

    def test_the_grid_is_whole(self):
        got = {(p["mode"], p["how"] if p["mode"] == "oneshot" else "", p["corpus"], p["threads"]) for p in FULL["panels"]}
        modes = [("oneshot", "calloc_4k"), ("oneshot", "madv_hugepage"), ("stream", "")]
        want = {(*m, c, t) for m in modes for c in FULL["corpora"] for t in (1, 4, 10, 20)}
        self.assertEqual(got, want)
        self.assertEqual(len(FULL["panels"]), 48)

    def test_every_arm_takes_every_place_once_a_cycle(self):
        p = FULL["panels"][0]
        cells = panels.cells(FULL, p, 1)
        for start in range(0, len(cells), panels.CYCLE**2):
            cycle = cells[start : start + panels.CYCLE**2]
            self.assertEqual(len({(c[3], c[4]) for c in cycle}), panels.CYCLE**2)

    def test_the_schedule_has_every_batch_once_and_spreads_them(self):
        order = [(panels.name(p), i) for p, i in panels.schedule(FULL)]
        self.assertEqual(len(order), len(set(order)))
        self.assertEqual(len(order), sum(p["batches"] for p in FULL["panels"]))
        for p in FULL["panels"]:
            at = [k for k, x in enumerate(order) if x[0] == panels.name(p)]
            self.assertLess(at[0], len(order) / p["batches"] + 48)
            self.assertGreater(at[-1], len(order) * (1 - 1 / p["batches"]) - 48)

    def test_the_dry_plan_is_sound(self):
        plan = panels.dry(FULL)
        self.assertEqual((panels.check(plan), len(plan["panels"])), ([], 6))

    def test_bad_plans_are_refused(self):
        self.assertTrue(panels.check(small(rounds_per_batch=18)))
        twice = small()
        twice["panels"].append(twice["panels"][0])
        self.assertTrue(panels.check(twice))
        one = small()
        one["panels"][0]["batches"] = 1
        self.assertTrue(panels.check(one))


class Valid(unittest.TestCase):
    def result(self, *a, plan=None, **k):
        plan = plan or small()
        return score.score(plan, *synthetic(plan, *a, **k))

    def test_a_faster_candidate_passes(self):
        r = self.result(speed(8.0))
        self.assertTrue(r["outcome"].startswith("VALID"), r["outcome"])
        self.assertEqual({v["verdict"] for v in r["verdicts_if_valid"].values()}, {"PASS"})
        self.assertAlmostEqual(r["cells"][0]["ab"]["pooled"][0], 0.8, delta=0.02)

    def test_no_difference_stops(self):
        r = self.result(speed(10.0))
        self.assertTrue(r["outcome"].startswith("VALID"), r["outcome"])
        self.assertEqual({v["verdict"] for v in r["verdicts_if_valid"].values()}, {"STOP"})

    def test_a_primary_loss_beside_a_gain_is_a_loss(self):
        plan = small()
        plan["panels"].append({"mode": "stream", "how": "2/3", "corpus": "wd-256", "threads": 1, "batches": 4})
        r = self.result(lambda p, a: 10 if a[:4] == "ctrl" else 12 if p["threads"] == 1 else 8, plan=plan)
        v = r["verdicts_if_valid"]
        self.assertEqual((v["stream api"]["verdict"], v["oneshot calloc_4k api"]["verdict"]), ("LOSS", "PASS"))

    def test_secondary_losses_follow_the_policy(self):
        for gain, loss, want in ((0.90, 1.03, "PASS"), (0.90, 1.08, "LOSS"), (0.80, 1.08, "PASS"), (0.70, 1.13, "LOSS")):
            r = self.result(lambda p, a: 10 if a[:4] == "ctrl" else 10 * (gain if p["corpus"] == "wd-256" else loss), sd=0.005)
            self.assertEqual(r["verdicts_if_valid"]["stream api"]["verdict"], want, (gain, loss))

    def test_a_gain_in_one_layout_only_is_no_gain(self):
        r = self.result(lambda _, a: {"cand-D": 8.0, "same-D": 8.0, "cand-J": 10.2, "same-J": 10.2}.get(a, 10.0))
        self.assertTrue(r["outcome"].startswith("VALID"))
        self.assertEqual({v["verdict"] for v in r["verdicts_if_valid"].values()}, {"STOP"})
        c = r["cells"][0]
        self.assertGreater(c["layout"]["cand"][1], 1.1)

    def test_the_release_is_scored_apart_from_the_call(self):
        plan = small()
        samples, batches = synthetic(plan, speed(9.0), sd=0.005)
        for s in samples:
            if s["arm"][:4] != "ctrl" and s["panel"].startswith("oneshot"):
                s["drop_ms"] = 3.0
        v = score.score(plan, samples, batches)["verdicts_if_valid"]
        self.assertEqual((v["oneshot calloc_4k api"]["verdict"], v["oneshot calloc_4k drop_inc"]["verdict"]), ("PASS", "STOP"))

    def test_the_whole_registered_grid(self):
        r = self.result(speed(8.0), plan=FULL)
        self.assertTrue(r["outcome"].startswith("VALID"), r["outcome"])
        self.assertEqual((len(r["cells"]), len(r["verdicts_if_valid"])), (80, 5))
        self.assertIn("| corpus |", score.markdown(r))

    def test_memory_growth_and_a_slow_tail_are_reported_and_decide_nothing(self):
        plan = small()
        samples, batches = synthetic(plan, speed(5.0), sd=0.005)
        rng = random.Random(3)
        for s in samples:
            if s["arm"][:4] != "ctrl":
                s["rss_kb"] = 120_000
                if rng.random() < 0.08:
                    s["api_ms"] = [v * 1.2 for v in s["api_ms"]]
        r = score.score(plan, samples, batches)
        self.assertTrue(r["outcome"].startswith("VALID"), r["outcome"])
        self.assertEqual({v["verdict"] for v in r["verdicts_if_valid"].values()}, {"PASS"})
        self.assertEqual((len(r["memory_over_1.10"]), len(r["variable"])), (4, 4))


class Refused(unittest.TestCase):
    def setUp(self):
        self.plan = small()
        self.samples, self.batches = synthetic(self.plan, speed(8.0))

    def refused(self, says):
        r = score.score(self.plan, self.samples, self.batches)
        self.assertTrue(r["outcome"].startswith("INVALID (MACHINERY)"), r["outcome"])
        self.assertIn(says, r["outcome"])
        self.assertEqual(r["cells"], [])

    def test_a_missing_sample(self):
        del self.samples[7]
        self.refused("")

    def test_a_repeated_sample(self):
        self.samples.insert(7, self.samples[7])
        self.refused("")

    def test_two_samples_out_of_order(self):
        s = self.samples
        s[7], s[8] = s[8], s[7]
        self.refused("")

    def test_relabelled_arms(self):
        a, b = self.samples[7], self.samples[8]
        a["arm"], b["arm"] = b["arm"], a["arm"]
        self.refused("")

    def test_an_unknown_arm(self):
        self.samples[7]["arm"] = "fast-D"
        self.refused("")

    def test_a_missing_batch(self):
        gone = self.batches.pop()
        self.samples = [s for s in self.samples if (s["panel"], s["batch"]) != (gone["panel"], gone["index"])]
        self.refused("missing")

    def test_a_batch_twice(self):
        self.batches.append(self.batches[0])
        self.refused("twice")

    def test_a_foreign_batch(self):
        self.batches.append({**self.batches[0], "index": 99})
        self.refused("foreign")

    def test_a_wrong_hash(self):
        self.samples[7]["hash"] = "0" * 16
        self.refused("hashes differ")

    def test_one_wrong_hash_everywhere(self):
        for s in self.samples:
            s["hash"] = "0" * 16
        self.refused("wrong output")

    def test_a_short_output(self):
        self.samples[7]["out_bytes"] -= 1
        self.refused("wrong output")

    def test_impossible_times(self):
        good = self.samples[7]["api_ms"]
        for bad in (float("nan"), float("inf"), 0, -1.0, None, True, "8"):
            self.samples[7]["api_ms"] = [bad] * len(good)
            with self.subTest(bad):
                self.refused("times")

    def test_missing_cpu_time(self):
        self.samples[7]["cpu_ms"] = []
        self.refused("CPU times")

    def test_a_missing_timed_call(self):
        s = next(s for s in self.samples if s["panel"].startswith("stream"))
        s["api_ms"].pop()
        self.refused("times")

    def test_spans_longer_than_the_process(self):
        self.samples[7]["wall"] = 0.001
        self.refused("longer than the process")

    def test_a_load_that_is_no_number(self):
        for bad in (None, "0", float("nan")):
            self.samples[7]["others_s"] = bad
            with self.subTest(bad):
                self.refused("load")

    def test_a_missing_field(self):
        del self.samples[7]["others_s"]
        self.refused("others_s")

    def test_a_changed_machine(self):
        for k, v in (("governor", "performance"), ("turbo", False), ("quota", "50000 100000"), ("host", "g"), ("cpus", [0])):
            was = self.batches[3]["machine"]
            self.batches[3]["machine"] = {**was, k: v}
            with self.subTest(k):
                self.refused(k)
            self.batches[3]["machine"] = was

    def test_a_changed_executable(self):
        m = self.batches[3]["machine"]
        self.batches[3]["machine"] = {**m, "executables": {**m["executables"], "cand-D": "y"}}
        self.refused("executables")

    def test_arms_that_are_not_copies_of_one_build(self):
        for arms, digest in ((["same-D"], "other"), (["cand-J", "same-J", "ctrl-J"], "build D")):
            samples, batches = synthetic(self.plan, speed(8.0))
            for b in batches:
                b["machine"] = {**b["machine"], "executables": {**b["machine"]["executables"], **dict.fromkeys(arms, digest)}}
            self.batches = batches
            with self.subTest(arms):
                self.refused("copies of one executable")

    def test_a_changed_corpus(self):
        m = self.batches[3]["machine"]
        self.batches[3]["machine"] = {**m, "files": dict.fromkeys(m["files"], "y")}
        self.refused("")

    def test_no_machine_record(self):
        for b in self.batches:
            b["machine"] = {**b["machine"], "governor": None}
        self.refused("machine record")

    def test_a_run_directory(self):
        """An unfinished run, one not checked for exactness and one of another plan aren't VALID."""
        c = self.plan["corpora"]
        exact = [
            {"panel": panels.name(p), "arm": a, "sha256": c[p["corpus"]]["raw_sha256"], "hash": c[p["corpus"]]["hash"]}
            for p in self.plan["panels"]
            for a in panels.ARMS
        ]
        with tempfile.TemporaryDirectory() as d:

            def write(name, rows):
                with open(os.path.join(d, name), "w") as f:
                    f.writelines(json.dumps(r) + "\n" for r in rows)

            def outcome(registered=self.plan):
                return score.judge(d, registered)["outcome"]

            write("samples.jsonl", self.samples)
            write("batches.jsonl", self.batches)
            write("plan.json", [self.plan])
            write("exactness.jsonl", exact)
            self.assertTrue(outcome().startswith("INVALID (MACHINERY): the run did not finish"))
            write("complete.txt", [])
            self.assertTrue(outcome().startswith("VALID"), outcome())
            self.assertTrue(outcome(FULL).startswith("NOT EVIDENCE"))
            write("exactness.jsonl", exact[1:])
            self.assertTrue(outcome().startswith("INVALID (MACHINERY): the exactness check has 23"))
            write("exactness.jsonl", [{**exact[0], "sha256": "0"}, *exact[1:]])
            self.assertTrue(outcome().startswith("INVALID (MACHINERY): 1 arms failed"))


class Unfit(unittest.TestCase):
    """Complete grids that must not give a verdict, and the reason given."""

    def kinds(self, ms, sd, **k):
        plan = small()
        r = score.score(plan, *synthetic(plan, ms, sd, **k))
        self.assertTrue(r["outcome"].startswith("INVALID (A/A)"), r["outcome"])
        return r

    def test_a_biased_arm(self):
        r = self.kinds(lambda _, a: {"same-D": 8.6, "same-J": 8.6}.get(a, 8.0 if a[:4] == "cand" else 10.0), 0.01)
        self.assertEqual(set(r["aa_failures"]), {"BIAS"})

    def test_one_biased_cell_of_the_grid_is_enough(self):
        def ms(p, a):
            return 8.8 if a == "same-J" and p["corpus"] == "source" and p["mode"] == "stream" else 8.0

        r = self.kinds(ms, 0.01)
        self.assertEqual(sum(map(len, r["aa_failures"].values())), 1)

    def test_an_unsteady_candidate(self):
        r = self.kinds(speed(8.0), lambda _, a: 0.02 if a[:4] == "ctrl" else 0.35)
        self.assertIn("DECODER", r["aa_failures"])
        self.assertNotIn("PRECISION", r["aa_failures"])

    def test_too_few_repetitions(self):
        r = self.kinds(speed(8.0), 0.3)
        self.assertIn("PRECISION", r["aa_failures"])
        self.assertNotIn("DECODER", r["aa_failures"])
        bad = next(c for c in r["cells"] if not c["aa_pass"])
        self.assertGreater(bad["why"]["rounds_needed"], bad["why"]["rounds"])

    def classes(self, sd, seeds):
        """The classes of every A/A failure of grids with no bias in them, over many seeds."""
        plan, got = small(), {"BIAS": 0, "DECODER": 0, "PRECISION": 0}
        for seed in range(seeds):
            r = score.score(plan, *synthetic(plan, speed(8.0), sd, seed=seed))
            for k, v in r["aa_failures"].items():
                got[k] += len(v)
        return got

    def test_noise_is_seldom_called_bias(self):
        for noise in (0.10, 0.2):
            got = self.classes(noise, 60)
            self.assertGreater(got["PRECISION"], 60)
            self.assertLessEqual(got["BIAS"], 6, got)
            self.assertEqual(got["DECODER"], 0)

    def test_an_unsteady_candidate_is_seldom_called_bias(self):
        got = self.classes(lambda _, a: 0.03 if a[:4] == "ctrl" else 0.15, 60)
        self.assertGreater(got["DECODER"], 60)
        self.assertLessEqual(got["BIAS"], 6, got)
        self.assertEqual(got["PRECISION"], 0)

    def test_a_fallen_clock_is_neither_arms_fault(self):
        """The overnight run's failure: for a while every arm takes several times as long."""
        plan = small()
        samples, batches = synthetic(plan, speed(8.0), sd=0.01)
        rng, low = random.Random(4), {}
        for s in samples:
            if s["panel"].endswith("source-4") and low.setdefault((s["panel"], s["batch"], s["round"], s["position"] // 2), rng.random() < 0.15):
                s["api_ms"], s["cpu_ms"] = [3 * v for v in s["api_ms"]], [3 * v for v in s["cpu_ms"]]
        r = score.score(plan, samples, batches)
        self.assertEqual(set(r["aa_failures"]), {"CLOCK"}, r["outcome"])
        self.assertEqual(len(r["low_clock"]), 2)

    def test_idle_batches_do_not_hide_a_busy_one(self):
        plan = small()
        samples, batches = synthetic(plan, speed(8.0))
        for s in samples:
            s["others_s"] = (1.9 if s["batch"] < 3 else -6) * s["wall"]
        r = score.score(plan, samples, batches)
        self.assertTrue(r["outcome"].startswith("INVALID (ENVIRONMENT)"), r["outcome"])

    def test_other_work_on_the_machine(self):
        plan = small()
        r = score.score(plan, *synthetic(plan, speed(8.0), others=1.4))
        self.assertTrue(r["outcome"].startswith("INVALID (ENVIRONMENT)"), r["outcome"])
        samples, batches = synthetic(plan, speed(8.0))
        for s in samples:
            if s["batch"] == 0:
                s["others_s"] = 3 * s["wall"]
        r = score.score(plan, samples, batches)
        self.assertTrue(r["outcome"].startswith("INVALID (ENVIRONMENT)"), r["outcome"])


class Budget(unittest.TestCase):
    def test_the_check_keeps_only_the_cells_it_is_told_to(self):
        """A start's own spreads replace the plan's: wild ones must fail it, unless kept."""
        rows = ["round,track,corpus,threads,arm,alloc_mode,metric,ms"]
        with tempfile.TemporaryDirectory() as d:

            def write(name, wild):
                rng = random.Random(name)
                out = list(rows)
                for p in FULL["panels"]:
                    back = "stream_bounded" if p["mode"] == "stream" else p["how"]
                    track = "stream" if p["mode"] == "stream" else "fresh"
                    far = rng.choice((1, 3)) if wild and (p["corpus"], p["threads"]) == ("source", 4) else 1
                    for arm in (*power.M3A, power.CTRL):
                        out += [f"{r},{track},{p['corpus']},{p['threads']},{arm},{back},call_ms,{far * rng.gauss(10, 0.1)}" for r in range(6)]
                with open(os.path.join(d, name), "w") as f:
                    f.write("\n".join(out) + "\n")

            os.makedirs(os.path.join(d, "screen"))
            write("screen/track_b_stream.csv", False)
            with open(os.path.join(d, "screen", "track_a_fresh.csv"), "w") as f:
                f.write(rows[0] + "\n")
            for e in range(8):
                write(f"e{e:02}.csv", True)
            for keep, says in ([], "must be sized again"), (["--keep", "source/4"], "stands"):
                out = subprocess.run([sys.executable, os.path.join(HERE, "power.py"), os.path.join(d, "screen"), "--check", d, "--runs", "50", *keep], capture_output=True, text=True, check=True).stdout
                self.assertIn(says, out)
                self.assertIn("8 starts read", out)


class Statistics(unittest.TestCase):
    def test_students_t(self):
        for df, level, want in ((1, 0.05, 12.7062), (11, 0.05, 2.20099), (40, 0.05, 2.02108), (111, 0.05, 1.98157), (10, 0.001, 4.58689), (30, 0.001, 3.64596)):
            self.assertAlmostEqual(score.t_at(df, level), want, delta=1e-4)

    def test_an_interval_is_over_whole_cycles(self):
        with self.assertRaises(ValueError):
            score.interval([0.0] * 13)
        with self.assertRaises(ValueError):
            score.interval([0.0] * 6)
        # a pattern that repeats each cycle is not noise
        mid, lo, hi = score.interval([0.1, -0.1, 0.2, -0.2, 0.3, -0.3] * 4)
        self.assertAlmostEqual(mid, 1)
        self.assertAlmostEqual(lo, hi)

    def test_the_interval_covers(self):
        rng, hit = random.Random(5), 0
        for _ in range(2000):
            _, lo, hi = score.interval([rng.gauss(0, 0.1) for _ in range(72)])
            hit += lo <= 1 <= hi
        self.assertAlmostEqual(hit / 2000, 0.95, delta=0.02)

    def test_the_budget_grows_with_the_spread(self):
        n = [power.rounds_for(sd, 0.02 / 96, 24) for sd in (0.03, 0.05, 0.08, 0.15)]
        self.assertEqual(n, sorted(set(n)))
        grid = [(0.08, n[2])] * 48
        self.assertGreater(power.simulate(grid, 200, 0), 0.9)
        self.assertLess(power.simulate([(0.16, n[2])] * 48, 200, 0), 0.1)


CHILD = """\
    #!/usr/bin/env python3
    import json, os, sys
    mode, arm, how = sys.argv[1:4]
    raw = int(sys.argv[7])
    w, n = map(int, how.split("/")) if mode == "stream" else (0, 1)
    what = open(os.path.join(os.path.dirname(sys.argv[6]), "fault")).read()
    if what == "crash" and arm == "same":
        sys.exit("it broke")
    r = dict(rss_kb=9, read_ms=1, warm_ms=[0.01] * w, api_ms=[0.01] * n, cpu_ms=[0.01] * n, minflt=[1] * n, nivcsw=[0] * n)
    r.update(drop_ms=0.01, hash="bad" if what == "hash" else "HASH", out_bytes=raw)
    if os.environ.get("PHYSICAL_SHA256"):
        r["sha256"] = "bad" if what == "sha" else "SHA"
    print(json.dumps(r))
"""


class Run(unittest.TestCase):
    """The runner, with a stand-in for the timed process."""

    def go(self, d, fault="", seconds=300.0, gate=lambda _: 0.0):
        os.makedirs(os.path.join(d, "bin"))
        os.makedirs(os.path.join(d, "out", "bin"))
        for x in panels.LAYOUTS:
            path = os.path.join(d, "bin", x)
            with open(path, "w") as f:
                f.write(textwrap.dedent(CHILD) + f"# {x}\n")
            os.chmod(path, 0o755)
        with open(os.path.join(d, "fault"), "w") as f:
            f.write(fault)
        with open(os.path.join(d, "x.gz"), "wb") as f:
            f.write(b"corpus")
        c = {"file": "x.gz", "gz_sha256": hashlib.sha256(b"corpus").hexdigest(), "raw_sha256": "SHA", "raw_bytes": 9, "hash": "HASH", "chunk_kib": 64, "primary": True}  # fmt: skip
        plan = small(corpora={"x": c}, rounds_per_batch=12, prespin_ms=1)
        plan["panels"] = [{"mode": m, "how": h, "corpus": "x", "threads": 4, "batches": 2} for m, h in (("oneshot", "calloc_4k"), ("stream", "1/2"))]
        self.assertEqual(panels.check(plan), [])
        a = argparse.Namespace(out=os.path.join(d, "out"), bin=os.path.join(d, "bin"), corpora=d, seconds=seconds)
        r = run.Runner(a, plan)
        r.settle = lambda: None
        r.gate = lambda: gate(r)
        try:
            r.run()
        finally:
            for f in (r.samples, r.batches, r.spinner):
                f.close()
        return plan, a.out

    def test_a_whole_run_is_the_registered_grid(self):
        with tempfile.TemporaryDirectory() as d:
            plan, out = self.go(d)
            got = [score.lines(os.path.join(out, x + ".jsonl")) for x in ("samples", "batches")]
            self.assertEqual(len(got[0]), 2 * 2 * 12 * 6)
            grid = score.grid(plan, *got)
            self.assertEqual({len(v) for arms in grid.values() for v in arms.values()}, {24})
            self.assertTrue(os.path.exists(os.path.join(out, "complete.txt")))

    def test_every_batch_runs_new_copies(self):
        seen = []
        with tempfile.TemporaryDirectory() as d:
            self.go(d, gate=lambda r: seen.append([os.stat(r.exe[a]).st_ctime_ns for a in panels.ARMS]) or 0.0)
        self.assertEqual(len({tuple(x) for x in seen}), 4)

    def test_a_busy_machine_is_the_environments_fault(self):
        with tempfile.TemporaryDirectory() as d:

            def gate(r):
                r.plan["wait_seconds"] = -1
                old, run.MAX_BUSY, run.SAMPLE_S = (run.MAX_BUSY, run.SAMPLE_S), -1, 0.01
                try:
                    return run.Runner.gate(r)
                finally:
                    run.MAX_BUSY, run.SAMPLE_S = old

            with self.assertRaises(run.Busy):
                self.go(d, gate=gate)

    def test_a_fault_ends_the_run_and_is_kept(self):
        for fault, says in (("crash", "NOT EXACT"), ("hash", "NOT EXACT"), ("sha", "NOT EXACT")):
            with self.subTest(fault), tempfile.TemporaryDirectory() as d:
                with self.assertRaisesRegex(RuntimeError, says):
                    self.go(d, fault)
                self.assertFalse(os.path.exists(os.path.join(d, "out", "complete.txt")))
                self.assertGreater(os.path.getsize(os.path.join(d, "out", "exactness.jsonl")), 0)

    def test_the_time_budget_ends_the_run(self):
        with tempfile.TemporaryDirectory() as d, self.assertRaisesRegex(RuntimeError, "budget"):
            self.go(d, seconds=1.0)

    def test_cpu_lists(self):
        self.assertEqual(run.cpu_list("0-3,8,10-11"), [0, 1, 2, 3, 8, 10, 11])


if __name__ == "__main__":
    unittest.main()

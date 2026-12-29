"""Tests of the pay-once fresh-output physical qualification adapter.

  python3 bench/physical_pay_once/test_pay_once.py

Covers plan parity with `research/fresh_output_pay_once/qualification/plan_frozen.json`, unique
route-aware cell IDs, corpus SHA-256 pins, dry-plan coverage, bad-cell refusal, routing and spill
gates, separate `api`/`drop_inc` decision rules, and verbatim Hash/timing/rusage parity with
`bench/physical/child/src/main.rs`.
"""

import copy
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [HERE, os.path.join(ROOT, "bench"), os.path.join(ROOT, "bench", "physical")]
sys.dont_write_bytecode = True
import pay_once  # noqa: E402
import pay_once_corpus  # noqa: E402
import qual_corpus  # noqa: E402
import rehearse  # noqa: E402
import test_physical as phys  # noqa: E402

panels = pay_once.panels
FULL = pay_once.load(pay_once.PLAN)
FROZEN_PLAN_PATH = os.path.join(
    ROOT, "research", "fresh_output_pay_once", "qualification", "plan_frozen.json"
)


def small(*routes):
    plan = copy.deepcopy(FULL)
    plan["panels"] = [{**p, "batches": 2} for p in FULL["panels"] if p["route"] in routes]
    return plan


def result(ratio, *routes, **k):
    plan = small(*(routes or pay_once.ROUTES))
    ms = lambda p, a: 10.0 if a.startswith("ctrl") else 10.0 * ratio(p)  # noqa: E731
    return pay_once.w5.judge_all(plan, *phys.synthetic(plan, ms, k.pop("sd", 0.01), **k))


def verdicts(r):
    return {k.split()[0]: d["verdict"] for k, d in r["decisions"].items()}


class Plan(unittest.TestCase):
    def test_exact_22_cell_parity_with_plan_frozen(self):
        with open(FROZEN_PLAN_PATH) as f:
            frozen = json.load(f)
        for key in (
            "seed",
            "budget_seconds",
            "wait_seconds",
            "prespin_ms",
            "rounds_per_batch",
            "question",
        ):
            self.assertEqual(FULL[key], frozen[key])
        self.assertEqual(FULL["corpora"].keys(), frozen["corpora"].keys())
        for key, c in FULL["corpora"].items():
            for field in ("file", "raw_bytes", "gz_sha256", "raw_sha256", "primary"):
                self.assertEqual(c[field], frozen["corpora"][key][field])
            self.assertEqual(
                pay_once.CHUNK.get(key, 1024), frozen["corpora"][key]["default_chunk_kib"]
            )
        self.assertEqual(len(FULL["panels"]), 22)
        self.assertEqual(len(frozen["panels"]), 22)
        self.assertEqual(sum(p["batches"] for p in FULL["panels"]), 167)
        self.assertEqual(sum(p["batches"] * FULL["rounds_per_batch"] for p in FULL["panels"]), 4008)
        self.assertEqual(
            sum(p["batches"] * FULL["rounds_per_batch"] * panels.CYCLE for p in FULL["panels"]),
            24048,
        )
        keys = ("route", "mode", "how", "corpus", "threads", "cand", "ctrl", "batches")
        got = [{k: p[k] for k in keys} for p in FULL["panels"]]
        want = [{k: p[k] for k in keys} for p in frozen["panels"]]
        self.assertEqual(got, want)

    def test_unique_route_aware_cell_ids(self):
        ids = [pay_once.name(p) for p in FULL["panels"]]
        self.assertEqual(len(set(ids)), len(FULL["panels"]))
        # Dual controls on wd-64 at t=2, 10, 20 must remain distinct
        self.assertEqual(
            sum(
                1 for p in FULL["panels"] if p["corpus"] == "wd-64" and p["threads"] in (2, 10, 20)
            ),
            6,
        )
        self.assertEqual(panels.check(FULL) + pay_once.check(FULL), [])

    def test_corpus_pins_match_builders_and_w5(self):
        with open(os.path.join(ROOT, "bench", "physical_w5", "plan.json")) as f:
            w5_plan = json.load(f)
        for k in ("wd-256", "wd-64", "binary", "source", "heldout-docs"):
            c = FULL["corpora"][k]
            w = w5_plan["corpora"][k]
            for field in ("file", "gz_sha256", "raw_sha256", "raw_bytes", "hash"):
                self.assertEqual(c[field], w[field], (k, field))
        for k, pins in qual_corpus.CORPORA.items():
            c = FULL["corpora"][k]
            self.assertEqual(
                (c["file"], c["gz_sha256"], c["raw_bytes"], c["raw_sha256"]), (pins[0], *pins[2:])
            )
        for k, pins in pay_once_corpus.CORPORA.items():
            c = FULL["corpora"][k]
            self.assertEqual(
                (c["file"], c["gz_sha256"], c["raw_bytes"], c["raw_sha256"]), (pins[0], *pins[2:])
            )
            self.assertRegex(c["hash"], r"^[0-9a-f]{16}$")

    def test_dry_plan_covers_all_three_decisions(self):
        plan = pay_once.dry(FULL)
        self.assertEqual(panels.check(plan) + pay_once.check(plan), [])
        self.assertEqual([p["route"] for p in plan["panels"]], list(pay_once.ROUTES))
        self.assertEqual(len(plan["panels"]), 3)

    def test_bad_cells_refused(self):
        good = copy.deepcopy(FULL["panels"][0])
        self.assertEqual(pay_once.check(FULL), [])
        self.assertTrue(pay_once.check({"panels": [good]}))
        for patch in (
            {"route": "stream"},
            {"mode": "stream"},
            {"how": "madv_hugepage"},
            {"cand": "w5_candidate:4:1024"},
            {"cand": "pay_once_fresh:10:1024"},
            {"ctrl": "pay_once_fresh:4:1024"},
            {"ctrl": "unknown_arm:4:1024"},
            {"ctrl": "w5_direct_1t:1:1024"},
            {"ctrl": "w3_m3a_lin_composed:4:256"},
            {"cand": "pay_once_fresh:4:256"},
            {"batches": 5},
            {"threads": 2},  # fresh_ht requires >= 4
        ):
            plan = copy.deepcopy(FULL)
            plan["panels"][0].update(patch)
            self.assertTrue(pay_once.check(plan), patch)
        # Duplicate route-aware ID refused
        self.assertTrue(pay_once.check({"panels": [good, copy.deepcopy(good)]}))


class RoutingAndSpill(unittest.TestCase):
    def _panel(self, route, corpus, threads, ctrl):
        for p in FULL["panels"]:
            if (
                p["route"] == route
                and p["corpus"] == corpus
                and p["threads"] == threads
                and p["ctrl"].startswith(ctrl)
            ):
                return p
        raise AssertionError((route, corpus, threads, ctrl))

    def test_single_scope_and_spill_gate(self):
        p = self._panel("fresh_ht", "wd-64", 10, pay_once.M3A)
        ok = {
            "eff_cb": 262144,
            "path": "single_scope_pay_once",
            "members": 1,
            "chunks_kept": 39,
            "spills": 0,
        }
        self.assertIsNone(pay_once.misrouted(p, "cand-D", ok))
        self.assertIsNone(pay_once.misrouted(p, "same-J", ok))
        for patch in ({"members": 2}, {"members": None}, {"spills": False}, {"chunks_kept": 2.5}):
            self.assertIsNotNone(pay_once.misrouted(p, "same-J", {**ok, **patch}))
        self.assertIsNotNone(pay_once.misrouted(p, "cand-D", {**ok, "spills": 1}))
        self.assertIsNotNone(
            pay_once.misrouted(p, "cand-D", {k: v for k, v in ok.items() if k != "spills"})
        )
        self.assertIsNotNone(pay_once.misrouted(p, "cand-D", {**ok, "chunks_kept": 1}))
        self.assertIsNotNone(
            pay_once.misrouted(p, "cand-D", {**ok, "path": "shape2_parallel_calloc"})
        )
        self.assertIsNone(pay_once.misrouted(p, "ctrl-D", {"path": pay_once.M3A}))
        self.assertIsNotNone(pay_once.misrouted(p, "ctrl-D", {"path": "w5_direct_1t"}))

    def test_source_receipt(self):
        p = self._panel("fresh_ht", "source", 4, pay_once.M3A)
        rows = pay_once.score.lines(
            Path(ROOT) / "docs/reviews/pay-once-87acb042/source-probe.jsonl"
        )
        self.assertEqual(len(rows), 80)
        self.assertEqual(sum(row["chunks_kept"] == 1 for row in rows), 15)
        for row in rows:
            reason = pay_once.misrouted(p, row["arm"], row)
            self.assertEqual(reason is None, row["chunks_kept"] >= 2)
        for cb in (None, False, 262144):
            self.assertIsNotNone(pay_once.misrouted(p, "same-J", dict(rows[0], eff_cb=cb)))

    def test_multimember_routing_and_spill_gate(self):
        lead = self._panel("fresh_mm", "mm-lead2b-wd64", 4, pay_once.M3A)
        m10 = self._panel("fresh_mm", "mm-10x-wd", 4, pay_once.M3A)
        bgzf = self._panel("fresh_mm", "mm-bgzf-64k", 4, pay_once.DIRECT1)
        for p, rec, good in (
            (
                lead,
                {"path": "shape1_peel_pay_once", "members": 2, "chunks_kept": 19, "spills": 0},
                True,
            ),
            (
                lead,
                {"path": "shape1_peel_pay_once", "members": 2, "chunks_kept": 19, "spills": 1},
                False,
            ),
            (
                lead,
                {"path": "shape1_peel_pay_once", "members": 2, "chunks_kept": 1, "spills": 0},
                False,
            ),
            (
                lead,
                {"path": "single_scope_pay_once", "members": 2, "chunks_kept": 19, "spills": 0},
                False,
            ),
            (
                m10,
                {"path": "shape2_parallel_calloc", "members": 10, "chunks_kept": 10, "spills": 0},
                True,
            ),
            (
                m10,
                {"path": "shape2_parallel_calloc", "members": 10, "chunks_kept": 9, "spills": 0},
                False,
            ),
            (
                bgzf,
                {"path": "shape2_parallel_calloc", "members": 128, "chunks_kept": 128, "spills": 0},
                True,
            ),
            (
                bgzf,
                {"path": "shape2_parallel_calloc", "members": 128, "chunks_kept": 128, "spills": 2},
                False,
            ),
            (
                bgzf,
                {"path": "shape2_parallel_calloc", "members": 127, "chunks_kept": 127, "spills": 0},
                False,
            ),
        ):
            rec["eff_cb"] = 524288 if p == lead else 0
            self.assertEqual(pay_once.misrouted(p, "cand-D", rec) is None, good, (p["corpus"], rec))
        self.assertIsNone(pay_once.misrouted(bgzf, "ctrl-D", {"path": pay_once.DIRECT1}))


class Rule(unittest.TestCase):
    def test_faster_everywhere_passes_and_clean_markdown(self):
        r = result(lambda p: 0.8)
        self.assertTrue(r["outcome"].startswith("VALID: 3 of 3 decided"), r["outcome"])
        self.assertEqual(verdicts(r), {"fresh_ht": "PASS", "fresh_2t": "PASS", "fresh_mm": "PASS"})
        for d in r["decisions"].values():
            self.assertEqual(d["by_metric"], {"api": "PASS", "drop_inc": "PASS"})
        md = pay_once.markdown(r)
        self.assertIn("## fresh_ht oneshot: PASS [api PASS, drop_inc PASS]", md)
        self.assertIn("pay_once_fresh / control", md)
        self.assertNotIn("W5 / control", md)
        self.assertNotIn("W6 / control", md)
        self.assertEqual(
            pay_once.markdown(
                {"outcome": "INVALID (MACHINERY): boom", "decisions": {}, "cells": []}
            ),
            "**INVALID (MACHINERY): boom**\n",
        )

    def test_quarter_chunk_control_judged_separately(self):
        # Match w5.versus / score.py:257 verbatim: losing both :256 cells with zero gains yields
        # STOP (with losses recorded); gaining one and losing one yields LOSS; gaining both PASS.
        at_stop = lambda p: 1.05 if p["corpus"] == "wd-64" and p["ctrl"].endswith(":256") else 0.8  # noqa: E731
        r = result(at_stop, "fresh_ht")
        self.assertEqual(verdicts(r), {"fresh_ht": "STOP"})
        ag = r["decisions"]["fresh_ht oneshot"]["against"]
        self.assertEqual(ag[f"{pay_once.M3A}, api"]["verdict"], "PASS")
        q_stop = ag[f"{pay_once.M3A} in 256 KiB chunks, api"]
        self.assertEqual(q_stop["verdict"], "STOP")
        self.assertEqual(sorted(q_stop["losses"]), ["wd-64 10T", "wd-64 20T"])

        at_loss = lambda p: (  # noqa: E731
            1.05
            if p["corpus"] == "wd-64" and p["ctrl"].endswith(":256") and p["threads"] == 20
            else 0.8
        )
        r_loss = result(at_loss, "fresh_ht")
        self.assertEqual(verdicts(r_loss), {"fresh_ht": "LOSS"})
        self.assertEqual(
            r_loss["decisions"]["fresh_ht oneshot"]["against"][
                f"{pay_once.M3A} in 256 KiB chunks, api"
            ]["verdict"],
            "LOSS",
        )

    def test_secondary_exception_needs_both_wikidata_chunk_sizes(self):
        def ratio(p):
            if p["corpus"] == "binary" and p["threads"] == 10:
                return 1.07
            if p["corpus"] == "wd-64" and p["ctrl"].endswith(":256"):
                return 0.96
            return 0.8

        self.assertEqual(verdicts(result(ratio, "fresh_ht")), {"fresh_ht": "LOSS"})

    def test_fresh_2t_requires_beating_both_w5_and_w3(self):
        # Verify both controls block PASS independently (tie -> STOP, regression -> LOSS).
        for ctrl in (pay_once.SPLIT2, pay_once.M3A):
            r_stop = result(
                lambda p: 1.0 if p["ctrl"].startswith(ctrl) else 0.8, "fresh_2t", seed=2
            )
            self.assertEqual(verdicts(r_stop), {"fresh_2t": "STOP"}, (ctrl, r_stop["decisions"]))
            r_loss = result(lambda p: 1.08 if p["ctrl"].startswith(ctrl) else 0.8, "fresh_2t")
            self.assertEqual(verdicts(r_loss), {"fresh_2t": "LOSS"})

    def test_separate_api_and_drop_inc_verdicts(self):
        plan = small("fresh_2t")
        samples, batches = phys.synthetic(
            plan, lambda p, a: 10.0 if a.startswith("ctrl") else 8.0, 0.004
        )
        for s in samples:
            if not s["arm"].startswith("ctrl"):
                s["drop_ms"] = 4.0  # api stays 0.8x PASS, drop_inc becomes 12/10 = 1.2x LOSS
        r = pay_once.w5.judge_all(plan, samples, batches)
        d = r["decisions"]["fresh_2t oneshot"]
        self.assertEqual(d["by_metric"], {"api": "PASS", "drop_inc": "LOSS"})
        self.assertEqual(d["verdict"], "LOSS")

    def test_aa_failure_isolates_decision_and_env_and_bias_void_all(self):
        noisy = lambda p, a: 0.3 if p["route"] == "fresh_mm" else 0.004  # noqa: E731
        r = result(lambda p: 0.8, sd=noisy)
        self.assertEqual(
            verdicts(r), {"fresh_ht": "PASS", "fresh_2t": "PASS", "fresh_mm": "INVALID"}
        )
        r_env = result(lambda p: 0.8, others=1.4)
        self.assertTrue(r_env["outcome"].startswith("INVALID (ENVIRONMENT)"), r_env["outcome"])
        self.assertEqual(set(verdicts(r_env).values()), {"INVALID"})
        # BIAS in one decision (same != cand) must void all three decisions
        plan = small(*pay_once.ROUTES)
        samples, batches = phys.synthetic(
            plan, lambda p, a: 10.0 if a.startswith("ctrl") else 8.0, 0.004
        )
        for s in samples:
            if s["panel"].startswith("fresh_mm-") and s["arm"].startswith("same"):
                s["api_ms"] = [v * 1.12 for v in s["api_ms"]]
        r_bias = pay_once.w5.judge_all(plan, samples, batches)
        self.assertTrue(r_bias["outcome"].startswith("INVALID (BIAS)"), r_bias["outcome"])
        self.assertEqual(set(verdicts(r_bias).values()), {"INVALID"})

    def test_mm_each_cell_can_block_pass(self):
        for cell in (p for p in FULL["panels"] if p["route"] == "fresh_mm"):
            r = result(
                lambda p: 1.08 if pay_once.name(p) == pay_once.name(cell) else 0.8, "fresh_mm"
            )
            self.assertEqual(verdicts(r), {"fresh_mm": "LOSS"})
        self.assertEqual(verdicts(result(lambda p: 1.0, "fresh_mm", sd=0)), {"fresh_mm": "STOP"})

    def test_peak_memory_reported_on_over_threshold(self):
        plan = small("fresh_mm")
        samples, batches = phys.synthetic(
            plan, lambda p, a: 10.0 if a.startswith("ctrl") else 8.0, 0.004
        )
        for s in samples:
            s["rss_kb"] = 100_000 if s["arm"].startswith("ctrl") else 120_000
        r = pay_once.w5.judge_all(plan, samples, batches)
        self.assertIn("peak memory +20%, to be weighed", r["outcome"])

    def test_corpus_builder_determinism_and_problem_check(self):
        a = pay_once_corpus.gzip_unix6(b"[\n")
        b = pay_once_corpus.gzip_unix6(b"[\n")
        self.assertEqual(a, b)
        self.assertEqual(a[4:8], b"\x00\x00\x00\x00")  # mtime = 0
        self.assertEqual(a[9], 3)  # Unix OS byte
        with tempfile.TemporaryDirectory() as td:
            pins = pay_once_corpus.CORPORA["mm-bgzf-64k"]
            path = os.path.join(td, pins[0])
            self.assertEqual(pay_once_corpus.problem(path, pins), "missing")
            with open(path, "wb") as f:
                f.write(b"corrupt")
            self.assertTrue(pay_once_corpus.problem(path, pins).startswith("compressed "))


class Child(unittest.TestCase):
    def test_timing_and_hashing_match_bench_physical_child_verbatim(self):
        texts = []
        for d in ("physical", "physical_pay_once"):
            with open(os.path.join(ROOT, "bench", d, "child", "src", "main.rs")) as f:
                texts.append(f.read().replace("#[allow(dead_code)]\nfn list", "fn list"))
        for start, end in (
            ("/// mibz2's output hash", "\n}\n\nimpl Write for Hash"),
            ("fn ms(t: Instant)", '\n        .expect("VmHWM")\n}'),
        ):
            a, b = (
                re.search(re.escape(start) + r".*?(?=" + re.escape(end) + r")", t, re.DOTALL)[0]
                for t in texts
            )
            self.assertEqual(a, b, start)


class Replay(unittest.TestCase):
    def setUp(self):
        td = tempfile.TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.d = Path(td.name)
        plan = pay_once.dry(FULL)
        builds = {"D": "a" * 64, "J": "b" * 64}
        self.write("builds.json", builds)
        self.write("layout.json", {"D": [100, 20], "J": [100, 1]})
        rehearse.fixture(plan, builds, self.d)
        rows = []
        for p in plan["panels"]:
            c = plan["corpora"][p["corpus"]]
            for a in panels.ARMS:
                row = dict(
                    panel=pay_once.name(p),
                    arm=a,
                    termination="success",
                    hash=c["hash"],
                    out_bytes=c["raw_bytes"],
                    sha256=c["raw_sha256"],
                    path=pay_once.decoder(p["ctrl"])[0],
                    minflt=[100],
                    warm_ms=[],
                    cpu_ms=[12.0],
                    rss_kb=1000,
                    api_ms=[5.0],
                    drop_ms=0.1,
                )
                if not a.startswith("ctrl"):
                    path, members, kept = pay_once.MM_EXPECT.get(
                        p["corpus"], ("single_scope_pay_once", 1, 3)
                    )
                    row["eff_cb"] = pay_once.EFFECTIVE[p["corpus"]][p["threads"]]
                    row.update(path=path, members=members, chunks_kept=kept, spills=0)
                rows.append(row)
        self.write("exactness.jsonl", rows)
        self.assertIn("VALID: 3 of 3", pay_once.judge(self.d, FULL)["outcome"])

    def write(self, file, value):
        if file.endswith(".jsonl"):
            text = "".join(json.dumps(x) + "\n" for x in value)
        else:
            text = json.dumps(value)
        (self.d / file).write_text(text)

    def invalid(self):
        r = pay_once.judge(self.d, FULL)
        self.assertTrue(r["outcome"].startswith("INVALID (MACHINERY)"), r["outcome"])
        self.assertFalse(any(d["verdict"] != "INVALID" for d in r["decisions"].values()))

    def test_missing_process_telemetry(self):
        plan = pay_once.dry(FULL)
        samples = pay_once.score.lines(self.d / "samples.jsonl")
        batches = pay_once.score.lines(self.d / "batches.jsonl")
        for field in ("minflt", "mhz", "api_ms", "cpu_ms", "drop_ms", "rss_kb", "termination"):
            first = samples[0].copy()
            del samples[0][field]
            r = pay_once.judge_all(plan, samples, batches)
            self.assertTrue(r["outcome"].startswith("INVALID (MACHINERY)"), field)
            samples[0] = first

    def test_corruptions(self):
        for file, changes in (
            (
                "exactness.jsonl",
                [
                    {"spills": 1},
                    {"members": 2},
                    {"chunks_kept": 1},
                    {"termination": "exit 1"},
                    {"sha256": "bad"},
                    {"out_bytes": 1},
                    {"path": "wrong"},
                    {"hash": "bad"},
                ],
            ),
            (
                "samples.jsonl",
                [
                    {"termination": None},
                    {"hash": "no"},
                    {"api_ms": [-1]},
                    {"drop_ms": -1},
                    {"minflt": [-1]},
                    {"mhz": [4100]},
                    {"mhz": [-1, 1]},
                    {"position": -1},
                ],
            ),
            ("batches.jsonl", [{"effort_seconds": 28800}, {"index": 6}]),
        ):
            path = self.d / file
            original = path.read_bytes()
            for change in changes:
                with self.subTest(file=file, change=change):
                    rows = pay_once.score.lines(path)
                    rows[0].update(change)
                    self.write(file, rows)
                    self.invalid()
                    path.write_bytes(original)
            self.write(file, pay_once.score.lines(path)[:-1])
            self.invalid()
            path.write_bytes(original)
        for key, value in (("kernel", "changed"), ("files", {}), ("executables", {})):
            rows = pay_once.score.lines(path)
            rows[-1]["machine"][key] = value
            self.write(file, rows)
            self.invalid()
            path.write_bytes(original)
        for file, value in (
            ("layout.json", {"D": [100, 20], "J": [100, 2]}),
            ("layout.json", {"D": [100, 20], "J": [0, 0]}),
            ("plan.json", dict(pay_once.dry(FULL), seed=9)),
        ):
            path = self.d / file
            original = path.read_bytes()
            self.write(file, value)
            self.invalid()
            path.write_bytes(original)
        (self.d / "stopped.txt").touch()
        self.invalid()

    def test_full_clock_is_mandatory(self):
        plan = pay_once.dry(FULL)
        samples = pay_once.score.lines(self.d / "samples.jsonl")
        batches = pay_once.score.lines(self.d / "batches.jsonl")
        builds = json.loads((self.d / "builds.json").read_text())
        samples[0]["mhz"][1] = None
        with self.assertRaisesRegex(ValueError, "clock"):
            pay_once.verify_records(plan, samples, batches, builds, False)

    def test_cli_replaces_stale_success_and_exits_nonzero(self):
        cmd = [sys.executable, "-I", pay_once.__file__, "score", self.d]
        subprocess.run(cmd, check=True, capture_output=True)
        (self.d / "complete.txt").unlink()
        self.assertNotEqual(subprocess.run(cmd, capture_output=True).returncode, 0)
        for file in ("report.json", "report.md", "outcome.txt"):
            text = (self.d / file).read_text()
            self.assertIn("INVALID (MACHINERY)", text)
            self.assertNotIn("PASS", text)


if __name__ == "__main__":
    unittest.main()

"""Synthetic receipts only. No decoder invocation or i9 attempt."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import receipt as q  # noqa: E402

# The original plan and test fixture come from the pinned physical modules.
import test_physical as old  # noqa: E402

P = q.panels


def fixture(plan=None):
    plan = copy.deepcopy(plan or q.FULL)
    dry = plan == q.DRY
    builds = {"D": "d" * 64, "J": "e" * 64}
    cpus = list(range(20))
    samples, batches = old.synthetic(plan, ms=10, sd=0.005)
    for row in samples:
        row.update(
            wall=0.025,
            cpu=0.04,
            read_ms=2.1,
            minflt=[1000],
            nivcsw=[0],
            err="",
            mhz=[4800, 4800],
        )
    for i, b in enumerate(batches):
        b["machine"].update(cpus=cpus, executables={a: builds[a[-1]] for a in P.ARMS})
        b.update(at=1000 + 24 * i, effort_seconds=23, others_before=0.01)
    exact = []
    for p in plan["panels"]:
        for arm in P.ARMS:
            c = plan["corpora"][p["corpus"]]
            row = dict(
                samples[0],
                panel=P.name(p),
                arm=arm,
                sha256=c["raw_sha256"],
                hash=c["hash"],
                out_bytes=c["raw_bytes"],
                path=q.m3a.M3A if arm.startswith("ctrl") else q.m3a.CANDIDATE,
                chunks_kept=4,
                stretches=1,
                fp_recoveries=0,
            )
            exact.append(row)
    timeline = dict(
        first_batch=60,
        batch_ends=[60 + 24 * (i + 1) for i in range(len(batches))],
        elapsed=60 + 24 * len(batches),
        waited=0,
        children=len(samples) + len(batches) * 6 + len(exact),
    )
    complete = f"{len(batches)} batches, 0 s waited for a quiet machine\n"
    return dict(
        plan=plan,
        dry=dry,
        builds=builds,
        cpus=cpus,
        exact=exact,
        samples=samples,
        batches=batches,
        complete=complete,
        timeline=timeline,
    )


def score(d):
    return q.judge(**d)


class Receipt(unittest.TestCase):
    def test_identity(self):
        d = fixture()
        self.assertEqual((len(d["batches"]), len(d["samples"]), len(d["exact"])), (83, 11952, 72))
        self.assertEqual(
            {(p["route"], p["mode"]) for p in q.FULL["panels"]}, {("guard", "oneshot")}
        )
        old_plan = q.m3a.load(q.m3a.PLAN)
        self.assertEqual(
            [{k: v for k, v in p.items() if k != "batches"} for p in q.FULL["panels"]],
            [
                {k: v for k, v in p.items() if k != "batches"}
                for p in old_plan["panels"]
                if p["mode"] == "oneshot"
            ],
        )
        result = score(d)
        self.assertEqual(len(result["cells"]), 24)
        self.assertEqual(result["decisions"]["guard oneshot"]["verdict"], "PASS")
        self.assertEqual(len(score(fixture(q.DRY))["cells"]), 4)
        self.assertTrue(score(fixture(q.DRY))["outcome"].startswith("DRY ONLY."))

    def test_reordered_blocks_and_missing_sample(self):
        d = fixture()
        a, b = d["samples"], d["batches"]
        n = q.FULL["rounds_per_batch"] * 6
        a[: 2 * n] = a[n : 2 * n] + a[:n]
        with self.assertRaisesRegex(ValueError, "samples"):
            score(d)
        b[0], b[1] = b[1], b[0]
        with self.assertRaisesRegex(ValueError, "sequence"):
            score(d)
        a.pop()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            score(d)

    def test_bad_data(self):
        d = fixture()
        b = d["batches"][-1]
        s = d["samples"][-1]
        e = d["exact"][0]
        mutations = [
            (d, "dry", True),
            (d, "complete", ""),
            (d, "complete", "82 batches, 0 s waited for a quiet machine\n"),
            (d["plan"], "seed", 1),
            (d["plan"]["panels"][0], "mode", "stream"),
            (d["plan"]["corpora"]["binary"], "gz_sha256", "0" * 64),
            (d["builds"], "J", d["builds"]["D"]),
            (d["builds"], "J", "3" * 64),
            (d, "cpus", [0, 1]),
            (d["timeline"], "elapsed", 3600.01),
            (d["timeline"], "waited", 901),
            (d["timeline"], "children", 11952),
            (d["timeline"], "first_batch", 1.0),
            (b["machine"], "files", {"x.gz": "0" * 64}),
            (b["machine"], "executables", {a: "fake" for a in P.ARMS}),
            (b["machine"], "governor", "changed"),
            (b["machine"], "quota", "100000 100000"),
            (b, "at", 10),
            (b, "effort_seconds", float("nan")),
            (b, "effort_seconds", 0.1),
            (s, "err", "failure"),
            (s, "termination", "exit 1"),
            (s, "mhz", [None, None]),
            (s, "out_bytes", 0),
            (s, "hash", "0"),
            (s, "position", -1),
            (s, "api_ms", [float("nan")]),
            (s, "drop_ms", 0),
            (s, "wall", -0.1),
            (e, "termination", "exit 1"),
            (e, "out_bytes", 0),
            (e, "err", "bad"),
            (e, "stretches", 0),
            (e, "chunks_kept", 1),
            (e, "path", q.m3a.M3A),
            (e, "sha256", "x"),
            (d["exact"][-1], "path", q.m3a.CANDIDATE),
        ]
        for rec, key, value in mutations:
            with self.subTest(key=key, value=value):
                old = rec[key]
                rec[key] = value
                try:
                    with self.assertRaises(ValueError):
                        score(d)
                finally:
                    rec[key] = old
        del s["termination"]
        with self.assertRaises((KeyError, ValueError)):
            score(d)

    def test_total_budget(self):
        d = fixture()
        for b in d["batches"]:
            b["effort_seconds"] = 50
        with self.assertRaisesRegex(ValueError, "duration"):
            score(d)

    def test_wait_must_fit_alongside_work(self):
        d = fixture()
        d["timeline"]["waited"] = 900
        d["complete"] = "83 batches, 900 s waited for a quiet machine\n"
        with self.assertRaisesRegex(ValueError, "duration"):
            score(d)
        for i, b in enumerate(d["batches"]):
            b.update(at=1000 + 36 * i, effort_seconds=35)
        d["timeline"].update(
            batch_ends=[60 + 36 * (i + 1) for i in range(83)], elapsed=60 + 36 * 83
        )
        score(d)
        d["timeline"]["batch_ends"][5] -= 2
        with self.assertRaisesRegex(ValueError, "duration"):
            score(d)

    def test_layout(self):
        q.layout_ok({"D": [100, 20], "J": [100, 1]})
        for pair in [(0, 0), (19, 1), (10, 2)]:
            with self.assertRaises(ValueError):
                q.layout_ok({"D": [100, pair[0]], "J": [100, pair[1]]})

    def test_gates(self):
        def verdict(which, change, arms=("cand", "same")):
            d = fixture()
            for s in d["samples"]:
                if which in s["panel"] and s["arm"].startswith(arms):
                    change(s)
            return score(d)["decisions"]["guard oneshot"]["verdict"]

        self.assertEqual(verdict("wd-256-4-", lambda s: s.update(api_ms=[11])), "LOSS")
        self.assertEqual(
            verdict("binary-20-", lambda s: s.update(api_ms=[11]), ("cand-D", "same-D")),
            "LOSS",
        )
        self.assertEqual(verdict("source-20-", lambda s: s.update(drop_ms=1.1)), "LOSS")
        self.assertEqual(
            verdict("binary-20-", lambda s: s.update(api_ms=[12]), ("cand",)), "INVALID"
        )
        self.assertEqual(verdict("", lambda s: s.update(others_s=0.11)), "INVALID")

    def test_threshold_equalities(self):
        def decide(primary, pooled, d):
            cell = dict(
                primary=primary,
                route="guard",
                ab={"pooled": pooled, "D": [d, d, d], "J": [1, 1, 1]},
                corpus="test",
                threads=10,
            )
            return q.m3a.versus([cell], q.m3a.M3A)["verdict"]

        self.assertEqual(decide(True, [1, 0.99, 1.03], 1), "PASS")
        self.assertEqual(decide(True, [1.04, 1.03, 1.05], 1), "STOP")
        self.assertEqual(decide(True, [1.04, 1.030001, 1.05], 1), "LOSS")
        self.assertEqual(decide(False, [1.05, 1, 1.06], 1.05), "PASS")
        self.assertEqual(decide(False, [1, 1, 1], 1.050001), "LOSS")


if __name__ == "__main__":
    unittest.main()

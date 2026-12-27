"""bench/i9_qual_overnight.py without the harness: python3 bench/test_i9_qual_overnight.py"""

import json
import os
import random
import tempfile
import unittest
from argparse import Namespace
from collections import Counter

import i9_qual_overnight as q

SEEDS = {"stream": 0x57A3B00712345678, "fresh": 0xF4E54A1112345678}  # upigz_qual/main.rs
MASK = (1 << 64) - 1


def shuffles(track, arms, chunks, modes, rounds):
    """The arm order of every round of one start, as upigz_qual shuffles it."""
    s = SEEDS[track]
    for corpus, _ in chunks:
        for mode in modes if track == "fresh" else ("stream_bounded",):
            for r in range(rounds):
                order = list(arms)
                for i in range(len(order) - 1, 0, -1):
                    s ^= s << 13 & MASK
                    s ^= s >> 7
                    s ^= s << 17 & MASK
                    order[i], order[s % (i + 1)] = order[s % (i + 1)], order[i]
                yield corpus, mode, r, order


class Schedule(unittest.TestCase):
    def test_every_cell_gets_its_registered_budget(self):
        plan = q.schedule(q.EPOCHS, q.TIMED)
        self.assertEqual(len(plan), 36 * 8)
        got = Counter()
        for _, track, t, _, _, _, rounds in plan:
            got[track, t] += rounds - 1
        self.assertEqual({k[1]: v for k, v in got.items()}, {1: 144, 4: 432, 10: 1296, 20: 1296})

    def test_every_arm_is_in_every_place_equally_often(self):
        place, after = Counter(), Counter()
        for _, track, t, arms, chunks, modes, rounds in q.schedule(q.EPOCHS, q.TIMED):
            for corpus, mode, r, order in shuffles(track, arms, chunks, modes, rounds):
                for i, a in enumerate(order):
                    place[track, t, corpus, mode, a, i] += r > 0
                    if i and r:
                        after[track, t, a, order[i - 1]] += 1
        for (track, t, _, _, _, _), n in place.items():
            self.assertEqual(n, q.EPOCHS * q.TIMED[t] / 6)
        # the A/A pair also follow the other arms about equally often
        for track in q.TRACKS:
            for t in (4, 10, 20):
                for other in (q.M3A[0], *q.ARMS[3:]):
                    a, b = (after[track, t, x, other] for x in q.M3A[1:])
                    self.assertLess(abs(a - b) / (a + b), 0.12, (track, t, other))


class Analysis(unittest.TestCase):
    """A dry-sized run with made-up times."""

    def write(self, out, ms, outside=0.1, clock=4.5):
        rng = random.Random(3)
        with open(os.path.join(out, "corpus_manifest.json"), "w") as f:
            json.dump({"corpora": [{"key": c, "raw_bytes": 10**6} for c, _ in q.CHUNKS]}, f)
        head = "round,track,corpus,chunk_kib,threads,arm,alloc_mode,metric,ms,drop_ms,minflt,sys_ms,maxrss_kb,anon_huge_kb,madvise_rc,status,exact\n"
        m = {"time": 0, "package_c": {"Package id 0": 60}, "core_throttles": 0, "package_throttles": 0}
        for e, track, t, arms, chunks, modes, rounds in q.schedule(q.DRY_EPOCHS, q.DRY_TIMED):
            name = f"e{e:02}-{track}-{t}"
            with open(os.path.join(out, name + ".csv"), "w") as f:
                f.write(head)
                for c, mode, r, order in shuffles(track, arms, chunks, modes, rounds):
                    for a in order:
                        for metric in ("call_ms", "drop_inc_ms")[: 1 + (track == "fresh")]:
                            v = ms(a, t, e, r) * rng.uniform(0.999, 1.001)
                            f.write(f"{r},{track},{c},1,{t},{a},{mode},{metric},{v},0,0,0,0,0,0,0,true\n")
            rec = {"name": name, "track": track, "threads": t, "wall_s": 5, "outside_cpus": outside, "before": m, "after": m}
            rec["perf"] = {"cycles": clock * 1e6 * 1000, "task-clock": 1000}
            with open(os.path.join(out, "starts.jsonl"), "a") as f:
                f.write(json.dumps(rec) + "\n")

    def outcome(self, ms, **kw):
        with tempfile.TemporaryDirectory() as out:
            self.write(out, ms, **kw)
            q.analyse(Namespace(out=out, dry=True))
            with open(os.path.join(out, "report.json")) as f:
                return json.load(f)

    def test_a_steady_gain_passes(self):
        rep = self.outcome(lambda a, *_: 50 if a in q.M3A else 100)
        self.assertTrue(rep["outcome"].startswith("VALID: Track B's registered rule: PASS"), rep["outcome"])
        self.assertIn("not found in any of 48 cells", rep["outcome"])
        self.assertAlmostEqual(rep["figures"][0]["arms"][q.M3A[0]]["gb_s"], 0.02, places=3)

    def test_a_biased_copy_fails_the_unchanged_gate(self):
        rep = self.outcome(lambda a, *_: 53 if a == q.M3A[1] else 50 if a in q.M3A else 100)
        self.assertTrue(rep["outcome"].startswith("INVALID: Track B"), rep["outcome"])

    def test_a_slow_mode_of_every_m3a_arm_is_a_finding_and_not_a_failure(self):
        rep = self.outcome(lambda a, t, e, r: (65 if (e + r) % 4 == 0 and t == 10 else 50) if a in q.M3A else 100)
        self.assertTrue(rep["outcome"].startswith("VALID: "), rep["outcome"])
        self.assertIn("PERSISTS in 12 of 48 cells", rep["outcome"])

    def test_the_warm_up_round_is_not_timed(self):
        rep = self.outcome(lambda a, t, e, r: 999 if r == 0 else 50 if a in q.M3A else 100)
        self.assertLess(rep["figures"][0]["arms"][q.M3A[0]]["max"], 51)

    def test_other_work_on_the_machine_makes_it_invalid(self):
        rep = self.outcome(lambda a, *_: 50 if a in q.M3A else 100, outside=1.5)
        self.assertTrue(rep["outcome"].startswith("INVALID: other work used 1.50 CPUs"), rep["outcome"])


if __name__ == "__main__":
    unittest.main()

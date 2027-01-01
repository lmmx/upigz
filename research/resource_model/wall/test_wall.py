import copy
import json
import unittest

from forecast import comparisons, observations, read
from inputs import HERE, M, TEST, validate
from measure import keys
from model import START, i9, predict, schedule, stretches


class WallTest(unittest.TestCase):
    def setUp(self):
        self.work = json.loads((HERE / "work.json").read_text())

    def test_semantics(self):
        validate(self.work)
        for field in ("gzip_sha256", "decoded_sha256"):
            corrupt = copy.deepcopy(self.work)
            corrupt["events"][field] = corrupt["logs"][field]
            with self.assertRaises(ValueError):
                validate(corrupt)
        self.work["hex"]["chunks"][str(M)][1][5] += 1
        with self.assertRaises(ValueError):
            validate(self.work)

    def test_paths(self):
        x = self.work["wd-256"]
        self.assertEqual([len(stretches(x, t)[0]) for t in (2, 10)], [39, 153])
        self.assertEqual(len(stretches(self.work["concat"], 20)), 6)
        self.assertEqual(predict(x, 1, "stream", START, cut="tokens"),
                         predict(x, 1, "stream", START))
        for n in ("tiny", "zeros"):
            x = self.work[n]
            self.assertEqual(predict(x, 20, "fresh", START), predict(x, 1, "fresh", START))
        x = self.work["joined"]
        self.assertLess(predict(x, 4, "fresh", START, cut="join"), predict(x, 4, "fresh", START))
        self.assertEqual(predict(x, 4, "stream", START, cut="join"), predict(x, 4, "stream", START))

    def test_critical_path(self):
        # Independent P1 tasks overlap, commit is serial, replay on the caller
        # replaces worker replay, and delivery cannot be parallelised.
        jobs = [(10, 1, 2, 2, 0)] * 2
        self.assertEqual(schedule(jobs, 2, True, 10), (14, 26, 0))
        self.assertEqual(schedule(jobs, 2, True, 1)[0], 26)
        result = schedule(jobs, 2, False, 10)
        self.assertEqual(result, (14, 26, 1))
        self.assertGreater(schedule(jobs, 2, False, 10, False)[0], result[0])
        jobs = [(1, 0, 1, 1, 20)] * 9
        self.assertGreaterEqual(schedule(jobs, 4, False, 10)[0], 180)
        self.assertEqual(schedule(jobs, 4, True, 10)[1], 18)

    def test_observations(self):
        _, blocks = read(HERE / "train.jsonl", "train")
        self.assertEqual(len(observations("native", blocks)), 150)
        self.assertFalse(set(blocks) & {"/".join(map(str, k)) for k in keys(TEST)})
        self.assertEqual(len(list(comparisons(TEST))), 567)

    def test_smt(self):
        tracks = json.loads((HERE / "audit.json").read_text())["wd256"]
        ms, machines = i9(self.work, tracks, START)
        for c in ("fresh", "stream"):
            self.assertGreater(machines[c, 20]["capacity"], 10)
            for t in (1, 2, 10, 20):
                point = predict(self.work["wd-256"], t, c, START, machine=machines[c, t])
                self.assertAlmostEqual(ms[c, t], point)


if __name__ == "__main__":
    unittest.main()

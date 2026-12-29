"""Acceptance, counter order and refusal controls with invented timings."""

import copy
import json
from pathlib import Path
import sys
import unittest
from collections import defaultdict
from itertools import permutations

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import rotate as r


def sample(arms):
    jobs = 1200
    checksum = jobs * (jobs + 1) // 2 * pow(3, 16384, 2**64) % (2**64)
    rows = []
    for a in arms:
        stamps = 6 if a == "O" else 0
        rows.append(
            [
                10000000,
                10000000,
                5000000,
                5000000,
                1,
                0,
                2000,
                1,
                jobs,
                jobs,
                jobs,
                checksum,
                stamps,
                2000000 if stamps else 0,
            ]
            + [60] * 20
        )
    rows.append([200000000, 200000000, 100000000, 100000000, 20, 0, 9800000] + [4500000] * 20)
    return rows


class Rotation(unittest.TestCase):
    def test_permutations(self):
        for b in range(0, 24, 2):
            self.assertEqual(len(r.order(b)), 8)
            self.assertEqual({c for c, a in r.order(b)}, set(r.CASES))
            for (c, a), (d, h) in zip(r.order(b), r.order(b + 1)[::-1], strict=True):
                self.assertEqual(c, d)
                self.assertEqual(h, a[::-1])
                if c[1] == "rotated":
                    self.assertEqual(
                        {tuple(a[i : i + 3]) for i in range(0, 18, 3)}, set(permutations("ABO"))
                    )
                else:
                    self.assertEqual(len(set(a[::6])), 3)
                    self.assertEqual(a, "".join(x * 6 for x in a[::6]))

    def test_invalid_record(self):
        arms = r.order(0)[0][1]
        valid = sample(arms)
        for line, i, v in (
            (0, 0, 42),
            (0, 5, 1),
            (0, 8, 1201),
            (1, 10, 0),
            (2, 11, 0),
            (3, 16, 0),
            (-1, 0, 100),
            (-1, 2, 1000000),
            (-1, 7, 0),
        ):
            bad = copy.deepcopy(valid)
            bad[line][i] = v
            with self.assertRaises(ValueError):
                r.parse("signal", arms, bad, 210000000)

    def test_component_veto(self):
        data = defaultdict(list)
        for b in range(24):
            arms = next(a for c, a in r.order(b) if c == ("signal", "rotated", "shared"))
            for field, row in r.parse("signal", arms, sample(arms), 210000000).items():
                data[field].append(row)
        self.assertFalse(r.score(data, 4)["failures"])
        for row in data["B2"]:
            row["wall"] *= 1.1
        self.assertEqual(r.score(data, 4)["failures"], ["B2 wall precision"])
        data["outer"][0]["tracked"] += 1000000
        self.assertIn("exit coverage", r.score(data, 4)["failures"])

    def test_incomplete_preserved(self):
        archive = HERE / "vm"
        self.assertEqual((archive / "raw.jsonl").read_bytes(), b"")
        self.assertFalse((archive / "complete.json").exists())
        self.assertEqual(
            json.loads((archive / "manifest.json").read_bytes())["revision"],
            "74d770b35881a80b3c22de1f719385192f4fb631",
        )
        self.assertTrue((archive / "outcome.txt").read_text().startswith("INCOMPLETE."))


if __name__ == "__main__":
    unittest.main()

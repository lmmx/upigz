import json
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import audit39 as a


class Audit(unittest.TestCase):
    def test_hash_before_unpack(self):
        with self.assertRaisesRegex(ValueError, "archive hash"):
            a.receipt(b"wrong")

    def test_balanced(self):
        self.assertEqual(a.stability([10] * 12 + [20] * 12), (1 / 3, 2 / 3, 0))
        self.assertEqual(a.sensitivity([10] * 24), 0)

    def test_archived(self):
        result = a.report()
        self.assertEqual(result, json.loads((HERE / "diagnosis.json").read_text()))
        self.assertEqual(len(result["positive_tie"]), 48)
        self.assertEqual(len(result["review"]["wall_failures"]), 5)
        self.assertEqual(len(result["review"]["cpu_failures"]), 4)


if __name__ == "__main__":
    unittest.main()

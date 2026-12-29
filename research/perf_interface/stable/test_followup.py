"""Integrity and negative tests for disjoint VM receipts."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from return_path import study
import panel


class Transfer(unittest.TestCase):
    def test_design(self):
        for b in range(0, 24, 2):
            rows = study.schedule(b)
            self.assertEqual(len(set(rows)), 39)
            self.assertEqual(rows[::-1], study.schedule(b + 1))
            for key, a in rows:
                case, args = study.command(key, a)
                if a == "B":
                    self.assertEqual(args, study.command(key, "A")[1])
                self.assertNotIn(case, list(panel.spec.vm_cases()))
        self.assertIn("team[owner].chain", study.source())

    def test_exact_identities(self):
        data = {}
        for key, a in study.schedule(0):
            n, mode, t = key
            # The increment for one tour of 800 jobs is 25/128 of the control.
            v = 128 if key == study.CONTROL else 100 + 25 * t
            if t and n in (8, 20) and mode == "single":
                v += 100
            data[key, a] = [dict(wall=v, cpu=v)] * 24
        for clean in (True, False):
            r = study.challenge(data, clean)
            self.assertEqual(r["calibration"], {})
            self.assertFalse(r["transfer_supported"])  # median warm residual also zero
            for test in r["results"]["wall"]["tests"].values():
                self.assertEqual(test["first"], 0)
            self.assertTrue(r["results"]["wall"]["locality_pattern"])
        for (key, a), rows in data.items():
            if key[2] and key != study.CONTROL:
                for row in rows[:1]:
                    row["wall"] += 10
        self.assertTrue(study.challenge(data, True)["transfer_supported"])
        self.assertFalse(study.challenge(data, False)["transfer_supported"])

    def test_reject_reordered_raw_even_if_rehashed(self):
        for folder, reader in ((HERE / "panel-vm", panel), (HERE / "return_path/vm", study)):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                for k in ("raw.jsonl", "manifest.json", "complete.json"):
                    (root / k).write_bytes((folder / k).read_bytes())
                raw = root / "raw.jsonl"
                rows = raw.read_bytes().splitlines(keepends=True)
                rows[1], rows[2] = rows[2], rows[1]
                raw.write_bytes(b"".join(rows))
                with self.assertRaisesRegex(ValueError, "completion"):
                    reader.replay(root)
                complete = root / "complete.json"
                obj = json.loads(complete.read_bytes())
                obj["raw.jsonl"] = panel.old.sha(raw)
                complete.write_text(panel.canon(obj) + "\n")
                with self.assertRaisesRegex(ValueError, "order"):
                    reader.replay(root)

    def test_invalid_case_cannot_pass(self):
        data = {}
        for c, a in panel.order(0, False):
            data[c, a] = [None] * 24
        invalid = {c for c, a in data}
        self.assertFalse(panel.spec.assess(data, False, invalid)["quality_pass"])
        self.assertTrue(all(v is None for v in panel.tests(data, invalid).values()))


if __name__ == "__main__":
    unittest.main()

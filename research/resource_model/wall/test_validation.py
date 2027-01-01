import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from counters import SEMANTICS, TREE, compare
from forecast import read
from inputs import HERE, TEST, TRAIN
from physical import check_records, plan
from score import metrics, load, evidence, interval
from validate import replay, export


class Validation(unittest.TestCase):
    def test_missing_changed_extra_or_wrong_scope(self):
        lines = (HERE / "test.jsonl").read_text().splitlines()
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "rows"
            for values in (lines[:-1], lines + [lines[-1]], lines[:1] + lines[2:],
                           lines[:1] + ['[0,"bad",0]'] + lines[2:]):
                p.write_text("\n".join(values))
                with self.assertRaises((ValueError, StopIteration)):
                    read(p, "test")
            for change in ("start_ns", "forecast", "quota"):
                header = json.loads(lines[0])
                if change == "start_ns":
                    header[change] = 0
                else:
                    header["meta"][change] = "bad"
                p.write_text("\n".join([json.dumps(header)] + lines[1:]))
                with self.assertRaises(ValueError):
                    evidence(load(), "test", p)

    def test_no_credit_for_tie_or_undecided(self):
        self.assertEqual(interval([1.] * 5), [1., 1., 1.])
        s = metrics([dict(predicted=[p], observed=o) for p, o in [
            (1., [.8, .7, .9]), (.9, [.9, .8, 1.]), (1.2, [1.1, 1.01, 1.2])]], True)["work"]
        self.assertEqual((s["right"], s["decided"], s["unresolved"]), (1, 2, 1))

    def test_scope_binding(self):
        with patch("score.sha", return_value="bad"), self.assertRaises(ValueError):
            load()

    def test_instrumentation_bridge(self):
        work = json.loads((HERE / "work.json").read_text())
        x = work["wd-256"]
        totals = list(map(sum, zip(*x["chunks"]["262144"])))
        row = dict(tree=TREE, gzip_sha256=x["gzip_sha256"], decoded_sha256=x["decoded_sha256"],
                   build="v3", workers=20, contract="fresh", chunk_policy="default",
                   committed=dict(zip(SEMANTICS, totals[2:10])))
        self.assertEqual(compare(work, row), "wd-256")
        for field in ("tree", "workers", "contract", "chunk_policy", "decoded_sha256"):
            with self.assertRaises(ValueError):
                compare(work, row | {field: None})
        row["committed"]["stored"] += 1
        with self.assertRaises(ValueError):
            compare(work, row)

    def test_physical_plan_and_health(self):
        self.assertEqual(len(list(plan(TEST))), 3150)
        self.assertEqual(len(list(plan(TRAIN))), 4500)
        from qual_0_1_5.protocol import MACHINE
        m = MACHINE | dict(affinity=list(range(20)), sockets=1, cores=10, logical=20,
                           quota=[], virtual=False)
        first = dict(machine=m, temp_mc=70000, governors=["powersave"], khz=[4000000]*20,
                     throttles=[0]*20, quota=[])
        check_records([first, first], 1)
        for wrong in (dict(temp_mc=90000), dict(governors=["changed"]), dict(throttles=[1]*20),
                      dict(khz=[0]*20), dict(quota=["limited"])):
            with self.assertRaises(ValueError):
                check_records([first, first | wrong], 1)

    def test_all_scores_and_export(self):
        f, result, real = replay()
        self.assertIsNone(result["prospective_i9"])
        self.assertEqual(len(result["prospective_vm"]["rows"]), 315)
        self.assertEqual(len(real["rows"]), 30)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "cells"
            export(out, f, result, real)
            self.assertFalse(list(out.glob("i9-*-observed.json")))
            for s, n in (("vm-*-observed.json", 345), ("i9-*-forecast.json", 435)):
                self.assertEqual(sum(len(json.loads(p.read_text())["cells"]) for p in out.glob(s)), n)


if __name__ == "__main__":
    unittest.main()

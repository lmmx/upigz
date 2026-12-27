"""Exercise receipt identity and timing joins with manufactured observations only."""
import itertools
import unittest
from types import SimpleNamespace

from .design import CALL, DROP, HUGE, M0, M3, STREAM, W6, Cell, physical
from .evaluate import Measurements
from .receipts import (ARMS, CHUNKS, add_start, historical_queries, primary_cell, read_start,
                       verify_inputs)
from .score import census


def csv_start():
    yield ("round,track,corpus,chunk_kib,threads,arm,alloc_mode,metric,ms,drop_ms,minflt,"
           "sys_ms,maxrss_kb,anon_huge_kb,madvise_rc,status,exact")
    for name, arm, j in itertools.product(CHUNKS, ARMS, range(41)):
        for metric, x in (("call_ms", 1), ("drop_inc_ms", 1.25)):
            yield (f"{j},fresh,{name},{CHUNKS[name]//4},10,{arm},calloc_4k,{metric},{x},"
                   "0.2500,3,0.12,2048,-1,0,0,true")


class Receipts(unittest.TestCase):
    def test_primary(self):
        info = dict(corpus="source", mode="oneshot", how="madv_hugepage", threads=4)
        s = dict(arm="same-J", threads=4, termination="success", api_ms=[.4], minflt=[4], nivcsw=[0])
        self.assertEqual(primary_cell(s, info), (Cell("source", M3, 4, 64, HUGE), "jcc32", True))
        s.update(arm="ctrl-D")
        self.assertEqual(primary_cell(s, info), (Cell("source", M0, 4, 64, HUGE), "default", False))
        for update in (dict(threads=1), dict(arm="other-D"), dict(arm="cand-K"),
                       dict(termination="failed"), dict(minflt=[0, 0])):
            with self.assertRaises(ValueError):
                primary_cell({**s, **update}, info)
        with self.assertRaises(ValueError):
            verify_inputs({})

    def test_panels(self):
        g = physical()
        p = SimpleNamespace(pairs={q["id"]: q for q in g.pairs})
        self.assertEqual(list(map(len, historical_queries(p, "primary"))), [149, 160, 80])
        self.assertEqual(list(map(len, historical_queries(p, "secondary"))), [160, 240, 80])
        self.assertEqual(list(map(len, historical_queries(p, "qualification_chunks"))), [72, 144, 48])

    def test_diagnostic(self):
        data = "\n".join(csv_start())
        def parse(s):
            return read_start(s.encode(), "fresh", 10, 4, True)
        for edit in (data.replace("true", "false", 1), data.replace("0.2500", "0.1234", 1),
                     data.replace("1.25", "2.0", 1), data.rsplit("\n", 1)[0],
                     data.replace("0,fresh", "1,fresh", 1), data.replace("source,16", "source,64", 1)):
            with self.assertRaises(ValueError):
                parse(edit)
        result = parse(data)
        p = SimpleNamespace(cells={c.key for c in physical().cells}, target="i9", seal="test")
        o = Measurements(p, "local", ("native",))
        add_start(o, result, 10, 4, 1, 0)
        for replica in (0, 1, 2):
            for b, v in ((CALL, 1.e6), (DROP, 1.25e6)):
                c = Cell("binary", M3, 10, 64, b)
                row = o.data["native", c.key, replica].summary()
                self.assertEqual((row["calls"], row["ns"]), (40, v))
                self.assertNotIn("anon_huge_kib", row["counters"])

    def test_census(self):
        key = Cell("test", W6, 4, 256, STREAM).key
        p = SimpleNamespace(explanations={key: {"path": W6, "input": dict(surviving=4, rejected=1)}})
        info = dict(path="HighThread", chunks_kept=4, fp_recoveries=1, direct_c0=1)
        rows = {(key, "default"): info}
        self.assertEqual(census(p, rows)["differences"], [])
        info.update(direct_c0=0)
        self.assertEqual(census(p, rows)["differences"][0]["counter"], "direct_c0")


if __name__ == "__main__":
    unittest.main()

"""An ownership span cannot include condvar sleep or any other thread's wait."""
import unittest

from . import sections
from .chunk_probe import FIELDS
from .section_effect import section


class Sections(unittest.TestCase):
    def setUp(self):
        self.exact = dict(chunks_kept=6, out_bytes=65526*96, fp_recoveries=0, direct_c0=1)
        self.ordinary = dict.fromkeys(FIELDS, 0)
        self.ordinary.update(finder_us=80, c0_us=20, members=1, spawned_workers_max=3, direct_c0_chunks=1,
                             chunks_kept=6, tail_bytes=self.exact["out_bytes"], extinct_by_stored=5)
        self.values = dict.fromkeys(sections.FIELDS, 0)
        self.values.update(span_ns=90000, held_ns=56000, drain_ns=41000, progress_ns=39000,
                           wait_sum_ns=111000, visits=30, late_visits=26, commits=5, late_commits=5)

    def read(self, mode="on", **changes):
        row = [*self.ordinary.values(), *dict(self.values, **changes).values()]
        return section(row, "immediate-15227", 1024, mode, 200., self.exact)

    def test_held_excludes_wait(self):
        data = self.read()
        self.assertEqual(data["wait_sum"], 111.)
        self.assertEqual(data["held"], 56.)
        self.assertEqual(data["progress"], 39.)
        self.assertEqual(data["other_held"]+data["drain"]+data["outside"], 90.)

    def test_integrity(self):
        for name, value in (("span_ns", 101000), ("held_ns", 91000), ("drain_ns", 60000),
                            ("progress_ns", 42000), ("commits", 6), ("late_visits", 31)):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.read(**{name: value})

    def test_same_binary_off(self):
        with self.assertRaisesRegex(ValueError, "unexpected probe"):
            self.read("off")
        self.values.update(dict.fromkeys(self.values, 0))
        self.assertEqual(self.read("off", span_ns=60000), dict(api=200., span=60.))

    def test_balanced_design(self):
        seq = list(sections.schedule())
        n = len(sections.CELLS)
        self.assertEqual(n, 156)
        self.assertEqual(len(seq), 2496)
        for i in range(0, len(seq), 2*n):
            def spec(x):
                return tuple(x[k] for k in ("name", "layout", "kib", "mode"))
            a = [spec(t) for t in seq[i:i+n]]
            b = [spec(t) for t in seq[i+n:i+2*n]]
            self.assertEqual(set(a), set(sections.CELLS))
            self.assertEqual(b, a[::-1])


if __name__ == "__main__":
    unittest.main()

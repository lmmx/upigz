"""Checks for disjoint timing windows and the matched, unpriced chunk interventions."""
import gzip
import random
import struct
import unittest

import numpy as np

from . import chunk_probe as cp
from .chunk_effect import draws, valid_phase


class ChunkControls(unittest.TestCase):
    def test_same_bytes_and_offsets(self):
        raw = random.Random(71).randbytes(6*cp.MIB)
        for mode in ("immediate", "delayed", "tokens"):
            block = cp.encode(raw, mode)
            self.assertEqual(gzip.decompress(block), raw[:-960])
            for i in range(96):
                offset = 10+65536*i
                final, n, inv = struct.unpack_from("<BHH", block, offset)
                trigger = mode == "immediate" or (mode == "delayed" and i % 4 == 2)
                self.assertEqual((final, n ^ inv, n >= 32768), (0, 65535, trigger))
                last, size, comp = struct.unpack_from("<BHH", block, offset+5+n)
                self.assertEqual((last, size ^ comp, size+n), (int(i == 95), 65535, 65526))

    def test_complete_mirrors(self):
        runs = list(cp.schedule())
        n = len(cp.CELLS)
        self.assertEqual(len(runs), n*cp.BLOCKS)
        self.assertEqual(runs, list(cp.schedule()))
        def order(b):
            return [tuple(r[k] for k in ("name", "layout", "kib", "binary"))
                    for r in runs if r["block"] == b]
        for block in range(0, cp.BLOCKS, 2):
            self.assertEqual(set(order(block)), set(cp.CELLS))
            self.assertEqual(order(block), order(block+1)[::-1])

    def test_stored_prefix(self):
        exact = dict(chunks_kept=6, fp_recoveries=0, direct_c0=1, out_bytes=96*65526)
        row = dict.fromkeys(cp.FIELDS, 0)
        row.update(chunks_kept=6, direct_c0_chunks=1, members=1, spawned_workers_max=3,
                   extinct_by_stored=5, prefix_bytes=10*65526, tail_bytes=86*65526)
        valid_phase("delayed-15227", 1024, list(row.values()), exact)
        with self.assertRaisesRegex(ValueError, "trigger"):
            valid_phase("immediate-15227", 1024, list(row.values()), exact)
        row["prefix_bytes"] += 1
        with self.assertRaisesRegex(ValueError, "output"):
            valid_phase("delayed-15227", 1024, list(row.values()), exact)

    def test_mirrored_draws_preserve_pairs(self):
        n = cp.BLOCKS//2
        idx = np.array([[0]*n, [n-1]*n])
        v = np.repeat(np.arange(1, n+1), 2*cp.VM_TIMED)
        np.testing.assert_array_equal(draws(v, idx), [(n+1)/2, 1, n])
        np.testing.assert_array_equal(draws(v*2, idx)/draws(v, idx), [2, 2, 2])


if __name__ == "__main__":
    unittest.main()

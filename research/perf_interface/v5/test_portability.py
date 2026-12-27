"""Manufactured clocks for the two-host readback. No archived timing is required."""
import math
import unittest
from types import SimpleNamespace

import numpy as np

from .design import CALL, DROP, M0, M3, Cell
from .metrics import Series, ci, paired
from .portability import Samples, compare, contributions, join, portability, transfers
from .uncertainty import A, B

LEFT, RIGHT = (Cell("example", arm, 4, 256, CALL).key for arm in (M3, M0))


def clocks(name, left=(10, 20, 30), right=(20, 40, 60)):
    data = {}
    for key, values in ((LEFT, left), (RIGHT, right)):
        series = Series()
        for i, v in enumerate(values):
            series.add(i, 0, [v])
        data["default", key, False] = series
    return Samples(SimpleNamespace(name=name, matched=True, data=data))


def ratio(host):
    x, y = [host.raw.data["default", k, False] for k in (LEFT, RIGHT)]
    timing = paired(x, y, host.raw.name+"/example/"+CALL)
    return dict(a=LEFT, b=RIGHT, layout="default", id=host.raw.name, group="w3_m3a_vs_m0",
                predicted=1.2, direction=A, called=True, **timing)


def wall(host, forecast, slots, cpu):
    center, draws, _ = host.lookup(LEFT, "default")
    return dict(key=LEFT, layout="default", t=4, corpus="example", boundary=CALL, arm=M3,
                predicted_ns=forecast, observed_ns=center, measured_ci95=ci(draws),
                predicted_busy=slots, counters=dict(cpu_ns=cpu))


class Portability(unittest.TestCase):
    def test_divide_draws(self):
        # The quantiles of y/x differ from simply dividing the two interval limits.
        a, b = np.array([1., 2., 4.]), np.array([2., 4., 4.])
        result = compare((2., a), (4., b), 1.5)
        self.assertEqual(result["measured_i9_over_vm"], 2)
        self.assertEqual([result["ci_lo"], result["ci_hi"]], ci(b/a))
        self.assertTrue(result["forecast_in_measurement_ci"])
        self.assertAlmostEqual(result["log_error"], 100*math.log(.75))

    def test_pair_independent_hosts(self):
        vm, i9 = clocks("vm"), clocks("i9", right=(5, 10, 15))
        a, b = ratio(vm), ratio(i9)
        self.assertEqual([a["resolved"], b["resolved"]], [A, B])
        change, = portability("matched_w3", [a], [b], vm, [i9])
        self.assertEqual(change["measured_i9_over_vm"], .25)
        self.assertEqual([change["ci_lo"], change["ci_hi"]], [.25, .25])
        self.assertTrue(change["observed_flip"] and change["resolved_flip"])
        self.assertFalse(change["forecast_flip"])
        with self.assertRaisesRegex(ValueError, "shared cross-host"):
            list(portability("matched_w3", [a], [a], vm, [vm]))
        with self.assertRaisesRegex(ValueError, "invalid W6"):
            list(portability("matched_waves", [a], [dict(b, producer_verdict="INVALID")], vm, [i9]))

    def test_unresolved(self):
        vm, i9 = clocks("vm"), clocks("i9", right=(9, 16, 55))
        a, b = ratio(vm), ratio(i9)
        self.assertIsNone(b["resolved"])
        result, = portability("matched_w3", [a], [b], vm, [i9])
        self.assertTrue(result["observed_flip"])
        self.assertFalse(result["resolved_both"] or result["resolved_flip"])
        with self.assertRaisesRegex(ValueError, "direction mismatch"):
            i9.checked(dict(b, resolved=B))

    def test_missing_or_broken_clusters(self):
        sample = clocks("vm")
        pair = ratio(sample)
        with self.assertRaisesRegex(ValueError, "inconsistent readback"):
            sample.checked(dict(pair, measured_ci95=[1., 1.]))
        with self.assertRaisesRegex(ValueError, "missing matched"):
            sample.checked(dict(pair, layout="jcc32"))
        broken = clocks("vm", right=(20, 40))
        with self.assertRaisesRegex(ValueError, "broken within-host"):
            broken.checked(pair)

    def test_join(self):
        a = dict(a=LEFT, b=RIGHT, layout="default")
        b = dict(a=RIGHT, b=LEFT, layout="default")
        c = dict(a, layout="jcc32")
        self.assertEqual(list(join(iter([a]), iter([b, c, a]))), [(a, a)])
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            list(join([a], [a, a]))

    def test_log_accounting(self):
        vm, i9 = clocks("vm"), clocks("i9", left=(8, 16, 24))
        a, b = wall(vm, 15, 2, 30), wall(i9, 24, 3, 48)
        work, concurrency, release = contributions(a, a)
        self.assertEqual(work, 0.)
        self.assertEqual(release, 0.)
        self.assertAlmostEqual(concurrency, 100*math.log(.75))
        # The inclusive term uses the ratio of multiplicative uplifts.
        plus = dict(a, key=Cell.decode(LEFT).at(DROP).key, predicted_ns=21, observed_ns=25)
        self.assertAlmostEqual(contributions(plus, a)[2], 100*math.log(1.4/1.25))
        r, = transfers([a], [b], vm, i9)
        self.assertEqual(r["transfer_error_pct"], 100)
        self.assertTrue(r["opposed"] and r["transfer_larger"])
        self.assertAlmostEqual(r["log_error"], 100*math.log(2))
        self.assertAlmostEqual(r["work_log"]+r["concurrency_log"]+r["release_log"], r["log_error"])
        with self.assertRaisesRegex(ValueError, "unmatched hardware"):
            list(transfers([a], [], vm, i9))


if __name__ == "__main__":
    unittest.main()

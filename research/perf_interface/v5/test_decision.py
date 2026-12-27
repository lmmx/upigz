"""Ties, ranking, regret and two direct wins, with invented rate ratios."""
import unittest

from .decision import ARMS, association, cost, layout_changes, loss, top, tournaments
from .design import M3, STREAM, W6, Cell
from .uncertainty import A, ABSTAIN, B


class DecisionTests(unittest.TestCase):
    def test_cost(self):
        self.assertIsNone(loss(ABSTAIN, .5))
        self.assertEqual(loss(B, 1.125), 12.5)
        self.assertEqual(loss(A, .5), 100.)
        self.assertEqual(loss(A, 1.5), 0.)
        self.assertIsNone(cost([None, None])["mean_extra_pct"])

    def test_ordering(self):
        pairs = [dict(corpus=str(i), observed=x, predicted=y) for i, (x, y) in
                 enumerate(((1., 3.), (2., 2.), (2., 2.), (3., 1.)))]
        a = association(pairs, "sort")
        self.assertEqual(a["rho"], -1.)
        self.assertEqual(a["corpus_ci95"], [-1., -1.])
        self.assertGreater(a["defined_resamples"], 3000)
        self.assertIsNone(association([{**p, "predicted": 1.} for p in pairs], "ties")["rho"])

    def test_layout(self):
        same = dict(id="x", called=False, verdict=ABSTAIN, observed_direction=A, resolved=A)
        pairs = [dict(same, layout="default"), dict(same, layout="jcc32", observed_direction=B, resolved=B)]
        self.assertEqual(layout_changes(pairs), dict(pairs=1, both_resolved=1, sign_changes=1,
                                                    called_sign_changes=0, resolved_reversals=1))

    def test_top(self):
        a, b, c = [Cell("file", k, 4, 256, STREAM) for k in ARMS]
        rows = [dict(key=x.key, layout="J", observed_ns=y, predicted_ns=z)
                for x, y, z in ((a, 10, 12), (b, 11, 11), (c, 12, 10))]
        pairs = [dict(family="stream_triangle", a=x.key, b=y.key, layout="J", verdict=v,
                      called=v != ABSTAIN, direction=B, observed_direction=A, resolved=A, forced_hit=False,
                      hit=None if v == ABSTAIN else False) for x, y, v in ((a, b, B), (a, c, B), (b, c, ABSTAIN))]
        r = list(tournaments(rows, pairs))
        self.assertEqual(r[0]["resolved_winner"], M3)
        self.assertEqual(r[0]["forced"]["winner"], W6)
        self.assertIsNone(r[0]["called"]["winner"])
        self.assertIsNone(top(r, "called")["accuracy"])
        pairs[2].update(verdict=B, called=True, hit=False)
        r = list(tournaments(rows, pairs))
        self.assertAlmostEqual(top(r, "called")["cost"]["max_extra_pct"], 20.)
        self.assertEqual(top(r, "called")["accuracy"], 0)
        with self.assertRaises(ValueError):
            list(tournaments(rows, pairs[:2]))


if __name__ == "__main__":
    unittest.main()

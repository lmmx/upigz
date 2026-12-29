"""bench/i9_qual_verdict.py against made-up summaries: python3 bench/test_i9_qual_verdict.py"""

import unittest

from i9_qual_verdict import outcome


def track(cells, overall="VALID_PASS", aa=True):
    comparisons = []
    for corpus, threads, gm in cells:
        primary = corpus.startswith("wd-")
        if gm < 1:
            verdict = "GAIN_BEYOND_NOISE"
        elif primary:
            verdict = "WITHIN_NOISE"
        else:
            verdict = "OK_LE_5PCT" if gm <= 1.05 else "NEEDS_2X_PRIMARY_GAIN_5_TO_10PCT"
        comparisons.append({"corpus": corpus, "threads": threads, "gm": gm, "verdict": verdict,
                            "class": "primary" if primary else "secondary"})
    return {"overall": overall, "aa_gate_pass": aa, "comparisons": comparisons}


GOOD = [("wd-256", 10, 0.8), ("wd-64", 10, 0.85), ("source", 10, 1.02)]


class Verdict(unittest.TestCase):
    def test_pass(self):
        self.assertTrue(outcome(track(GOOD), track(GOOD)).startswith("VALID: Track B's registered rule: PASS."))

    def test_either_tracks_aa_failure_is_invalid(self):
        bad = track(GOOD, "INVALID_AA_NOISE_GATE", aa=False)
        self.assertTrue(outcome(bad, track(GOOD)).startswith("INVALID: "))
        self.assertTrue(outcome(track(GOOD), bad).startswith("INVALID: "))

    def test_a_gain_at_one_thread_only_fails(self):
        self.assertIn("rule: FAIL (no Wikidata gain", outcome(track([("wd-256", 1, 0.8), ("wd-256", 10, 1.0)]), track(GOOD)))

    def test_the_twice_the_loss_rule_uses_the_smaller_gain(self):
        # 8% needs 16%: the smaller slice's 15% is not enough, 17% is
        self.assertIn("rule: FAIL (source at 10", outcome(track(GOOD + [("source", 10, 1.08)]), track(GOOD)))
        ok = [("wd-256", 10, 0.8), ("wd-64", 10, 0.83), ("source", 10, 1.08)]
        self.assertIn("rule: PASS", outcome(track(ok), track(GOOD)))

    def test_an_analyzer_failure_fails(self):
        self.assertIn("rule: FAIL (VALID_FAIL_PRIMARY_LOSS)", outcome(track(GOOD, "VALID_FAIL_PRIMARY_LOSS"), track(GOOD)))


if __name__ == "__main__":
    unittest.main()

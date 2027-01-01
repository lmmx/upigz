"""Apply published counter observations and explicit price sensitivities to alternate turn decisions."""

import json
from pathlib import Path

from screen import need

DATA = Path(__file__).parent / "data"


def price():
    """Leave speculative slots and recovery cycles distinct. No fit and no transfer of VM speeds."""
    hw = json.loads((DATA / "i9-read.json").read_text())
    rows = [dict(zip(hw["columns"], row, strict=True)) for row in hw["rows"]]
    census = json.loads((DATA / "c8-decisions.json").read_text())
    for f in ("wd-256", "silesia"):
        d = census[f]

        def misses(*keys):
            return sum(d[k][3] for k in keys)

        ref = misses("first", "second", "third")
        plain = d["none"][1]
        only_one = d["one"][1]
        steps = d["first"][0]
        print(f, "original proxy", ref, "turns", steps)
        print(
            "first split by previous count",
            misses("after_none", "after_one", "after_two", "after_three"),
            "vs",
            misses("first"),
        )
        for scheme, other, extra, stores in [
            (
                "second and third after first",
                misses("first", "second_and_third_given_first"),
                only_one,
                only_one,
            ),
            ("first two", misses("first_and_second", "third"), plain, plain),
            (
                "all three",
                misses("first_and_second_and_third"),
                2 * plain + only_one,
                2 * plain + only_one,
            ),
        ]:
            saved = ref - other
            print(
                scheme,
                "proxy avoided",
                saved,
                "additional roots",
                extra,
                "extra speculative bytes across both destinations",
                3 * stores,
            )
            if scheme == "all three":
                need(extra == 2 * steps - d["first"][1] - d["second"][1], f)
            # Service figures in ms. Different prices for a redundant L1 access and
            # everything else per turn (selection, extra writes, folding the test).
            for per_miss, per_lookup, per_turn in [
                (2.0, 1.5, 0.65),
                (4.0, 0.75, 0.35),
                (5.0, 0.4, 0.20),
            ]:
                print(
                    " ",
                    per_miss,
                    per_lookup,
                    per_turn,
                    "net ms",
                    round((saved * per_miss - extra * per_lookup - steps * per_turn) / 1e6, 3),
                )
            for r in rows:
                if r["file"] != f or r["stage"] != "pass1" or r["workers"] < 10:
                    continue
                frac = saved / r["median_branch_misses"]
                upper = frac * r["bad_slots"]
                recovery = frac * r["recovery_cycles"] / r["median_cycles"]
                print(
                    " ",
                    r["contract"],
                    r["workers"],
                    "gross % of pass proxy (recovery, bad slots)",
                    round(recovery * 100, 2),
                    round(upper * 100, 2),
                    "bad slots x wall share %",
                    round(upper * r["wall_share"] * 100, 2),
                )


if __name__ == "__main__":
    price()

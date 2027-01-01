"""Price logical group traffic and extra direction changes. No processor counter inference."""

import json
from pathlib import Path
import sys
from screen import need


def price(path):
    """Compare alternatives at three explicit effective service rates."""
    data = json.loads(path.read_text())
    print(
        "File first_symbols copied_MB saved_MB delta_tests delta_two_bit_errors net_ms_50 net_ms_100 net_ms_200"
    )
    for name in ("wd-256", "silesia"):
        p = data[name]
        need(data["widths"][3] == 64, "reference")
        need(p["loop3"][0] == p["branch19"] and p["loop3"][1] == p["branch22"], "64 counters")
        need(p["loop1"][0] == p["branch17"] and p["loop1"][1] == p["branch21"], "32 counters")
        for i, k in enumerate(data["widths"]):
            copied = 2 * p["symbols"][i]
            saved = 2 * p["symbols"][3] - copied
            delta = [
                sum(r[j] for r in p[f"loop{i}"]) - sum(r[j] for r in p["loop3"]) for j in (0, 3)
            ]

            def milliseconds(rate):
                return (saved / rate - delta[0] * 0.15 - 4 * delta[1]) / 1e6

            print(
                name,
                k,
                round(copied / 1e6, 3),
                round(saved / 1e6, 3),
                *delta,
                *(round(milliseconds(rate), 3) for rate in (50, 100, 200)),
            )


if __name__ == "__main__":
    price(Path(sys.argv[1]))

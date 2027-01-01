"""Price dispatch, guarded table construction and eliminated dependent operations separately."""

import json
from pathlib import Path
from joint_mix import EVENTS, FALLBACK, GATES, SHAPES
from screen import need

DATA = Path(__file__).parent / "data"


def prices():
    """Apply explicit sensitivities, with the complete prefix and bounded cases kept apart."""
    data = json.loads((DATA / "c8-joint-mix.json").read_text())
    inputs = json.loads((DATA / "i9-prices.json").read_text())
    need(data["ids"] == json.loads((DATA / "c8-prefix-mix.json").read_text())["ids"], "source")
    print(*data["ids"])
    for f in ("wd-256", "silesia"):
        d = data[f]
        total = d["near"][0]
        ref = sum(d[k][3] for k in FALLBACK)
        print(
            f,
            "matches",
            total,
            "baseline proxy",
            ref,
            "command ns",
            round(inputs["prices"]["pass1_command_ns"], 3),
        )
        print(
            "shape gate blocks slots(M) length(M) fits(M) tested(M) hits(M) new misses(M) increase(M) central build(ms) net service ms (low / central / high) break-even ns/hit"
        )
        for shape in SHAPES:
            for g in GATES:
                a = {k: d[f"{shape}_{g}_{k}"] for k in EVENTS}
                blocks, used = a["blocks"][:2]
                slots = 2048 * used
                lengths, fits = a["length_slots"][:2]
                dispatch, hits = a["fast"][:2]
                misses = sum(a[k][3] for k in EVENTS[2:])
                delta = misses - ref
                extra = shape != "complete"
                # Total average cost to decide the gate per block, then scan selected
                # roots and process lengths. Include fallback/flag test for every
                # participating match. Unchanged matched byte count and remaining work.
                vals = []
                for saving, scan, project, probe, miss in [
                    (1.2, 0.5, 2, 0.25, 5),
                    (2.0, 0.25, 1.25, 0.15, 4),
                    (3.0, 0.12, 0.75, 0.08, 2),
                ]:
                    build = (100 * blocks if g else 0) + scan * slots + project * lengths
                    cost = build + probe * dispatch + miss * delta
                    vals.append((hits * (saving + (0.65 if extra else 0)) - cost) / 1e6)
                    if saving == 2:
                        mid = build / 1e6
                        needed = round(cost / hits, 3) if hits else "none"
                print(
                    shape,
                    g,
                    used,
                    *[
                        round(k / 1e6, 3)
                        for k in (slots, lengths, fits, dispatch, hits, misses, delta)
                    ],
                    round(mid, 3),
                    *[round(v, 3) for v in vals],
                    needed,
                )


if __name__ == "__main__":
    prices()

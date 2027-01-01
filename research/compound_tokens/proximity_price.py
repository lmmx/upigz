"""Price moving the C10 split checks off most turns. Measure scale, no PMU or wall inference."""

import json
from pathlib import Path
from screen import CORPORA, need

DATA = Path(__file__).resolve().parent / "data"


def record(f):
    """Read the pinned diagnostic for one arm."""
    return json.loads((DATA / (f + ".json")).read_text())


def show():
    """Conservative count of original decision sites. Count the extra C3 turns as a signed cost."""
    c3, c10, ordinary, strict = map(record, ["turns", "c10-joins", "c3-near", "c10-near"])
    need(c3["ids"] == ordinary["ids"] and c10["ids"] == strict["ids"], "identity")
    for f in CORPORA:
        a, b, old, new = c3[f], c10[f], ordinary[f], strict[f]
        j = ["pure_first", "second_pure", "pair_23", "third_single_code", "simple_or_joined"]
        prior = sum(a["branch" + str(i)][3] for i in range(3))
        current = sum(b[k][3] for k in j)
        need(a["branch0"][0] == old["near_either"][0], "old turns")
        need(b["pure_first"][0] == new["near_either"][0], "new turns")
        need(new["partial_run_start"][1] == 0 and new["length_3_leading"][1] == 0, "boundary")
        for label, r in [("c3", old), ("c10", new)]:
            need(
                r["near_either"][1] == sum(r[k][1] for k in ["last_four", "short_input"]), "overlap"
            )
            need(
                r["turn_at_batch_end"][1]
                == sum(r["over_after_" + k][1] for k in ["pure", "sub", "match", "eob"]),
                "exit",
            )
            print(
                f,
                label,
                "turns",
                r["near_either"][0],
                "near",
                r["near_either"][1],
                "partial near",
                r["near_with_partial_run"][1],
                "batches",
                r["turn_at_batch_end"][0],
                "secondary",
                r["sub_lit"][0],
            )
        extra = (a["branch0"][0] - b["pure_first"][0]) / 1e6
        saved = b["third_single_code"][1] * 0.85 / 1e6
        guard = (
            old["turn_at_batch_end"][0] * 12 + old["sub_lit"][0] * 2 + old["near_either"][1] * 120
        ) / 1e6
        print(
            f,
            "miss proxy c3 c10",
            prior,
            current,
            "third width ms",
            round(saved, 3),
            "debit ms",
            round(guard, 3),
        )
        for ns in [1, 2, 4]:
            print(
                "  ns/proxy",
                ns,
                "service ms at 0.8/1.2/2.0 ns per extra turn",
                *[
                    round((current - prior) * ns / 1e6 + saved - guard - extra * p, 3)
                    for p in (0.8, 1.2, 2.0)
                ],
            )


if __name__ == "__main__":
    show()

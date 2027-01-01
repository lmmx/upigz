"""Price possible joins on the original three-symbol turns, without changing a decode."""

import json
from pathlib import Path
from screen import CORPORA, need

DATA = Path(__file__).resolve().parent / "data"


def show():
    """Display gross, table and split costs separately. No wall-time sum."""
    mix = json.loads((DATA / "c8-joins.json").read_text())
    old = json.loads((DATA / "c8-mix.json").read_text())
    need(old["ids"] == mix["ids"] and old["columns"] == mix["columns"], "different source")
    table = (DATA / "table-cost.txt").read_text().splitlines()
    print(*mix["ids"])
    print(
        "file pure leading split third length_in_root lookup_ms fold_ms builder_ms always_ms selective_ms conditional_misses baseline_misses"
    )
    for i, f in enumerate(CORPORA):
        data = mix[f]
        need(all(data[k] == v for k, v in old[f].items()), "earlier census")

        def hits(k):
            return data[k][1]

        pure = hits("pair_12") + hits("pair_23_after_single")
        leading = hits("leading_1") + hits("leading_2_after_single")
        split = hits("third_pair_boundary") + hits("third_length_boundary")
        third = hits("third_needed")
        lengths = hits("length_and_extra_in_root")
        need(split + hits("third_standalone") == third, "split")
        line = table[i].split()
        need(line[0] == f, "table cost")
        build = (int(line[-1]) - int(line[-2])) / 1e6
        old_misses = sum(data["lit" + str(n)][3] for n in (1, 2, 3))
        # Uniform third-literal width lookup or a branch on whether a split is required.
        misses = data["third_standalone"][3]
        lookup = (pure + leading) * [2.8, 2.5][i] / 1e6
        folded = lengths * 0.70 / 1e6
        always = 0.85 * third / 1e6
        selective = (0.85 * split + 0.15 * third + 4 * misses) / 1e6
        print(
            f,
            pure,
            leading,
            split,
            third,
            lengths,
            *(round(x, 3) for x in (lookup, folded, build, always, selective)),
            misses,
            old_misses,
        )
        for charge in (0, 1, 2, 3):
            print(
                "  extra proxy misses in millions",
                charge,
                "net service ms",
                round(lookup + folded - build - always - 4 * charge, 3),
            )


if __name__ == "__main__":
    show()

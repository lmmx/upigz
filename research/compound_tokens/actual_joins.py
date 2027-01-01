"""Record realized joins, split widths and refills in the exact-turn decoder outside timing."""

import argparse
import json
from pathlib import Path
import tempfile

from exposure import change
from rootmix import stages_with_counters
from screen import need

COLUMNS = """
pure_first pair_12 second_pure pair_23 third_single_code third_pair third_length
simple_or_joined leading_1 leading_2 dist_sub refill_39 one_literal_before_length
two_literals_before_length length_and_extra_in_root at_two pure_after_two
""".split()


def instrument(tok):
    """Only observe the already-computed decision. No tables or source positions are changed."""
    for mark, code in [
        ("            // Preserve the original three-literal turn,", "record(0,e&LIT!=0);"),
        (
            "                if o == WINDOW + 1 && e & LIT != 0 {",
            """
            record(1,o==WINDOW+2);
            record(2,o==WINDOW+1 && e&LIT!=0);
        """,
        ),
        ("                    if o == WINDOW + 3 {", "record(3,o==WINDOW+3);"),
        (
            "                // Slot three may itself be a pair or a literal joined to",
            """
            record(15,o==WINDOW+2);
            if o==WINDOW+2 {record(16,e&LIT!=0);}
            record(4,e&LIT!=0 || (o==WINDOW+2 && e&(EXC|256)==256));
        """,
        ),
        (
            "                    debug_assert_eq!(o, WINDOW + 2);",
            """
            record(5,e&LIT!=0 && e&512!=0);
            record(6,e&LIT==0);
        """,
        ),
        (
            "            let mut saved = bb;\n            consume!(e);",
            """
            let simple=e&EXC==0;
            record(7,simple);
            record(8,simple && e&256!=0 && o==WINDOW);
            record(9,simple && e&256!=0 && o==WINDOW+1);
        """,
        ),
        (
            "            let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {",
            """
            record(10,dist[(bb&DM)as usize]&EXC!=0);
            record(11,bc&255<39);
            record(12,o==WINDOW+1);
            record(13,o==WINDOW+2);
            record(14,simple);
            assert!(o<=WINDOW+2);
        """,
        ),
    ]:
        change(tok, mark, code + mark)


def verify(f, data):
    """Compare identical logical sequences. Eligibility in the original census can be an overcount."""
    c = json.loads((Path(__file__).parent / "data/c8-joins.json").read_text())[f]
    need(data["pure_first"][0] == c["lit1"][0], f + " turns")
    for k in COLUMNS[10:14]:
        need(data[k] == c[k], (f, k, data[k], c[k]))
    need(data["pair_23"][1] + data["third_single_code"][1] == c["lit3"][1], f + " triples")
    need(data["simple_or_joined"][1] == data["length_and_extra_in_root"][1], f + " lengths")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        stages_with_counters(a.work.resolve(), Path(tmp), a.arm, COLUMNS, instrument, verify)

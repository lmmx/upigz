"""Count alternative literal decisions on the unchanged C8 turn stream."""

import json
from pathlib import Path
import sys
import tempfile
from exposure import change
from rootmix import stages_with_counters
from screen import need

NAMES = """
first second third first_and_second first_and_second_and_third
second_and_third_given_first none one two
after_none after_one after_two after_three
first_or_secondary first_and_second_or_secondary
""".split()

# Inspect, do not consume. Three 11-bit roots are within the starting 56 bits.
TURN = r"""
    {
        let mut probe=bb;
        let mut n=0;
        let mut root=e;
        while n<3 && root&LIT!=0 {
            n+=1;
            probe>>=root&63;
            root=lit[(probe&LM) as usize];
        }
        record(0,n>=1);
        if n>=1 {record(1,n>=2);}
        if n>=2 {record(2,n>=3);}
        record(3,n>=2);
        record(4,n>=3);
        if n>=1 {record(5,n>=3);}
        record(6,n==0);
        record(7,n==1);
        record(8,n==2);
        record(9+previous,n>=1);
        previous=n;
        record(13,n>=1 || (e&SUB)!=0);
        record(14,n>=2 || (root&SUB)!=0);
    }
"""


def inspect(work, tmp):
    """Use private recorded turn decisions. Require the original #100 counts and checked output."""
    prior = json.loads((Path(__file__).parent / "data/c8-mix.json").read_text())

    def instrument(tok):
        old = "        let stop = 'batch: loop {"
        change(tok, old, "let mut previous=0usize;\n" + old)
        old = "            let mut saved = bb;\n            consume!(e);"
        change(tok, old, TURN + old)

    def verify(f, data):
        for i, key in enumerate(NAMES[:3]):
            need(data[key] == prior[f]["lit" + str(i + 1)], key)
        for j, k in [(1, "first_and_second"), (2, "first_and_second_and_third")]:
            need(data[k][0] == data["first"][0] and data[k][1] == data[NAMES[j]][1], k)
        need(
            sum(data["after_" + s][0] for s in ["none", "one", "two", "three"]) == data["first"][0],
            "transitions",
        )

    stages_with_counters(work, tmp, "c8", NAMES, instrument, verify)


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        inspect(work, Path(tmp))

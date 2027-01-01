"""Count complete three-literal and length plus distance prefixes in unmodified C8 turns."""

import json
from pathlib import Path
import sys
import tempfile
from exposure import change
from rootmix import stages_with_counters
from screen import need

NAMES = ["triple", "equal_width", "matches", "primary_match"]
NAMES += [
    stem + str(width)
    for stem in ["triple_", "length_dist_", "length_dist_extra_"]
    for width in range(11, 17)
]
PEEK = r"""
    {
        let mut v=bb;
        let mut widths=[0u32;3];
        let mut n=0;
        for slot in &mut widths {
            let a=lit[(v&LM) as usize];
            if a&LIT==0 {break;}
            *slot=a&255;
            n+=1;
            v >>= *slot;
        }
        let [a,b,c]=widths;
        record(0,n==3);
        if n==3 { record(1,a==b && b==c); }
        for w in 11..=16 {record(4+w-11,n==3 && a+b+c<=w as u32);}
    }
"""
MATCH = r"""
    record(2,true);
    let main=original && d&EXC==0;
    record(3,main);
    for w in 11..=16 {
        record(10+w-11, main && (e&255)+((d>>8)&15)<=w as u32);
        record(16+w-11, main && (e&255)+(d&255)<=w as u32);
    }
"""


def count(work, root):
    """Inspect only symbols and sufficient prefix widths on both checked stage traces."""

    def instrument(tok):
        for old, add in [
            ("            let mut saved = bb;\n            consume!(e);", PEEK),
            (
                "            if e & EXC != 0 {\n                if e & SUB == 0 {",
                "let original=e&EXC==0;\n",
            ),
            ("            if d & EXC != 0 {\n                if d & SUB == 0 {", MATCH),
        ]:
            change(tok, old, add + old)

    def verify(f, data):
        prior = json.loads((Path(__file__).parent / "data/c8-decisions.json").read_text())[f]
        need(data["triple"] == prior["first_and_second_and_third"], f)
        need(
            data["matches"][0]
            == json.loads((Path(__file__).parent / "data/c8-mix.json").read_text())[f]["dist_sub"][
                0
            ],
            f,
        )

    stages_with_counters(work, root, "c8", NAMES, instrument, verify)


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        count(work, Path(tmp))

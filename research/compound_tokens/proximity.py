"""Observe where the C3 and C10 grouped turns could affect a storage decision."""

import argparse
import tempfile
from pathlib import Path
from exposure import change
from rootmix import stages_with_counters
from screen import need

COLUMNS = """
last_four last_eight short_input near_either near_with_partial_run
partial_run_start third_or_fourth_slot skip_into_margin
length_3_leading sub_lit match_past_limit turn_at_batch_end
batch_with_partial_run over_after_pure over_after_sub over_after_match over_after_eob
""".split()

BEFORE = """
    let limit=REWIND_AT-WINDOW;
    let near=x+4>=limit || inp.len()<48;
    record(0,x+4>=limit);
    record(1,x+8>=limit);
    record(2,inp.len()<48);
    record(3,near);
    record(4,near && phase!=0);
    record(5,phase!=0);
"""

PURE = """
    phase=(phase+o-WINDOW)%3;
    record(6,o>=WINDOW+3);
    record(7,!near && x+o-WINDOW>=limit);
    record(13,x+o-WINDOW>=limit);
"""

MATCH = """
    record(8,o>=WINDOW+3);
    record(10,x+o-WINDOW+len>=limit && x+o-WINDOW>=limit);
    record(15,x+o-WINDOW+len>=limit);
    phase=0;
"""

SUB = """
    record(9,true);
    record(14,x+o-WINDOW>=limit);
    phase=0;
"""


def probe(arm):
    """Keep a separate residue of consecutive ordinary literals, reset even on secondary literals."""

    def instrument(tok):
        with tok.open("a") as f:
            print(
                "thread_local!{static P:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}",
                file=f,
            )
        for mark, code in [
            ("        let mut out = Batch {", "P.set(0);"),
            ("        let Batch { lits, cmds } = out;", "let mut phase=P.get();"),
            ("            let buf = &mut history[x..x + WINDOW + LIN_OUT_MARGIN];", BEFORE),
            ("                        x += o - WINDOW;\n                        continue;", SUB),
            (
                "                    x += o - WINDOW;\n                    break 'batch Ok(Stop::End);",
                "record(16,x+o-WINDOW>=limit);",
            ),
            ("            super::replay::copy_groups::<u16, 16>(buf, o, len, dst);", MATCH),
            (
                "        b.pos = b.inp.len() - inp.len();",
                "record(11,x>=REWIND_AT-WINDOW);record(12,phase!=0);P.set(phase);",
            ),
        ]:
            change(tok, mark, code + mark)
        if arm == "c3":
            mark = "                    pair!(second);"
            change(tok, mark, mark + PURE)
        elif arm == "c10":
            mark = "                        x += 3;\n                        continue;"
            change(tok, mark, PURE + mark)
            mark = "                    x += 3;\n                    continue;"
            change(tok, mark, PURE.replace("o-WINDOW", "3").replace("o>=WINDOW+3", "true") + mark)
        else:
            raise ValueError(arm)

    return instrument


def verify(f, data):
    """At most four literals can be consecutive in one turn. Secondary and match terms are separate."""
    need(data["last_four"][1] <= data["last_eight"][1], f)
    need(data["near_with_partial_run"][1] <= data["near_either"][1], f)
    need(data["skip_into_margin"][1] == 0, f)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm", choices=["c3", "c10"])
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        stages_with_counters(a.work.resolve(), Path(tmp), a.arm, COLUMNS, probe(a.arm), verify)

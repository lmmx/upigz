"""Count boundary repairs and check the batch residue against a per-turn oracle on S11 / C11."""

import argparse
import tempfile
from pathlib import Path
from exposure import change
from rootmix import stages_with_counters
from screen import need

COLUMNS = """
exact_turns exact_batches exact_history exact_short
resume_one resume_two fast_crosses over_on_prefix
pure_with_residue secondary_literal match_three_leading exact_secondary
more_with_residue match_last secondary_last any_match
""".split()


def instrument(tok):
    """Track every turn in a private copy. No production changes."""
    with tok.open("a") as f:
        print(
            "thread_local!{static P:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}",
            file=f,
        )
    for mark, code in [
        ("        let mut phase = 0;", "P.set(0);"),
        (
            "            let buf = &mut history[x..x + WINDOW + LIN_OUT_MARGIN];",
            """
            record(0,EXACT);
            if !EXACT {assert!(x+4<REWIND_AT-WINDOW && inp.len()>=48);}
        """,
        ),
        ("                        pair!(second);\n                        x += o - WINDOW;", None),
        (
            "                        if !EXACT {\n                            *after_sub",
            "record(11,EXACT);",
        ),
        ("                            *after_sub = (lp, cp);", "P.set(0); record(9,true);"),
        (
            "            super::replay::copy_groups::<u16, 16>(buf, o, len, dst);",
            """
            if !EXACT {
                record(6,x+o-WINDOW+len>=REWIND_AT-WINDOW);
                record(7,x+o-WINDOW>=REWIND_AT-WINDOW);
                record(10,o==WINDOW+3);
                P.set(0);
            }
            record(15,EXACT);
        """,
        ),
        (
            "            let (stop, lp, cp, run) = if near {",
            """
            assert_eq!(phase,P.get());
            record(1,near);
            if near {
                record(2,ring.o>=rewind_at-4);
                record(3,b.inp.len()-b.pos<48);
                record(4,phase==1);
                record(5,phase==2);
                P.set(0);
            }
        """,
        ),
        (
            "            // Pool admission on a failed parse",
            """
            if matches!(&stop,Ok(Stop::More)) {
                record(12,phase!=0);
                assert_eq!(phase,P.get());
                if !near {
                    record(13,cp>out.after_sub.1);
                    record(14,cp==out.after_sub.1 && out.after_sub.0!=0);
                }
            }
        """,
        ),
    ]:
        if code is None:
            change(
                tok,
                mark,
                mark.replace("x +=", "P.set((P.get()+o-WINDOW)%3);record(8,P.get()!=0);x +="),
            )
        else:
            change(tok, mark, code + mark)


def verify(f, d):
    """Ensure the actual boundary gate contains all near events."""
    need(d["over_on_prefix"][1] == 0 and d["match_three_leading"][1] > 0, f)
    need(d["any_match"][0] == d["fast_crosses"][0] + d["any_match"][1], f)
    need(d["exact_batches"][1] == d["resume_one"][0] == d["resume_two"][0], f)
    need(0 < d["resume_one"][1] + d["resume_two"][1] <= d["exact_batches"][1], f)
    need(d["exact_history"][1] + d["exact_short"][1] >= d["exact_batches"][1], f)
    need(d["secondary_literal"][0] + d["exact_secondary"][1] == d["exact_secondary"][0], f)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arm")
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        stages_with_counters(a.work.resolve(), Path(tmp), a.arm, COLUMNS, instrument, verify)

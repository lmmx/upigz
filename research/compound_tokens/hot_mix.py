"""Count actual occurrences of specified branch routes, separate from measurement builds."""

from pathlib import Path
import json
import sys
import tempfile
from rootmix import stages_with_counters
from exposure import change
from screen import need

NAMES = ["no_lead", "one_lead", "two_lead", "pure", "live0", "live1", "live2", "live3"]
RECORD = r"""
    let original = e & EXC == 0;
    if !original {record(4 + o-WINDOW,true);}
"""
CHECK = r"""
    let qualified=original && bc&255>=39 && d&EXC==0 && lit_run<=MAX_LIT_RUN;
    if original {record(4+o-WINDOW,true);}
"""
END = r"""
    if qualified && dst>=16 && len<=64 && x<REWIND_AT-WINDOW && lp<BATCH && cp<BATCH {
        record(o-WINDOW,true);
    }
"""
PURE = r"""
    record(7,true);
    if x<REWIND_AT-WINDOW && lp<BATCH && cp<BATCH {record(3,true);}
"""


def measure(work, arm, root):
    """Both layouts use the same source. Only match simple paths with no batch or stripe exit."""
    prior = json.loads((Path(__file__).parent / "data/c8-decisions.json").read_text())

    def instrument(tok):
        mark = "            if e & EXC != 0 {\n                if e & SUB == 0 {"
        change(tok, mark, RECORD + mark)
        mark = "            let mut d = dist[(bb & DM) as usize];\n            if d & EXC != 0 {"
        change(tok, mark, mark.replace("];\n", "];\n" + CHECK))
        mark = "            x += o - WINDOW + len;"
        change(tok, mark, mark + END)
        mark = (
            "                        x += o - WINDOW;\n                        continue;"
            if arm == "c8"
            else "                x += 3;\n                continue;"
        )
        change(tok, mark, mark.replace("continue;", PURE + "continue;"))

    def verify(f, data):
        for i, label in enumerate(["none", "one", "two", "first_and_second_and_third"]):
            need(data["live" + str(i)][0] == prior[f][label][1], label)
            need(data[NAMES[i]][0] <= data["live" + str(i)][0], label)

    stages_with_counters(work, root, arm, NAMES, instrument, verify)


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    arm = sys.argv[2]
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        measure(work, arm, Path(tmp))

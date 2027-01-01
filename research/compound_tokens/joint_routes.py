"""Group the same C8 common routes by C13 dispatch and price the corresponding compiled paths."""

from pathlib import Path
import json
import sys
import tempfile
import re

from exposure import change
from hot_mix import NAMES as ROUTES
from joint_mix import RUST
from rootmix import stages_with_counters
from screen import need

DATA = Path(__file__).parent / "data"
GROUPS = ["skipped", "selected_miss", "selected_hit"]
NAMES = [x + "_" + y for x in GROUPS for y in ROUTES[:4]] + ["all_hits"]
SELECT = (
    RUST[RUST.index("    fn scope") : RUST.index("        let mut mask=0;")]
    + r"""
        SELECTED.set(lengths!=0 && counts[2]*5>=lengths*4);
    }
    thread_local! {
        static SELECTED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    }
"""
)
QUALIFY = r"""
    let ordinary=original && bc&255>=39 && d&EXC==0 && lit_run<=MAX_LIT_RUN;
    let hit=selected && scope(e&255,d,len,original)[2];
    record(12,hit);
"""
END = r"""
    if ordinary && dst>=16 && len<=64 && x<REWIND_AT-WINDOW && lp<BATCH && cp<BATCH {
        record((selected as usize+hit as usize)*4+o-WINDOW,true);
    }
"""


def observe(work, root):
    """Check that grouping the original routes preserves their exact totals."""

    def instrument(tok):
        with tok.open("a") as out:
            out.write(SELECT)
        for mark, extra in [
            ("                self.tables_opt(&mut b, t)?;", "population(&self.lit,&self.dist);"),
            ("            let mut o = WINDOW;", "let selected=SELECTED.get();"),
            (
                "                        x += o - WINDOW;",
                "if x<REWIND_AT-WINDOW && lp<BATCH && cp<BATCH {record(3+4*selected as usize,true);}",
            ),
            ("            x += o - WINDOW + len;", END),
        ]:
            # The two pure routes differ in indentation. Include the preceding line break.
            end = (
                "\n                        continue;" if mark.strip() == "x += o - WINDOW;" else ""
            )
            change(tok, "\n" + mark + end, "\n" + mark + extra + end)
        for mark, extra in [
            (
                "            if e & EXC != 0 {\n                if e & SUB == 0 {",
                "let original=e&EXC==0;",
            ),
            ("            if d & EXC != 0 {\n                if d & SUB == 0 {", QUALIFY),
        ]:
            change(tok, mark, extra + "\n" + mark)

    def verify(f, data):
        expected = json.loads((DATA / "c8-hot.json").read_text())[f]
        for k in ROUTES[:4]:
            need(sum(data[g + "_" + k][0] for g in GROUPS) == expected[k][0], k)
        need(
            data["all_hits"][1]
            == json.loads((DATA / "c13-joint-check.json").read_text())[f]["hits"][1],
            f,
        )
        need(data["selected_hit_pure"][0] == 0, "pure turn")

    stages_with_counters(work, root, "c8", NAMES, instrument, verify)


def price(path):
    """Require all pins and leave the uncounted paths out of the totals."""
    freq = json.loads(path.read_text())
    candidate = json.loads((DATA / "c13-joint-check.json").read_text())
    paths = {}
    for row in (DATA / "c13-paths.txt").read_text().splitlines():
        if not row.startswith("lead"):
            group, rev, src, binary, digest = row.split()
            paths[group] = []
            name = "c8" if group == "reference" else "c13"
            need([rev, src] == (freq if name == "c8" else candidate)["ids"], name)
            need(binary == "api-" + name + "-d" and len(bytes.fromhex(digest)) == 32, name)
        else:
            metrics = re.search(r"instructions (\d+) jumps (\d+) stack (\d+)", row)
            paths[group].append(list(map(int, metrics.groups())))

    def total(group, counts):
        return [sum(n * r[i] for r, n in zip(paths[group], counts, strict=True)) for i in range(3)]

    for f in ("wd-256", "silesia"):
        print(
            f,
            "counts by 0/1/2 leads and pure where applicable, instructions jumps rsp references vs C8",
        )
        overall = [0, 0, 0]
        for group in GROUPS:
            counts = [freq[f][group + "_" + k][0] for k in ROUTES[: len(paths[group])]]
            t = total(group, counts)
            ref = total("reference", counts + [0] * (4 - len(counts)))
            diff = [i - j for i, j in zip(t, ref, strict=True)]
            overall = [i + j for i, j in zip(overall, diff, strict=True)]
            print(group, counts, diff)
        print("changed", overall)


if __name__ == "__main__":
    path = Path(sys.argv[1]).resolve()
    if path.is_file():
        price(path)
    else:
        with tempfile.TemporaryDirectory(dir=path) as tmp:
            observe(path, Path(tmp))

"""The competitive page's reader: a receipt is replayed whole or refused, and its figures are the harness's."""

import json
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs/scripts"))
import competition as page  # noqa: E402

RECEIPT = json.loads(page.RECEIPTS.read_text())["receipts"][0]
BLOB = page.git("show", f"{RECEIPT['commit']}:{RECEIPT['bundle']}")
PLAN = json.loads(page.git("show", f"{RECEIPT['head']}:bench/compete/i9.json"))


class Competition(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.files = page.unpack(BLOB, RECEIPT)
        cls.board = page.Board("i9", "0.1.0", page.replay(cls.files, RECEIPT, PLAN))

    def test_figures_are_the_consoles(self):
        """The run printed its own table on the i9. Every ranked figure on the page is one of its rows."""
        said = re.findall(
            r"^(cli|fresh|stream) +(\S+) +(\d+) +([\d.]+) GB/s",
            self.files["console.log"].decode(),
            re.M,
        )
        said = sorted((c, a, int(t), g) for c, a, t, g in said if a != "duplicate")
        got = sorted(
            (c, p["arm"], t, f"{p['gbps'][0]:.3f}")
            for (c, _, t), rows in self.board.cells.items()
            for p in rows
        )
        self.assertEqual(got, said)
        self.assertEqual(len(got), 185)

    def test_every_registered_arm_is_ranked(self):
        for step in PLAN["plan"]:
            for c, roster in step["roster"].items():
                if c in page.CONTRACTS:
                    ranked = {p["arm"] for p in self.board.cells[c, step["file"], 1]}
                    self.assertEqual(ranked, {"upigz", *roster})

    def test_a_changed_receipt_is_refused(self):
        with self.assertRaises(ValueError):
            page.unpack(BLOB[:-1], RECEIPT)
        slower = dict(self.files)
        lines = slower["wd-256-fresh.jsonl"].splitlines()
        row = json.loads(lines[-1])
        row[4] *= 2
        slower["wd-256-fresh.jsonl"] = b"\n".join([*lines[:-1], json.dumps(row).encode()])
        for files, receipt, plan in (
            (slower, RECEIPT, PLAN),
            (self.files, {**RECEIPT, "head": "0" * 40}, PLAN),
            (self.files, {**RECEIPT, "version": "0.1.3"}, PLAN),
            (self.files, RECEIPT, {**PLAN, "bins": {}}),
        ):
            with self.assertRaises(ValueError):
                page.replay(files, receipt, plan)

    def test_leads_need_a_verdict_where_the_control_held(self):
        """Silesia, whole output, 10 workers: highest by 0.4%, which the interval doesn't settle."""
        x = self.board.cell("fresh", "silesia", 10)
        self.assertEqual((x["rank"], x["verdict"], page.tone(x)), (1, "unresolved", "close"))
        self.assertEqual([self.board.tally(t)[0] for t in self.board.workers], [0, 4, 7, 7])

    def test_the_controls_get_the_reports_figures(self):
        """compete.js's rows are the ranked ones, and a one-thread decoder is a reference at every other count."""
        d = page.data(self.board, RECEIPT, self.files)
        self.assertEqual(sum(map(len, d["cells"].values())), 185)
        serial = {x["id"] for x in d["decoders"] if x["serial"]}
        for key, rows in d["cells"].items():
            c, f, t = key.split("|")
            for row, p in zip(rows, self.board.cells[c, f, int(t)], strict=True):
                self.assertEqual((row["a"], row.get("v")), (p["arm"], p.get("verdict")))
                self.assertAlmostEqual(row["cpu"][0] / (p["seconds"] * p["cpus"]), 1, delta=0.02)
            refs = d["refs"].get(key, {})
            self.assertEqual(
                set(refs),
                set() if t == "1" else serial & {r["a"] for r in d["cells"][f"{c}|{f}|1"]},
            )
        # 0.1.0's console table: libdeflate at 1.269 GB/s, upigz at 5.371 with 10 workers
        self.assertAlmostEqual(
            d["refs"]["cli|wd-256|10"]["libdeflate"]["r"][0], 5.371 / 1.269, delta=0.01
        )

    def test_percent(self):
        for x, want in ((0.004, "+0.4%"), (-0.025, "−2%"), (1.233, "+123%"), (-0.41, "−41%")):
            self.assertEqual(page.percent(x), want)


if __name__ == "__main__":
    unittest.main()

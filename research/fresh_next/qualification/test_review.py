"""Adversarial review of a synthetic export. No physical observations or scheduling."""

from collections import Counter
from functools import partial
import gzip
import hashlib
import math
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import ARMS, digest, check_row, old, load, life
from judge import judge, transfer, interval
from ledger import start, check_setup, checked_receipt, verify_batch, witness, final_record
from progress import Cursor, verify_trace, publish
from readback import parse
from rehearse import prefix, stamp, trace

RECORDS = Path(__file__).resolve().parents[1] / "data/receipts"


def read(path):
    """Decode one retained synthetic record."""
    return parse((RECORDS / path).read_bytes())


class Review(unittest.TestCase):
    """Exercise protocol invariants independently of any physical collection."""

    @classmethod
    def setUpClass(cls):
        """Load the artificial archive, reference plan and fixed observation clock."""
        cls.plan = load()
        archive = parse(gzip.decompress((RECORDS / "archive.json.gz").read_bytes()))
        cls.env, cls.pre = archive["machine"], archive["preflight"]
        cls.ev, cls.bs = archive["events"], archive["bundles"]
        cls.st = cls.ev["started"]
        cls.setup = check_setup(cls.plan, cls.st, cls.env, cls.pre)
        cls.now = life.ts(read("witness.json")["at"])
        cls.first = cls.bs[0]
        cls.owner = {p["id"]: p for p in cls.plan["panels"]}

    def reject(self, call, *args, **kwargs):
        """Require an explicit rejection of invalid input."""
        with self.assertRaises((KeyError, TypeError, ValueError)):
            call(*args, **kwargs)

    def run_read(self, ev, bs, *, now=None, flight=None, trusted=None):
        """Submit a synthetic export with a recomputed or deliberately stale witness."""
        return judge(
            self.plan,
            self.env,
            self.pre,
            ev,
            bs,
            now or self.now,
            inflight=flight,
            trusted=witness(ev, flight) if trusted is None else trusted,
        )

    def test_01_registration_and_controls(self):
        """Verify roles, all prior controls and the prohibition on adoption."""
        original = parse(Path(old.PLAN).read_bytes())
        want = Counter((p["corpus"], p["threads"], p["ctrl"]) for p in original["panels"])
        want.update(
            (k, t, f"pay_once_fresh:{t}:1024") for t in (10, 20) for k in ("wd-64", "wd-256")
        )
        self.assertEqual(
            want, Counter((p["corpus"], p["threads"], p["ctrl"]) for p in self.owner.values())
        )
        self.assertEqual(len(want), 26)
        self.assertEqual(self.plan["corpora"], original["corpora"])
        self.assertEqual(
            self.plan["arms"], ["cand-D", "same-D", "ctrl-D", "cand-J", "same-J", "ctrl-J"]
        )
        self.assertFalse(self.plan["dispatch"])
        self.assertFalse(
            life.evidence_matches(
                self.ev["evidence"], self.st, self.plan["recipe"], self.plan["roles"]["candidate"]
            )
        )
        self.assertTrue(
            life.validate_registration(dict(self.plan, purpose="adoption-qualification"))
        )
        for k, v in (
            ("batches", 23),
            ("dispatch", True),
            ("budget_seconds", 14401),
            ("roles", dict(candidate="a" * 40)),
        ):
            self.reject(start, dict(self.plan, **{k: v}), stamp(0), "a" * 40)

    def test_02_independent_grid(self):
        # Independent ordinal construction, without calling schedule, expected or coop.
        """Reconstruct panel and arm order without using the schedule implementation."""
        self.assertEqual(len(self.bs), 24)
        prior = []
        for i, b in enumerate(self.bs):

            def rank(pid):
                return hashlib.sha256(f'[2026122907,{i // 2},"{pid}"]'.encode()).digest()

            order = sorted(self.owner, key=rank, reverse=bool(i % 2))
            if i % 2:
                self.assertEqual(order, prior[::-1])
            prior = order
            warm_order = [ARMS[(i + (pos if i % 12 < 6 else 5 - pos)) % 6] for pos in range(6)]
            self.assertEqual(
                [(p, a) for p in order for a in warm_order],
                [(r["panel"], r["arm"]) for r in b["warmup"]],
            )
            cells = []
            for pid in order:
                p = self.owner[pid]
                t = p["threads"]
                file = self.plan["corpora"][p["corpus"]]["file"]
                # Independent lookup from the N47 schedule table.
                n = (
                    24
                    if pid == "p14"
                    else 12
                    if pid
                    in {
                        "p01",
                        "p02",
                        "p03",
                        "p04",
                        "p06",
                        "p07",
                        "p08",
                        "p09",
                        "p10",
                        "p11",
                        "p22",
                        "p24",
                    }
                    else 6
                )
                counts = Counter()
                for r in range(i * n, (i + 1) * n):
                    for pos in range(6):
                        arm = ARMS[(r + (pos if r % 12 < 6 else 5 - pos)) % 6]
                        cells.append((pid, r, file, t, arm, pos))
                        counts[arm, pos] += 1
                self.assertEqual(counts, Counter({(a, j): n // 6 for a in ARMS for j in range(6)}))
            self.assertEqual(len(cells), 1476)
            self.assertEqual(
                cells,
                [
                    (s["panel"], s["round"], s["file"], s["threads"], s["arm"], s["position"])
                    for s in b["samples"]
                ],
            )
            self.assertEqual(len(b["progress"]), 273)
            self.assertEqual(b["progress"][-1]["completed"], 1476)
            self.assertEqual(len(b["warmup"]), 156)

    def test_03_preflight(self):
        """Reject changed setup records and machine constraints."""
        check = partial(check_setup, self.plan, self.st)
        self.reject(check, self.env, self.pre[:-1])
        self.reject(check, self.env, [self.pre[1]] + self.pre[1:])
        self.reject(check, self.env, [dict(self.pre[0], sha256="0" * 64)] + self.pre[1:])
        for k, v in (
            ("cpus", list(range(10))),
            ("machine", "other"),
            ("thp", "[always] madvise never"),
            ("turbo", 1),
            ("quota", 4),
            ("rustc", "drift"),
            ("files", {}),
            ("boot_id", ""),
            ("executables", dict(D="a" * 64, J="a" * 64)),
            ("crossings", dict(D=19, J=1)),
            ("crossings", dict(D=0, J=0)),
        ):
            with self.subTest(field=k, value=v):
                self.reject(check, dict(self.env, **{k: v}), self.pre)

    def test_04_child_corruption(self):
        """Challenge descriptor, timing, path, load and output validation."""
        row = next(r for r in self.first["samples"] if r["arm"] == "cand-D" and r["panel"] == "p01")
        for k, v in (
            ("api_ms", [float("nan")]),
            ("api_ms", [0]),
            ("drop_ms", False),
            ("cpu_ms", [-1]),
            ("cpu", float("inf")),
            ("cpu", 0.001),
            ("cpu", 2.0),
            ("busy_s", -0.01),
            ("busy_s", 0.01),
            ("others_s", -1.0),
            ("input_sha256", "0" * 64),
            ("file", "other.gz"),
            ("wall", 0.001),
            ("read_ms", 0),
            ("mhz_after", 3999),
            ("package_c", 95),
            ("prespin_ms", 99),
            ("sha256", "0" * 64),
            ("termination", "timeout"),
            ("warm_ms", [5]),
            ("minflt", [-1]),
            ("nivcsw", [False]),
            ("rss_kb", 0),
            ("drop_minflt", True),
            ("drop_cpu_ms", -1),
            ("out_bytes", 0),
            ("hash", "bad"),
            ("threads_actual", 10.0),
            ("err", "child"),
            ("eff_cb", 1024),
            ("spills", 1),
            ("members", 2),
            ("chunks_kept", 1),
            ("fp_recoveries", -1),
            ("path", "serial"),
            ("decoder", "other"),
            ("chunk_requested", 0),
        ):
            with self.subTest(field=k, value=v):
                self.reject(check_row, self.plan, self.owner["p01"], "cand-D", dict(row, **{k: v}))
        for pid, key, value in (
            ("p02", "eff_cb", 192 * 1024),
            ("p11", "chunk_requested", 1024 * 1024),
            ("p25", "threads_actual", True),
            ("p18", "path", "w3_m3a_lin_composed"),
        ):
            row = next(
                r for r in self.first["samples"] if r["arm"] == "ctrl-D" and r["panel"] == pid
            )
            self.reject(check_row, self.plan, self.owner[pid], "ctrl-D", dict(row, **{key: value}))

    def test_05_unit_and_clocks(self):
        """Reject impossible batch order, clocks and resource claims."""
        b = self.first
        s = b["samples"]
        check = partial(verify_batch, self.plan, self.st, self.setup, 0)
        for k, v in (
            ("warmup", b["warmup"][:-1]),
            ("warmup", [b["warmup"][1], b["warmup"][0]] + b["warmup"][2:]),
            ("warmup", [dict(b["warmup"][0], hash="0")] + b["warmup"][1:]),
            ("machine_after", dict(self.env, kernel="updated")),
            ("machine", dict(self.env, boot_id="new")),
            ("copies", dict(b["copies"], **{"same-J": "0" * 64})),
            ("overran", True),
            ("quiet", False),
            ("quiet_probes", []),
            ("quiet_probes", [dict(seconds=30, total=2, peak=0.8)]),
            ("outside", 0.21),
            ("throttle_delta", 1),
            ("active_ended_at", stamp(499)),
            ("effort_seconds", float("inf")),
            ("quiet_seconds", 300),
            ("outside", float("nan")),
            ("completeness", {}),
            ("setup", "0" * 64),
            ("samples", s[:-1]),
            ("samples", s + [s[-1]]),
            ("samples", [s[1]] + s[1:]),
            ("samples", [s[1], s[0]] + s[2:]),
            ("samples", [dict(s[0], position=False)] + s[1:]),
        ):
            with self.subTest(field=k):
                self.reject(check, dict(b, **{k: v}))
        self.reject(check, dict(b, effort_seconds=901, active_ended_at=stamp(901)))
        self.reject(check, dict(b, effort_seconds=200, active_ended_at=stamp(200)))

    def test_06_trace_durability(self):
        """Challenge cursor sequencing, persistence and single-publication behavior."""
        tr = self.first["progress"]
        check = partial(
            verify_trace, self.plan, self.st, 0, self.st, until=self.now, bundle=self.first
        )
        for t in (
            [],
            tr[1:],
            tr[:-1],
            tr[:8] + tr[9:],
            tr[:7] + tr[6:],
            [dict(tr[0], resumable=True)] + tr[1:],
            tr[:-1] + [dict(tr[-1], last=None)],
        ):
            self.reject(check, t)
        c = Cursor(self.plan, self.st, 0, self.st, stamp(0))
        self.reject(c.advance, "warming", 6, 0, stamp(0))
        c.advance("opened", 0, 0, stamp(0))
        self.reject(c.advance, "running", 0, 6, stamp(0))
        self.reject(c.advance, "warming", 12, 0, stamp(0))
        c.advance("warming", 6, 0, stamp(2))
        self.reject(c.advance, "warming", 12, 0, stamp(1))
        c.advance("interrupted", 8, 0, stamp(3))
        self.reject(c.advance, "warming", 14, 0, stamp(4))
        self.reject(Cursor, self.plan, self.st, 0, self.st, stamp(30))
        self.reject(Cursor, self.plan, self.st, 1, self.ev["batch-0001"], stamp(1200))
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "opened.json"
            publish(p, tr[0])
            with self.assertRaises(FileExistsError):
                publish(p, tr[1])
            self.assertEqual(parse(p.read_bytes()), tr[0])
            self.assertEqual(list(Path(tmp).iterdir()), [p])

    def test_07_restart_and_spent(self):
        """Check stale evidence, recovery and suspension with no interim results."""
        ev = prefix(self.ev, 1)
        bs = self.bs[:1]
        for view, now, state, n in (
            (ev, life.ts(stamp(550)), "yielded", 1),
            (ev, self.now, "stalled", 1),
            (
                dict(ev, ended=dict(attempt=self.st["attempt"], exit=137)),
                self.now,
                "recovery-required",
                None,
            ),
            (
                dict(ev, suspended=dict(attempt=self.st["attempt"], reason="held")),
                self.now,
                "suspended",
                None,
            ),
            (
                dict(ev, suspended=dict(attempt=self.st["attempt"], reason="superseded")),
                self.now,
                "superseded",
                None,
            ),
        ):
            report = self.run_read(view, bs, now=now)
            self.assertEqual(set(report), {"progress"})
            self.assertEqual(report["progress"]["state"], state)
            self.assertEqual(report["progress"]["next_batch"], n)
        for tr in (
            read("interrupted-example.json"),
            self.bs[1]["progress"][:1],
            self.bs[1]["progress"],
        ):
            r = self.run_read(ev, bs, flight=tr)
            self.assertEqual(set(r), {"progress"})
            self.assertEqual(r["progress"]["state"], "recovery-required")
            self.assertIsNone(r["progress"]["next_batch"])
            self.reject(self.run_read, ev, bs, trusted=witness(ev, tr))
        self.reject(self.run_read, ev, bs, trusted=read("witness.json")["sha256"])
        self.reject(self.run_read, ev, bs, now=life.ts(stamp(495)))
        self.reject(judge, self.plan, self.env, self.pre, ev, bs, self.now)
        self.reject(self.run_read, ev, bs, flight=[])

    def test_08_broken_chain(self):
        """Refuse ambiguous, missing or modified receipt and archive sequences."""
        ev = prefix(self.ev, 2)
        bs = self.bs[:2]
        for vv, bb in (
            (ev, bs[:1]),
            (ev, bs[::-1]),
            (ev, bs[:1] * 2),
            (prefix(ev, 1), bs),
            (dict(ev, unknown={"a": 1}), bs),
            (dict(ev, ended={}), bs),
            (dict(ev, started=dict(self.st, pin="a" * 40)), bs),
            (dict(ev, evidence=self.ev["evidence"]), bs),
            ({"started": self.st, "batch-0001": ev["batch-0001"]}, bs[1:]),
        ):
            self.reject(self.run_read, vv, bb)
        for k, v in (
            ("index", 2),
            ("previous", "0" * 64),
            ("total_seconds", 1010),
            ("occupancy_seconds", 500),
            ("archived_at", stamp(1099)),
            ("remaining_seconds", 14400),
            ("completed_processes", 0),
            ("evidence_commit", "wrong"),
            ("sha256", "f" * 64),
            ("completeness", "final"),
        ):
            bad = dict(ev)
            bad["batch-0001"] = dict(ev["batch-0001"], **{k: v})
            self.reject(self.run_read, bad, bs)
        self.reject(final_record, self.st, [ev["batch-0000"]])

    def test_09_budget_and_overlap(self):
        # Keep all clocks and chains coherent while exhausting a per-attempt cap.
        """Exhaust each budget and check both reservation and overrun failures."""
        for wait, span, stop in ((198, 500, 9), (200, 500, 9), (30, 900, 16)):
            prior = []
            for i in range(stop + 1):
                b = dict(
                    self.bs[i],
                    quiet_seconds=wait,
                    quiet_probes=[dict(seconds=2, total=1.6, peak=0.7)] * (wait // 2 - 1)
                    + [dict(seconds=2, total=0.3, peak=0.1)],
                    effort_seconds=span,
                    active_ended_at=stamp(i * span + span),
                    active_started_at=stamp(i * span),
                )
                if i and wait != 198:
                    self.assertEqual(prior[-1]["next_batch"], i if i < stop else None)
                if i == stop and wait != 198:
                    self.reject(Cursor, self.plan, self.st, i, prior[-1], stamp(i * span))
                    break
                c = Cursor(self.plan, self.st, i, prior[-1] if i else self.st, stamp(i * span))
                b["progress"] = [
                    c.advance(
                        r["phase"],
                        r["warmed"],
                        r["completed"],
                        stamp(
                            i * span
                            + (
                                wait + int(0.8 * (r["warmed"] + r["completed"]) / 6)
                                if r["sequence"]
                                else 0
                            )
                        ),
                    )
                    for r in b["progress"]
                ]
                check = partial(
                    checked_receipt,
                    self.plan,
                    self.st,
                    self.setup,
                    prior,
                    b,
                    self.ev[f"batch-{i:04}"]["evidence_commit"],
                    b["active_ended_at"],
                )
                if i == stop:
                    self.reject(check)
                else:
                    prior.append(check()[0])
        self.reject(Cursor, self.plan, self.st, 1, self.ev["batch-0000"], stamp(499))

    def test_archive_occupancy(self):
        """Include verified archive publication in per-unit and total occupancy."""
        rec = self.ev["batch-0000"]
        self.assertEqual(rec["total_seconds"], 520)
        self.assertEqual(rec["effort_seconds"], 500)
        self.assertEqual(rec["remaining_seconds"], 13880)
        self.reject(Cursor, self.plan, self.st, 1, rec, stamp(506))
        partial_receipt = partial(
            checked_receipt, self.plan, self.st, self.setup, [], self.first, rec["evidence_commit"]
        )
        self.reject(partial_receipt, stamp(499))
        self.reject(partial_receipt, stamp(901))

    def test_10_strict_export(self):
        """Reject ambiguous JSON and numeric overflow."""
        for s in ('{"a":1,"a":2}', '{"x":NaN}', '{"x":1e500}', '{"x":-Infinity}', '{"x":1}[]'):
            self.reject(parse, s)

    def test_11_full_and_unpublished(self):
        """Withhold even a complete prefix until the verified evidence record arrives."""
        self.assertEqual(digest(self.bs), read("fixture.json")["grid_sha256"])
        status = self.run_read(prefix(self.ev, 24), self.bs)
        self.assertEqual(set(status), {"progress"})
        self.assertEqual(status["progress"]["state"], "recovery-required")
        report = self.run_read(self.ev, self.bs, trusted=read("witness.json")["sha256"])
        self.assertEqual(digest(report), read("fixture.json")["result_sha256"])
        self.assertEqual(len(report["cells"]), 52)
        self.assertFalse(report["adoption"])
        self.assertEqual(report["scope"], "synthetic")
        for v in report["primary_controls"].values():
            self.assertEqual(sorted(len(x["gains"]) for x in v.values()), [2, 4, 4])
        for v in report["decisions"].values():
            self.assertEqual(v["decision"], "ADVANCE")
            self.assertEqual(len(v["gains"]), 10)
        for r in report["cells"]:
            for a in ("D", "J", "pooled"):
                self.assertAlmostEqual(r["ab"][a][0], 0.9 if r["metric"] == "api" else 9.3 / 10.3)

    def modified(self, change, outside=None):
        """Rebuild a valid chain after changing synthetic costs or outside load."""
        receipts = []
        batches = []
        events = {"started": self.st}
        for i, b in enumerate(self.bs):
            prev = receipts[-1] if i else self.st
            unit = dict(
                b,
                samples=[change(r, i) for r in b["samples"]],
                progress=trace(self.plan, self.st, i, prev),
            )
            if outside:
                unit["outside"] = outside(i)
                for key in ("samples", "warmup"):
                    unit[key] = [
                        dict(
                            s,
                            others_s=s["wall"] * outside(i),
                            busy_s=s["cpu"] + s["wall"] * outside(i),
                        )
                        for s in unit[key]
                    ]
            r, _ = checked_receipt(
                self.plan,
                self.st,
                self.setup,
                receipts,
                unit,
                self.ev[f"batch-{i:04}"]["evidence_commit"],
                self.ev[f"batch-{i:04}"]["archived_at"],
            )
            receipts.append(r)
            batches.append(unit)
            events[f"batch-{i:04}"] = r
        events["evidence"] = final_record(self.st, receipts)
        return self.run_read(events, batches)

    def test_12_no_contrasts_on_aa_failure(self):
        """Withhold every control contrast after bias or imprecision."""

        def bias(r, i):
            if r["panel"] == "p01" and r["arm"] == "same-J":
                return dict(r, api_ms=[9.1])
            if r["panel"] == "p22" and r["arm"] == "same-D":
                return dict(r, api_ms=[4 if i % 2 else 20.25])
            return r

        result = self.modified(bias)
        self.assertEqual(result["result"], "INVALID")
        self.assertIn(("p01", "api", "J"), result["bias"])
        self.assertIn(("p22", "api", "D"), result["imprecise"])
        self.assertTrue(set(result).isdisjoint({"cells", "decisions", "primary_controls"}))
        self.assertEqual(len(result["aa"]), 52)

    def test_13_control_loss_and_release_reversal(self):
        """Keep all controls visible and separate API and drop decisions."""

        def reversal(r, i):
            if r["arm"].startswith("ctrl"):
                return r
            return dict(r, api_ms=[11 if r["panel"] == "p11" else 9], drop_ms=3)

        report = self.modified(reversal)
        api, drop = report["decisions"].values()
        self.assertEqual(api["decision"], "LOSS")
        self.assertEqual(api["losses"], ["p11"])
        self.assertIn("p08", api["gains"])
        groups = report["primary_controls"]["api"]
        self.assertEqual(groups["w3_m3a_lin_composed@256KiB"]["decision"], "LOSS")
        self.assertEqual(groups["w3_m3a_lin_composed@1024KiB"]["decision"], "ADVANCE")
        self.assertEqual(drop["decision"], "STOP")
        self.assertEqual(len(drop["losses"]), 26)

    def test_14_load_gate(self):
        """Exercise both absolute and high-share outside CPU limits."""
        self.reject(self.modified, lambda r, i: r, lambda i: 3.1 if i < 3 else 0.1)
        self.reject(self.modified, lambda r, i: r, lambda i: 1.05)

    def test_15_nonconstant_batch_inference(self):
        # A within-round oscillation cancels in each batch. Across batches the
        # two layouts move in opposite directions. Treating rounds or layouts
        # as independent would give the wrong answers, even for binary 20T.
        """Compare batch intervals with closed-form nonconstant expectations."""

        def change(r, i):
            if r["arm"].startswith("ctrl"):
                return r
            if r["panel"] == "p02":
                return dict(r, api_ms=[10.0])
            if r["panel"] not in ("p01", "p14"):
                return r
            direction = 1 if i < 12 else -1
            wobble = 0.15 if r["round"] % 2 else -0.15
            delta = 0.08 if r["arm"].endswith("D") else -0.04
            elapsed = 9.0 * math.exp(direction * delta + wobble)
            return dict(r, api_ms=[elapsed])

        report = self.modified(change)
        self.assertEqual(report["decisions"]["api"]["decision"], "HOLD")
        self.assertEqual(len(report["decisions"]["api"]["gains"]), 9)
        self.assertEqual(report["decisions"]["api"]["losses"], [])
        groups = report["primary_controls"]["api"]
        self.assertEqual(groups["pay_once_fresh@1024KiB"]["decision"], "HOLD")
        self.assertEqual(groups["w3_m3a_lin_composed@1024KiB"]["decision"], "ADVANCE")
        # Tabulated 97.5th percentile, df=23. For 12 copies each of ±d
        # the standard error of their mean is |d|/sqrt(23).
        critical = 2.068657610419
        for pid in ("p01", "p14"):
            cell = next(c for c in report["cells"] if c["panel"] == pid and c["metric"] == "api")
            for layout, d in (("D", 0.08), ("J", 0.04), ("pooled", 0.02)):
                margin = critical * d / math.sqrt(23)
                for actual, x in zip(cell["ab"][layout], (0, -margin, margin), strict=True):
                    self.assertAlmostEqual(actual, 0.9 * math.exp(x), places=10)
            for actual, x in zip(cell["half_ratios"], (0.02, -0.02), strict=True):
                self.assertAlmostEqual(actual, 0.9 * math.exp(x), places=10)

    def test_16_input_alias_and_warm_position(self):
        # Identical plaintext and decoder descriptors can mask a switch to a
        # different compressed stream in the control. Bind the input itself.
        """Check compressed identity even with equal plaintext, plus warmup balance."""
        a, b = (self.plan["corpora"][k] for k in ("wd-64", "mm-10x-wd"))
        self.assertEqual((a["hash"], a["raw_sha256"]), (b["hash"], b["raw_sha256"]))
        self.assertNotEqual(a["gz_sha256"], b["gz_sha256"])
        row = next(r for r in self.pre if r["panel"] == "p06" and r["arm"] == "ctrl-J")
        self.reject(
            check_row,
            self.plan,
            self.owner["p06"],
            "ctrl-J",
            dict(row, file=b["file"], input_sha256=b["gz_sha256"]),
            True,
        )
        warm = Counter(
            (r["panel"], r["arm"], i % 6) for unit in self.bs for i, r in enumerate(unit["warmup"])
        )
        self.assertEqual(
            warm,
            Counter({(pid, arm, i): 4 for pid in self.owner for arm in ARMS for i in range(6)}),
        )

    def test_17_impossible_marker_burst(self):
        # Even a large pause before the first round cannot pay for the last
        # three rounds all squeezed into the same UTC second.
        """Reject a late burst that cannot contain all the reported child calls."""
        b = self.first
        c = Cursor(self.plan, self.st, 0, self.st, stamp(0))
        burst = [
            c.advance(
                r["phase"],
                r["warmed"],
                r["completed"],
                stamp(450) if r["sequence"] >= 270 else r["at"],
            )
            for r in b["progress"]
        ]
        self.reject(verify_trace, self.plan, self.st, 0, self.st, burst, self.now, bundle=b)

    def test_18_load_and_spend_receipts(self):
        """Enforce irreversible load gates and distinguish sealed and partial spend."""
        prior = []
        for i in range(3):
            b = self.bs[i]
            cur = dict(
                b,
                outside=3.0,
                progress=trace(self.plan, self.st, i, prior[-1] if prior else self.st),
            )
            for k in ("warmup", "samples"):
                cur[k] = [
                    dict(s, others_s=3 * s["wall"], busy_s=s["cpu"] + 3 * s["wall"]) for s in b[k]
                ]
            receipt = self.ev[f"batch-{i:04}"]
            check = partial(
                checked_receipt,
                self.plan,
                self.st,
                self.setup,
                prior,
                cur,
                receipt["evidence_commit"],
                receipt["archived_at"],
            )
            if i == 2:
                with self.assertRaisesRegex(ValueError, "irrecoverable outside load"):
                    check()
                break
            prior.append(check()[0])
            self.assertEqual(prior[-1]["completed_warmups"], 156 * (i + 1))
            self.assertEqual(prior[-1]["markers"], 273)
            self.assertEqual(prior[-1]["last_marker"], digest(cur["progress"][-1]))
        tr = read("interrupted-example.json")
        status = self.run_read(prefix(self.ev, 1), self.bs[:1], flight=tr)["progress"]
        self.assertEqual(status["charged_seconds"], 520)
        self.assertEqual(status["remaining_quiet_seconds"], 1770)
        self.assertEqual(status["unsealed_elapsed_lower_bound"], tr[-1]["elapsed_seconds"])
        self.assertEqual(status["latest_receipt"], digest(self.ev["batch-0000"]))
        self.assertIsNone(status["next_batch"])

    def test_19_history_and_budget(self):
        """Reject the draft 5 identity and verify every prospective schedule choice."""
        prior = read("../decision/plan-v5.json")
        self.reject(start, prior, stamp(0), "f" * 40)
        self.assertNotEqual(life.registration_digest(prior), self.st["registration"])
        self.reject(self.run_read, {"started": read("../receipts-v5/started.json")}, [])
        sweep = read("../decision/guards.json")
        passing = [r for r in sweep["variants"] if r["passes"]]
        chosen = min(passing, key=lambda r: r["projected_minutes"])
        self.assertEqual(sweep["selected"], chosen["name"])
        self.assertEqual([6 * p["cycles"] for p in self.plan["panels"]], chosen["rounds"])
        self.assertEqual(self.plan["timed_per_batch"], 1476)
        self.assertEqual(self.plan["markers_per_batch"], 273)
        self.assertEqual(self.ev["batch-0023"]["completed_processes"], 35424)
        self.assertEqual(sum(len(b["progress"]) for b in self.bs), 6552)
        # Each short panel rotates all positions in each batch. Its paired
        # batch supplies the reverse order for the same six rotations.
        for i in range(0, 24, 2):
            for pid, p in self.owner.items():
                if p["cycles"] != 1:
                    continue
                cells = [
                    [a["arm"] for a in self.bs[j]["samples"] if a["panel"] == pid]
                    for j in (i, i + 1)
                ]
                for k in range(0, 36, 6):
                    self.assertEqual(cells[0][k : k + 6], cells[1][k : k + 6][::-1])

    def test_20_family_and_upper_limits(self):
        """Match tabulated Student values and distinguish warnings, holds and loss."""
        # t(23) at one-sided tail area .05/64. Independent reference
        # scipy.stats.t.isf(.05/64, 23), SciPy 1.17.0.
        critical = 3.5860572124892287
        gate = self.plan["decision"]["transfer"]
        self.assertEqual(
            gate,
            dict(
                layouts=["D", "pooled"],
                one_sided_family=0.05,
                comparisons=64,
                upper_limit=1.05,
                upper_confidence=0.975,
                nominal_warnings=True,
            ),
        )
        for mu, se, expected in (
            (0.015, 0.006, (False, True)),
            (0.03, 0.012, (False, False)),
            (0.02, 0.005, (True, True)),
        ):
            a = [mu + sign * math.sqrt(23) * se for sign in (1, -1)] * 12
            logs = {"D": a, "pooled": [-0.05] * 24}
            ordinary = {name: interval(row) for name, row in logs.items()}
            t = transfer(logs, ordinary, gate)
            self.assertEqual((t["loss"], t["cleared"]), expected)
            self.assertGreater(ordinary["D"][1], 1)
            self.assertAlmostEqual(t["lower"]["D"], math.exp(mu - critical * se), places=10)
            self.assertAlmostEqual(t["upper"]["D"], math.exp(mu + 2.068657610419 * se), places=10)
        # Strict upper limit, including a pooled-only concern.
        zero = {name: [0.0] * 24 for name in gate["layouts"]}
        for x in gate["layouts"]:
            r = {name: [1.0, 1.0, 1.05 if x == name else 1.0] for name in gate["layouts"]}
            self.assertFalse(transfer(zero, r, gate)["cleared"])

    def test_21_guard_end_to_end(self):
        """Check a nominal warning alone and in combination with an uncertain guard."""

        def change(r, i):
            if r["panel"] != "p16" or r["arm"] not in ("same-D", "cand-D"):
                return r
            # Mean .015 and standard error .006 on API give a nominal
            # warning. The larger drop duration puts the life upper bound
            # above 1.05 without crossing the family loss threshold.
            d = (1 if i % 2 else -1) * math.sqrt(23)
            api = 10 * math.exp(0.015 + 0.006 * d)
            life = 10.3 * math.exp(0.03 + 0.012 * d)
            self.assertGreater(life, api)
            return dict(r, api_ms=[api], drop_ms=life - api)

        report = self.modified(change)
        api, life = report["decisions"].values()
        for choice in (api, life):
            self.assertEqual(choice["nominal_losses"], ["p16"])
            self.assertEqual(choice["losses"], [])
        self.assertEqual(api["decision"], "ADVANCE")
        self.assertEqual(life["decision"], "HOLD")
        self.assertEqual(life["uncertain"], ["p16"])
        self.assertEqual(len([r for r in report["cells"] if "transfer" in r]), 32)
        for cell in report["cells"]:
            if "transfer" in cell:
                self.assertEqual(set(cell["transfer"]["lower"]), {"D", "pooled"})
                self.assertEqual(set(cell["transfer"]["upper"]), {"D", "pooled"})

    def test_22_guard_loss_and_small_effect(self):
        """A default-only loss on one transfer can halt a ten-gain result."""

        def change(r, i):
            if r["panel"] == "p14" and r["arm"] in ("same-D", "cand-D"):
                return dict(r, api_ms=[10.5])
            return r

        report = self.modified(change)
        for choice in report["decisions"].values():
            self.assertEqual(choice["decision"], "LOSS")
            self.assertEqual(choice["losses"], ["p14"])
            self.assertEqual(len(choice["gains"]), 10)
        for family in report["primary_controls"].values():
            self.assertTrue(all(out["decision"] == "ADVANCE" for out in family.values()))


if __name__ == "__main__":
    unittest.main(verbosity=2)

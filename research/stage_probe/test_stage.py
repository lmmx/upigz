"""Synthetic clocks and traces only. No test reads the PMU or uses perf."""

import gzip
import json
import sys
import tempfile
import unittest
from collections import Counter
from itertools import groupby
from pathlib import Path
from unittest.mock import patch

from build import PIN, ROOT
from design import arms, environment, placements, plan
import export
from intervals import read_trace, reduce_trace, states, switches
import measure
from overlay import instrument

sys.path.append(str(ROOT / "docs/scripts"))
import performance_model

TRACE = """call 0 123 127
thread 10 caller ok
startup 10 0 0 0 0 0 0
replay 20 10 0 10 10 20 30
checksum 30 20 0 20 20 40 60
replay 40 30 0 30 30 60 90
join 70 60 0 60 60 120 180
teardown 100 70 0 70 70 140 210
end 110 80 0 80 80 160 240
thread 20 worker ok
startup 20 0 1 0 0 0 0
pass1 25 5 1 5 5 10 15
idle 50 20 1 20 20 40 60
pass1 85 25 1 25 25 50 75
teardown 95 35 1 35 35 70 105
end 100 40 1 40 40 80 120
"""
GROUP = ["cycles", "instructions"]
SCHED = {
    10: [[5, "in", 0], [72, "sleep", 0], [87, "wake", None], [92, "in", 0], [112, "sleep", 0]],
    20: [
        [15, "in", 1],
        [30, "preempt", 1],
        [40, "in", 1],
        [52, "sleep", 1],
        [77, "wake", None],
        [82, "in", 1],
        [105, "sleep", 1],
    ],
}
PERF = """ [001] 0.000000015: sched:sched_switch: prev_comm=idle prev_pid=0 prev_prio=120 prev_state=R ==> next_comm=run next_pid=20 next_prio=120
 [001] 0.000000030: sched:sched_switch: prev_comm=run prev_pid=20 prev_prio=120 prev_state=R+ ==> next_comm=x next_pid=25 next_prio=120
 [001] 0.000000077: sched:sched_wakeup: comm=x pid=20 prio=120 target_cpu=001
"""


class Ledger(unittest.TestCase):
    def test_overlaps_nesting_and_scheduler(self):
        spans = []
        result = reduce_trace(
            read_trace(TRACE, False, 123, GROUP), GROUP, SCHED, {0: 0, 1: 0}, spans.append
        )
        self.assertIn([20, "worker", "idle", 52, 77, "blocked", None], spans)
        self.assertEqual(sum(b - a for _, _, _, a, b, _, _ in spans), 180)
        self.assertEqual(result["wall_ns"], 100)
        self.assertEqual(result["thread_ns"], 180)
        self.assertEqual(result["overlap_ns"], 80)
        self.assertEqual(result["cpu_residual_ns"], 7)
        self.assertEqual(sum(result["wall_partition_ns"].values()), 100)
        self.assertEqual(result["wall_partition_ns"]["wait_only"], 15)
        self.assertEqual(result["sibling_pair_ns"], 30)
        self.assertEqual(result["running_width_ns"][0], 10)
        stages = result["stages"]
        self.assertEqual(stages["caller/replay"]["thread_ns"], 40)
        self.assertEqual(stages["caller/checksum"]["cycles"], 20)
        self.assertEqual(sum(s["cycles"] for s in stages.values()), 240)
        self.assertEqual(stages["worker/idle"]["sched_blocked_ns"], 25)
        self.assertEqual(stages["worker/idle"]["sched_running_ns"], 5)
        self.assertEqual(stages["worker/pass1"]["sched_runnable_ns"], 10)

    def test_multiplexed_and_unavailable_do_not_become_zero(self):
        mux = TRACE.replace("40 40 80 120", "40 37 80 120")
        r = reduce_trace(read_trace(mux, False, 123, GROUP), GROUP)
        self.assertEqual(r["availability"]["multiplexed"], 1)
        self.assertFalse(r["full_group"])
        self.assertNotIn("cycles", r["stages"]["caller/replay"])
        fail = "call 0 123 1\nthread 10 caller member1_13\nstartup 5 0 0\nend 7 1 0"
        r = reduce_trace(read_trace(fail, False, 123, GROUP), GROUP)
        self.assertEqual(r["availability"], {"member1_13": 1})
        self.assertNotIn("cycles", r["stages"]["caller/startup"])
        self.assertIsNone(
            export.summarize([dict(r, contract_ns=2)] * 12, "core")["mean_per_call"][
                "caller/startup"
            ]["cycles"]
        )

    def test_missing_corrupt_or_outside_window(self):
        for bad in (
            TRACE.replace("call 0", "call 1"),
            TRACE.replace("123", "124"),
            TRACE.replace("end 100", "end 120"),
            TRACE.replace("worker ok", "caller ok"),
            TRACE.replace("25 25 50", "25 25 1"),
            TRACE.replace("idle 50", "idle 21"),
            TRACE.replace("thread 20", "thread 10"),
            TRACE.replace("pass1", "guess"),
        ):
            with self.assertRaises(ValueError):
                read_trace(bad, False, 123, GROUP)

    def test_switch_parser_loss_and_missing_wake(self):
        self.assertEqual(switches(PERF, [20]), {20: [SCHED[20][i] for i in (0, 1, 4)]})
        with self.assertRaises(ValueError):
            switches(PERF + "PERF_RECORD_LOST 12", [20])
        points = read_trace(TRACE, False, 123, GROUP)[0][20]["points"]
        for bad in (SCHED[20][1:], SCHED[20][:-1], [r for r in SCHED[20] if r[1] != "wake"]):
            with self.assertRaises(ValueError):
                list(states(points, bad))


class Design(unittest.TestCase):
    def test_masks_and_plan(self):
        masks = placements({i: i % 10 for i in range(20)})
        self.assertEqual(masks["spread"], list(range(10)))
        self.assertEqual(masks["paired"], list(range(5)) + list(range(10, 15)))
        with self.assertRaises(ValueError):
            placements({i: i for i in range(20)})
        self.assertEqual(len(set(arms())), 346)
        for block, keys in groupby(plan(), key=lambda k: k[0]):
            xs = [k[2:] for k in keys]
            self.assertEqual(set(xs), set(arms()))
            if block:
                self.assertEqual(xs[:346], xs[346:][::-1])
        self.assertEqual(environment("coarse_core", "trace", True)["DETAIL"], "coarse")
        self.assertEqual(environment("pass1-25000", "trace", True)["MODE"], "check")

    def test_gate_and_wrong_input(self):
        with self.assertRaises(ValueError):
            measure.gate(None, "current", "different")
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "wrong"
            f.write_bytes(b"x")
            with self.assertRaises(ValueError):
                measure.reference(f, f)
            with self.assertRaises(ValueError):
                measure.build(f, f)
            (Path(d) / "main.rs").write_text("")
            with self.assertRaises(ValueError):
                instrument(Path(d))

    def test_matched_intervention(self):
        def rows(total, injection):
            return [dict(call_ns=total, stages={"worker/dose": {"thread_ns": injection}})] * 12

        self.assertEqual(
            export.exposure(rows(110, 30), rows(100, 10))["wall_per_added_thread_ns"], [0.5] * 3
        )
        self.assertIsNone(export.exposure(rows(90, 5), rows(100, 10))["wall_per_added_thread_ns"])
        with self.assertRaises(ValueError):
            export.interval([1] * 11)

    def test_raw_replay_health_and_schedule(self):
        key = (1, 0, "cli", 1, "all", "stock")
        health = dict(
            temp_mc=55000, governors=["performance"], throttles=[0] * 20, quota=[], khz=[1000] * 20
        )
        sample = dict(key=key, start=10, end=60, child_cpu_ns=25, affinity=[0])
        identity = {"machine": {"masks": {"all": [0]}}}
        with tempfile.TemporaryDirectory() as d, patch.object(export, "plan", return_value=[key]):
            work = Path(d)
            (work / "scheduler.json").write_text('{"unavailable":"denied"}')
            for corrupt in ("none", "throttle", "wrong_arm", "extra", "clock"):
                h = health if corrupt != "throttle" else dict(health, throttles=[1] * 20)
                (work / "health.jsonl").write_text(json.dumps(health) + "\n" + json.dumps(h))
                row = sample.copy()
                if corrupt == "wrong_arm":
                    row["key"] = list(key[:-1]) + ["duplicate"]
                if corrupt == "clock":
                    row["end"] = 1
                with gzip.open(work / "samples.jsonl.gz", "wt") as log:
                    log.write((json.dumps(row) + "\n") * (2 if corrupt == "extra" else 1))
                if corrupt == "none":
                    cells, _ = export.replay(work, identity)
                    self.assertEqual(cells[key[2:]][0]["contract_ns"], 50)
                else:
                    with self.assertRaises(ValueError):
                        export.replay(work, identity)

    def test_cli_outer_and_stream_call_stay_distinct(self):
        labels = [
            "startup",
            "placement",
            "direct",
            "checksum",
            "combine",
            "delivery",
            "teardown",
            "end",
        ]
        trace = f"call 0 {PIN['decoded_bytes']} 70\nthread 42 caller off\n"
        trace += "".join(f"{s} {10 * i + 10} {10 * i} 0\n" for i, s in enumerate(labels))
        machine = dict(masks={"all": [0]}, core_map={"0": 0})
        row = dict(trace=trace, affinity=[0], start=1, end=101, child_cpu_ns=80)
        cli = export.observation(("cli", 1, "all", "clock"), row, machine)
        stream = export.observation(("stream", 1, "all", "clock"), row, machine)
        self.assertEqual(cli["contract_ns"], 100)
        self.assertEqual(stream["contract_ns"], 70)
        self.assertEqual(cli["before_call_ns"] + cli["call_ns"] + cli["after_call_ns"], 100)
        with self.assertRaises(ValueError):
            export.observation(("fresh", 1, "all", "clock"), row, machine)
        with self.assertRaises(ValueError):
            export.observation(("stream", 1, "all", "clock"), dict(row, start=20), machine)

    def test_dry_receipt_never_exports_measurements(self):
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            for name in export.BASE:
                (work / name).touch()
            build = dict(
                flags=export.FLAGS,
                rust="rustc " + PIN["rust"],
                probe_lock=measure.digest(measure.HERE / "Cargo.lock"),
            )
            measure.dump(
                work / "identity.json",
                dict(
                    schema="upigz-stage/v1",
                    dry=True,
                    pin=PIN,
                    build=build,
                    events=measure.EVENTS,
                    event_order=measure.EVENT_ORDER,
                ),
            )
            checks = work / "checks.jsonl"
            with checks.open("w") as f:
                for arm in arms():
                    measure.line(
                        f,
                        dict(
                            arm=arm,
                            sha256=PIN["decoded_sha256"],
                            labels=["caller/startup"],
                            boundaries=2,
                        ),
                    )
            (work / "SHA256SUMS").write_text(
                "".join(f"{measure.digest(work / p)}  {p}\n" for p in sorted(export.BASE))
            )
            self.assertIsNone(export.export(work)["measurements"])
            with self.assertRaises(ValueError):
                export.export(work, work / "bogus.csv.gz")
            checks.write_text("[]")
            with self.assertRaises(ValueError):
                export.export(work)

    def test_perf_command_and_unavailable(self):
        from subprocess import CompletedProcess

        with patch.object(
            measure.subprocess, "run", return_value=CompletedProcess([], 0, PERF, "")
        ) as run:
            measure.perf_record("tmp.data", ["true"])
            args = run.call_args.args[0]
            self.assertEqual(args[args.index("--clockid") + 1], "mono")
            self.assertIn("sched:sched_wakeup_new", args)
            self.assertEqual(len(measure.perf_read("tmp.data", [20])[20]), 3)
        with patch.object(
            measure.subprocess, "run", return_value=CompletedProcess([], 1, "", "denied")
        ):
            with tempfile.TemporaryDirectory() as d:
                self.assertIn("denied", measure.scheduler_probe({"perf": "perf"}, Path(d)))

    def test_schema_and_release_anchor_consumer(self):
        cells = {}
        for arm in arms():
            if arm[-1] == "sched":
                continue
            r = dict(
                contract_ns=PIN["decoded_bytes"],
                call_ns=1,
                process_cpu_ns=1,
                availability=Counter(off=1),
                full_group=False,
                stages={},
                wall_partition_ns={},
            )
            cells[arm] = [r] * 12
        data = export.readout(cells, {}, "fixture", "unavailable")
        tracks = data["extensions"]["calibration_tracks"]
        self.assertEqual(set(tracks), set(performance_model.TRACKS))
        for anchor in performance_model.ANCHORS:
            result = performance_model.anchor(anchor, tracks)
            self.assertAlmostEqual(result[1], 0)
        self.assertEqual(performance_model.anchor("stream_10t_core", tracks)[0], 10)
        self.assertNotIn("release_curves", data["machine_observations"])
        cells["cli", 1, "all", "duplicate"] = [
            dict(contract_ns=100, call_ns=1, process_cpu_ns=1)
        ] * 12
        noisy = export.readout(cells, {}, "fixture", "denied")
        self.assertIsNone(noisy["extensions"]["calibration_tracks"])
        try:
            import jsonschema
        except ImportError:
            self.skipTest("install jsonschema for JSON Schema validation")
        schema = ROOT / "docs/site/assets/data/performance-model-schema.json"
        jsonschema.validate(data, json.loads(schema.read_text()))


if __name__ == "__main__":
    unittest.main()

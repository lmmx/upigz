"""Offline contract, UBSan smoke, and single-field corruption tests for Xeon controls."""

from __future__ import annotations

import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
    from composable.controls import xeon_controls as xc
else:
    from . import xeon_controls as xc


class XeonControlContractTests(unittest.TestCase):
    def test_pre_collection_plan_is_full_rank_18_of_18(self) -> None:
        plan = xc.design_plan()
        self.assertEqual(plan["status"], "HOLD")
        self.assertEqual(plan["blocks"], 24)
        self.assertEqual(plan["cases"], 108)
        self.assertEqual(plan["children_per_block"], 260)
        self.assertEqual(plan["total_children"], 6240)
        ra = plan["pre_collection_rank_audit"]
        self.assertTrue(ra["full_rank"])
        self.assertEqual(ra["rank"], 18)
        self.assertEqual(ra["nullity"], 0)
        self.assertEqual(ra["unexercised_features"], [])
        self.assertIsInstance(ra["condition_number"], float)
        for feat in (
            "first_use.chains_per_lane_x_msteps",
            "first_use.colliding_peers_x_msteps",
            "inherent.out_alloc_kops",
            "commit.in_lock_kallocs",
            "inherent.stage_mb",
            "commit.serial_mb",
            "occupancy.concurrent_bw_x_mb",
            "occupancy.smt_packed_x_mops",
        ):
            self.assertLess(ra["vif"][feat], 10.0, f"high VIF for {feat}")

    def test_mirrored_block_reversals(self) -> None:
        for pair in range(12):
            fwd = xc.schedule_block(2 * pair)
            rev = xc.schedule_block(2 * pair + 1)
            self.assertEqual(fwd, rev[::-1])

    def test_s5_pages_assigns_distinct_per_phase_aa_mad(self) -> None:
        case = xc.ControlCase("S5_pages", "pages", "base", 2, 0, 0, 0, 0, 0, 0, "spread", 0, (0, 2))
        parsed = {
            ph: dict(wall=10000, mono=10000, cpu=10000, usage=10000, minor=0, major=0, voluntary=0, involuntary=0)
            for ph in ("first", "rewrite", "unmap")
        }
        aa_by_ph = {"first": (0.11, 0.12), "rewrite": (0.03, 0.04), "unmap": (0.05, 0.06)}
        recs = xc.to_observation_records(case, "A", 0, parsed, aa_by_phase=aa_by_ph)
        self.assertEqual(len(recs), 3)
        self.assertEqual(recs[0].inventory.observability.aa_wall_mad, 0.11)
        self.assertEqual(recs[1].inventory.observability.aa_wall_mad, 0.03)
        self.assertEqual(recs[2].inventory.observability.aa_wall_mad, 0.05)

    def test_ubsan_smoke_and_single_field_corruption_rejection_all_5_binaries(self) -> None:
        ubsan_flags = [
            "-O1",
            "-g",
            "-fsanitize=undefined",
            "-std=gnu11",
            "-pthread",
            "-Wall",
            "-Wextra",
            "-Werror",
        ]
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            bins = {}
            for name, rel in xc.SOURCES.items():
                src = (xc.HERE / rel).resolve()
                out = tmp_path / name
                subprocess.run(["gcc", *ubsan_flags, str(src), "-o", str(out)], check=True)
                bins[name] = out

            # 1. S1_closure JSON smoke + corruption checks (A, E, X)
            s1_cases = [
                (xc.ControlCase("S1_closure", "closure", "yield", 2, 4096, 2, 0, 0, 0, 0, "spread", 0, (0, 2)), "A"),
                (xc.ControlCase("S1_closure", "closure", "yield", 2, 4096, 2, 0, 0, 0, 0, "packed", 0, (0, 1)), "E"),
                (xc.ControlCase("S1_closure", "closure", "yield", 2, 4096, 2, 0, 0, 0, 0, "spread", 0, (0, 2)), "X"),
            ]
            corruptions_tested = 0
            for case, arm in s1_cases:
                txt = subprocess.check_output([str(bins["closure"]), *case.argv(arm)], timeout=15, text=True)
                raw = json.loads(txt)
                parsed = xc.parse_child(case, arm, raw)
                recs = xc.to_observation_records(case, arm, 0, parsed)
                self.assertEqual(len(recs), 1)
                for field, bad_val in (
                    ("major", 1),
                    ("parked", 1),
                    ("loops", 0),
                    ("spans", []),
                    ("issuer", raw["cpu"] + 10),
                    ("threads", raw["threads"] + 1),
                    ("entry", [1 if arm != "X" else 0] * len(raw["entry"])),
                    ("leave", [0 if arm != "A" else 1] * len(raw["leave"])),
                ):
                    mut = copy.deepcopy(raw)
                    mut[field] = bad_val
                    with self.assertRaises(ValueError, msg=f"S1 accepted {field} on {arm}"):
                        xc.parse_child(case, arm, mut)
                    corruptions_tested += 1
                if arm == "X" and len(raw["entry"]) > 1:
                    ok_mut = copy.deepcopy(raw)
                    delta = ok_mut["entry"][0]
                    ok_mut["entry"][0] = 0
                    ok_mut["threads"] += delta
                    xc.parse_child(case, arm, ok_mut)

            # 2. S2, S3, S4 integer-vector smoke + comprehensive single-field corruption checks
            smoke_cases = [
                (xc.ControlCase("S2_firstuse", "firstuse", "walk", 2, 128, 1 << 18, 0, 7403, 0, 0, "spread", 0, (0, 2)), "O"),
                (xc.ControlCase("S2_firstuse", "firstuse", "aligned", 4, 19, 8, 4, 7401, 1, 0, "all4", 0, (0, 1, 2, 3)), "A"),
                (xc.ControlCase("S2_firstuse", "firstuse", "staggered", 4, 19, 8, 4, 7401, 1, 0, "all4", 0, (0, 1, 2, 3)), "A"),
                (xc.ControlCase("S2_firstuse", "firstuse", "lane", 4, 19, 8, 4, 7401, 1, 0, "all4", 0, (0, 1, 2, 3)), "A"),
                (xc.ControlCase("S3_signal", "signal", "signal", 3, 19, 12, 6, 0, 0, 0, "dedicated", 3, (0, 1, 2)), "O"),
                (xc.ControlCase("S3_signal", "signal", "broadcast", 3, 19, 12, 6, 0, 0, 0, "shared", 0, (0, 1, 2)), "A"),
                (xc.ControlCase("S3_signal", "signal", "direct", 3, 19, 12, 6, 0, 0, 0, "shared", 0, (0, 1, 2)), "A"),
                (xc.ControlCase("S4_commit", "commit", "outside", 2, 19, 8, 4, 7404, 0, 0, "spread", 0, (0, 2)), "A"),
                (xc.ControlCase("S4_commit", "commit", "outside_alloc", 2, 19, 8, 4, 7404, 0, 32768, "packed", 0, (0, 1)), "A"),
                (xc.ControlCase("S4_commit", "commit", "inside_alloc", 4, 19, 8, 4, 7404, 0, 32768, "all4", 0, (0, 1, 2, 3)), "A"),
            ]
            for case, arm in smoke_cases:
                txt = subprocess.check_output([str(bins[case.binary]), *case.argv(arm)], timeout=15, text=True)
                raw = list(map(int, txt.split()))
                parsed = xc.parse_child(case, arm, raw)
                recs = xc.to_observation_records(case, arm, 0, parsed)
                self.assertEqual(len(recs), 1)
                self.assertFalse(recs[0].inventory.observability.calibration_eligible)

                bad_muts = [
                    (1, raw[0] * 2 + 100000),  # mono mismatch
                    (5, 1),  # major fault
                    (8, raw[8] + 1),  # steps / jobs count
                ]
                if case.study == "S2_firstuse" and case.mode == "walk":
                    bad_muts.extend([(9, 0), (11, raw[2] * 2 + 500000)])
                elif case.study == "S2_firstuse":
                    bad_muts.extend(
                        [
                            (9, raw[9] + 1),  # bursts
                            (10, 0),  # wakes < bursts
                            (11, raw[11] ^ 1),  # checksum
                            (12, raw[12] + 1),  # completed lookups
                            (13, 0),  # thp backing
                            (len(raw) - 1, raw[-1] + 1),  # claims
                        ]
                    )
                elif case.study == "S3_signal":
                    bad_muts.extend(
                        [
                            (9, raw[9] + 1),  # bursts
                            (10, 0),  # wakes < bursts
                            (11, raw[11] ^ 1),  # checksum
                            (12, raw[12] + 1),  # stamps
                            (13, 0 if arm == "O" else 1),  # longest
                            (14, raw[2] + 100),  # issuer_cpu > process cpu
                            (len(raw) - 1, raw[-1] + 1),  # claims
                        ]
                    )
                elif case.study == "S4_commit":
                    bad_muts.extend(
                        [
                            (9, raw[9] + 1),  # bursts
                            (10, 0),  # wakes < bursts
                            (11, raw[11] ^ 1),  # checksum
                            (12, raw[12] + 1),  # allocs
                            (len(raw) - 1, raw[-1] + 1),  # claims
                        ]
                    )

                for idx, val in bad_muts:
                    mut = copy.copy(raw)
                    mut[idx] = val
                    with self.assertRaises(ValueError, msg=f"accepted corrupt idx={idx} on {case.key()}"):
                        xc.parse_child(case, arm, mut)
                    corruptions_tested += 1

            # 3. S5_pages smoke + corruption checks (base contiguous)
            s5_case = xc.ControlCase("S5_pages", "pages", "base", 2, 0, 0, 0, 0, 0, 0, "spread", 0, (0, 2))
            txt = subprocess.check_output([str(bins["pages"]), *s5_case.argv("A")], timeout=20, text=True)
            raw = list(map(int, txt.split()))
            parsed = xc.parse_child(s5_case, "A", raw)
            self.assertEqual(len(xc.to_observation_records(s5_case, "A", 0, parsed)), 3)
            for idx, val in ((5, 1), (24, 2048), (26, 0)):
                mut = copy.copy(raw)
                mut[idx] = val
                with self.assertRaises(ValueError):
                    xc.parse_child(s5_case, "A", mut)
                corruptions_tested += 1

            self.assertGreaterEqual(corruptions_tested, 100)


if __name__ == "__main__":
    unittest.main()

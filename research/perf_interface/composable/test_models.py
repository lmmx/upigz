"""Regression tests for competing falsifiable models and retrospective historical replay."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.evaluate import run_evaluation
    from composable.inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
    )
    from composable.models import FairLinearModel, compose_tour_models, predict_contrast_sign
    from composable.recover import recover_all
else:
    from .evaluate import run_evaluation
    from .inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
    )
    from .models import FairLinearModel, compose_tour_models, predict_contrast_sign
    from .recover import recover_all


def _commit_inv(policy: str, n: int = 4, stage_bytes: int = 1024 * 64, mult_ops: int = 1_000_000) -> StructuralInventory:
    return StructuralInventory(
        inherent=InherentWork(mult_ops=mult_ops, stage_bytes=stage_bytes),
        first_use=CacheFirstUse(),
        occupancy=ParallelOccupancy(
            workers=n,
            active_lanes=n,
            concurrent_bw_lanes=n if policy == "outside" else 1,
        ),
        signalling=Signalling(policy="broadcast", bursts=100, jobs=400),
        commit=SerializedCommit(
            policy=policy,
            mutex_acquisitions=800,
            ordered_commits=400,
            serial_commit_bytes=stage_bytes if policy in ("inside", "allocate") else 0,
            burst_contention_width=n,
        ),
        observability=Observability(
            host_id="synthetic_vm",
            study_id="unit",
            arm="A",
            clock_closure_status="verified",
        ),
    )


class ModelContractTests(unittest.TestCase):
    def test_m3_refuses_cross_host_and_set_conflict_change(self) -> None:
        fc_host = compose_tour_models(
            "wall",
            t0_ns=10_000_000,
            t1_ns=20_000_000,
            walk_ns=40_000_000,
            walk_steps=8_388_608,
            target_tours=5,
            jobs=800,
            nodes=2048,
            anchor_occ=0.8,
            same_host=False,
        )["M3_ComposableInterface"]
        self.assertEqual(fc_host.status, "REFUSE_NON_IDENTIFIABLE")

        fc_conf = compose_tour_models(
            "wall",
            t0_ns=10_000_000,
            t1_ns=20_000_000,
            walk_ns=40_000_000,
            walk_steps=8_388_608,
            target_tours=5,
            jobs=800,
            nodes=2048,
            anchor_occ=0.8,
            same_host=True,
            set_conflict_changed=True,
        )["M3_ComposableInterface"]
        self.assertEqual(fc_conf.status, "REFUSE_NON_IDENTIFIABLE")

    def test_m3_abstains_on_noisy_anchor_not_small_increment(self) -> None:
        fc_noisy = compose_tour_models(
            "wall",
            t0_ns=10_000_000,
            t1_ns=20_000_000,
            walk_ns=40_000_000,
            walk_steps=8_388_608,
            target_tours=5,
            jobs=800,
            nodes=2048,
            anchor_aa_floor=0.20,
        )["M3_ComposableInterface"]
        self.assertEqual(fc_noisy.status, "ABSTAIN_NOISE")

        fc_quiet = compose_tour_models(
            "wall",
            t0_ns=100_000_000,
            t1_ns=400_000_000,
            walk_ns=40_000_000,
            walk_steps=8_388_608,
            target_tours=4,
            jobs=1200,
            nodes=2048,
            anchor_imbalance=1.15,
            anchor_aa_floor=0.08,
        )["M3_ComposableInterface"]
        self.assertEqual(fc_quiet.status, "PREDICT")
        self.assertIsNotNone(fc_quiet.interval_ns)
        self.assertLess(fc_quiet.interval_ns[0], fc_quiet.interval_ns[1])

    def test_strict_antisymmetry_and_matched_work_guard(self) -> None:
        ins = _commit_inv("inside")
        out = _commit_inv("outside")
        for m in ("M0_AdditiveWarm", "M1_FirstTourAdditive", "M2_OccScaledHeuristic", "M3_ComposableInterface"):
            f_fwd = predict_contrast_sign(m, "wall", ins, out)
            f_rev = predict_contrast_sign(m, "wall", out, ins)
            self.assertEqual(f_fwd.status, "PREDICT")
            self.assertEqual(f_rev.status, "PREDICT")
            self.assertEqual(f_fwd.predicted_sign, +1)
            self.assertEqual(f_rev.predicted_sign, -1)

        # Mismatched compute work must NOT trigger inside vs outside rule
        ins_diff = _commit_inv("inside", mult_ops=2_000_000)
        fc_mis = predict_contrast_sign("M3_ComposableInterface", "wall", ins_diff, out)
        self.assertEqual(fc_mis.status, "REFUSE_NON_IDENTIFIABLE")

    def test_m3_refuses_cpu_on_closure_failure(self) -> None:
        bad = StructuralInventory(
            inherent=InherentWork(mult_ops=1000),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(workers=4, active_lanes=4),
            signalling=Signalling(),
            commit=SerializedCommit(),
            observability=Observability(
                host_id="epyc_vm",
                study_id="unit",
                arm="plain",
                clock_closure_status="failed_short_exit",
            ),
        )
        good = StructuralInventory(
            inherent=InherentWork(mult_ops=1000),
            first_use=CacheFirstUse(),
            occupancy=ParallelOccupancy(workers=4, active_lanes=4),
            signalling=Signalling(),
            commit=SerializedCommit(),
            observability=Observability(
                host_id="epyc_vm",
                study_id="unit",
                arm="exit",
                clock_closure_status="verified",
            ),
        )
        fc = predict_contrast_sign("M3_ComposableInterface", "cpu", good, bad)
        self.assertEqual(fc.status, "REFUSE_CLOSURE")

    def test_fair_linear_model_blocks_audit39_and_throttled(self) -> None:
        bad_39 = ObservationRecord(
            key="bad39",
            family="mix",
            block=0,
            wall_ns=10000,
            cpu_ns=10000,
            inventory=StructuralInventory(
                inherent=InherentWork(mult_ops=1_000_000),
                first_use=CacheFirstUse(),
                occupancy=ParallelOccupancy(workers=1, active_lanes=1),
                signalling=Signalling(),
                commit=SerializedCommit(),
                observability=Observability(
                    host_id="i9_39_invalid",
                    study_id="audit39",
                    arm="A",
                    clock_closure_status="verified",
                    calibration_eligible=False,
                ),
            ),
        )
        with self.assertRaises(PermissionError):
            FairLinearModel(["inherent.mult_mops"], nonnegative=True).fit([bad_39], "wall")


class RecoveredEvaluationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.report = run_evaluation(recover_all())

    def test_status_and_empty_calibration(self) -> None:
        self.assertEqual(self.report["status"], "HOLD")
        self.assertEqual(self.report["audit39_status"], "INVALID")
        self.assertEqual(self.report["calibration"], {})
        self.assertEqual(
            self.report["suite_b_retrospective_directional"]["evaluation_type"],
            "retrospective_historical_replay",
        )

    def test_return_path_progression_and_m2_negative_on_8_single(self) -> None:
        det = self.report["suite_a_tour_composition"]["details"]["return_path_5tour"]
        # M2's 1/occ scaling degrades 8/single/wall from -1.06% (M1/M3) to +9.48% (documented negative)
        self.assertLess(abs(det["8/single/wall"]["M1_FirstTourAdditive"]["signed_err_pct"]), 2.0)
        self.assertGreater(abs(det["8/single/wall"]["M2_OccScaledHeuristic"]["signed_err_pct"]), 8.0)

        p1 = self.report["suite_a_tour_composition"]["summary"]["panel_vm_1tour"]["wall"]
        self.assertEqual(p1["M3_ComposableInterface"]["refused"], 4)
        self.assertGreater(p1["M0_AdditiveWarm"]["worst_abs_err_pct"], 85.0)

    def test_retrospective_directional_scorecard_includes_falsified_signal_4v1(self) -> None:
        b = self.report["suite_b_retrospective_directional"]
        # Verify #39 signal/4096/4 vs 1 is present, resolved negative, fails M2, refused by M3
        c41 = b["cases"]["i9_4w_vs_1w_signal_short/wall"]
        self.assertEqual(c41["resolved_sign"], -1)
        self.assertFalse(c41["models"]["M2_OccScaledHeuristic"]["hit"])
        self.assertEqual(c41["models"]["M3_ComposableInterface"]["status"], "REFUSE_NON_IDENTIFIABLE")

        sc = b["scorecard"]
        self.assertGreater(sc["M0_AdditiveWarm"]["wrong"], 20)
        self.assertGreater(sc["M2_OccScaledHeuristic"]["wrong"], 5)
        self.assertEqual(sc["M3_ComposableInterface"]["wrong"], 0)
        self.assertEqual(sc["M3_ComposableInterface"]["closure_refused"], 2)

    def test_fair_nnls_and_ridge_negative_controls_fail_out_of_study_and_cross_host(self) -> None:
        nnls_w = self.report["suite_c_fair_linear_negative_controls"]["M4_FairNNLS"]["wall"]
        self.assertEqual(nnls_w["fit"]["negative_weight_count"], 0)
        self.assertEqual(nnls_w["evaluation"]["cross_host_i9_39_diagnostic"]["nonpositive_predictions"], 0)
        self.assertGreater(nnls_w["evaluation"]["out_of_study_return_path"]["median_abs_err_pct"], 15.0)
        self.assertGreater(nnls_w["evaluation"]["cross_host_i9_39_diagnostic"]["median_abs_err_pct"], 50.0)

    def test_w6_sections_wait_overlap_nonadditivity(self) -> None:
        sec = self.report["suite_d_w6_sections_commit_structure"]
        self.assertEqual(sec["file_layout_pairs"], 26)
        self.assertEqual(sec["pairs_with_wait_sum_gt_span_256k"], 26)
        self.assertGreater(sec["median_wait_sum_over_span_256k"], 1.4)


if __name__ == "__main__":
    unittest.main()

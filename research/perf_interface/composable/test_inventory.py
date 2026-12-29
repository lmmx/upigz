"""Regression tests for executable structural inventories, recovery, and identifiability."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.identifiability import (
        TIER_1,
        TIER_2,
        TIER_3,
        TIER_4,
        cross_host_identifiability_audit,
        design_identifiability,
    )
    from composable.inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        enforce_calibration_gate,
    )
    from composable.recover import recover_all, recovery_summary
else:
    from .identifiability import (
        TIER_1,
        TIER_2,
        TIER_3,
        TIER_4,
        cross_host_identifiability_audit,
        design_identifiability,
    )
    from .inventory import (
        CacheFirstUse,
        InherentWork,
        Observability,
        ObservationRecord,
        ParallelOccupancy,
        SerializedCommit,
        Signalling,
        StructuralInventory,
        enforce_calibration_gate,
    )
    from .recover import recover_all, recovery_summary


def _make_record(
    key: str,
    *,
    mult_ops: int = 0,
    steady_steps: int = 0,
    first_tour_steps: int = 0,
    distinct_chains: int = 0,
    chains_per_lane: float = 0.0,
    same_set_collision_degree: int = 0,
    stage_bytes: int = 0,
    serial_commit_bytes: int = 0,
    bursts: int = 0,
    jobs: int = 0,
    unproductive_wakes: int = 0,
    cross_cpu: float = 0.0,
    mutex_acqs: int = 0,
    host_id: str = "synthetic_vm",
    study_id: str = "unit",
    closure: str = "verified",
    eligible: bool = False,
    throttled: bool = False,
    wall_ns: int = 10000,
    cpu_ns: int = 10000,
) -> ObservationRecord:
    inv = StructuralInventory(
        inherent=InherentWork(
            mult_ops=mult_ops,
            steady_steps=steady_steps,
            stage_bytes=stage_bytes,
        ),
        first_use=CacheFirstUse(
            first_tour_steps=first_tour_steps,
            backing="huge" if distinct_chains else "none",
            distinct_chains=distinct_chains,
            chains_per_lane=chains_per_lane,
            same_set_collision_degree=same_set_collision_degree,
        ),
        occupancy=ParallelOccupancy(workers=1, active_lanes=1),
        signalling=Signalling(
            policy="signal" if bursts else "none",
            bursts=bursts,
            jobs=jobs,
            observed_returns=jobs + unproductive_wakes,
            unproductive_wakes=unproductive_wakes,
            cross_cpu_wake_fraction=cross_cpu,
        ),
        commit=SerializedCommit(
            policy="inside" if serial_commit_bytes else "none",
            mutex_acquisitions=mutex_acqs,
            serial_commit_bytes=serial_commit_bytes,
        ),
        observability=Observability(
            host_id=host_id,
            study_id=study_id,
            arm="A",
            clock_closure_status=closure,
            calibration_eligible=eligible,
            throttled=throttled,
        ),
    )
    return ObservationRecord(
        key=key, family="synthetic", block=0, wall_ns=wall_ns, cpu_ns=cpu_ns, inventory=inv
    )


class InventoryContractTests(unittest.TestCase):
    def test_spent_39_cannot_be_calibration_eligible(self) -> None:
        with self.assertRaises(ValueError):
            Observability(
                host_id="i9_39_invalid",
                study_id="audit39",
                arm="A",
                clock_closure_status="verified",
                calibration_eligible=True,
            )

    def test_throttled_cannot_be_calibration_eligible(self) -> None:
        with self.assertRaises(ValueError):
            Observability(
                host_id="epyc_vm",
                study_id="test",
                arm="A",
                clock_closure_status="verified",
                calibration_eligible=True,
                throttled=True,
            )

    def test_calibration_gate_rejects_invalid_and_closure_failure(self) -> None:
        bad_39 = _make_record("a", host_id="i9_39_invalid", eligible=False)
        with self.assertRaises(PermissionError):
            enforce_calibration_gate([bad_39])
        bad_closure = _make_record("b", closure="failed_short_exit", eligible=True)
        with self.assertRaises(PermissionError):
            enforce_calibration_gate([bad_closure])
        good = _make_record("c", closure="verified", eligible=True)
        enforce_calibration_gate([good])

    def test_occupancy_refused_under_clock_closure_failure(self) -> None:
        rec = _make_record("bad_cpu", closure="failed_short_exit", wall_ns=1000, cpu_ns=400)
        with self.assertRaises(ValueError):
            rec.realized_occupancy()
        with self.assertRaises(ValueError):
            rec.idle_wall_gap_ns()

    def test_set_collision_bounded_by_distinct_chains(self) -> None:
        with self.assertRaises(ValueError):
            CacheFirstUse(distinct_chains=4, same_set_collision_degree=5)

    def test_algebraic_rank_detects_exact_collinearity_and_full_rank(self) -> None:
        # Collinear: same_set_collision_degree == 4 * chains_per_lane across every row
        confounded = [
            _make_record(
                f"c{k}",
                first_tour_steps=1_000_000,
                distinct_chains=4 * k,
                chains_per_lane=float(k),
                same_set_collision_degree=4 * k,
            )
            for k in (1, 2, 5)
        ]
        feat = [
            "first_use.first_tour_msteps",
            "first_use.chains_per_lane_x_msteps",
            "first_use.set_collision_x_msteps",
        ]
        a1 = design_identifiability(confounded, features=feat)
        self.assertFalse(a1["full_rank"])
        self.assertEqual(a1["rank"], 2)
        self.assertEqual(a1["nullity"], 1)

        # Orthogonal control: add staggered layout (chains_per_lane=5, same_set_collision_degree=2)
        deconfounded = confounded + [
            _make_record(
                "staggered",
                first_tour_steps=1_000_000,
                distinct_chains=20,
                chains_per_lane=5.0,
                same_set_collision_degree=2,
            )
        ]
        a2 = design_identifiability(deconfounded, features=feat)
        self.assertTrue(a2["full_rank"])
        self.assertEqual(a2["rank"], 3)
        self.assertEqual(a2["nullity"], 0)


class RecoveredTracesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.datasets = recover_all()
        cls.audit = cross_host_identifiability_audit(cls.datasets)

    def test_all_12_datasets_recovered_with_zero_calibration_eligibility(self) -> None:
        summary = recovery_summary(self.datasets)
        self.assertEqual(summary["status"], "HOLD")
        self.assertEqual(summary["audit39_status"], "INVALID")
        self.assertEqual(len(summary["datasets"]), 12)
        self.assertEqual(summary["total_records"], 19464)
        for name, info in summary["datasets"].items():
            self.assertEqual(info["calibration_eligible"], 0, f"{name} must not calibrate")
        self.assertEqual(summary["datasets"]["cache_stress"]["throttled_records"], 792)
        self.assertEqual(summary["datasets"]["panel_vm"]["throttled_records"], 110)

    def test_audit39_records_rejected_by_calibration_gate(self) -> None:
        with self.assertRaises(PermissionError):
            enforce_calibration_gate(self.datasets["i9_39_diagnostic"][:1])

    def test_identifiability_tiers_and_known_null_spaces(self) -> None:
        self.assertEqual(self.audit["status"], "HOLD")
        self.assertEqual(self.audit["audit39_status"], "INVALID")
        self.assertEqual(self.audit["calibration"], {})
        epyc_rank = self.audit["algebraic_rank_audits"]["epyc_combined_arm_A"]
        self.assertFalse(epyc_rank["full_rank"])
        self.assertGreaterEqual(epyc_rank["nullity"], 3)
        self.assertIn("occupancy.smt_packed_x_mops", epyc_rank["unexercised_features"])

        cls = self.audit["classifications"]
        self.assertEqual(cls["accounting.wall_occupancy_identity"]["tier"], TIER_1)
        self.assertEqual(cls["commit.wait_overlap_nonadditivity"]["tier"], TIER_1)
        self.assertEqual(cls["signalling.broadcast_cpu_gt_signal_cpu"]["tier"], TIER_2)
        self.assertEqual(cls["commit.inside_wall_gt_outside_wall"]["tier"], TIER_2)
        self.assertEqual(cls["first_use.return_to_chain_excess"]["tier"], TIER_3)
        self.assertEqual(cls["commit.inside_minus_outside_cpu"]["tier"], TIER_4)
        self.assertEqual(cls["signalling.broadcast_minus_signal_wall"]["tier"], TIER_4)
        self.assertEqual(cls["first_use.capacity_vs_set_index_conflict"]["tier"], TIER_4)
        self.assertEqual(cls["observability.unclosed_short_exit_cpu"]["tier"], TIER_4)


if __name__ == "__main__":
    unittest.main()

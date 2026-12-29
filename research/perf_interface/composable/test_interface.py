"""Unit and integration tests for the composable interface facade, chart, and 3-host synthesis."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest
import xml.etree.ElementTree as ET

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable import chart, interface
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
else:
    from . import chart, interface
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


def _sample_inv(
    *,
    host_id: str = "test_vm",
    sig_policy: str = "signal",
    commit_policy: str = "outside",
    serial_bytes: int = 0,
    stage_bytes: int = 0,
    smt_packed_fraction: float = 0.0,
    first_tour_steps: int = 0,
    chains_per_lane: float = 0.0,
    distinct_chains: int = 0,
    closure: str = "verified",
) -> StructuralInventory:
    return StructuralInventory(
        inherent=InherentWork(mult_ops=100_000, stage_bytes=stage_bytes),
        first_use=CacheFirstUse(
            first_tour_steps=first_tour_steps,
            distinct_chains=distinct_chains,
            chains_per_lane=chains_per_lane,
        ),
        occupancy=ParallelOccupancy(
            workers=4,
            active_lanes=4,
            physical_cores=2,
            smt_packed_fraction=smt_packed_fraction,
            concurrent_bw_lanes=4 if (stage_bytes > 0 and serial_bytes == 0) else 0,
        ),
        signalling=Signalling(
            policy=sig_policy,
            jobs=400,
            bursts=400,
            unproductive_wakes=1200 if sig_policy == "broadcast" else 0,
        ),
        commit=SerializedCommit(
            policy=commit_policy,
            mutex_acquisitions=800,
            burst_contention_width=1 if stage_bytes == 0 else 4,
            serial_commit_bytes=serial_bytes,
        ),
        observability=Observability(
            host_id=host_id,
            study_id="unit_test",
            arm="A",
            clock_closure_status=closure,
            calibration_eligible=False,
        ),
    )


class ComposableInterfaceContractTests(unittest.TestCase):
    def setUp(self) -> None:
        self.iface = interface.ComposableInterface()

    def test_governance_invariants_hold_and_invalid(self) -> None:
        self.assertEqual(self.iface.status, "HOLD")
        self.assertEqual(self.iface.audit39_status, "INVALID")
        self.assertEqual(self.iface.calibration_map(), {})
        rec = ObservationRecord("k", "cpu", 0, 1000, 1000, _sample_inv())
        with self.assertRaises(PermissionError):
            self.iface.verify_calibration_eligibility([rec])

    def test_compare_contrast_tier2_tier3_tier4_closure_and_orthogonality(self) -> None:
        bcast = _sample_inv(sig_policy="broadcast")
        sig = _sample_inv(sig_policy="signal")
        # Broadcast vs signal CPU -> Tier 2 (+1), strictly antisymmetric
        fc_cpu = self.iface.compare_contrast("cpu", bcast, sig)
        self.assertEqual(fc_cpu.status, "PREDICT")
        self.assertEqual(fc_cpu.predicted_sign, 1)
        fc_cpu_rev = self.iface.compare_contrast("cpu", sig, bcast)
        self.assertEqual(fc_cpu_rev.status, "PREDICT")
        self.assertEqual(fc_cpu_rev.predicted_sign, -1)
        # Broadcast vs signal wall -> Tier 4 refusal
        self.assertEqual(self.iface.compare_contrast("wall", bcast, sig).status, "REFUSE_NON_IDENTIFIABLE")

        # Inside vs outside wall -> Tier 2 (+1), CPU -> Tier 4 refusal
        ins = _sample_inv(commit_policy="inside", stage_bytes=32768 * 400, serial_bytes=32768 * 400)
        out = _sample_inv(commit_policy="outside", stage_bytes=32768 * 400, serial_bytes=0)
        self.assertEqual(self.iface.compare_contrast("wall", ins, out).predicted_sign, 1)
        self.assertEqual(self.iface.compare_contrast("cpu", ins, out).status, "REFUSE_NON_IDENTIFIABLE")

        # Confounded inside (packed) vs outside (spread) -> refused by facade orthogonality guard
        ins_packed = _sample_inv(
            commit_policy="inside", stage_bytes=32768 * 400, serial_bytes=32768 * 400, smt_packed_fraction=1.0
        )
        self.assertEqual(self.iface.compare_contrast("wall", ins_packed, out).status, "REFUSE_NON_IDENTIFIABLE")

        # Any non-verified clock_closure_status refuses CPU (not only failed_short_exit)
        for bad_closure in ("failed_short_exit", "wall_only", "observer_perturbed", "unverified_live_pool"):
            bad = _sample_inv(sig_policy="broadcast", closure=bad_closure)
            self.assertEqual(self.iface.compare_contrast("cpu", bad, sig).status, "REFUSE_CLOSURE")

        # Tier-3 chains_per_lane allowed same-host, refused cross-host or when commit/sig confounded
        hi_ch = _sample_inv(first_tour_steps=819200, distinct_chains=20, chains_per_lane=5.0)
        lo_ch = _sample_inv(first_tour_steps=819200, distinct_chains=4, chains_per_lane=1.0)
        self.assertEqual(
            self.iface.compare_contrast("wall", hi_ch, lo_ch, cross_host=False).predicted_sign, 1
        )
        self.assertEqual(
            self.iface.compare_contrast("wall", hi_ch, lo_ch, cross_host=True).status,
            "REFUSE_NON_IDENTIFIABLE",
        )
        hi_other_host = _sample_inv(
            host_id="other_host", first_tour_steps=819200, distinct_chains=20, chains_per_lane=5.0
        )
        self.assertEqual(
            self.iface.compare_contrast("wall", hi_other_host, lo_ch, cross_host=False).status,
            "REFUSE_NON_IDENTIFIABLE",
        )
        hi_confounded = _sample_inv(
            sig_policy="broadcast", first_tour_steps=819200, distinct_chains=20, chains_per_lane=5.0
        )
        self.assertEqual(
            self.iface.compare_contrast("wall", hi_confounded, lo_ch, cross_host=False).status,
            "REFUSE_NON_IDENTIFIABLE",
        )

    def test_compose_tours_validation_order_and_half_drift_guard(self) -> None:
        # Clean anchor within <=15% A/A and <=20% half-drift -> predicts cleanly
        fc_ok = self.iface.compose_tours(
            "cpu",
            t0_ns=20e6,
            t1_ns=35e6,
            walk_ns=25e6,
            walk_steps=1 << 22,
            target_tours=5,
            jobs=400,
            nodes=2048,
            anchor_occ=0.75,
            anchor_aa_floor=0.04,
            anchor_half_drift=0.08,
        )
        self.assertEqual(fc_ok.status, "PREDICT")
        self.assertIsNotNone(fc_ok.predicted_ns)

        # Chronological drift > 20% (CP75 H3 n=20 t=5 shift regime) -> ABSTAIN_NOISE
        fc_drift = self.iface.compose_tours(
            "cpu",
            t0_ns=20e6,
            t1_ns=35e6,
            walk_ns=25e6,
            walk_steps=1 << 22,
            target_tours=5,
            jobs=400,
            nodes=2048,
            anchor_occ=0.75,
            anchor_aa_floor=0.04,
            anchor_half_drift=0.386,
        )
        self.assertEqual(fc_drift.status, "ABSTAIN_NOISE")

        # Invalid core arguments ALWAYS raise ValueError (never silently refused)
        with self.assertRaises(ValueError):
            self.iface.compose_tours(
                "cpu",
                t0_ns=20e6,
                t1_ns=35e6,
                walk_ns=25e6,
                walk_steps=0,
                target_tours=5,
                jobs=0,
                nodes=0,
                anchor_occ=0.75,
                anchor_half_drift=0.50,
            )
        with self.assertRaises(ValueError):
            self.iface.compose_tours(
                "cpu",
                t0_ns=20e6,
                t1_ns=35e6,
                walk_ns=25e6,
                walk_steps=1 << 22,
                target_tours=5,
                jobs=400,
                nodes=2048,
                anchor_occ=0.75,
                anchor_half_drift=True,  # type: ignore[arg-type]
            )

    def test_three_host_synthesis_consistency_and_svg_determinism(self) -> None:
        synth = interface.synthesize_three_host_evidence()
        self.assertEqual(synth["status"], "HOLD")
        self.assertEqual(synth["audit39_status"], "INVALID")
        self.assertEqual(synth["calibration"], {})
        self.assertEqual(synth["record_inventory"]["total_records"], 26280)
        self.assertEqual(synth["record_inventory"]["calibration_eligible_records"], 0)
        self.assertEqual(synth["algebraic_rank_comparison"]["xeon_controls_arm_A"]["rank"], 18)
        self.assertEqual(synth["algebraic_rank_comparison"]["xeon_controls_arm_A"]["nullity"], 0)
        self.assertEqual(
            synth["three_host_tier_counts"],
            {
                "TIER_1_EXACT_INVARIANT": 2,
                "TIER_2_PORTABLE_SIGN": 4,
                "TIER_3_HOST_LOCAL_IDENTIFIABLE": 1,
                "TIER_4_NON_IDENTIFIABLE_WITHOUT_PHYSICAL": 7,
            },
        )
        # Exact failure accounting and zero true S1 closure failures on Linux 6.18.65
        q = synth["xeon_quality_summary"]
        self.assertEqual(q["s1_raw_4w_expected_closure_failures"], 0)
        self.assertEqual(q["s1_to_s4_wall_failures"], 99)
        self.assertEqual(q["s1_to_s4_cpu_failures"], 20)
        self.assertEqual(q["total_wall_failures"], 136)
        self.assertEqual(q["total_cpu_failures"], 43)
        self.assertEqual(q["total_ratio_failures"], 5)
        self.assertGreater(q["s5_thp_compaction_carryover"]["spread"]["first_child_wall_median_ms"], 200.0)
        self.assertLess(q["s5_thp_compaction_carryover"]["spread"]["second_child_wall_median_ms"], 50.0)

        # Matched non-page full-rank 18/18 Xeon NNLS still collapses cross-host (including #39 cpu cells)
        fr = synth["fair_linear_negative_controls"]["full_rank_18_xeon_to_epyc_and_i9"]
        self.assertEqual(fr["targets"]["epyc_nonpage_clean"]["M4_FullRank_Xeon_NNLS"]["wall"]["cells"], 30)
        self.assertEqual(fr["targets"]["i9_39_nonpage_diagnostic"]["M4_FullRank_Xeon_NNLS"]["wall"]["cells"], 70)
        self.assertGreater(fr["targets"]["epyc_nonpage_clean"]["M4_FullRank_Xeon_NNLS"]["wall"]["median_abs_err_pct"], 50.0)
        self.assertGreater(fr["targets"]["i9_39_nonpage_diagnostic"]["M4_FullRank_Xeon_NNLS"]["wall"]["median_abs_err_pct"], 100.0)
        self.assertEqual(fr["clean_ratio_train_rank"], 18)

        # Prospective M3 perfection
        m3p = synth["prospective_xeon_scorecard"]["M3_ComposableInterface"]
        self.assertEqual(m3p["correct"], 18)
        self.assertEqual(m3p["wrong"], 0)
        self.assertEqual(m3p["called_on_unresolved_tie"], 0)

        # SVG XML validity & byte-exact determinism
        svg = chart.render_svg()
        ET.fromstring(svg)
        self.assertIn("Status: HOLD", svg)
        self.assertIn("#39: INVALID", svg)
        self.assertEqual(svg, (Path(__file__).resolve().parent / "identifiability.svg").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()

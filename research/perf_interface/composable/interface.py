"""Composable validated performance interface and three-host identifiability synthesis.

Delivers the public interface separating the five cost mechanisms:
  1. InherentWork       (compute, steady pointer walk, staging, rewrite, out-of-lock alloc, unmap)
  2. CacheFirstUse      (first-tour refill, per-lane chain count, colliding peers, page first-touch)
  3. ParallelOccupancy  (active lanes, concurrent bandwidth, SMT sibling packing, claim imbalance)
  4. Signalling         (bursts, cross-CPU wakes, unproductive broadcast wakes, wake policy)
  5. SerializedCommit   (mutex acquisitions, serial commit bytes, in-lock alloc, overlap witnesses)
plus Observability      (clock closure status, A/A noise floor, throttle status, calibration gate).

Preserves #39 INVALID and the CP71 calibration HOLD. Exports zero speculative price
coefficients and refuses every Tier-4 non-identifiable cross-host or unclosed contrast.
"""

from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict
import json
import math
from pathlib import Path
from statistics import median
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.controls import xeon_controls as xc
    from composable.evaluate import run_evaluation as evaluate_retrospective
    from composable.identifiability import (
        TIER_1,
        TIER_2,
        TIER_3,
        TIER_4,
        _paired_sign_counts,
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
        require,
    )
    from composable.models import (
        FairLinearModel,
        Forecast,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from composable.recover import recover_all
    from composable.xeon_eval import evaluate_xeon
else:
    from .controls import xeon_controls as xc
    from .evaluate import run_evaluation as evaluate_retrospective
    from .identifiability import (
        TIER_1,
        TIER_2,
        TIER_3,
        TIER_4,
        _paired_sign_counts,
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
        require,
    )
    from .models import (
        FairLinearModel,
        Forecast,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from .recover import recover_all
    from .xeon_eval import evaluate_xeon

HERE = Path(__file__).resolve().parent
DEFAULT_XEON_DIR = HERE / "controls" / "xeon-vm"

CONTRACT_VERSION = "composable-v1"
STATUS = "HOLD"
AUDIT39_STATUS = "INVALID"

MECHANISM_FAMILIES = (
    "inherent_work",
    "cache_first_use",
    "parallel_occupancy",
    "signalling",
    "serialized_commit",
    "observability",
)


class ComposableInterface:
    """Regime-gated structural performance interface (M3_ComposableInterface).

    Unlike linear price fits, this interface separates structural accounting from
    host-dependent pricing:
      * Verifies algebraic rank and null-space collinearities before any fit attempt.
      * Enforces hard clock-closure and calibration-eligibility gates (preserving
        #39 INVALID and CP71 calibration HOLD).
      * Answers only Tier-1 exact invariants, Tier-2 portable contrast signs, and
        Tier-3 same-host anchored compositions within validated stability regimes.
      * Explicitly refuses every Tier-4 non-identifiable, unclosed, or confounded query.
    """

    contract_version: str = CONTRACT_VERSION
    status: str = STATUS
    audit39_status: str = AUDIT39_STATUS

    def calibration_map(self) -> dict[str, float]:
        """Hardware calibration map (strictly empty under CP71 HOLD)."""
        return {}

    def verify_calibration_eligibility(self, records: list[ObservationRecord]) -> None:
        """Raise PermissionError if any record violates physical calibration eligibility."""
        enforce_calibration_gate(records)

    def audit_design_rank(
        self,
        records: list[ObservationRecord],
        *,
        centered: bool = False,
    ) -> dict:
        """Compute deterministic algebraic rank, nullity, raw-unit null space, and VIF."""
        return design_identifiability(records, centered=centered)

    def compare_contrast(
        self,
        clock: str,
        lhs: StructuralInventory,
        rhs: StructuralInventory,
        *,
        cross_host: bool = True,
    ) -> Forecast:
        """Predict contrast sign (lhs vs rhs) or explicitly refuse under Tier-4 / closure.

        Enforces strict facade preconditions on top of frozen M3_ComposableInterface:
          * Any non-verified clock_closure_status refuses CPU queries (`REFUSE_CLOSURE`).
          * Cross-host queries (either `cross_host=True` or distinct `host_id`s) refuse
            Tier-3 host-local contrasts (`REFUSE_NON_IDENTIFIABLE`).
          * Single-factor orthogonality: contrasts that simultaneously alter unrelated
            orthogonal mechanisms (e.g., SMT packing alongside serialized commit, or
            commit/signalling policy alongside `chains_per_lane`) are refused.
        """
        require(clock in ("wall", "cpu"), "clock must be 'wall' or 'cpu'")
        require(type(cross_host) is bool, "cross_host must be bool")

        if clock == "cpu" and (
            lhs.observability.clock_closure_status != "verified"
            or rhs.observability.clock_closure_status != "verified"
        ):
            return Forecast(
                model="M3_ComposableInterface",
                clock=clock,
                status="REFUSE_CLOSURE",
                tier=TIER_4,
                reason=(
                    "CPU contrast refused because clock_closure_status is not verified "
                    f"({lhs.observability.clock_closure_status} vs {rhs.observability.clock_closure_status})"
                ),
            )

        effective_cross_host = cross_host or (lhs.observability.host_id != rhs.observability.host_id)
        fc = predict_contrast_sign(
            "M3_ComposableInterface",
            clock,
            lhs,
            rhs,
            cross_host=effective_cross_host,
        )
        if fc.status != "PREDICT":
            return fc

        if effective_cross_host and fc.tier == TIER_3:
            return Forecast(
                model="M3_ComposableInterface",
                clock=clock,
                status="REFUSE_NON_IDENTIFIABLE",
                tier=TIER_4,
                reason="Host-local Tier-3 contrast cannot be asserted cross-host without same-host anchor",
            )

        # Single-factor orthogonality guards on arbitrary caller inventories
        smt_differs = abs(lhs.occupancy.smt_packed_fraction - rhs.occupancy.smt_packed_fraction) > 1e-9
        if lhs.commit.serial_commit_bytes != rhs.commit.serial_commit_bytes and smt_differs:
            return Forecast(
                model="M3_ComposableInterface",
                clock=clock,
                status="REFUSE_NON_IDENTIFIABLE",
                tier=TIER_4,
                reason="Confounded contrast: serial commit bytes and SMT packing both changed",
            )
        if lhs.first_use.chains_per_lane != rhs.first_use.chains_per_lane and (
            smt_differs
            or lhs.commit.policy != rhs.commit.policy
            or lhs.signalling.policy != rhs.signalling.policy
        ):
            return Forecast(
                model="M3_ComposableInterface",
                clock=clock,
                status="REFUSE_NON_IDENTIFIABLE",
                tier=TIER_4,
                reason="Confounded contrast: chains_per_lane changed alongside commit, signalling, or SMT policy",
            )
        return fc

    def compose_tours(
        self,
        clock: str,
        *,
        t0_ns: float,
        t1_ns: float | None,
        walk_ns: float,
        walk_steps: int,
        target_tours: int,
        jobs: int,
        nodes: int,
        anchor_occ: float | None,
        anchor_imbalance: float = 1.0,
        same_host: bool = True,
        anchor_aa_floor: float | None = None,
        anchor_half_drift: float | None = None,
        set_conflict_changed: bool = False,
    ) -> Forecast:
        """Compose target-tour cost from same-host anchors with explicit stability refusals.

        Delegates core validation and composition to frozen `compose_tour_models()` first
        so invalid arguments always raise `ValueError`. In addition to M3's 15% anchor A/A
        noise gate, enforces CP62's 20% chronological half-drift stability gate when
        `anchor_half_drift` is provided (motivated by CP75 H3's chronological bimodal shift
        on Xeon n=20 t=5 where half-drift reached 38.6% CPU / 48.8% wall).
        """
        require(type(same_host) is bool, "same_host must be bool")
        require(type(set_conflict_changed) is bool, "set_conflict_changed must be bool")
        if anchor_half_drift is not None:
            require(
                isinstance(anchor_half_drift, (int, float))
                and type(anchor_half_drift) is not bool
                and math.isfinite(anchor_half_drift)
                and anchor_half_drift >= 0.0,
                "anchor_half_drift must be a finite non-negative float",
            )

        preds = compose_tour_models(
            clock,
            t0_ns=t0_ns,
            t1_ns=t1_ns,
            walk_ns=walk_ns,
            walk_steps=walk_steps,
            target_tours=target_tours,
            jobs=jobs,
            nodes=nodes,
            anchor_occ=anchor_occ,
            anchor_imbalance=anchor_imbalance,
            same_host=same_host,
            anchor_aa_floor=anchor_aa_floor,
            set_conflict_changed=set_conflict_changed,
        )
        fc = preds["M3_ComposableInterface"]
        if fc.status == "PREDICT" and anchor_half_drift is not None and anchor_half_drift > 0.20:
            return Forecast(
                model="M3_ComposableInterface",
                clock=clock,
                status="ABSTAIN_NOISE",
                predicted_ns=fc.predicted_ns,
                interval_ns=fc.interval_ns,
                tier=TIER_3,
                reason=(
                    f"Anchor chronological half-drift ({anchor_half_drift * 100:.1f}%) "
                    "exceeds 20% CP62 stability gate"
                ),
                mechanism_breakdown=fc.mechanism_breakdown,
            )
        return fc


def _cell_medians(records: list[ObservationRecord]) -> list[ObservationRecord]:
    by_k: dict[str, list[ObservationRecord]] = defaultdict(list)
    for r in records:
        by_k[r.key].append(r)
    out = []
    for k in sorted(by_k):
        rs = by_k[k]
        out.append(
            ObservationRecord(
                key=k,
                family=rs[0].family,
                block=0,
                wall_ns=int(round(median(x.wall_ns for x in rs))),
                cpu_ns=int(round(median(x.cpu_ns for x in rs))),
                inventory=rs[0].inventory,
            )
        )
    return out


def _eval_linear_on_targets(
    train_meds: list[ObservationRecord],
    features: list[str],
    targets: list[tuple[str, list[ObservationRecord]]],
) -> dict[str, dict]:
    targets_out: dict[str, dict] = {}
    for target_name, eval_cells in targets:
        t_res: dict[str, dict] = {}
        for m_name, nonneg in (
            ("M4_FullRank_Xeon_Ridge", False),
            ("M4_FullRank_Xeon_NNLS", True),
        ):
            t_res[m_name] = {}
            for clock in ("wall", "cpu"):
                mdl = FairLinearModel(features, nonnegative=nonneg, ridge=1e-4).fit(train_meds, clock)
                errs = []
                nonpos = 0
                for rec in eval_cells:
                    obs = float(getattr(rec, f"{clock}_ns"))
                    pred = mdl.predict_ns(rec.inventory)
                    if pred <= 0.0:
                        nonpos += 1
                    errs.append(relative_error_pct(pred, obs))
                t_res[m_name][clock] = {
                    "cells": len(errs),
                    "median_abs_err_pct": median_abs_error(errs),
                    "worst_abs_err_pct": round(max(abs(e) for e in errs), 2),
                    "nonpositive_predictions": nonpos,
                    "negative_weights": sum(1 for v in mdl.weights.values() if v < 0),
                }
        targets_out[target_name] = t_res
    return targets_out


def full_rank_xeon_negative_controls(
    xeon_records: list[ObservationRecord],
    recovered: dict[str, list[ObservationRecord]],
    xeon_review: dict,
) -> dict:
    """Test whether achieving exact full rank 18/18 on Xeon rescues linear cross-host transfer.

    Fits fair zero-intercept, per-lane parallel-normalized, relative-weighted Ridge and
    NNLS models on full-rank 18/18 Xeon VM Arm A cell medians (both all 120 Arm A cells
    and the 113 clean-ratio cells excluding the 3 ratio-failing cases, which also retain
    exact rank 18/18), then evaluates cross-host on:
      * matched non-page targets (`epyc_nonpage_clean`, `i9_39_nonpage_diagnostic`,
        including #39 cpu cells with verified closure — apples-to-apples with EPYC M4), and
      * all-family targets including `pages` (`epyc_all_clean`, `i9_39_all_diagnostic`).
    """
    xeon_arm_a = [r for r in xeon_records if r.inventory.observability.arm == "A"]
    xeon_rank = design_identifiability(xeon_arm_a)
    require(xeon_rank["full_rank"] and xeon_rank["rank"] == 18, "Xeon Arm A must be full rank 18/18")

    ratio_fail_cases = {f.split()[0].rsplit("/", 2)[0] for f in xeon_review["failures"] if f.endswith(" ratio")}
    xeon_clean_a = [r for r in xeon_arm_a if r.key.rsplit("/", 2)[0] not in ratio_fail_cases]
    clean_rank = design_identifiability(xeon_clean_a)
    require(clean_rank["full_rank"] and clean_rank["rank"] == 18, "Clean-ratio Xeon Arm A must stay rank 18/18")

    train_all = _cell_medians(xeon_arm_a)
    train_clean = _cell_medians(xeon_clean_a)
    all_18 = list(train_all[0].inventory.design_feature_map().keys())

    epyc_all_rows = [
        r
        for r in recovered["panel_vm"]
        if r.inventory.observability.arm == "A"
        and not r.inventory.observability.throttled
        and r.inventory.observability.clock_closure_status != "failed_short_exit"
    ]
    epyc_nonpage = _cell_medians([r for r in epyc_all_rows if r.family in ("cache", "queue", "mix", "cpu")])
    epyc_all = _cell_medians(epyc_all_rows)

    # Match evaluate.py: include #39 arm A plus verified-closure #39 cpu rows (arm plain/exit)
    i9_all_rows = [
        r
        for r in recovered["i9_39_diagnostic"]
        if (
            r.inventory.observability.arm == "A"
            or (
                r.family == "cpu"
                and r.inventory.observability.arm in ("plain", "exit")
                and r.inventory.observability.clock_closure_status != "failed_short_exit"
            )
        )
    ]
    i9_nonpage = _cell_medians([r for r in i9_all_rows if r.family in ("cache", "queue", "mix", "cpu")])
    i9_all = _cell_medians(i9_all_rows)

    eval_targets = [
        ("epyc_nonpage_clean", epyc_nonpage),
        ("i9_39_nonpage_diagnostic", i9_nonpage),
        ("epyc_all_clean", epyc_all),
        ("i9_39_all_diagnostic", i9_all),
    ]
    return {
        "train_host": "xeon_vm_4vcpu",
        "train_cells": len(train_all),
        "train_rank": xeon_rank["rank"],
        "train_nullity": xeon_rank["nullity"],
        "train_condition_number": xeon_rank["condition_number"],
        "clean_ratio_train_cells": len(train_clean),
        "clean_ratio_train_rank": clean_rank["rank"],
        "clean_ratio_excluded_cases": sorted(ratio_fail_cases),
        "targets": _eval_linear_on_targets(train_all, all_18, eval_targets),
        "clean_ratio_targets": _eval_linear_on_targets(train_clean, all_18, eval_targets[:2]),
    }


def _xeon_quality_breakdown(xeon_review: dict, xeon_records: list[ObservationRecord]) -> dict:
    """Compute exact per-study wall/CPU/ratio failure counts and S5 THP / S2 drift diagnostics live."""
    by_study: dict[str, dict[str, int]] = defaultdict(lambda: {"wall": 0, "cpu": 0, "ratio": 0, "total": 0})
    for msg in xeon_review["failures"]:
        parts = msg.split()
        study = parts[0].split("/")[0]
        clock = parts[1]
        by_study[study]["total"] += 1
        if clock in ("wall", "cpu"):
            by_study[study][clock] += 1
        if msg.endswith(" ratio"):
            by_study[study]["ratio"] += 1

    s1_s4_wall = sum(by_study[s]["wall"] for s in ("S1_closure", "S2_firstuse", "S3_signal", "S4_commit"))
    s1_s4_cpu = sum(by_study[s]["cpu"] for s in ("S1_closure", "S2_firstuse", "S3_signal", "S4_commit"))
    all_wall = sum(v["wall"] for v in by_study.values())
    all_cpu = sum(v["cpu"] for v in by_study.values())
    all_ratio = sum(v["ratio"] for v in by_study.values())

    # Live diagnosis of S5_pages/huge/first back-to-back Linux THP compaction carryover
    s5_by_key: dict[str, list[ObservationRecord]] = defaultdict(list)
    for r in xeon_records:
        if r.key.startswith("S5_pages/huge/2/0/0/0/0/0/0/") and r.key.endswith("/first"):
            s5_by_key[r.key].append(r)
    thp_carryover = {}
    for place in ("spread", "packed"):
        a_rows = sorted(s5_by_key[f"S5_pages/huge/2/0/0/0/0/0/0/{place}/A/first"], key=lambda x: x.block)
        b_rows = sorted(s5_by_key[f"S5_pages/huge/2/0/0/0/0/0/0/{place}/B/first"], key=lambda x: x.block)
        # In mirrored schedule, A runs first on even blocks, B runs first on odd blocks
        first_wall_ms = []
        second_wall_ms = []
        for blk in range(len(a_rows)):
            if blk % 2 == 0:
                first_wall_ms.append(a_rows[blk].wall_ns / 1e6)
                second_wall_ms.append(b_rows[blk].wall_ns / 1e6)
            else:
                first_wall_ms.append(b_rows[blk].wall_ns / 1e6)
                second_wall_ms.append(a_rows[blk].wall_ns / 1e6)
        thp_carryover[place] = {
            "first_child_wall_median_ms": round(median(first_wall_ms), 2),
            "second_child_wall_median_ms": round(median(second_wall_ms), 2),
            "b_over_a_wall_ratio": xeon_review["diagnostics"][f"S5_pages/huge/2/0/0/0/0/0/0/{place}/B/first"]["wall_vs_A"]["ratio"],
            "b_over_a_cpu_ratio": xeon_review["diagnostics"][f"S5_pages/huge/2/0/0/0/0/0/0/{place}/B/first"]["cpu_vs_A"]["ratio"],
        }

    # Live diagnosis of S2_firstuse n=20 t=5 chronological bimodal shift (blocks 0-8 vs 9-23)
    s2_shift = {}
    for mode in ("aligned", "staggered", "lane"):
        key = f"S2_firstuse/{mode}/20/4096/400/100/7402/5/0/all4/A/run"
        rows = sorted([r for r in xeon_records if r.key == key], key=lambda x: x.block)
        s2_shift[f"n20_{mode}_t5"] = {
            "blocks_0_to_8_cpu_median_ms": round(median(r.cpu_ns for r in rows[:9]) / 1e6, 2),
            "blocks_9_to_23_cpu_median_ms": round(median(r.cpu_ns for r in rows[9:]) / 1e6, 2),
            "half_drift_cpu": xeon_review["diagnostics"][key]["cpu"][1],
            "half_drift_wall": xeon_review["diagnostics"][key]["wall"][1],
        }

    return {
        "quality_pass": xeon_review["quality_pass"],
        "elapsed_s": xeon_review["elapsed_s"],
        "failure_count": xeon_review["failure_count"],
        "s1_raw_4w_expected_closure_failures": xeon_review["s1_raw_4w_expected_closure_failures"],
        "tail_count": xeon_review["tail_count"],
        "throttled_blocks": xeon_review["throttled_blocks"],
        "s1_x_zero_entry_threads": xeon_review["s1_x_zero_entry_threads"],
        "failures_by_study": {k: dict(by_study[k]) for k in sorted(by_study)},
        "s1_to_s4_wall_failures": s1_s4_wall,
        "s1_to_s4_cpu_failures": s1_s4_cpu,
        "total_wall_failures": all_wall,
        "total_cpu_failures": all_cpu,
        "total_ratio_failures": all_ratio,
        "s5_thp_compaction_carryover": thp_carryover,
        "s2_n20_t5_chronological_shift": s2_shift,
        "note": (
            f"Zero accounting, coverage, or throttle failures across all 6,240 children "
            f"(s1_raw_4w_expected_closure_failures={xeon_review['s1_raw_4w_expected_closure_failures']}). "
            f"All {xeon_review['failure_count']} failures split into {all_wall} wall / {all_cpu} CPU "
            f"({s1_s4_wall} wall / {s1_s4_cpu} CPU across S1-S4; "
            f"{by_study['S5_pages']['wall']} wall / {by_study['S5_pages']['cpu']} CPU in S5_pages), "
            f"including {all_ratio} ratio failures driven chiefly by back-to-back Linux THP compaction "
            f"carryover on S5_pages/huge/first (first child {thp_carryover['spread']['first_child_wall_median_ms']} ms vs "
            f"second child {thp_carryover['spread']['second_child_wall_median_ms']} ms on spread) plus multi-tenant "
            f"hypervisor wall jitter and a chronological shift on S2 n=20 t=5 after block 8. "
            f"These failures independently confirm why cloud VMs cannot release physical hardware calibration HOLD."
        ),
    }


def synthesize_three_host_evidence(xeon_dir: Path = DEFAULT_XEON_DIR) -> dict:
    """Synthesize recovered EPYC/#39 traces and independent Xeon VM controls into one verified report."""
    recovered = recover_all()
    xeon_review, xeon_records = xc.replay(xeon_dir)
    retro_ident = cross_host_identifiability_audit(recovered)
    retro_eval = evaluate_retrospective(recovered)
    prosp_eval = evaluate_xeon(xeon_dir, recovered)
    full_rank_ctrl = full_rank_xeon_negative_controls(xeon_records, recovered, xeon_review)
    quality_summary = _xeon_quality_breakdown(xeon_review, xeon_records)

    # Verify strict zero-calibration invariant across ALL 26,280 records
    rec_total = sum(len(v) for v in recovered.values())
    all_total = rec_total + len(xeon_records)
    calib_eligible = sum(
        1
        for rows in (*recovered.values(), xeon_records)
        for r in rows
        if r.inventory.observability.calibration_eligible
    )
    require(calib_eligible == 0, "no recovered or VM record may be calibration-eligible")

    h1 = prosp_eval["H1_clock_closure"]
    h2 = prosp_eval["H2_first_use_deconfounding"]
    h4 = prosp_eval["H4_signalling_asymmetry"]
    h5 = prosp_eval["H5_commit_and_bw_crossover"]
    h6_cases = prosp_eval["H6_prospective_models"]["cases"]

    base_tiers = retro_ident["classifications"]
    w6 = retro_eval["suite_d_w6_sections_commit_structure"]
    ev_acc = base_tiers["accounting.wall_occupancy_identity"]["evidence"]
    ev_page = base_tiers["first_use.page_first_touch_gt_rewrite"]["evidence"]
    ev_bcast = base_tiers["signalling.broadcast_cpu_gt_signal_cpu"]["evidence"]
    ev_in = base_tiers["commit.inside_wall_gt_outside_wall"]["evidence"]
    ev_occ = base_tiers["signalling.unicast_cross_cpu_occupancy_drop"]["evidence"]
    ev_ret = base_tiers["first_use.return_to_chain_excess"]["evidence"]
    ev_xcpu = base_tiers["signalling.cross_cpu_wake_wall_direction"]["evidence"]
    ev_alloc = base_tiers["commit.allocate_minus_inside"]["evidence"]
    ev_smt = base_tiers["occupancy.smt_packed_vs_spread"]["evidence"]
    ev_raw = base_tiers["observability.unclosed_short_exit_cpu"]["evidence"]

    # Live #39 short allocate/inside contrast (18/24 resolved positive) + Xeon all-24 alloc bounds
    i9_alloc_short = _paired_sign_counts(
        recovered["i9_39_diagnostic"],
        lambda r: r.key == "allocate/4096/20/spread/run",
        lambda r: r.key == "inside/4096/20/spread/run",
    )
    alloc_all = h5["alloc_contrasts"]
    alloc_wall_ratios = [v["wall"]["ratio_median"] for v in alloc_all.values()]
    alloc_in_ratios = [v["wall"]["ratio_median"] for k, v in alloc_all.items() if k.endswith("_in_alloc_over_in")]
    alloc_resolved_neg = [
        (k, v["wall"]["ratio_median"], v["wall"]["pos_blocks"])
        for k, v in sorted(alloc_all.items())
        if v["wall"]["pos_blocks"] <= 7
    ]
    alloc_resolved_pos = [
        (k, v["wall"]["ratio_median"], v["wall"]["pos_blocks"])
        for k, v in sorted(alloc_all.items())
        if v["wall"]["pos_blocks"] >= 17
    ]

    def _f(x: float) -> str:
        return f"{x:.2f}"

    three_host_matrix = {
        "accounting.wall_occupancy_identity": {
            "tier": TIER_1,
            "mechanism": "parallel_occupancy",
            "epyc_vm": f"raw 4w exit/plain CPU = {_f(ev_acc['epyc_raw_exit_over_plain_cpu'])}x (fails without yield)",
            "xeon_vm": (
                f"Linux 6.18.65 raw 4w short exit/plain CPU = {h1['raw_4_short']['exit_over_plain_cpu']:.4f}x "
                f"(closed; 0 closure failures; {xeon_review['s1_x_zero_entry_threads']} zero-entry arm-X threads)"
            ),
            "i9_39_diag": f"raw 4w exit/plain CPU = {_f(ev_acc['i9_raw_exit_over_plain_cpu'])}x (fails without yield)",
            "contract": "Exact identity wall = cpu / occ under verified clock closure; must be tested on every kernel.",
        },
        "commit.wait_overlap_nonadditivity": {
            "tier": TIER_1,
            "mechanism": "serialized_commit",
            "epyc_vm": (
                f"W6 v5/sections (256 KiB): wait_sum/span > 1.0 on {w6['pairs_with_wait_sum_gt_span_256k']}/{w6['file_layout_pairs']} "
                f"(file, layout) pairs (median {w6['median_wait_sum_over_span_256k']:.2f}x); "
                f"held = {w6['median_held_share_of_span_256k'] * 100:.1f}% of post-C0 span; "
                f"observer shifts span by +{w6['median_observer_span_inflation_256k'] * 100:.1f}%"
            ),
            "xeon_vm": (
                f"Confirmed structurally: S4 n=4 128 KiB inside occ drops "
                f"{h5['inside_over_outside']['n4_all4_s131072']['rhs_occ']:.2f} -> "
                f"{h5['inside_over_outside']['n4_all4_s131072']['lhs_occ']:.2f} while wall rises "
                f"{h5['inside_over_outside']['n4_all4_s131072']['wall']['ratio_median']:.2f}x (waits overlap)"
            ),
            "i9_39_diag": (
                f"Consistent: inside wall rises {_f(ev_in['i9_4w_diag']['wall_ratio_median'])}x (4w) / "
                f"{_f(ev_in['i9_20w_diag']['wall_ratio_median'])}x (20w) while CPU falls to "
                f"{_f(ev_in['i9_4w_diag']['cpu_ratio_median'])}x / {_f(ev_in['i9_20w_diag']['cpu_ratio_median'])}x"
            ),
            "contract": "Aggregate thread wait sums are never additive to elapsed wall.",
        },
        "first_use.page_first_touch_gt_rewrite": {
            "tier": TIER_2,
            "mechanism": "cache_first_use",
            "epyc_vm": (
                f"base 2w: wall {_f(ev_page['epyc_base_2w']['wall_ratio_median'])}x "
                f"({ev_page['epyc_base_2w']['wall_pos']}/24), "
                f"CPU {_f(ev_page['epyc_base_2w']['cpu_ratio_median'])}x "
                f"({ev_page['epyc_base_2w']['cpu_pos']}/24)"
            ),
            "xeon_vm": (
                f"base 2w: wall {h6_cases['xeon_page_first_vs_rewrite_base/wall']['paired_ratio_median']:.2f}x, "
                f"CPU {h6_cases['xeon_page_first_vs_rewrite_base/cpu']['paired_ratio_median']:.2f}x (24/24); "
                f"huge 2w: wall {h6_cases['xeon_page_first_vs_rewrite_huge/wall']['paired_ratio_median']:.2f}x, "
                f"CPU {h6_cases['xeon_page_first_vs_rewrite_huge/cpu']['paired_ratio_median']:.2f}x (23/24)"
            ),
            "i9_39_diag": (
                f"base 4w: wall {_f(ev_page['i9_base_4w_diag']['wall_ratio_median'])}x, "
                f"CPU {_f(ev_page['i9_base_4w_diag']['cpu_ratio_median'])}x (24/24)"
            ),
            "contract": "Portable positive sign (+1) on both wall and CPU across all three hosts.",
        },
        "signalling.broadcast_cpu_gt_signal_cpu": {
            "tier": TIER_2,
            "mechanism": "signalling",
            "epyc_vm": f"20w/4-lane: CPU {_f(ev_bcast['epyc_20w']['cpu_ratio_median'])}x ({ev_bcast['epyc_20w']['cpu_pos']}/24)",
            "xeon_vm": (
                f"n=3 ded {h4['n3_unoversub_bcast_over_signal_dedicated']['cpu']['ratio_median']:.2f}x, "
                f"n=3 shared {h4['n3_unoversub_bcast_over_signal_shared']['cpu']['ratio_median']:.2f}x, "
                f"n=12 ded {h4['n12_oversub_bcast_over_signal_dedicated']['cpu']['ratio_median']:.2f}x, "
                f"n=12 shared {h4['n12_oversub_bcast_over_signal_shared']['cpu']['ratio_median']:.2f}x (all 24/24)"
            ),
            "i9_39_diag": (
                f"20w short CPU {_f(ev_bcast['i9_20w_short_diag']['cpu_ratio_median'])}x, "
                f"long CPU {_f(ev_bcast['i9_20w_long_diag']['cpu_ratio_median'])}x (24/24)"
            ),
            "contract": "Portable positive CPU sign (+1) whenever unproductive wakes > 0.",
        },
        "commit.inside_wall_gt_outside_wall": {
            "tier": TIER_2,
            "mechanism": "serialized_commit",
            "epyc_vm": (
                f"4w 32 KiB: wall {_f(ev_in['epyc_4w']['wall_ratio_median'])}x "
                f"({ev_in['epyc_4w']['wall_pos']}/24)"
            ),
            "xeon_vm": (
                f"n=2 spread 32K {h5['inside_over_outside']['n2_spread_s32768']['wall']['ratio_median']:.2f}x, "
                f"n=2 packed 32K {h5['inside_over_outside']['n2_packed_s32768']['wall']['ratio_median']:.2f}x, "
                f"n=4 32K {h5['inside_over_outside']['n4_all4_s32768']['wall']['ratio_median']:.2f}x, "
                f"n=4 128K {h5['inside_over_outside']['n4_all4_s131072']['wall']['ratio_median']:.2f}x "
                "(6/6 positive, occ drops on all 6)"
            ),
            "i9_39_diag": (
                f"4w wall {_f(ev_in['i9_4w_diag']['wall_ratio_median'])}x ({ev_in['i9_4w_diag']['wall_pos']}/24), "
                f"20w wall {_f(ev_in['i9_20w_diag']['wall_ratio_median'])}x ({ev_in['i9_20w_diag']['wall_pos']}/24)"
            ),
            "contract": "Portable positive wall sign (+1) and negative occupancy delta when serializing positive staging bytes.",
        },
        "signalling.unicast_cross_cpu_occupancy_drop": {
            "tier": TIER_2,
            "mechanism": "signalling",
            "epyc_vm": f"n=1 occ {ev_occ['epyc_occ_n1']:.4f} -> n=4 occ {ev_occ['epyc_occ_n4']:.4f}",
            "xeon_vm": (
                f"n=1 shared occ {h4['n1_same_core_over_shared']['rhs_occ']:.3f} -> "
                f"same_core {h4['n1_same_core_over_shared']['lhs_occ']:.3f}, "
                f"cross_core {h4['n1_cross_core_over_shared']['lhs_occ']:.3f}, "
                f"n=3 ded {h4['n3_dedicated_over_shared_signal']['lhs_occ']:.3f}"
            ),
            "i9_39_diag": (
                f"n=1 occ {ev_occ['i9_occ_n1_diag']:.4f} -> n=4 occ {ev_occ['i9_occ_n4_diag']:.4f}, "
                f"n=20 occ {ev_occ['i9_occ_n20_diag']:.4f}"
            ),
            "contract": "Portable occupancy depression below 1.0 when unicast handoffs cross CPUs.",
        },
        "first_use.return_to_chain_excess": {
            "tier": TIER_3,
            "mechanism": "cache_first_use",
            "epyc_vm": (
                f"20w t=1 priv/lane wall {_f(ev_ret['epyc_20w_priv_vs_lane_t1']['wall_ratio_median'])}x "
                f"(t=0 {_f(ev_ret['epyc_20w_priv_vs_lane_t0']['wall_ratio_median'])}x); "
                "near-collinear with set-index conflict (|cos|>0.98)"
            ),
            "xeon_vm": (
                f"Deconfounded: n=20 t=1 aligned/lane {h2['ratios']['n20_t1_aligned_over_lane']['wall']['ratio_median']:.2f}x, "
                f"staggered/lane {h2['ratios']['n20_t1_staggered_over_lane']['wall']['ratio_median']:.2f}x, "
                f"staggered/aligned {h2['ratios']['n20_t1_staggered_over_aligned']['wall']['ratio_median']:.2f}x "
                f"({h2['verdict']}; t=0 invariance={h2['zero_tour_invariance_ok']})"
            ),
            "i9_39_diag": "Not measured in #39 archive (requires target-host t=1 anchor)",
            "contract": "Locally identifiable via same-host t=1 anchor; steady-tour composition requires anchor stability (<=15% A/A MAD, <=20% half-drift).",
        },
        "first_use.capacity_vs_set_index_conflict": {
            "tier": TIER_4,
            "mechanism": "cache_first_use",
            "xeon_local_identifiability": f"Locally deconfounded on Skylake-SP ({h2['verdict']}, rank 18/18, nullity 0)",
            "epyc_vm": (
                f"Confounded in recovered traces (panel_vm nullity={retro_ident['algebraic_rank_audits']['panel_vm_arm_A']['nullity']}, "
                "epyc_combined chains/colliding |cos|=0.993)"
            ),
            "xeon_vm": (
                f"Locally deconfounded on Skylake-SP (rank {xeon_review['realized_rank_audit']['rank']}/18, "
                f"nullity {xeon_review['realized_rank_audit']['nullity']}): "
                f"staggered/aligned = {h2['ratios']['n20_t1_staggered_over_aligned']['wall']['ratio_median']:.4f}x wall / "
                f"{h2['ratios']['n20_t1_staggered_over_aligned']['cpu']['ratio_median']:.4f}x CPU -> {h2['verdict']}. "
                "Microarchitecture-specific (Skylake-SP complex-hashed L3); does NOT refute linear-indexed LLC conflict on other hosts."
            ),
            "i9_39_diag": "Unmeasured; cross-host attribution remains Tier 4 without target-host staggered control",
            "contract": "REFUSED CROSS-HOST (Tier 4): locally identifiable per host via staggered-offset control, but non-portable across cache microarchitectures.",
        },
        "signalling.broadcast_minus_signal_wall": {
            "tier": TIER_4,
            "mechanism": "signalling",
            "epyc_vm": f"20w/4-lane wall {_f(ev_bcast['epyc_20w']['wall_ratio_median'])}x ({ev_bcast['epyc_20w']['wall_pos']}/24)",
            "xeon_vm": (
                f"SINGLE-HOST SIGN FLIP: n=3 dedicated = {h4['n3_unoversub_bcast_over_signal_dedicated']['wall']['ratio_median']:.4f}x "
                f"({h4['n3_unoversub_bcast_over_signal_dedicated']['wall']['pos_blocks']}/24, negative) vs "
                f"n=3 shared = {h4['n3_unoversub_bcast_over_signal_shared']['wall']['ratio_median']:.4f}x "
                f"({h4['n3_unoversub_bcast_over_signal_shared']['wall']['pos_blocks']}/24) vs "
                f"n=12 shared = {h4['n12_oversub_bcast_over_signal_shared']['wall']['ratio_median']:.4f}x (24/24)"
            ),
            "i9_39_diag": (
                f"20w short wall {_f(ev_bcast['i9_20w_short_diag']['wall_ratio_median'])}x ({ev_bcast['i9_20w_short_diag']['wall_pos']}/24), "
                f"long wall {_f(ev_bcast['i9_20w_long_diag']['wall_ratio_median'])}x ({ev_bcast['i9_20w_long_diag']['wall_pos']}/24)"
            ),
            "contract": "REFUSED WITHOUT TARGET TOPOLOGY + OVERSUBSCRIPTION REGIME (flips sign even on a single host).",
        },
        "commit.inside_minus_outside_cpu": {
            "tier": TIER_4,
            "mechanism": "serialized_commit",
            "epyc_vm": f"4w 32 KiB CPU {_f(ev_in['epyc_4w']['cpu_ratio_median'])}x ({ev_in['epyc_4w']['cpu_pos']}/24, KVM futex dominates)",
            "xeon_vm": (
                f"Monotonic traffic convergence: n=2 packed 32K {h5['inside_over_outside']['n2_packed_s32768']['cpu']['ratio_median']:.4f}x "
                f"-> n=2 packed 128K {h5['inside_over_outside']['n2_packed_s131072']['cpu']['ratio_median']:.4f}x "
                f"-> n=4 32K {h5['inside_over_outside']['n4_all4_s32768']['cpu']['ratio_median']:.4f}x (tie) "
                f"-> n=4 128K {h5['inside_over_outside']['n4_all4_s131072']['cpu']['ratio_median']:.4f}x (tie)"
            ),
            "i9_39_diag": (
                f"4w CPU {_f(ev_in['i9_4w_diag']['cpu_ratio_median'])}x (0/24), "
                f"20w CPU {_f(ev_in['i9_20w_diag']['cpu_ratio_median'])}x (0/24; concurrent BW stall dominates)"
            ),
            "contract": "REFUSED WITHOUT TARGET MEASUREMENT (competing futex vs concurrent memory-bandwidth stall).",
        },
        "signalling.cross_cpu_wake_wall_direction": {
            "tier": TIER_4,
            "mechanism": "signalling",
            "epyc_vm": (
                f"dedicated/shared 20w wall {_f(ev_xcpu['epyc_ded_vs_shared_20w']['wall_ratio_median'])}x; "
                f"n=4 vs n=1 t=0 wall {_f(ev_xcpu['epyc_4w_vs_1w_t0']['wall_ratio_median'])}x"
            ),
            "xeon_vm": (
                f"n=1 same_core/shared {h4['n1_same_core_over_shared']['wall']['ratio_median']:.2f}x, "
                f"cross_core/shared {h4['n1_cross_core_over_shared']['wall']['ratio_median']:.2f}x "
                f"(cross/same = {h4['n1_cross_core_over_same_core']['wall']['ratio_median']:.2f}x -> KVM IPI dominates, not L1/L2 bounce); "
                f"n=3 ded/shared {h4['n3_dedicated_over_shared_signal']['wall']['ratio_median']:.2f}x"
            ),
            "i9_39_diag": (
                f"signal/4096/4 vs 1 wall {ev_xcpu['i9_4w_vs_1w_short_diag']['wall_ratio_median']:.4f}x "
                f"({ev_xcpu['i9_4w_vs_1w_short_diag']['wall_pos']}/24 NEGATIVE, preemption relief beats wake latency)"
            ),
            "contract": "REFUSED WITHOUT HOST/LOAD REGIME (same-CPU preemption relief competes with IPI wake cost).",
        },
        "commit.allocate_minus_inside": {
            "tier": TIER_4,
            "mechanism": "serialized_commit",
            "epyc_vm": f"4w wall {_f(ev_alloc['epyc_4w']['wall_ratio_median'])}x ({ev_alloc['epyc_4w']['wall_pos']}/24 unresolved tie)",
            "xeon_vm": (
                f"All {len(alloc_all)} alloc contrasts (12 in_alloc/inside + 12 out_alloc/outside): "
                f"wall in [{min(alloc_wall_ratios):.2f}x, {max(alloc_wall_ratios):.2f}x] "
                f"(in_alloc/inside [{min(alloc_in_ratios):.2f}x, {max(alloc_in_ratios):.2f}x]); "
                f"{len(alloc_resolved_neg)} resolved negative "
                f"({alloc_resolved_neg[0][0]} {alloc_resolved_neg[0][1]:.4f}x, {alloc_resolved_neg[0][2]}/24), "
                f"{len(alloc_resolved_pos)} resolved positive, "
                f"{len(alloc_all) - len(alloc_resolved_neg) - len(alloc_resolved_pos)} unresolved ties"
            ),
            "i9_39_diag": (
                f"20w short wall {_f(i9_alloc_short['wall_ratio_median'])}x ({i9_alloc_short['wall_pos']}/24 positive) vs "
                f"20w long wall {_f(ev_alloc['i9_20w_long_diag']['wall_ratio_median'])}x ({ev_alloc['i9_20w_long_diag']['wall_pos']}/24 tie)"
            ),
            "contract": "REFUSED (allocator tcache/arena/mmap overhead flips sign across regimes and hosts).",
        },
        "occupancy.smt_packed_vs_spread": {
            "tier": TIER_4,
            "mechanism": "parallel_occupancy",
            "epyc_vm": "Unexercised (no exposed SMT siblings)",
            "xeon_vm": (
                f"2w walk packed/spread wall {h2['smt_walks']['packed_over_spread_2w']['wall']['ratio_median']:.4f}x (tie) / "
                f"CPU {h2['smt_walks']['packed_over_spread_2w']['cpu']['ratio_median']:.4f}x; "
                "S4 outside/inside packed/spread wall in [0.90x, 1.03x] (ties)"
            ),
            "i9_39_diag": (
                f"Flips sign with footprint: 128 KiB wall {_f(ev_smt['i9_128k_10w_diag']['wall_ratio_median'])}x (24/24) "
                f"vs 8 MiB wall {_f(ev_smt['i9_8m_10w_diag']['wall_ratio_median'])}x (0/24)"
            ),
            "contract": "REFUSED WITHOUT TARGET FOOTPRINT + PHYSICAL SMT TOPOLOGY.",
        },
        "observability.unclosed_short_exit_cpu": {
            "tier": TIER_4,
            "mechanism": "observability",
            "epyc_vm": f"raw 4w short exit/plain CPU {_f(ev_raw['epyc_raw_exit_over_plain']['cpu_ratio_median'])}x (loses >50% CPU)",
            "xeon_vm": (
                f"Linux 6.18.65 closes raw 4w short (exit/plain {h1['raw_4_short']['exit_over_plain_cpu']:.4f}x) "
                f"but emits {xeon_review['s1_x_zero_entry_threads']} zero-entry arm-X threads"
            ),
            "i9_39_diag": f"raw 4w short exit/plain CPU {_f(ev_raw['i9_raw_exit_over_plain_diag']['cpu_ratio_median'])}x (loses >50% CPU)",
            "contract": "REFUSED whenever clock_closure_status != verified; kernel-dependent and must be gated per host.",
        },
    }

    tier_counts: dict[str, int] = defaultdict(int)
    for item in three_host_matrix.values():
        tier_counts[item["tier"]] += 1

    return {
        "contract_version": CONTRACT_VERSION,
        "status": STATUS,
        "audit39_status": AUDIT39_STATUS,
        "calibration": {},
        "record_inventory": {
            "recovered_epyc_and_i9_records": rec_total,
            "independent_xeon_vm_records": len(xeon_records),
            "total_records": all_total,
            "calibration_eligible_records": calib_eligible,
        },
        "algebraic_rank_comparison": {
            "epyc_panel_vm_arm_A": {
                "rank": retro_ident["algebraic_rank_audits"]["panel_vm_arm_A"]["rank"],
                "active_features": len(retro_ident["algebraic_rank_audits"]["panel_vm_arm_A"]["active_features"]),
                "unexercised_features": len(retro_ident["algebraic_rank_audits"]["panel_vm_arm_A"]["unexercised_features"]),
                "nullity": retro_ident["algebraic_rank_audits"]["panel_vm_arm_A"]["nullity"],
                "condition_number": retro_ident["algebraic_rank_audits"]["panel_vm_arm_A"]["condition_number"],
            },
            "epyc_combined_arm_A": {
                "rank": retro_ident["algebraic_rank_audits"]["epyc_combined_arm_A"]["rank"],
                "active_features": len(retro_ident["algebraic_rank_audits"]["epyc_combined_arm_A"]["active_features"]),
                "unexercised_features": len(retro_ident["algebraic_rank_audits"]["epyc_combined_arm_A"]["unexercised_features"]),
                "nullity": retro_ident["algebraic_rank_audits"]["epyc_combined_arm_A"]["nullity"],
                "condition_number": retro_ident["algebraic_rank_audits"]["epyc_combined_arm_A"]["condition_number"],
            },
            "xeon_controls_arm_A": {
                "rank": xeon_review["realized_rank_audit"]["rank"],
                "active_features": len(xeon_review["realized_rank_audit"]["active_features"]),
                "unexercised_features": len(xeon_review["realized_rank_audit"]["unexercised_features"]),
                "nullity": xeon_review["realized_rank_audit"]["nullity"],
                "condition_number": xeon_review["realized_rank_audit"]["condition_number"],
                "max_abs_cosine": xeon_review["realized_rank_audit"]["max_abs_cosine"],
            },
        },
        "three_host_tier_counts": dict(sorted(tier_counts.items())),
        "three_host_identifiability_matrix": three_host_matrix,
        "retrospective_scorecard": retro_eval["suite_b_retrospective_directional"]["scorecard"],
        "prospective_xeon_scorecard": prosp_eval["H6_prospective_models"]["scorecard"],
        "retrospective_tour_composition": retro_eval["suite_a_tour_composition"]["summary"],
        "prospective_xeon_tour_composition": prosp_eval["H3_prospective_tour_composition"]["summary"],
        "w6_sections_commit_structure": retro_eval["suite_d_w6_sections_commit_structure"],
        "fair_linear_negative_controls": {
            "epyc_to_return_path_and_i9": {
                m: {
                    c: {
                        "negative_weights": v["fit"]["negative_weight_count"],
                        "evaluation": v["evaluation"],
                    }
                    for c, v in by_c.items()
                }
                for m, by_c in retro_eval["suite_c_fair_linear_negative_controls"].items()
            },
            "epyc_to_xeon_prospective": prosp_eval["H6_prospective_models"]["fair_linear_epyc_to_xeon_negative_controls"],
            "full_rank_18_xeon_to_epyc_and_i9": full_rank_ctrl,
        },
        "xeon_quality_summary": quality_summary,
    }


def forecast_to_dict(fc: Forecast) -> dict:
    return asdict(fc)


if __name__ == "__main__":
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_XEON_DIR
    print(json.dumps(synthesize_three_host_evidence(target), indent=2, sort_keys=True))

"""Head-to-head falsification suite for competing models across recovered traces.

Explicitly distinguishes retrospective historical replay (Suites A-D on recovered
EPYC VM + diagnostic #39 i9 traces) from prospective validation (xeon_eval.py on
unseen Xeon VM controls). Reports both successes and honest negatives.
Preserves #39 INVALID and CP71 HOLD; no #39 values enter any fit or export.
"""

from __future__ import annotations

from collections import defaultdict
import json
from pathlib import Path
from statistics import median
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.inventory import ObservationRecord, require
    from composable.models import (
        FairLinearModel,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from composable.recover import CHAIN_NODES_128K, recover_all
else:
    from .inventory import ObservationRecord, require
    from .models import (
        FairLinearModel,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from .recover import CHAIN_NODES_128K, recover_all


def _cell_medians(
    records: list[ObservationRecord], *, exclude_throttled: bool = False
) -> dict[str, dict]:
    by_key: dict[str, list[ObservationRecord]] = defaultdict(list)
    for r in records:
        if exclude_throttled and r.inventory.observability.throttled:
            continue
        by_key[r.key].append(r)
    out = {}
    for k, rs in by_key.items():
        rs_sorted = sorted(rs, key=lambda x: x.block)
        w = median(r.wall_ns for r in rs_sorted)
        cs = [r.cpu_ns for r in rs_sorted if r.cpu_ns > 0]
        c = median(cs) if cs else 0.0
        occs = [r.cpu_ns / r.wall_ns for r in rs_sorted if r.cpu_ns > 0]
        imbs = [r.inventory.occupancy.claim_imbalance for r in rs_sorted]
        out[k] = {
            "wall_ns": w,
            "cpu_ns": c,
            "occ": median(occs) if occs else None,
            "claim_imbalance": median(imbs) if imbs else 1.0,
            "sample": rs_sorted[0],
            "rows": rs_sorted,
        }
    return out


def _eval_tour_compositions(ds: dict[str, list[ObservationRecord]]) -> dict:
    """Challenge Suite A: dimensionless tour composition (anchor-only inputs, zero target leakage)."""
    rp = _cell_medians([r for r in ds["return_path"] if r.inventory.observability.arm == "A"])
    pv = _cell_medians([r for r in ds["panel_vm"] if r.inventory.observability.arm == "A"])

    results: dict[str, dict] = {"return_path_5tour": {}, "panel_vm_1tour": {}, "panel_vm_4tour": {}}
    model_names = (
        "M0_AdditiveWarm",
        "M1_FirstTourAdditive",
        "M2_OccScaledHeuristic",
        "M3_ComposableInterface",
    )

    walk_rp = rp["1/walk/0/A"]
    walk_steps_rp = walk_rp["sample"].inventory.inherent.steady_steps
    for n, mode in ((1, "single"), (4, "single"), (8, "lane"), (8, "single"), (20, "lane"), (20, "single")):
        k0, k1, k5 = f"{n}/{mode}/0/A", f"{n}/{mode}/1/A", f"{n}/{mode}/5/A"
        obs0, obs1, obs5 = rp[k0], rp[k1], rp[k5]
        for clock in ("wall", "cpu"):
            key_c = f"{clock}_ns"
            # STRICTLY anchor-only A/A floor (from obs1, NEVER obs5!)
            anchor_aa = (
                obs1["sample"].inventory.observability.aa_wall_mad
                if clock == "wall"
                else obs1["sample"].inventory.observability.aa_cpu_mad
            )
            preds = compose_tour_models(
                clock,
                t0_ns=obs0[key_c],
                t1_ns=obs1[key_c],
                walk_ns=walk_rp[key_c],
                walk_steps=walk_steps_rp,
                target_tours=5,
                jobs=800,
                nodes=CHAIN_NODES_128K,
                anchor_occ=obs1["occ"],
                anchor_imbalance=obs1["claim_imbalance"],
                same_host=True,
                anchor_aa_floor=anchor_aa,
            )
            entry = {}
            for m in model_names:
                fc = preds[m]
                err = (
                    round(relative_error_pct(fc.predicted_ns, obs5[key_c]), 3)
                    if fc.predicted_ns is not None
                    else None
                )
                entry[m] = {"status": fc.status, "signed_err_pct": err, "reason": fc.reason}
            results["return_path_5tour"][f"{n}/{mode}/{clock}"] = entry

    walk_1 = pv["cache/huge/1/128/8388608/0/6101/0/spread/A/run"]
    walk_4 = pv["cache/huge/4/128/8388608/0/6101/0/spread/A/run"]
    for mode, n in (("single", 20), ("outside", 4), ("inside", 4), ("allocate", 4)):
        k0 = f"mix/{mode}/{n}/8192/1200/200/6104/0/spread/A/run"
        k1 = f"mix/{mode}/{n}/8192/1200/200/6104/1/spread/A/run"
        k4 = f"mix/{mode}/{n}/8192/1200/200/6104/4/spread/A/run"
        obs0, obs1, obs4 = pv[k0], pv[k1], pv[k4]
        w_ref = walk_1 if mode == "single" else walk_4
        w_steps = w_ref["sample"].inventory.inherent.steady_steps
        for target_t, target_obs, t1_anchor, bucket in (
            (1, obs1, None, "panel_vm_1tour"),
            (4, obs4, obs1, "panel_vm_4tour"),
        ):
            anchor = t1_anchor if t1_anchor is not None else obs0
            for clock in ("wall", "cpu"):
                key_c = f"{clock}_ns"
                anchor_aa = (
                    anchor["sample"].inventory.observability.aa_wall_mad
                    if clock == "wall"
                    else anchor["sample"].inventory.observability.aa_cpu_mad
                )
                preds = compose_tour_models(
                    clock,
                    t0_ns=obs0[key_c],
                    t1_ns=t1_anchor[key_c] if t1_anchor is not None else None,
                    walk_ns=w_ref[key_c],
                    walk_steps=w_steps,
                    target_tours=target_t,
                    jobs=1200,
                    nodes=CHAIN_NODES_128K,
                    anchor_occ=anchor["occ"],
                    anchor_imbalance=anchor["claim_imbalance"],
                    same_host=True,
                    anchor_aa_floor=anchor_aa,
                )
                entry = {}
                for m in model_names:
                    fc = preds[m]
                    err = (
                        round(relative_error_pct(fc.predicted_ns, target_obs[key_c]), 3)
                        if fc.predicted_ns is not None
                        else None
                    )
                    entry[m] = {"status": fc.status, "signed_err_pct": err, "reason": fc.reason}
                results[bucket][f"{mode}/{n}/{clock}"] = entry

    summary = {}
    for suite_name, rows in results.items():
        summary[suite_name] = {}
        for clock in ("wall", "cpu"):
            summary[suite_name][clock] = {}
            for m in model_names:
                errs = []
                refused = 0
                abstained = 0
                for k, row in rows.items():
                    if not k.endswith("/" + clock):
                        continue
                    item = row[m]
                    if item["status"] == "PREDICT":
                        errs.append(item["signed_err_pct"])
                    elif item["status"] == "ABSTAIN_NOISE":
                        abstained += 1
                    else:
                        refused += 1
                summary[suite_name][clock][m] = {
                    "predicted": len(errs),
                    "refused": refused,
                    "abstained": abstained,
                    "median_abs_err_pct": median_abs_error(errs),
                    "worst_abs_err_pct": round(max((abs(e) for e in errs), default=0.0), 3)
                    if errs
                    else None,
                }
    return {"summary": summary, "details": results}


def _paired_ground_truth(lhs_rows: list[ObservationRecord], rhs_rows: list[ObservationRecord], clock: str) -> tuple[float, int, int, int]:
    """Within-block paired median ratio, positive block count, total blocks, and resolved sign.

    A 24-block contrast is resolved (+1 or -1) when >= 17/24 or <= 7/24 blocks agree
    (two-sided sign test p < 0.064); otherwise returns 0 (UNRESOLVED_TIE) so noisy
    12/24 coin-flip cells never register as hard directional ground truth.
    """
    lhs_by_b = {r.block: r for r in lhs_rows}
    rhs_by_b = {r.block: r for r in rhs_rows}
    common = sorted(set(lhs_by_b) & set(rhs_by_b))
    require(len(common) > 0, "no matched blocks")
    ratios = [
        getattr(lhs_by_b[b], f"{clock}_ns") / getattr(rhs_by_b[b], f"{clock}_ns")
        for b in common
    ]
    pos = sum(1 for x in ratios if x > 1.0)
    n = len(common)
    # Require >= 17/24 (or proportional >= 70% for other block counts) for resolved direction
    hi = int(round(0.708 * n))
    lo = n - hi
    if pos >= hi:
        resolved = +1
    elif pos <= lo:
        resolved = -1
    else:
        resolved = 0
    return median(ratios), pos, n, resolved


def _eval_directional_contrasts(ds: dict[str, list[ObservationRecord]]) -> dict:
    """Challenge Suite B: RETROSPECTIVE historical replay across all eligible EPYC + #39 pairs.

    Includes previously omitted #39 signal pairs (4 vs 1, 20 vs 10) and panel_vm tours=4
    pairs that expose regime flips. Uses within-block paired sign resolution.
    """
    panel_a = _cell_medians([r for r in ds["panel_vm"] if r.inventory.observability.arm == "A"])
    rp_a = _cell_medians([r for r in ds["return_path"] if r.inventory.observability.arm == "A"])
    rot_a = _cell_medians([r for r in ds["rotation"] if r.inventory.observability.arm == "A"])
    cpu_vm = _cell_medians(ds["cpu_vm"])
    i9 = _cell_medians(ds["i9_39_diagnostic"])

    specs = [
        # Serialized commit: inside vs outside (including panel_vm tours=0, 1, 4 and #39 n=4,10,20)
        ("epyc_inside_vs_outside_4w_t0", panel_a, "mix/inside/4/8192/1200/200/6104/0/spread/A/run", "mix/outside/4/8192/1200/200/6104/0/spread/A/run", False),
        ("epyc_inside_vs_outside_4w_t4", panel_a, "mix/inside/4/8192/1200/200/6104/4/spread/A/run", "mix/outside/4/8192/1200/200/6104/4/spread/A/run", False),
        ("i9_inside_vs_outside_4w_short", i9, "inside/4096/4/spread/run", "outside/4096/4/spread/run", True),
        ("i9_inside_vs_outside_10w_short", i9, "inside/4096/10/spread/run", "outside/4096/10/spread/run", True),
        ("i9_inside_vs_outside_20w_short", i9, "inside/4096/20/spread/run", "outside/4096/20/spread/run", True),
        ("i9_inside_vs_outside_4w_long", i9, "inside/65536/4/spread/run", "outside/65536/4/spread/run", True),
        ("i9_inside_vs_outside_10w_long", i9, "inside/65536/10/spread/run", "outside/65536/10/spread/run", True),
        ("i9_inside_vs_outside_20w_long", i9, "inside/65536/20/spread/run", "outside/65536/20/spread/run", True),
        # In-lock allocator: allocate vs inside
        ("epyc_allocate_vs_inside_4w_t0", panel_a, "mix/allocate/4/8192/1200/200/6104/0/spread/A/run", "mix/inside/4/8192/1200/200/6104/0/spread/A/run", False),
        ("i9_allocate_vs_inside_4w_short", i9, "allocate/4096/4/spread/run", "inside/4096/4/spread/run", True),
        ("i9_allocate_vs_inside_20w_short", i9, "allocate/4096/20/spread/run", "inside/4096/20/spread/run", True),
        ("i9_allocate_vs_inside_20w_long", i9, "allocate/65536/20/spread/run", "inside/65536/20/spread/run", True),
        # Signalling: broadcast vs signal
        ("epyc_bcast_vs_signal_20w", panel_a, "queue/broadcast/20/8192/6400/800/0/0/spread/A/run", "queue/signal/20/8192/6400/800/0/0/spread/A/run", False),
        ("i9_bcast_vs_signal_4w_short", i9, "broadcast/4096/4/spread/run", "signal/4096/4/spread/run", True),
        ("i9_bcast_vs_signal_10w_short", i9, "broadcast/4096/10/spread/run", "signal/4096/10/spread/run", True),
        ("i9_bcast_vs_signal_20w_short", i9, "broadcast/4096/20/spread/run", "signal/4096/20/spread/run", True),
        ("i9_bcast_vs_signal_20w_long", i9, "broadcast/65536/20/spread/run", "signal/65536/20/spread/run", True),
        # Cross-CPU wake fraction (including previously omitted falsifying #39 pairs!)
        ("epyc_dedicated_vs_shared_signal", rot_a, "signal/grouped/dedicated/A", "signal/grouped/shared/A", False),
        ("epyc_4w_vs_1w_signal_t0", rp_a, "4/single/0/A", "1/single/0/A", False),
        ("i9_4w_vs_1w_signal_short", i9, "signal/4096/4/spread/run", "signal/4096/1/spread/run", True),
        ("i9_20w_vs_1w_signal_short", i9, "signal/4096/20/spread/run", "signal/4096/1/spread/run", True),
        ("i9_20w_vs_10w_signal_long", i9, "signal/65536/20/spread/run", "signal/65536/10/spread/run", True),
        # Cache first-use: private vs lane-shared
        ("epyc_20w_private_vs_lane_t1", rp_a, "20/single/1/A", "20/lane/1/A", False),
        ("epyc_8w_private_vs_lane_t1", rp_a, "8/single/1/A", "8/lane/1/A", False),
        # Page first-touch vs rewrite
        ("epyc_page_first_vs_rewrite_base", panel_a, "pages/base/2/0/0/0/0/0/spread/A/first", "pages/base/2/0/0/0/0/0/spread/A/rewrite", False),
        ("epyc_page_first_vs_rewrite_huge", panel_a, "pages/huge/2/0/0/0/0/0/spread/A/first", "pages/huge/2/0/0/0/0/0/spread/A/rewrite", False),
        ("i9_page_first_vs_rewrite_base", i9, "base/0/4/spread/first", "base/0/4/spread/rewrite", True),
        ("i9_page_first_vs_rewrite_huge", i9, "huge/0/4/spread/first", "huge/0/4/spread/rewrite", True),
        # SMT packed vs spread
        ("i9_smt_packed_vs_spread_128k", i9, "chase/128/10/packed/run", "chase/128/10/spread/run", True),
        ("i9_smt_packed_vs_spread_8m", i9, "chase/8192/10/packed/run", "chase/8192/10/spread/run", True),
        # Clock-closure control (CPU refusal test)
        ("epyc_raw_exit_vs_plain_short4", cpu_vm, "raw/exit/131072/2/4", "raw/plain/131072/2/4", False),
        ("i9_raw_exit_vs_plain_short4", i9, "exit/262144/4/spread/clock", "plain/262144/4/spread/clock", True),
    ]

    model_names = (
        "M0_AdditiveWarm",
        "M1_FirstTourAdditive",
        "M2_OccScaledHeuristic",
        "M3_ComposableInterface",
    )
    scorecard = {
        m: {
            "called_resolved": 0,
            "correct": 0,
            "wrong": 0,
            "called_on_unresolved_tie": 0,
            "refused": 0,
            "closure_refused": 0,
        }
        for m in model_names
    }
    cases_out = {}
    for label, table, lk, rk, cross_host in specs:
        lhs_entry, rhs_entry = table[lk], table[rk]
        lhs_inv, rhs_inv = lhs_entry["sample"].inventory, rhs_entry["sample"].inventory
        for clock in ("wall", "cpu"):
            if label.endswith("_short4") and clock == "wall":
                continue
            med_ratio, pos_cnt, n_blk, obs_sign = _paired_ground_truth(
                lhs_entry["rows"], rhs_entry["rows"], clock
            )
            row_res = {
                "paired_ratio_median": round(med_ratio, 4),
                "pos_blocks": f"{pos_cnt}/{n_blk}",
                "resolved_sign": obs_sign,
                "models": {},
            }
            for m in model_names:
                fc = predict_contrast_sign(m, clock, lhs_inv, rhs_inv, cross_host=cross_host)
                if fc.status == "PREDICT":
                    if obs_sign == 0:
                        scorecard[m]["called_on_unresolved_tie"] += 1
                        row_res["models"][m] = {
                            "status": fc.status,
                            "pred_sign": fc.predicted_sign,
                            "hit": "UNRESOLVED_TIE",
                        }
                    else:
                        scorecard[m]["called_resolved"] += 1
                        hit = fc.predicted_sign == obs_sign
                        scorecard[m]["correct" if hit else "wrong"] += 1
                        row_res["models"][m] = {
                            "status": fc.status,
                            "pred_sign": fc.predicted_sign,
                            "hit": hit,
                        }
                elif fc.status == "REFUSE_CLOSURE":
                    scorecard[m]["closure_refused"] += 1
                    row_res["models"][m] = {"status": fc.status, "reason": fc.reason}
                else:
                    scorecard[m]["refused"] += 1
                    row_res["models"][m] = {"status": fc.status, "reason": fc.reason}
            cases_out[f"{label}/{clock}"] = row_res

    for m, s in scorecard.items():
        s["accuracy_on_resolved_calls"] = (
            round(s["correct"] / s["called_resolved"], 4) if s["called_resolved"] > 0 else None
        )
    return {
        "evaluation_type": "retrospective_historical_replay",
        "scorecard": scorecard,
        "cases": cases_out,
    }


def _eval_fair_linear_negative_controls(ds: dict[str, list[ObservationRecord]]) -> dict:
    """Challenge Suite C: Fair zero-intercept per-lane Ridge & NNLS negative controls.

    Trains ONLY on non-throttled EPYC panel_vm Arm-A cell medians (never #39, never
    throttled block 4, never failed-closure rows) with zero intercept, per-lane wall
    normalization, and relative weighting (1/y^2). Tests out-of-study (return_path,
    rotation) and cross-host (#39 diagnostic).
    """
    panel_a = [
        r
        for r in ds["panel_vm"]
        if r.inventory.observability.arm == "A"
        and r.family in ("cache", "queue", "mix", "cpu")
        and not r.inventory.observability.throttled
        and r.inventory.observability.clock_closure_status != "failed_short_exit"
    ]
    rp_a = [r for r in ds["return_path"] if r.inventory.observability.arm == "A"]
    rot_a = [r for r in ds["rotation"] if r.inventory.observability.arm == "A"]
    i9_diag = [
        r for r in ds["i9_39_diagnostic"] if r.family in ("cache", "queue", "mix", "cpu")
    ]

    # Deterministic, non-redundant features active in panel_vm (no stochastic wakes/claims)
    features = [
        "inherent.mult_mops",
        "inherent.steady_msteps",
        "inherent.stage_mb",
        "first_use.first_tour_msteps",
        "first_use.chains_per_lane_x_msteps",
        "occupancy.concurrent_bw_x_mb",
        "signalling.kbursts",
        "signalling.cross_cpu_kbursts",
        "signalling.expected_unprod_kwakes",
        "commit.structural_kacqs",
        "commit.serial_mb",
        "commit.in_lock_kallocs",
    ]

    train_medians = [
        ObservationRecord(
            key=k,
            family=v["sample"].family,
            block=0,
            wall_ns=int(round(v["wall_ns"])),
            cpu_ns=int(round(v["cpu_ns"])),
            inventory=v["sample"].inventory,
        )
        for k, v in _cell_medians(panel_a, exclude_throttled=True).items()
    ]

    eval_sets = {
        "in_sample_panel_vm": _cell_medians(panel_a, exclude_throttled=True),
        "out_of_study_return_path": _cell_medians(rp_a),
        "out_of_study_rotation": _cell_medians(rot_a),
        "cross_host_i9_39_diagnostic": _cell_medians(i9_diag),
    }

    out = {}
    for model_label, nonneg in (("M4_FairRidge", False), ("M4_FairNNLS", True)):
        out[model_label] = {}
        for clock in ("wall", "cpu"):
            mdl = FairLinearModel(features, nonnegative=nonneg, ridge=1e-4).fit(train_medians, clock)
            scores = {}
            for name, cells in eval_sets.items():
                errs = []
                neg_preds = 0
                for _k, v in cells.items():
                    obs = v[f"{clock}_ns"]
                    pred = mdl.predict_ns(v["sample"].inventory)
                    if pred <= 0:
                        neg_preds += 1
                    errs.append(relative_error_pct(pred, obs))
                scores[name] = {
                    "cells": len(errs),
                    "median_abs_err_pct": median_abs_error(errs),
                    "worst_abs_err_pct": round(max(abs(e) for e in errs), 2),
                    "nonpositive_predictions": neg_preds,
                }
            out[model_label][clock] = {"fit": mdl.summary(), "evaluation": scores}
    return out


def _eval_w6_sections_structure(ds: dict[str, list[ObservationRecord]]) -> dict:
    """Challenge Suite D: W6 post-C0 mutex exclusion, wait overlap, and observer perturbation."""
    sec = ds["v5_sections"]
    by_group: dict[tuple[str, str, int, str], list[ObservationRecord]] = defaultdict(list)
    for r in sec:
        name, layout, kib_s, mode, _c = r.key.split("/")
        by_group[(name, layout, int(kib_s), mode)].append(r)

    pairs = sorted({(k[0], k[1]) for k in by_group})
    wait_overlap_256 = []
    held_share_256 = []
    obs_shift_256 = []
    commit_ratio = []
    for name, layout in pairs:
        on256 = by_group[(name, layout, 256, "on")]
        off256 = by_group[(name, layout, 256, "off")]
        on1024 = by_group[(name, layout, 1024, "on")]
        span256_on = median(r.inventory.commit.span_ns for r in on256)
        span256_off = median(r.inventory.commit.span_ns for r in off256)
        wait_med = median(r.inventory.commit.wait_sum_ns for r in on256)
        held_med = median(r.inventory.commit.held_ns for r in on256)
        c256 = median(r.inventory.commit.ordered_commits for r in on256)
        c1024 = median(r.inventory.commit.ordered_commits for r in on1024)
        wait_overlap_256.append(wait_med / span256_on)
        held_share_256.append(held_med / span256_on)
        obs_shift_256.append((span256_on - span256_off) / span256_off)
        commit_ratio.append(c256 / max(1.0, c1024))

    return {
        "file_layout_pairs": len(pairs),
        "median_wait_sum_over_span_256k": round(median(wait_overlap_256), 4),
        "pairs_with_wait_sum_gt_span_256k": sum(x > 1.0 for x in wait_overlap_256),
        "median_held_share_of_span_256k": round(median(held_share_256), 4),
        "median_observer_span_inflation_256k": round(median(obs_shift_256), 4),
        "median_commit_count_ratio_256k_over_1024k": round(median(commit_ratio), 4),
    }


def run_evaluation(datasets: dict[str, list[ObservationRecord]] | None = None) -> dict:
    ds = recover_all() if datasets is None else datasets
    return {
        "status": "HOLD",
        "audit39_status": "INVALID",
        "calibration": {},
        "suite_a_tour_composition": _eval_tour_compositions(ds),
        "suite_b_retrospective_directional": _eval_directional_contrasts(ds),
        "suite_c_fair_linear_negative_controls": _eval_fair_linear_negative_controls(ds),
        "suite_d_w6_sections_commit_structure": _eval_w6_sections_structure(ds),
    }


if __name__ == "__main__":
    report = run_evaluation()
    compact = {
        "status": report["status"],
        "audit39_status": report["audit39_status"],
        "suite_a_summary": report["suite_a_tour_composition"]["summary"],
        "suite_b_scorecard": report["suite_b_retrospective_directional"]["scorecard"],
        "suite_c_fair_linear": {
            m: {
                c: {
                    "neg_weights": v["fit"]["negative_weight_count"],
                    "eval": v["evaluation"],
                }
                for c, v in by_c.items()
            }
            for m, by_c in report["suite_c_fair_linear_negative_controls"].items()
        },
        "suite_d_w6_sections": report["suite_d_w6_sections_commit_structure"],
    }
    print(json.dumps(compact, indent=2, sort_keys=True))

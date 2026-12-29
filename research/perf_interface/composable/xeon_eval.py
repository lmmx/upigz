"""Prospective evaluation of preregistered hypotheses H1-H6 on unseen Xeon VM controls.

Frozen BEFORE collecting Xeon VM observations. Tests:
  H1 : Clock-closure verification on Xeon kernel (raw vs yield, short/long, spread/packed).
  H2 : Cache first-use deconfounding (aligned vs staggered vs lane at n=8, 20, t=0, 1, 5)
       with zero-tour invariance check and mirrored-pair spread classification.
  H3 : Prospective 5-tour composition on unseen seed 7402 by frozen M0..M3 (anchor-only inputs).
  H4 : Signalling dual-channel asymmetry (same-core vs cross-core, shared vs dedicated,
       direct control, oversubscribed n=12 vs un-oversubscribed n=3 broadcast vs signal).
  H5 : Serialized commit, out-of-lock vs in-lock allocation, and BW-vs-futex CPU crossover
       across stage_bytes in {0, 32768, 131072} and n in {1, 2-spread, 2-packed, 4}.
  H6 : Prospective directional scorecard of frozen M0..M3 (paired sign resolution) and
       cross-host transfer test of EPYC-trained fair M4_FairRidge / M4_FairNNLS on Xeon.

Preserves #39 INVALID and CP71 HOLD. Emits empty calibration/paired maps.
"""

from __future__ import annotations

from collections import defaultdict
import json
from pathlib import Path
from statistics import median
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.controls import xeon_controls as xc
    from composable.evaluate import _paired_ground_truth
    from composable.inventory import ObservationRecord, require
    from composable.models import (
        FairLinearModel,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from composable.recover import recover_all
else:
    from .controls import xeon_controls as xc
    from .evaluate import _paired_ground_truth
    from .inventory import ObservationRecord, require
    from .models import (
        FairLinearModel,
        compose_tour_models,
        median_abs_error,
        predict_contrast_sign,
        relative_error_pct,
    )
    from .recover import recover_all


def _index_records(records: list[ObservationRecord]) -> dict[str, list[ObservationRecord]]:
    by_key: dict[str, list[ObservationRecord]] = defaultdict(list)
    for r in records:
        by_key[r.key].append(r)
    for k in by_key:
        by_key[k].sort(key=lambda x: x.block)
    return by_key


def _paired_summary(lhs_rows: list[ObservationRecord], rhs_rows: list[ObservationRecord]) -> dict:
    require(len(lhs_rows) == len(rhs_rows) == xc.BLOCKS, "24 matched blocks required")
    out = {}
    for clock in ("wall", "cpu"):
        ratios = [
            getattr(a, f"{clock}_ns") / getattr(b, f"{clock}_ns")
            for a, b in zip(lhs_rows, rhs_rows, strict=True)
        ]
        mirror = sorted((x + y) / 2.0 for x, y in zip(ratios[::2], ratios[1::2], strict=True))
        out[clock] = {
            "ratio_median": round(median(ratios), 4),
            "mirror_3_med_10": [round(mirror[2], 4), round(median(mirror), 4), round(mirror[9], 4)],
            "pos_blocks": sum(r > 1.0 for r in ratios),
        }
    lhs_occ = median(r.cpu_ns / r.wall_ns for r in lhs_rows)
    rhs_occ = median(r.cpu_ns / r.wall_ns for r in rhs_rows)
    out["lhs_occ"] = round(lhs_occ, 4)
    out["rhs_occ"] = round(rhs_occ, 4)
    return out


def evaluate_xeon(xeon_dir: Path, recovered: dict[str, list[ObservationRecord]] | None = None) -> dict:
    review, records = xc.replay(xeon_dir)
    by_key = _index_records(records)

    # ---- H1: Clock closure on Xeon kernel ----
    h1 = {}
    for label, mode, n, k, waves, place in (
        ("raw_4_short", "raw", 4, 1 << 16, 16, "all4"),
        ("yield_4_short", "yield", 4, 1 << 16, 16, "all4"),
        ("raw_4_long", "raw", 4, 1 << 19, 4, "all4"),
        ("yield_4_long", "yield", 4, 1 << 19, 4, "all4"),
        ("yield_2_spread_short", "yield", 2, 1 << 16, 16, "spread"),
        ("yield_2_packed_short", "yield", 2, 1 << 16, 16, "packed"),
    ):
        base_k = f"S1_closure/{mode}/{n}/{k}/{waves}/0/0/0/0/{place}"
        diag_a = review["diagnostics"][f"{base_k}/A/run"]
        diag_e = review["diagnostics"][f"{base_k}/E/run"]
        h1[label] = {
            "plain_cpu_over_loops": diag_a["cpu_over_loops"],
            "exit_cpu_over_loops": diag_e["cpu_over_loops"],
            "exit_over_plain_cpu": diag_e["cpu_vs_A"]["ratio"],
            "exit_over_plain_wall": diag_e["wall_vs_A"]["ratio"],
            "aa_wall_mad": review["diagnostics"][f"{base_k}/B/run"]["wall_vs_A"]["mad_from_one"],
        }

    # ---- H2: Cache first-use set-index conflict vs capacity vs lane ----
    h2: dict[str, object] = {"ratios": {}, "smt_walks": {}}
    ratios_h2: dict[str, dict] = {}
    for n in (8, 20):
        for tours in (0, 1, 5):
            sd = 7402 if tours == 5 else 7401
            k_al = f"S2_firstuse/aligned/{n}/4096/400/100/{sd}/{tours}/0/all4/A/run"
            k_st = f"S2_firstuse/staggered/{n}/4096/400/100/{sd}/{tours}/0/all4/A/run"
            k_la = f"S2_firstuse/lane/{n}/4096/400/100/{sd}/{tours}/0/all4/A/run"
            ratios_h2[f"n{n}_t{tours}_staggered_over_aligned"] = _paired_summary(by_key[k_st], by_key[k_al])
            ratios_h2[f"n{n}_t{tours}_staggered_over_lane"] = _paired_summary(by_key[k_st], by_key[k_la])
            ratios_h2[f"n{n}_t{tours}_aligned_over_lane"] = _paired_summary(by_key[k_al], by_key[k_la])
    h2["ratios"] = ratios_h2

    h2["smt_walks"] = {
        "packed_over_spread_2w": _paired_summary(
            by_key[f"S2_firstuse/walk/2/128/{xc.WALK_STEPS}/0/7403/0/0/packed/A/run"],
            by_key[f"S2_firstuse/walk/2/128/{xc.WALK_STEPS}/0/7403/0/0/spread/A/run"],
        )
    }

    # Zero-tour invariance check (preregistered in PLAN.md)
    t0_invariance_ok = all(
        0.85 <= ratios_h2[f"n{n}_t0_{pair}"]["wall"]["ratio_median"] <= 1.15
        for n in (8, 20)
        for pair in ("staggered_over_aligned", "aligned_over_lane")
    )
    h2["zero_tour_invariance_ok"] = t0_invariance_ok

    # Preregistered n=20, t=1 classification matching PLAN.md exactly
    r_st_al = ratios_h2["n20_t1_staggered_over_aligned"]["wall"]
    r_st_la = ratios_h2["n20_t1_staggered_over_lane"]["wall"]
    if r_st_al["mirror_3_med_10"][2] < 1.0 and r_st_la["mirror_3_med_10"][0] > 1.0:
        h2["verdict"] = "H2_BOTH_CAPACITY_AND_SET_CONFLICT"
    elif r_st_al["ratio_median"] < 0.70 and r_st_la["mirror_3_med_10"][0] <= 1.0 <= r_st_la["mirror_3_med_10"][2]:
        h2["verdict"] = "H2_CONFLICT_DOMINATED"
    elif 0.85 <= r_st_al["ratio_median"] <= 1.15 and r_st_la["ratio_median"] > 1.25:
        h2["verdict"] = "H2_CAPACITY_DOMINATED"
    else:
        h2["verdict"] = "H2_INTERMEDIATE_OR_MIXED"

    # ---- H3: Prospective 5-tour composition on unseen seed 7402 by frozen M0..M3 (anchor-only!) ----
    walk_1_rows = by_key[f"S2_firstuse/walk/1/128/{xc.WALK_STEPS}/0/7403/0/0/solo/A/run"]
    walk_1_w = median(r.wall_ns for r in walk_1_rows)
    walk_1_c = median(r.cpu_ns for r in walk_1_rows)
    h3_details = {}
    model_names = (
        "M0_AdditiveWarm",
        "M1_FirstTourAdditive",
        "M2_OccScaledHeuristic",
        "M3_ComposableInterface",
    )
    tour_cases = [
        (1, "aligned", "solo"),
        (4, "aligned", "all4"),
        (8, "aligned", "all4"),
        (8, "staggered", "all4"),
        (8, "lane", "all4"),
        (20, "aligned", "all4"),
        (20, "staggered", "all4"),
        (20, "lane", "all4"),
    ]
    for n, mode, place in tour_cases:
        r0 = by_key[f"S2_firstuse/{mode}/{n}/4096/400/100/7401/0/0/{place}/A/run"]
        r1 = by_key[f"S2_firstuse/{mode}/{n}/4096/400/100/7401/1/0/{place}/A/run"]
        r5 = by_key[f"S2_firstuse/{mode}/{n}/4096/400/100/7402/5/0/{place}/A/run"]
        occ1 = median(r.cpu_ns / r.wall_ns for r in r1)
        imb1 = median(r.inventory.occupancy.claim_imbalance for r in r1)
        for clock in ("wall", "cpu"):
            t0 = median(getattr(r, f"{clock}_ns") for r in r0)
            t1 = median(getattr(r, f"{clock}_ns") for r in r1)
            t5 = median(getattr(r, f"{clock}_ns") for r in r5)
            w_ref = walk_1_w if clock == "wall" else walk_1_c
            # STRICTLY anchor-only A/A floor from r1 (NEVER r5!)
            anchor_aa = (
                r1[0].inventory.observability.aa_wall_mad
                if clock == "wall"
                else r1[0].inventory.observability.aa_cpu_mad
            )
            preds = compose_tour_models(
                clock,
                t0_ns=t0,
                t1_ns=t1,
                walk_ns=w_ref,
                walk_steps=xc.WALK_STEPS,
                target_tours=5,
                jobs=400,
                nodes=xc.CHAIN_NODES,
                anchor_occ=occ1,
                anchor_imbalance=imb1,
                same_host=True,
                anchor_aa_floor=anchor_aa,
            )
            h3_details[f"{n}/{mode}/{clock}"] = {
                m: {
                    "status": preds[m].status,
                    "signed_err_pct": round(relative_error_pct(preds[m].predicted_ns, t5), 3)
                    if preds[m].predicted_ns is not None
                    else None,
                }
                for m in model_names
            }
    h3_summary = {}
    for clock in ("wall", "cpu"):
        h3_summary[clock] = {}
        for m in model_names:
            errs = [
                row[m]["signed_err_pct"]
                for k, row in h3_details.items()
                if k.endswith("/" + clock) and row[m]["status"] == "PREDICT"
            ]
            abstained = sum(
                1
                for k, row in h3_details.items()
                if k.endswith("/" + clock) and row[m]["status"] == "ABSTAIN_NOISE"
            )
            h3_summary[clock][m] = {
                "predicted": len(errs),
                "abstained": abstained,
                "median_abs_err_pct": median_abs_error(errs),
                "worst_abs_err_pct": round(max((abs(e) for e in errs), default=0.0), 3) if errs else None,
            }

    # ---- H4: Signalling dual-channel asymmetry (including direct targeted control) ----
    j_s3, w_s3 = xc.S3_JOBS, xc.S3_WARM
    h4 = {
        "n1_same_core_over_shared": _paired_summary(
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/same_core/A/run"],
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n1_cross_core_over_shared": _paired_summary(
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/cross_core/A/run"],
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n1_cross_core_over_same_core": _paired_summary(
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/cross_core/A/run"],
            by_key[f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/same_core/A/run"],
        ),
        "n3_dedicated_over_shared_signal": _paired_summary(
            by_key[f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
            by_key[f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n3_direct_over_shared_signal": _paired_summary(
            by_key[f"S3_signal/direct/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
            by_key[f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n12_dedicated_over_shared_signal": _paired_summary(
            by_key[f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
            by_key[f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n3_unoversub_bcast_over_signal_shared": _paired_summary(
            by_key[f"S3_signal/broadcast/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
            by_key[f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n12_oversub_bcast_over_signal_shared": _paired_summary(
            by_key[f"S3_signal/broadcast/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
            by_key[f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"],
        ),
        "n3_unoversub_bcast_over_signal_dedicated": _paired_summary(
            by_key[f"S3_signal/broadcast/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
            by_key[f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
        ),
        "n12_oversub_bcast_over_signal_dedicated": _paired_summary(
            by_key[f"S3_signal/broadcast/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
            by_key[f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"],
        ),
    }

    # ---- H5: Serialized commit, out-of-lock vs in-lock alloc, BW-vs-futex CPU crossover ----
    h5: dict[str, dict] = {"inside_over_outside": {}, "alloc_contrasts": {}, "smt_packed_over_spread": {}}
    for n, place in ((1, "solo"), (2, "spread"), (2, "packed"), (4, "all4")):
        for st in (0, 32768, 131072):
            k_in = f"S4_commit/inside/{n}/4096/480/120/7404/0/{st}/{place}/A/run"
            k_out = f"S4_commit/outside/{n}/4096/480/120/7404/0/{st}/{place}/A/run"
            k_ia = f"S4_commit/inside_alloc/{n}/4096/480/120/7404/0/{st}/{place}/A/run"
            k_oa = f"S4_commit/outside_alloc/{n}/4096/480/120/7404/0/{st}/{place}/A/run"
            h5["inside_over_outside"][f"n{n}_{place}_s{st}"] = _paired_summary(by_key[k_in], by_key[k_out])
            h5["alloc_contrasts"][f"n{n}_{place}_s{st}_out_alloc_over_out"] = _paired_summary(by_key[k_oa], by_key[k_out])
            h5["alloc_contrasts"][f"n{n}_{place}_s{st}_in_alloc_over_in"] = _paired_summary(by_key[k_ia], by_key[k_in])
    for pol in ("outside", "inside"):
        for st in (0, 32768, 131072):
            h5["smt_packed_over_spread"][f"{pol}_s{st}"] = _paired_summary(
                by_key[f"S4_commit/{pol}/2/4096/480/120/7404/0/{st}/packed/A/run"],
                by_key[f"S4_commit/{pol}/2/4096/480/120/7404/0/{st}/spread/A/run"],
            )

    # ---- H6: Prospective directional scorecard (within-block paired sign resolution) + Fair M4 ----
    contrast_specs = [
        ("xeon_inside_vs_outside_n2_spread_32k", "S4_commit/inside/2/4096/480/120/7404/0/32768/spread/A/run", "S4_commit/outside/2/4096/480/120/7404/0/32768/spread/A/run"),
        ("xeon_inside_vs_outside_n2_packed_32k", "S4_commit/inside/2/4096/480/120/7404/0/32768/packed/A/run", "S4_commit/outside/2/4096/480/120/7404/0/32768/packed/A/run"),
        ("xeon_inside_vs_outside_n4_32k", "S4_commit/inside/4/4096/480/120/7404/0/32768/all4/A/run", "S4_commit/outside/4/4096/480/120/7404/0/32768/all4/A/run"),
        ("xeon_inside_vs_outside_n4_128k", "S4_commit/inside/4/4096/480/120/7404/0/131072/all4/A/run", "S4_commit/outside/4/4096/480/120/7404/0/131072/all4/A/run"),
        ("xeon_alloc_vs_inside_n4_32k", "S4_commit/inside_alloc/4/4096/480/120/7404/0/32768/all4/A/run", "S4_commit/inside/4/4096/480/120/7404/0/32768/all4/A/run"),
        ("xeon_alloc_vs_inside_n4_128k", "S4_commit/inside_alloc/4/4096/480/120/7404/0/131072/all4/A/run", "S4_commit/inside/4/4096/480/120/7404/0/131072/all4/A/run"),
        ("xeon_bcast_vs_signal_n3_shared", f"S3_signal/broadcast/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run", f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_bcast_vs_signal_n3_dedicated", f"S3_signal/broadcast/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run", f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"),
        ("xeon_bcast_vs_signal_n12_shared", f"S3_signal/broadcast/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run", f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_bcast_vs_signal_n12_dedicated", f"S3_signal/broadcast/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run", f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run"),
        ("xeon_same_core_vs_shared_n1", f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/same_core/A/run", f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_cross_core_vs_shared_n1", f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/cross_core/A/run", f"S3_signal/signal/1/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_dedicated_vs_shared_n3", f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run", f"S3_signal/signal/3/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_dedicated_vs_shared_n12", f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/dedicated/A/run", f"S3_signal/signal/12/4096/{j_s3}/{w_s3}/0/0/0/shared/A/run"),
        ("xeon_aligned_vs_lane_n20_t1", "S2_firstuse/aligned/20/4096/400/100/7401/1/0/all4/A/run", "S2_firstuse/lane/20/4096/400/100/7401/1/0/all4/A/run"),
        ("xeon_staggered_vs_lane_n20_t1", "S2_firstuse/staggered/20/4096/400/100/7401/1/0/all4/A/run", "S2_firstuse/lane/20/4096/400/100/7401/1/0/all4/A/run"),
        ("xeon_aligned_vs_lane_n8_t1", "S2_firstuse/aligned/8/4096/400/100/7401/1/0/all4/A/run", "S2_firstuse/lane/8/4096/400/100/7401/1/0/all4/A/run"),
        ("xeon_page_first_vs_rewrite_base", "S5_pages/base/2/0/0/0/0/0/0/spread/A/first", "S5_pages/base/2/0/0/0/0/0/0/spread/A/rewrite"),
        ("xeon_page_first_vs_rewrite_huge", "S5_pages/huge/2/0/0/0/0/0/0/spread/A/first", "S5_pages/huge/2/0/0/0/0/0/0/spread/A/rewrite"),
        ("xeon_smt_packed_vs_spread_walk", f"S2_firstuse/walk/2/128/{xc.WALK_STEPS}/0/7403/0/0/packed/A/run", f"S2_firstuse/walk/2/128/{xc.WALK_STEPS}/0/7403/0/0/spread/A/run"),
    ]
    h6_scorecard = {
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
    h6_cases = {}
    for label, lk, rk in contrast_specs:
        l_rows, r_rows = by_key[lk], by_key[rk]
        l_inv, r_inv = l_rows[0].inventory, r_rows[0].inventory
        for clock in ("wall", "cpu"):
            med_ratio, pos_cnt, n_blk, obs_sign = _paired_ground_truth(l_rows, r_rows, clock)
            row_out = {
                "paired_ratio_median": round(med_ratio, 4),
                "pos_blocks": f"{pos_cnt}/{n_blk}",
                "resolved_sign": obs_sign,
                "models": {},
            }
            for m in model_names:
                fc = predict_contrast_sign(m, clock, l_inv, r_inv, cross_host=True)
                if fc.status == "PREDICT":
                    if obs_sign == 0:
                        h6_scorecard[m]["called_on_unresolved_tie"] += 1
                        row_out["models"][m] = {"status": fc.status, "pred_sign": fc.predicted_sign, "hit": "UNRESOLVED_TIE"}
                    else:
                        h6_scorecard[m]["called_resolved"] += 1
                        hit = fc.predicted_sign == obs_sign
                        h6_scorecard[m]["correct" if hit else "wrong"] += 1
                        row_out["models"][m] = {"status": fc.status, "pred_sign": fc.predicted_sign, "hit": hit}
                elif fc.status == "REFUSE_CLOSURE":
                    h6_scorecard[m]["closure_refused"] += 1
                    row_out["models"][m] = {"status": fc.status, "reason": fc.reason}
                else:
                    h6_scorecard[m]["refused"] += 1
                    row_out["models"][m] = {"status": fc.status, "reason": fc.reason}
            h6_cases[f"{label}/{clock}"] = row_out
    for m, s in h6_scorecard.items():
        s["accuracy_on_resolved_calls"] = (
            round(s["correct"] / s["called_resolved"], 4) if s["called_resolved"] else None
        )

    # Cross-host fair negative controls (M4_FairRidge & M4_FairNNLS): EPYC panel_vm -> Xeon VM!
    ds = recover_all() if recovered is None else recovered
    panel_a = [
        r
        for r in ds["panel_vm"]
        if r.inventory.observability.arm == "A"
        and r.family in ("cache", "queue", "mix", "cpu")
        and not r.inventory.observability.throttled
        and r.inventory.observability.clock_closure_status != "failed_short_exit"
    ]
    epyc_by_k: dict[str, list[ObservationRecord]] = defaultdict(list)
    for r in panel_a:
        epyc_by_k[r.key].append(r)
    train_medians = [
        ObservationRecord(
            key=k,
            family=rs[0].family,
            block=0,
            wall_ns=int(round(median(x.wall_ns for x in rs))),
            cpu_ns=int(round(median(x.cpu_ns for x in rs))),
            inventory=rs[0].inventory,
        )
        for k, rs in epyc_by_k.items()
    ]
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
    xeon_nonpage_a = [
        k
        for k, rs in by_key.items()
        if rs[0].inventory.observability.arm == "A"
        and rs[0].family in ("cache", "queue", "mix", "cpu")
    ]
    h6_linear = {}
    for m_label, nonneg in (("M4_FairRidge", False), ("M4_FairNNLS", True)):
        h6_linear[m_label] = {}
        for clock in ("wall", "cpu"):
            mdl = FairLinearModel(features, nonnegative=nonneg, ridge=1e-4).fit(train_medians, clock)
            errs = []
            neg = 0
            for k in xeon_nonpage_a:
                rs = by_key[k]
                obs = median(getattr(x, f"{clock}_ns") for x in rs)
                pred = mdl.predict_ns(rs[0].inventory)
                if pred <= 0:
                    neg += 1
                errs.append(relative_error_pct(pred, obs))
            h6_linear[m_label][clock] = {
                "xeon_cells": len(errs),
                "median_abs_err_pct": median_abs_error(errs),
                "worst_abs_err_pct": round(max(abs(e) for e in errs), 2),
                "nonpositive_predictions": neg,
            }

    return {
        "status": "HOLD",
        "audit39_status": "INVALID",
        "evaluation_type": "prospective_unseen_host",
        "calibration": {},
        "xeon_quality_pass": review["quality_pass"],
        "xeon_elapsed_s": review["elapsed_s"],
        "xeon_failure_count": review["failure_count"],
        "xeon_s1_raw_4w_failures": review["s1_raw_4w_expected_closure_failures"],
        "xeon_other_failures": review["other_failure_count"],
        "xeon_throttled_blocks": review["throttled_blocks"],
        "xeon_realized_rank": {
            "full_rank": review["realized_rank_audit"]["full_rank"],
            "rank": review["realized_rank_audit"]["rank"],
            "nullity": review["realized_rank_audit"]["nullity"],
            "condition_number": review["realized_rank_audit"]["condition_number"],
        },
        "H1_clock_closure": h1,
        "H2_first_use_deconfounding": h2,
        "H3_prospective_tour_composition": {"summary": h3_summary, "details": h3_details},
        "H4_signalling_asymmetry": h4,
        "H5_commit_and_bw_crossover": h5,
        "H6_prospective_models": {
            "scorecard": h6_scorecard,
            "fair_linear_epyc_to_xeon_negative_controls": h6_linear,
            "cases": h6_cases,
        },
    }


if __name__ == "__main__":
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent / "controls" / "xeon-vm"
    print(json.dumps(evaluate_xeon(target), indent=2, sort_keys=True))

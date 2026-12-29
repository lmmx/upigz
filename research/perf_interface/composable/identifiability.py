"""Algebraic rank/null-space and cross-host identifiability analysis.

Pure Python standard library (safe under `python3 -I`). Uses deterministic
treatment design matrices (`design_feature_map()`), never stochastic runtime
claims/wakes, so rank and conditioning reflect experimental structure alone.

Preserves #39 INVALID: i9_39_invalid rows are used solely for qualitative
cross-host sign/ordering falsification, never calibration or price export.
"""

from __future__ import annotations

from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import median
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.inventory import ObservationRecord, require
    from composable.recover import recover_all
else:
    from .inventory import ObservationRecord, require
    from .recover import recover_all


TIER_1 = "TIER_1_EXACT_INVARIANT"
TIER_2 = "TIER_2_PORTABLE_SIGN"
TIER_3 = "TIER_3_HOST_LOCAL_IDENTIFIABLE"
TIER_4 = "TIER_4_NON_IDENTIFIABLE_WITHOUT_PHYSICAL"


def _jacobi_eigen_symmetric(
    matrix: list[list[float]], tol: float = 1e-14, max_iter: int = 4000
) -> tuple[list[float], list[list[float]]]:
    """Symmetric Jacobi eigendecomposition returning eigenvalues (desc) and eigenvectors (columns)."""
    n = len(matrix)
    if n == 0:
        return [], []
    a = [row[:] for row in matrix]
    v = [[1.0 if i == j else 0.0 for j in range(n)] for i in range(n)]
    converged = n <= 1
    for _ in range(max_iter * max(1, n)):
        p, q, best = 0, 1 if n > 1 else 0, 0.0
        for i in range(n):
            for j in range(i + 1, n):
                val = abs(a[i][j])
                if val > best:
                    best, p, q = val, i, j
        if best <= tol:
            converged = True
            break
        app, aqq, apq = a[p][p], a[q][q], a[p][q]
        if abs(app - aqq) < 1e-30:
            theta = math.pi / 4.0 if apq >= 0 else -math.pi / 4.0
            c, s = math.cos(theta), math.sin(theta)
        else:
            tau = (aqq - app) / (2.0 * apq)
            t = math.copysign(1.0 / (abs(tau) + math.hypot(1.0, tau)), tau)
            c = 1.0 / math.hypot(1.0, t)
            s = t * c
        for i in range(n):
            if i != p and i != q:
                aip, aiq = a[i][p], a[i][q]
                a[i][p] = a[p][i] = c * aip - s * aiq
                a[i][q] = a[q][i] = s * aip + c * aiq
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq
        a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq
        a[p][q] = a[q][p] = 0.0
        for i in range(n):
            vip, viq = v[i][p], v[i][q]
            v[i][p] = c * vip - s * viq
            v[i][q] = s * vip + c * viq

    require(converged, "Jacobi eigensolver failed to converge")
    order = sorted(range(n), key=lambda idx: a[idx][idx], reverse=True)
    evals = [a[idx][idx] for idx in order]
    evecs = [[v[row][idx] for idx in order] for row in range(n)]
    return evals, evecs


def _invert_spd(matrix: list[list[float]]) -> list[list[float]] | None:
    """Invert a symmetric positive-definite matrix via Gauss-Jordan; None if singular."""
    n = len(matrix)
    aug = [row[:] + [1.0 if i == j else 0.0 for j in range(n)] for i, row in enumerate(matrix)]
    for col in range(n):
        piv = max(range(col, n), key=lambda r: abs(aug[r][col]))
        if abs(aug[piv][col]) < 1e-12:
            return None
        aug[col], aug[piv] = aug[piv], aug[col]
        scale = aug[col][col]
        aug[col] = [x / scale for x in aug[col]]
        for r in range(n):
            if r != col:
                f = aug[r][col]
                if f != 0.0:
                    aug[r] = [aug[r][k] - f * aug[col][k] for k in range(2 * n)]
    return [row[n:] for row in aug]


def design_identifiability(
    records: list[ObservationRecord],
    features: list[str] | None = None,
    rank_tol: float = 1e-6,
    centered: bool = False,
) -> dict:
    """Compute exact rank, singular values, conditioning, VIF, and raw-unit null-space basis.

    Uses deterministic `design_feature_map()` rows deduplicated by unique treatment vector.
    When `centered=False` (default, physical zero-intercept models), the Gram matrix is the
    uncentered cosine matrix of unit-L2 columns; `zero_variance_features` are also reported
    to flag features that would be collinear with an intercept. When `centered=True`, columns
    are mean-centered (standard correlation VIF).
    """
    require(len(records) > 0, "empty record list")
    all_names = list(records[0].inventory.design_feature_map().keys())
    names = all_names if features is None else list(features)

    # Deduplicate strictly on deterministic design vectors
    seen: dict[tuple[float, ...], list[float]] = {}
    for rec in records:
        fm = rec.inventory.design_feature_map()
        vec = [round(float(fm[k]), 12) for k in names]
        seen.setdefault(tuple(vec), vec)
    rows = list(seen.values())
    n_unique = len(rows)

    active_idx: list[int] = []
    unexercised: list[str] = []
    zero_variance: list[str] = []
    norms: list[float] = []
    col_means: list[float] = []
    for j, name in enumerate(names):
        col = [r[j] for r in rows]
        raw_norm = math.sqrt(sum(x * x for x in col))
        if raw_norm <= 1e-12:
            unexercised.append(name)
            continue
        mean_j = sum(col) / n_unique
        c_norm = math.sqrt(sum((x - mean_j) ** 2 for x in col))
        if c_norm <= 1e-12:
            zero_variance.append(name)
            if centered:
                continue
        active_idx.append(j)
        col_means.append(mean_j if centered else 0.0)
        norms.append(c_norm if centered else raw_norm)

    active_names = [names[j] for j in active_idx]
    p = len(active_names)
    if p == 0:
        return {
            "centered": centered,
            "unique_designs": n_unique,
            "active_features": [],
            "unexercised_features": unexercised,
            "zero_variance_features": zero_variance,
            "rank": 0,
            "nullity": 0,
            "full_rank": True,
            "singular_values": [],
            "condition_number": None,
            "effective_condition_number": None,
            "null_space_raw_units": [],
            "max_abs_cosine": 0.0,
            "collinear_pairs": [],
            "vif": {},
        }

    x_norm = [
        [(r[j] - col_means[k]) / norms[k] for k, j in enumerate(active_idx)] for r in rows
    ]
    gram = [
        [sum(x_norm[i][a] * x_norm[i][b] for i in range(n_unique)) for b in range(p)]
        for a in range(p)
    ]
    evals, evecs = _jacobi_eigen_symmetric(gram)
    svals = [math.sqrt(max(0.0, ev)) for ev in evals]
    smax = svals[0] if svals else 0.0
    rank = sum(1 for s in svals if s > rank_tol * max(1.0, smax))
    nullity = p - rank
    eff_cond = (smax / svals[rank - 1]) if (rank > 0 and svals[rank - 1] > 0) else math.inf
    true_cond = eff_cond if nullity == 0 else math.inf

    # Convert null-space vectors back to original feature units (X w = 0) and verify residual
    null_space_raw = []
    for k in range(rank, p):
        v_norm = [evecs[row][k] for row in range(p)]
        w_raw = [v_norm[idx] / norms[idx] for idx in range(p)]
        w_l2 = math.sqrt(sum(x * x for x in w_raw))
        w_raw = [x / w_l2 for x in w_raw]
        lead = max(range(p), key=lambda idx: abs(w_raw[idx]))
        if w_raw[lead] < 0:
            w_raw = [-x for x in w_raw]
        # Verify residual ||X_raw w||_2
        resid = math.sqrt(
            sum(
                (sum((rows[i][active_idx[idx]] - col_means[idx]) * w_raw[idx] for idx in range(p))) ** 2
                for i in range(n_unique)
            )
        )
        require(resid < 1e-5 * max(1.0, max(norms)), f"null-space residual too large: {resid}")
        terms = {
            active_names[idx]: round(w_raw[idx], 6)
            for idx in range(p)
            if abs(w_raw[idx]) > 1e-5
        }
        null_space_raw.append(
            {
                "singular_value": round(svals[k], 9),
                "raw_residual_l2": round(resid, 9),
                "weights": terms,
            }
        )

    collinear_pairs = []
    max_cos = 0.0
    for a in range(p):
        for b in range(a + 1, p):
            cos = abs(gram[a][b])
            if cos > max_cos:
                max_cos = cos
            if cos >= 0.98:
                collinear_pairs.append(
                    {"a": active_names[a], "b": active_names[b], "abs_cosine": round(cos, 6)}
                )

    # Rotation-invariant null-projector diagonal & Moore-Penrose pseudoinverse VIF
    vif: dict[str, float | str] = {}
    for a, name in enumerate(active_names):
        null_proj_diag = sum(evecs[a][k] ** 2 for k in range(rank, p))
        if null_proj_diag > 1e-8:
            vif[name] = "inf"
        else:
            # Diagonal of Moore-Penrose pseudoinverse G^+ = sum_{k<r} (1 / lambda_k) v_k v_k^T
            pinv_diag = sum((evecs[a][k] ** 2) / evals[k] for k in range(rank) if evals[k] > 0)
            vif[name] = round(pinv_diag, 4)

    return {
        "centered": centered,
        "unique_designs": n_unique,
        "active_features": active_names,
        "unexercised_features": unexercised,
        "zero_variance_features": zero_variance,
        "rank": rank,
        "nullity": nullity,
        "full_rank": nullity == 0,
        "singular_values": [round(s, 6) for s in svals],
        "condition_number": round(true_cond, 4) if math.isfinite(true_cond) else "inf",
        "effective_condition_number": round(eff_cond, 4) if math.isfinite(eff_cond) else "inf",
        "null_space_raw_units": null_space_raw,
        "max_abs_cosine": round(max_cos, 6),
        "collinear_pairs": collinear_pairs,
        "vif": vif,
    }


def _paired_sign_counts(
    records: list[ObservationRecord],
    lhs_pred,
    rhs_pred,
    block_key=lambda r: r.block,
) -> dict:
    """Compute within-block paired ratios & positive counts (LHS - RHS) on wall and CPU."""
    lhs: dict[object, ObservationRecord] = {}
    rhs: dict[object, ObservationRecord] = {}
    for r in records:
        bk = block_key(r)
        if lhs_pred(r):
            require(bk not in lhs, f"duplicate LHS block {bk} for {r.key}")
            lhs[bk] = r
        if rhs_pred(r):
            require(bk not in rhs, f"duplicate RHS block {bk} for {r.key}")
            rhs[bk] = r
    common = sorted(set(lhs) & set(rhs))
    require(len(common) > 0, "no matched paired blocks")
    w_ratios = [lhs[b].wall_ns / rhs[b].wall_ns for b in common]
    c_ratios = [
        lhs[b].cpu_ns / rhs[b].cpu_ns
        for b in common
        if lhs[b].cpu_ns > 0 and rhs[b].cpu_ns > 0
    ]
    w_pos = sum(1 for b in common if lhs[b].wall_ns > rhs[b].wall_ns)
    c_pos = sum(
        1
        for b in common
        if lhs[b].cpu_ns > 0 and rhs[b].cpu_ns > 0 and lhs[b].cpu_ns > rhs[b].cpu_ns
    )
    return {
        "blocks": len(common),
        "wall_ratio_median": round(median(w_ratios), 6),
        "wall_pos": w_pos,
        "cpu_ratio_median": round(median(c_ratios), 6) if c_ratios else None,
        "cpu_pos": c_pos if c_ratios else None,
    }


def cross_host_identifiability_audit(
    datasets: dict[str, list[ObservationRecord]] | None = None,
) -> dict:
    """Classify cost mechanisms into Tiers 1-4 from recovered traces without physical calibration.

    Uses EPYC VM traces + W6 v5/sections + spent #39 diagnostic signs (NEVER prices).
    """
    ds = recover_all() if datasets is None else datasets

    panel_a = [r for r in ds["panel_vm"] if r.inventory.observability.arm == "A"]
    rp_a = [r for r in ds["return_path"] if r.inventory.observability.arm == "A"]
    rot_a = [r for r in ds["rotation"] if r.inventory.observability.arm == "A"]
    i9_all = ds["i9_39_diagnostic"]

    algebraic = {
        "panel_vm_arm_A": design_identifiability(panel_a),
        "return_path_arm_A": design_identifiability(rp_a),
        "rotation_arm_A": design_identifiability(rot_a),
        "rotation_arm_A_centered": design_identifiability(rot_a, centered=True),
        "epyc_combined_arm_A": design_identifiability(panel_a + rp_a + rot_a),
        "i9_39_diagnostic_only": design_identifiability(i9_all),
    }

    # Tier 1: Wait overlap in W6 sections (wait_sum_ns / post-C0 span_ns)
    sec_on = [r for r in ds["v5_sections"] if r.inventory.commit.wait_sum_ns > 0]
    wait_ratios = [r.wait_overlap_ratio() for r in sec_on]
    wait_gt_one = sum(1 for x in wait_ratios if x is not None and x > 1.0)

    # Cross-host empirical contrast checks
    epyc_inside_vs_outside = _paired_sign_counts(
        panel_a,
        lambda r: r.key == "mix/inside/4/8192/1200/200/6104/0/spread/A/run",
        lambda r: r.key == "mix/outside/4/8192/1200/200/6104/0/spread/A/run",
    )
    i9_inside_vs_outside_n4 = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "inside/4096/4/spread/run",
        lambda r: r.key == "outside/4096/4/spread/run",
    )
    i9_inside_vs_outside_n20 = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "inside/4096/20/spread/run",
        lambda r: r.key == "outside/4096/20/spread/run",
    )

    epyc_bcast_vs_sig = _paired_sign_counts(
        panel_a,
        lambda r: r.key == "queue/broadcast/20/8192/6400/800/0/0/spread/A/run",
        lambda r: r.key == "queue/signal/20/8192/6400/800/0/0/spread/A/run",
    )
    i9_bcast_vs_sig_n20_short = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "broadcast/4096/20/spread/run",
        lambda r: r.key == "signal/4096/20/spread/run",
    )
    i9_bcast_vs_sig_n20_long = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "broadcast/65536/20/spread/run",
        lambda r: r.key == "signal/65536/20/spread/run",
    )

    epyc_first_vs_rewrite_base = _paired_sign_counts(
        panel_a,
        lambda r: r.key == "pages/base/2/0/0/0/0/0/spread/A/first",
        lambda r: r.key == "pages/base/2/0/0/0/0/0/spread/A/rewrite",
    )
    i9_first_vs_rewrite_base = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "base/0/4/spread/first",
        lambda r: r.key == "base/0/4/spread/rewrite",
    )

    epyc_alloc_vs_inside = _paired_sign_counts(
        panel_a,
        lambda r: r.key == "mix/allocate/4/8192/1200/200/6104/0/spread/A/run",
        lambda r: r.key == "mix/inside/4/8192/1200/200/6104/0/spread/A/run",
    )
    i9_alloc_vs_inside_n20_long = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "allocate/65536/20/spread/run",
        lambda r: r.key == "inside/65536/20/spread/run",
    )

    i9_smt_128k = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "chase/128/10/packed/run",
        lambda r: r.key == "chase/128/10/spread/run",
    )
    i9_smt_8m = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "chase/8192/10/packed/run",
        lambda r: r.key == "chase/8192/10/spread/run",
    )

    # Cross-CPU unicast wake: sign FLIPS on #39 n=4 vs n=1 (22/24 negative, preemption relief!)
    epyc_ded_vs_shared_sig = _paired_sign_counts(
        rot_a,
        lambda r: r.key == "signal/grouped/dedicated/A",
        lambda r: r.key == "signal/grouped/shared/A",
    )
    epyc_n4_vs_n1_t0 = _paired_sign_counts(
        rp_a,
        lambda r: r.key == "4/single/0/A",
        lambda r: r.key == "1/single/0/A",
    )
    i9_sig_n4_vs_n1 = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "signal/4096/4/spread/run",
        lambda r: r.key == "signal/4096/1/spread/run",
    )
    i9_sig_n20_vs_n1 = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "signal/4096/20/spread/run",
        lambda r: r.key == "signal/4096/1/spread/run",
    )
    # Multi-lane unicast occupancy depression (occ < 1 when cross_cpu > 0 vs occ ~ 1 at n=1)
    epyc_occ_n1 = round(median(r.realized_occupancy() for r in rp_a if r.key == "1/single/0/A"), 4)
    epyc_occ_n4 = round(median(r.realized_occupancy() for r in rp_a if r.key == "4/single/0/A"), 4)
    i9_occ_n1 = round(median(r.realized_occupancy() for r in i9_all if r.key == "signal/4096/1/spread/run"), 4)
    i9_occ_n4 = round(median(r.realized_occupancy() for r in i9_all if r.key == "signal/4096/4/spread/run"), 4)
    i9_occ_n20 = round(median(r.realized_occupancy() for r in i9_all if r.key == "signal/4096/20/spread/run"), 4)

    epyc_priv_vs_lane_t0 = _paired_sign_counts(
        rp_a,
        lambda r: r.key == "20/single/0/A",
        lambda r: r.key == "20/lane/0/A",
    )
    epyc_priv_vs_lane_t1 = _paired_sign_counts(
        rp_a,
        lambda r: r.key == "20/single/1/A",
        lambda r: r.key == "20/lane/1/A",
    )

    epyc_cpu_raw = _paired_sign_counts(
        ds["cpu_vm"],
        lambda r: r.key == "raw/exit/131072/2/4",
        lambda r: r.key == "raw/plain/131072/2/4",
    )
    i9_cpu_raw = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "exit/262144/4/spread/clock",
        lambda r: r.key == "plain/262144/4/spread/clock",
    )

    classifications = {
        "accounting.wall_occupancy_identity": {
            "tier": TIER_1,
            "mechanism": "occupancy",
            "verdict": "Exact identity wall = cpu / occ whenever clock_closure_status is verified; refused on failed_short_exit.",
            "evidence": {
                "epyc_raw_exit_over_plain_cpu": epyc_cpu_raw["cpu_ratio_median"],
                "i9_raw_exit_over_plain_cpu": i9_cpu_raw["cpu_ratio_median"],
            },
        },
        "commit.wait_overlap_nonadditivity": {
            "tier": TIER_1,
            "mechanism": "serialized_commit",
            "verdict": "Concurrent wait sums exceed post-C0 elapsed span (max wait_sum/span > 1), proving waits overlap and are never additive to wall.",
            "evidence": {
                "w6_sections_on_calls": len(sec_on),
                "wait_sum_exceeds_span_calls": wait_gt_one,
                "median_wait_over_span": round(median(wait_ratios), 4),
                "max_wait_over_span": round(max(wait_ratios), 4),
            },
        },
        "first_use.page_first_touch_gt_rewrite": {
            "tier": TIER_2,
            "mechanism": "first_use",
            "verdict": "Portable positive sign on both wall and CPU across hosts without physical calibration.",
            "evidence": {
                "epyc_base_2w": epyc_first_vs_rewrite_base,
                "i9_base_4w_diag": i9_first_vs_rewrite_base,
            },
        },
        "signalling.broadcast_cpu_gt_signal_cpu": {
            "tier": TIER_2,
            "mechanism": "signalling",
            "verdict": "Unproductive broadcast wakes strictly inflate aggregate CPU on all multi-worker hosts.",
            "evidence": {
                "epyc_20w": epyc_bcast_vs_sig,
                "i9_20w_short_diag": i9_bcast_vs_sig_n20_short,
                "i9_20w_long_diag": i9_bcast_vs_sig_n20_long,
            },
        },
        "commit.inside_wall_gt_outside_wall": {
            "tier": TIER_2,
            "mechanism": "serialized_commit",
            "verdict": "Moving staging work inside mutual exclusion strictly raises elapsed wall and lowers parallel occupancy across hosts.",
            "evidence": {
                "epyc_4w": epyc_inside_vs_outside,
                "i9_4w_diag": i9_inside_vs_outside_n4,
                "i9_20w_diag": i9_inside_vs_outside_n20,
            },
        },
        "signalling.unicast_cross_cpu_occupancy_drop": {
            "tier": TIER_2,
            "mechanism": "signalling",
            "verdict": "Moving unicast signal from same-CPU (n=1, occ~1.0) to multi-lane cross-CPU lowers realized CPU/wall occupancy strictly below 1 across hosts.",
            "evidence": {
                "epyc_occ_n1": epyc_occ_n1,
                "epyc_occ_n4": epyc_occ_n4,
                "i9_occ_n1_diag": i9_occ_n1,
                "i9_occ_n4_diag": i9_occ_n4,
                "i9_occ_n20_diag": i9_occ_n20,
            },
        },
        "first_use.return_to_chain_excess": {
            "tier": TIER_3,
            "mechanism": "first_use",
            "verdict": "Strongly identifiable locally in return_path (8.11x at 1 tour vs 1.03x at 0 tours), but severely near-collinear with 2 MiB set-index collision in recovered traces (exact nullity in panel_vm; |cos|>0.99 in return_path/epyc_combined).",
            "evidence": {
                "epyc_20w_priv_vs_lane_t0": epyc_priv_vs_lane_t0,
                "epyc_20w_priv_vs_lane_t1": epyc_priv_vs_lane_t1,
                "return_path_collinear": algebraic["return_path_arm_A"]["collinear_pairs"],
            },
        },
        "signalling.cross_cpu_wake_wall_direction": {
            "tier": TIER_4,
            "mechanism": "signalling",
            "verdict": "REFUSED WITHOUT HOST/LOAD REGIME: competes same-CPU issuer/worker preemption relief against cross-CPU IPI wake latency (#39 signal/4096/4 vs 1 is 0.9426 wall, 22/24 negative, whereas n=20 vs 1 is 1.84x positive and EPYC dedicated vs shared is 1.35x positive).",
            "evidence": {
                "epyc_ded_vs_shared_20w": epyc_ded_vs_shared_sig,
                "epyc_4w_vs_1w_t0": epyc_n4_vs_n1_t0,
                "i9_4w_vs_1w_short_diag": i9_sig_n4_vs_n1,
                "i9_20w_vs_1w_short_diag": i9_sig_n20_vs_n1,
            },
        },
        "commit.inside_minus_outside_cpu": {
            "tier": TIER_4,
            "mechanism": "serialized_commit",
            "verdict": "REFUSED WITHOUT TARGET MEASUREMENT: sign flips across hosts (+10.9% on EPYC VM where KVM futex dominates vs -17% to -63% on #39 i9 where concurrent memory-bandwidth stall dominates).",
            "evidence": {
                "epyc_4w_cpu_ratio": epyc_inside_vs_outside["cpu_ratio_median"],
                "i9_4w_cpu_ratio_diag": i9_inside_vs_outside_n4["cpu_ratio_median"],
                "i9_20w_cpu_ratio_diag": i9_inside_vs_outside_n20["cpu_ratio_median"],
            },
        },
        "signalling.broadcast_minus_signal_wall": {
            "tier": TIER_4,
            "mechanism": "signalling",
            "verdict": "REFUSED WITHOUT TARGET TOPOLOGY: oversubscribed 4-lane EPYC VM shows +175% broadcast wall penalty, whereas 20-lane #39 i9 shows -22% to -38% (overlapping wakes on dedicated lanes).",
            "evidence": {
                "epyc_20w_4lane_wall_ratio": epyc_bcast_vs_sig["wall_ratio_median"],
                "i9_20w_20lane_short_wall_ratio_diag": i9_bcast_vs_sig_n20_short["wall_ratio_median"],
                "i9_20w_20lane_long_wall_ratio_diag": i9_bcast_vs_sig_n20_long["wall_ratio_median"],
            },
        },
        "commit.allocate_minus_inside": {
            "tier": TIER_4,
            "mechanism": "serialized_commit",
            "verdict": "REFUSED: allocator arena/tcache/mmap sensitivity varies in sign both within and across hosts (e.g. 12/24 tie on EPYC wall).",
            "evidence": {
                "epyc_4w": epyc_alloc_vs_inside,
                "i9_20w_long_diag": i9_alloc_vs_inside_n20_long,
            },
        },
        "occupancy.smt_packed_vs_spread": {
            "tier": TIER_4,
            "mechanism": "occupancy",
            "verdict": "REFUSED WITHOUT TARGET FOOTPRINT+TOPOLOGY: sign flips with working set on #39 (+51% wall / +71% CPU at 128 KiB vs -6% wall / -8% CPU at 8 MiB).",
            "evidence": {
                "i9_128k_10w_diag": i9_smt_128k,
                "i9_8m_10w_diag": i9_smt_8m,
            },
        },
        "first_use.capacity_vs_set_index_conflict": {
            "tier": TIER_4,
            "mechanism": "first_use",
            "verdict": "CONFOUNDED IN RECOVERED EPYC TRACES: exact null-space dependency in panel_vm and severe near-collinearity (|cos|>0.99) in return_path and epyc_combined because every 2 MiB hugepage chain starts at offset 0; requires independent staggered-offset control.",
            "evidence": {
                "panel_vm_nullity": algebraic["panel_vm_arm_A"]["nullity"],
                "epyc_combined_collinear": algebraic["epyc_combined_arm_A"]["collinear_pairs"],
                "return_path_collinear": algebraic["return_path_arm_A"]["collinear_pairs"],
            },
        },
        "observability.unclosed_short_exit_cpu": {
            "tier": TIER_4,
            "mechanism": "observability",
            "verdict": "REFUSED: unmodified short-lived 4-worker exits lose >50% process CPU on both EPYC VM (2.86x exit/plain) and #39 i9 (2.46x); no constant correction factor is identifiable.",
            "evidence": {
                "epyc_raw_exit_over_plain": epyc_cpu_raw,
                "i9_raw_exit_over_plain_diag": i9_cpu_raw,
            },
        },
    }

    tier_counts = defaultdict(int)
    for item in classifications.values():
        tier_counts[item["tier"]] += 1

    return {
        "status": "HOLD",
        "audit39_status": "INVALID",
        "calibration": {},
        "algebraic_rank_audits": algebraic,
        "tier_counts": dict(sorted(tier_counts.items())),
        "classifications": classifications,
    }


if __name__ == "__main__":
    print(json.dumps(cross_host_identifiability_audit(), indent=2, sort_keys=True))

"""Algebraic rank/null-space and cross-host identifiability analysis.

Pure Python standard library (safe under `python3 -I`). No third-party linear
algebra dependencies. Preserves #39 INVALID: i9_39_invalid rows are used solely
for qualitative cross-host sign/ordering falsification, never price export.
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


def _jacobi_eigen_symmetric(matrix: list[list[float]], tol: float = 1e-13, max_iter: int = 2000) -> tuple[list[float], list[list[float]]]:
    """Symmetric Jacobi eigendecomposition returning eigenvalues (desc) and eigenvectors (columns)."""
    n = len(matrix)
    if n == 0:
        return [], []
    a = [row[:] for row in matrix]
    v = [[1.0 if i == j else 0.0 for j in range(n)] for i in range(n)]
    for _ in range(max_iter * max(1, n)):
        p, q, best = 0, 1 if n > 1 else 0, 0.0
        for i in range(n):
            for j in range(i + 1, n):
                val = abs(a[i][j])
                if val > best:
                    best, p, q = val, i, j
        if best <= tol:
            break
        app, aqq, apq = a[p][p], a[q][q], a[p][q]
        if abs(app - aqq) < 1e-30:
            theta = math.pi / 4.0 if apq >= 0 else -math.pi / 4.0
        else:
            tau = (aqq - app) / (2.0 * apq)
            t = math.copysign(1.0 / (abs(tau) + math.hypot(1.0, tau)), tau)
            c = 1.0 / math.hypot(1.0, t)
            s = t * c
            theta = None
        if theta is not None:
            c, s = math.cos(theta), math.sin(theta)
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
) -> dict:
    """Compute exact rank, singular values, condition number, VIF, and null-space basis."""
    require(len(records) > 0, "empty record list")
    all_names = list(records[0].inventory.feature_map().keys())
    names = all_names if features is None else list(features)

    # Deduplicate structurally identical design rows (keep unique feature vectors)
    # so block replication does not distort conditioning vs distinct treatments.
    seen: dict[tuple[float, ...], list[float]] = {}
    for rec in records:
        fm = rec.inventory.feature_map()
        vec = [round(float(fm[k]), 12) for k in names]
        seen.setdefault(tuple(vec), vec)
    rows = list(seen.values())
    n_unique = len(rows)

    active_idx: list[int] = []
    unexercised: list[str] = []
    norms: list[float] = []
    for j, name in enumerate(names):
        col_norm = math.sqrt(sum(r[j] * r[j] for r in rows))
        if col_norm <= 1e-12:
            unexercised.append(name)
        else:
            active_idx.append(j)
            norms.append(col_norm)

    active_names = [names[j] for j in active_idx]
    p = len(active_names)
    if p == 0:
        return {
            "unique_designs": n_unique,
            "active_features": [],
            "unexercised_features": unexercised,
            "rank": 0,
            "nullity": 0,
            "full_rank": True,
            "singular_values": [],
            "condition_number": None,
            "null_space": [],
            "max_abs_cosine": 0.0,
            "collinear_pairs": [],
            "vif": {},
        }

    # Column-normalized matrix X_tilde (each active column has unit L2 norm)
    x_norm = [[r[j] / norms[k] for k, j in enumerate(active_idx)] for r in rows]
    gram = [
        [sum(x_norm[i][a] * x_norm[i][b] for i in range(n_unique)) for b in range(p)]
        for a in range(p)
    ]
    evals, evecs = _jacobi_eigen_symmetric(gram)
    svals = [math.sqrt(max(0.0, ev)) for ev in evals]
    smax = svals[0] if svals else 0.0
    rank = sum(1 for s in svals if s > rank_tol * max(1.0, smax))
    nullity = p - rank
    cond = (smax / svals[rank - 1]) if (rank > 0 and svals[rank - 1] > 0) else math.inf

    null_space = []
    for k in range(rank, p):
        vec = [evecs[row][k] for row in range(p)]
        # Canonicalize sign so largest-magnitude entry is positive
        lead = max(range(p), key=lambda idx: abs(vec[idx]))
        if vec[lead] < 0:
            vec = [-x for x in vec]
        terms = {
            active_names[idx]: round(vec[idx], 6)
            for idx in range(p)
            if abs(vec[idx]) > 1e-4
        }
        null_space.append({"singular_value": round(svals[k], 9), "weights": terms})

    collinear_pairs = []
    max_cos = 0.0
    for a in range(p):
        for b in range(a + 1, p):
            cos = abs(gram[a][b])
            if cos > max_cos:
                max_cos = cos
            if cos >= 0.98:
                collinear_pairs.append(
                    {
                        "a": active_names[a],
                        "b": active_names[b],
                        "abs_cosine": round(cos, 6),
                    }
                )

    vif: dict[str, float | str] = {}
    if nullity == 0:
        inv_g = _invert_spd(gram)
        if inv_g is not None:
            for a, name in enumerate(active_names):
                vif[name] = round(inv_g[a][a], 4)
        else:
            for name in active_names:
                vif[name] = "inf"
    else:
        for name in active_names:
            # Mark features participating in the null space as infinite VIF
            in_null = any(name in ns["weights"] for ns in null_space)
            vif[name] = "inf" if in_null else "rank_deficient_system"

    return {
        "unique_designs": n_unique,
        "active_features": active_names,
        "unexercised_features": unexercised,
        "rank": rank,
        "nullity": nullity,
        "full_rank": nullity == 0,
        "singular_values": [round(s, 6) for s in svals],
        "condition_number": round(cond, 4) if math.isfinite(cond) else "inf",
        "null_space": null_space,
        "max_abs_cosine": round(max_cos, 6),
        "collinear_pairs": collinear_pairs,
        "vif": vif,
    }


def _group_medians(
    records: list[ObservationRecord], key_fn
) -> dict[object, dict[str, float]]:
    buckets: dict[object, list[ObservationRecord]] = defaultdict(list)
    for r in records:
        buckets[key_fn(r)].append(r)
    out = {}
    for k, rs in buckets.items():
        ws = [r.wall_ns for r in rs]
        cs = [r.cpu_ns for r in rs if r.cpu_ns > 0]
        occs = [r.cpu_ns / r.wall_ns for r in rs if r.cpu_ns > 0]
        out[k] = {
            "n": len(rs),
            "wall_ns": median(ws),
            "cpu_ns": median(cs) if cs else 0.0,
            "occ": median(occs) if occs else 0.0,
        }
    return out


def _paired_sign_counts(
    records: list[ObservationRecord],
    lhs_pred,
    rhs_pred,
    block_key=lambda r: r.block,
) -> dict:
    """Compute within-block paired ratios & positive counts (LHS - RHS) on wall and CPU."""
    lhs = {block_key(r): r for r in records if lhs_pred(r)}
    rhs = {block_key(r): r for r in records if rhs_pred(r)}
    common = sorted(set(lhs) & set(rhs))
    require(len(common) > 0, "no matched paired blocks")
    w_ratios = [lhs[b].wall_ns / rhs[b].wall_ns for b in common]
    c_ratios = [lhs[b].cpu_ns / rhs[b].cpu_ns for b in common if lhs[b].cpu_ns > 0 and rhs[b].cpu_ns > 0]
    w_pos = sum(1 for b in common if lhs[b].wall_ns > rhs[b].wall_ns)
    c_pos = sum(
        1 for b in common if lhs[b].cpu_ns > 0 and rhs[b].cpu_ns > 0 and lhs[b].cpu_ns > rhs[b].cpu_ns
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

    # 1. Per-study algebraic design-matrix identifiability audits
    panel_a = [r for r in ds["panel_vm"] if r.inventory.observability.arm == "A"]
    rp_a = [r for r in ds["return_path"] if r.inventory.observability.arm == "A"]
    rot_a = [r for r in ds["rotation"] if r.inventory.observability.arm == "A"]
    i9_all = ds["i9_39_diagnostic"]

    algebraic = {
        "panel_vm_arm_A": design_identifiability(panel_a),
        "return_path_arm_A": design_identifiability(rp_a),
        "rotation_arm_A": design_identifiability(rot_a),
        "epyc_combined_arm_A": design_identifiability(panel_a + rp_a + rot_a),
        "i9_39_diagnostic_only": design_identifiability(i9_all),
    }

    # 2. Exact conservation & wait-overlap checks (Tier 1)
    sec_on = [r for r in ds["v5_sections"] if r.inventory.commit.wait_sum_ns > 0]
    wait_ratios = [r.wait_overlap_ratio() for r in sec_on]
    wait_gt_one = sum(1 for x in wait_ratios if x is not None and x > 1.0)

    # 3. Cross-host empirical contrast checks (EPYC VM vs spent #39 i9 diagnostic signs)
    # 3a. Serialized commit: inside vs outside
    epyc_inside_vs_outside = _paired_sign_counts(
        panel_a,
        lambda r: r.key.startswith("mix/inside/4/8192/1200/200/6104/0/spread/A/"),
        lambda r: r.key.startswith("mix/outside/4/8192/1200/200/6104/0/spread/A/"),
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

    # 3b. Signalling: broadcast vs signal
    epyc_bcast_vs_sig = _paired_sign_counts(
        panel_a,
        lambda r: r.key.startswith("queue/broadcast/20/8192/6400/800/0/0/spread/A/"),
        lambda r: r.key.startswith("queue/signal/20/8192/6400/800/0/0/spread/A/"),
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

    # 3c. First-touch pages vs rewrite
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

    # 3d. Allocate vs inside
    epyc_alloc_vs_inside = _paired_sign_counts(
        panel_a,
        lambda r: r.key.startswith("mix/allocate/4/8192/1200/200/6104/0/spread/A/"),
        lambda r: r.key.startswith("mix/inside/4/8192/1200/200/6104/0/spread/A/"),
    )
    i9_alloc_vs_inside_n20_long = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "allocate/65536/20/spread/run",
        lambda r: r.key == "inside/65536/20/spread/run",
    )

    # 3e. SMT packed vs spread (footprint sign flip in #39!)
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

    # 3f. Cross-CPU wake fraction (rotation dedicated vs shared signal)
    epyc_ded_vs_shared_sig = _paired_sign_counts(
        rot_a,
        lambda r: r.key == "signal/grouped/dedicated/A",
        lambda r: r.key == "signal/grouped/shared/A",
    )
    # Also n=4 vs n=1 single-ticket in return_path (cross_cpu 0.75 vs 0.0)
    epyc_n4_vs_n1_t0 = _paired_sign_counts(
        rp_a,
        lambda r: r.key == "4/single/0/A",
        lambda r: r.key == "1/single/0/A",
    )
    # #39 signal n=20 vs n=1 K=4096 (cross_cpu 0.95 vs 0.0)
    i9_sig_n20_vs_n1 = _paired_sign_counts(
        i9_all,
        lambda r: r.key == "signal/4096/20/spread/run",
        lambda r: r.key == "signal/4096/1/spread/run",
    )

    # 3g. Cache first-use (20 private vs 20 lane at 1 tour vs 0 tours in return_path)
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

    # 3h. Clock closure failure (short 4-worker raw exit/plain CPU ratio)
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

    # 4. Formal 4-tier classification table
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
            "verdict": "Concurrent wait sums exceed elapsed span (max wait_sum/wall > 1), proving waits overlap and are never additive to wall.",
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
        "signalling.cross_cpu_wake_idle_gap": {
            "tier": TIER_2,
            "mechanism": "signalling",
            "verdict": "Increasing cross_cpu_wake_fraction on unicast signal increases elapsed wall and depresses CPU/wall occupancy below 1.",
            "evidence": {
                "epyc_ded_vs_shared_20w": epyc_ded_vs_shared_sig,
                "epyc_4w_vs_1w_t0": epyc_n4_vs_n1_t0,
                "i9_20w_vs_1w_diag": i9_sig_n20_vs_n1,
            },
        },
        "first_use.return_to_chain_excess": {
            "tier": TIER_3,
            "mechanism": "first_use",
            "verdict": "Strongly identifiable locally in return_path (8.11x at 1 tour vs 1.03x at 0 tours), but confounded with 2 MiB set-index collision in recovered traces (requires orthogonal staggered-offset control).",
            "evidence": {
                "epyc_20w_priv_vs_lane_t0": epyc_priv_vs_lane_t0,
                "epyc_20w_priv_vs_lane_t1": epyc_priv_vs_lane_t1,
                "return_path_null_space": algebraic["return_path_arm_A"]["null_space"],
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
            "verdict": "REFUSED: allocator arena/tcache/mmap sensitivity varies in sign both within and across hosts.",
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
            "verdict": "ALGEBRAICALLY CONFOUNDED in recovered EPYC traces (same_set_collision_degree and chains_per_lane are collinear in return_path/panel_vm); requires independent staggered-offset control.",
            "evidence": {
                "epyc_combined_nullity": algebraic["epyc_combined_arm_A"]["nullity"],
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

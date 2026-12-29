"""Competing falsifiable performance models over executable structural inventories.

Models:
  M0_AdditiveWarm         Naive isolated warm-only additive baseline (CP62 strawman).
  M1_FirstTourAdditive    First-tour separated additive baseline (CP68 rule).
  M2_OccScaledHeuristic   Explored alternative (negative/rejected): scales steady loop
                          work by 1/base_occ and uses ungated directional heuristics.
                          Retained honestly to document why occ-scaling misattributes
                          fixed handoff idle gaps to loop iterations.
  M3_ComposableInterface  Proposed candidate: unadjusted matched-geometry composition
                          with anchor-only imbalance interval bounds, strictly
                          antisymmetric matched-work contrast rules, clock-closure
                          refusal, and Tier-4 non-identifiability refusal.
  M4_FairRidge            Fair negative control: zero-intercept, relative-weighted Ridge
                          on per-lane wall / deterministic CPU features (no #39/throttled).
  M4_FairNNLS             Fair negative control: zero-intercept, relative-weighted
                          non-negative least squares (NNLS) on the same fair features.

No model imports spent #39 i9 rows as calibrated parameters. All #39 evaluations are
strictly zero-parameter directional sign / regime falsification checks.
"""

from __future__ import annotations

from dataclasses import dataclass
import math
from pathlib import Path
from statistics import median
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.identifiability import TIER_1, TIER_2, TIER_3, TIER_4, _invert_spd
    from composable.inventory import (
        ObservationRecord,
        StructuralInventory,
        enforce_diagnostic_fit_guard,
        require,
    )
else:
    from .identifiability import TIER_1, TIER_2, TIER_3, TIER_4, _invert_spd
    from .inventory import (
        ObservationRecord,
        StructuralInventory,
        enforce_diagnostic_fit_guard,
        require,
    )


@dataclass(frozen=True)
class Forecast:
    """Structured prediction or explicit abstention/refusal from a competing model."""

    model: str
    clock: str
    status: str  # "PREDICT", "ABSTAIN_NOISE", "REFUSE_NON_IDENTIFIABLE", "REFUSE_CLOSURE"
    predicted_ns: float | None = None
    interval_ns: tuple[float, float] | None = None
    predicted_sign: int | None = None  # +1 (lhs > rhs), -1 (lhs < rhs), 0 (tie)
    tier: str | None = None
    reason: str = ""
    mechanism_breakdown: dict[str, float] | None = None


def _predict_compose_tours(
    model_name: str,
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
    anchor_imbalance: float,
    same_host: bool,
    anchor_aa_floor: float | None,
    gated: bool,
    set_conflict_changed: bool = False,
) -> Forecast:
    """Dimensionless structural tour-composition forecast for M0..M3.

    Strictly uses anchor-only observables (`anchor_occ`, `anchor_imbalance`,
    `anchor_aa_floor`)—never any target-cell measurement or noise floor.
    """
    require(clock in ("wall", "cpu"), "clock")
    require(target_tours >= 1 and walk_steps > 0 and jobs > 0 and nodes > 0, "tour args")
    d_unit = walk_ns * (jobs * nodes / walk_steps)

    if gated and not same_host:
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="Cross-host absolute tour time requires target-host anchor (Tier 4)",
        )
    if gated and set_conflict_changed:
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="Reuse/set-conflict geometry changed between anchor and target (Tier 4)",
        )

    if model_name == "M0_AdditiveWarm":
        pred = t0_ns + target_tours * d_unit
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_ns=pred,
            tier=TIER_3,
            mechanism_breakdown={"baseline": t0_ns, "warm_tours": target_tours * d_unit},
        )

    if model_name == "M1_FirstTourAdditive":
        if t1_ns is None or target_tours == 1:
            pred = t0_ns + target_tours * d_unit
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_ns=pred,
                tier=TIER_3,
                reason="No T1 anchor available; falls back to warm-only",
                mechanism_breakdown={"baseline": t0_ns, "warm_tours": target_tours * d_unit},
            )
        extra = (target_tours - 1) * d_unit
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_ns=t1_ns + extra,
            tier=TIER_3,
            mechanism_breakdown={"first_tour_anchor": t1_ns, "steady_tours": extra},
        )

    if model_name == "M2_OccScaledHeuristic":
        # Explored negative alternative: divides steady tour increment by anchor_occ (<0.98).
        # Retained explicitly to document why scaling inner-loop work by fixed-handoff occ
        # degrades well-modeled single-active cases (e.g. return_path 8/single: -1.06% -> +9.48%).
        if t1_ns is None or target_tours == 1:
            pred = t0_ns + target_tours * d_unit
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_ns=pred,
                tier=TIER_3,
                reason="Ungated fallback without T1 anchor",
            )
        occ_factor = (
            1.0 / anchor_occ
            if (clock == "wall" and anchor_occ is not None and 0.25 <= anchor_occ < 0.98)
            else 1.0
        )
        extra = (target_tours - 1) * d_unit * occ_factor
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_ns=t1_ns + extra,
            tier=TIER_3,
            mechanism_breakdown={
                "first_tour_anchor": t1_ns,
                "steady_tours_occ_scaled": extra,
                "occ_factor": occ_factor,
            },
        )

    # M3_ComposableInterface:
    # 1. Refuses unanchored first-tour extrapolation (first-use excess is non-identifiable from warm walk).
    # 2. Uses physically sound unadjusted steady increment (no fake 1/occ loop scaling).
    # 3. Emits an anchor-only structural interval [T1 + (t-1)*D, T1 + (t-1)*D * anchor_imbalance]
    #    reflecting observed burst claim imbalance without reading any target-cell property.
    # 4. Flags unreliable noisy anchors (anchor_aa_floor > 0.15) via ABSTAIN_NOISE rather than
    #    penalizing small increments on quiet anchors.
    if t1_ns is None or target_tours == 1:
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="First-tour return cost is not identifiable from zero-tour + isolated warm walk alone",
        )
    extra = (target_tours - 1) * d_unit
    lo = t1_ns + extra
    hi = t1_ns + extra * max(1.0, anchor_imbalance)
    if anchor_aa_floor is not None and anchor_aa_floor > 0.15:
        return Forecast(
            model=model_name,
            clock=clock,
            status="ABSTAIN_NOISE",
            predicted_ns=lo,
            interval_ns=(lo, hi),
            tier=TIER_3,
            reason=f"Anchor A/A noise floor ({anchor_aa_floor:.3f}) exceeds 15% stability limit",
            mechanism_breakdown={"first_tour_anchor": t1_ns, "steady_tours": extra},
        )
    return Forecast(
        model=model_name,
        clock=clock,
        status="PREDICT",
        predicted_ns=lo,
        interval_ns=(lo, hi),
        tier=TIER_3,
        mechanism_breakdown={
            "first_tour_anchor": t1_ns,
            "steady_tours": extra,
            "anchor_imbalance": max(1.0, anchor_imbalance),
        },
    )


def _predict_contrast_ordered(
    model_name: str,
    clock: str,
    lhs: StructuralInventory,
    rhs: StructuralInventory,
    *,
    cross_host: bool,
) -> Forecast | None:
    """Single-direction rule evaluator; caller wraps for strict antisymmetry."""
    gated = model_name == "M3_ComposableInterface"

    # Helper: matched compute/job work check so incomparable workloads never trigger a contrast
    same_jobs_mult = (
        lhs.inherent.mult_ops == rhs.inherent.mult_ops
        and lhs.signalling.jobs == rhs.signalling.jobs
    )

    # 1. Serialized commit: inside vs outside (matched work, matched width > 1, nonzero staging)
    if (
        same_jobs_mult
        and lhs.commit.policy == "inside"
        and rhs.commit.policy == "outside"
        and lhs.occupancy.workers == rhs.occupancy.workers
        and lhs.occupancy.workers > 1
        and lhs.inherent.stage_bytes == rhs.inherent.stage_bytes
        and lhs.commit.serial_commit_bytes > 0
        and lhs.first_use.first_tour_steps == rhs.first_use.first_tour_steps
    ):
        if clock == "wall":
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_2,
                reason="Serializing commit staging inside mutual exclusion increases elapsed wall",
            )
        if model_name in ("M0_AdditiveWarm", "M1_FirstTourAdditive"):
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_2,
                reason="Additive lock model predicts positive CPU overhead",
            )
        if model_name == "M2_OccScaledHeuristic":
            # Pure topology-free ungated heuristic (NO covert physical_cores host proxy!):
            # predicts -1 when concurrent_bw_lanes >= 4 (assumes memory bus saturates at 4 lanes)
            pred_s = -1 if rhs.occupancy.concurrent_bw_lanes >= 4 else +1
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=pred_s,
                tier=TIER_3,
                reason="Ungated BW-saturation heuristic on concurrent_bw_lanes >= 4",
            )
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="inside - outside CPU sign flips between futex-dominated and BW-stall-dominated hosts",
        )

    # 2. In-lock dynamic allocation: allocate vs inside (matched work & width)
    if (
        same_jobs_mult
        and lhs.commit.policy == "allocate"
        and rhs.commit.policy == "inside"
        and lhs.occupancy.workers == rhs.occupancy.workers
        and lhs.inherent.stage_bytes == rhs.inherent.stage_bytes
        and lhs.first_use.first_tour_steps == rhs.first_use.first_tour_steps
    ):
        if not gated:
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_3,
                reason="Assumes dynamic malloc/free inside lock strictly adds time",
            )
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="In-lock allocator tcache/arena/mmap cost varies in sign within and across hosts",
        )

    # 3. Signalling: broadcast vs signal (matched compute, jobs, width > 1)
    if (
        same_jobs_mult
        and lhs.signalling.policy == "broadcast"
        and rhs.signalling.policy == "signal"
        and lhs.occupancy.workers == rhs.occupancy.workers
        and lhs.occupancy.workers > 1
        and lhs.signalling.issuer_on_worker_lane == rhs.signalling.issuer_on_worker_lane
    ):
        if clock == "cpu":
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_2,
                reason="Unproductive broadcast wakes strictly increase aggregate CPU",
            )
        if model_name in ("M0_AdditiveWarm", "M1_FirstTourAdditive"):
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_2,
                reason="Additive wake model treats broadcast wakes as positive wall penalty",
            )
        if model_name == "M2_OccScaledHeuristic":
            pred_s = +1 if lhs.occupancy.oversubscription > 1.0 else -1
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=pred_s,
                tier=TIER_3,
                reason="Ungated oversubscription heuristic on broadcast wall",
            )
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="broadcast - signal wall sign depends on target oversubscription and wake overlap",
        )

    # 4. Signalling cross-CPU wake fraction (unicast signal, matched compute & jobs)
    if (
        same_jobs_mult
        and lhs.signalling.policy == "signal"
        and rhs.signalling.policy == "signal"
        and lhs.first_use.first_tour_steps == rhs.first_use.first_tour_steps == 0
        and lhs.signalling.cross_cpu_wake_fraction > rhs.signalling.cross_cpu_wake_fraction + 1e-6
    ):
        if model_name in ("M0_AdditiveWarm", "M1_FirstTourAdditive"):
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=0,
                tier=TIER_3,
                reason="Ignores issuer placement / cross-CPU wake fraction (predicts tie)",
            )
        if model_name == "M2_OccScaledHeuristic":
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_3,
                reason="Ungated heuristic assumes higher cross_cpu_wake_fraction always raises time",
            )
        # M3: Tier 4 because same-CPU issuer/worker preemption relief competes with cross-CPU
        # IPI latency (falsified at #39 signal/4096/4 vs 1 where wall dropped 5.7% in 22/24 blocks!)
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="Cross-CPU wake trades off same-CPU preemption relief against IPI wake gap (Tier 4)",
        )

    # 5. Cache first-use: more chains_per_lane at matched >=1 tour, jobs, mult_ops, backing
    if (
        same_jobs_mult
        and lhs.first_use.first_tour_steps > 0
        and lhs.first_use.first_tour_steps == rhs.first_use.first_tour_steps
        and lhs.first_use.working_set_bytes_per_chain == rhs.first_use.working_set_bytes_per_chain
        and lhs.first_use.backing == rhs.first_use.backing
        and lhs.first_use.chains_per_lane > rhs.first_use.chains_per_lane + 1e-6
    ):
        if model_name == "M0_AdditiveWarm":
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=0,
                tier=TIER_3,
                reason="Warm-only model ignores chain ownership / reuse geometry (predicts tie)",
            )
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_sign=+1,
            tier=TIER_3,
            reason="Higher chains_per_lane increases first-use cache eviction/conflict pressure",
        )

    # 6. Page first-touch vs rewrite (matched backing & bytes)
    if (
        lhs.first_use.first_touch_bytes > 0
        and rhs.inherent.rewrite_bytes == lhs.first_use.first_touch_bytes
        and lhs.first_use.backing == rhs.first_use.backing
        and lhs.occupancy.active_lanes == rhs.occupancy.active_lanes
    ):
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_sign=+1,
            tier=TIER_2,
            reason="First-touch page fault + zero-fill strictly exceeds populated rewrite",
        )

    # 7. SMT packed vs spread on pointer chase (matched steps, working set, lanes)
    if (
        lhs.inherent.steady_steps > 0
        and lhs.inherent.steady_steps == rhs.inherent.steady_steps
        and lhs.first_use.working_set_bytes_per_chain == rhs.first_use.working_set_bytes_per_chain
        and lhs.occupancy.active_lanes == rhs.occupancy.active_lanes
        and lhs.occupancy.smt_packed_fraction > rhs.occupancy.smt_packed_fraction + 1e-6
    ):
        if not gated:
            return Forecast(
                model=model_name,
                clock=clock,
                status="PREDICT",
                predicted_sign=+1,
                tier=TIER_3,
                reason="Ungated model assumes SMT sibling packing always slows pointer chasing",
            )
        return Forecast(
            model=model_name,
            clock=clock,
            status="REFUSE_NON_IDENTIFIABLE",
            tier=TIER_4,
            reason="SMT packed vs spread depends on target core microarchitecture and working-set regime",
        )

    # 8. Identical CPU compute workload with different observer arms (clock-closure test)
    if (
        lhs.inherent.mult_ops > 0
        and lhs.inherent.mult_ops == rhs.inherent.mult_ops
        and lhs.occupancy.workers == rhs.occupancy.workers
        and lhs.signalling.policy == "none"
        and rhs.signalling.policy == "none"
        and lhs.first_use.first_tour_steps == 0
        and rhs.first_use.first_tour_steps == 0
    ):
        return Forecast(
            model=model_name,
            clock=clock,
            status="PREDICT",
            predicted_sign=0,
            tier=TIER_1,
            reason="Identical work with different observer arms predicts parity (0) unless closure fails",
        )

    return None


def predict_contrast_sign(
    model_name: str,
    clock: str,
    lhs: StructuralInventory,
    rhs: StructuralInventory,
    *,
    cross_host: bool = False,
    aa_noise_floor: float | None = None,
) -> Forecast:
    """Strictly antisymmetric contrast sign predictor (+1: lhs > rhs, -1: lhs < rhs, 0: tie).

    Guarantees `predict(m, clock, rhs, lhs).predicted_sign == -predict(m, clock, lhs, rhs).predicted_sign`
    whenever status == "PREDICT".
    """
    require(clock in ("wall", "cpu"), "clock")
    gated = model_name == "M3_ComposableInterface"

    for side_name, inv in (("lhs", lhs), ("rhs", rhs)):
        if clock == "cpu" and inv.observability.clock_closure_status == "failed_short_exit":
            if gated:
                return Forecast(
                    model=model_name,
                    clock=clock,
                    status="REFUSE_CLOSURE",
                    tier=TIER_4,
                    reason=f"Clock-closure failed on {side_name} short-lived worker exit",
                )

    fwd = _predict_contrast_ordered(model_name, clock, lhs, rhs, cross_host=cross_host)
    if fwd is not None:
        return fwd
    rev = _predict_contrast_ordered(model_name, clock, rhs, lhs, cross_host=cross_host)
    if rev is not None:
        if rev.status == "PREDICT" and rev.predicted_sign is not None:
            return Forecast(
                model=rev.model,
                clock=rev.clock,
                status=rev.status,
                predicted_sign=-rev.predicted_sign,
                tier=rev.tier,
                reason=rev.reason + " (reversed orientation)",
            )
        return rev

    return Forecast(
        model=model_name,
        clock=clock,
        status="REFUSE_NON_IDENTIFIABLE",
        tier=TIER_4,
        reason="No matched-work structural contrast rule covers this pair",
    )


class FairLinearModel:
    """Fair zero-intercept coefficient-fit negative control (relative-weighted Ridge or NNLS).

    Gives linear regression every legitimate modeling advantage:
      - Enforces enforce_diagnostic_fit_guard() (never ingests #39, throttled, or failed-closure rows)
      - Zero intercept (physical zero work -> zero time)
      - Per-lane parallel-normalized features for wall; deterministic design features for CPU
      - Relative-error weighting (w_i = 1 / y_i^2) matching percentage-error scoring
      - Supports both Ridge (`nonnegative=False`) and projected coordinate-descent NNLS (`nonnegative=True`)
    """

    def __init__(
        self,
        features: list[str],
        *,
        nonnegative: bool = False,
        ridge: float = 1e-6,
    ) -> None:
        self.features = list(features)
        self.nonnegative = nonnegative
        self.ridge = ridge
        self.clock: str = "wall"
        self.weights: dict[str, float] = {}
        self.negative_weights: list[str] = []

    def _fmap(self, inv: StructuralInventory, clock: str) -> dict[str, float]:
        return inv.per_lane_wall_feature_map() if clock == "wall" else inv.design_feature_map()

    def fit(self, records: list[ObservationRecord], clock: str) -> "FairLinearModel":
        require(clock in ("wall", "cpu") and len(records) > 0, "fit args")
        enforce_diagnostic_fit_guard(records)
        self.clock = clock

        rows: list[tuple[list[float], float]] = []
        for rec in records:
            y = float(rec.wall_ns if clock == "wall" else rec.cpu_ns) / 1e6
            if y > 0:
                fm = self._fmap(rec.inventory, clock)
                rows.append(([float(fm[k]) for k in self.features], y))
        require(len(rows) > 0, "no positive target values for fit")

        p = len(self.features)
        # Scale each feature by its weighted L2 norm so ridge penalty is scale-invariant
        col_scales = []
        for j in range(p):
            s = math.sqrt(sum((x[j] / y) ** 2 for x, y in rows))
            col_scales.append(s if s > 1e-12 else 1.0)

        # Build scaled relative-weighted normal equations: A_ij = sum_k (x_ki/y_k)*(x_kj/y_k) / (s_i s_j)
        a_mat = [[0.0] * p for _ in range(p)]
        b_vec = [0.0] * p
        for x, y in rows:
            inv_y = 1.0 / y
            xs = [x[j] * inv_y / col_scales[j] for j in range(p)]
            for i in range(p):
                b_vec[i] += xs[i]  # since (y * inv_y) == 1.0
                xi = xs[i]
                for j in range(p):
                    a_mat[i][j] += xi * xs[j]
        for i in range(p):
            a_mat[i][i] += self.ridge

        if not self.nonnegative:
            inv_a = _invert_spd(a_mat)
            require(inv_a is not None, "singular normal equations")
            theta = [sum(inv_a[i][j] * b_vec[j] for j in range(p)) for i in range(p)]
        else:
            # Exact projected Gauss-Seidel coordinate descent for strictly convex NNLS + tiny ridge
            theta = [0.0] * p
            for _ in range(2000):
                max_diff = 0.0
                for i in range(p):
                    dot = sum(a_mat[i][j] * theta[j] for j in range(p) if j != i)
                    new_v = max(0.0, (b_vec[i] - dot) / a_mat[i][i])
                    diff = abs(new_v - theta[i])
                    if diff > max_diff:
                        max_diff = diff
                    theta[i] = new_v
                if max_diff < 1e-12:
                    break

        self.weights = {k: theta[i] / col_scales[i] for i, k in enumerate(self.features)}
        self.negative_weights = [k for k, v in self.weights.items() if v < -1e-6]
        return self

    def predict_ns(self, inv: StructuralInventory) -> float:
        fm = self._fmap(inv, self.clock)
        ms = sum(self.weights[k] * float(fm[k]) for k in self.features)
        return ms * 1e6

    def summary(self) -> dict:
        return {
            "nonnegative": self.nonnegative,
            "ridge": self.ridge,
            "weights_ms_per_unit": {k: round(v, 4) for k, v in self.weights.items()},
            "negative_weight_count": len(self.negative_weights),
            "negative_weights": self.negative_weights,
        }


def compose_tour_models(
    clock: str,
    *,
    t0_ns: float,
    t1_ns: float | None,
    walk_ns: float,
    walk_steps: int,
    target_tours: int,
    jobs: int,
    nodes: int,
    anchor_occ: float | None = None,
    anchor_imbalance: float = 1.0,
    same_host: bool = True,
    anchor_aa_floor: float | None = None,
    set_conflict_changed: bool = False,
) -> dict[str, Forecast]:
    """Run M0..M3 side-by-side on one tour-composition challenge (anchor-only inputs)."""
    out = {}
    for name in (
        "M0_AdditiveWarm",
        "M1_FirstTourAdditive",
        "M2_OccScaledHeuristic",
        "M3_ComposableInterface",
    ):
        out[name] = _predict_compose_tours(
            name,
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
            gated=(name == "M3_ComposableInterface"),
            set_conflict_changed=set_conflict_changed,
        )
    return out


def relative_error_pct(predicted_ns: float, observed_ns: float) -> float:
    return 100.0 * (predicted_ns / observed_ns - 1.0)


def median_abs_error(errors: list[float]) -> float | None:
    return round(median(abs(e) for e in errors), 3) if errors else None

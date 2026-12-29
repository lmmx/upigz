"""Executable structural inventories across five orthogonal cost mechanisms.

Every observation or workload specification decomposes explicitly into:
1. InherentWork       (compute ops, steady memory steps, staging/page bytes, out-of-lock allocs)
2. CacheFirstUse      (first-tour steps, reuse geometry, set-index colliding peers, first-touch)
3. ParallelOccupancy  (lanes, physical cores, SMT packing, oversubscription, imbalance, BW lanes)
4. Signalling         (policy, bursts, returns, unproductive wakes, cross-CPU wake fraction)
5. SerializedCommit   (exclusion policy, acquisitions, ordered commits, serial bytes, in-lock alloc, span)
6. Observability      (host, study, arm, clock closure, calibration eligibility, A/A floor)

Hard contract:
- calibration_eligible=True requires clock_closure_status == "verified", throttled == False,
  and host_id != "i9_39_invalid".
- enforce_calibration_gate() is enforced at calibration/fitting boundaries and refuses any
  ineligible, throttled, unclosed, or spent #39 i9 record.
- Deterministic treatment design features (`design_feature_map()`) are strictly separated
  from stochastic runtime witnesses (`observed_feature_map()`).
"""

from __future__ import annotations

from dataclasses import asdict, dataclass
import hashlib
import json
import math
from typing import Iterable


VALID_BACKINGS = frozenset({"none", "base", "huge"})
VALID_SIG_POLICIES = frozenset({"none", "signal", "broadcast", "direct", "w6_condvar"})
VALID_COMMIT_POLICIES = frozenset({"none", "outside", "inside", "allocate", "w6_mutex"})
VALID_CLOSURES = frozenset(
    {
        "verified",
        "unverified_live_pool",
        "failed_short_exit",
        "observer_perturbed",
        "wall_only",
    }
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _require_nonneg_int(v: object, name: str) -> None:
    require(type(v) is int and v >= 0, name)


def _require_finite_float(v: object, name: str, lo: float = 0.0, hi: float | None = None) -> None:
    require(
        isinstance(v, (int, float))
        and not isinstance(v, bool)
        and math.isfinite(v)
        and v >= lo
        and (hi is None or v <= hi),
        name,
    )


def canon(obj: object) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False)


def sha256_json(obj: object) -> str:
    return hashlib.sha256(canon(obj).encode("utf-8")).hexdigest()


@dataclass(frozen=True)
class InherentWork:
    """Resource-minimal work scaling linearly on an isolated warm lane."""

    mult_ops: int = 0
    steady_steps: int = 0
    stage_bytes: int = 0
    rewrite_bytes: int = 0
    unmap_bytes: int = 0
    out_of_lock_alloc_ops: int = 0

    def __post_init__(self) -> None:
        for name in (
            "mult_ops",
            "steady_steps",
            "stage_bytes",
            "rewrite_bytes",
            "unmap_bytes",
            "out_of_lock_alloc_ops",
        ):
            _require_nonneg_int(getattr(self, name), f"InherentWork.{name}")


@dataclass(frozen=True)
class CacheFirstUse:
    """Cold/return-to-working-set geometry separated from steady traversal."""

    first_tour_steps: int = 0
    working_set_bytes_per_chain: int = 0
    backing: str = "none"
    distinct_chains: int = 0
    chains_per_lane: float = 0.0
    colliding_peers: int = 0  # max(0, chains sharing same 2 MiB set offset - 1)
    expected_intervening_jobs: float = 0.0
    first_touch_bytes: int = 0
    striped: bool = False

    def __post_init__(self) -> None:
        require(self.backing in VALID_BACKINGS, "CacheFirstUse.backing")
        for name in (
            "first_tour_steps",
            "working_set_bytes_per_chain",
            "distinct_chains",
            "colliding_peers",
            "first_touch_bytes",
        ):
            _require_nonneg_int(getattr(self, name), f"CacheFirstUse.{name}")
        _require_finite_float(self.chains_per_lane, "CacheFirstUse.chains_per_lane", 0.0)
        _require_finite_float(
            self.expected_intervening_jobs, "CacheFirstUse.expected_intervening_jobs", 0.0
        )
        require(type(self.striped) is bool, "CacheFirstUse.striped")
        max_peers = max(0, self.distinct_chains - 1)
        require(
            self.colliding_peers <= max_peers,
            "CacheFirstUse.colliding_peers > distinct_chains - 1",
        )


@dataclass(frozen=True)
class ParallelOccupancy:
    """Concurrency structure bridging aggregate CPU and elapsed wall."""

    workers: int = 0
    active_lanes: int = 1
    physical_cores: int = 0  # 0 denotes unknown topology (never used as host proxy)
    smt_packed_fraction: float = 0.0
    oversubscription: float = 1.0
    concurrent_bw_lanes: int = 0
    barrier_width: int = 0
    max_claim_share: float = 0.0
    claim_imbalance: float = 1.0

    def __post_init__(self) -> None:
        _require_nonneg_int(self.workers, "ParallelOccupancy.workers")
        require(
            type(self.active_lanes) is int and self.active_lanes >= 1,
            "ParallelOccupancy.active_lanes",
        )
        _require_nonneg_int(self.physical_cores, "ParallelOccupancy.physical_cores")
        require(
            self.physical_cores <= self.active_lanes,
            "ParallelOccupancy.physical_cores > active_lanes",
        )
        _require_nonneg_int(self.concurrent_bw_lanes, "ParallelOccupancy.concurrent_bw_lanes")
        require(
            self.concurrent_bw_lanes <= self.active_lanes,
            "ParallelOccupancy.concurrent_bw_lanes > active_lanes",
        )
        _require_nonneg_int(self.barrier_width, "ParallelOccupancy.barrier_width")
        _require_finite_float(
            self.smt_packed_fraction, "ParallelOccupancy.smt_packed_fraction", 0.0, 1.0
        )
        _require_finite_float(self.oversubscription, "ParallelOccupancy.oversubscription", 1.0)
        if self.workers > 0:
            require(
                self.oversubscription >= (self.workers / self.active_lanes) - 1e-9,
                "ParallelOccupancy.oversubscription < workers / active_lanes",
            )
        _require_finite_float(
            self.max_claim_share, "ParallelOccupancy.max_claim_share", 0.0, 1.0 + 1e-12
        )
        _require_finite_float(self.claim_imbalance, "ParallelOccupancy.claim_imbalance", 1.0 - 1e-9)


@dataclass(frozen=True)
class Signalling:
    """Wakeup arbitration, unproductive wakes, and cross-CPU handoff geometry."""

    policy: str = "none"
    bursts: int = 0
    jobs: int = 0
    observed_returns: int = 0
    unproductive_wakes: int = 0
    issuer_on_worker_lane: bool = True
    cross_cpu_wake_fraction: float = 0.0
    voluntary_switches: int = 0
    involuntary_switches: int = 0

    def __post_init__(self) -> None:
        require(self.policy in VALID_SIG_POLICIES, "Signalling.policy")
        for name in (
            "bursts",
            "jobs",
            "observed_returns",
            "unproductive_wakes",
            "voluntary_switches",
            "involuntary_switches",
        ):
            _require_nonneg_int(getattr(self, name), f"Signalling.{name}")
        require(type(self.issuer_on_worker_lane) is bool, "Signalling.issuer_on_worker_lane")
        _require_finite_float(
            self.cross_cpu_wake_fraction, "Signalling.cross_cpu_wake_fraction", 0.0, 1.0
        )


@dataclass(frozen=True)
class SerializedCommit:
    """Mutual exclusion, ordered prefix draining, and in-lock work."""

    policy: str = "none"
    mutex_acquisitions: int = 0
    ordered_commits: int = 0
    serial_commit_bytes: int = 0
    in_lock_alloc_ops: int = 0
    burst_contention_width: int = 0
    span_ns: int = 0  # post-C0 / monitored scope elapsed span when distinct from full API wall
    held_ns: int = 0
    drain_ns: int = 0
    wait_sum_ns: int = 0

    def __post_init__(self) -> None:
        require(self.policy in VALID_COMMIT_POLICIES, "SerializedCommit.policy")
        for name in (
            "mutex_acquisitions",
            "ordered_commits",
            "serial_commit_bytes",
            "in_lock_alloc_ops",
            "burst_contention_width",
            "span_ns",
            "held_ns",
            "drain_ns",
            "wait_sum_ns",
        ):
            _require_nonneg_int(getattr(self, name), f"SerializedCommit.{name}")
        require(self.drain_ns <= self.held_ns, "SerializedCommit.drain_ns > held_ns")
        if self.span_ns > 0 and self.held_ns > 0:
            require(self.held_ns <= self.span_ns + 1000, "SerializedCommit.held_ns > span_ns")


@dataclass(frozen=True)
class Observability:
    """Measurement provenance, clock-closure status, and calibration guard."""

    host_id: str
    study_id: str
    arm: str
    clock_closure_status: str
    calibration_eligible: bool = False
    throttled: bool = False
    aa_wall_mad: float | None = None
    aa_cpu_mad: float | None = None

    def __post_init__(self) -> None:
        require(bool(self.host_id) and bool(self.study_id) and bool(self.arm), "Observability.ids")
        require(self.clock_closure_status in VALID_CLOSURES, "Observability.clock_closure_status")
        require(type(self.calibration_eligible) is bool, "Observability.calibration_eligible")
        require(type(self.throttled) is bool, "Observability.throttled")
        if self.calibration_eligible:
            require(
                self.host_id != "i9_39_invalid",
                "Spent #39 receipt is INVALID and can never be calibration_eligible",
            )
            require(
                not self.throttled,
                "Throttled observation can never be calibration_eligible",
            )
            require(
                self.clock_closure_status == "verified",
                f"calibration_eligible requires verified clock closure, got {self.clock_closure_status}",
            )
        for name in ("aa_wall_mad", "aa_cpu_mad"):
            v = getattr(self, name)
            if v is not None:
                _require_finite_float(v, f"Observability.{name}", 0.0)


@dataclass(frozen=True)
class StructuralInventory:
    """Complete executable structural inventory for one execution unit."""

    inherent: InherentWork
    first_use: CacheFirstUse
    occupancy: ParallelOccupancy
    signalling: Signalling
    commit: SerializedCommit
    observability: Observability

    def to_dict(self) -> dict:
        return asdict(self)

    def digest(self) -> str:
        return sha256_json(self.to_dict())

    def design_feature_map(self) -> dict[str, float]:
        """Deterministic pre-execution treatment design features across all five mechanisms.

        Excludes stochastic runtime witnesses (claims imbalance, observed returns/wakes) so
        algebraic design-matrix rank reflects treatment structure, never run-to-run noise.
        """
        # Expected structural broadcast wakes when policy == broadcast on single-ticket queues:
        # bursts * max(0, workers - 1) if single-ticket (bursts == jobs), else 0 for team bursts.
        expected_unprod = (
            self.signalling.bursts * max(0, self.occupancy.workers - 1)
            if (
                self.signalling.policy == "broadcast"
                and self.signalling.bursts == self.signalling.jobs
                and self.signalling.jobs > 0
            )
            else 0
        )
        # Structural minimum mutex acquisitions from treatment design (independent of spurious wakes)
        structural_acqs = (
            2 * self.signalling.jobs
            if self.signalling.jobs > 0
            else self.commit.mutex_acquisitions
        )
        return {
            "inherent.mult_mops": self.inherent.mult_ops / 1e6,
            "inherent.steady_msteps": self.inherent.steady_steps / 1e6,
            "inherent.stage_mb": self.inherent.stage_bytes / 1e6,
            "inherent.rewrite_mb": self.inherent.rewrite_bytes / 1e6,
            "inherent.unmap_mb": self.inherent.unmap_bytes / 1e6,
            "inherent.out_alloc_kops": self.inherent.out_of_lock_alloc_ops / 1e3,
            "first_use.first_tour_msteps": self.first_use.first_tour_steps / 1e6,
            "first_use.chains_per_lane_x_msteps": (
                self.first_use.chains_per_lane * self.first_use.first_tour_steps / 1e6
            ),
            "first_use.colliding_peers_x_msteps": (
                self.first_use.colliding_peers * self.first_use.first_tour_steps / 1e6
            ),
            "first_use.first_touch_mb": self.first_use.first_touch_bytes / 1e6,
            "occupancy.smt_packed_x_mops": (
                self.occupancy.smt_packed_fraction
                * (self.inherent.mult_ops + self.inherent.steady_steps)
                / 1e6
            ),
            "occupancy.concurrent_bw_x_mb": (
                max(0, self.occupancy.concurrent_bw_lanes - 1)
                * (self.inherent.stage_bytes + self.inherent.rewrite_bytes)
                / 1e6
            ),
            "signalling.kbursts": self.signalling.bursts / 1e3,
            "signalling.cross_cpu_kbursts": (
                self.signalling.cross_cpu_wake_fraction * self.signalling.bursts / 1e3
            ),
            "signalling.expected_unprod_kwakes": expected_unprod / 1e3,
            "commit.structural_kacqs": structural_acqs / 1e3,
            "commit.serial_mb": self.commit.serial_commit_bytes / 1e6,
            "commit.in_lock_kallocs": self.commit.in_lock_alloc_ops / 1e3,
        }

    def observed_feature_map(self) -> dict[str, float]:
        """Full structural vector combining deterministic design features and runtime witnesses."""
        base = self.design_feature_map()
        base["occupancy.imbalance_excess"] = max(0.0, self.occupancy.claim_imbalance - 1.0)
        base["signalling.observed_unprod_kwakes"] = self.signalling.unproductive_wakes / 1e3
        base["commit.observed_kacqs"] = self.commit.mutex_acquisitions / 1e3
        return base

    def per_lane_wall_feature_map(self) -> dict[str, float]:
        """Per-lane parallel-normalized deterministic features for fair wall-clock baselines.

        Parallelizable work (compute, steady walk, parallel staging, rewrite, first-touch,
        out-of-lock allocs) divides by effective active lanes; strictly serial work
        (serialized commit bytes, in-lock allocs, single-ticket bursts, unmap) stays unscaled.
        """
        f = self.design_feature_map()
        # For single-ticket queues (burst_contention_width <= 1 or bursts == jobs),
        # only 1 job executes at a time so parallel compute lanes = 1.
        if self.signalling.jobs > 0 and (
            self.commit.burst_contention_width <= 1
            or self.signalling.bursts == self.signalling.jobs
        ):
            par_lanes = 1.0
        else:
            par_lanes = float(max(1, self.occupancy.active_lanes))
        parallel_keys = (
            "inherent.mult_mops",
            "inherent.steady_msteps",
            "inherent.stage_mb",
            "inherent.rewrite_mb",
            "inherent.out_alloc_kops",
            "first_use.first_tour_msteps",
            "first_use.chains_per_lane_x_msteps",
            "first_use.colliding_peers_x_msteps",
            "first_use.first_touch_mb",
            "occupancy.smt_packed_x_mops",
        )
        out = dict(f)
        for k in parallel_keys:
            out[k] = f[k] / par_lanes
        # Serial staging removes parallel stage_mb from the parallel divisor and keeps it serial:
        if self.commit.serial_commit_bytes > 0 and par_lanes > 1.0:
            out["inherent.stage_mb"] = (
                (self.inherent.stage_bytes - self.commit.serial_commit_bytes) / 1e6
            ) / par_lanes
        return out

    # Backwards-compatible alias pointing to deterministic design features
    def feature_map(self) -> dict[str, float]:
        return self.design_feature_map()


@dataclass(frozen=True)
class ObservationRecord:
    """One verified execution trace bound to its executable structural inventory."""

    key: str
    family: str
    block: int
    wall_ns: int
    cpu_ns: int
    inventory: StructuralInventory

    def __post_init__(self) -> None:
        require(bool(self.key) and bool(self.family), "ObservationRecord.key/family")
        _require_nonneg_int(self.block, "ObservationRecord.block")
        require(type(self.wall_ns) is int and self.wall_ns > 0, "ObservationRecord.wall_ns")
        _require_nonneg_int(self.cpu_ns, "ObservationRecord.cpu_ns")
        if self.inventory.commit.held_ns > 0:
            bound = self.inventory.commit.span_ns or self.wall_ns
            require(
                self.inventory.commit.held_ns <= bound + 1000,
                "ObservationRecord.held_ns exceeds span/wall",
            )

    def realized_occupancy(self) -> float:
        """Exact CPU / wall ratio, refused when clock closure failed or wall-only."""
        status = self.inventory.observability.clock_closure_status
        require(
            status not in ("failed_short_exit", "wall_only") and self.cpu_ns > 0,
            f"occupancy refused under clock_closure_status={status}",
        )
        return self.cpu_ns / self.wall_ns

    def idle_wall_gap_ns(self) -> float:
        """Positive elapsed time when active occupancy drops below one lane."""
        status = self.inventory.observability.clock_closure_status
        require(
            status not in ("failed_short_exit", "wall_only") and self.cpu_ns > 0,
            f"idle_wall_gap refused under clock_closure_status={status}",
        )
        return max(0.0, float(self.wall_ns - self.cpu_ns))

    def wait_overlap_ratio(self) -> float | None:
        """Ratio of summed concurrent waits to monitored elapsed span (>1 proves overlap)."""
        if self.inventory.commit.wait_sum_ns <= 0:
            return None
        denom = self.inventory.commit.span_ns or self.wall_ns
        return self.inventory.commit.wait_sum_ns / denom


def enforce_calibration_gate(records: Iterable[ObservationRecord]) -> None:
    """Hard refusal gate: reject any calibration export using ineligible, unclosed, or #39 rows."""
    count = 0
    for rec in records:
        count += 1
        obs = rec.inventory.observability
        if obs.host_id == "i9_39_invalid":
            raise PermissionError(
                f"REFUSED: spent #39 i9 record {rec.key} is INVALID and cannot calibrate"
            )
        if not obs.calibration_eligible:
            raise PermissionError(
                f"REFUSED: record {rec.key} ({obs.study_id}) is not calibration_eligible"
            )
        if obs.throttled:
            raise PermissionError(f"REFUSED: throttled record {rec.key} cannot calibrate")
        if obs.clock_closure_status != "verified":
            raise PermissionError(
                f"REFUSED: clock_closure_status={obs.clock_closure_status} on {rec.key}"
            )
    require(count > 0, "empty calibration set")


def enforce_diagnostic_fit_guard(records: Iterable[ObservationRecord]) -> None:
    """Guard for development-only negative-control fits (blocks #39, throttled, and failed closure)."""
    count = 0
    for rec in records:
        count += 1
        obs = rec.inventory.observability
        if obs.host_id == "i9_39_invalid":
            raise PermissionError(
                f"REFUSED: spent #39 i9 record {rec.key} cannot enter any regression fit"
            )
        if obs.throttled:
            raise PermissionError(
                f"REFUSED: throttled record {rec.key} cannot enter regression fit"
            )
        if obs.clock_closure_status in ("failed_short_exit", "observer_perturbed"):
            raise PermissionError(
                f"REFUSED: invalid/perturbed record {rec.key} ({obs.clock_closure_status})"
            )
    require(count > 0, "empty fit set")

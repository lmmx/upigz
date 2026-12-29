"""Executable structural inventories across five orthogonal cost mechanisms.

Every observation or workload specification decomposes explicitly into:
1. InherentWork       (compute ops, steady memory steps, staging/page bytes, allocs)
2. CacheFirstUse      (first-tour steps, reuse geometry, set-index collision, first-touch)
3. ParallelOccupancy  (lanes, physical cores, SMT packing, oversubscription, imbalance, BW lanes)
4. Signalling         (policy, bursts, returns, unproductive wakes, cross-CPU wake fraction)
5. SerializedCommit   (exclusion policy, acquisitions, ordered commits, serial bytes, in-lock alloc)
6. Observability      (host, study, arm, clock closure, calibration eligibility, A/A floor)

Hard contract:
- Any record with calibration_eligible=False (including spent #39 i9 rows and failed or
  throttled VM panels) can never enter a calibrated price export.
- CPU-derived occupancy is refused whenever clock_closure_status == "failed_short_exit".
"""

from __future__ import annotations

from dataclasses import asdict, dataclass
import hashlib
import json
import math
from typing import Iterable


VALID_BACKINGS = frozenset({"none", "base", "huge"})
VALID_SIG_POLICIES = frozenset({"none", "signal", "broadcast", "direct"})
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
    alloc_ops: int = 0

    def __post_init__(self) -> None:
        for name in (
            "mult_ops",
            "steady_steps",
            "stage_bytes",
            "rewrite_bytes",
            "unmap_bytes",
            "alloc_ops",
        ):
            v = getattr(self, name)
            require(type(v) is int and v >= 0, f"InherentWork.{name}")


@dataclass(frozen=True)
class CacheFirstUse:
    """Cold/return-to-working-set geometry separated from steady traversal."""

    first_tour_steps: int = 0
    working_set_bytes_per_chain: int = 0
    backing: str = "none"
    distinct_chains: int = 0
    chains_per_lane: float = 0.0
    same_set_collision_degree: int = 0
    expected_intervening_jobs: float = 0.0
    first_touch_bytes: int = 0
    striped: bool = False

    def __post_init__(self) -> None:
        require(self.backing in VALID_BACKINGS, "CacheFirstUse.backing")
        for name in (
            "first_tour_steps",
            "working_set_bytes_per_chain",
            "distinct_chains",
            "same_set_collision_degree",
            "first_touch_bytes",
        ):
            v = getattr(self, name)
            require(type(v) is int and v >= 0, f"CacheFirstUse.{name}")
        for name in ("chains_per_lane", "expected_intervening_jobs"):
            v = getattr(self, name)
            require(
                isinstance(v, (int, float))
                and not isinstance(v, bool)
                and math.isfinite(v)
                and v >= 0.0,
                f"CacheFirstUse.{name}",
            )
        require(type(self.striped) is bool, "CacheFirstUse.striped")
        require(
            self.same_set_collision_degree <= self.distinct_chains,
            "CacheFirstUse.same_set_collision_degree > distinct_chains",
        )


@dataclass(frozen=True)
class ParallelOccupancy:
    """Concurrency structure bridging aggregate CPU and elapsed wall."""

    workers: int = 0
    active_lanes: int = 1
    physical_cores: int = 0
    smt_packed_fraction: float = 0.0
    oversubscription: float = 1.0
    concurrent_bw_lanes: int = 0
    barrier_width: int = 0
    max_claim_share: float = 0.0
    claim_imbalance: float = 1.0

    def __post_init__(self) -> None:
        require(type(self.workers) is int and self.workers >= 0, "ParallelOccupancy.workers")
        require(
            type(self.active_lanes) is int and self.active_lanes >= 1,
            "ParallelOccupancy.active_lanes",
        )
        require(
            type(self.physical_cores) is int and self.physical_cores >= 0,
            "ParallelOccupancy.physical_cores",
        )
        require(
            type(self.concurrent_bw_lanes) is int and self.concurrent_bw_lanes >= 0,
            "ParallelOccupancy.concurrent_bw_lanes",
        )
        require(
            type(self.barrier_width) is int and self.barrier_width >= 0,
            "ParallelOccupancy.barrier_width",
        )
        require(
            0.0 <= self.smt_packed_fraction <= 1.0,
            "ParallelOccupancy.smt_packed_fraction",
        )
        require(
            self.oversubscription >= 1.0 and math.isfinite(self.oversubscription),
            "ParallelOccupancy.oversubscription",
        )
        require(0.0 <= self.max_claim_share <= 1.0 + 1e-12, "ParallelOccupancy.max_claim_share")
        require(
            self.claim_imbalance >= 1.0 - 1e-9 and math.isfinite(self.claim_imbalance),
            "ParallelOccupancy.claim_imbalance",
        )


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
            v = getattr(self, name)
            require(type(v) is int and v >= 0, f"Signalling.{name}")
        require(type(self.issuer_on_worker_lane) is bool, "Signalling.issuer_on_worker_lane")
        require(
            0.0 <= self.cross_cpu_wake_fraction <= 1.0,
            "Signalling.cross_cpu_wake_fraction",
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
            "held_ns",
            "drain_ns",
            "wait_sum_ns",
        ):
            v = getattr(self, name)
            require(type(v) is int and v >= 0, f"SerializedCommit.{name}")
        require(self.drain_ns <= self.held_ns, "SerializedCommit.drain_ns > held_ns")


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
        if self.host_id == "i9_39_invalid":
            require(
                self.calibration_eligible is False,
                "Spent #39 receipt is INVALID and can never be calibration_eligible",
            )
        if self.throttled:
            require(
                self.calibration_eligible is False,
                "Throttled observation can never be calibration_eligible",
            )
        for name in ("aa_wall_mad", "aa_cpu_mad"):
            v = getattr(self, name)
            if v is not None:
                require(
                    isinstance(v, (int, float))
                    and not isinstance(v, bool)
                    and math.isfinite(v)
                    and v >= 0.0,
                    f"Observability.{name}",
                )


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

    def feature_map(self) -> dict[str, float]:
        """Numeric structural vector spanning all five orthogonal mechanisms."""
        # Normalized to interpretable units (ops / 1e6, bytes / 1e6, counts / 1e3)
        # so algebraic rank and condition numbers are scale-stable.
        return {
            "inherent.mult_mops": self.inherent.mult_ops / 1e6,
            "inherent.steady_msteps": self.inherent.steady_steps / 1e6,
            "inherent.stage_mb": self.inherent.stage_bytes / 1e6,
            "inherent.rewrite_mb": self.inherent.rewrite_bytes / 1e6,
            "inherent.unmap_mb": self.inherent.unmap_bytes / 1e6,
            "inherent.alloc_kops": self.inherent.alloc_ops / 1e3,
            "first_use.first_tour_msteps": self.first_use.first_tour_steps / 1e6,
            "first_use.chains_per_lane_x_msteps": (
                self.first_use.chains_per_lane * self.first_use.first_tour_steps / 1e6
            ),
            "first_use.set_collision_x_msteps": (
                self.first_use.same_set_collision_degree * self.first_use.first_tour_steps / 1e6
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
            "occupancy.imbalance_excess": max(0.0, self.occupancy.claim_imbalance - 1.0),
            "signalling.kbursts": self.signalling.bursts / 1e3,
            "signalling.cross_cpu_kbursts": (
                self.signalling.cross_cpu_wake_fraction * self.signalling.bursts / 1e3
            ),
            "signalling.unproductive_kwakes": self.signalling.unproductive_wakes / 1e3,
            "commit.mutex_kacqs": self.commit.mutex_acquisitions / 1e3,
            "commit.serial_mb": self.commit.serial_commit_bytes / 1e6,
            "commit.in_lock_kallocs": self.commit.in_lock_alloc_ops / 1e3,
        }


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
        require(type(self.block) is int and self.block >= 0, "ObservationRecord.block")
        require(type(self.wall_ns) is int and self.wall_ns > 0, "ObservationRecord.wall_ns")
        require(type(self.cpu_ns) is int and self.cpu_ns >= 0, "ObservationRecord.cpu_ns")
        if self.inventory.commit.held_ns > 0:
            require(
                self.inventory.commit.held_ns <= self.wall_ns + 1000,
                "ObservationRecord.held_ns exceeds wall_ns",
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
        """Ratio of summed concurrent waits to elapsed wall (>1 proves overlap)."""
        if self.inventory.commit.wait_sum_ns <= 0:
            return None
        return self.inventory.commit.wait_sum_ns / self.wall_ns


def enforce_calibration_gate(records: Iterable[ObservationRecord]) -> None:
    """Hard refusal gate: reject any export attempt using ineligible or #39 rows."""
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
        if obs.clock_closure_status == "failed_short_exit":
            raise PermissionError(
                f"REFUSED: clock-closure failure on {rec.key} cannot calibrate"
            )
    require(count > 0, "empty calibration set")

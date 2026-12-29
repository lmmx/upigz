"""Composable structural performance interface.

Preserves #39 INVALID and the CP71 calibration HOLD. No physical dispatch,
no decoder optimization, no speculative coefficient export.
"""

from .identifiability import (
    TIER_1,
    TIER_2,
    TIER_3,
    TIER_4,
    cross_host_identifiability_audit,
    design_identifiability,
)
from .interface import (
    AUDIT39_STATUS,
    CONTRACT_VERSION,
    MECHANISM_FAMILIES,
    STATUS,
    ComposableInterface,
    full_rank_xeon_negative_controls,
    synthesize_three_host_evidence,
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
from .models import FairLinearModel, Forecast

__all__ = [
    "AUDIT39_STATUS",
    "CONTRACT_VERSION",
    "MECHANISM_FAMILIES",
    "STATUS",
    "TIER_1",
    "TIER_2",
    "TIER_3",
    "TIER_4",
    "CacheFirstUse",
    "ComposableInterface",
    "FairLinearModel",
    "Forecast",
    "InherentWork",
    "Observability",
    "ObservationRecord",
    "ParallelOccupancy",
    "SerializedCommit",
    "Signalling",
    "StructuralInventory",
    "cross_host_identifiability_audit",
    "design_identifiability",
    "enforce_calibration_gate",
    "full_rank_xeon_negative_controls",
    "synthesize_three_host_evidence",
]

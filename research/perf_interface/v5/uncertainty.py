"""Predeclared shared sensitivities and paired decision rule. No test outcomes are inputs."""
from __future__ import annotations

import math
from collections import defaultdict
from dataclasses import asdict

from .engine import Scenario
from .observe import need
from .services import EQUIV

FLOOR = 0.085
MIN_HIT = 0.80
CLOSE = 1.10
A, B, ABSTAIN = "PREDICT_A_FASTER", "PREDICT_B_FASTER", "PREDICT_ABSTAIN"

# Leave-one-out errors describe calibration fragility. Never shift the center by an error.
def errors(hot, name, stages):
    multipliers = {}
    for k in stages:
        source = {"ht5_tail": "ht5_p1", "ht6_tail": "ht6_p1"}.get(k, EQUIV.get(k, k))
        if source in hot["checks"]:
            e = hot["checks"][source]["input_totals_signed"].get(name, 0.)
            need(1+e > 0, "nonpositive calibration ratio")
            multipliers[k] = 1/(1+e)
    return tuple(sorted(multipliers.items()))


def scenarios(hot, stages, machine, thp=False):
    """Use the same scenario index for every cell on a machine."""
    all_cases = [Scenario()]
    groups = defaultdict(list)

    def append(group, name, **kwargs):
        groups[group].append(len(all_cases))
        all_cases.append(Scenario(name=name, **kwargs))

    for k in hot["calibration"]:
        append("omission", "omit_"+k, fold=k)
        append("service_error", "error_"+k, stages=errors(hot, k, stages))

    def change(field, lo, hi, group=None):
        append(group or field, field+"_low", **{field: lo})
        append(group or field, field+"_high", **{field: hi})

    change("frequency", .95, 1.05)
    change("branch", .75, 1.25)
    change("memory", .75, 1.25, "memory_service")
    change("bandwidth", .85, 1.15, "memory_service")
    change("spill", .5, 2., "memory_service")
    append("memory_service", "serialized_fills", serialize=1.)
    change("launch", .5, 2., "scheduler")
    change("dispatch", .5, 2., "scheduler")
    change("page", .75, 1.25, "allocation")
    change("release", .5, 2., "allocation")
    append("speculation", "skip_discards", speculate=0.)
    if machine == "i9":
        change("transfer", .5, 1.5)
        change("smt", .5, 1.5)
    if machine == "i9" or thp:
        change("huge", .5, 2., "allocation")
        append("allocation", "no_huge_races", collision=0.)

    # These are diagnostics only. A world without first touch, for example,
    # is not one member of a plausible forecast envelope.
    ablate = dict(
        no_dependency=dict(dependency=0.), no_branch=dict(branch=0.),
        no_capacity=dict(capacity=False), no_memory=dict(memory=0.),
        no_launch=dict(launch=0.), no_sync=dict(dispatch=0.),
        no_scheduling=dict(launch=0., dispatch=0.), no_output_faults=dict(output=0.),
        no_aux_faults=dict(auxiliary=0.), no_teardown=dict(release=0.),
        no_page_or_release=dict(page=0., release=0.),
    )
    if machine == "i9":
        ablate.update(no_transfer=dict(transfer=0.), no_smt=dict(smt=0.))
    for name, kwargs in ablate.items():
        append("diagnostic", name, **kwargs)
    need(len({s.name for s in all_cases}) == len(all_cases), "duplicate scenario")
    return all_cases, dict(groups)


def metadata(cases, groups):
    default = asdict(Scenario())
    return dict(floor=FLOOR, min_hit=MIN_HIT, close=CLOSE, groups=groups,
                scenarios=[{k: v for k, v in asdict(s).items() if k == "name" or v != default[k]}
                           for s in cases])


def quantile(seq, p):
    vals = sorted(seq)
    x = p*(len(vals)-1)
    lo, hi = math.floor(x), math.ceil(x)
    return vals[lo]+(x-lo)*(vals[hi]-vals[lo])


def direction(low, high):
    need(math.isfinite(high) and 0 < low <= high, "invalid interval")
    return A if low > 1. else B if high < 1. else ABSTAIN


def interval(values, groups):
    """Sensitivity band, deliberately not a confidence interval.

    Each row is either a wall in ns or a matched ratio. Form ratios *before*
    taking perturbations. Preserve the alignment floor even on identical paths.
    """
    need(all(0 < v < math.inf for v in values), "nonpositive prediction")
    central = values[0]
    budget = {"alignment": -math.log1p(-FLOOR)}
    for k, indices in groups.items():
        if k == "diagnostic":
            continue
        moves = [abs(math.log(values[i]/central)) for i in indices]
        budget[k] = quantile(moves, .90) if k in ("omission", "service_error") else max(moves)
    # Overlapping sources of uncertainty are assigned to the same family.
    # A single common factor moves both arms in a paired calculation.
    width = math.sqrt(sum(v*v for v in budget.values()))
    factor = math.exp(width)
    return {"low": central/factor, "central": central, "high": central*factor,
            "log_half_width": width, "components": budget}


def contrast(a, b, groups):
    ratios = [y/x for x, y in zip(a, b, strict=True)]
    band = interval(ratios, groups)
    band["verdict"] = direction(band["low"], band["high"])
    return band

"""Residual accounting on fixed predictions. The outputs cannot be used by the v5 pricer."""
from __future__ import annotations

import argparse
import math
from collections import Counter
from pathlib import Path

from .audit import columns
from .design import CALL, DROP, STREAM, STUDIES, Cell
from .forecast import precision
from .frozen import Panel, records
from .inputs import read, write
from .metrics import TIE, groups, midpoint, quantile, sign
from .observe import need

PANELS = (*STUDIES, "primary", "secondary", "qualification_chunks")


def pct(x):
    return 100*(x-1.)


def distribution(values):
    x = [v for v in values if v is not None]
    ae = list(map(abs, x))
    return dict(n=len(x), median=midpoint(x), median_absolute=midpoint(ae), p90_absolute=quantile(ae, .90))


def index(rows):
    lookup = {(r["key"], r["layout"]): r for r in rows}
    need(len(lookup) == len(rows), "duplicate wall")
    return lookup


def slices(rows, fields):
    def summarize(group):
        return {field: distribution([r[field] for r in group]) for field in fields}
    result = {"all": summarize(rows)}
    for axis in ("arm", "boundary", "t", "corpus", "layout"):
        result[axis] = {k: summarize(v) for k, v in groups(rows, axis).items()}
    return result


def matched_errors(vm, primary):
    """An algebraic factorization, giving neither host an oracle adjustment."""
    local, target = index(vm), index(primary)
    need(local.keys() == {k for k, v in target.items() if v["t"] in (1, 4)}, "unmatched hardware join")
    for key in sorted(local):
        a, b = local[key], target[key]
        base, final = a["predicted_ns"]/a["observed_ns"], b["predicted_ns"]/b["observed_ns"]
        forecast, observation = b["predicted_ns"]/a["predicted_ns"], b["observed_ns"]/a["observed_ns"]
        factor = forecast/observation
        need(math.isclose(final, base*factor), "invalid transfer decomposition")
        yield dict(key=b["key"], layout=b["layout"], corpus=b["corpus"], arm=b["arm"], t=b["t"],
                   boundary=b["boundary"], predicted_i9_over_vm=forecast, measured_i9_over_vm=observation,
                   vm_error_pct=pct(base), transfer_error_pct=pct(factor), i9_error_pct=pct(final),
                   opposed=(base-1)*(factor-1) < 0, transfer_larger=abs(math.log(factor)) > abs(math.log(base)))


def by_work(rows):
    """Factor wall error into occupied-slot work and concurrency. CPU here covers the API only."""
    for r in rows:
        if not r["observed_cpu_per_wall"] or Cell.decode(r["key"]).drop:
            continue
        slots = r["predicted_busy"]
        work = slots*r["predicted_ns"]/r["counters"]["cpu_ns"]
        parallel = slots/r["observed_cpu_per_wall"]
        ratio = r["predicted_ns"]/r["observed_ns"]
        need(math.isclose(work/parallel, ratio, rel_tol=1.e-8), "invalid occupied-time decomposition")
        yield dict(key=r["key"], layout=r["layout"], corpus=r["corpus"], arm=r["arm"], t=r["t"],
                   boundary=r["boundary"], predicted_slots=slots, observed_cpu_per_wall=r["observed_cpu_per_wall"],
                   occupied_time_error_pct=pct(work), concurrency_error_pct=pct(parallel), wall_error_pct=pct(ratio),
                   predicted_hot_dag_fraction=r["schedule_floor_ns"]/r["predicted_ns"],
                   limiting_stage=r["limiting_stage"], limiting_charge=r["limiting_charge"])


def floors(panel, rows):
    """Compare independently required hot service to measured API time, ignoring all positive overheads."""
    for r in rows:
        if Cell.decode(r["key"]).drop:
            continue
        q = panel.explanations[r["key"]]["totals"]
        x, y = r["predicted_ns"], r["observed_ns"]
        floor = q["phase_bound_ns"]
        high = r["measured_ci95"][1] if r["measured_ci95"] else None
        need(floor <= x+1.e-4, "lower bound exceeds prediction")
        yield dict(key=r["key"], layout=r["layout"], corpus=r["corpus"], arm=r["arm"], t=r["t"],
                   boundary=r["boundary"], predicted_ns=x, observed_ns=y, lower_ns=floor,
                   slot_pct=100*q["slot_floor_ns"]/x, affinity_pct=100*q["affinity_increment_ns"]/x,
                   precedence_pct=100*q["precedence_increment_ns"]/x, floor_pct=100*floor/x,
                   floor_minus_measured_pct=pct(floor/y), above_observed=floor > y,
                   above_measured_ci=floor > high if high else None, above_15pct=floor >= 1.15*y)


def summarize_floors(rows):
    def cell(data):
        return dict(n=len(data), above_observed=sum(r["above_observed"] for r in data),
                    with_ci=sum(r["above_measured_ci"] is not None for r in data),
                    above_measured_ci=sum(bool(r["above_measured_ci"]) for r in data),
                    above_15pct=sum(r["above_15pct"] for r in data),
                    mean_fraction_pct={k: sum(r[k] for r in data)/len(data)
                                       for k in ("slot_pct", "affinity_pct", "precedence_pct", "floor_pct")})
    return dict(all=cell(rows), **{axis: {k: cell(v) for k, v in groups(rows, axis).items()}
                                  for axis in ("arm", "boundary", "t", "corpus", "layout")})


def hardware_contrasts(rows):
    """Within-key time changes. Different panels did not necessarily run in the same batch."""
    for (key, layout), a in sorted(index(rows).items()):
        c = Cell.decode(key)
        if c.t == 20:
            yield "t20_vs_t10", a, Cell(c.corpus, c.decoder, 10, c.kib, c.boundary).key
        if c.thp:
            yield "thp_vs_base", a, c.at(DROP if c.drop else CALL).key
        if c.boundary == CALL:
            yield "fresh_vs_stream", a, c.at(STREAM).key


def hardware(rows):
    lookup = index(rows)
    for question, a, other in hardware_contrasts(rows):
        b = lookup[other, a["layout"]]
        # R = B/A, a number above one means the named first setting wins.
        x = b["predicted_ns"]/a["predicted_ns"]
        y = b["observed_ns"]/a["observed_ns"]
        yield dict(comparison=question, corpus=a["corpus"], arm=a["arm"], layout=a["layout"], t=a["t"],
                   boundary=a["boundary"], a=a["key"], b=other, forecast=x, observed=y, error_pct=pct(x/y),
                   forced_hit=sign(x) != TIE and sign(x) == sign(y),
                   cpu_a_over_b=a["counters"]["cpu_ns"]/b["counters"]["cpu_ns"],
                   predicted_concurrency_a_over_b=a["predicted_busy"]/b["predicted_busy"],
                   observed_concurrency_a_over_b=a["observed_cpu_per_wall"]/b["observed_cpu_per_wall"],
                   extra_switches=a["counters"]["nivcsw"]-b["counters"]["nivcsw"],
                   **{k: b["alternatives_ns"][k]/v for k, v in a["alternatives_ns"].items()})


def summarize_hardware(rows):
    def summarize(rr):
        return dict(n=len(rr), median_forecast=midpoint([r["forecast"] for r in rr]),
                    median_measured=midpoint([r["observed"] for r in rr]), hits=sum(r["forced_hit"] for r in rr),
                    ratio_error_pct=distribution([r["error_pct"] for r in rr]),
                    median_cpu_a_over_b=midpoint([r["cpu_a_over_b"] for r in rr]),
                    median_concurrency_a_over_b=midpoint([r["observed_concurrency_a_over_b"] for r in rr]),
                    median_predicted_concurrency_a_over_b=midpoint([r["predicted_concurrency_a_over_b"] for r in rr]),
                    median_no_smt=midpoint([r["no_smt"] for r in rr]),
                    median_no_scheduling=midpoint([r["no_scheduling"] for r in rr]),
                    median_no_page_or_release=midpoint([r["no_page_or_release"] for r in rr]))
    return {k: dict(all=summarize(v), **{axis: {name: summarize(sub) for name, sub in groups(v, axis).items()}
                                         for axis in ("arm", "corpus", "t", "boundary")})
            for k, v in groups(rows, "comparison").items()}


def counterfactuals(pairs, walls):
    """All removals are shown. These are descriptive checks without a winner-selection step."""
    if not pairs:
        return {}
    names = sorted(next(iter(walls.values()))["alternatives_ns"])
    results = {}
    for key in names:
        hits = flips = harm = gain = 0
        errors, changes, movement = [], [], []
        for q in pairs:
            a, b = [walls[q[side], q["layout"]]["alternatives_ns"][key] for side in ("a", "b")]
            ratio = b/a
            hit = sign(ratio) != TIE and sign(ratio) == q["observed_direction"]
            hits += hit
            flips += sign(ratio) != q["direction"]
            harm += q["forced_hit"] and not hit
            gain += hit and not q["forced_hit"]
            errors.append(abs(pct(ratio/q["observed"])))
            changes.append(errors[-1] - abs(q["ratio_error_pct"]))
            movement.append(abs(pct(ratio/q["predicted"])))
        results[key] = dict(n=len(pairs), forced_hits=hits, sign_flips=flips, hits_lost=harm, hits_gained=gain,
                            median_movement_pct=midpoint(movement), ratio_median_abs_pct=midpoint(errors),
                            median_paired_abs_error_change_pp=midpoint(changes))
    return results


def mechanisms(panel, rows):
    """Critical costs are partitions. Counterfactual marginal savings overlap."""
    def shares(arm):
        fields = ("issue", "dependency", "backend", "branch", "l2", "l3", "dram", "llc_queue",
                  "capacity", "smt", "launch", "synchronization", "wake", "aux_release",
                  "first_touch_aux", "first_touch_4k", "first_touch_thp", "thp_collision", "output_release")
        amounts = Counter()
        for r in arm:
            c = Cell.decode(r["key"])
            info = panel.explanations[c.call.key]
            z = {**info["mechanism"], "output_release": info["release_ns"] if c.drop else 0.}
            need(set(z) == set(fields), "unpriced critical cost")
            amounts.update({k: 100*v/r["predicted_ns"]/len(arm) for k, v in z.items()})
        need(math.isclose(sum(amounts.values()), 100., abs_tol=1.e-6), "invalid cost partition")
        return dict(n=len(arm), mean_wall_share_pct=dict(amounts))
    return {k: {a: shares(r) for a, r in groups(rows, k).items()} for k in ("arm", "boundary", "t")}


def diagnose(score, dest, selection="published"):
    """Read single-position panels only. W6 keeps opponent-specific diagnostics in retained/."""
    need(selection in ("published", "all"), "unknown score selection")
    panels = PANELS if selection == "all" else ("vm", "primary", "secondary", "qualification_chunks")
    for name in panels:
        for file in ("provenance.json", "walls.jsonl", "pairs.jsonl"):
            need((score/name/file).is_file(), f"missing {name}/{file} for {selection}")
    dest.mkdir(parents=True)
    panel = Panel("i9")
    walls = {}
    for name in panels:
        d = score/name
        data = panel if name not in STUDIES else Panel(name)
        need(read(d/"provenance.json")["seal"] == data.seal, "foreign forecast")
        rows = list(records(d/"walls.jsonl"))
        pairs = list(records(d/"pairs.jsonl"))
        walls[name] = rows
        need(rows and pairs and len({(p["id"], p["layout"]) for p in pairs}) == len(pairs),
             f"empty panel or duplicate pair in {name}")
        by_key = index(rows)
        info = dict(critical=mechanisms(data, rows), all=counterfactuals(pairs, by_key))
        bounds = list(floors(data, rows))
        columns(dest/(name+"_floors.tsv"), bounds)
        info["bounds"] = summarize_floors(bounds)
        for axis in ("group", "family"):
            info[axis] = {k: counterfactuals(v, by_key) for k, v in groups(pairs, axis).items()}
        occupancy = list(by_work(rows))
        if occupancy:
            columns(dest/(name+"_occupancy.tsv"), occupancy)
            info["occupancy"] = slices(occupancy, ["occupied_time_error_pct", "concurrency_error_pct", "wall_error_pct"])
        write(dest/(name+".json"), precision(info))
    if selection == "all":
        transfer = list(matched_errors(walls["matched_w3"], walls["primary"]))
        need(len(transfer) == 160, "incomplete transfer diagnosis")
        detail = slices(transfer, ["vm_error_pct", "transfer_error_pct", "i9_error_pct"])
        detail["opposing_errors"] = sum(r["opposed"] for r in transfer)
        detail["larger_transfer_errors"] = sum(r["transfer_larger"] for r in transfer)
        columns(dest/"transfer.tsv", transfer)
        write(dest/"transfer.json", precision(detail))
    else:
        # No imputation. The published scores lack a same-input VM measurement.
        write(dest/"transfer.json", dict(status="UNMEASURED", n=0, requires="matched_w3"))
        print("Matched VM-to-i9 transfer unmeasured in the published studies.", flush=True)
    changes = list(hardware(walls["primary"]))
    need(len(changes) == 272, "incomplete i9 mode or thread comparison")
    columns(dest/"hardware.tsv", changes)
    write(dest/"hardware.json", precision(summarize_hardware(changes)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("score", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--selection", choices=("published", "all"), default="published",
                        help="all requires both supplemental VM studies and computes matched transfer")
    diagnose(**vars(parser.parse_args()))

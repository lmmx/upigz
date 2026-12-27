"""Audit every forecast without any measurement receipt. Export transparent service and contrast ledgers."""
from __future__ import annotations

import argparse
import csv
import math
from collections import Counter, defaultdict
from pathlib import Path

from .design import HT, M3, STREAM, STUDIES, W6, Cell, experiment, physical
from .evaluate import MS, Measurements, boundaries
from .forecast import precision
from .frozen import DEFAULT, Panel
from .inputs import EVIDENCE, manifest, price_inputs, read, write
from .machine import HUGE_PAGE, PAGE
from .observe import need
from .trace import JOBS
from .transfer import PARTS, microarchitecture, project
from .uncertainty import A, B, ABSTAIN, CLOSE, FLOOR, contrast, direction, interval


def same(x, y, message):
    # Values were serialized to eleven significant digits at the last step.
    need(math.isclose(x, y, rel_tol=5e-9, abs_tol=5e-9), message)


def band(record, expected):
    for field in ("low", "central", "high", "log_half_width"):
        same(record[field], expected[field], "sensitivity band mismatch")
    need(record["components"].keys() == expected["components"].keys(), "wrong sensitivity sources")
    for field, v in expected["components"].items():
        same(record["components"][field], v, "sensitivity budget mismatch")
    need(record["low"]/record["central"] <= (1-FLOOR)+1.e-9 and
         record["high"]/record["central"] >= (1+FLOOR)-1.e-9, "missing alignment allowance")


def columns(path, records):
    rows = iter(records)
    first = next(rows)
    with path.open("x", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(first), delimiter="\t", lineterminator="\n")
        w.writeheader()
        w.writerow(precision(first))
        for r in rows:
            w.writerow(precision(r))


def verify_wall(c, r, z, scenarios, cells, identity):
    groups = scenarios["groups"]
    values = r["scenario_ns"]
    need(len(scenarios["scenarios"]) == len(values), "scenario length mismatch")
    need(c.path(identity["gz_bytes"]) == r["path"] == z["path"], "wrong dispatch")
    need(identity["raw_bytes"] == r["raw_bytes"], "wrong output size")
    band(r, interval(values, groups))
    wall = z["wall_ns"]
    same(wall + (z["release_ns"] if c.drop else 0.), r["central"], "boundary mismatch")
    if c.drop:
        for a, b in zip(values, cells[c.call.key]["scenario_ns"], strict=True):
            need(b <= a, "release improved elapsed time")
    for field in ("active_ns", "phase", "mechanism", "stages"):
        need(min(z[field].values()) >= -1.e-6, "negative critical charge")
        same(sum(z[field].values()), wall, "path partition does not sum to wall")
    cost = z["totals"]
    same(sum(int(k)*v for k, v in z["active_ns"].items()), cost["busy_ns"], "invalid occupancy")
    need(cost["dag_hot_ns"] <= wall+1.e-4 and cost["dag_hot_ns"] <= cost["solo_hot_ns"]+1.e-4,
         "violated critical lower bound")
    parts = [cost[k] for k in ("slot_floor_ns", "affinity_increment_ns", "precedence_increment_ns")]
    same(sum(parts), cost["phase_bound_ns"], "phase lower bound does not reconcile")
    need(min(parts) >= 0 and cost["dag_hot_ns"] <= cost["phase_bound_ns"]+1.e-4
         and cost["phase_bound_ns"] <= min(cost["solo_hot_ns"], wall)+1.e-4, "impossible service bound")
    byte_count = 0 if c.stream else r["raw_bytes"]
    if c.thp:
        n = math.ceil(byte_count/HUGE_PAGE)
        need(cost["huge_installed"] == n and cost["huge_output_4k"] == n*(HUGE_PAGE//PAGE)
             and not cost["small_output_pages"], "THP page count")
    else:
        need(cost["small_output_pages"] == math.ceil(byte_count/PAGE) and not cost["huge_output_4k"],
             "base page count")
    need((z["release_ns"] > 0) == c.fresh, "wrong release charge")


def verify_pairs(panel, grid):
    unique = {}
    counts = defaultdict(Counter)
    for q in grid.pairs:
        r = panel.pairs[q["id"]]
        need(all(r[k] == v for k, v in q.items()), "pair identity changed")
        a, b = (panel.cells[q[k]] for k in ("a", "b"))
        recomputed = contrast(a["scenario_ns"], b["scenario_ns"], panel.scenarios["groups"])
        band(r, recomputed)
        need(direction(r["low"], r["high"]) == recomputed["verdict"] == r["verdict"], "wrong direction")
        pair = tuple(sorted((q["a"], q["b"])))
        ratio = r["central"] if pair[0] == q["a"] else 1./r["central"]
        same(unique.setdefault(pair, ratio), ratio, "inconsistent overlapping panels")
        d = counts[q["source"]]
        d[r["verdict"]] += 1
        d["pairs"] += 1
        d["predicted_close"] += int(max(ratio, 1./ratio) <= CLOSE)
    return dict(unordered_pairs=len(unique), panel_pairs=len(grid.pairs),
                repeated_pair_identities=len(grid.pairs)-len(unique), by_source=dict(counts))


def triangle(panel):
    ids = ("w6_vs_w5", "w5_vs_w3", "w6_vs_w3") if panel.target == "i9" else (
        "w6_stream_vs_w5_ht", "w5_ht_vs_w3_m3a", "w6_stream_vs_w3_m3a")
    grouped = defaultdict(dict)
    for r in panel.pairs.values():
        if r["group"] not in ids:
            continue
        a, b = Cell.decode(r["a"]), Cell.decode(r["b"])
        need((a.t, a.kib, a.boundary) == (b.t, b.kib, STREAM), "unmatched triangle")
        key = a.corpus, a.t, a.kib
        need(r["group"] not in grouped[key], "duplicate triangle side")
        grouped[key][r["group"]] = r
    for (name, t, kib), sides in sorted(grouped.items()):
        p, q, r = [sides[k] for k in ids]
        need(p["a"] == r["a"] and q["a"] == p["b"] and r["b"] == q["b"], "broken triangle")
        same(r["central"], q["central"]*p["central"], "nontransitive centers")
        entry = dict(corpus=name, threads=t, chunk_kib=kib)
        for arm, label in ((M3, "w3"), (HT, "w5"), (W6, "w6")):
            c = Cell(name, arm, t, kib, STREAM)
            need(panel.cells[c.key]["path"] == arm, "stream bypass in high-thread triangle")
            entry[label+"_ms"] = panel.cells[c.key]["central"]/1e6
        for pair, label in zip((p, q, r), ("w6_vs_w5", "w5_vs_w3", "w6_vs_w3"), strict=True):
            for field in ("low", "central", "high"):
                entry[label+"_"+field] = pair[field]
            entry[label+"_call"] = {A: "A", B: "B", ABSTAIN: "abstain"}[pair["verdict"]]
        yield entry


def verify_panel(panel):
    grid = physical() if panel.target == "i9" else experiment(panel.target)
    inputs = manifest()
    need(set(panel.cells) == {c.key for c in grid.cells}, "missing or foreign cells")
    need(set(panel.explanations) == {c.call.key for c in grid.cells}, "missing path")
    need(set(panel.pairs) == {q["id"] for q in grid.pairs}, "missing pair")
    for key, r in panel.cells.items():
        c = Cell.decode(key)
        verify_wall(c, r, panel.explanations[c.call.key], panel.scenarios, panel.cells, inputs[c.corpus])
    return dict(cells=len(panel.cells), paths=len(panel.explanations), scenarios=len(panel.scenarios["scenarios"]),
                executions=len(panel.explanations)*len(panel.scenarios["scenarios"]),
                central_tasks=sum(z["totals"]["tasks"] for z in panel.explanations.values()),
                triangles=len(list(triangle(panel))), **verify_pairs(panel, grid))


def expanded_dry_run(panel):
    """Replay the union of legacy, registration and diagnostic identities with synthetic API samples."""
    need(panel.target == "i9", "expected the i9 forecast")
    layouts = ("default", "jcc32")
    calls = sorted(panel.explanations)
    one_sided = [key for key in calls if any(b.key not in panel.cells for b in boundaries(Cell.decode(key)))]
    need(one_sided == [physical().aliases["v2"]["w5_cand_fresh_t10"]], "unexpected call-only forecast")
    result = dict(kind="synthetic", layouts=list(layouts), call_only=one_sided,
                  simulated_processes_per_fixture=len(calls)*len(layouts))
    for name in ("central_roundtrip", "equal_times"):
        sample = Measurements(panel, "synthetic_grid_"+name, layouts)
        central = name == "central_roundtrip"
        for j, layout in enumerate(layouts):
            for key in calls:
                c, wall, path = Cell.decode(key), panel.cells[key], panel.explanations[key]
                # Use the separate release price. The inclusive forecast gets no direct observation.
                api = path["wall_ns"] if central else wall["raw_bytes"]*(2.0+.25*j)
                drop = path["release_ns"] if central else wall["raw_bytes"]*.05*int(c.fresh)
                sample.process(c, layout, dict(api_ms=[api/MS], drop_ms=drop/MS), 0, 0)
        rows, pairs, aa, missing = sample.evaluate(list(panel.pairs), panel.cells)
        need(len(rows) == len(panel.cells)*2 and len(pairs) == len(panel.pairs)*2 and not aa and not missing,
             "incomplete expanded dry run")
        if central:
            need(all(r["covered"] and abs(r["wall_error_pct"]) < 1e-6 for r in rows), "wrong wall round trip")
            need(all(r["covered"] and abs(r["ratio_error_pct"]) < 1e-6 for r in pairs), "wrong ratio round trip")
        else:
            need(all(r["observed"] == 1 for r in pairs), "equal-time fixture produced a winner")
        need(all(r["hit"] == (central if r["called"] else None) for r in pairs), "incorrect decision readback")
        result[name] = dict(walls=len(rows), contrasts=len(pairs), missing=len(missing),
                            records_by_source=dict(Counter(p["source"] for p in pairs)),
                            directions=sum(p["called"] for p in pairs), abstained=sum(not p["called"] for p in pairs),
                            correct=sum(bool(p["hit"]) for p in pairs))
    return result


def wall_ledger(panel):
    scenarios = [case["name"] for case in panel.scenarios["scenarios"]]
    for label, p in sorted(panel.cells.items()):
        c = Cell.decode(label)
        q = panel.explanations[c.call.key]
        t = q["totals"]
        m = q["mechanism"]
        row = dict(key=label, path=q["path"], raw_bytes=p["raw_bytes"],
                   low_ns=p["low"], wall_ns=p["central"], high_ns=p["high"],
                   gbs=p["raw_bytes"]/p["central"], tasks=t["tasks"], worker_launches=t["spawned"],
                   busy_workers=t["busy_ns"]/q["wall_ns"], solo_hot_ns=t["solo_hot_ns"],
                   hot_dag_floor_ns=t["dag_hot_ns"], slot_floor_ns=t["slot_floor_ns"],
                   affinity_increment_ns=t["affinity_increment_ns"], precedence_increment_ns=t["precedence_increment_ns"],
                   phase_bound_ns=t["phase_bound_ns"], installed_4k=t["small_output_pages"],
                   installed_thp=t.get("huge_installed", 0), extra_thp=t.get("huge_collisions", 0.),
                   aux_4k=t["aux_pages"], read_bytes=t["read_bytes"], write_bytes=t["write_bytes"],
                   irregular_read_bytes=t["random_bytes"])
        for k in sorted(m):
            row["path_"+k+"_ns"] = m[k]
        row["path_output_release_ns"] = q["release_ns"] if c.drop else 0.
        for k, v in zip(scenarios, p["scenario_ns"], strict=True):
            if k.startswith("no_") or k in ("serialized_fills", "skip_discards"):
                row[k+"_change_ns"] = v-p["central"]
        yield row


def pair_ledger(panel):
    for key, p in panel.pairs.items():
        half = p["components"]
        main = max(half, key=half.get)
        yield dict(id=key, group=p["group"], A=p["a"], B=p["b"], low=p["low"], ratio_B_over_A=p["central"],
                   high=p["high"], verdict=p["verdict"], largest_uncertainty=main,
                   **{"log_width_"+k: half[k] for k in sorted(half)})


def service_ledger(root):
    book = read(root/"transfer.json")
    allowed = price_inputs()
    for label, row in sorted(book.items()):
        need(set(row["inputs"]) <= set(allowed), "transfer uses a noncalibration input")
        same(sum(row["vm"][k] for k in PARTS), 1., "VM hot price counted twice")
        basis = row.get("proxy", label if row["inputs"] else "neutral")
        for target in ("vm", "i9", "smt"):
            price = row[target]
            need(min(price.values()) >= 0., "negative hardware service")
            result = dict(service=label, projection=target, source=basis, inputs=",".join(row["inputs"]),
                          host_projected_cpi=row["host_cpi"], total_cycles=1000*sum(price[k] for k in PARTS))
            for k in PARTS:
                result[k+"_cycles"] = 1000*price[k]
            result.update(llc_lines=1000*price["lines"], uncovered_llc=1000*price["uncovered"],
                          irregular_dram_lines=1000*price["random"], dram_waves=1000*price["flights"],
                          extra_cycles_serial_fills=1000*price["serialized"])
            yield result


def verify_omissions(root):
    services = read(root/"services.json")
    center = read(root/"transfer.json")
    folds = read(root/"transfer_omissions.json")
    need(set(services["calibration"]) == set(price_inputs()) == set(services["leave_one_out"]),
         "service fits disagree with the block audit")
    need(set(folds) == {k for k, _ in JOBS}, "missing architectural omission")
    summary = {}
    for omitted, reduced in folds.items():
        need(reduced.keys() == center.keys(), "missing service after a file omission")
        neutral = []
        for stage, full in center.items():
            r = reduced[stage]
            need(set(r["inputs"]) == set(full["inputs"])-{omitted}, "trace leaked into a fold")
            if omitted not in full["inputs"]:
                need(r == full, "omission changed an unrelated service")
            if full["inputs"] and not r["inputs"]:
                need(r["missing_after_omission"] and r["i9"] == r["vm"], "missing fallback")
                neutral.append(stage)
            same(sum(r["vm"][k] for k in PARTS), 1., "invalid omitted service normalization")
        summary[omitted] = dict(removed_paths=sum(k == omitted for k, _ in JOBS),
                                lost_coverage=sorted(neutral))
    return summary


def hot_ledger(services):
    """Unit costs and the range of coefficients on complete-file omissions."""
    for label, prices in sorted(services["cycles"].items()):
        test = services["checks"][label]
        for unit, cycles in sorted(prices.items()):
            folds = [v[label].get(unit, 0.) for v in services["leave_one_out"].values()]
            yield dict(service=label, unit=unit, vm_cycles=cycles, leave_one_min=min(folds), leave_one_max=max(folds),
                       stage_rows=test["n"], stage_median_abs_pct=100*test["loco_median_abs"],
                       stage_p90_abs_pct=100*test["loco_p90_abs"], stage_weighted_abs_pct=100*test["loco_wape"])


def profile_ledger(trace, vm, i9):
    """Retain the measured counts, individual constraints and their actual exposed costs.

    The chain and issue bounds compete. Summing those raw bounds double-counts service.
    The sibling projection receives an additional sharing constraint after the width-two pass.
    """
    for row in trace["rows"]:
        for label, p in sorted(row["profiles"].items()):
            if not p["eligible"]:
                continue
            transfer = project(p, vm, i9)
            for name, model, code in (("vm", vm, "zen"), ("i9", i9, "skl"), ("smt", i9, "sibling")):
                raw, demand = microarchitecture(p, model, name == "smt")
                scale = transfer["host_cpi"]
                paid = {k: transfer[name][k]*scale for k in PARTS}
                sample, cache = p[code], p[name]
                n = sample["instructions"]
                path = dict(corpus=row["corpus"], route=row["route"], symbol=label, machine=name,
                            instructions=p["ir"], sampled_instructions=n,
                            raw_chain_cpi=sample["chain"]["cycles"]/n,
                            finite_window_cpi=sample["chain"]["interval"]/n,
                            resource_cpi=sample["resource_cycles"]/n, mca_cpi=sample["cycles"]/n,
                            raw_core_cpi=sum(raw[k] for k in ("issue", "backend", "dependency")))
                for i, k in enumerate(("l2", "l3", "dram"), 1):
                    path[k+"_irregular"] = cache["irregular"][i]
                    path[k+"_waves"] = cache["waves"][i]
                    need(0 <= cache["waves"][i] <= cache["irregular"][i], "impossible fill overlap")
                path.update({k+"_paid_cpi": v for k, v in paid.items()})
                path.update(total_paid_cpi=sum(paid.values()), serial_fill_extra_cpi=demand["serialized"],
                            cycles_per_vm_cycle=sum(paid.values())/scale)
                yield path


def trace_counts():
    trace = read(EVIDENCE/"calibration/trace.json")
    need(len(trace["rows"]) == len(JOBS) and
         {(r["corpus"], r["route"]) for r in trace["rows"]} == set(JOBS), "wrong path traces")
    counts = Counter()
    for r in trace["rows"]:
        counts["text_instructions"] += r["instructions"]
        for z in r["profiles"].values():
            if not z["eligible"]:
                continue
            counts["sampled_symbols"] += 1
            counts["eligible_windows"] += z["eligible"]
            counts["sampled_windows"] += min(z["eligible"], 8)
            for machine in ("zen", "skl", "sibling"):
                features = z[machine]
                chain = features["chain"]
                need(features["instructions"] == 2048*min(z["eligible"], 8), "lost dynamic instructions")
                same(sum(chain["cycles_by_window"]), chain["cycles"], "chain mismatch")
                same(sum(features["cycles_by_window"]), features["cycles"], "execution mismatch")
                for k in ("cycles", "steps", "addresses", "forwards", "failed_forwards"):
                    counts[machine+"_"+k] += chain[k]
    return dict(counts)


def audit(dest, root=DEFAULT):
    dest.mkdir(parents=True)
    info = {"calibration_traces": trace_counts(), "transfer_omissions": verify_omissions(root)}
    machines = read(root/"machines.json")
    profiles = list(profile_ledger(read(EVIDENCE/"calibration/trace.json"), machines["vm"], machines["i9"]))
    need(len(profiles) == 3*info["calibration_traces"]["sampled_symbols"], "incomplete CPU decomposition")
    columns(dest/"projected_cpi.tsv", profiles)
    columns(dest/"hot_units.tsv", hot_ledger(read(root/"services.json")))
    columns(dest/"service_per_1000_vm_cycles.tsv", service_ledger(root))
    for target in (*STUDIES, "i9"):
        p = Panel(target, root)
        info["seal"] = p.seal
        info[target] = verify_panel(p)
        if target == "i9":
            info["expanded_i9_synthetic"] = expanded_dry_run(p)
        columns(dest/(target+"_walls.tsv"), wall_ledger(p))
        columns(dest/(target+"_pairs.tsv"), pair_ledger(p))
        if info[target]["triangles"]:
            columns(dest/(target+"_triangles.tsv"), triangle(p))
        print(target, info[target]["executions"], "scenario runs verified", flush=True)
    write(dest/"audit.json", precision(info))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--root", type=Path, default=DEFAULT)
    audit(**vars(parser.parse_args()))

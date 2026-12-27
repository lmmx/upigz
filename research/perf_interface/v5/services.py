"""Estimate hot cycles from isolated, allowlisted stages. No decoder wall label is accepted."""
from __future__ import annotations

import argparse
import math
import statistics
from collections import defaultdict
from pathlib import Path

import numpy as np
from scipy.optimize import nnls

from .calibrate import LAYOUTS, pricing_data, read_machine
from .detail import annotate, load_tiers
from .inputs import EVIDENCE, MIB, guard, manifest, price_inputs, read, write
from .observe import need
from .search import samples as search_samples
from .sweep import costs as sweep_costs

CAL = EVIDENCE / "calibration"
W = 32768
# The W6 fresh token implementation is W3's. Pool both observations.
EQUIV = {"f6_p1": "m3_p1", "f6_replay": "m3_replay", "f6_win": "m3_win",
         "ht6_win": "ht5_win", "f5_win": "ht5_win", "lut5": "lut3",
         "ht6_replay": "ht5_replay", "f5_replay": "ht5_replay"}
CORE = ("m3_p1", "m0_p1", "m1_p1", "m1_p2", "f5_p1", "direct")
FAST = ("bce", "master", "direct_prealloc")
REPLAY = ("m3_replay", "ht5_replay", "ht6_replay", "f5_replay")
LOOKUPS = ("find3", "find5", "find6")


def branch_mix(yes, total):
    """Random-order two-bit predictor baseline, in misses. Also defined at 0/0."""
    no = total - yes
    return total*yes*no / max(1, yes*yes + no*no)


def symbol_features(t, blocks):
    lit = t["lit"] - t["stored"]
    matches = t["matches"]
    return {
        "invocation": 1,
        "blocks": blocks,
        "huffman_literal": lit,
        "stored": t["stored"],
        "match": t["matches"],
        "short_match": t["tiny"],
        "wide_match": t["long"],
        "copy_bytes": t["copy"],
        "overlap": t["overlap"],
        "distant": t["far"],
        "literal_runs": t["runs"],
        "run_state_changes": t["switches"],
        "literal_mix": branch_mix(lit, lit+matches),
        "gapped": branch_mix(t["runs"], matches),
        "short_mix": branch_mix(t["tiny"], matches),
        "run_mix": branch_mix(t["singles"], t["runs"]),
        "mid_match": t["longer16"],
        "lane_change": t["length16_changes"],
        "narrow_distance": t["dist_lt16"],
        "near_copy": t["scalar_bytes"],
        "overlapping_copy": t["overlap_bytes"],
    }


def work(label, o, idx):
    k = EQUIV.get(label, label)
    if k == "lut3":
        return {"table": 1}
    if k.startswith("header"):
        pieces = o["headers"]
        if idx >= 0:
            n, flags = pieces[idx]
        else:
            n = sum(v[0] for v in pieces[1:])
            flags = sum(v[1] for v in pieces[1:])
        return {"scanned": n, "invocation": int(n>0), "triggers": flags}
    if k == "crc":
        return {"raw_byte": o["raw"]}
    c = o["chunks"][idx]
    n, full = c["raw"], c["full"]
    if k == "combine":
        return {"bit_scan": n.bit_length(), "multiply": n.bit_count()}
    if k == "clone":
        return {"window": 1}
    if k == "refill":
        return {"invocation": 1, "raw_byte": n, "beyond_l2": max(0, n-MIB),
                "beyond_4m": max(0, n-4*MIB)}
    if k.endswith("_win"):
        size = min(W, n+c["hist"])
        return {"word": size, "marked": c["markers"],
                "bot": size * int(c["hist"] < W), "history_refs": full["cross"]}
    if k == "m0_resolve":
        bot = int(c["hist"] < W)
        return {"invocation": 1, "checked_byte": n*bot, "fast_byte": n*(1-bot),
                "marker_group": c["slow8"], "changes": c["changes8"]}
    if k in CORE:
        x = symbol_features(full, c["blocks"])
        # Extra match-tier terms largely duplicate the plain full-stream counts.
        for key in ("mid_match", "lane_change", "narrow_distance", "near_copy"):
            del x[key]
        x["coded_bytes"] = max(0, (c["end"]-c["start"])/8-full["stored"])
        if k == "m0_p1":
            x["initialized_byte"] = c["m0_init"]
        if k == "m1_p2":
            x["cross_chunk"] = full["cross"]
        return x
    if k in FAST:
        # File-level direct controls have only eleven distinct inputs. Keep a small basis.
        return {"block": c["blocks"], "stored": full["stored"], "lit": full["lit"]-full["stored"],
                "match": full["matches"], "run": full["runs"], "copy": full["copy"]}
    if k in REPLAY:
        t = c["full" if k == "m3_replay" else label.split("_")[0]]
        # Counts with identifiable prices across held-out calibration families.
        # W5 and W6 share the two-tier replay, including W5's no-extinction ablation.
        x = {"invocation": int(t["raw"]>0), "empty": int(t["raw"]==0),
             "raw_byte": t["raw"], "literal_byte": t["lit"], "cmd": t["cmds"],
             "wide_match": t["long"], "overlap": t["overlap"], "literal_run": t["runs"]}
        if k != "m3_replay":
            x["first_window"] = t["early"]
        return x
    if k in ("ht5_p1", "ht6_p1"):
        # Suffix decoding belongs to P1, after marker death, with a different copy loop.
        # Split work into the actual compact-token prefix and direct suffix.
        t = c[k[:3]]
        x = symbol_features(t, c["blocks"])
        x["coded_bytes"] = max(0, (c["end"]-c["start"])/8-full["stored"])
        for name, all_work in symbol_features(full, c["blocks"]).items():
            if name not in ("invocation", "blocks"):
                x["direct_" + name] = max(0, all_work-x[name])
        return x
    raise ValueError(f"unknown component {label}")


def dots(units, prices):
    return sum(float(q) * prices[k] for k, q in units.items())


def cycles(book, stage, o, i):
    if stage in LOOKUPS:
        return sum(x for _, x in search_cycles(book, stage, o["scans"][i]))
    return dots(work(stage, o, i), book[EQUIV.get(stage, stage)])


def search_cycles(book, stage, scan):
    for key, component, typ in (("dynamic", "dynamic3" if stage == "find3" else "dynamic5", 2),
                                ("probe", "stored" + stage[-1], 0)):
        hit = int(scan["btype"] == typ)
        if scan[key] or hit:
            x = {"scanned": scan[key]+hit, "invocation": 1, "hits": hit}
            yield component, dots(x, book[component])


def stage_data(cal: Path):
    tiers = load_tiers(cal / "copy_tiers.jsonl", guard(manifest()))
    aux = {}
    for r in pricing_data(cal / "aux.jsonl"):
        key = r["corpus"], r["route"], r["cb"]
        need(key not in aux, "duplicate supplement")
        aux[key] = r
    clock = read_machine(cal / "machine.tsv")["clock", 1, 1]
    ghz = statistics.median(y for x in clock for y in x)
    data = defaultdict(list)
    for r in pricing_data(cal / "service.jsonl"):
        o = r["observation"]
        annotate(o, tiers)
        k = o["corpus"], o["route"], o["cb"]
        if k in aux:
            meta = aux.pop(k)
            for c, features in zip(o["chunks"], meta["counts"], strict=True):
                c.update(features)
            for layout in LAYOUTS:
                for j, values in meta["ns"][layout].items():
                    r["ns"][layout].setdefault(j, {}).update(values)
        for i, stages in r["ns"]["default"].items():
            need(stages.keys() == r["ns"]["jcc32"][i].keys(), "unmatched layout")
            for label, times in stages.items():
                if label in LOOKUPS or label.startswith("header"):
                    continue  # A repeated short interval is not a rotating scan.
                d = statistics.median(times)
                j = statistics.median(r["ns"]["jcc32"][i][label])
                price = ghz * math.sqrt(d*j)
                x = work(label, o, int(i))
                need(min(x.values()) >= 0 and price > 0, "negative component")
                data[EQUIV.get(label, label)].append((o["corpus"], x, price, j/d))
    need(not aux, "extra supplements")
    headers = read(cal / "headers.json")
    need(set(headers) == set(guard(manifest())), "unexpected header inputs")
    for (label, rotate), rows in search_samples(cal / "search.jsonl", ghz).items():
        if rotate:
            # Preserve layout pairing and both interleaved rotation batches.
            pairs = defaultdict(list)
            for item, x, price, (width, layout) in rows:
                if label.startswith("header"):
                    h = headers[item][str(width)]
                    need(not x["hits"] and h["n"] == x["invocation"] and
                         0 <= x["scanned"]-h["scanned"] <= 10, "header scan diverged")
                    x = {"scanned": h["scanned"], "invocation": h["n"], "triggers": h["triggers"]}
                pairs[item, width, tuple(x.items())].append((layout, price))
            for (item, _, key), measurements in pairs.items():
                need(len(measurements) == 4, "incomplete search control")
                a, b = [statistics.median(t for d, t in measurements if d == layout) for layout in LAYOUTS]
                key_stage = label + "_repeated" if label.startswith("header") else label
                data[key_stage].append((item, dict(key), math.sqrt(a*b), b/a))
    for label, item, x, a, b in sweep_costs(cal / "sweep.jsonl"):
        data[label].append((item, x, ghz * math.sqrt(a*b), b/a))
    return data, ghz


def coefficients(rows):
    """Nonnegative unit costs, relative loss above a noise floor, Huber reweighting."""
    names = list(rows[0][1])
    x = np.array([[v[k] for k in names] for _, v, _, _ in rows], dtype=float)
    y = np.array([y for _, _, y, _ in rows])
    floor = max(1, np.percentile(y, 50))
    scale = 1 / np.maximum(y, floor)
    w = scale.copy()
    for _ in range(5):
        a = x*w[:, None]
        norm = np.linalg.norm(a, axis=0)
        norm[norm == 0] = 1
        # Unit-column ridge regularization prevents nearly collinear counts from
        # swapping the whole price on removal of a single training corpus.
        a = np.vstack([a/norm, math.sqrt(0.01)*np.eye(len(names))])
        b = np.r_[y*w, np.zeros(len(names))]
        beta = nnls(a, b, maxiter=500)[0] / norm
        err = abs((x @ beta - y)*scale)
        # Huber transition at 1.5 robust sigma, with a positive timer-noise floor.
        size = max(0.01, 1.5*1.4826*float(np.median(err)))
        w = scale * np.sqrt(size / np.maximum(err, size))
    return dict(zip(names, map(float, beta), strict=True))


def fit(cal: Path):
    samples, ghz = stage_data(cal)
    training = sorted(price_inputs())
    book, folds, checks = {}, {k: {} for k in training}, {}
    for stage, rows in sorted(samples.items()):
        need(all(item in training for item, *_ in rows), "unapproved label in service features")
        diagnostic = stage.endswith("_repeated")
        if not diagnostic:
            book[stage] = coefficients(rows)
        errors, masses, layout = [], [], []
        by_input = {}
        for name in training:
            seen = [row for row in rows if row[0] != name]
            hold = [row for row in rows if row[0] == name]
            price = coefficients(seen)
            if not diagnostic:
                folds[name][stage] = price
            if not hold:
                continue
            pred = [dots(x, price) for _, x, _, _ in hold]
            measured = [y for _, _, y, _ in hold]
            by_input[name] = sum(pred)/sum(measured)-1
            errors.extend(abs(y_hat/y-1) for y_hat, y in zip(pred, measured))
            masses.extend(measured)
            layout.extend(abs(x-1) for _, _, _, x in hold)
        checks[stage] = {
            "n": len(rows), "input_totals_signed": by_input,
            "loco_median_abs": float(np.median(errors)), "loco_p90_abs": float(np.percentile(errors, 90)),
            "loco_wape": float(np.average(errors, weights=masses)),
            "j_over_d_median_abs": float(np.median(layout)), "j_over_d_p90_abs": float(np.percentile(layout, 90))}
    return {"schema": "cfar-hot-service-1", "ghz": ghz, "calibration": training,
            "cycles": book, "leave_one_out": folds, "checks": checks}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--calibration", type=Path, default=CAL)
    args = parser.parse_args()
    out = fit(args.calibration)
    write(args.out, out)
    print(f"Host clock {out['ghz']:.3f} GHz")
    print("stage                n     median      p90     WAPE    J/D-median")
    for stage, r in out["checks"].items():
        print(f"{stage:18} {r['n']:4d}  {r['loco_median_abs']:8.2%} {r['loco_p90_abs']:8.2%} "
              f"{r['loco_wape']:8.2%} {r['j_over_d_median_abs']:8.2%}")

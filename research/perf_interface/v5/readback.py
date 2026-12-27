"""Verify the compact direct and qualification ledgers with the CP28 readers and bootstrap."""
from __future__ import annotations

import argparse
import csv
import math
import os
import tempfile
from pathlib import Path

from . import score, w6
from .baseline import check_primary
from .frozen import Panel, records, verify
from .inputs import EVIDENCE, read
from .observe import need
from .receipts import primary

TABLES = {
    "walls": (1238, ("study", "panel", "layout", "key")),
    "aa": (428, ("study", "panel", "layout", "key")),
    "pairs": (796, ("study", "id", "layout")),
    "exploratory": (84, ("method", "id", "layout")),
    "cp11": (252, ("id", "layout")),
    "earlier_walls": (384, ("study", "key")),
    "earlier_pairs": (232, ("study", "id")),
    "earlier_aa": (256, ("study", "key", "replica")),
    "cp11_missing": (46, ("id", "layout")),
}


def check_table(directory, name, rows):
    expected, fields = TABLES[name]

    def key(row):
        return tuple(str(row[k]) for k in fields)

    with (directory/(name+".tsv")).open(newline="") as f:
        data = list(csv.DictReader(f, delimiter="\t"))
    saved = {key(r): r for r in data}
    need(len(saved) == len(data) == expected, "wrong size or duplicate in "+name)
    for r in rows:
        ix = key(r)
        need(ix in saved, f"missing or duplicate {name} {ix}")
        old = saved.pop(ix)
        need(old.keys() == r.keys(), f"changed columns in {name}")
        for k, x in r.items():
            if isinstance(x, float):
                # Compact ledgers have ten significant digits. The primary
                # reader exports eleven. Never round a directional decision.
                same = math.isclose(float(old[k]), x, rel_tol=2e-9, abs_tol=1e-9)
            else:
                same = old[k] == str(x)
            need(same, f"{name} {ix} {k} {old[k]} differs from {x}")
    need(not saved, f"orphan rows in {name}")
    print(f"{name} {expected} rows verified", flush=True)


def origin(study, r):
    if study != "retained":
        return dict(study=study, panel="-", producer_verdict="-", producer_aa="-")
    return dict(study=study, panel=r["panel"], producer_verdict=r["producer_verdict"],
                producer_aa="PASS" if r["producer_aa_pass"] else r["producer_failure"])


def contrast(r):
    lo, hi = r["measured_ci95"]
    action = ("HIT" if r["hit"] else "MISS") if r["called"] else "SKIP"
    return dict(id=r["id"], layout=r["layout"], a=r["a"], b=r["b"],
                band_lo=r["low"], predicted=r["predicted"], band_hi=r["high"], verdict=r["verdict"],
                ci_lo=lo, observed=r["observed"], ci_hi=hi, measured_close=int(r["close"]),
                resolved=int(bool(r["resolved"])), forced_hit=int(r["forced_hit"]), decision=action)


def endpoints(source, studies):
    walls, pairs, controls = [], [], []
    seal = verify()
    for study in studies:
        d = source/study
        need(read(d/"provenance.json")["seal"] == seal, "foreign study "+study)
        for r in records(d/"walls.jsonl"):
            lo, hi = r["measured_ci95"]
            c = r["counters"]
            walls.append(dict(origin(study, r), layout=r["layout"], key=r["key"],
                              band_lo_ns=r["band_ns"][0], predicted_ns=r["predicted_ns"],
                              band_hi_ns=r["band_ns"][1], ci_lo_ns=lo, observed_ns=r["observed_ns"],
                              ci_hi_ns=hi, api_cpu_ns=c["cpu_ns"], minflt=c["minflt"],
                              release_ns=c.get("release_ns", 0), occupied_slots=r["predicted_busy"]))
        for r in records(d/"pairs.jsonl"):
            need(r["matched"], "unpaired observation in primary register")
            pairs.append(dict(origin(study, r), **contrast(r)))
        for r in records(d/"aa.jsonl"):
            lo, hi = r["measured_ci95"]
            controls.append(dict(origin(study, r), layout=r["layout"], key=r["key"],
                                 ci_lo=lo, observed=r["observed"], ci_hi=hi))
    return dict(walls=walls, pairs=pairs, aa=controls)


def tables(source):
    direct = endpoints(source, ("vm", "primary", "retained"))
    unpaired = []
    d = source/"retained"
    for method in ("w5_w3", "w5_w3_indirect", "quarter"):
        for r in records(d/(method+".jsonl")):
            need(not r["matched"] and r["panel_a"] != r["panel_b"], "cross-panel pair is not independent")
            unpaired.append(dict(contrast(r), method=method, panel_a=r["panel_a"], panel_b=r["panel_b"]))
    common = []
    for a, b in zip(records(d/"cp11_direct.jsonl"), records(d/"v5_direct.jsonl"), strict=True):
        need(all(a[k] == b[k] for k in ("id", "a", "b", "layout", "observed", "measured_ci95")),
             "different archived comparisons for v4 and v5")
        lo, hi = b["measured_ci95"]
        common.append(dict(id=b["id"], layout=b["layout"], receipt_id=b["matched_id"],
                           v4_low=a["low"], v4_ratio=a["predicted"], v4_high=a["high"], v4_verdict=a["verdict"],
                           v5_low=b["low"], v5_ratio=b["predicted"], v5_high=b["high"], v5_verdict=b["verdict"],
                           ci_lo=lo, observed=b["observed"], ci_hi=hi))
    return dict(direct, exploratory=unpaired, cp11=common,
                cp11_missing=list(records(d/"missing_direct.jsonl")))


def compare(source, ledgers=EVIDENCE/"readback"):
    check_primary(source/"primary", list(records(source/"primary/walls.jsonl")))
    for name, rows in tables(source).items():
        check_table(ledgers, name, rows)


def compare_qualification(source, ledgers=EVIDENCE/"readback"):
    """The overnight result has one layout, two A/A replicas and distinct sample units."""
    walls, pairs, controls = [], [], []
    seal = verify()
    for study in ("secondary", "qualification_chunks"):
        d = source/study
        p = read(d/"provenance.json")
        need(p["seal"] == seal and p["sha256"] ==
             "4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907",
             "foreign qualification archive")
        for r in records(d/"walls.jsonl"):
            lo, hi = r["measured_ci95"]
            c = r["counters"]
            need(r["layout"] == "native", "unexpected qualification layout")
            walls.append(dict(study=study, key=r["key"], clusters=r["clusters"], units=r["calls"],
                              band_lo_ns=r["band_ns"][0], predicted_ns=r["predicted_ns"],
                              band_hi_ns=r["band_ns"][1], ci_lo_ns=lo, observed_ns=r["observed_ns"],
                              ci_hi_ns=hi, modeled_faults=r["predicted_faults"], minflt=c["minflt"],
                              sys_ms=c["sys_ms"], release_ns=c.get("release_ns", 0),
                              anon_huge_kib=c["anon_huge_kib"]))
        for r in records(d/"pairs.jsonl"):
            need(r["matched"] and r["layout"] == "native", "wrong qualification comparison")
            pairs.append(dict(study=study, **contrast(r)))
        for r in records(d/"aa.jsonl"):
            lo, hi = r["measured_ci95"]
            controls.append(dict(study=study, key=r["key"], replica=r["replica"],
                                 ci_lo=lo, observed=r["observed"], ci_hi=hi))
    check_table(ledgers, "earlier_walls", walls)
    check_table(ledgers, "earlier_pairs", pairs)
    check_table(ledgers, "earlier_aa", controls)


def scorecard(source, baseline):
    """Keep the headline results, including missing coverage, without pooling panels."""
    def select(report):
        fields = ("wall", "rank", "measured_close", "forecast_close", "aa", "alignment")
        return {k: report[k] for k in fields if k in report}

    def study_card(d, summary):
        card = select(summary)
        actions = read(d/"decisions.json")
        card["layout_changes"] = actions["layout"]
        card["decision_cost_pct"] = actions["all"]["calls"]
        card["order"] = {k: actions[k]["order"] for k in ("all", "measured_close", "forecast_close")}
        if "stream_winners" in actions:
            card["stream_winners"] = actions["stream_winners"]
        return card

    seal = verify()
    cp11 = read(baseline/"summary.json")
    result = {"seal": seal, "cp11_primary": select(cp11), "cp11_forecast_sha256": cp11["forecast_sha256"]}
    for name in ("primary", "secondary", "qualification_chunks", "retained", "vm", "matched_w3", "matched_waves"):
        directory = source/name
        source_info = read(directory/"provenance.json")
        need(source_info["seal"] == seal, "foreign score in "+name)
        if name in ("vm", "matched_w3", "matched_waves"):
            need(source_info["original_build"], "different VM build in "+name)
        summary = read(directory/"summary.json")
        result[name] = study_card(directory, summary)
        if name == "retained":
            result["retained_producer_valid"] = select(summary["producer_valid_routes"])
    return result


def replay(dest):
    dest.mkdir(parents=True)
    score.local(dest/"vm", EVIDENCE/"validation")
    panel = Panel("i9")
    score.historical(dest/"primary", primary(panel), "primary")
    w6.score(panel, dest/"primary", dest/"retained")
    compare(dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--keep", type=Path, help="also save the detailed output in this new directory")
    choice.add_argument("--from-scores", type=Path, help="compare an existing detailed output directory")
    args = parser.parse_args()
    os.environ["GIT_NO_LAZY_FETCH"] = "1"
    if args.keep:
        replay(args.keep)
    elif args.from_scores:
        compare(args.from_scores)
    else:
        with tempfile.TemporaryDirectory() as temp:
            replay(Path(temp)/"scores")

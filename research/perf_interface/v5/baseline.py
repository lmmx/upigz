"""Compare CP11 and v5 on exactly the same W3 samples. No historical readout enters forecasting."""
from __future__ import annotations

import argparse
import csv
from pathlib import Path

from i9_calibration.grid import FROZEN
from .design import M0, M3, Cell
from .forecast import lines, precision
from .frozen import DEFAULT, Panel, records
from .inputs import ROOT, read, sha, write
from .metrics import TIE, close, groups, midpoint, panel_report, sign
from .observe import need
from .receipts import ARMS, CHUNKS, LAYOUTS
from .residuals import index
from .uncertainty import ABSTAIN, direction


def check_primary(directory, rows):
    """Match all medians, including held-aside A/A replicas, to CP11's rounded readback."""
    measured = index(rows)
    matches = {(r["key"], r["layout"]): r for r in records(directory/"aa.jsonl")}
    seen = set()
    differences = []
    archive = ROOT/"evidence/w3_i9_physical_269128ff_readout.tsv"
    for row in csv.DictReader(archive.read_text().splitlines(), delimiter="\t"):
        role, layout = row["arm"].split("-")
        c = Cell(row["corpus"], M0 if role == "ctrl" else M3, int(row["threads"]),
                 int(row["chunk_kib"]), row["boundary"])
        key = c.key, LAYOUTS[layout]
        item = measured[key]
        ns = item["observed_ns"]*(matches[key]["observed"] if role == "same" else 1.)
        need((key, role) not in seen and item["processes"] == int(row["n_procs"])
             and item["calls"] == int(row["n_calls"]), "old readback replication disagrees")
        seen.add((key, role))
        differences.append(abs(ns/1e6-float(row["obs_p50_ms"])))
    need(len(seen) == 480 and max(differences) <= .0000501, "old primary medians disagree")
    return dict(matched=len(seen), max_difference_ms=max(differences), sha256=sha(archive.read_bytes()))


def check_secondary(directory):
    measured = index(list(records(directory/"walls.jsonl")))
    seen = set()
    differences = []
    archive = ROOT/"evidence/w3_i9_oos_readout.tsv"
    for row in csv.DictReader(archive.read_text().splitlines(), delimiter="\t"):
        c = Cell(row["corpus"], ARMS[row["arm"]][0], int(row["threads"]),
                 CHUNKS[row["corpus"]], row["boundary"])
        item = measured[c.key, "native"]
        need(c.key not in seen and item["calls"] == int(row["n"]), "wrong epoch count")
        seen.add(c.key)
        differences.append(abs(item["observed_ns"]/1e6-float(row["obs_med_ms"])))
    need(len(seen) == 128 and max(differences) <= .0005001, "old secondary medians disagree")
    return dict(matched=len(seen), max_difference_ms=max(differences), sha256=sha(archive.read_bytes()))


def rescore(primary, pairs):
    old = read(FROZEN["v4"])
    aliases = read(DEFAULT/"i9/legacy_labels.json")["v4"]
    lookup = {aliases[r["cell"]]: r for r in old["cells"]}
    need(len(lookup) == len(aliases), "ambiguous historical wall label")
    results = []
    for r in primary:
        q = lookup[r["key"]]
        y, x = r["observed_ns"], q["raw_bytes"]/q["gbs_central"]
        out = {k: r[k] for k in ("key", "arm", "corpus", "boundary", "t", "layout", "observed_ns")}
        results.append(dict(out, predicted_ns=x, wall_error_pct=100*(x/y-1), speed_error_pct=100*(y/x-1),
                            covered=q["gbs_low"] <= q["raw_bytes"]/y <= q["gbs_high"],
                            limiting_stage="unavailable"))
    decisions = {"v4/"+p["id"]: p for p in old["contrasts"]}
    calls = []
    for r in pairs:
        q = decisions[r["id"]]
        need((aliases[q["cell_a"]], aliases[q["cell_b"]]) == (r["a"], r["b"]), "wrong old contrast")
        y, x = r["observed"], q["ratio_central"]
        lo, hi, v = q["ratio_low"], q["ratio_high"], q["verdict"]
        called = v != ABSTAIN
        need(v == direction(lo, hi), "wrong old call")
        calls.append(dict(r, predicted=x, predicted_close=close(x), low=lo, high=hi, covered=lo <= y <= hi,
                          direction=sign(x), ratio_error_pct=100*(x/y-1), delta_error_pp=100*(x-y),
                          forced_hit=sign(x) == sign(y) and sign(x) != TIE, called=called, verdict=v,
                          hit=(v == sign(y)) if called else None))
    return results, calls


def paired_change(before, after):
    delta = [abs(v["wall_error_pct"])-abs(u["wall_error_pct"]) for u, v in zip(before, after, strict=True)]
    return dict(n=len(delta), improved=sum(x < 0. for x in delta), worsened=sum(x > 0. for x in delta),
                median_paired_change_pp=midpoint(delta))


def compare(scores, dest):
    panel = Panel("i9")
    d = scores/"primary"
    need(read(d/"provenance.json")["seal"] == panel.seal, "wrong v5 release")
    primary = list(records(d/"walls.jsonl"))
    pairs = list(records(d/"pairs.jsonl"))
    old, old_pairs = rescore(primary, pairs)
    need(len(old) == 320 and len(old_pairs) == 160, "wrong W3 comparison")
    result = panel_report(old, old_pairs, "269128ff", 138)
    result["publication_checks"] = dict(primary=check_primary(d, primary), secondary=check_secondary(scores/"secondary"))
    result["changes"] = {"all": paired_change(old, primary)}
    for key in ("arm", "layout", "corpus", "boundary", "t"):
        a, b = groups(old, key), groups(primary, key)
        result["changes"][key] = {k: paired_change(v, b[k]) for k, v in a.items()}
    result["forecast_sha256"] = sha(FROZEN["v4"].read_bytes())
    dest.mkdir(parents=True)
    write(dest/"summary.json", precision(result))
    lines(dest/"walls.jsonl", old)
    lines(dest/"pairs.jsonl", old_pairs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scores", type=Path)
    parser.add_argument("dest", type=Path)
    compare(**vars(parser.parse_args()))

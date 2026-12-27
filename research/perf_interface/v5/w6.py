"""Read the registered W6 receipt after CP28. Keep every opponent and panel distinct."""
from __future__ import annotations

import argparse
import io
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

from .baseline import rescore
from .decision import decision_report, risk
from .design import CALL, DROP, HT, M3, STREAM, W6, Cell
from .evaluate import Measurements, aa_summary, diagnostic_slices, family
from .forecast import lines, precision
from .frozen import Panel, records
from .inputs import PIN, ROOT, read, sha, write
from .metrics import Series, groups, pair_row, panel_report, rank_summary, wall_summary
from .observe import need
from .receipts import LAYOUTS, RETAINED, archive, reader
from .residuals import by_work, counterfactuals, floors, mechanisms, slices, summarize_floors
from .uncertainty import A, B

# No measurement driver is imported. W5 adds route and control to W3's
# panel name. W6 uses this same convention and the original score.cell.
CHECK = """
import json, math, sys
sys.path.insert(0, ".")
import score
plain = score.panels.name
score.panels.name = lambda p: p["route"]+"-"+plain(p)+"-vs-"+p["ctrl"].replace(":", "_")
with open("plan.json") as f: plan = json.load(f)
with open("report.json") as f: report = json.load(f)
s = score.lines("samples.jsonl")
grid = score.grid(plan, s, score.lines("batches.jsonl"))
reason = score.unchecked(plan, score.lines("exactness.jsonl"))
if reason: raise ValueError(reason)
problems, _ = score.outside(s)
if problems: raise ValueError(problems)
def same(x, y):
    if isinstance(x, dict):
        return x.keys() == y.keys() and all(same(x[k], y[k]) for k in x)
    if isinstance(x, (list, tuple)):
        return len(x) == len(y) and all(same(a, b) for a, b in zip(x, y))
    if isinstance(x, float):
        return math.isclose(x, y, rel_tol=1e-10, abs_tol=1e-12)
    return x == y
todo = [(p, m) for p in plan["panels"] for m in (("api", "drop_inc") if p["mode"] == "oneshot" else ("api",))]
for (p, m), published in zip(todo, report["cells"], strict=True):
    cell = score.cell(plan, p, grid[score.panels.name(p)], m, len(score.panels.LAYOUTS)*len(todo))
    for key in ("aa_pass", "aa", "ab", "aa_by_batch", "ab_by_batch", "metric", "mean_ratio", "gb_s"):
        if not same(cell[key], published[key]): raise ValueError((p, m, key))
"""


def name(p):
    how = p["how"].replace("/", "+")
    return f"{p['route']}-{p['mode']}-{how}-{p['corpus']}-{p['threads']}-vs-{p['ctrl'].replace(':', '_')}"


def verify_archive(get, files):
    checks = {}
    for line in get("SHA256SUMS").decode().splitlines():
        digest, path = line.split()
        path = path.removeprefix("./")
        need(path not in checks and sha(get(path)) == digest, "wrong W6 file digest")
        checks[path] = digest
    need(checks.keys() == files-{"SHA256SUMS"} and "complete.txt" in checks, "incomplete W6 archive")
    plan = json.loads(get("plan.json"))
    need(plan == read(ROOT/"v5/registration_w6.json") and len(plan["panels"]) == 81, "different registration")
    report = json.loads(get("report.json"))
    need(report["outcome"] == get("outcome.txt").decode().strip(), "producer outcomes disagree")
    reader(get, CHECK, ("report.json",))
    return plan, report, checks


def observe(panel, i, p, sample, data):
    kind, suffix = sample["arm"].split("-")
    need(suffix in LAYOUTS and kind in ("cand", "same", "ctrl") and sample["panel"] == name(p)
         and sample["threads"] == p["threads"] and sample["termination"] == "success", "wrong W6 arm")
    track = STREAM if p["mode"] == "stream" else CALL
    cell = Cell.panel(p, "ctrl" if kind == "ctrl" else "cand", track)
    need(cell.key in panel.cells, "unforecast W6 endpoint")
    for key in ("cpu_ms", "minflt", "nivcsw"):
        need(len(sample[key]) == len(sample["api_ms"]), f"wrong counter count in panel {i}")
    data.process(cell, LAYOUTS[suffix], sample, sample["batch"], sample["round"], kind == "same",
                 mhz=sample["mhz"] or None, rss_kb=[sample["rss_kb"]])


def check_route(panel, p, record):
    """Recheck W6's path and record every semantic mismatch, regardless of timing."""
    from .score import census
    kind, layout = record["arm"].split("-")
    c = Cell.panel(p, "ctrl" if kind == "ctrl" else "cand", STREAM if p["mode"] == "stream" else CALL)
    if kind == "ctrl":
        need(record["path"] == c.decoder, "incorrect W6 control route")
    else:
        need(record["path"] == "HighThread" and record["chunks_kept"] >= 2 and
             (not c.stream or record["direct_c0"] == 1), "incorrect W6 path")
    return census(panel, {(c.key, LAYOUTS[layout]): record})["differences"]


def load(panel):
    with archive(RETAINED) as (get, files, provenance):
        plan, published, checks = verify_archive(get, files)
        panels = plan["panels"]
        lookup = {name(p): i for i, p in enumerate(panels)}
        need(len(lookup) == len(panels), "ambiguous W6 panel name")
        data = [Measurements(panel, f"{RETAINED[:8]}/{i:03}", tuple(LAYOUTS.values())) for i in range(len(panels))]
        exact = [json.loads(line) for line in io.BytesIO(get("exactness.jsonl"))]
        diffs = []
        for r in exact:
            i = lookup[r["panel"]]
            diffs.extend(dict(d, panel=i, arm=r["arm"]) for d in check_route(panel, panels[i], r))
        counts = Counter()
        for line in io.BytesIO(get("samples.jsonl")):
            s = json.loads(line)
            i = lookup[s["panel"]]
            observe(panel, i, panels[i], s, data[i])
            counts.update(processes=1, api_calls=len(s["api_ms"]), aa_processes=int(s["arm"].startswith("same-")))
        batches = sum(p["batches"] for p in panels)
        need(batches == 495 and len(exact) == 486 and counts["processes"] == 71280 == counts["aa_processes"]*3,
             "unexpected W6 replication")
        provenance.update(counts, seal=panel.seal, panels=len(panels), batches=batches, exact=len(exact),
                          checksums=checks, verifier=PIN, original_outcome=published["outcome"],
                          original_decisions=published["decisions"], registration_rows_crosschecked=len(published["cells"]),
                          cluster="registered batch within one opponent panel")
        return panels, published, data, provenance, diffs


def read_panels(panel, panels, published, data):
    """One candidate/control pair plus the same-arm control per panel, boundary and layout."""
    walls, pairs, aa = [], [], []
    audit = iter(published["cells"])
    for i, (p, observations) in enumerate(zip(panels, data, strict=True)):
        keys, cand, ids, details = set(), set(), [], {}
        for boundary in ([STREAM] if p["mode"] == "stream" else [CALL, DROP]):
            key = f"registration_w6/{i:03}/{boundary}"
            a, b = [Cell.panel(p, k, boundary) for k in ("cand", "ctrl")]
            q = panel.pairs[key]
            need((a.key, b.key) == (q["a"], q["b"]), "W6 contrast endpoints changed")
            ids.append(key)
            cand.add(a.key)
            keys.update((a.key, b.key))
            ref = next(audit)
            need(all(ref[k] == p[k] for k in ("mode", "route", "corpus", "threads", "how", "cand", "ctrl"))
                 and ref["metric"] == ("drop_inc" if a.drop else "api"), "wrong producer row")
            verdict = published["decisions"][p["route"]+" "+p["mode"]]["verdict"]
            details[boundary] = dict(panel=i, route=p["route"], how=p["how"], producer_verdict=verdict,
                                     producer_aa_pass=ref["aa_pass"], producer_failure=ref.get("why", {}).get("kind"))
        rw, rp, ra, missing = observations.evaluate(ids, keys, cand)
        need(not missing and len(rw) == 2*len(rp) == 4*len(ids) and len(ra) == len(rp), "missing W6 observation")
        need(all(r["clusters"] == p["batches"] and r["processes"] == p["batches"]*24 for r in rw),
             "wrong number of W6 batches")
        for r in rw+rp:
            r.update(details[r["boundary"]])
        for r in rw:
            r["role"] = "cand" if r["key"] in cand else "ctrl"
        for r in rp:
            r["family"] = p["route"]
        for r in ra:
            r.update(details[Cell.decode(r["key"]).boundary])
        walls.extend(rw)
        pairs.extend(rp)
        aa.extend(ra)
    need(next(audit, None) is None and len(pairs) == 232, "extra W6 registration rows")
    return walls, pairs, aa


def unique(rows, protocol=True):
    """One wall target per layout and key. Retain distinct warmup protocols by default."""
    bins = defaultdict(list)
    for r in rows:
        bins[r["key"], r["layout"], r["how"] if protocol else None].append(r)
    for (_, _, how), bucket in sorted(bins.items()):
        first = bucket[0]
        fields = ("key", "layout", "corpus", "arm", "boundary", "path", "t", "kib", "limiting_stage",
                  "limiting_charge", "role", "predicted_ns", "band_ns")
        fixed = {k: first[k] for k in fields}
        need(all(all(b[k] == v for k, v in fixed.items()) for b in bucket), "pooled unlike settings")
        x = first["predicted_ns"]
        y = median([r["observed_ns"] for r in bucket])
        lo, hi = first["band_ns"]
        yield dict(fixed, panels=sorted(r["panel"] for r in bucket), how=how, observed_ns=y,
                   wall_error_pct=100*(x/y-1), speed_error_pct=100*(y/x-1), covered=lo <= y <= hi)


def ratio_set(pairs, label, missing=0):
    info = panel_report([], pairs, label, missing)
    return {k: v for k, v in info.items() if not k.startswith("wall")}


def digest(rows, pairs, aa, out):
    distinct = list(unique(rows))
    combined = list(unique(rows, False))
    need((len(rows), len(distinct), len(combined)) == (464, 374, 372), "unexpected W6 repetition")
    label = RETAINED[:8]
    report = panel_report(distinct, pairs, label)
    report["all_positions"] = wall_summary(rows, label+"/positions")
    report["ignoring_protocol"] = wall_summary(combined, label+"/protocol")
    report["aa"] = aa_summary(aa)
    report["by_route"] = {}
    for route, subset in groups(pairs, "route").items():
        bucket = [r for r in rows if r["route"] == route]
        key = label+"/"+route
        report["by_route"][route] = dict(
            wall=wall_summary(list(unique(bucket)), key), rank=rank_summary(subset, label=key),
            aa=aa_summary([r for r in aa if r["route"] == route]),
            measured_close=rank_summary([r for r in subset if r["close"]], label=key+"/close"),
            forecast_close=rank_summary([r for r in subset if r["predicted_close"]], label=key+"/near"),
            original_failures=sorted({r["id"] for r in subset if not r["producer_aa_pass"]}))
    # Never drop a failed route from the main result. Also show what the producer accepted.
    qualified = [r for r in rows if r["producer_verdict"] != "INVALID"]
    good = [r for r in pairs if r["producer_verdict"] != "INVALID"]
    report["producer_valid_routes"] = panel_report(list(unique(qualified)), good, label+"/qualified")
    for field in ("role", "corpus", "boundary", "t", "layout", "arm"):
        report["wall_by_"+field] = {k: wall_summary(v) for k, v in groups(distinct, field).items()}
    lines(out/"unique_walls.jsonl", distinct)
    lines(out/"walls.jsonl", rows)
    lines(out/"pairs.jsonl", pairs)
    lines(out/"aa.jsonl", aa)
    write(out/"summary.json", precision(report))
    decisions, _ = decision_report(rows, pairs, label)
    write(out/"decisions.json", precision(decisions))
    return report


def direct_cp11(panel, primary, pairs, out):
    """The 149 original comparisons in both layouts. Match endpoints exactly without reversing."""
    old = {p["id"]: p for p in panel.pairs.values() if p["source"] == "v4"}
    historical = list(records(primary/"pairs.jsonl"))
    need(read(primary/"provenance.json")["seal"] == panel.seal and len(historical) == 160, "foreign W3 result")
    known = {(p["a"], p["b"], p["layout"]): p for p in historical+pairs}
    need(len(known) == len(historical)+len(pairs), "ambiguous W3 or W6 comparison")
    found, missing = [], []
    for key, q in old.items():
        for layout in LAYOUTS.values():
            match = known.get((q["a"], q["b"], layout))
            if match is None:
                missing.append(dict(id=key, layout=layout, a=q["a"], b=q["b"], group=q["group"]))
                continue
            need(q["verdict"] == match["verdict"] and q["central"] == match["predicted"]
                 and q["low"] == match["low"] and q["high"] == match["high"], "overlap forecasts differ")
            source = "primary" if match["source"] == "v4" else "retained"
            found.append(dict(match, id=key, group=q["group"], source="v4", family=family(q["group"]),
                              receipt=source, matched_id=match["id"]))
    need(Counter(r["receipt"] for r in found) == {"primary": 160, "retained": 92}
         and len(missing) == 46, "wrong CP11 matched coverage")
    _, prior = rescore([], found)
    stacks = {}
    for version, matched in (("cp11", prior), ("v5", found)):
        stats = ratio_set(matched, "matched/"+version, len(missing))
        for name, group in groups(matched, "receipt").items():
            stats[name] = ratio_set(group, "matched/"+version+"/"+name)
            stats[name]["risk"] = risk(group, "risk/"+version+"/"+name)
        stats["missing_by_group"] = dict(Counter(r["group"] for r in missing))
        stacks[version] = stats
        lines(out/(version+"_direct.jsonl"), matched)
    lines(out/"missing_direct.jsonl", missing)
    write(out/"matched_cp11.json", precision(stacks))


def independent(panel, panels, data, pairs):
    """W5/W3 and chunk controls collected in different batches. Never add to direct coverage."""
    stream = {(p["a"], p["b"], p["layout"]): p for p in pairs if p["route"] == "stream"}
    plans = {q["id"]: q for q in panel.pairs.values() if q["source"] in ("v4", "triangle")}
    draws = {}

    def observation(row, side):
        i, k, d = row["panel"], row[side], row["layout"]
        observed = data[i]
        s = observed.data[d, k, False]
        if (i, k, d) not in draws:
            # Same seed as the direct comparison on this panel, independent across panels.
            draws[i, k, d] = s.draws(f"{observed.name}/{row['corpus']}/{STREAM}")
        return s, draws[i, k, d]

    def unpaired(q, first, second, role_b):
        i, j = first["panel"], second["panel"]
        d = first["layout"]
        need((first["b"], second[role_b]) == (q["a"], q["b"]) and first["layout"] == second["layout"]
             and i != j and panels[i]["how"] == panels[j]["how"], "unmatched stream protocols")
        a, da = observation(first, "b")
        b, db = observation(second, role_b)
        r = pair_row(q, d, a, b, (da, db), False)
        return dict(r, panel_a=i, panel_b=j, family="unpaired")

    def anchor(row):
        a, da = observation(row, "a")
        b, db = observation(row, "b")
        s = Series()
        s.add(0, 0, [b.summary()["ns"]/a.summary()["ns"]])
        need(math.isclose(s.summary()["ns"], row["observed"]), "wrong W6 anchor")
        return s, db/da

    control, indirect, quarter, double = [], [], [], []
    unavailable = []
    for q in plans.values():
        if q["group"] not in ("w5_vs_w3", "quarter_chunk_w3_vs_w3", "quarter_chunk_w3_vs_w6"):
            continue
        a, b = Cell.decode(q["a"]), Cell.decode(q["b"])
        def key(cell, arm):
            return Cell(cell.corpus, arm, cell.t, cell.kib, STREAM).key
        for layout in LAYOUTS.values():
            pa = stream.get((key(a, W6), a.key, layout))
            pb = stream.get((key(b, W6), key(b, M3), layout))
            if pa is None or pb is None:
                unavailable.append(dict(id=q["id"], layout=layout))
                continue
            if q["group"] != "w5_vs_w3":
                quarter.append(unpaired(q, pa, pb, "a" if b.decoder == W6 else "b"))
                continue
            need(a.decoder == HT and b.decoder == M3 and pa["a"] == pb["a"], "wrong W6 anchor")
            direct = unpaired(q, pa, pb, "b")
            control.append(direct)
            # B/A = (W3/W6 in panel B) / (W5/W6 in panel A).
            x, dx = anchor(pa)
            y, dy = anchor(pb)
            bridge = pair_row(q, layout, x, y, (dx, dy), False)
            indirect.append(dict(bridge, panel_a=pa["panel"], panel_b=pb["panel"], family="shared_reference",
                                 sign_change=bridge["observed_direction"] != direct["observed_direction"],
                                 control_ratio=direct["observed"], reference_drift=bridge["observed"]/direct["observed"]))
            double.append(dict(corpus=a.corpus, threads=a.t, kib=a.kib, layout=layout,
                               panel_65=pa["panel"], panel_63=pb["panel"],
                               predict_both=pa["verdict"] == pb["verdict"] == A,
                               predict_loss=B in (pa["verdict"], pb["verdict"]),
                               central_both=pa["direction"] == pb["direction"] == A,
                               measured_both=pa["observed_direction"] == pb["observed_direction"] == A,
                               resolved_both=pa["resolved"] == pb["resolved"] == A,
                               resolved_loss=B in (pa["resolved"], pb["resolved"])))
    need(len(control) == len(indirect) == len(double) == 30 and len(quarter) == 24 and len(unavailable) == 6,
         "wrong independent controls")
    return control, indirect, quarter, double, unavailable


def supplementary(panel, panels, data, pairs, out):
    control, indirect, quarter, double, unavailable = independent(panel, panels, data, pairs)
    info = {}
    for name, group in (("w5_w3", control), ("w5_w3_indirect", indirect), ("quarter", quarter)):
        lines(out/(name+".jsonl"), group)
        info[name] = ratio_set(group, name, 0 if name == "quarter" else len(unavailable))
        info[name]["risk"] = risk(group, "w6/"+name)
    info["opposite_signs"] = sum(r["sign_change"] for r in indirect)
    info["median_reference_drift_pct"] = median(100*abs(r["reference_drift"]-1) for r in indirect)
    info["stream_sets"] = {"n": len(double)}
    for key in ("predict_both", "predict_loss", "central_both", "measured_both", "resolved_both", "resolved_loss"):
        info["stream_sets"][key] = sum(r[key] for r in double)
    for choice in ("predict_both", "central_both"):
        info["stream_sets"][choice+"_correct"] = sum(r[choice] and r["measured_both"] for r in double)
    info["stream_sets"]["loss_correct"] = sum(r["predict_loss"] and not r["measured_both"] for r in double)
    lines(out/"both_controls.jsonl", double)
    lines(out/"missing_unpaired.jsonl", unavailable)
    write(out/"exploratory.json", precision(info))


def diagnose(panel, rows, pairs, out):
    # Forecast-only counterfactuals are identical across repeated configurations.
    policy = {}
    for row in rows:
        other = policy.setdefault((row["key"], row["layout"]), row)
        need(row["alternatives_ns"] == other["alternatives_ns"], "opponent-dependent price")
    work = list(by_work(rows))
    summary = dict(all=counterfactuals(pairs, policy), critical=mechanisms(panel, rows),
                   occupancy=slices(work, ["occupied_time_error_pct", "concurrency_error_pct", "wall_error_pct"]),
                   bounds=summarize_floors(list(floors(panel, rows))))
    for axis in ("group", "route"):
        summary[axis] = {k: counterfactuals(v, policy) for k, v in groups(pairs, axis).items()}
    write(out/"residuals.json", precision(summary))
    write(out/"diagnostics.json", precision(diagnostic_slices(rows)))


def score(panel, primary, out):
    panels, published, data, provenance, diffs = load(panel)
    rows, pairs, aa = read_panels(panel, panels, published, data)
    out.mkdir(parents=True)
    write(out/"provenance.json", provenance)
    write(out/"census.json", dict(checks=provenance["exact"], differences=diffs))
    report = digest(rows, pairs, aa, out)
    direct_cp11(panel, primary, pairs, out)
    supplementary(panel, panels, data, pairs, out)
    diagnose(panel, rows, pairs, out)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("primary", type=Path)
    parser.add_argument("out", type=Path)
    a = parser.parse_args()
    result = score(Panel("i9"), a.primary, a.out)
    print("W6", result["wall"]["median_wall_pct"], "median %", result["rank"]["correct"],
          "correct of", result["rank"]["called"], "calls,", result["rank"]["abstain"], "abstentions")

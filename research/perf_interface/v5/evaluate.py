"""Join immutable forecasts to observations. Keep machines, layouts and A/A replicas distinct."""
from __future__ import annotations

from collections import Counter, defaultdict
from pathlib import Path

from .design import CALL, DROP, HUGE, HUGE_DROP, STREAM, Cell, physical
from .decision import decision_report
from .forecast import lines, precision
from .inputs import write
from .metrics import (Series, groups, midpoint, pair_row, paired, panel_report, quantile,
                      rank_summary, row, wall_summary)
from .observe import need
from .uncertainty import FLOOR

MS = 1_000_000
TRIANGLE = {"w6_stream_vs_w5_ht", "w5_ht_vs_w3_m3a", "w6_stream_vs_w3_m3a"}
FRESH = {"w6_fresh_vs_w3", "w6_fresh_vs_w5_ablation"}
QUARTER = {"quarter_chunk_w3_vs_w3", "quarter_chunk_w3_vs_w6", "quarter_chunk_w6_vs_w6"}


def family(group):
    if group in TRIANGLE:
        return "stream_triangle"
    if group in FRESH:
        return "fresh_high"
    if group in QUARTER or group.startswith("quarter_vs_default_"):
        return "chunk_size"
    if group == "w6_fresh_dynamic_guard":
        return "fresh_high"
    return {"w3_m3a_vs_m0": "broad_anchor", "small_input_bypass_vs_w3": "bypass", "w5_bypass_vs_w3": "bypass",
            "m3a_vs_m1": "secondary_control"}.get(group, "low_thread")


def boundaries(c):
    need(c.boundary in (STREAM, CALL, HUGE), "caller must add release to call")
    yield c
    if c.fresh:
        yield c.at(HUGE_DROP if c.thp else DROP)


def sensitivity(rows):
    """Removing a mechanism reruns scheduling. Savings need not sum to the wall."""
    if not rows:
        return {}
    cols = sorted(rows[0]["alternatives_ns"])
    d = {}
    for k in cols:
        cost, difference, alternate = [], [], []
        for r in rows:
            x, y = r["predicted_ns"], r["observed_ns"]
            v = r["alternatives_ns"][k]
            cost.append(100*(1-v/x))
            difference.append(100*(abs(v/y-1)-abs(x/y-1)))
            alternate.append(100*abs(v/y-1))
        d[k] = dict(median_fraction_pct=midpoint(cost), p90_fraction_pct=quantile(cost, .90),
                    median_alternative_error_pct=midpoint(alternate), median_paired_change_pp=midpoint(difference),
                    improved=sum(v < -1e-5 for v in difference), worsened=sum(v > 1e-5 for v in difference))
    return d


def diagnostic_slices(rows):
    slices = dict(all=rows, stream=[r for r in rows if r["boundary"] == STREAM],
                  fresh_4k=[r for r in rows if r["boundary"] == CALL],
                  fresh_thp=[r for r in rows if r["boundary"] == HUGE],
                  inclusive=[r for r in rows if r["boundary"].endswith("_drop")],
                  t20=[r for r in rows if r["t"] == 20])
    for axis in ("arm", "corpus", "t"):
        for k, subset in groups(rows, axis).items():
            slices[axis+"/"+k] = subset
    return {k: dict(wall=wall_summary(v), ablations=sensitivity(v), evidence=evidence(v))
            for k, v in slices.items() if v}


def evidence(rows):
    # These are descriptive checks of signed discrepancies. Disallow undefined divisions.
    cpu_ratio, faults, release, clocks, pressure = [], [], [], [], []
    for r in rows:
        if r["boundary"].endswith("_drop"):
            continue
        actual = r["counters"]
        if r["observed_cpu_per_wall"]:
            cpu_ratio.append(r["predicted_busy"]/r["observed_cpu_per_wall"])
        if r["boundary"] != STREAM and actual.get("minflt"):
            faults.append(r["predicted_faults"]/actual["minflt"])
        if actual.get("release_ns"):
            release.append(r["predicted_drop_ns"]/actual["release_ns"])
        if actual.get("mhz"):
            clocks.append(actual["mhz"])
        if "nivcsw" in actual:
            pressure.append(actual["nivcsw"])
    return dict(busy_over_cpu=midpoint(cpu_ratio), page_count_over_faults=midpoint(faults),
                release_over_observed=midpoint(release), mhz=midpoint(clocks), involuntary_switches=midpoint(pressure))


class Measurements:
    def __init__(self, panel, name, layouts, matched=True):
        self.panel, self.name, self.layouts, self.matched = panel, name, layouts, matched
        self.data = defaultdict(Series)
        self.provenance = {"seal": panel.seal, "name": name, "target": panel.target, "matched": matched}

    def process(self, cell, layout, sample, cluster, repeat, replica=False, **extra):
        need(layout in self.layouts, "unknown layout")
        api = [x*MS for x in sample["api_ms"]]
        drop = sample["drop_ms"]*MS
        need(valid_release(cell, drop), "invalid release")
        need(cell.stream or len(api) == 1, "multi-call fresh process")
        cpu = [x*MS for x in sample["cpu_ms"]] if sample.get("cpu_ms") else None
        for c in boundaries(cell):
            if c.drop and c.key not in self.panel.cells:
                # The legacy v2 selected fresh row freezes only the API call.
                # Required observation keys are independently enforced by evaluate().
                need(self.panel.target == "i9" and cell.key == physical().aliases["v2"]["w5_cand_fresh_t10"],
                     "missing inclusive forecast")
                continue
            need(c.key in self.panel.cells, f"no wall forecast for {c.key}")
            values = [x+drop if c.drop else x for x in api]
            self.data[layout, c.key, replica].add(
                cluster, repeat, values, cpu_ns=cpu, api_ns=api, minflt=sample.get("minflt"),
                nivcsw=sample.get("nivcsw"), release_ns=[drop] if c.fresh else None, **extra)

    def evaluate(self, queries, expected, replicas=None):
        need(len(set(queries)) == len(queries), "duplicate pair requested")
        expected = {(d, key) for d in self.layouts for key in expected}
        need(expected == {(d, key) for d, key, same in self.data if not same}, "incomplete wall panel")
        if replicas is not None:
            need({(d, key) for d in self.layouts for key in replicas} ==
                 {(d, key) for d, key, same in self.data if same}, "incomplete A/A panel")
        names = [s["name"] for s in self.panel.scenarios["scenarios"]]
        rows, pairs, aa, missing = [], [], [], []
        samples = {}
        for key, r in sorted(self.data.items()):
            d, label, same = key
            c = Cell.decode(label)
            # All matched arms in a corpus use the same resample indices.
            # Keep a process's call and inclusive drop in the same cluster.
            suffix = "" if self.matched else "/"+label+"/"+str(same)
            seed = f"{self.name}/{c.corpus}/{c.call.boundary}"+suffix
            samples[key] = r.draws(seed)
            if same:
                continue
            p = self.panel.cells[label]
            path = self.panel.explanations[c.call.key]
            rows.append(row(label, d, p, r, samples[key], path, names))
        for (d, key, same), s in self.data.items():
            if same:
                other = d, key, False
                info = paired(self.data[other], s, "", self.matched, (samples[other], samples[d, key, same]))
                aa.append(dict(key=key, layout=d, replica=int(same), **info))
        for ident in queries:
            q = self.panel.pairs[ident]
            for layout in self.layouts:
                x, y = [(layout, q[k], False) for k in ("a", "b")]
                if x not in self.data or y not in self.data:
                    c = Cell.decode(q["a"])
                    missing.append(dict(id=ident, layout=layout, group=q["group"], boundary=c.boundary,
                                        corpus=c.corpus, threads=c.t, a=q["a"], b=q["b"], verdict=q["verdict"]))
                    continue
                pairs.append(dict(pair_row(q, layout, self.data[x], self.data[y],
                                           (samples[x], samples[y]), self.matched), family=family(q["group"])))
        return rows, pairs, aa, missing

    def save(self, dest: Path, queries, expected, replicas=None):
        rows, pairs, aa, missing = self.evaluate(queries, expected, replicas)
        report = panel_report(rows, pairs, self.name, len(missing))
        report["missing_by_group"] = dict(Counter(p["group"] for p in missing))
        report["aa"] = aa_summary(aa)
        report["aa_by_replica"] = {k: aa_summary(v) for k, v in groups(aa, "replica").items()}
        report["alignment"] = alignment_summary(rows)
        report["rank_by_family"] = {}
        for field in ("group", "layout", "boundary", "corpus", "threads"):
            by = groups(pairs, field)
            for k, n in Counter(str(p[field]) for p in missing).items():
                v = by.get(k, [])
                report["rank_by_"+field][k] = rank_summary(v, len(v)+n, self.name+"/"+field+"/"+k)
        by = groups(pairs, "family")
        absent = Counter(family(q["group"]) for q in missing)
        for k in sorted(set(by) | set(absent)):
            v = by.get(k, [])
            report["rank_by_family"][k] = dict(
                all=rank_summary(v, len(v)+absent[k], self.name+"/"+k),
                measured_close=rank_summary([p for p in v if p["close"]], label=self.name+"/"+k+"/close"),
                forecast_close=rank_summary([p for p in v if p["predicted_close"]], label=self.name+"/"+k+"/near"))
        dest.mkdir(parents=True)
        decisions, triples = decision_report(rows, pairs, self.name)
        write(dest/"decisions.json", precision(decisions))
        if triples:
            lines(dest/"stream_winners.jsonl", triples)
        write(dest/"provenance.json", self.provenance)
        write(dest/"summary.json", precision(report))
        write(dest/"diagnostics.json", precision(diagnostic_slices(rows)))
        lines(dest/"walls.jsonl", rows)
        lines(dest/"pairs.jsonl", pairs)
        lines(dest/"aa.jsonl", aa)
        lines(dest/"missing.jsonl", missing)
        return report


def valid_release(cell, drop):
    return 0 <= drop < float("inf") and (cell.fresh or drop == 0.)


def aa_summary(aa):
    error = [abs(p["observed"]-1)*100 for p in aa]
    return dict(n=len(aa), median_abs_pct=midpoint(error), p95_abs_pct=quantile(error, .95),
                outside_alignment=sum(x > FLOOR*100 for x in error), resolved=sum(bool(p["resolved"]) for p in aa))


def alignment_summary(rows):
    d = defaultdict(dict)
    for r in rows:
        d[r["key"]][r["layout"]] = r["observed_ns"]
    x = [100*(v["jcc32"]/v["default"]-1) for v in d.values() if {"default", "jcc32"} <= v.keys()]
    return dict(n=len(x), median_signed_pct=midpoint(x), p95_abs_pct=quantile([abs(y) for y in x], .95),
                outside_alignment=sum(abs(y) > FLOOR*100 for y in x))


def local_measurements(panel, directory: Path):
    from .validate_vm import LAYOUTS, load
    exact, trials = load(directory, panel)
    observed = Measurements(panel, panel.target, LAYOUTS)
    counts = Counter()
    for trial in trials:
        c = Cell.decode(trial["key"])
        b = trial["block"]
        observed.process(c, trial["layout"], trial["result"], b//2, b % 2, trial["aa"],
                         throttled_usec=[trial["quota"]["throttled_usec"]])
        counts["processes"] += 1
        counts["api_calls"] += len(trial["result"]["api_ms"])
        counts["aa_processes"] += trial["aa"]
        counts["throttled_processes"] += int(trial["quota"]["nr_throttled"] > 0)
    observed.provenance.update(counts, verified=len(exact), receipt=str(directory.name))
    return observed, exact

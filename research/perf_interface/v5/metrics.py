"""Read-only evaluation statistics. No coefficient estimation or parameter selection."""
from __future__ import annotations

import math
from collections import defaultdict
from dataclasses import dataclass, field
from statistics import median

import numpy as np

from .design import Cell
from .inputs import sha
from .observe import need
from .uncertainty import A, B, ABSTAIN, CLOSE, MIN_HIT

DRAWS = 4096
WALL_TARGET = 15.
TIE = "TIE"


def generator(key):
    return np.random.default_rng(int(sha(("CFAR-v5/"+key).encode())[:16], 16))


def ci(values):
    if not len(values):
        return None
    return [float(x) for x in np.quantile(values, [.025, .975])]


def wilson(wins, n):
    """Descriptive binomial interval. Repeated layouts and overlapping panels are dependent."""
    if not n:
        return None
    z = 1.95996398454
    p, z2 = wins/n, z*z
    mid = (p+z2/(2*n))/(1+z2/n)
    half = z*math.sqrt((p*(1-p)+z2/(4*n))/n)/(1+z2/n)
    return [max(0., mid-half), min(1., mid+half)]


def sign(r):
    return A if r > 1. else B if r < 1. else TIE


def close(r):
    return 1/CLOSE <= r <= CLOSE


def fraction(a, b):
    return a/b if b else None


def midpoint(values):
    return float(median(values)) if values else None


def quantile(xs, p):
    return float(np.quantile(xs, p)) if xs else None


def groups(rows, field):
    by = defaultdict(list)
    for row in rows:
        by[row[field]].append(row)
    return {str(k): v for k, v in sorted(by.items())}


@dataclass
class Series:
    """One arm. A cluster contains matched rounds. Each round holds one process's whole vector."""
    blocks: dict = field(default_factory=dict)
    counters: dict = field(default_factory=lambda: defaultdict(list))

    def add(self, cluster, repeat, values, **counters):
        need(len(values) and all(math.isfinite(x) and x > 0 for x in values), "invalid wall sample")
        block = self.blocks.setdefault(cluster, {})
        need(repeat not in block, "duplicate process")
        block[repeat] = list(values)
        for k, vs in counters.items():
            if vs is not None:
                need(len(vs) and all(math.isfinite(x) and x >= 0 for x in vs), "invalid diagnostic")
                self.counters[k].extend(vs)

    def structure(self):
        return [(k, sorted(self.blocks[k])) for k in sorted(self.blocks)]

    def matrix(self):
        rows = [[x for j in rounds for x in self.blocks[k][j]] for k, rounds in self.structure()]
        need(rows and len({len(x) for x in rows}) == 1, "unbalanced replication")
        return np.asarray(rows, dtype=float)

    def summary(self):
        matrix = self.matrix()
        return dict(ns=float(np.median(matrix)), calls=matrix.size, clusters=len(matrix),
                    processes=sum(map(len, self.blocks.values())),
                    counters={k: float(median(v)) for k, v in self.counters.items()})

    def draws(self, seed):
        """Percentile bootstrap over clusters, retaining all calls of a process."""
        vals = self.matrix()
        if len(vals) < 2:
            return None
        idx = generator(seed).integers(len(vals), size=(DRAWS, len(vals)))
        batch = max(1, 500_000//vals.size)
        return np.concatenate([np.median(vals[ix].reshape(len(ix), -1), axis=1)
                               for ix in (idx[i:i+batch] for i in range(0, len(idx), batch))])


def paired(a, b, seed, matched=True, draws=None):
    """Ratio of medians. Shared resample indices for the two members of a matched panel."""
    if matched:
        need(a.structure() == b.structure(), "unpaired observations")
    center = b.summary()["ns"]/a.summary()["ns"]
    x, y = (a.draws(seed), b.draws(seed if matched else seed+"/b")) if draws is None else draws
    bounds = ci(y/x) if x is not None and y is not None else None
    resolved = None
    if bounds:
        resolved = A if bounds[0] > 1. else B if bounds[1] < 1. else None
    return dict(observed=center, observed_direction=sign(center), measured_ci95=bounds,
                resolved=resolved, matched=matched, close=close(center))


def row(key, layout, p, series, draws, explanation, names):
    c = Cell.decode(key)
    info = series.summary()
    x, y = p["central"], info["ns"]
    cpu = info["counters"].get("cpu_ns")
    # CPU is for the API only, even for an inclusive drop row.
    api = info["counters"].get("api_ns", y)
    changes = {k: p["scenario_ns"][j] for j, k in enumerate(names)
               if k.startswith("no_") or k in ("serialized_fills", "skip_discards")}
    totals = explanation["totals"]
    mech = explanation["mechanism"]
    return dict(key=key, layout=layout, corpus=c.corpus, arm=c.decoder, t=c.t, kib=c.kib, boundary=c.boundary,
                path=p["path"], predicted_ns=x, observed_ns=y, measured_ci95=ci(draws) if draws is not None else None,
                calls=info["calls"], clusters=info["clusters"], processes=info["processes"],
                predicted_gbs=p["raw_bytes"]/x, measured_gbs=p["raw_bytes"]/y,
                wall_error_pct=100*(x/y-1), speed_error_pct=100*(y/x-1),
                band_ns=[p["low"], p["high"]], covered=p["low"] <= y <= p["high"],
                counters=info["counters"], observed_cpu_per_wall=cpu/api if cpu is not None else None,
                predicted_busy=totals["busy_ns"]/explanation["wall_ns"],
                predicted_faults=(totals["aux_pages"]+totals["small_output_pages"]+
                                  totals["huge_output_4k"]/512+totals.get("huge_collisions", 0)),
                predicted_drop_ns=explanation["release_ns"], schedule_floor_ns=totals["dag_hot_ns"],
                limiting_stage=max(explanation["stages"], key=explanation["stages"].get),
                limiting_charge=max(mech, key=mech.get), alternatives_ns=changes)


def pair_row(q, layout, a, b, draws, matched):
    d = paired(a, b, q["id"]+"/"+layout, matched, draws)
    got, pred = d["observed"], q["central"]
    called = q["verdict"] != ABSTAIN
    c = Cell.decode(q["a"])
    return dict(id=q["id"], group=q["group"], source=q["source"], a=q["a"], b=q["b"],
                corpus=c.corpus, boundary=c.boundary, threads=c.t, layout=layout, **d,
                low=q["low"], predicted=pred, high=q["high"], verdict=q["verdict"],
                predicted_close=close(pred), covered=q["low"] <= got <= q["high"],
                ratio_error_pct=100*(pred/got-1), delta_error_pp=100*(pred-got),
                direction=sign(pred), forced_hit=sign(pred) != TIE and sign(pred) == sign(got),
                called=called, hit=(q["verdict"] == sign(got)) if called else None)


def cluster_interval(rows, key, accuracy):
    """Resample whole corpora, retaining both layouts, boundaries and all nested thread counts."""
    by = groups(rows, "corpus")
    if len(by) < 2:
        return None
    n = len(by)
    picks = generator(key).integers(n, size=(DRAWS, n))
    if accuracy:
        hits = np.array([sum(r["hit"] for r in x) for x in by.values()])
        counts = np.asarray(list(map(len, by.values())))
        return ci(hits[picks].sum(axis=1)/counts[picks].sum(axis=1))
    # Median with integer replicate weights. Avoid materializing a ragged array.
    values = sorted((abs(r["wall_error_pct"]), i) for i, x in enumerate(by.values()) for r in x)
    weights = np.array([(picks == i).sum(axis=1) for i in range(n)]).T
    x = np.array([x for x, _ in values])
    cumulative = np.cumsum(weights[:, [i for _, i in values]], axis=1)
    size = cumulative[:, -1:]
    a = x[(cumulative > (size-1)//2).argmax(axis=1)]
    b = x[(cumulative > size//2).argmax(axis=1)]
    return ci((a+b)/2)


def wall_summary(rows, label=None):
    if not rows:
        return {"n": 0, "status": "UNMEASURED"}
    error = [r["wall_error_pct"] for r in rows]
    ae = list(map(abs, error))
    speeds = [abs(r["speed_error_pct"]) for r in rows]
    result = dict(n=len(rows), corpora=len({r["corpus"] for r in rows}), median_wall_pct=midpoint(ae),
                  p90_wall_pct=quantile(ae, .9), mean_wall_pct=float(np.mean(ae)),
                  median_signed_wall_pct=midpoint(error), throughput_mape_pct=float(np.mean(speeds)),
                  median_abs_throughput_pct=midpoint(speeds),
                  coverage=sum(r["covered"] for r in rows)/len(rows),
                  status="PASS" if midpoint(ae) < WALL_TARGET else "FAIL")
    if label:
        result["median_cluster_ci95"] = cluster_interval(rows, label, False)
    return result


def rank_summary(rows, expected=None, label=None):
    n = len(rows)
    total = n if expected is None else expected
    need(total >= n, "invalid denominator")
    calls = [p for p in rows if p["called"]]
    sig = [p for p in calls if p["resolved"]]
    correct = sum(q["hit"] for q in calls)
    wins = sum(q["hit"] for q in sig)
    forced = sum(p["forced_hit"] for p in rows)
    acc = fraction(correct, len(calls))
    observed = [p for p in rows if p["resolved"]]
    result = dict(n=n, expected=total, missing=total-n, called=len(calls), abstain=n-len(calls),
                  coverage=fraction(len(calls), n), correct=correct, accuracy=acc, wilson95=wilson(correct, len(calls)),
                  observed_ties=sum(r["observed_direction"] == TIE for r in rows),
                  resolved=len(observed), called_resolved=len(sig), correct_resolved=wins,
                  resolved_accuracy=fraction(wins, len(sig)), unresolved_calls=len(calls)-len(sig),
                  forced_hits=forced, forced_accuracy=fraction(forced, n),
                  predicted_ties=sum(r["direction"] == TIE for r in rows),
                  forced_resolved_hits=sum(p["forced_hit"] for p in observed),
                  ratio_median_abs_pct=midpoint([abs(p["ratio_error_pct"]) for p in rows]),
                  ratio_p90_abs_pct=quantile([abs(p["ratio_error_pct"]) for p in rows], .9),
                  delta_median_abs_pp=midpoint([abs(p["delta_error_pp"]) for p in rows]),
                  range_coverage=fraction(sum(p["covered"] for p in rows), n),
                  status="UNMEASURED" if not calls else "PASS" if acc >= MIN_HIT else "FAIL")
    if label:
        result["called_corpora"] = len({p["corpus"] for p in calls})
        result["accuracy_cluster_ci95"] = cluster_interval(calls, label, True)
    return result


def panel_report(rows, pairs, name, missing=0):
    report = dict(wall=wall_summary(rows, name), rank=rank_summary(pairs, len(pairs)+missing, name),
                  measured_close=rank_summary([p for p in pairs if p["close"]], label=name+"/close"),
                  forecast_close=rank_summary([p for p in pairs if p["predicted_close"]], label=name+"/near"))
    for field in ("arm", "t", "corpus", "boundary", "layout", "limiting_stage"):
        report["wall_by_"+field] = {k: wall_summary(v) for k, v in groups(rows, field).items()}
    for field in ("group", "layout", "boundary", "corpus", "threads"):
        report["rank_by_"+field] = {k: rank_summary(v, label=name+"/"+field+"/"+k)
                                    for k, v in groups(pairs, field).items()}
    report["close_by_group"] = {k: rank_summary([p for p in v if p["close"]], label=name+"/close/"+k)
                                for k, v in groups(pairs, "group").items()}
    return report

"""Post-freeze ranking diagnostics. All policies are read off the original predicted intervals."""
from __future__ import annotations

from collections import Counter, defaultdict

import numpy as np
from scipy.stats import rankdata

from .design import HT, M3, W6, Cell
from .metrics import (DRAWS, TIE, ci, fraction, generator, groups, midpoint, quantile, wilson)
from .observe import need
from .uncertainty import A, B, ABSTAIN

ARMS = (M3, HT, W6)


def correlations(p, q):
    """Spearman rho per row. Use average ranks for ties and retain undefined cases as NaN."""
    x, y = (rankdata(z, method="average", axis=1) for z in (p, q))
    a, b = (z-z.mean(axis=1, keepdims=True) for z in (x, y))
    scale = np.sqrt((a*a).sum(axis=1)*(b*b).sum(axis=1))
    return np.divide((a*b).sum(axis=1), scale, out=np.full(len(scale), np.nan), where=scale != 0.)


def association(pairs, label):
    if len(pairs) < 2:
        return dict(n=len(pairs), rho=None, corpus_ci95=None, defined_resamples=0)
    a, b = (np.array([p[key] for p in pairs]) for key in ("predicted", "observed"))
    rho = correlations(a[None, :], b[None, :])[0]
    buckets = defaultdict(list)
    for i, pair in enumerate(pairs):
        buckets[pair["corpus"]].append(i)
    defined = []
    if len(buckets) >= 2 and np.isfinite(rho):
        # Group identical multisets of corpora. Repeating an index replicates
        # every layout, boundary, thread count and arm pair in the corpus.
        blocks = list(buckets.values())
        n = len(blocks)
        raw = generator("rho/"+label).integers(n, size=(DRAWS, n))
        counts = Counter(tuple(sorted(x)) for x in raw)
        widths = defaultdict(list)
        for selection, repeats in counts.items():
            ix = [i for k in selection for i in blocks[k]]
            widths[len(ix)].append((ix, repeats))
        for entries in widths.values():
            ix = np.asarray([x[0] for x in entries])
            for r, (_, repeats) in zip(correlations(a[ix], b[ix]), entries, strict=True):
                if np.isfinite(r):
                    defined.extend([float(r)]*repeats)
    return dict(n=len(pairs), rho=float(rho) if np.isfinite(rho) else None,
                corpus_ci95=ci(defined) if defined else None, defined_resamples=len(defined))


def loss(choice, measured):
    """Percentage extra time relative to the faster of these two measured arms."""
    if choice == A:
        return 100*max(0., 1./measured-1)
    if choice == B:
        return 100*max(0., measured-1)
    need(choice in (TIE, ABSTAIN), "invalid selection")
    return None


def cost(rows):
    x = [v for v in rows if v is not None]
    return dict(decisions=len(x), unselected=len(rows)-len(x), median_extra_pct=midpoint(x),
                mean_extra_pct=float(np.mean(x)) if x else None, p90_extra_pct=quantile(x, .9),
                max_extra_pct=max(x) if x else None, over_5pct=sum(v > 5 for v in x))


def risk(pairs, label):
    return dict(order=association(pairs, label),
                forced=cost([loss(p["direction"], p["observed"]) for p in pairs]),
                calls=cost([loss(p["verdict"], p["observed"]) for p in pairs]))


def layout_changes(pairs):
    by = defaultdict(dict)
    for p in pairs:
        by[p["id"]][p["layout"]] = p
    d = Counter()
    for aligned in by.values():
        if not {"default", "jcc32"} <= set(aligned):
            continue
        x, y = aligned["default"], aligned["jcc32"]
        need(x["verdict"] == y["verdict"], "layout-specific prediction")
        d["pairs"] += 1
        d["both_resolved"] += int(bool(x["resolved"] and y["resolved"]))
        changed = x["observed_direction"] != y["observed_direction"]
        d["sign_changes"] += int(changed)
        d["called_sign_changes"] += int(changed and x["called"])
        d["resolved_reversals"] += int(bool(changed and x["resolved"] and y["resolved"]))
    return dict(d)


def winner(edges, key):
    wins = Counter()
    for p in edges:
        if p[key] in (A, B):
            wins[Cell.decode(p["a" if p[key] == A else "b"]).decoder] += 1
    return next((k for k, v in wins.items() if v == 2), None)


def tournaments(rows, pairs):
    """A winner must beat both direct opponents. Do not infer a missing edge by transitivity."""
    walls = {(r["key"], r["layout"]): r for r in rows}
    sets = defaultdict(list)
    for p in pairs:
        if p["family"] == "stream_triangle":
            c = Cell.decode(p["a"])
            sets[c.corpus, c.t, c.kib, p["layout"]].append(p)
    for (name, t, kib, layout), entries in sorted(sets.items()):
        arms = {k: None for k in ARMS}
        sides = set()
        for p in entries:
            a, b = [Cell.decode(p[x]) for x in ("a", "b")]
            need(a.stream and b.stream and a.kib == b.kib and a.t == b.t, "mismatched triangle")
            sides.add(frozenset((a.decoder, b.decoder)))
            for c in (a, b):
                arms[c.decoder] = walls[c.key, layout]
        need(set(arms) == set(ARMS) and len(sides) == len(entries) == 3, "incomplete tournament")
        timing = {k: r["observed_ns"] for k, r in arms.items()}
        result = dict(corpus=name, threads=t, chunk_kib=kib, layout=layout,
                      observed_ns=timing, predicted_ns={k: r["predicted_ns"] for k, r in arms.items()},
                      observed_winner=winner(entries, "observed_direction"), resolved_winner=winner(entries, "resolved"),
                      called_edges=sum(r["called"] for r in entries), correct_edges=sum(bool(r["hit"]) for r in entries),
                      forced_edges=sum(r["forced_hit"] for r in entries),
                      fully_ordered=all(r["called"] for r in entries))
        for policy, field in (("forced", "direction"), ("called", "verdict")):
            w = winner(entries, field)
            regret = 100*(timing[w]/min(timing.values())-1) if w else None
            result[policy] = dict(winner=w, hit=(w == result["observed_winner"]) if w else None,
                                  extra_pct=regret)
        yield result


def top(rows, policy):
    choices = [r for r in rows if r[policy]["winner"]]
    resolved = [r for r in choices if r["resolved_winner"]]
    correct = sum(r[policy]["hit"] for r in choices)
    return dict(n=len(rows), selected=len(choices), correct=correct, accuracy=fraction(correct, len(choices)),
                wilson95=wilson(correct, len(choices)), selected_resolved=len(resolved),
                correct_resolved=sum(r[policy]["hit"] for r in resolved),
                cost=cost([r[policy]["extra_pct"] for r in rows]))


def decision_report(rows, pairs, name):
    triples = list(tournaments(rows, pairs))
    result = dict(layout=layout_changes(pairs), all=risk(pairs, name),
                  measured_close=risk([p for p in pairs if p["close"]], name+"/close"),
                  forecast_close=risk([p for p in pairs if p["predicted_close"]], name+"/near"))
    for field in ("group", "family"):
        result[field] = {k: risk(v, name+"/"+field+"/"+k) for k, v in groups(pairs, field).items()}
    if triples:
        result["stream_winners"] = dict(top_by_policy={k: top(triples, k) for k in ("called", "forced")},
                                         observed_resolved=sum(bool(r["resolved_winner"]) for r in triples),
                                         all_edges_called=sum(r["fully_ordered"] for r in triples),
                                         all_edges_correct=sum(r["forced_edges"] == 3 for r in triples))
    return result, triples

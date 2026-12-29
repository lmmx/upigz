"""Final-only research diagnostics over verified balanced batches."""

import math
from statistics import fmean, median, stdev
from grid import old
from ledger import replay

score = old.score


def paired(rows, metric, k, r):
    def value(x):
        return x["api_ms"][0] + (x["drop_ms"] if metric == "drop_inc" else 0)

    return fmean(math.log(value(a) / value(b)) for a, b in zip(rows[k], rows[r], strict=True))


def interval(logs, alpha=0.05):
    mid = fmean(logs)
    margin = score.t_at(len(logs) - 1, alpha) * stdev(logs) / math.sqrt(len(logs))
    return [math.exp(x) for x in (mid, mid - margin, mid + margin)]


def judge(plan, *args, **kwargs):
    status, grid = replay(plan, *args, **kwargs)
    if grid is None:
        return {"progress": status}
    results = []
    bias = []
    imprecise = []
    layouts = "DJ"
    for p in plan["panels"]:
        batches = grid[p["id"]]
        rows = [
            {arm: [s for s in b["samples"] if s["arm"] == arm] for arm in plan["arms"]}
            for b in batches
        ]
        for metric in ("api", "drop_inc"):
            row = dict(panel=p["id"], metric=metric, aa={}, ab={}, resources={})
            logs = {}
            for x in layouts:
                aa = [paired(b, metric, "cand-" + x, "same-" + x) for b in rows]
                row["aa"][x] = interval(aa)
                _, lo, hi = interval(aa, 0.05 / (4 * len(plan["panels"])))
                if lo > 1 or hi < 1:
                    bias.append((p["id"], metric, x))
                if not score.inside(row["aa"][x]):
                    imprecise.append((p["id"], metric, x))
                logs[x] = [paired(b, metric, "cand-" + x, "ctrl-" + x) for b in rows]
                row["ab"][x] = interval(logs[x])
            pooled = list(map(fmean, zip(*logs.values(), strict=True)))
            row["ab"]["pooled"] = interval(pooled)
            row["gain"] = score.faster(row["ab"])
            row["loss"] = score.slower(row["ab"])
            row["half_ratios"] = [
                math.exp(fmean(a)) for a in (pooled[: len(pooled) // 2], pooled[len(pooled) // 2 :])
            ]
            for a in plan["arms"]:
                calls = [s for r in rows for s in r[a]]
                times = score.times(calls, metric)
                row["resources"][a] = dict(
                    tail=score.quantile(times, 0.95) / median(times) - 1,
                    by_position=[
                        median(t for t, s in zip(times, calls) if s["position"] == j)
                        for j in range(6)
                    ],
                    api_cpu=median(s["cpu_ms"][0] for s in calls),
                    cpu_inc=median(s["cpu_ms"][0] + s["drop_cpu_ms"] for s in calls),
                    api_faults=median(s["minflt"][0] for s in calls),
                    faults_inc=median(s["minflt"][0] + s["drop_minflt"] for s in calls),
                    hwm=median(s["rss_kb"] for s in calls),
                    drop=median(s["drop_ms"] for s in calls),
                )
            results.append(row)
    if bias or imprecise:
        return dict(progress=status, result="INVALID", bias=bias, imprecise=imprecise)
    primary = {
        p["id"]
        for p in plan["panels"]
        if p["corpus"] in ("wd-64", "wd-256") and p["threads"] in (10, 20)
    }
    verdict = {}
    for metric in ("api", "drop_inc"):
        core = [r for r in results if r["metric"] == metric and r["panel"] in primary]
        losses = [r["panel"] for r in results if r["metric"] == metric and r["loss"]]
        gains = [r["panel"] for r in core if r["gain"]]
        verdict[metric] = dict(
            gains=gains,
            losses=losses,
            decision="STOP"
            if not gains
            else "LOSS"
            if losses
            else "ADVANCE"
            if len(gains) == len(core)
            else "HOLD",
        )
    return dict(progress=status, decisions=verdict, cells=results, adoption=False)

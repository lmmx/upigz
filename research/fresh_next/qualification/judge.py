"""Final-only research diagnostics over verified balanced batches."""

import math
from statistics import fmean, median, stdev
from grid import old, require
from ledger import replay

score = old.score


def paired(rows, metric, k, r):
    """Average paired log ratios within a single balanced batch and layout."""

    def value(x):
        return x["api_ms"][0] + (x["drop_ms"] if metric == "drop_inc" else 0)

    return fmean(math.log(value(a) / value(b)) for a, b in zip(rows[k], rows[r], strict=True))


def interval(logs, alpha=0.05):
    """Construct a two-sided Student interval over independent batch summaries."""
    mid = fmean(logs)
    margin = score.t_at(len(logs) - 1, alpha) * stdev(logs) / math.sqrt(len(logs))
    return [math.exp(x) for x in (mid, mid - margin, mid + margin)]


def decision(core, losses, uncertain=(), warnings=()):
    """Apply the exploratory rule, retaining the losses even on STOP."""
    gains = [r["panel"] for r in core if r["gain"]]
    return dict(
        gains=gains,
        losses=losses,
        uncertain=list(uncertain),
        nominal_losses=list(warnings),
        decision="STOP"
        if not gains
        else "LOSS"
        if losses
        else "ADVANCE"
        if len(gains) == len(core) and not uncertain
        else "HOLD",
    )


def transfer(logs, ordinary, gate):
    """Control the loss family. Independently require every transfer upper bound."""
    alpha = 2 * gate["one_sided_family"] / gate["comparisons"]
    require(
        gate["layouts"] == ["D", "pooled"] and gate["upper_confidence"] == 0.975, "transfer family"
    )
    lower = {key: interval(logs[key], alpha)[1] for key in gate["layouts"]}
    upper = {key: ordinary[key][2] for key in gate["layouts"]}
    return dict(
        lower=lower,
        upper=upper,
        loss=any(value > 1 for value in lower.values()),
        cleared=all(value < gate["upper_limit"] for value in upper.values()),
    )


def judge(plan, env, *args, **kwargs):
    """Verify the complete archive and all A/A cells before computing any A/B contrast."""
    status, grid = replay(plan, env, *args, **kwargs)
    if grid is None:
        return {"progress": status}
    scope = "synthetic" if env["host"] == "synthetic" else "comparative-development"
    policy = plan["decision"]
    primary = {
        p["id"]
        for p in plan["panels"]
        if p["corpus"] in policy["primary_files"] and p["threads"] in policy["primary_threads"]
    }
    gate = policy["transfer"]
    require(
        len(primary) == 10
        and (len(plan["panels"]) - len(primary)) * 2 * len(gate["layouts"]) == gate["comparisons"],
        "loss family size",
    )
    results = []
    blocks = {}
    controls = {}
    aa_results = {}
    bias = []
    imprecise = []
    layouts = "DJ"
    for p in plan["panels"]:
        batches = grid[p["id"]]
        rows = [
            {arm: [s for s in b["samples"] if s["arm"] == arm] for arm in plan["arms"]}
            for b in batches
        ]
        blocks[p["id"]] = rows
        for metric in ("api", "drop_inc"):
            aa_by_layout = {}
            aa_results[p["id"], metric] = aa_by_layout
            for x in layouts:
                aa = [paired(b, metric, "cand-" + x, "same-" + x) for b in rows]
                aa_by_layout[x] = interval(aa)
                _, lo, hi = interval(aa, policy["aa_bias_family"] / (4 * len(plan["panels"])))
                if lo > 1 or hi < 1:
                    bias.append((p["id"], metric, x))
                if (
                    not policy["aa"][0]
                    <= aa_by_layout[x][1]
                    <= aa_by_layout[x][2]
                    <= policy["aa"][1]
                ):
                    imprecise.append((p["id"], metric, x))
    if bias or imprecise:
        return dict(
            scope=scope,
            progress=status,
            result="INVALID",
            bias=bias,
            imprecise=imprecise,
            aa=[dict(panel=k[0], metric=k[1], intervals=v) for k, v in aa_results.items()],
            adoption=False,
        )
    # No candidate vs control ratio is formed until the entire copy family passes.
    for p in plan["panels"]:
        rows = blocks[p["id"]]
        name, _, kib = p["ctrl"].split(":")
        for metric in ("api", "drop_inc"):
            row = dict(
                panel=p["id"],
                corpus=p["corpus"],
                threads=p["threads"],
                candidate=p["cand"],
                control=p["ctrl"],
                control_group=f"{name}@{kib}KiB",
                metric=metric,
                aa=aa_results[p["id"], metric],
                ab={},
                resources={},
            )
            logs = {}
            for x in layouts:
                logs[x] = [paired(b, metric, "cand-" + x, "ctrl-" + x) for b in rows]
                row["ab"][x] = interval(logs[x])
            pooled = list(map(fmean, zip(*logs.values(), strict=True)))
            row["ab"]["pooled"] = interval(pooled)
            row["gain"] = score.faster(row["ab"])
            row["primary"] = p["id"] in primary
            row["nominal_loss"] = score.slower(row["ab"])
            if row["primary"]:
                row["loss"] = row["nominal_loss"]
                row["uncertain"] = False
            else:
                guard = transfer(dict(logs, pooled=pooled), row["ab"], gate)
                row["transfer"] = guard
                row["loss"] = guard["loss"]
                row["uncertain"] = not guard["loss"] and not guard["cleared"]
            row["half_ratios"] = [
                math.exp(fmean(a)) for a in (pooled[: len(pooled) // 2], pooled[len(pooled) // 2 :])
            ]
            for a in plan["arms"]:
                calls = [s for r in rows for s in r[a]]
                times = score.times(calls, metric)
                mid_cpu = median(r["cpu_ms"][0] for r in calls)
                row["resources"][a] = dict(
                    tail=score.quantile(times, 0.95) / median(times) - 1,
                    median_ms=median(times),
                    p95_ms=score.quantile(times, 0.95),
                    slow_cpu_share=fmean(s["cpu_ms"][0] > 1.5 * mid_cpu for s in calls),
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
    verdict = {}
    for metric in ("api", "drop_inc"):
        core = [r for r in results if r["metric"] == metric and r["panel"] in primary]
        losses = [r["panel"] for r in results if r["metric"] == metric and r["loss"]]
        uncertain = [r["panel"] for r in results if r["metric"] == metric and r["uncertain"]]
        warnings = [r["panel"] for r in results if r["metric"] == metric and r["nominal_loss"]]
        verdict[metric] = decision(core, losses, uncertain, warnings)
        controls[metric] = {}
        for key in sorted({r["control_group"] for r in core}):
            group = [r for r in core if r["control_group"] == key]
            which = [r["panel"] for r in group if r["loss"]]
            controls[metric][key] = decision(group, which, warnings=which)
    return dict(
        scope=scope,
        progress=status,
        decisions=verdict,
        transfer_gate=gate,
        primary_controls=controls,
        cells=results,
        adoption=False,
    )

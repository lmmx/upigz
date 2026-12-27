"""Score a physical benchmark by its frozen rule (bench/physical/README.md, and the registration).

  python3 -I bench/physical/score.py RUN_DIR      writes report.json, report.md and outcome.txt

A grid that is not exactly the registered one is INVALID and is not scored. The A/A gate is judged
on every cell. Each mode has its own verdict, and nothing is averaged across them.
"""

import json
import math
import os
import re
import sys
from collections import defaultdict
from statistics import fmean, median, stdev

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import panels  # noqa: E402

CYCLE = panels.CYCLE
AA = (0.95, 1.05)
# Student's t at 97.5%, by degrees of freedom
T95 = (12.706205, 4.302653, 3.182446, 2.776445, 2.570582, 2.446912, 2.364624, 2.306004, 2.262157, 2.228139,
       2.200985, 2.178813, 2.160369, 2.144787, 2.131450, 2.119905, 2.109816, 2.100922, 2.093024, 2.085963,
       2.079614, 2.073873, 2.068658, 2.063899, 2.059539, 2.055529, 2.051831, 2.048407, 2.045230, 2.042272)  # fmt: skip
# The machine: CPUs kept busy by other work while decodes ran, over each batch
OUTSIDE_MEAN, OUTSIDE_HIGH, OUTSIDE_SHARE = 1.0, 2.0, 0.10
# The decoder's own variability (no part of a verdict)
TAIL, TAIL_TIMES = 0.10, 2.0
UNSTEADY = 2.0  # a failed A/A cell is the candidate's if its samples spread this much more than the control's
RSS_MOST = 1.10


def t95(df):
    if df <= len(T95):
        return T95[df - 1]
    z = 1.959964  # Cornish-Fisher: within 0.0001 of the exact value beyond 30
    return z + (z**3 + z) / (4 * df) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * df * df)


def interval(logs, block=CYCLE):
    """The geometric mean of paired ratios and its 95% interval over whole cycles (mibz2's
    `interval`, research/composition-probes/strip-constructor-lb64-i9/i9/score.py)."""
    if len(logs) % block or len(logs) < 2 * block:
        raise ValueError(f"{len(logs)} rounds are not whole cycles")
    cycles = [fmean(logs[i : i + block]) for i in range(0, len(logs), block)]
    mid, half = fmean(cycles), t95(len(cycles) - 1) * stdev(cycles) / math.sqrt(len(cycles))
    return [math.exp(mid), math.exp(mid - half), math.exp(mid + half)]


def quantile(x, q):
    x = sorted(x)
    at = q * (len(x) - 1)
    lo = int(at)
    return x[lo] + (x[min(lo + 1, len(x) - 1)] - x[lo]) * (at - lo)


# ---- reading ---------------------------------------------------------------------------------


def lines(path):
    with open(path) as f:
        return [json.loads(x) for x in f if x.strip()]


def number(v):
    return type(v) in (int, float) and math.isfinite(v) and v > 0


def grid(plan, samples, batches):
    """{panel: {arm: samples in round order}}, or a ValueError saying how it departs from the plan."""
    by, mach = defaultdict(list), {}
    for s in samples:
        by[s["panel"], s["batch"]].append(s)
    for b in batches:
        if (b["panel"], b["index"]) in mach:
            raise ValueError(f"batch {b['index']} of {b['panel']} appears twice")
        mach[b["panel"], b["index"]] = b
    want = {(panels.name(p), i) for p in plan["panels"] for i in range(p["batches"])}
    if set(by) != want or set(mach) != want:
        raise ValueError(f"{len(want - (set(by) & set(mach)))} registered batches are missing, {len((set(by) | set(mach)) - want)} are foreign")
    kept = [("host", "kernel", "machine", "executables", "cpus", "governor", "quota")]
    first = batches[0]["machine"]
    for b in batches:
        for k in (*kept[0], *panels.REGIME):
            if k not in b["machine"] or b["machine"][k] != first.get(k):
                raise ValueError(f"batch {b['index']} of {b['panel']}: the machine's {k} is not the first batch's")
    if any(not first[k] for k in kept[0]):
        raise ValueError("a batch without its machine record")
    out = {}
    for p in plan["panels"]:
        n = panels.name(p)
        c = plan["corpora"][p["corpus"]]
        recs = [{**mach[n, i], "samples": by[n, i]} for i in range(p["batches"])]
        try:
            flat = panels.coop_measure.verify_grid(panels.measure_plan(plan, p), recs)
        except panels.coop_measure.MeasureError as e:
            raise ValueError(f"{n}: {e}") from None
        warm, timed = map(int, p["how"].split("/")) if p["mode"] == "stream" else (0, 1)
        arms = defaultdict(list)
        for s in flat:
            where = f"{n} round {s['round']} {s['arm']}"
            if s["hash"] != c["hash"] or s["out_bytes"] != c["raw_bytes"]:
                raise ValueError(f"{where}: wrong output")
            if len(s["api_ms"]) != timed or len(s["warm_ms"]) != warm or not all(map(number, s["api_ms"] + s["warm_ms"])):
                raise ValueError(f"{where}: missing or impossible times")
            if p["mode"] == "oneshot" and not number(s["drop_ms"]):
                raise ValueError(f"{where}: the release of the output was not timed")
            if (sum(s["api_ms"]) + sum(s["warm_ms"]) + s["drop_ms"]) / 1000 > s["wall"]:
                raise ValueError(f"{where}: its spans are longer than the process")
            if type(s["rss_kb"]) is not int or s["rss_kb"] <= 0 or s["others_s"] != s["others_s"]:
                raise ValueError(f"{where}: missing memory or load")
            arms[s["arm"]].append(s)
        out[n] = dict(arms)
    return out


# ---- one cell --------------------------------------------------------------------------------


def times(samples, metric):
    """A process's sample: its timed calls' mean, and for `drop_inc` the output's release too."""
    return [fmean(s["api_ms"]) + (s["drop_ms"] if metric == "drop_inc" else 0) for s in samples]


def compare(ms, new, old):
    """`new` over `old`, paired by round: in each layout, and pooled."""
    logs = {x: [math.log(a / b) for a, b in zip(ms[f"{new}-{x}"], ms[f"{old}-{x}"], strict=True)] for x in panels.LAYOUTS}
    pooled = [fmean(v) for v in zip(*logs.values(), strict=True)]
    return {**{x: interval(v) for x, v in logs.items()}, "pooled": interval(pooled), "logs": pooled}


def inside(c):
    return AA[0] <= c[1] and c[2] <= AA[1]


def why(aa, ms):
    """What kind of failure a failed A/A cell is, and the rounds that would have been enough."""
    sd = {k: fmean(stdev([math.log(v) for v in ms[f"{k}-{x}"]]) for x in panels.LAYOUTS) for k in panels.KINDS}
    cand = math.sqrt((sd["cand"] ** 2 + sd["same"] ** 2) / 2)
    bad = [aa[x] for x in panels.LAYOUTS if not inside(aa[x])]
    n = len(aa["logs"])
    if any(c[1] > 1 or c[2] < 1 for c in bad):
        kind = "BIAS"  # one program differs from itself: the measurement is at fault
    elif cand >= UNSTEADY * sd["ctrl"]:
        kind = "DECODER"  # the control was steady in the same rounds: the candidate is not
    else:
        kind = "PRECISION"  # both arms spread: too few repetitions for this machine
    # with no true difference, an interval fits with chance 99.95% once t and z half-widths do
    need = max((math.log(c[2] / c[1]) / 2 / t95(n // CYCLE - 1) * 5.5 / math.log(AA[1])) ** 2 * n for c in bad)
    return {"kind": kind, "cand_sd": cand, "ctrl_sd": sd["ctrl"], "rounds": n, "rounds_needed": math.ceil(need / 24) * 24}


def spread(calls):
    mid = quantile(calls, 0.5)
    return {
        "n": len(calls), "mean": fmean(calls), "cv": stdev(calls) / fmean(calls), "min": min(calls),
        **{f"p{q}": quantile(calls, q / 100) for q in (5, 25, 50, 75, 90, 95, 99)}, "max": max(calls),
        "tail": quantile(calls, 0.95) / mid - 1, "over_15pct": sum(v > 1.15 * mid for v in calls) / len(calls),
    }  # fmt: skip


def cell(plan, p, arms, metric):
    ms = {a: times(s, metric) for a, s in arms.items()}
    aa, ab = compare(ms, "cand", "same"), compare(ms, "cand", "ctrl")
    calls = {k: [v for x in panels.LAYOUTS for s in arms[f"{k}-{x}"] for v in (s["api_ms"] if metric == "api" else times([s], metric))] for k in panels.KINDS}
    both = {"cand": spread(calls["cand"] + calls["same"]), "ctrl": spread(calls["ctrl"])}
    raw = plan["corpora"][p["corpus"]]["raw_bytes"]
    layout = {k: interval([math.log(a / b) for a, b in zip(ms[f"{k}-J"], ms[f"{k}-D"], strict=True)]) for k in ("cand", "ctrl")}
    rss = {k: median(s["rss_kb"] for x in panels.LAYOUTS for s in arms[f"{k}-{x}"]) for k in ("cand", "ctrl")}
    place = defaultdict(list)
    for a, s in arms.items():
        mid = fmean(math.log(v) for v in ms[a])
        for r, v in zip(s, ms[a], strict=True):
            place[r["position"]].append(math.log(v) - mid)
    out = {
        "mode": p["mode"], "how": p["how"], "corpus": p["corpus"], "threads": p["threads"], "metric": metric,
        "primary": plan["corpora"][p["corpus"]]["primary"], "aa": aa, "ab": ab,
        "aa_pass": all(inside(aa[x]) for x in panels.LAYOUTS),
        # the same intervals with a whole batch as the unit: much wider ones would mean that the
        # cycles of a batch are alike, and the intervals above too narrow
        "aa_by_batch": interval(aa["logs"], plan["rounds_per_batch"]), "ab_by_batch": interval(ab["logs"], plan["rounds_per_batch"]),
        "mean_ratio": fmean(calls["cand"] + calls["same"]) / fmean(calls["ctrl"]),
        "gb_s": {k: raw / v["mean"] / 1e6 for k, v in both.items()},
        "spread": both, "sample_sd": {a: stdev([math.log(v) for v in x]) for a, x in ms.items()},
        "variable": both["cand"]["tail"] >= TAIL and both["cand"]["tail"] >= TAIL_TIMES * both["ctrl"]["tail"],
        "layout": layout, "rss_kb": rss, "rss_ratio": rss["cand"] / rss["ctrl"],
        "by_place": [math.exp(fmean(place[i])) for i in range(CYCLE)],
    }  # fmt: skip
    if not out["aa_pass"]:
        out["why"] = why(aa, ms)
    del aa["logs"], ab["logs"]
    return out


# ---- the verdict -----------------------------------------------------------------------------


def faster(c):
    """mibz2's rule: faster in both layouts, and beyond noise when they are pooled."""
    return c["D"][0] < 1 and c["J"][0] < 1 and c["pooled"][2] < 1


def slower(c):
    """Slower beyond noise, pooled or in the ordinary layout, the one that would ship."""
    return c["pooled"][1] > 1 or c["D"][1] > 1


def verdict(cells):
    """One mode's verdict on one metric: PASS, LOSS or STOP, by the performance policy."""
    first = [c for c in cells if c["primary"]]
    lost = [label(c) for c in first if slower(c["ab"])]
    gains = [label(c) for c in first if faster(c["ab"]) and c["threads"] >= 4]
    listed = []
    for c in cells:
        ratio = max(c["ab"]["pooled"][0], c["ab"]["D"][0])
        if c["primary"] or ratio <= 1:
            continue
        gain = min((1 - x["ab"]["pooled"][0] for x in first if x["threads"] == c["threads"]), default=0)
        text = f"{label(c)} {ratio - 1:+.1%}"
        if ratio > 1.10 or (ratio > 1.05 and gain < 2 * (ratio - 1)):
            lost.append(text)
        else:
            listed.append(text)
    return {"verdict": "STOP" if not gains else "LOSS" if lost else "PASS", "gains": gains, "losses": lost, "accepted_losses": listed}


def label(c):
    return f"{c['corpus']} {c['threads']}T"


def outside(samples):
    """Why other work makes the run unfit (empty: it doesn't), and how much there was."""
    by = defaultdict(lambda: [0.0, 0.0])
    for s in samples:
        by[s["panel"], s["batch"]][0] += s["others_s"]
        by[s["panel"], s["batch"]][1] += s["wall"]
    load = [max(0.0, a) / b for a, b in by.values()]
    mean = max(0.0, sum(a for a, _ in by.values())) / sum(b for _, b in by.values())
    high = sum(x > OUTSIDE_HIGH for x in load) / len(load)
    problems = [f"other work used {mean:.2f} CPUs on average"] if mean > OUTSIDE_MEAN else []
    if high > OUTSIDE_SHARE:
        problems.append(f"other work used over {OUTSIDE_HIGH:g} CPUs in {high:.0%} of the batches")
    return problems, {"mean_cpus": mean, "max_cpus": max(load), "batches_over_2": high}


def clock(samples):
    """The CPUs' mean clock just after the pre-spin, over the run. Reported only: the arms of a
    round are compared within about 2 s, so a slow drift cancels, and a faster one is noise."""
    v = [s["mhz"][0] for s in samples if s.get("mhz") and s["mhz"][0]]
    return {f"p{q}": round(quantile(v, q / 100)) for q in (1, 5, 50, 95)} if v else None


def score(plan, samples, batches):
    try:
        cells = grid(plan, samples, batches)
    except (ValueError, KeyError, TypeError, IndexError) as e:
        return {"outcome": f"INVALID (MACHINERY): {e if isinstance(e, ValueError) else repr(e)}", "cells": []}
    out = []
    for p in plan["panels"]:
        for metric in ("api", "drop_inc") if p["mode"] == "oneshot" else ("api",):
            out.append(cell(plan, p, cells[panels.name(p)], metric))
    problems, load = outside(samples)
    kinds = defaultdict(list)
    for c in out:
        if not c["aa_pass"]:
            kinds[c["why"]["kind"]].append(f"{c['mode']} {c['how']} {label(c)} {c['metric']}")
    groups = defaultdict(list)
    for c in out:
        groups[c["mode"], c["how"] if c["mode"] == "oneshot" else "", c["metric"]].append(c)
    verdicts = {" ".join(filter(None, k)): verdict(v) for k, v in groups.items()}
    named = "; ".join(f"{k} {v['verdict']}" for k, v in verdicts.items())
    if problems:
        text = "INVALID (ENVIRONMENT): " + "; ".join(problems)
    elif kinds:
        n = sum(map(len, kinds.values()))
        text = f"INVALID (A/A): {n} of {len(out)} cells miss [0.95, 1.05]: " + ", ".join(f"{len(v)} {k}" for k, v in sorted(kinds.items()))
    else:
        text = "VALID: " + named
    variable = [f"{c['mode']} {c['how']} {label(c)}" for c in out if c["variable"] and c["metric"] == "api"]
    text += f". Candidate variable in {len(variable)} of {sum(c['metric'] == 'api' for c in out)} cells"
    return {
        "outcome": text, "verdicts_if_valid": verdicts, "aa_failures": kinds, "outside": load, "variable": variable, "clock_mhz": clock(samples),
        "memory_over_1.10": sorted({f"{c['mode']} {c['how']} {label(c)} {c['rss_ratio']:.2f}" for c in out if c["rss_ratio"] > RSS_MOST}),
        "package_c_max": max((b["package_c"] for b in batches if b["package_c"]), default=None),
        "core_throttles": batches[-1]["core_throttles"] - batches[0]["core_throttles"], "cells": out,
    }  # fmt: skip


def markdown(r):
    def ci(c):
        return f"{c[0]:.3f} [{c[1]:.3f}, {c[2]:.3f}]"

    out = [f"**{r['outcome']}**", ""]
    if not r["cells"]:
        return "\n".join(out)
    if not r["outcome"].startswith("VALID"):
        out += ["The ratios below are descriptions. They decide nothing.", ""]
    for k, v in r["verdicts_if_valid"].items():
        out += [f"- `{k}`: {v['verdict']}; gains {v['gains']}; losses {v['losses']}; accepted losses {v['accepted_losses']}"]
    for k, v in sorted(r["aa_failures"].items()):
        out += [f"- A/A failures, {k}: {', '.join(v)}"]
    out += [f"- memory over {RSS_MOST}: {r['memory_over_1.10']}", f"- other work: {json.dumps(r['outside'])}", f"- clock before each process, MHz: {json.dumps(r['clock_mhz'])}"]
    out += [f"- hottest {r['package_c_max']} C; {r['core_throttles']} throttle events", ""]
    groups = defaultdict(list)
    for c in r["cells"]:
        groups[c["mode"], c["how"] if c["mode"] == "oneshot" else "", c["metric"]].append(c)
    for k, cs in groups.items():
        out += ["## " + " ".join(filter(None, k)), ""]
        out += ["| corpus | threads | GB/s candidate | GB/s control | candidate / control, pooled | ordinary | aligned | A/A ordinary | A/A aligned | A/A | ratio of means |"]  # fmt: skip
        out += ["|---|---:|---:|---:|---|---|---|---|---|---|---:|"]
        for c in cs:
            ok = "pass" if c["aa_pass"] else f"FAIL: {c['why']['kind']}, {c['why']['rounds_needed']} rounds needed of {c['why']['rounds']}"
            out += [f"| {c['corpus']} | {c['threads']} | {c['gb_s']['cand']:.2f} | {c['gb_s']['ctrl']:.2f} | {ci(c['ab']['pooled'])} | {ci(c['ab']['D'])} | {ci(c['ab']['J'])} | {ci(c['aa']['D'])} | {ci(c['aa']['J'])} | {ok} | {c['mean_ratio']:.3f} |"]  # fmt: skip
        out += ["", "| corpus | threads | candidate ms p5 / p50 / p95 / p99 / max | control | tail, candidate / control | spread of a sample, cand / same / ctrl | aligned / ordinary, candidate | control | A/A by batch | time by place in the round |"]  # fmt: skip
        out += ["|---|---:|---|---|---|---|---|---|---|---|"]
        for c in cs:
            q = [" / ".join(f"{c['spread'][a][x]:.2f}" for x in ("p5", "p50", "p95", "p99", "max")) for a in ("cand", "ctrl")]
            tail = f"{c['spread']['cand']['tail']:.1%} / {c['spread']['ctrl']['tail']:.1%}" + (" VARIABLE" if c["variable"] else "")
            sd = " / ".join(f"{c['sample_sd'][a + '-D']:.1%}" for a in panels.KINDS)
            place = " ".join(f"{x:.3f}" for x in c["by_place"])
            out += [f"| {c['corpus']} | {c['threads']} | {q[0]} | {q[1]} | {tail} | {sd} | {ci(c['layout']['cand'])} | {ci(c['layout']['ctrl'])} | {ci(c['aa_by_batch'])} | {place} |"]  # fmt: skip
        out += [""]
    return "\n".join(out)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    d = sys.argv[1]
    plan = panels.load(os.path.join(d, "plan.json"))
    r = score(plan, lines(os.path.join(d, "samples.jsonl")), lines(os.path.join(d, "batches.jsonl")))
    if not os.path.exists(os.path.join(d, "complete.txt")):
        r["outcome"] = "INVALID (MACHINERY): the run did not finish. " + re.sub(r"^VALID: ", "", r["outcome"])
    with open(os.path.join(d, "report.json"), "w") as f:
        json.dump(r, f, indent=1)
    with open(os.path.join(d, "report.md"), "w") as f:
        f.write(markdown(r) + "\n")
    with open(os.path.join(d, "outcome.txt"), "w") as f:
        f.write(r["outcome"] + "\n")
    print(r["outcome"])


if __name__ == "__main__":
    main()

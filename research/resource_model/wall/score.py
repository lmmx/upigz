"""Validate and score the pinned forecasts. No fitting or timing here."""
import argparse
import json
import math
import random
import subprocess
from collections import defaultdict
from pathlib import Path
from statistics import mean, median, stdev

from forecast import HERE, TEST, TRAIN, key, keys, quantile, read, sha
from model import predict

FREEZE = "d9984e9296b9712b43783be8d76fcab7b9b09484"
FROZEN = "1b458d276b38e9f43d2d244b5e9c8ba527c86de76301e42fc1ce008a21af2099"
METHODS = ("work", "bytes", "ideal", "affine")


def need(ok, message):
    if not ok:
        raise ValueError(message)


def load():
    f = json.loads((HERE / "forecast.json").read_text())
    need(sha("forecast.json") == FROZEN, "freeze changed")
    for name, fingerprint in f["sha256"].items():
        need(sha(name) == fingerprint, name + " changed")
    return f


def interval(values):
    logs = list(map(math.log, values))
    need(len(logs) == 5, "expected five mirrored block means")
    center = mean(logs)
    half = 2.7764451052 * stdev(logs) / math.sqrt(5)
    return [math.exp(center + delta) for delta in (0, -half, half)]


def evidence(f, mode, path):
    header, blocks = read(path, mode)
    vm = f["vm"]
    scope = header["meta"].copy()
    if mode == "train":
        need(scope == vm, "incorrect calibration host")
    else:
        need(scope.pop("forecast") == FROZEN, "wrong prediction digest")
        stamp = int(subprocess.check_output(["git", "show", "-s", "--format=%ct", FREEZE],
                                            cwd=HERE))
        need(header["start_ns"] > (stamp + 1) * 10**9, "timing predates freeze")
        if mode == "test":
            need(scope == vm, "different VM, builds or compiler")
        else:
            need("i9-10900K" in scope["cpu"] and len(scope["affinity"]) == 20 and
                 scope["quota"].startswith("max ") and scope["compiler"] == vm["compiler"] and
                 set(scope["binaries"]) == set(vm["binaries"]), "wrong physical target")
            from physical import check_records
            checks = Path(str(path) + ".health").read_text().splitlines()
            check_records(list(map(json.loads, checks)), 10 * len(blocks))
    return blocks


def metrics(rows, ratio=False):
    result = {}
    for i in range(len(rows[0]["predicted"])):
        errors = [100 * (r["predicted"][i] / r["observed"][0] - 1) for r in rows]
        ape = list(map(abs, errors))
        score = dict(n=len(rows), mape=mean(ape), median=median(ape), p90=quantile(ape, .9),
                     bias=mean(errors), worst=max(ape))
        if i == 0 and "factor" in rows[0]:
            score["inside_band"] = sum(abs(math.log(r["predicted"][0]/r["observed"][0]))
                                       <= math.log(r["factor"]) for r in rows)
        if ratio:
            decided = [r for r in rows if not r["observed"][1] <= 1 <= r["observed"][2]]
            score.update(right=sum((r["predicted"][i]-1)*(r["observed"][0]-1) > 0
                                   for r in decided),
                         decided=len(decided), unresolved=len(rows)-len(decided))
        result[METHODS[i]] = score
    return result


def groups(rows, ratio=False):
    by = defaultdict(list)
    for row in rows:
        n, b, c, t = row["key"].split("/")
        for label in ("all", n, b, c, t+"T", "1-4T" if int(t) <= 4 else "10-20T"):
            by[label].append(row)
        if ratio:
            by[row["contrast"]].append(row)
    return {k: metrics(v, ratio) for k, v in by.items()}


def cluster_ci(rows):
    # Descriptive sensitivity to the mix of files. Keep all workers/builds
    # and both predictions together on each draw.
    rng = random.Random(155)
    by = groups(rows)
    draws = defaultdict(list)
    for _ in range(3000):
        sample = rng.choices(TEST, k=len(TEST))
        for method in by["all"]:
            draws[method].append(mean(by[n][method]["mape"] for n in sample))
    for b in list(draws)[1:]:
        draws["work_minus_" + b] = [x-y for x, y in zip(draws["work"], draws[b])]
    return {m: [quantile(v, .025), quantile(v, .975)] for m, v in draws.items()}


def absolute(f, blocks, mode):
    physical = mode == "physical"
    table = f["i9_scenario_ms" if physical else "vm_ms"]
    rows = []
    for token, values in blocks.items():
        row = dict(key=token, observed=interval(values), predicted=table[token])
        if not physical:
            row["factor"] = f["vm_q90_factors"][token.split("/")[2]]
        rows.append(row)
    return rows


def paired(f, blocks, physical=False):
    table = f["i9_scenario_ratios" if physical else "vm_ratios"]
    rows = []
    for kind, a, b, *pred in table:
        if a.split("/")[0] not in TEST:
            continue
        ratios = [x/y for x, y in zip(blocks[a], blocks[b], strict=True)]
        row = dict(key=a, base=b, contrast=kind, observed=interval(ratios), predicted=pred)
        if not physical:
            row["factor"] = math.prod(f["vm_q90_factors"][k.split("/")[2]] for k in (a, b))
        rows.append(row)
    need(len(rows) == 567, "missing paired forecasts")
    return rows


def retrospective(f, work, audit):
    # Scaling reuses calibration on wd. Keep overlap and interpolation separate.
    out = {}
    calibration, interpolation = [], []
    for c, curve in audit["wd256"].items():
        c = c.removesuffix("ing")
        for point in curve:
            t = point["threads"]
            actual = work["wd-256"]["u"] / point["gbps"][0] / 1e6
            y = predict(work["wd-256"], t, c, f["prices"]["v3"],
                        machine=f["i9_transfer"][key((c, t))])
            rows = calibration if t in (1, 2, 10, 20) else interpolation
            rows.append(dict(key=key(("wd-256", "v3", c, t)), predicted=[y], observed=[actual]))
    out["scaling_calibration"] = groups(calibration)
    out["scaling_interpolation"] = groups(interpolation)

    for study in ("qualification", "recheck", "comparison"):
        receipt = audit["comparison"] if study == "comparison" else audit["paired"][study]
        rows = []
        for name, c, t, gbps, *_ in receipt["cells"]:
            k = key((name, "v3", c, t))
            if k not in f["i9_scenario_ms"]:
                continue
            y, lo, hi = gbps
            u = work[name]["u"] / 1e6
            rows.append(dict(key=k, observed=[u/y, u/hi, u/lo], predicted=f["i9_scenario_ms"][k]))
        out[study] = dict(score=groups(rows), rows=rows)
    return out


def report(f, physical=None):
    work = json.loads((HERE / "work.json").read_text())
    need(sha("test.jsonl") == "9ea918db6fb3c1da302fc753dfaa643d03a0a6be3ddee057b58c849674d8e875", "primary receipt changed")
    audit = json.loads((HERE / "audit.json").read_text())
    calibration = evidence(f, "train", HERE / "train.jsonl")
    report = dict(freeze=FREEZE, forecast_sha256=FROZEN,
                  fitted_vm=groups(absolute(f, calibration, "train")),
                  retrospective_i9=retrospective(f, work, audit), prospective_i9=None)
    for mode, path in (("test", HERE / "test.jsonl"), ("physical", physical)):
        if path is None:
            continue
        blocks = evidence(f, mode, path)
        rows = absolute(f, blocks, mode)
        pairs = paired(f, blocks, mode == "physical")
        summary = groups(rows)
        scores = summary["all"]
        report["prospective_vm" if mode == "test" else "prospective_i9"] = dict(
            absolute=summary, ratios=groups(pairs, True), file_bootstrap95=cluster_ci(rows),
            below_both=scores["work"]["mape"] < min(scores[m]["mape"] for m in ("bytes", "ideal")),
            receipt_sha256=sha(path), rows=rows, contrasts=pairs)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--physical", type=Path)
    args = parser.parse_args()
    print(json.dumps(report(load(), args.physical.resolve() if args.physical else None),
                     sort_keys=True, allow_nan=False))

"""Fit on calibration receipts only. stdout is the complete pre-timing freeze."""
import json
import math
import random
from collections import defaultdict
from statistics import geometric_mean, mean

from inputs import HERE, TRAIN, TEST, CORPORA, digest, validate
from measure import BUILDS, WORKERS, BLOCKS, SEED, key, keys
from model import fit, predict, baselines, i9


def read(path, mode):
    names = TRAIN if mode == "train" else TEST
    rng = random.Random(SEED)
    blocks = {key(k): [] for k in keys(names)}
    with path.open() as f:
        header = json.loads(next(f))
        info = header["meta"]
        if (header["mode"] != mode or info["work"] != sha("work.json")
                or (info["blocks"], info["seed"]) != (BLOCKS, SEED)):
            raise ValueError("scope mismatch")
        for i in range(BLOCKS):
            for name in rng.sample(names, len(names)):
                order = keys([name])
                rng.shuffle(order)
                values = defaultdict(list)
                for k in order + order[::-1]:
                    index, token, ns = json.loads(next(f))
                    if index != i or token != key(k) or type(ns) != int or ns <= 0:
                        raise ValueError("invalid sample or order")
                    values[token].append(ns / 1e6)
                for token, pair in values.items():
                    blocks[token].append(geometric_mean(pair))
        if f.read():
            raise ValueError("extra rows")
    return header, blocks


def sha(name):
    return digest((HERE / name).read_bytes())


def observations(build, blocks):
    return {(n, c, t): geometric_mean(blocks[key((n, b, c, t))])
            for n, b, c, t in keys(TRAIN) if b == build}


def quantile(values, q):
    return sorted(values)[math.ceil(q * len(values)) - 1]


def uncertainty(work, blocks):
    # Whole-family deletion, pooled by contract. Empirical scale, not iid coverage.
    errors = defaultdict(list)
    for b in BUILDS:
        obs = observations(b, blocks)
        for name in TRAIN:
            p = fit(work, {k: v for k, v in obs.items() if k[0] != name})
            for (n, c, t), y in obs.items():
                if n == name:
                    errors[c].append(abs(math.log(predict(work[n], t, c, p) / y)))
    return {c: math.exp(quantile(e, .90)) for c, e in errors.items()}


def affine(work, obs, c, t):
    # Nonnegative intercept and byte rate, unweighted least squares.
    pairs = [(work[n]["u"] / 1e6, y) for (n, a, w), y in obs.items() if (a, w) == (c, t)]
    u, v = map(mean, zip(*pairs))
    slope = max(0., sum((x-u)*(y-v) for x, y in pairs) / sum((x-u)**2 for x, _ in pairs))
    if slope * u > v:
        return 0., sum(x*y for x, y in pairs) / sum(x*x for x, _ in pairs)
    return v - slope*u, slope


def comparisons(names):
    for n, b, c, t in keys(names):
        token = key((n, b, c, t))
        if t > 1:
            yield "workers", token, key((n, b, c, WORKERS[WORKERS.index(t)-1]))
        if b == "native":
            yield "native/generic", token, key((n, "generic", c, t))
        if c != "stream":
            yield c + "/stream", token, key((n, b, "stream", t))


def ratios(rows, names):
    return [[kind, a, b, *[x/y for x, y in zip(rows[a], rows[b]) if y is not None]]
            for kind, a, b in comparisons(names)]


def freeze():
    work = json.loads((HERE / "work.json").read_text())
    validate(work)
    header, blocks = read(HERE / "train.jsonl", "train")
    scope = header["meta"]
    if scope["quota"] != "400000 100000" or "1.99.1" not in scope["compiler"]:
        raise ValueError("unexpected calibration machine")
    obs = {b: observations(b, blocks) for b in BUILDS}
    prices = {b: fit(work, rows) for b, rows in obs.items()}
    rates = {b: baselines(work, rows, 4) for b, rows in obs.items()}
    empirical = uncertainty(work, blocks)
    vm = {}
    for n, b, c, t in keys(TRAIN + TEST):
        x = work[n]
        u = x["u"] / 1e6
        a, slope = affine(work, obs[b], c, t)
        vm[key((n, b, c, t))] = [predict(x, t, c, prices[b]),
                                  *(v*u for v in rates[b][c, t]), a + slope*u]

    audit = json.loads((HERE / "audit.json").read_text())
    wd, machines = i9(work, audit["wd256"], prices["v3"])
    rates = baselines(work, {("wd-256", c, t): y for (c, t), y in wd.items()}, 10)
    physical = {}
    names = TEST + tuple(CORPORA)
    for n, b, c, t in keys(names):
        x = work[n]
        y = predict(x, t, c, prices[b], machine=machines[c, t])
        physical[key((n, b, c, t))] = [y, *(v*x["u"]/1e6 for v in rates[c, t])]
    return dict(schema="upigz-wall/v1", train=list(TRAIN), test=list(TEST), vm=scope,
                sha256={f: sha(f) for f in ("work.json", "audit.json", "train.jsonl", "model.py",
                                             "forecast.py", "measure.py", "inputs.py")},
                prices=prices, vm_q90_factors=empirical, columns=["work", "bytes", "ideal", "affine_vm_only"],
                vm_ms=vm, vm_ratios=ratios(vm, TEST), i9_scenario_ms=physical,
                i9_scenario_ratios=ratios(physical, names),
                i9_transfer={key(k): v for k, v in machines.items()},
                i9_scope="Only v3 wd-256 calibrated. VM shape and build effects assumed. "
                         "Physical predictive intervals unknown. No RSS.",
                ratio_columns=["comparison", "numerator", "denominator", "work", "bytes", "ideal",
                               "affine_vm_only"])


if __name__ == "__main__":
    print(json.dumps(freeze(), sort_keys=True, allow_nan=False))

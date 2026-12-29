"""Replay the VM exit-accounting study. The result contains no service prices."""

import argparse
from collections import defaultdict
import csv
import gzip
import io
import json
from pathlib import Path
from statistics import median

if __package__:
    from . import trains, trial
else:
    import trains
    import trial

HERE = trial.HERE
require = trial.require
EVIDENCE = HERE / "vm.jsonl.gz"
TRAIN_EVIDENCE = HERE / "trains.jsonl.gz"


def read(path, protocol=trial):
    data = defaultdict(list)
    seconds = 0
    throttled = []
    with gzip.open(path, "rt", encoding="ascii", newline="") as stream:
        def take():
            line = stream.readline()
            obj = json.loads(line)
            require(line == trial.canon(obj) + "\n", "canonical JSON")
            return obj

        header = take()
        require(header["sources"] == protocol.identity(), "source identity")
        lanes = header["cpus"]
        require(len(lanes) >= 4 and lanes == sorted(set(lanes)), "available CPUs")
        require("AMD EPYC" in header["model"] and header["quota"] == "400000 100000", "VM")
        prev = [0, 0]
        for b in range(24):
            for cell in protocol.order(b):
                block, key, child, row = take()
                require(trial.canon([block, key]) == trial.canon([b, cell]), "order")
                require(type(child) is int and child > 0 and child % 1000 == 0, "child CPU")
                arm, obs, it, waves, workers = cell
                mode = "plain" if obs == "replica" else obs
                try:
                    trial.validate(row, arm, mode, it, waves, workers, lanes[: max(1, workers)])
                except ValueError as exc:
                    # A failed dual-clock gate still counts as a failed configuration.
                    # Retain the original row in every diagnostic, including its ratios.
                    if str(exc) != "clocks":
                        raise
                    # Independently enforce invariants following the failed gate.
                    count = max(1, workers)
                    spans = row["spans"]
                    require(min(spans) > 0 and sum(spans) == row["loops"], "spans")
                    require(sum(max(spans[j:j+count]) for j in range(0, len(spans), count))
                            <= row["wall"], "wave span")
                    interval = 0
                    for start, stop in zip(row["entry"], row["leave"], strict=True):
                        require((start > 0) == (mode == "both"), "entry")
                        require(stop > start if mode != "plain" else stop == 0, "leave")
                        if mode == "both":
                            interval += stop - start
                    require(interval == row["threads"], "interval")
                    print("REFUSED elapsed clocks", b, key, row["wall"], row["mono"])
                data[cell].append(dict(row, child=child))
            index, duration, before, after = take()
            require(type(index) is int and index == b and type(duration) is int and duration > 0, "block")
            for p, v, w in zip(prev, before, after, strict=True):
                require(type(v) is int and type(w) is int and p <= v <= w, "throttle count")
            if after != before:
                throttled.append(b)
            prev = after
            seconds += duration * 1e-9
        require(stream.read() == "", "extra records")
    return data, seconds, throttled


def stability(values):
    require(len(values) == 24 and min(values) > 0, "invalid sample size or nonpositive")
    m = median(values)
    mad = median(abs(x - m) for x in values)
    half = abs(median(values[:12]) - median(values[12:]))
    aa = abs(median([x for i, x in enumerate(values) if i % 4 < 2])
             - median([x for i, x in enumerate(values) if i % 4 >= 2]))
    failed = m < 1000 or mad > 0.15 * m or half > 0.20 * m or aa > 0.20 * m
    return failed, (mad / m, half / m, aa / m)


def quality(cell, rows):
    _, obs, it, _, n = cell
    reasons, metrics = [], []
    if any(abs(r["wall"] - r["mono"]) > 3000 + 0.01 * r["wall"] for r in rows):
        reasons.append("clocks")
    for key in ("wall", "cpu"):
        failed, spread = stability([r[key] for r in rows])
        metrics.extend(spread)
        if failed:
            reasons.append(key + "_unstable")
    misses = sum(
        r["cpu"] > 1.1 * (r["wall"] * max(1, n)) + 50000
        or abs(r["cpu"] - r["usage"]) > 0.1 * r["cpu"] + 20000
        for r in rows
    )
    if misses > 2 or any(r["usage"] <= 0 for r in rows):
        reasons.append("accounting")
    coverage = [r["cpu"] / r["loops"] for r in rows]
    if not 0.85 <= median(coverage) <= (2 if it == trial.SHORT else 1.5):
        reasons.append("coverage")
    residual, tail, runnable = [], [], []
    if n and obs in ("exit", "both"):
        tail = [r["cpu"] - r["issuer"] - sum(r["leave"]) for r in rows]
        if min(tail) < 0:
            reasons.append("process_below_exit_sum")
    if obs == "both":
        residual = [r["cpu"] - r["threads"] - (r["issuer"] if n else 0) for r in rows]
        runnable = [r["threads"] / r["loops"] for r in rows]
        if not n and any(r["issuer"] < r["threads"] for r in rows):
            reasons.append("issuer_below_loop_sum")
    metrics.extend([misses, median(coverage), min(coverage),
                    median(runnable) if runnable else "",
                    median(residual) if residual else "",
                    median(tail) if tail else "", min(tail) if tail else ""])
    return reasons, metrics


def paired(values):
    require(len(values) == 24, "pairs")
    paired = sorted((a + b) / 2 for a, b in zip(values[::2], values[1::2], strict=True))
    error = sorted(abs(x - 1) for x in values)
    return median(values), paired[2], paired[-3], median(error), error[21]


def table(rows):
    out = io.StringIO()
    writer = csv.writer(out, delimiter="\t", lineterminator="\n")
    for row in rows:
        writer.writerow([f"{v:.6f}" if type(v) is float else v for v in row])
    return out.getvalue().encode()


def score(data, protocol=trial):
    require(set(data) == set(protocol.cells()), "cells")
    cases = ["boundary observer iterations waves workers wall_MAD wall_half wall_AA "
             "cpu_MAD cpu_half cpu_AA misses coverage min_coverage thread_over_span "
             "median_residual_ns median_exit_residual_ns min_exit_residual_ns failure".split()]
    changes = ["boundary observer iterations waves workers relative_to measure "
               "ratio pair3 pair10 median_abs_error p90_abs_error".split()]
    failed = {arm: set() for arm in ("raw", "yield", "park")}
    overhead = {arm: 0 for arm in failed}
    for cell in protocol.cells():
        arm, obs, it, waves, n = cell
        rows = data[cell]
        errors, metrics = quality(cell, rows)
        refs = []
        if obs != "plain":
            refs.append((arm, "plain", it, waves, n))
        if arm != "raw":
            refs.append(("raw", obs, it, waves, n))
        for ref in refs:
            for key in ("wall", "cpu", "loops", "child"):
                stats = paired([r[key] / a[key] for r, a in zip(rows, data[ref], strict=True)])
                changes.append([*cell, "/".join(ref[:2]), key, *stats])
                if ref[0] == arm and key in ("wall", "cpu") and not 0.85 <= stats[0] <= 1.15:
                    errors.append(key + "_ratio")
                if (protocol is trains and ref[0] == arm and obs == "replica"
                        and key in ("wall", "cpu") and stats[3] > 0.085):
                    errors.append(key + "_precision")
                if ref[0] == "raw" and key == "wall" and obs == "plain":
                    overhead[arm] = max(overhead[arm], abs(stats[0] - 1))
        cases.append([*cell, *metrics, ",".join(errors)])
        if errors:
            failed[arm].add((it, waves, n))
    ranking = sorted((len(failed[arm]), overhead[arm], arm) for arm in failed)
    prefix = "train-" if protocol is trains else ""
    return {prefix + "controls.tsv": table(cases), prefix + "paired.tsv": table(changes)}, ranking


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path, nargs="?")
    parser.add_argument("--trains", action="store_true")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    protocol = trains if args.trains else trial
    default = TRAIN_EVIDENCE if args.trains else EVIDENCE
    path = args.evidence or default
    if path.resolve() == default.resolve():
        stamp = HERE / ("trains.sha256" if args.trains else "vm.sha256")
        require(trial.digest(default) == stamp.read_text().strip(), "receipt")
    data, seconds, throttled = read(path, protocol)
    print(f"{sum(map(len, data.values()))} samples, {seconds:.3f}s, throttled blocks {throttled}")
    files, ranking = score(data, protocol)
    if args.out:
        args.out.mkdir()
    for name, payload in files.items():
        if args.out:
            (args.out / name).write_bytes(payload)
        else:
            require((HERE / name).read_bytes() == payload, name)
    for failed, worst, arm in ranking:
        print(f"{arm}: {failed} failed configurations, worst median wall change {worst:.2%}")
    if args.trains:
        reader = csv.DictReader(io.StringIO(files["train-paired.tsv"].decode()), delimiter="\t")
        tails = [r for r in reader if r["observer"] == "replica" and
                 r["relative_to"] == r["boundary"] + "/plain" and
                 r["measure"] in ("cpu", "wall") and float(r["p90_abs_error"]) > 0.15]
        print(f"{len(tails)} wall/CPU replica p90 flags")
    print("VM control diagnostics only. No calibration.")


if __name__ == "__main__":
    main()

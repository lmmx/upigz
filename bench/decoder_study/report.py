"""Offline fail-closed replay. Pair only within a machine, corpus, budget and contract."""

import csv
import gzip
import json
import math
import re
import statistics as stats
import sys
from collections import defaultdict
from pathlib import Path

from adapters import controls, exact_cells, rejection
from host import build_names, order, check_i9
from inputs import PINS, require, sha
from plan import BUDGETS, PRIMARY, rounds, arms, panels, schedule
from study import PAYLOAD, commands, freeze_check, machine_files, validate_row


def lines(path):
    with gzip.open(path, "rt") as f:
        for line in f:
            yield json.loads(line)


def valid_digest(s):
    return isinstance(s, str) and len(s) == 64 and all(c in "abcdef0123456789" for c in s)


def verify(dest):
    freeze_check()
    require(not (dest / "INVALID.json").exists(), "invalid attempt")
    complete = json.loads((dest / "complete.json").read_text())
    require(complete["hashes"] == {f: sha(dest / f) for f in PAYLOAD}, "corrupt bundle")
    require(0 < complete["seconds"] <= 2700, "duration")
    manifest = json.loads((dest / PAYLOAD[0]).read_text())
    require(re.fullmatch("[0-9a-f]{40}", manifest["commit"]), "missing revision")
    machine = manifest["host"]
    profile = machine["profile"]
    require(
        manifest["machinery"] == machine_files() and manifest["inputs"] == PINS, "freeze mismatch"
    )
    require(manifest["commands"] == commands(profile), "command drift")
    build = manifest["build"]
    require(set(build) == set(build_names()) and all(map(valid_digest, build.values())), "build")
    require(all(build[k] == manifest["machinery"][k] for k in build if "/" not in k), "sources")
    topology = {int(k): v for k, v in machine["topology"].items()}
    require(
        machine["cpus"] == order(topology) and len(topology) >= max(BUDGETS[profile]), "CPU set"
    )
    if profile == "i9":
        check_i9(machine["model"], topology, machine["quota"], machine["hypervisor"])
    seen = {}
    pre = []
    for c, r in zip(exact_cells(profile), lines(dest / PAYLOAD[1]), strict=True):
        validate_row(c, r, True)
        pre.append(r["host"])
        seen[c["corpus"], c["cpus"], c["mode"], c["arm"]] = r["threads_seen"]
    faults = (
        {**cell, "fault": fault}
        for fault in ("crc", "isize", "short")
        for cell in controls(profile)
    )
    for c, r in zip(faults, lines(dest / PAYLOAD[2]), strict=True):
        require(all(r[k] == v for k, v in c.items()), "negative control order")
        rejection(r)
        pre.append(r["host"])
    samples = defaultdict(list)
    states = [manifest["initial"], complete["final"]]
    span = others = 0
    for c, r in zip(schedule(profile), lines(dest / PAYLOAD[3]), strict=True):
        validate_row(c, r, False)
        require(r["span_ns"] >= r["wall_ns"] and math.isfinite(r["other_s"]), "monitor")
        span += r["span_ns"] / 1e9
        others += r["other_s"]
        states.append(r["host"])
        samples[c["corpus"], c["cpus"], c["mode"], c["arm"]].append(r)
    require(span <= complete["seconds"], "duration mismatch")
    health = dict(outside=others / span, quality=False)
    if profile == "i9":
        require(
            len({r["throttle"] for r in states + pre}) == 1
            and all(0 < r["max_mc"] < 90000 and r["max_khz"] > 0 for r in states + pre),
            "thermal",
        )
        clocks = [r["max_khz"] for r in states]
        med = stats.median(clocks)
        stable = stats.mean(abs(v / med - 1) <= 0.1 for v in clocks)
        health.update(
            stable=stable,
            temperature=max(r["max_mc"] for r in states + pre) / 1000,
            quality=stable >= 0.90 and -0.1 <= others / span <= 1,
        )
    return machine, health, seen, samples


def ratio(times, base):
    # Reverse-order pairs form cycles. Never count calls or threads as replicates.
    logs = [math.log(a / b) for a, b in zip(times, base, strict=True)]
    cycles = [stats.mean(pair) for pair in zip(logs[::2], logs[1::2], strict=True)]
    mu = stats.mean(cycles)
    half = (
        {3: 4.302653, 6: 2.570582, 24: 2.068658}[len(cycles)]
        * stats.stdev(cycles)
        / math.sqrt(len(cycles))
    )
    return tuple(math.exp(v) for v in (mu, mu - half, mu + half))


def summarize(profile, seen, samples):
    for cell in panels(profile):
        name, n, mode = cell
        for fence in (
            ["call", "call+release"]
            if mode == "fresh"
            else ["process" if mode == "cli" else "call"]
        ):

            def durations(arm):
                return [
                    r["ns"] + (r["release_ns"] if fence == "call+release" else 0)
                    for r in samples[(*cell, arm)]
                ]

            ref = durations("repaired")
            _, lo, hi = ratio(durations("duplicate"), ref)
            for arm in arms(mode, n):
                rows = samples[(*cell, arm)]
                t = durations(arm)
                require(len(t) == rounds(profile, cell), "incomplete")
                point, lower, upper = ratio(t, ref)
                avg = stats.mean(t)
                yield dict(
                    corpus=name,
                    cpus=n,
                    mode=mode,
                    fence=fence,
                    arm=arm,
                    n=len(t),
                    mean_ms=avg / 1e6,
                    median_ms=stats.median(t) / 1e6,
                    cv=stats.stdev(t) / avg,
                    GB_s=PINS[name]["raw_bytes"] / avg,
                    compressed_GB_s=PINS[name]["gz_bytes"] / avg,
                    ratio=point,
                    lo=lower,
                    hi=upper,
                    aa_ok=lo >= 0.95 and hi <= 1.05,
                    cpu_ms=stats.mean(r["cpu_us"] for r in rows) / 1000
                    if fence != "call+release"
                    else None,
                    max_process_MiB=max(r["peak_kib"] for r in rows) / 1024,
                    tasks_seen=seen[(*cell, "repaired" if arm == "duplicate" else arm)],
                )


def decision(profile, health, rows):
    if profile == "local":
        return "VM diagnostic only. No physical verdict."
    primary = [
        r
        for r in rows
        if (r["corpus"], r["cpus"], r["mode"]) == PRIMARY and r["arm"].startswith("rapidgzip")
    ]
    require(len(primary) == 2, "primary")
    if not health["quality"] or not all(r["aa_ok"] for r in primary):
        return "INVALID quality. Withhold primary comparison."
    if all(r["lo"] > 1 for r in primary):
        return (
            "Repaired M3a took less time than both rapidgzip configurations in the primary panel."
        )
    if all(r["hi"] < 1 for r in primary):
        return (
            "Both rapidgzip configurations took less time than repaired M3a in the primary panel."
        )
    return "Primary comparison inconclusive."


def report(dest):
    machine, health, seen, samples = verify(dest)
    profile = machine["profile"]
    rows = list(summarize(profile, seen, samples))
    result = decision(profile, health, rows)
    if profile == "i9" and not health["quality"]:
        result += " All observations descriptive only."
    with (dest / "cells.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=rows[0], lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    text = [
        "# Single-member comparison",
        "",
        result,
        "",
        machine["model"],
        "",
        f"Profile {profile}. CPU order {machine['cpus']}. The reuse comparison warms one call, retains Rust scratch, and opens a new rapidgzip reader without an index. Stream is the corresponding first call. CLI includes full stdout delivery to a RAM file.",
        "",
        f"{len(seen)} exact checks, {3 * len(list(controls(profile)))} negative controls and {sum(map(len, samples.values()))} measured children.",
        f"Estimated outside load {health['outside']:.2f} CPUs across collection windows.",
    ]
    if profile == "i9":
        text.append(
            f"Peak sampled temperature {health['temperature']:.1f} °C. Clock coverage {health['stable']:.1%}. Primary is wd-256, 10 CPUs, reuse."
        )
    text += [
        "",
        "Each ratio divides arm time by repaired M3a time in the same panel. Above one favors repaired. The interval is paired over reversed cycles. A/A flags apply to the entire panel. Only the registered i9 primary supports a decision.",
        "",
        "GB/s uses decoded bytes over mean time. CPU excludes output release. Peak MiB includes process startup, input and validation with an inherited RSS floor. Tasks are sampled during validation. See cells.csv for dispersion, compressed rates and release-inclusive times.",
        "",
    ]
    for cell in panels(profile):
        group = [
            r
            for r in rows
            if (r["corpus"], r["cpus"], r["mode"]) == cell and r["fence"] != "call+release"
        ]
        text += [
            f"## {cell[0]} · {cell[1]} CPUs · {cell[2]}",
            "",
            "A/A within bounds"
            if group[0]["aa_ok"]
            else "**A/A outside bounds — descriptive only**",
            "",
            "|arm|GB/s|mean ms|ratio [95%]|CPU ms|peak MiB|tasks|",
            "|---|---:|---:|---:|---:|---:|---:|",
        ]
        for r in group:
            text.append(
                "|{arm}|{GB_s:.3f}|{mean_ms:.2f}|{ratio:.3f} [{lo:.3f}, {hi:.3f}]|{cpu_ms:.2f}|{max_process_MiB:.1f}|{tasks_seen}|".format(
                    **r
                )
            )
        text.append("")
    (dest / "report.md").write_text("\n".join(text))
    print(result)


if __name__ == "__main__":
    report(Path(sys.argv[1]))

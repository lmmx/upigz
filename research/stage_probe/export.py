"""Replay the raw receipt. None means unobserved. Never update the live price registry."""

import argparse
import csv
from collections import Counter, defaultdict
import gzip
import json
import math
from pathlib import Path
import statistics as stats

from build import FLAGS, HERE, PIN, need, scaling
from design import BLOCKS, EVENTS, EVENT_ORDER, arms, control, placements, plan, validate_labels
from intervals import read_trace, reduce_trace
from protocol import check_health, check_machine

BASE = {"identity.json", "stock-api", "stock-cli", "observed-api", "observed-cli", "checks.jsonl"}
TIMED = {"samples.jsonl.gz", "health.jsonl", "scheduler.json"}
CONTRACT = {"fresh": "fresh", "stream": "streaming", "cli": "cli"}
BOUNDARY = {
    "fresh": "decode to Vec return",
    "stream": "decode_to to return before flush",
    "cli": "parent launch through exit",
}


def verify(work):
    identity = json.loads((work / "identity.json").read_text())
    dry = identity["dry"]
    need(type(dry) is bool and identity["schema"] == "upigz-stage/v1", "receipt type")
    required = BASE if dry else BASE | TIMED | {"lscpu.txt"}
    need({p.name for p in work.iterdir()} == required | {"SHA256SUMS"}, "receipt files")
    sums = work / "SHA256SUMS"
    need(
        sums.read_text() == "".join(f"{scaling.digest(work / f)}  {f}\n" for f in sorted(required)),
        "manifest mismatch",
    )
    need(
        identity["pin"] == PIN
        and identity["events"] == json.loads(json.dumps(EVENTS))
        and identity["event_order"] == EVENT_ORDER,
        "measurement pin",
    )
    build = identity["build"]
    need(
        build["flags"] == FLAGS
        and build["rust"].split()[1] == PIN["rust"]
        and build["probe_lock"] == scaling.digest(HERE / "Cargo.lock"),
        "build drift",
    )
    with (work / "checks.jsonl").open() as checks:
        for arm, line in zip(arms(), checks, strict=True):
            row = json.loads(line)
            need(row["arm"] == list(arm) and row["sha256"] == PIN["decoded_sha256"], "output check")
            if not control(arm[3]):
                need(bool(row["labels"]) and row["boundaries"] >= 2, "empty dry trace")
    if not dry:
        head = scaling.output("git", "-C", HERE, "rev-parse", "HEAD")
        need(identity["head"] == head, "replay at the measurement commit")
        machine = identity["machine"]
        check_machine(machine, PIN)
        cores = {int(k): v for k, v in machine["core_map"].items()}
        need(machine["masks"] == placements(cores), "wrong CPU masks")
        cpu = machine["cpuinfo"]
        need(
            (cpu["vendor_id"], cpu["cpu family"], cpu["model"]) == ("GenuineIntel", "6", "165"),
            "wrong PMU",
        )
    return identity, scaling.digest(sums)


def observation(arm, row, machine, emit=None):
    track, _, mask, profile = arm
    elapsed = row["end"] - row["start"]
    need(0 < elapsed < 60_000_000_000 and row["child_cpu_ns"] > 0, "process clocks")
    need(row["affinity"] == machine["masks"][mask], "changed placement")
    need(("switches" in row) == (profile == "sched"), "scheduler record")
    out = dict(launch_ns=elapsed, child_cpu_ns=row["child_cpu_ns"])
    if track == "cli" and control(profile):
        need("trace" not in row, "wrong CLI binary")
    else:
        events = EVENTS.get(profile, {})
        parsed = read_trace(row["trace"], False, PIN["decoded_bytes"], events)
        validate_labels(parsed, arm)
        threads, caller, process = parsed
        points = threads[caller]["points"]
        need(row["start"] <= points[0][0] < points[-1][0] <= row["end"], "call containment")
        need(
            all(p[2] in row["affinity"] for v in threads.values() for p in v["points"]),
            "out-of-mask CPU",
        )
        out.update(
            call_ns=points[-1][0] - points[0][0],
            process_cpu_ns=process,
            before_call_ns=points[0][0] - row["start"],
            after_call_ns=row["end"] - points[-1][0],
        )
        if not control(profile):
            sched = None
            if profile == "sched":
                sched = {int(k): v for k, v in row["switches"].items()}
                need(sched.keys() == threads.keys(), "scheduler TID mismatch")
                need(
                    all(
                        cpu is None or cpu in row["affinity"]
                        for seq in sched.values()
                        for _, _, cpu in seq
                    ),
                    "out-of-mask scheduling",
                )
            cores = {int(k): v for k, v in machine["core_map"].items()}
            result = reduce_trace(parsed, events, sched, cores, emit)
            need(result.pop("wall_ns") == out["call_ns"], "call mismatch")
            out.update(result)
    out["contract_ns"] = elapsed if track == "cli" else out["call_ns"]
    return out


def replay(work, identity, writer=None):
    machine = identity["machine"]
    unavailable = json.loads((work / "scheduler.json").read_text())["unavailable"]
    cells = defaultdict(list)
    with (
        gzip.open(work / "samples.jsonl.gz", "rt") as samples,
        (work / "health.jsonl").open() as health,
    ):
        first = json.loads(next(health))
        check_health([first], preflight=True)
        last_end = 0
        for key, sample, telemetry in zip(plan(), samples, health, strict=True):
            h, row = json.loads(telemetry), json.loads(sample)
            check_health([h], preflight=True)
            need(all(h[k] == first[k] for k in ("throttles", "governors")), "health drift")
            need(row.pop("key") == list(key), "unexpected arm or order")
            if key[-1] == "sched" and unavailable:
                need(row == {"unavailable": unavailable}, "scheduler availability changed")
                continue
            need(row["start"] >= last_end, "overlapping launches")
            last_end = row["end"]

            def emit(span, key=key):
                writer.writerow([*key, *span])

            result = observation(key[2:], row, machine, emit if writer and key[0] else None)
            if key[0]:
                cells[key[2:]].append(result)
    return cells, unavailable


def interval(values, log=False):
    """Six independent units assumed for descriptive t intervals, two directions per unit."""
    need(BLOCKS == 6 and len(values) == 2 * BLOCKS, "incomplete mirrors")
    scale = math.log if log else float
    back = math.exp if log else float
    means = [(scale(x) + scale(y)) / 2 for x, y in zip(values[::2], values[1::2], strict=True)]
    mean = stats.mean(means)
    h = 2.5705818366 * stats.stdev(means) / math.sqrt(BLOCKS)
    return [back(v) for v in (mean, mean - h, mean + h)]


def compare(rows, base):
    pairs = [(a["contract_ns"], b["contract_ns"]) for a, b in zip(rows, base, strict=True)]
    ratio = interval([a / b for a, b in pairs], True)
    result = dict(
        ratio=ratio,
        delta_ns=interval([a - b for a, b in pairs]),
        within_5pct=ratio[1] >= 0.95 and ratio[2] <= 1.05,
    )
    if "call_ns" in base[0]:
        result["call_ratio"] = interval(
            [a["call_ns"] / b["call_ns"] for a, b in zip(rows, base, strict=True)], True
        )
        result["delta_process_cpu_ns"] = interval(
            [a["process_cpu_ns"] - b["process_cpu_ns"] for a, b in zip(rows, base, strict=True)]
        )
    return result


def exposure(rows, sham):
    def dose(row):
        return sum(v["thread_ns"] for k, v in row["stages"].items() if k.endswith("/dose"))

    added = [dose(a) - dose(b) for a, b in zip(rows, sham, strict=True)]
    delta = [a["call_ns"] - b["call_ns"] for a, b in zip(rows, sham, strict=True)]
    return dict(
        delta_wall_ns=interval(delta),
        added_thread_ns=interval(added),
        wall_per_added_thread_ns=interval([x / d for x, d in zip(delta, added, strict=True)])
        if min(added) > 0
        else None,
    )


def name(arm):
    track, t, mask, profile = arm
    return f"{CONTRACT[track]}/{t}/{mask}/{profile}"


def average_maps(maps):
    # Absent stages in a complete invocation contribute no work. Unavailable
    # observations are dealt with before calling this function.
    return {k: stats.mean(m.get(k, 0) for m in maps) for k in sorted(set().union(*maps))}


def summarize(rows, profile):
    report = {key: interval([r[key] for r in rows]) for key in rows[0] if type(rows[0][key]) is int}
    report["gbps"] = interval([PIN["decoded_bytes"] / r["contract_ns"] for r in rows], True)
    if control(profile):
        return report
    avail = sum((r["availability"] for r in rows), Counter())
    report["thread_group_status"] = dict(avail)
    group_ok = sum(r["full_group"] for r in rows)
    if profile in EVENTS:
        report["complete_groups"] = [group_ok, len(rows)]
    for key in ("wall_partition_ns", "running_width_ns"):
        if key in rows[0]:
            report[key] = average_maps([r[key] for r in rows])
    stages = sorted(set().union(*(r["stages"] for r in rows)))
    report["mean_per_call"] = {}
    for stage in stages:
        totals = average_maps([r["stages"].get(stage, {}) for r in rows])
        if group_ok != len(rows):
            for event in EVENTS.get(profile, {}):
                totals[event] = None
        report["mean_per_call"][stage] = totals
    return report


def readout(cells, identity, fingerprint, unavailable):
    scopes, measurements, changes, gaps = {}, {}, {}, []
    tracks = {key: [] for key in CONTRACT.values()}
    aa_ok = True
    for arm in arms():
        track, t, mask, profile = arm
        key = name(arm)
        scopes[key] = dict(
            id=key,
            label=key,
            machine=PIN["cpu"],
            corpus="wd-256",
            route=CONTRACT[track],
            workers=t,
            placement=mask,
            build=FLAGS,
            timing_boundary=BOUNDARY[track],
            decoder_version=PIN["version"],
            decoder_commit=PIN["source"],
            trace_identity=profile,
            measurement_identity=fingerprint,
        )
        if profile == "sched" and unavailable:
            gaps.append(
                dict(
                    id=key,
                    scope=key,
                    missing_item="scheduler",
                    status="unmeasured",
                    reason=unavailable,
                )
            )
            continue
        rows = cells[arm]
        summary = summarize(rows, profile)
        measurements[key] = summary
        if profile in EVENTS and summary["complete_groups"][0] != len(rows):
            gaps.append(
                dict(
                    id=key,
                    scope=key,
                    missing_item=profile,
                    status="unmeasured",
                    reason="incomplete group coverage, see thread_group_status",
                )
            )
        base = cells[track, t, mask, "stock"]
        change = {}
        if profile == "stock" and mask == "all":
            tracks[CONTRACT[track]].append(dict(threads=t, gbps=summary["gbps"]))
        if profile != "stock":
            change["vs_stock"] = compare(rows, base)
        if profile == "duplicate":
            _, lo, hi = change["vs_stock"]["ratio"]
            change["aa_ok"] = lo >= 0.95 and hi <= 1.05
            aa_ok &= change["aa_ok"]
        if profile in EVENTS or profile == "sched":
            baseline = "coarse" if profile.startswith("coarse") else "clock"
            change["vs_" + baseline] = compare(rows, cells[track, t, mask, baseline])
        if mask == "paired":
            change["vs_spread"] = compare(rows, cells[track, t, "spread", profile])
        if "-" in profile and not profile.endswith("-0"):
            sham = profile.split("-")[0] + "-0"
            change["vs_sham"] = exposure(rows, cells[track, t, mask, sham])
        if change:
            changes[key] = change
    # Same track names, units and point triples as performance_model.anchor().
    # A separate experiment. Never write it to release_curves or install prices.
    return dict(
        schema="perf-model-readout/v1",
        project=dict(
            name="upigz",
            repo="https://github.com/lmmx/upigz",
            subject="stage diagnostics",
            current_version=PIN["version"],
            current_commit=PIN["source"],
            inputs_digest=fingerprint,
        ),
        scopes=scopes,
        model_revisions=[],
        evaluations=[],
        resource_counts={},
        projections={},
        machine_observations=dict(stage_measurements=measurements),
        provenance=dict(
            target_version=PIN["version"],
            target_commit=PIN["source"],
            price_entries=[],
            missing_coverage=gaps,
            historical_snapshots=[],
        ),
        source_lineage=[
            dict(
                section="machine_observations",
                field="stage_measurements",
                source_path="samples.jsonl.gz",
                command="python3 research/stage_probe/export.py RECEIPT",
            )
        ],
        extensions=dict(
            identity=identity,
            paired=changes,
            aa_ok=aa_ok,
            diagnostic_only=True,
            calibration_tracks=tracks if aa_ok else None,
        ),
    )


def export(work, intervals=None):
    identity, fingerprint = verify(work)
    if identity["dry"]:
        need(intervals is None, "dry checks have no scheduler data")
        checks = [json.loads(s) for s in (work / "checks.jsonl").read_text().splitlines()]
        return dict(
            dry=True,
            checks=len(checks),
            manifest=fingerprint,
            measurements=None,
            boundary_counts={name(c["arm"]): c["boundaries"] for c in checks},
        )
    if intervals is None:
        cells, missing = replay(work, identity)
    else:
        need(work.resolve() not in intervals.resolve().parents, "write outside the receipt")
        with gzip.open(intervals, "xt", newline="") as handle:
            writer = csv.writer(handle)
            writer.writerow(
                "block reverse track threads mask profile tid role stage start_ns end_ns state cpu".split()
            )
            cells, missing = replay(work, identity, writer)
    return readout(cells, identity, fingerprint, missing)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--intervals", type=Path, help="optional new .csv.gz outside receipt")
    args = parser.parse_args()
    print(json.dumps(export(args.work, args.intervals), indent=2, allow_nan=False))

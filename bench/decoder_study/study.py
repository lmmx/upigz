#!/usr/bin/env python3
"""Local collection only. Never modifies queues, refs or remote state."""

import argparse
import datetime
import gzip
import json
import os
import shutil
import time
from pathlib import Path

from adapters import exact_cells, negatives, run_one
from host import busy, host, output, receipt, sensors
from inputs import HERE, PINS, prepare, require, sha
from plan import BUDGETS, command, schedule

PAYLOAD = (
    "manifest.json",
    "validation.jsonl.gz",
    "negative.jsonl.gz",
    "samples.jsonl.gz",
    "build.log.gz",
)


def stamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def write(path, obj):
    path.write_text(json.dumps(obj, indent=2, sort_keys=True) + "\n")


def machine_files():
    paths = [
        p
        for p in HERE.iterdir()
        if p.suffix in (".rs", ".cpp", ".sh", ".lock", ".toml", ".py", ".json")
        or p.name == "PROTOCOL.md"
    ]
    return {p.name: sha(p) for p in sorted(paths)}


def freeze_check():
    require(machine_files() == json.loads((HERE / "freeze.sha256").read_text()), "study drift")


def commands(profile):
    return [
        {
            **c,
            "argv": command(
                c["arm"],
                c["mode"],
                c["cpus"],
                PINS[c["corpus"]]["file"],
                PINS[c["corpus"]]["raw_bytes"],
            ),
        }
        for c in exact_cells(profile)
    ]


def collect(profile, dest):
    freeze_check()
    machine = host(profile)
    cpus = machine["cpus"]
    require(
        not output("git", "status", "--porcelain", "--", "."), "commit study changes before running"
    )
    build = receipt()
    prepare(False)
    start = time.monotonic()
    initial = sensors(profile)
    manifest = dict(
        host=machine,
        commit=output("git", "rev-parse", "HEAD"),
        machinery=machine_files(),
        build=build,
        inputs=PINS,
        commands=commands(profile),
        start=stamp(),
        initial=initial,
    )
    write(dest / "manifest.json", manifest)
    with (HERE / "target/build.log").open("rb") as f, gzip.open(dest / "build.log.gz", "wb") as g:
        shutil.copyfileobj(f, g)

    def save(name, rows):
        with gzip.open(dest / name, "wt", compresslevel=6) as f:
            for i, row in enumerate(rows, 1):
                require(time.monotonic() - start < 2700, "45 minute cap")
                if i % 50 == 0:
                    print(name, i, round(time.monotonic() - start, 1), "s", flush=True)
                f.write(json.dumps(row, separators=(",", ":")) + "\n")
                f.flush()

    def check():
        state = sensors(profile)
        require(state.get("throttle") == initial.get("throttle"), "CPU throttled")
        return state

    def validation():
        for c in exact_cells(profile):
            state = check()
            r = run_one(c, cpus, True)
            validate_row(c, r, True)
            yield {**r, "host": state}

    def measured():
        for c in schedule(profile):
            state = check()
            before = busy()
            clock = time.monotonic_ns()
            own = time.process_time_ns()
            row = run_one(c, cpus)
            parent = time.process_time_ns() - own
            span = time.monotonic_ns() - clock
            others = busy() - before - (row["process_us"] * 1000 + parent) / 1e9
            validate_row(c, row, False)
            yield {**row, "host": state, "span_ns": span, "other_s": round(others, 6)}

    save(PAYLOAD[1], validation())
    save(PAYLOAD[2], negatives(profile, cpus, dest, check))
    check()
    require(receipt() == build, "changed build")
    save(PAYLOAD[3], measured())
    final = check()
    require(time.monotonic() - start < 2700, "time limit")
    freeze_check()
    require(receipt() == build and host(profile)["cpus"] == cpus, "changed host or build")
    prepare(False)
    require(time.monotonic() - start < 2700, "time limit")
    write(
        dest / "complete.json",
        dict(
            end=stamp(),
            seconds=time.monotonic() - start,
            final=final,
            hashes={n: sha(dest / n) for n in PAYLOAD},
        ),
    )


def validate_row(c, r, observe):
    pin = PINS[c["corpus"]]
    require(all(r[k] == v for k, v in c.items()), "schedule mismatch")
    for k in (
        "status",
        "ns",
        "cpu_us",
        "release_ns",
        "chunks",
        "bytes",
        "stdout_bytes",
        "wall_ns",
        "process_us",
        "peak_kib",
        "threads_seen",
    ):
        require(type(r[k]) is int and r[k] >= 0, k)
    require(
        r["status"] == 0
        and r["sha256"] == pin["raw_sha256"]
        and r["stdout_bytes"] == r["bytes"] == pin["raw_bytes"],
        "invalid output",
    )
    require(
        0 < r["ns"] <= r["wall_ns"] <= 30_000_000_000
        and 0 < r["cpu_us"] <= r["process_us"] + 10
        and r["peak_kib"] > 0,
        "invalid time/resource",
    )
    require(1000 * r["process_us"] <= c["cpus"] * r["wall_ns"] + 2_000_000, "impossible CPU budget")
    require(not r["threads_seen"] or observe, "observer in timing")
    require(
        (r["release_ns"] > 0) == (c["mode"] == "fresh")
        and r["ns"] + r["release_ns"] <= r["wall_ns"],
        "release",
    )
    if c["mode"] == "cli":
        require(r["ns"] == r["wall_ns"] and r["cpu_us"] == r["process_us"], "CLI fence")
    elif c["arm"] in ("repaired", "duplicate", "w3", "w3-256"):
        require(r["chunks"] >= 2, "single chunk fallback")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("profile", choices=BUDGETS)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    if args.profile == "i9":
        require(
            os.environ.get("UPIGZ_AUTHORIZED_I9") == sha(HERE / "freeze.sha256"),
            "requires separate owner authorization for this exact freeze",
        )
    dest = args.directory.resolve()
    require(not dest.exists(), "output exists")
    require(
        HERE not in dest.parents or HERE / "target" in dest.parents,
        "use a fresh directory under target or outside the study",
    )
    dest.mkdir(parents=True, exist_ok=False)
    try:
        collect(args.profile, dest)
    except Exception as exc:
        if dest.exists() and not (dest / "complete.json").exists():
            write(dest / "INVALID.json", dict(error=str(exc), at=stamp()))
        raise
    from report import report

    report(dest)


if __name__ == "__main__":
    main()

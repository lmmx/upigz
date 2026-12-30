"""Release scaling v1. Shared by the workstation and the evidence reader."""

import hashlib
import json
import math
import statistics
import shlex
from pathlib import Path

HERE = Path(__file__).resolve().parent
SERIES = json.loads((HERE / "series.json").read_text())
TRACKS = ("fresh", "cli", "stream")
BLOCKS = 16
BINS = ("upigz", "upigz-api", "libdeflate-gzip", "libdeflate-api")


MANIFEST = (
    *BINS,
    "identity.json",
    "checks.jsonl",
    "samples.jsonl",
    "health.jsonl",
    "report.json",
    "inputs.txt",
    "build.txt",
    "lscpu.txt",
    "compile_commands.json",
)


def check_flags(commands):
    files = {Path(c["file"]).name for c in commands}
    need({"gzip_decompress.c", "deflate_decompress.c", "gzip.c"} <= files, "missing C builds")
    for c in commands:
        flags = shlex.split(c["command"])
        relevant = [x for x in flags if x.startswith(("-march=", "-O"))]
        need(
            relevant == ["-march=x86-64-v3", "-O2"] and "-DNDEBUG" in flags,
            "wrong libdeflate build flags",
        )


def need(ok, why):
    if not ok:
        raise ValueError(why)


def pin(version):
    matches = [r for r in SERIES["releases"] if r["version"] == version]
    need(len(matches) == 1, "unknown or duplicate version")
    return {
        **{k: v for k, v in SERIES.items() if k != "releases"},
        **{k: v for k, v in matches[0].items() if k != "receipt"},
    }


def arms():
    for track in TRACKS:
        if track != "stream":
            yield track, "libdeflate", 1
        for t in SERIES["threads"]:
            yield track, "upigz", t
        yield track, "duplicate", 10


def plan():
    # Fixed shuffles independent of Python's PRNG. Round 0 warms every arm.
    for b in range(BLOCKS + 1):
        order = sorted(arms(), key=lambda a: hashlib.sha256(f"v1/{b}/{a}".encode()).digest())
        for i, group in enumerate([order, order[::-1]] if b else [order]):
            for track, arm, t in group:
                yield (2 * b - 1 + i if b else 0), track, arm, t


def interval(values):
    # Each independent observation is the mean of two mirrored log rates.
    logs = [math.log(v) for v in values]
    blocks = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    m = statistics.mean(blocks)
    h = 2.13145 * statistics.stdev(blocks) / math.sqrt(BLOCKS)  # t(.975, 15)
    return [math.exp(x) for x in (m, m - h, m + h)]


def score(rows):
    expected = list(plan())
    need(len(rows) == len(expected), "incomplete run")
    times = {a: [] for a in arms()}
    for row, key in zip(rows, expected):
        need(row[:4] == list(key), "wrong round, arm or order")
        ns = row[4]
        need(len(row) == 5 and type(ns) is int and 0 < ns < 60_000_000_000, "bad clock")
        if key[0]:
            times[key[1:]].append(ns)

    result = {}
    for track in TRACKS:
        control = times[track, "upigz", 10]
        repeat = times[track, "duplicate", 10]
        aa = interval([x / y for x, y in zip(control, repeat)])
        need(aa[1] >= 0.95 and aa[2] <= 1.05, f"{track} A/A outside 5%: {aa}")
        ref = times.get((track, "libdeflate", 1))
        points = []
        for t in SERIES["threads"]:
            ns = times[track, "upigz", t]
            points.append(
                {
                    "threads": t,
                    "gbps": interval([SERIES["decoded_bytes"] / x for x in ns]),
                    "relative": interval([x / y for x, y in zip(ref, ns)]) if ref else None,
                }
            )
        result[track] = {
            "aa": aa,
            "baseline": interval([SERIES["decoded_bytes"] / x for x in ref]) if ref else None,
            "points": points,
        }
    return result


def check_machine(m, p):
    need(
        m["host"] == p["host"]
        and m["cpu"] == p["cpu"]
        and m["virtual"] is False
        and m["quota"] == []
        and (m["cores"], m["logical"], m["sockets"]) == (10, 20, 1)
        and m["affinity"] == list(range(20)),
        "wrong workstation, topology or placement",
    )


def check_health(records, preflight=False):
    need(len(records) == (1 if preflight else 1 + len(list(plan()))), "missing telemetry")
    first = records[0]
    need(len(first["throttles"]) == 20 and len(first["governors"]) == 1, "missing sensors")
    for r in records:
        need(
            0 < r["temp_mc"] < 90000
            and r["throttles"] == first["throttles"]
            and r["quota"] == []
            and len(r["khz"]) == 20
            and min(r["khz"]) > 0
            and r["governors"] == first["governors"],
            "thermal or governor gate",
        )

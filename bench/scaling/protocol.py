"""Release scaling v2. Shared by the workstation and the evidence reader."""

import hashlib
import json
import math
import statistics
import shlex
from pathlib import Path

HERE = Path(__file__).resolve().parent
SERIES = json.loads((HERE / "series.json").read_text())
BLOCKS_PER_BATCH = {"fresh": 1, "cli": 2, "stream": 4}
TRACKS = tuple(BLOCKS_PER_BATCH)
BATCHES = 56
# Two-sided 95% Student t critical values, indexed by sample size (df = n - 1).
T975 = {56: 2.0040447833, 112: 1.9815667571, 224: 1.9706589609}
BINS = ("upigz", "upigz-api", "libdeflate-gzip", "libdeflate-api")


MANIFEST = (
    *BINS,
    "commits.txt",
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
    need(SERIES["protocol"] == "wd256-i9-v2", "unknown scaling protocol")
    matches = [r for r in SERIES["releases"] if r["version"] == version]
    need(len(matches) == 1, "unknown or duplicate version")
    return {
        **{k: v for k, v in SERIES.items() if k != "releases"},
        **{k: v for k, v in matches[0].items() if k != "receipt"},
    }


def recipe(version):
    return "bench-i9-release-" + version.replace(".", "-") + "-v2"


def arms():
    for track in TRACKS:
        if track != "stream":
            yield track, "libdeflate", 1
        for t in SERIES["threads"]:
            yield track, "upigz", t
        yield track, "duplicate", 10


def plan():
    # Rotate the extra tracks through all four block positions in each cycle
    # of four batches. Each active track always brings its entire grid.
    def order(block, active):
        return sorted(
            (a for a in arms() if a[0] in active),
            key=lambda a: hashlib.sha256(f"v2/{block}/{a}".encode()).digest(),
        )

    for key in order(0, TRACKS):
        yield (0, *key)
    for batch in range(BATCHES):
        for slot in range(4):
            phase = (slot - batch) % 4
            active = ["stream"]
            if phase == 0:
                active.append("fresh")
            elif phase in (1, 3):
                active.append("cli")
            b = 4 * batch + slot + 1
            shuffled = order(b, active)
            for key in shuffled:
                yield (2 * b - 1, *key)
            for key in reversed(shuffled):
                yield (2 * b, *key)


def half_width(values):
    n = len(values)
    return T975[n] * statistics.stdev(values) / math.sqrt(n)


def interval(track, values):
    # Average mirror pairs, then guard against short-range dependence with
    # consecutive batch means. Grouping can only widen the original interval.
    size = BLOCKS_PER_BATCH[track]
    need(len(values) == 2 * BATCHES * size, "wrong track sample count")
    logs = [math.log(v) for v in values]
    blocks = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    batches = [statistics.mean(blocks[i : i + size]) for i in range(0, len(blocks), size)]
    m = statistics.mean(blocks)
    h = max(half_width(blocks), half_width(batches))
    return [math.exp(x) for x in (m, m - h, m + h)]


def score(rows):
    expected = list(plan())
    need(len(rows) == len(expected), "incomplete run")
    times = {a: [] for a in arms()}
    for row, key in zip(rows, expected):
        need(
            len(row) == 5 and type(row[0]) is int and type(row[3]) is int and row[:4] == list(key),
            "wrong round, arm or order",
        )
        ns = row[4]
        need(type(ns) is int and 0 < ns < 60_000_000_000, "bad clock")
        if key[0]:
            times[key[1:]].append(ns)

    result = {}
    for track in TRACKS:
        control = times[track, "upigz", 10]
        repeat = times[track, "duplicate", 10]
        aa = interval(track, [x / y for x, y in zip(control, repeat)])
        need(aa[1] >= 0.95 and aa[2] <= 1.05, f"{track} A/A outside 5%: {aa}")
        ref = times.get((track, "libdeflate", 1))
        points = []
        for t in SERIES["threads"]:
            ns = times[track, "upigz", t]
            points.append(
                {
                    "threads": t,
                    "gbps": interval(track, [SERIES["decoded_bytes"] / x for x in ns]),
                    "relative": interval(track, [x / y for x, y in zip(ref, ns)]) if ref else None,
                }
            )
        result[track] = {
            "aa": aa,
            "baseline": interval(track, [SERIES["decoded_bytes"] / x for x in ref])
            if ref
            else None,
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

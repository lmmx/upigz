"""Prospective physical i9 qualification protocol for upigz 0.1.2 candidate vs released 0.1.1.

Shared by the workstation runner (run.py) and any offline evidence replayer.
"""

import hashlib
import json
import math
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
RECIPE = "bench-i9-qual-0-1-2"

# (file, contract, threads, aa_thread, pairs, batch)
STEPS = (
    ("wd-256", "stream", (1, 4, 10, 20), 10, 48, 4),
    ("wd-256", "fresh", (1, 4, 10, 20), 10, 24, 2),
    ("wd-256", "cli", (1, 4, 10, 20), 10, 32, 2),
    ("silesia", "stream", (1, 4, 10, 20), 10, 48, 4),
    ("silesia", "fresh", (1, 4, 10, 20), 10, 24, 2),
    ("silesia", "cli", (1, 4, 10, 20), 10, 32, 2),
    ("sync-500k", "stream", (1, 4), 1, 24, 2),
    ("sync-500k", "pipe", (1, 4), 1, 16, 2),
)

# Exact two-sided 95% Student-t critical values indexed by sample size n (df = n - 1).
T975 = {
    8: 2.3646242516,
    12: 2.2009851601,
    16: 2.1314495456,
    24: 2.0686576104,
    32: 2.0395134464,
    48: 2.0117405137,
}

CORPORA = {
    "wd-256": {
        "class": "primary",
        "gzip_bytes": 40095641,
        "gzip_sha256": "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13",
        "decoded_bytes": 268385295,
        "decoded_sha256": "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
    },
    "silesia": {
        "class": "secondary",
        "gzip_bytes": 68238516,
        "gzip_sha256": "61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5",
        "decoded_bytes": 211957760,
        "decoded_sha256": "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d",
    },
    "sync-500k": {
        "class": "targeted",
        "gzip_bytes": 8000052,
        "gzip_sha256": "ce27e0adacad2e2970ba4932b3b9eeccb8b3fb046feb76b774ac772584c11904",
        "decoded_bytes": 21000000,
        "decoded_sha256": "37a8fefc6e14c48b89bfb08a128d2902252b07050f423f2e49d0744af6ff64d0",
    },
}

BASELINE = {
    "version": "0.1.1",
    "source": "365763eb7b484ab7239fb00c65b6e6e394928451",
    "crate_sha256": "256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e",
    "url": "https://static.crates.io/crates/upigz/upigz-0.1.1.crate",
}

MACHINE = {
    "host": "louis-3xs",
    "cpu": "Intel(R) Core(TM) i9-10900K CPU @ 3.70GHz",
    "rust": "1.99.1",
}

BINS = ("upigz-base", "upigz-api-base", "upigz-cand", "upigz-api-cand", "launch")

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
)


def need(ok, why):
    if not ok:
        raise ValueError(why)


def load_pin():
    pin_path = HERE / "pin.json"
    return json.loads(pin_path.read_text())


def step_arms(threads, aa_thread):
    """All arms timed in each round of a (file, contract) step."""
    out = []
    for arm in ("base", "cand"):
        for t in threads:
            out.append((arm, t))
    out.append(("dup", aa_thread))
    return tuple(out)


def step_plan(file_name, contract, threads, aa_thread, pairs):
    """Yield (round_idx, arm, threads) for one (file, contract) step: round 0 warmup + mirrored pairs."""
    arms = step_arms(threads, aa_thread)

    def ordered(block):
        return sorted(
            arms,
            key=lambda a: hashlib.sha256(
                f"qual-0.1.2/{file_name}/{contract}/{block}/{a[0]}/{a[1]}".encode()
            ).digest(),
        )

    for arm, t in ordered(0):
        yield (0, arm, t)
    for p in range(1, pairs + 1):
        fwd = ordered(p)
        for arm, t in fwd:
            yield (2 * p - 1, arm, t)
        for arm, t in reversed(fwd):
            yield (2 * p, arm, t)


def full_plan():
    """Yield (file, contract, round_idx, arm, threads) across all 8 steps in run order."""
    for file_name, contract, threads, aa_thread, pairs, _batch in STEPS:
        for r, arm, t in step_plan(file_name, contract, threads, aa_thread, pairs):
            yield (file_name, contract, r, arm, t)


def half_width(values):
    n = len(values)
    need(n in T975, f"unsupported sample size {n}")
    return T975[n] * statistics.stdev(values) / math.sqrt(n)


def interval(values, batch):
    """Geometric mean and conservative 95% Student-t CI over mirrored pairs and consecutive batch means."""
    need(len(values) % 2 == 0 and len(values) > 0, "values must be non-empty mirrored pairs")
    logs = [math.log(v) for v in values]
    pairs = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    need(len(pairs) % batch == 0, "pair count not divisible by batch")
    batches = [statistics.mean(pairs[i : i + batch]) for i in range(0, len(pairs), batch)]
    mean = statistics.mean(pairs)
    hw = max(half_width(pairs), half_width(batches))
    return [math.exp(x) for x in (mean, mean - hw, mean + hw)]


def score(rows, write_counts=None):
    """Score complete sample rows and evaluate pre-registered validity and adoption gates.

    Each row is [file, contract, round, arm, threads, ns, cpu_ns, rss_kib].
    write_counts, when provided, is {"base": int, "cand": int} for sync-500k:stream:1t.
    """
    expected = list(full_plan())
    need(len(rows) == len(expected), f"incomplete run: {len(rows)} vs {len(expected)}")
    data = {
        (f, c): {a: [] for a in step_arms(threads, aa_t)} for f, c, threads, aa_t, _, _ in STEPS
    }

    for row, key in zip(rows, expected):
        need(
            len(row) == 8
            and row[:5] == list(key)
            and all(type(x) is int for x in row[5:])
            and 0 < row[5] < 120_000_000_000
            and row[6] >= 0
            and row[7] > 0,
            f"bad row {row!r} (expected {key!r})",
        )
        file_name, contract, rnd, arm, threads = key
        if rnd > 0:
            data[(file_name, contract)][(arm, threads)].append((row[5], row[6], row[7]))

    cells = {}
    aa_controls = {}
    aa_failures = []

    for file_name, contract, threads, aa_thread, pairs, batch in STEPS:
        size = CORPORA[file_name]["decoded_bytes"]
        bucket = data[(file_name, contract)]
        base_aa = bucket[("base", aa_thread)]
        dup_aa = bucket[("dup", aa_thread)]
        need(len(base_aa) == 2 * pairs and len(dup_aa) == 2 * pairs, "wrong pair count")
        aa = interval([b[0] / d[0] for b, d in zip(base_aa, dup_aa)], batch)
        aa_ok = aa[1] >= 0.95 and aa[2] <= 1.05
        aa_controls[f"{file_name}:{contract}"] = {
            "threads": aa_thread,
            "aa": aa,
            "ok": aa_ok,
        }
        if not aa_ok:
            aa_failures.append(f"{file_name}:{contract} ({aa[1]:.4f}..{aa[2]:.4f})")

        step_cells = []
        for t in threads:
            b_rows = bucket[("base", t)]
            c_rows = bucket[("cand", t)]
            b_ns = [x[0] for x in b_rows]
            c_ns = [x[0] for x in c_rows]
            ratio = interval([c / b for c, b in zip(c_ns, b_ns)], batch)
            speedup = [1.0 / ratio[0], 1.0 / ratio[2], 1.0 / ratio[1]]
            b_gbps = interval([size / x for x in b_ns], batch)
            c_gbps = interval([size / x for x in c_ns], batch)
            b_cpus = sum(x[1] for x in b_rows) / sum(b_ns)
            c_cpus = sum(x[1] for x in c_rows) / sum(c_ns)
            b_rss_med = statistics.median(x[2] for x in b_rows)
            c_rss_med = statistics.median(x[2] for x in c_rows)
            b_rss_max = max(x[2] for x in b_rows)
            c_rss_max = max(x[2] for x in c_rows)
            step_cells.append(
                {
                    "file": file_name,
                    "class": CORPORA[file_name]["class"],
                    "contract": contract,
                    "threads": t,
                    "ratio": ratio,
                    "speedup": speedup,
                    "base_gbps": b_gbps,
                    "cand_gbps": c_gbps,
                    "base_cpus": b_cpus,
                    "cand_cpus": c_cpus,
                    "base_rss_med_mib": b_rss_med / 1024.0,
                    "cand_rss_med_mib": c_rss_med / 1024.0,
                    "base_rss_max_mib": b_rss_max / 1024.0,
                    "cand_rss_max_mib": c_rss_max / 1024.0,
                    "rss_ratio": c_rss_med / b_rss_med,
                    "rss_delta_mib": (c_rss_med - b_rss_med) / 1024.0,
                }
            )
        cells[f"{file_name}:{contract}"] = step_cells

    if aa_failures:
        return {
            "valid": False,
            "adopted": False,
            "verdict": f"INVALID (A/A): {', '.join(aa_failures)}",
            "aa": aa_controls,
            "write_counts": write_counts,
            "gates": {},
            "cells": cells,
        }

    by_key = {
        (c["file"], c["contract"], c["threads"]): c for group in cells.values() for c in group
    }

    # Gate 1: Targeted 0.1.1 defect-fix gain on sync-500k at 1T:
    # pipe >= 2.0x faster beyond noise (hi < 0.50), stream >= 25% faster beyond noise (hi < 0.80),
    # and decode_to callback count drops from 500,000 to <= 200 (161 exact).
    g1_problems = []
    for ct, bound in (("pipe", 0.50), ("stream", 0.80)):
        c = by_key[("sync-500k", ct, 1)]
        if not (c["ratio"][2] < bound):
            g1_problems.append(f"sync-500k:{ct}:1t hi={c['ratio'][2]:.4f} >= {bound}")
    if not isinstance(write_counts, dict):
        g1_problems.append("sync-500k write_counts missing")
    else:
        base_w = write_counts.get("base")
        cand_w = write_counts.get("cand")
        if type(base_w) is not int or base_w != 500_000:
            g1_problems.append(f"sync-500k base writes={base_w!r} != 500000")
        if type(cand_w) is not int or not (0 < cand_w <= 200):
            g1_problems.append(f"sync-500k cand writes={cand_w!r} not in 1..=200")

    # Gate 2: No primary loss on wd-256 at any contract or worker count (PERFORMANCE-POLICY.md §2 rule 2).
    g2_problems = []
    for ct in ("stream", "fresh", "cli"):
        for t in (1, 4, 10, 20):
            c = by_key[("wd-256", ct, t)]
            if c["ratio"][1] > 1.0 or c["ratio"][0] > 1.03:
                g2_problems.append(
                    f"wd-256:{ct}:{t}t ratio={c['ratio'][0]:.4f} [{c['ratio'][1]:.4f}, {c['ratio'][2]:.4f}]"
                )

    # Gate 3: Secondary bounded (PERFORMANCE-POLICY.md §2 rule 3):
    # silesia across all 12 cells and sync-500k at 4T point estimate <= 1.05.
    g3_problems = []
    for ct in ("stream", "fresh", "cli"):
        for t in (1, 4, 10, 20):
            cs = by_key[("silesia", ct, t)]
            if cs["ratio"][0] > 1.05:
                g3_problems.append(f"silesia:{ct}:{t}t ratio={cs['ratio'][0]:.4f} > 1.05")
    for ct in ("stream", "pipe"):
        cp = by_key[("sync-500k", ct, 4)]
        if cp["ratio"][0] > 1.05:
            g3_problems.append(f"sync-500k:{ct}:4t ratio={cp['ratio'][0]:.4f} > 1.05")

    # Gate 4: Memory bound (PERFORMANCE-POLICY.md §2 rule 4): peak RSS ratio <= 1.10 everywhere.
    g4_problems = []
    for (f, ct, t), c in by_key.items():
        if c["rss_ratio"] > 1.10:
            g4_problems.append(f"{f}:{ct}:{t}t rss_ratio={c['rss_ratio']:.4f} > 1.10")

    gates = {
        "sync_1t_gain": {"ok": not g1_problems, "problems": g1_problems},
        "primary_no_loss": {"ok": not g2_problems, "problems": g2_problems},
        "secondary_bounded": {"ok": not g3_problems, "problems": g3_problems},
        "memory_bound": {"ok": not g4_problems, "problems": g4_problems},
    }
    failed = [name for name, g in gates.items() if not g["ok"]]
    adopted = not failed
    verdict = "VALID: PASS" if adopted else f"VALID: FAIL ({', '.join(failed)})"
    return {
        "valid": True,
        "adopted": adopted,
        "verdict": verdict,
        "aa": aa_controls,
        "write_counts": write_counts,
        "gates": gates,
        "cells": cells,
    }


def check_machine(m):
    need(
        m["host"] == MACHINE["host"]
        and m["cpu"] == MACHINE["cpu"]
        and m["virtual"] is False
        and m["quota"] == []
        and (m["cores"], m["logical"], m["sockets"]) == (10, 20, 1)
        and m["affinity"] == list(range(20)),
        "wrong workstation, topology or placement",
    )


def check_health(records, preflight=False):
    if preflight:
        need(len(records) == 1, "missing preflight telemetry")
    else:
        need(len(records) == 1 + len(list(full_plan())), "missing telemetry")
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
            "thermal, throttle, quota or governor gate",
        )

"""Prospective physical i9 qualification protocol for upigz 0.1.4-v2 streaming candidate vs 0.1.3.

Shared by the workstation runner (run.py) and any offline evidence replayer.
"""

import hashlib
import json
import math
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
RECIPE = "bench-i9-qual-0-1-4-v2"

# (file, contract, threads, aa_thread, pairs, batch)
# Ordinary deployed Layout D is tested in `stream`, `cli`, and `fresh`.
# Diagnostic Layout J (32-byte JCC branch alignment control) is tested in `cli-jcc`.
STEPS = (
    ("wd-256", "stream", (1, 4, 10, 20), 10, 32, 2),
    ("silesia", "stream", (1, 4, 10, 20), 10, 32, 2),
    ("wd-256", "cli", (1, 4, 10, 20), 10, 32, 2),
    ("silesia", "cli", (1, 4, 10, 20), 10, 32, 2),
    ("wd-256", "cli-jcc", (1, 4, 10, 20), 10, 24, 2),
    ("silesia", "cli-jcc", (1, 4, 10, 20), 10, 24, 2),
    ("wd-256", "fresh", (1, 2, 4, 10, 20), 10, 24, 2),
    ("silesia", "fresh", (1, 2, 4, 10, 20), 10, 24, 2),
)

# Exact two-sided 95% Student-t critical values indexed by sample size n (df = n - 1).
T975 = {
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
}

BASELINE = {
    "version": "0.1.3",
    "source": "5da1c63d41af36b8a8ddac9334f08cb102606c7e",
    "crate_sha256": "171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6",
    "url": "https://static.crates.io/crates/upigz/upigz-0.1.3.crate",
}

MACHINE = {
    "host": "louis-3xs",
    "cpu": "Intel(R) Core(TM) i9-10900K CPU @ 3.70GHz",
    "rust": "1.99.1",
}

BINS = (
    "upigz-base",
    "upigz-api-base",
    "upigz-cand",
    "upigz-api-cand",
    "upigz-base-jcc",
    "upigz-cand-jcc",
    "launch",
)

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

# Pre-registered primary streaming peak RSS upper-CI thresholds on wd-256 (`stream` and `cli`):
# candidate must reduce peak RSS beyond noise by >= 18% at 4T, >= 12% at 10T, and >= 22% at 20T.
PRIMARY_RSS_UPPER = {
    4: 0.82,
    10: 0.88,
    20: 0.78,
}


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
                f"qual-0.1.4-v2/{file_name}/{contract}/{block}/{a[0]}/{a[1]}".encode()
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


def score(rows):
    """Score complete sample rows and evaluate pre-registered validity and adoption gates.

    Each row is [file, contract, round, arm, threads, call_ns, drop_ns, cpu_ns, rss_kib, minflt,
    rss_load_kib, rss_retained_kib, rss_after_drop_kib, load_ns, load_cpu_ns, teardown_ns,
    teardown_cpu_ns]. For `stream` and `fresh`, `cpu_ns` and `minflt` span the exact `[decode_start,
    decode_end]` call window; for `cli` and `cli-jcc`, `call_ns`, `cpu_ns`, and `minflt` span the
    exact whole-process interval and phase-detail fields are 0.
    """
    expected = list(full_plan())
    need(len(rows) == len(expected), f"incomplete run: {len(rows)} vs {len(expected)}")
    data = {
        (f, c): {a: [] for a in step_arms(threads, aa_t)} for f, c, threads, aa_t, _, _ in STEPS
    }

    for row, key in zip(rows, expected):
        need(
            len(row) == 17
            and row[:5] == list(key)
            and all(type(x) is int for x in row[5:])
            and 0 < row[5] <= row[6] < 120_000_000_000
            and row[7] >= 0
            and row[8] > 0
            and all(x >= 0 for x in row[9:]),
            f"bad row {row!r} (expected {key!r})",
        )
        file_name, contract, rnd, arm, threads = key
        if rnd > 0:
            data[(file_name, contract)][(arm, threads)].append(tuple(row[5:]))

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
            b_call = [x[0] for x in b_rows]
            c_call = [x[0] for x in c_rows]
            b_drop = [x[1] for x in b_rows]
            c_drop = [x[1] for x in c_rows]
            b_cpu = [x[2] for x in b_rows]
            c_cpu = [x[2] for x in c_rows]
            b_rss = [x[3] for x in b_rows]
            c_rss = [x[3] for x in c_rows]
            ratio = interval([c / b for c, b in zip(c_call, b_call)], batch)
            drop_ratio = interval([c / b for c, b in zip(c_drop, b_drop)], batch)
            cpu_ratio = (
                interval([c / b for c, b in zip(c_cpu, b_cpu)], batch)
                if min(b_cpu) > 0 and min(c_cpu) > 0
                else [1.0, 1.0, 1.0]
            )
            rss_ratio_ci = interval([c / b for c, b in zip(c_rss, b_rss)], batch)
            speedup = [1.0 / ratio[0], 1.0 / ratio[2], 1.0 / ratio[1]]
            b_gbps = interval([size / x for x in b_call], batch)
            c_gbps = interval([size / x for x in c_call], batch)
            b_cpus = sum(b_cpu) / sum(b_call)
            c_cpus = sum(c_cpu) / sum(c_call)
            b_rss_med = statistics.median(b_rss)
            c_rss_med = statistics.median(c_rss)
            b_rss_max = max(b_rss)
            c_rss_max = max(c_rss)
            b_flt_med = statistics.median(x[4] for x in b_rows)
            c_flt_med = statistics.median(x[4] for x in c_rows)
            b_load_rss = statistics.median(x[5] for x in b_rows)
            c_load_rss = statistics.median(x[5] for x in c_rows)
            b_ret_rss = statistics.median(x[6] for x in b_rows)
            c_ret_rss = statistics.median(x[6] for x in c_rows)
            b_after_drop = statistics.median(x[7] for x in b_rows)
            c_after_drop = statistics.median(x[7] for x in c_rows)
            b_load_ms = statistics.median(x[8] for x in b_rows) / 1e6
            c_load_ms = statistics.median(x[8] for x in c_rows) / 1e6
            b_td_ms = statistics.median(x[10] for x in b_rows) / 1e6
            c_td_ms = statistics.median(x[10] for x in c_rows) / 1e6
            step_cells.append(
                {
                    "file": file_name,
                    "class": CORPORA[file_name]["class"],
                    "contract": contract,
                    "threads": t,
                    "ratio": ratio,
                    "drop_ratio": drop_ratio,
                    "cpu_ratio": cpu_ratio,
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
                    "rss_ratio_ci": rss_ratio_ci,
                    "rss_delta_mib": (c_rss_med - b_rss_med) / 1024.0,
                    "base_minflt_med": b_flt_med,
                    "cand_minflt_med": c_flt_med,
                    "minflt_ratio": (c_flt_med / b_flt_med) if b_flt_med > 0 else 1.0,
                    "base_load_rss_med_mib": b_load_rss / 1024.0,
                    "cand_load_rss_med_mib": c_load_rss / 1024.0,
                    "base_decoder_ovh_med_mib": (
                        max(0.0, (b_rss_med - b_load_rss) / 1024.0) if b_load_rss > 0 else 0.0
                    ),
                    "cand_decoder_ovh_med_mib": (
                        max(0.0, (c_rss_med - c_load_rss) / 1024.0) if c_load_rss > 0 else 0.0
                    ),
                    "base_retained_med_mib": b_ret_rss / 1024.0,
                    "cand_retained_med_mib": c_ret_rss / 1024.0,
                    "retained_ratio": (c_ret_rss / b_ret_rss) if b_ret_rss > 0 else 1.0,
                    "base_after_drop_med_mib": b_after_drop / 1024.0,
                    "cand_after_drop_med_mib": c_after_drop / 1024.0,
                    "base_load_ms": b_load_ms,
                    "cand_load_ms": c_load_ms,
                    "base_teardown_ms": b_td_ms,
                    "cand_teardown_ms": c_td_ms,
                }
            )
        cells[f"{file_name}:{contract}"] = step_cells

    if aa_failures:
        return {
            "valid": False,
            "adopted": False,
            "verdict": f"INVALID (A/A): {', '.join(aa_failures)}",
            "aa": aa_controls,
            "gates": {},
            "diagnostics": {},
            "cells": cells,
        }

    by_key = {
        (c["file"], c["contract"], c["threads"]): c for group in cells.values() for c in group
    }

    # Gate 1: Primary streaming peak RSS gain on wd-256 (`stream` and `cli`) beyond noise.
    g1_problems = []
    for ct in ("stream", "cli"):
        for t, upper in PRIMARY_RSS_UPPER.items():
            c = by_key[("wd-256", ct, t)]
            if not (c["rss_ratio_ci"][2] < upper):
                g1_problems.append(
                    f"wd-256:{ct}:{t}t rss_ci_hi={c['rss_ratio_ci'][2]:.4f} >= {upper:.2f}"
                )

    # Gate 2: No primary loss on wd-256 across all 13 ordinary deployed Layout D cells
    # (PERFORMANCE-POLICY.md §2 rule 2, including fresh non-regression — no waiver).
    g2_problems = []
    for ct, ts in (
        ("stream", (1, 4, 10, 20)),
        ("cli", (1, 4, 10, 20)),
        ("fresh", (1, 2, 4, 10, 20)),
    ):
        for t in ts:
            c = by_key[("wd-256", ct, t)]
            if c["ratio"][1] > 1.0 or c["ratio"][0] > 1.03:
                g2_problems.append(
                    f"wd-256:{ct}:{t}t ratio={c['ratio'][0]:.4f} [{c['ratio'][1]:.4f}, {c['ratio'][2]:.4f}]"
                )

    # Gate 3: Secondary bounded on silesia across all 13 ordinary deployed Layout D cells
    # (PERFORMANCE-POLICY.md §2 rule 3: point estimate <= 1.05).
    g3_problems = []
    for ct, ts in (
        ("stream", (1, 4, 10, 20)),
        ("cli", (1, 4, 10, 20)),
        ("fresh", (1, 2, 4, 10, 20)),
    ):
        for t in ts:
            cs = by_key[("silesia", ct, t)]
            if cs["ratio"][0] > 1.05:
                g3_problems.append(f"silesia:{ct}:{t}t ratio={cs['ratio'][0]:.4f} > 1.05")

    # Gate 4: Memory bound (PERFORMANCE-POLICY.md §2 rule 4): peak RSS ratio <= 1.05 everywhere,
    # and strictly reduced on secondary silesia `stream` and `cli` at 10T and 20T.
    g4_problems = []
    for (f, ct, t), c in by_key.items():
        if c["rss_ratio"] > 1.05:
            g4_problems.append(f"{f}:{ct}:{t}t rss_ratio={c['rss_ratio']:.4f} > 1.05")
    for ct in ("stream", "cli"):
        for t in (10, 20):
            c = by_key[("silesia", ct, t)]
            if not (c["cand_rss_med_mib"] < c["base_rss_med_mib"]):
                g4_problems.append(
                    f"silesia:{ct}:{t}t rss {c['cand_rss_med_mib']:.2f} >= {c['base_rss_med_mib']:.2f} MiB"
                )

    gates = {
        "primary_stream_memory_gain": {"ok": not g1_problems, "problems": g1_problems},
        "primary_no_loss": {"ok": not g2_problems, "problems": g2_problems},
        "secondary_bounded": {"ok": not g3_problems, "problems": g3_problems},
        "memory_bound": {"ok": not g4_problems, "problems": g4_problems},
    }

    # Diagnostic side-by-side summaries (non-gating): Layout D vs Layout J CLI and 20T L3 scaling.
    cli_d_vs_j = {}
    for f in ("wd-256", "silesia"):
        for t in (1, 4, 10, 20):
            cd = by_key[(f, "cli", t)]
            cj = by_key[(f, "cli-jcc", t)]
            cli_d_vs_j[f"{f}:{t}t"] = {
                "layout_d_ratio": cd["ratio"],
                "layout_j_ratio": cj["ratio"],
                "rss_ratio_ci": cd["rss_ratio_ci"],
            }
    stream_scaling = {}
    for f in ("wd-256", "silesia"):
        stream_scaling[f] = {
            f"{t}t": {
                "wall_ratio": by_key[(f, "stream", t)]["ratio"],
                "rss_ratio_ci": by_key[(f, "stream", t)]["rss_ratio_ci"],
                "base_rss_med_mib": by_key[(f, "stream", t)]["base_rss_med_mib"],
                "cand_rss_med_mib": by_key[(f, "stream", t)]["cand_rss_med_mib"],
                "minflt_ratio": by_key[(f, "stream", t)]["minflt_ratio"],
            }
            for t in (1, 4, 10, 20)
        }

    failed = [name for name, g in gates.items() if not g["ok"]]
    adopted = not failed
    verdict = "VALID: PASS" if adopted else f"VALID: FAIL ({', '.join(failed)})"
    return {
        "valid": True,
        "adopted": adopted,
        "verdict": verdict,
        "aa": aa_controls,
        "gates": gates,
        "diagnostics": {
            "cli_layout_d_vs_j": cli_d_vs_j,
            "stream_scaling": stream_scaling,
        },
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

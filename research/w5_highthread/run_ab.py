#!/usr/bin/env python3
"""Indicative cloud-VM shuffled paired A/B harness for w5_highthread.

Drops round 0 (warmup), computes log geometric mean ratio and two-sided
95% Student's t-CI. Cloud VM timings are indicative sanity checks ONLY —
physical acceptance rests on deterministic objdump/Cachegrind/i9 model.
"""

import csv
import json
import math
import os
import random
import subprocess
from pathlib import Path

CORPORA_DIR = Path(os.environ.get("UPIGZ_CORPORA", "/tmp/w5-corpus"))
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", "/tmp/w5-targets/highthread-comp"))
BIN = TARGET_DIR / "release" / "upigz_w5_highthread"
DATA_DIR = Path(__file__).resolve().parent / "data"

T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
    6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
}

CORPORA = [
    ("wd-64", "wd-64.json.gz"),
    ("source-32", "source-32.tar.gz"),
    ("binary-32", "binary-32.tar.gz"),
    ("heldout-docs", "heldout-docs.tar.gz"),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz"),
    ("heldout-logs-l1", "heldout-logs-l1.tar.gz"),
]

# (arm, sched)
STREAM_CONFIGS = [
    ("m3a_w3_matched", "pipe"),
    ("m3a_plus_l2", "pipe"),
    ("m3a_plus_6a", "pipe"),
    ("m3a_l2_6a", "pipe"),
    ("m3a_l2_6a_c0", "pipe"),
    ("m3a_l2_6a", "bar"),
    ("m1_lin_matched", "pipe"),
    ("m0_branchless_matched", "pipe"),
]

FRESH_CONFIGS = [
    ("m3a_w3_matched", "pipe"),
    ("m3a_plus_l2", "pipe"),
    ("m3a_plus_6a", "pipe"),
    ("m3a_l2_6a", "pipe"),
    ("m3a_l2_6a_c0", "pipe"),
]

THREADS = [1, 2, 4]
ROUNDS = int(os.environ.get("AB_ROUNDS", "8"))  # round 0 dropped -> 7 measured rounds
CHUNK_KIB = 1024


def run_single(arm: str, mode: str, t: int, gz_path: Path, sched: str) -> tuple[int, int]:
    p = subprocess.run(
        [str(BIN), "bench", arm, mode, str(t), str(CHUNK_KIB), str(gz_path), sched, "1"],
        capture_output=True,
        text=True,
        check=True,
    )
    for line in p.stdout.splitlines():
        if line.startswith("BENCH "):
            kv = dict(tok.split("=", 1) for tok in line.split()[1:])
            return int(kv["ns"]), int(kv["out"])
    raise RuntimeError(f"missing BENCH line: {p.stdout}")


def paired_ratio(num_ns: list[int], den_ns: list[int]) -> dict:
    logs = [math.log(a / b) for a, b in zip(num_ns, den_ns)]
    n = len(logs)
    mean = sum(logs) / n
    var = sum((x - mean) ** 2 for x in logs) / max(n - 1, 1)
    se = math.sqrt(var / n)
    tcrit = T95.get(n - 1, 1.96)
    return {
        "gm": math.exp(mean),
        "lo": math.exp(mean - tcrit * se),
        "hi": math.exp(mean + tcrit * se),
        "n": n,
    }


def gmean(xs: list[float]) -> float:
    return math.exp(sum(math.log(x) for x in xs) / len(xs))


def main() -> None:
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    rng = random.Random(0x5735AB)
    rows = []
    # keyed by (corpus, mode, t, arm, sched) -> list of (ns, out) for rounds 1..ROUNDS-1
    samples: dict[tuple, list[int]] = {}
    out_bytes_map: dict[str, int] = {}

    for mode, configs in [("stream", STREAM_CONFIGS), ("fresh", FRESH_CONFIGS)]:
        for cname, cfile in CORPORA:
            gz_path = CORPORA_DIR / cfile
            for t in THREADS:
                for r in range(ROUNDS):
                    order = list(configs)
                    rng.shuffle(order)
                    for arm, sched in order:
                        ns, out_b = run_single(arm, mode, t, gz_path, sched)
                        out_bytes_map[cname] = out_b
                        rows.append({
                            "corpus": cname,
                            "mode": mode,
                            "t": t,
                            "round": r,
                            "arm": arm,
                            "sched": sched,
                            "ns": ns,
                            "out_bytes": out_b,
                            "GBs": out_b / ns if ns > 0 else 0.0,
                        })
                        if r >= 1:
                            samples.setdefault((cname, mode, t, arm, sched), []).append(ns)
            print(f"AB_DONE {mode} {cname} ({ROUNDS} rounds, r0 dropped)", flush=True)

    csv_path = DATA_DIR / "bench_ab.csv"
    with csv_path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)

    summary = {"rounds_total": ROUNDS, "rounds_measured": ROUNDS - 1, "chunk_kib": CHUNK_KIB, "cells": []}
    for mode in ("stream", "fresh"):
        for cname, _ in CORPORA:
            ob = out_bytes_map[cname]
            for t in THREADS:
                base = samples[(cname, mode, t, "m3a_w3_matched", "pipe")]
                l2 = samples[(cname, mode, t, "m3a_plus_l2", "pipe")]
                a6 = samples[(cname, mode, t, "m3a_plus_6a", "pipe")]
                both = samples[(cname, mode, t, "m3a_l2_6a", "pipe")]
                c0 = samples[(cname, mode, t, "m3a_l2_6a_c0", "pipe")]
                cell = {
                    "corpus": cname,
                    "mode": mode,
                    "t": t,
                    "gbs_base": gmean([ob / x for x in base]),
                    "gbs_l2": gmean([ob / x for x in l2]),
                    "gbs_6a": gmean([ob / x for x in a6]),
                    "gbs_both": gmean([ob / x for x in both]),
                    "gbs_c0": gmean([ob / x for x in c0]),
                    "both_vs_base": paired_ratio(both, base),
                    "c0_vs_both": paired_ratio(c0, both),
                }
                if mode == "stream":
                    bar = samples[(cname, mode, t, "m3a_l2_6a", "bar")]
                    m1 = samples[(cname, mode, t, "m1_lin_matched", "pipe")]
                    m0 = samples[(cname, mode, t, "m0_branchless_matched", "pipe")]
                    cell["gbs_both_bar"] = gmean([ob / x for x in bar])
                    cell["gbs_m1"] = gmean([ob / x for x in m1])
                    cell["gbs_m0"] = gmean([ob / x for x in m0])
                    cell["pipe_vs_bar"] = paired_ratio(both, bar)
                    cell["both_vs_m1"] = paired_ratio(both, m1)
                    cell["both_vs_m0"] = paired_ratio(both, m0)
                summary["cells"].append(cell)

    sum_path = DATA_DIR / "bench_ab_summary.json"
    sum_path.write_text(json.dumps(summary, indent=2) + "\n")
    print(f"Wrote {csv_path} and {sum_path}")


if __name__ == "__main__":
    main()

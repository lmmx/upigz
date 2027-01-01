#!/usr/bin/env python3
"""Mirrored-pair cold-subprocess VM A/B timing harness for upigz 0.1.6 bounded-input candidate.

Compares base (0.1.6), cand (this branch), and aa (duplicate base) across:
- Primary CLI: silesia & wd-256 at 1, 2, 4, 10T on Layouts D and J
- Pipe stdout CLI: silesia & wd-256 at 4T (D)
- Multi-member / small / stdin CLI guards: m64k, m1m, binary, small, tiny, stdin at 4T (D)
- API non-regression guards: stream and fresh on silesia & wd-256 at 1, 4T (D)
"""

import hashlib
import json
import math
import statistics
import subprocess
import time
from pathlib import Path

S = Path("/tmp/upigz-cli-016")
BIN = S / "bin"
CORPUS = S / "corpus"
LAUNCH = str(BIN / "launch")

T975 = {
    6: 2.5705818366,
    8: 2.3646242510,
    10: 2.2621571628,
    12: 2.2009851601,
    16: 2.1314495456,
    24: 2.0686576104,
}


def order(seed: int, block: int, arms):
    return sorted(arms, key=lambda a: hashlib.sha256(f"{seed}/{block}/{a}".encode()).digest())


def interval(ratios):
    logs = [math.log(r) for r in ratios]
    pairs = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    n = len(pairs)
    m = statistics.mean(pairs)
    sd = statistics.stdev(pairs) if n > 1 else 0.0
    t = T975.get(n, 2.2)
    hw = t * sd / math.sqrt(n)
    return [round(math.exp(x), 4) for x in (m, m - hw, m + hw)]


def run_one(cmd, stdin_path="/dev/null"):
    p = subprocess.run(
        ["taskset", "-c", "0-3", LAUNCH, stdin_path, "/dev/null", *cmd],
        capture_output=True,
        text=True,
        check=True,
    )
    rc, wall_ns, cpu_us, rss_kib, minflt = map(int, p.stdout.split())
    assert rc == 0, f"failed {cmd}: rc={rc} stderr={p.stderr}"
    return wall_ns / 1e6, cpu_us / 1e3, rss_kib / 1024.0, minflt


def cmd_for(kind: str, layout: str, arm: str, fname: str, threads: int):
    which = "cand" if arm == "cand" else "base"
    cli = str(BIN / f"upigz-{which}-{layout}")
    api = str(BIN / f"api-{which}-{layout}")
    gz = str(CORPUS / fname)
    if kind == "cli":
        return [cli, "-p", str(threads), gz], "/dev/null"
    if kind == "cli-pipe":
        return ["/bin/bash", "-c", f"{cli} -p {threads} {gz} | cat >/dev/null"], "/dev/null"
    if kind == "cli-stdin":
        return ["/bin/bash", "-c", f"{cli} -p {threads} < {gz} >/dev/null"], "/dev/null"
    if kind == "stream":
        return [api, gz, str(threads), "stream", "run"], "/dev/null"
    if kind == "fresh":
        return [api, gz, str(threads), "fresh", "run"], "/dev/null"
    raise ValueError(kind)


def run_cell(seed: int, kind: str, layout: str, label: str, fname: str, threads: int, pairs: int = 12):
    arms = ("base", "cand", "aa")
    # 1 warmup
    for a in arms:
        c, sp = cmd_for(kind, layout, a, fname, threads)
        run_one(c, sp)
    res = {a: [] for a in arms}
    cand_ratios = []
    aa_ratios = []
    cpu_ratios = []
    rss_deltas = []
    for block in range(pairs):
        ord_a = order(seed, block, arms)
        round1 = {}
        for a in ord_a:
            c, sp = cmd_for(kind, layout, a, fname, threads)
            round1[a] = run_one(c, sp)
        round2 = {}
        for a in reversed(ord_a):
            c, sp = cmd_for(kind, layout, a, fname, threads)
            round2[a] = run_one(c, sp)
        for r in (round1, round2):
            for a in arms:
                res[a].append(r[a])
            cand_ratios.append(r["cand"][0] / r["base"][0])
            aa_ratios.append(r["aa"][0] / r["base"][0])
            cpu_ratios.append(r["cand"][1] / max(0.01, r["base"][1]))
            rss_deltas.append(r["cand"][2] - r["base"][2])
    b_wall = statistics.median(x[0] for x in res["base"])
    c_wall = statistics.median(x[0] for x in res["cand"])
    b_rss = statistics.median(x[2] for x in res["base"])
    c_rss = statistics.median(x[2] for x in res["cand"])
    b_flt = statistics.median(x[3] for x in res["base"])
    c_flt = statistics.median(x[3] for x in res["cand"])
    row = {
        "kind": kind,
        "layout": layout,
        "corpus": label,
        "threads": threads,
        "pairs": pairs,
        "base_wall_ms": round(b_wall, 2),
        "cand_wall_ms": round(c_wall, 2),
        "ratio_ci": interval(cand_ratios),
        "aa_ratio_ci": interval(aa_ratios),
        "cpu_ratio_med": round(statistics.median(cpu_ratios), 4),
        "base_rss_mib": round(b_rss, 2),
        "cand_rss_mib": round(c_rss, 2),
        "rss_delta_mib": round(statistics.median(rss_deltas), 2),
        "base_minflt": int(b_flt),
        "cand_minflt": int(c_flt),
    }
    print(
        f"{kind:9s} {layout} {label:8s} t{threads:2d}: {b_wall:6.2f}->{c_wall:6.2f}ms "
        f"ratio={row['ratio_ci'][0]:.4f} [{row['ratio_ci'][1]:.4f},{row['ratio_ci'][2]:.4f}] "
        f"aa={row['aa_ratio_ci'][0]:.4f} cpu={row['cpu_ratio_med']:.3f} "
        f"rss={b_rss:5.1f}->{c_rss:5.1f} ({row['rss_delta_mib']:+5.1f}) flt={int(b_flt)}->{int(c_flt)}",
        flush=True,
    )
    return row


def main():
    import sys
    part = sys.argv[1] if len(sys.argv) > 1 else "all"
    out_path = Path("research/cli_bounded_input/evidence/vm_ab.json")
    existing = {}
    if out_path.exists():
        for c in json.loads(out_path.read_text()).get("cells", []):
            existing[(c["kind"], c["layout"], c["corpus"], c["threads"])] = c

    def save(row):
        existing[(row["kind"], row["layout"], row["corpus"], row["threads"])] = row
        out = {
            "created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "host": "4-vCPU Intel Xeon @ 2.00GHz KVM VM (taskset -c 0-3)",
            "cells": list(existing.values()),
        }
        out_path.write_text(json.dumps(out, indent=2) + "\n")

    if part in ("all", "1"):
        for layout in ("D", "J"):
            for label, fname in [("silesia", "silesia.gz"), ("wd-256", "wd-256.json.gz")]:
                for t in (1, 2, 4, 10):
                    seed = int(hashlib.sha256(f"{layout}/{label}/{t}".encode()).hexdigest()[:8], 16)
                    save(run_cell(seed, "cli", layout, label, fname, t, pairs=12))

    if part in ("all", "2"):
        idx = 0
        for label, fname in [("silesia", "silesia.gz"), ("wd-256", "wd-256.json.gz")]:
            save(run_cell(101 + idx, "cli-pipe", "D", label, fname, 4, pairs=12))
            idx += 1
        for label, fname in [
            ("m64k", "m64k.gz"),
            ("m1m", "m1m.gz"),
            ("binary", "binary.tar.gz"),
            ("small", "small.gz"),
            ("tiny", "tiny.gz"),
        ]:
            save(run_cell(201 + idx, "cli", "D", label, fname, 4, pairs=12))
            idx += 1
        save(run_cell(301, "cli-stdin", "D", "wd-256", "wd-256.json.gz", 4, pairs=12))
        for kind in ("stream", "fresh"):
            for label, fname in [("silesia", "silesia.gz"), ("wd-256", "wd-256.json.gz")]:
                for t in (1, 4):
                    save(run_cell(401 + idx, kind, "D", label, fname, t, pairs=12))
                    idx += 1

    print(f"WROTE {out_path} ({len(existing)} cells)")


if __name__ == "__main__":
    main()

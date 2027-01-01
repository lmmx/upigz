#!/usr/bin/env python3
"""Mirrored-pair cold-subprocess VM A/B harness for upigz 0.1.5 CLI delivery candidate.

Compares published 0.1.5 (base), candidate (cand), and duplicate base (aa) on:
- Primary CLI: silesia & wd-256 at 1, 2, 4T (plus 10T diagnostic) on Layouts D and J
- Pipe CLI: silesia & wd-256 at 4T (stdout | cat > /dev/null) and stdin pipe
- Small-input & multi-member guards: tiny_100b, small_64k, small_512k, concat_bgzf at 1, 4T
- API non-regression: silesia & wd-256 stream and fresh at 1, 4T
"""

import argparse
import hashlib
import json
import math
import statistics
import subprocess
from pathlib import Path

S = Path("/tmp/upigz-cli-study")
LAUNCH = str(S / "bin" / "launch")

T975 = {
    6: 2.5705818366,
    8: 2.3646242510,
    10: 2.2621571628,
    12: 2.2009851601,
    16: 2.1314495456,
    20: 2.0930240544,
    24: 2.0686576104,
}


def order(seed: int, block: int, arms):
    return sorted(arms, key=lambda a: hashlib.sha256(f"{seed}/{block}/{a}".encode()).digest())


def interval(ratios):
    logs = [math.log(r) for r in ratios]
    pairs = [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2])]
    n = len(pairs)
    m = statistics.mean(pairs)
    sd = statistics.stdev(pairs)
    t = T975[n] if n in T975 else 2.1
    hw = t * sd / math.sqrt(n)
    return [round(math.exp(x), 5) for x in (m, m - hw, m + hw)]


def run_one(cmd):
    p = subprocess.run(
        ["taskset", "-c", "0-3", LAUNCH, "/dev/null", "/dev/null", *cmd],
        capture_output=True,
        text=True,
        check=True,
    )
    rc, wall_ns, cpu_us, rss_kib, minflt = map(int, p.stdout.split())
    assert rc == 0, f"failed {cmd}: rc={rc}"
    return wall_ns, cpu_us * 1000, rss_kib / 1024.0, minflt


def cmd_for(kind: str, layout: str, arm: str, corpus: str, threads: int):
    which = "cand" if arm == "cand" else "base"
    cli = str(S / "bin" / f"upigz-{which}-{layout}")
    api = str(S / "bin" / f"api-{which}-{layout}")
    gz = str(S / "corpus" / f"{corpus}.gz")
    if kind == "cli":
        return [cli, "-p", str(threads), gz]
    if kind == "cli-pipe":
        return ["/bin/bash", "-c", f"'{cli}' -p {threads} '{gz}' | cat > /dev/null"]
    if kind == "cli-stdin":
        return ["/bin/bash", "-c", f"cat '{gz}' | '{cli}' -p {threads} > /dev/null"]
    if kind == "stream":
        return [api, gz, str(threads), "stream", "time"]
    if kind == "fresh":
        return [api, gz, str(threads), "fresh", "time"]
    raise ValueError(kind)


def run_cell(kind, layout, corpus, threads, pairs, seed):
    arms = ["base", "cand", "aa"]
    # warmup
    for a in order(seed, 0, arms):
        run_one(cmd_for(kind, layout, a, corpus, threads))
    data = {a: [] for a in arms}
    for b in range(1, pairs + 1):
        seq = order(seed, b, arms)
        for round_seq in (seq, list(reversed(seq))):
            for a in round_seq:
                data[a].append(run_one(cmd_for(kind, layout, a, corpus, threads)))

    wall_ratio = interval([c[0] / b[0] for c, b in zip(data["cand"], data["base"])])
    aa_ratio = interval([a[0] / b[0] for a, b in zip(data["aa"], data["base"])])
    cpu_ratio = interval([c[1] / b[1] for c, b in zip(data["cand"], data["base"])])
    base_wall_ms = round(statistics.median(x[0] for x in data["base"]) / 1e6, 3)
    cand_wall_ms = round(statistics.median(x[0] for x in data["cand"]) / 1e6, 3)
    base_cpu_ms = round(statistics.median(x[1] for x in data["base"]) / 1e6, 3)
    cand_cpu_ms = round(statistics.median(x[1] for x in data["cand"]) / 1e6, 3)
    base_rss = round(statistics.median(x[2] for x in data["base"]), 2)
    cand_rss = round(statistics.median(x[2] for x in data["cand"]), 2)
    base_flt = int(statistics.median(x[3] for x in data["base"]))
    cand_flt = int(statistics.median(x[3] for x in data["cand"]))
    raw_bytes = (S / "corpus" / f"{corpus}.raw").stat().st_size
    return {
        "kind": kind,
        "layout": layout,
        "corpus": corpus,
        "threads": threads,
        "pairs": pairs,
        "base_wall_ms": base_wall_ms,
        "cand_wall_ms": cand_wall_ms,
        "base_gbps": round(raw_bytes / (base_wall_ms * 1e6), 4),
        "cand_gbps": round(raw_bytes / (cand_wall_ms * 1e6), 4),
        "wall_ratio": wall_ratio,
        "aa_ratio": aa_ratio,
        "cpu_ratio": cpu_ratio,
        "base_cpu_ms": base_cpu_ms,
        "cand_cpu_ms": cand_cpu_ms,
        "base_rss_mib": base_rss,
        "cand_rss_mib": cand_rss,
        "rss_delta_mib": round(cand_rss - base_rss, 2),
        "base_minflt": base_flt,
        "cand_minflt": cand_flt,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--pairs", type=int, default=12)
    ap.add_argument("--layouts", nargs="+", default=["D", "J"])
    ap.add_argument("--quick", action="store_true")
    args = ap.parse_args()

    cells = []
    # Primary CLI cells
    for layout in args.layouts:
        for corpus in ("silesia", "wd-256"):
            for t in ((2, 4) if args.quick else (1, 2, 4, 10)):
                cells.append(("cli", layout, corpus, t, args.pairs))
    # Pipe & stdin guards (Layout D)
    for corpus in ("silesia", "wd-256"):
        cells.append(("cli-pipe", "D", corpus, 4, args.pairs))
    cells.append(("cli-stdin", "D", "wd-256", 4, min(args.pairs, 10)))
    # Small-input & multi-member guards (Layout D)
    for corpus in ("tiny_100b", "small_64k", "small_512k", "concat_bgzf"):
        for t in (1, 4):
            cells.append(("cli", "D", corpus, t, min(args.pairs, 10)))
    # API non-regression guards (Layout D)
    if not args.quick:
        for kind in ("stream", "fresh"):
            for corpus in ("silesia", "wd-256"):
                for t in (1, 4):
                    cells.append((kind, "D", corpus, t, min(args.pairs, 10)))

    results = []
    for i, (kind, layout, corpus, t, pairs) in enumerate(cells):
        r = run_cell(kind, layout, corpus, t, pairs, seed=900 + i)
        results.append(r)
        print(
            f"{kind:9s} {layout} {corpus:11s} {t:2d}T | "
            f"{r['base_wall_ms']:6.2f}->{r['cand_wall_ms']:6.2f}ms "
            f"ratio={r['wall_ratio'][0]:.4f}[{r['wall_ratio'][1]:.4f},{r['wall_ratio'][2]:.4f}] "
            f"aa={r['aa_ratio'][0]:.4f} cpu={r['cpu_ratio'][0]:.4f} "
            f"rss={r['base_rss_mib']:5.1f}->{r['cand_rss_mib']:5.1f}M "
            f"flt={r['base_minflt']:5d}->{r['cand_minflt']:5d}",
            flush=True,
        )

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps({"schema": "upigz-cli-vm-ab/v1", "cells": results}, indent=2) + "\n")
    print(f"wrote {out_path}")


if __name__ == "__main__":
    main()

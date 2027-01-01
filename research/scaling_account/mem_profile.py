#!/usr/bin/env python3
"""Deterministic Valgrind Cachegrind & peak-RSS/fault profiler for upigz 0.1.5 vs candidates.

Runs on bounded multi-chunk slices or full corpora (wd-256 / silesia / binary) to measure
Ir, Dr, Dw, D1mr, D1mw, DLmr, DLmw, and branch mispredicts (Bcm) without VM timing noise.
"""

import argparse
import json
import os
import re
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
CACHE = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "upigz" / "scaling-0.1.5"
WORK = Path(os.environ.get("TMPDIR", "/tmp")) / "upigz-scaling-probes"
EV = HERE / "evidence"


def parse_cg(text: str):
    out = {}
    patterns = {
        "i_refs": r"I\s+refs:\s+([\d,]+)",
        "d_refs": r"D\s+refs:\s+([\d,]+)",
        "d1_misses": r"D1\s+misses:\s+([\d,]+)",
        "lld_misses": r"LLd\s+misses:\s+([\d,]+)",
        "ll_refs": r"LL\s+refs:\s+([\d,]+)",
        "ll_misses": r"LL\s+misses:\s+([\d,]+)",
        "branches": r"Branches:\s+([\d,]+)",
        "mispredicts": r"Mispredicts:\s+([\d,]+)",
    }
    for norm, pat in patterns.items():
        m = re.search(pat, text)
        if m:
            out[norm] = int(m.group(1).replace(",", ""))
    m = re.search(r"D\s+refs:\s+[\d,]+\s+\(([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", text)
    if m:
        out["d_rd"] = int(m.group(1).replace(",", ""))
        out["d_wr"] = int(m.group(2).replace(",", ""))
    m = re.search(r"D1\s+misses:\s+[\d,]+\s+\(([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", text)
    if m:
        out["d1_rd_miss"] = int(m.group(1).replace(",", ""))
        out["d1_wr_miss"] = int(m.group(2).replace(",", ""))
    m = re.search(r"LLd\s+misses:\s+[\d,]+\s+\(([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", text)
    if m:
        out["lld_rd_miss"] = int(m.group(1).replace(",", ""))
        out["lld_wr_miss"] = int(m.group(2).replace(",", ""))
    return out


def run_cg(bin_path: Path, corpus_path: Path, threads: int):
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--fair-sched=yes",
        "--cachegrind-out-file=/dev/null",
        str(bin_path),
        "-p",
        str(threads),
        "-d",
        "-c",
        str(corpus_path),
    ]
    p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg(p.stderr)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--bin", type=Path, default=WORK / "target-clean" / "release" / "upigz")
    p.add_argument("--out", type=Path, default=EV / "cachegrind_0_1_5.json")
    p.add_argument("--corpora", nargs="+", default=["binary", "wd-256", "silesia"])
    p.add_argument("--threads", nargs="+", type=int, default=[4, 9, 10, 16, 20])
    args = p.parse_args()

    cmap = {
        "binary": CACHE / "binary.tar.gz",
        "source": CACHE / "source.tar.gz",
        "wd-256": CACHE / "wd-256.gz",
        "silesia": CACHE / "silesia.gz",
    }
    rows = []
    for name in args.corpora:
        path = cmap[name]
        for t in args.threads:
            print(f"CG {name:7s} T={t:2d} ...", flush=True)
            stats = run_cg(args.bin, path, t)
            row = {"corpus": name, "threads": t, **stats}
            rows.append(row)
            print(
                f"  Ir={stats.get('i_refs',0)/1e6:7.1f}M D1m={stats.get('d1_misses',0)/1e6:5.2f}M "
                f"LLdm={stats.get('lld_misses',0)/1e6:5.2f}M Bcm={stats.get('mispredicts',0)/1e6:4.2f}M",
                flush=True,
            )
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps({"schema": "upigz-cachegrind/v1", "bin": str(args.bin), "rows": rows}, indent=2) + "\n")
    print(f"Wrote {args.out}")


if __name__ == "__main__":
    main()

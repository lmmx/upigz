#!/usr/bin/env python3
"""Paired A/B screening harness for Pass-1 DEFLATE token-decoding candidates.

Runs arms in a seeded random order per cell per round (round 0 warmup, unscored) and reports
geometric-mean wall and CPU ratios with 95% Student-t intervals plus median peak RSS ratio.
"""

import argparse
import json
import math
import os
import random
import shutil
import statistics
import subprocess
from collections import defaultdict

T_CRIT = {
    1: 12.706,
    2: 4.303,
    3: 3.182,
    4: 2.776,
    5: 2.571,
    6: 2.447,
    7: 2.365,
    8: 2.306,
    9: 2.262,
    10: 2.228,
    11: 2.201,
    12: 2.179,
    13: 2.160,
    14: 2.145,
    15: 2.131,
    16: 2.120,
    17: 2.110,
    18: 2.101,
    19: 2.093,
    20: 2.086,
    23: 2.069,
    24: 2.064,
    29: 2.045,
    30: 2.042,
}


def t_crit(df):
    """Return two-sided 95% Student-t critical value for `df` degrees of freedom."""
    if df in T_CRIT:
        return T_CRIT[df]
    return 1.96 + 2.4 / max(df, 1)


def run_one(bin_path, corpus_path, workers, contract):
    """Run one timed library driver invocation and return (wall_ns, cpu_ns, maxrss_kib)."""
    with open(os.devnull, "wb") as null:
        p = subprocess.Popen(
            [bin_path, corpus_path, str(workers), contract, "time"],
            stdout=null,
            stderr=subprocess.PIPE,
        )
        text = p.stderr.read().decode()
        _, st, ru = os.wait4(p.pid, 0)
    if st != 0:
        raise RuntimeError(
            f"Non-zero exit {st}: {bin_path} {corpus_path} {workers} {contract}: {text}"
        )
    v = list(map(int, text.split()))
    return v[1], v[3], ru.ru_maxrss


def ci_ratio(num_vals, den_vals):
    """Compute geometric mean ratio and 95% Student-t confidence interval for paired samples."""
    logs = [math.log(a / b) for a, b in zip(num_vals, den_vals)]
    n = len(logs)
    m = sum(logs) / n
    if n < 2:
        return math.exp(m), math.exp(m), math.exp(m)
    sd = math.sqrt(sum((x - m) ** 2 for x in logs) / (n - 1))
    se = sd / math.sqrt(n)
    tc = t_crit(n - 1)
    return math.exp(m), math.exp(m - tc * se), math.exp(m + tc * se)


def main():
    """Parse CLI arguments, execute paired screening rounds, and print summary ratios."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", default="/tmp/upigz_p1")
    ap.add_argument("--arms", nargs="+", required=True)
    ap.add_argument("--ref", default="v019")
    ap.add_argument("--corpora", nargs="+", default=["wd-256", "silesia"])
    ap.add_argument("--contracts", nargs="+", default=["stream", "fresh"])
    ap.add_argument("--workers", nargs="+", type=int, default=[4])
    ap.add_argument("--builds", nargs="+", default=["d", "j", "g"])
    ap.add_argument("--pairs", type=int, default=8)
    ap.add_argument("--seed", type=int, default=202701)
    ap.add_argument("--aa", action="store_true")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    arms = list(args.arms)
    if args.aa and "dup" not in arms:
        for b in args.builds:
            src = f"{args.work}/bins/{args.ref}-{b}"
            dst = f"{args.work}/bins/dup-{b}"
            shutil.copyfile(src, dst)
            os.chmod(dst, 0o755)
        arms.append("dup")

    cells = [
        (f, c, w, b)
        for f in args.corpora
        for c in args.contracts
        for w in args.workers
        for b in args.builds
    ]
    rng = random.Random(args.seed)
    rows = []
    for r in range(args.pairs + 1):
        for f, c, w, b in rng.sample(cells, len(cells)):
            order = rng.sample(arms, len(arms))
            for a in order:
                wall_ns, cpu_ns, rss_kib = run_one(
                    f"{args.work}/bins/{a}-{b}",
                    f"{args.work}/corpus/{f}.gz",
                    w,
                    c,
                )
                if r > 0:
                    rows.append(
                        dict(
                            round=r,
                            file=f,
                            contract=c,
                            workers=w,
                            build=b,
                            arm=a,
                            wall_ns=wall_ns,
                            cpu_ns=cpu_ns,
                            rss_kib=rss_kib,
                        )
                    )

    if args.out:
        with open(args.out, "w") as fp:
            for row in rows:
                fp.write(json.dumps(row) + "\n")

    by_key = defaultdict(dict)
    for row in rows:
        by_key[(row["file"], row["contract"], row["workers"], row["build"], row["arm"])][
            row["round"]
        ] = row

    other_arms = [a for a in arms if a != args.ref]
    print(f"Reference: {args.ref} ({args.pairs} paired rounds, seed={args.seed})")
    print(
        f"{'file':12} {'ctr':6} {'W':>2} {'b':1} {'arm':8} "
        f"{'wall_ratio [95% CI]':28} {'cpu_ratio':10} {'rss_ratio':9} {'ref_ms':>8} {'arm_ms':>8}"
    )
    for f, c, w, b in cells:
        ref_map = by_key[(f, c, w, b, args.ref)]
        for a in other_arms:
            arm_map = by_key[(f, c, w, b, a)]
            rds = sorted(ref_map.keys())
            rw = [ref_map[r]["wall_ns"] for r in rds]
            aw = [arm_map[r]["wall_ns"] for r in rds]
            rc = [ref_map[r]["cpu_ns"] for r in rds]
            ac = [arm_map[r]["cpu_ns"] for r in rds]
            rr = statistics.median(ref_map[r]["rss_kib"] for r in rds)
            ar = statistics.median(arm_map[r]["rss_kib"] for r in rds)
            wr, wl, wh = ci_ratio(aw, rw)
            cr, _, _ = ci_ratio(ac, rc)
            flag = " *" if wh < 1.0 else (" !" if wl > 1.0 else "  ")
            print(
                f"{f:12} {c:6} {w:2d} {b:1} {a:8} "
                f"{wr:6.4f} [{wl:6.4f}, {wh:6.4f}]{flag} {cr:8.4f}   "
                f"{ar / rr:7.4f}  {statistics.median(rw) / 1e6:8.2f} {statistics.median(aw) / 1e6:8.2f}"
            )


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""CP3 deterministic Cachegrind delta matrix + shuffled paired A/B analysis."""
import csv
import json
import math
import os
import re
import subprocess
import sys
from collections import defaultdict

BIN = os.environ.get(
    "W4_BIN",
    "/tmp/w4-targets/decoupled-pipeline/release/upigz_w4_decoupled_pipeline",
)
CORPORA = os.environ["UPIGZ_CORPORA"]
DIR = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(DIR, "data")
os.makedirs(DATA, exist_ok=True)

# Student's t critical value for two-sided 95% CI, indexed by df = n - 1.
T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
    6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
    11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145, 15: 2.131,
}


def parse_cg_stderr(text):
    def grab(pat):
        m = re.search(pat, text)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(pat):
        m = re.search(pat, text)
        if not m:
            return (0, 0, 0)
        return (
            int(m.group(1).replace(",", "")),
            int(m.group(2).replace(",", "")),
            int(m.group(3).replace(",", "")),
        )

    ir = grab(r"I refs:\s+([\d,]+)")
    _, d_rd, d_wr = grab_pair(r"D refs:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    _, d1_rd, d1_wr = grab_pair(r"D1\s+misses:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    _, ll_rd, ll_wr = grab_pair(r"LLd misses:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    bc = grab(r"Branches:\s+([\d,]+)")
    bcm = grab(r"Mispredicts:\s+([\d,]+)")
    return {
        "Ir": ir,
        "Dr": d_rd,
        "Dw": d_wr,
        "D1mr": d1_rd,
        "D1mw": d1_wr,
        "DLmr": ll_rd,
        "DLmw": ll_wr,
        "Bc": bc,
        "Bcm": bcm,
    }


def run_cg(args):
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
        BIN,
    ] + args
    p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg_stderr(p.stderr)


def sub_cg(a, b):
    return {k: a[k] - b[k] for k in a}


def run_cachegrind_matrix():
    manifest = json.load(open(os.path.join(CORPORA, "MANIFEST.json")))
    slices = [
        ("cg_wd-16", "cg_wd-16.json.gz", True),
        ("cg_source-8", "cg_source-8.tar.gz", True),
        ("cg_binary-8", "cg_binary-8.tar.gz", True),
        ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz", False),
        ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz", False),
        ("cg_heldout-logs-l1-8", "cg_heldout-logs-l1-8.tar.gz", False),
    ]
    arms = [
        "direct_u8_1t",
        "barrier_1t",
        "decoupled_2t",
        "decoupled_2t_64k",
        "crc_offload_2t",
        "m3a_lin_composed_2t",
        "m1_lin_composed_2t",
        "m0_branchless_composed_2t",
    ]
    out = {}
    for name, fname, is_cal in slices:
        path = os.path.join(CORPORA, fname)
        raw_bytes = manifest["cg_slices"][name]["raw_bytes"]
        print(f"\n[cg] {name} (raw={raw_bytes:,} B)")
        n0 = run_cg(["cg", "none", "none", path, "1048576"])
        entry = {"raw_bytes": raw_bytes, "none": n0, "arms": {}, "per_thread": {}}
        for arm in arms:
            r = run_cg(["cg", "stream", arm, path, "1048576"])
            d = sub_cg(r, n0)
            entry["arms"][arm] = d
            print(
                f"  {arm:<26} Ir/B={d['Ir']/raw_bytes:5.2f} Dr/B={d['Dr']/raw_bytes:5.2f} "
                f"Dw/B={d['Dw']/raw_bytes:5.2f} D1mr/B={d['D1mr']/raw_bytes:6.4f} "
                f"DLmw/B={d['DLmw']/raw_bytes:6.4f} Bcm/B={d['Bcm']/raw_bytes:6.4f}"
            )
            sys.stdout.flush()
        # Isolated per-thread Producer & Consumer (16K L2-resident slab)
        p_raw = run_cg(["cp1_cg", "parse_slab_16k", path])
        p_d = sub_cg(p_raw, n0)
        rp_prep = run_cg(["cp1_cg", "replay_prep_16k", path])
        rp_raw = run_cg(["cp1_cg", "replay_16k", path])
        c_d = sub_cg(rp_raw, rp_prep)
        entry["per_thread"]["producer_16k"] = p_d
        entry["per_thread"]["consumer_16k"] = c_d
        print(
            f"  {'[T0] producer_16k':<26} Ir/B={p_d['Ir']/raw_bytes:5.2f} Dr/B={p_d['Dr']/raw_bytes:5.2f} "
            f"Dw/B={p_d['Dw']/raw_bytes:5.2f} D1mr/B={p_d['D1mr']/raw_bytes:6.4f} "
            f"DLmw/B={p_d['DLmw']/raw_bytes:6.4f} Bcm/B={p_d['Bcm']/raw_bytes:6.4f}"
        )
        print(
            f"  {'[T1] consumer_16k':<26} Ir/B={c_d['Ir']/raw_bytes:5.2f} Dr/B={c_d['Dr']/raw_bytes:5.2f} "
            f"Dw/B={c_d['Dw']/raw_bytes:5.2f} D1mr/B={c_d['D1mr']/raw_bytes:6.4f} "
            f"DLmw/B={c_d['DLmw']/raw_bytes:6.4f} Bcm/B={c_d['Bcm']/raw_bytes:6.4f}"
        )
        out[name] = entry
    with open(os.path.join(DATA, "cp3_cachegrind.json"), "w") as f:
        json.dump(out, f, indent=2)


def log_gm_ci(xs):
    logs = [math.log(x) for x in xs]
    n = len(logs)
    mu = sum(logs) / n
    if n < 2:
        return (math.exp(mu), math.exp(mu), math.exp(mu))
    var = sum((v - mu) ** 2 for v in logs) / (n - 1)
    se = math.sqrt(var / n)
    t = T95.get(n - 1, 1.96)
    return (math.exp(mu), math.exp(mu - t * se), math.exp(mu + t * se))


def run_ab(rounds=10):
    csv_path = os.path.join(DATA, "cp3_bench_ab.csv")
    print(f"\n[bench] Running shuffled paired A/B ({rounds} post-warmup rounds, round 0 dropped)...")
    out = subprocess.check_output([BIN, "bench", CORPORA, str(rounds)], text=True)
    with open(csv_path, "w") as f:
        f.write(out)

    rows = list(csv.DictReader(out.splitlines()))
    g = defaultdict(dict)  # (mode, corpus, round) -> {arm: (dec_ms, drop_ms, out_bytes)}
    corpora_order = []
    for r in rows:
        rnd = int(r["round"])
        if rnd == 0:
            continue
        key = (r["mode"], r["corpus"], rnd)
        if r["corpus"] not in corpora_order:
            corpora_order.append(r["corpus"])
        g[key][r["arm"]] = (float(r["dec_ms"]), float(r["drop_ms"]), int(r["out_bytes"]))

    summary = {"stream": {}, "fresh": {}}
    for mode in ["stream", "fresh"]:
        print(f"\n=== Indicative Cloud VM A/B ({mode}, GB/s log-GM, round 0 dropped, {rounds} rounds) ===")
        arms = (
            [
                "direct_u8_1t",
                "barrier_1t",
                "decoupled_2t",
                "decoupled_2t_64k",
                "crc_offload_2t",
                "m3a_lin_composed_2t",
                "m1_lin_composed_2t",
                "m0_branchless_composed_2t",
            ]
            if mode == "stream"
            else [
                "direct_u8_1t",
                "barrier_1t",
                "decoupled_2t",
                "m3a_lin_composed_2t",
                "m1_lin_composed_2t",
                "m0_branchless_composed_2t",
            ]
        )
        hdr = f"{'corpus':<20} {'dir1T':>6} {'bar1T':>6} {'dec2T':>6} "
        if mode == "stream":
            hdr += f"{'d64k':>6} {'crc2T':>6} "
        hdr += f"{'m3a2T':>6} {'m1_2T':>6} {'m0_2T':>6} | {'dec/dir [95%CI]':<22} | {'dec/m3a [95%CI]':<22}"
        print(hdr)
        for corp in corpora_order:
            arm_gbs = {}
            for a in arms:
                xs = [
                    g[(mode, corp, rnd)][a][2] / (g[(mode, corp, rnd)][a][0] * 1e6)
                    for rnd in range(1, rounds + 1)
                    if a in g[(mode, corp, rnd)]
                ]
                arm_gbs[a] = log_gm_ci(xs)
            # Paired time ratios (< 1.00 means decoupled_2t is faster)
            r_dir_xs = [
                g[(mode, corp, rnd)]["decoupled_2t"][0] / g[(mode, corp, rnd)]["direct_u8_1t"][0]
                for rnd in range(1, rounds + 1)
            ]
            r_m3a_xs = [
                g[(mode, corp, rnd)]["decoupled_2t"][0] / g[(mode, corp, rnd)]["m3a_lin_composed_2t"][0]
                for rnd in range(1, rounds + 1)
            ]
            r_bar_xs = [
                g[(mode, corp, rnd)]["decoupled_2t"][0] / g[(mode, corp, rnd)]["barrier_1t"][0]
                for rnd in range(1, rounds + 1)
            ]
            r_dir = log_gm_ci(r_dir_xs)
            r_m3a = log_gm_ci(r_m3a_xs)
            r_bar = log_gm_ci(r_bar_xs)

            line = f"{corp:<20} {arm_gbs['direct_u8_1t'][0]:6.3f} {arm_gbs['barrier_1t'][0]:6.3f} {arm_gbs['decoupled_2t'][0]:6.3f} "
            if mode == "stream":
                line += f"{arm_gbs['decoupled_2t_64k'][0]:6.3f} {arm_gbs['crc_offload_2t'][0]:6.3f} "
            line += (
                f"{arm_gbs['m3a_lin_composed_2t'][0]:6.3f} {arm_gbs['m1_lin_composed_2t'][0]:6.3f} "
                f"{arm_gbs['m0_branchless_composed_2t'][0]:6.3f} | "
                f"{r_dir[0]:.3f} [{r_dir[1]:.3f},{r_dir[2]:.3f}] | "
                f"{r_m3a[0]:.3f} [{r_m3a[1]:.3f},{r_m3a[2]:.3f}]"
            )
            print(line)
            summary[mode][corp] = {
                "gbs_gm": {k: round(v[0], 4) for k, v in arm_gbs.items()},
                "ratio_dec_vs_dir": [round(x, 4) for x in r_dir],
                "ratio_dec_vs_m3a": [round(x, 4) for x in r_m3a],
                "ratio_dec_vs_bar": [round(x, 4) for x in r_bar],
            }
    with open(os.path.join(DATA, "cp3_bench_summary.json"), "w") as f:
        json.dump(summary, f, indent=2)


def main():
    step = sys.argv[1] if len(sys.argv) > 1 else "all"
    if step in ("all", "cg"):
        run_cachegrind_matrix()
    if step in ("all", "bench"):
        rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 10
        run_ab(rounds)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
import os, re, subprocess, sys, json

W3 = "/home/antigravity/wt/ref-w3/research/integration_candidate/target/release/upigz_integration_candidate"
W5 = "/home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/target/release/upigz_w5_candidate"
W6 = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/w6_candidate/target/release/upigz_w6_candidate"

CORPORA = [
    ("cg_wd-16", "/home/antigravity/upigz-perf-corpora/cg_wd-16.json.gz", 16706190),
    ("cg_source-8", "/home/antigravity/upigz-perf-corpora/cg_source-8.tar.gz", 8388608),
    ("cg_binary-8", "/home/antigravity/upigz-perf-corpora/cg_binary-8.tar.gz", 8388608),
]

OUT_DIR = "/tmp/w6_cal_cg"
os.makedirs(OUT_DIR, exist_ok=True)

def run_cg(tag, bin_path, mode, arm, path, cb, threads):
    out_file = os.path.join(OUT_DIR, f"{tag}.cg")
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--cachegrind-out-file={out_file}",
        bin_path, "cg", mode, arm, path, str(cb), str(threads)
    ]
    res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"{tag} failed: {res.stderr}")
    # Parse summary line from cachegrind output file
    events = None
    summary = None
    with open(out_file) as f:
        for line in f:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith("summary:"):
                summary = [int(x) for x in line.split()[1:]]
    d = dict(zip(events, summary))
    return d, out_file

def sub_dict(a, b):
    return {k: max(0, a[k] - b[k]) for k in a}

ARMS = [
    ("w3_m3a", W3, "m3a_lin_composed"),
    ("w5_cand", W5, "w5_candidate"),
    ("w5_ht", W5, "w5_highthread"),
    ("w6_cand", W6, "w6_candidate"),
    ("w6_pal", W6, "w6_palette"),
    ("w6_sftok", W6, "w6_sftok"),
    ("w6_1t", W6, "direct_1t"),
]

# Measure `none` baselines once per binary per corpus
none_cache = {}
for cname, cpath, raw_b in CORPORA:
    for btag, bpath, barm in [("W3", W3, "m3a_lin_composed"), ("W5", W5, "w5_candidate"), ("W6", W6, "w6_candidate")]:
        d, _ = run_cg(f"none_{btag}_{cname}", bpath, "none", barm, cpath, 262144, 4)
        none_cache[(bpath, cname)] = d

results = []
print(f"{'corpus':<12} {'mode':<6} {'arm':<10} {'Ir/B':>7} {'D1m/B':>7} {'LLd/B':>7} {'DLmr':>9} {'DLmw':>9} {'Bcm/KB':>7} {'vs_W5_Ir':>9} {'vs_W3_Ir':>9}")
print("-" * 104)

for cname, cpath, raw_b in CORPORA:
    for mode in ["stream", "fresh"]:
        row_map = {}
        for atag, bpath, arm in ARMS:
            t = 1 if atag == "w6_1t" else 4
            tag = f"{cname}_{mode}_{atag}_t{t}"
            raw_d, cg_file = run_cg(tag, bpath, mode, arm, cpath, 262144, t)
            d = sub_dict(raw_d, none_cache[(bpath, cname)])
            row_map[atag] = (d, cg_file)
        w3_ir = row_map["w3_m3a"][0]["Ir"]
        w5_ir = row_map["w5_cand"][0]["Ir"]
        for atag, _, _ in ARMS:
            d, _ = row_map[atag]
            ir_b = d["Ir"] / raw_b
            d1m_b = (d["D1mr"] + d["D1mw"]) / raw_b
            lld_b = (d["DLmr"] + d["DLmw"]) / raw_b
            bcm_kb = (d["Bcm"] + d["Bim"]) / (raw_b / 1024.0)
            vs_w5 = (d["Ir"] / w5_ir - 1.0) * 100.0
            vs_w3 = (d["Ir"] / w3_ir - 1.0) * 100.0
            print(f"{cname:<12} {mode:<6} {atag:<10} {ir_b:7.2f} {d1m_b:7.4f} {lld_b:7.4f} {d['DLmr']:9d} {d['DLmw']:9d} {bcm_kb:7.2f} {vs_w5:+8.1f}% {vs_w3:+8.1f}%")
            results.append({"corpus": cname, "mode": mode, "arm": atag, "raw_b": raw_b, "net": d, "vs_w5_pct": vs_w5, "vs_w3_pct": vs_w3})
        print()

with open("/tmp/w6_cal_cg/summary.json", "w") as f:
    json.dump(results, f, indent=2)

# Print top functions for w6_cand on cg_wd-16 & cg_binary-8 (stream & fresh)
for cname in ["cg_wd-16", "cg_binary-8"]:
    for mode in ["stream", "fresh"]:
        cg_file = os.path.join(OUT_DIR, f"{cname}_{mode}_w6_cand_t4.cg")
        print(f"=== TOP HOTSPOTS: {cname} {mode} w6_cand ===")
        ann = subprocess.run(["cg_annotate", "--show=Ir,Dr,Dw,D1mr,D1mw,DLmr,DLmw,Bcm", "--sort=Ir", cg_file], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        lines = [l for l in ann.stdout.splitlines() if l.strip()]
        for l in lines[:32]:
            print(l)
        print()

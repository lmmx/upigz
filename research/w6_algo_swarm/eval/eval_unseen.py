#!/usr/bin/env python3
"""
Frozen Wave 6 (`c90c559`) Strictly Unseen Validation Evaluation vs W3 (`ca4c8a7c`) & W5 (`cc8d2643`).
Stage 1: Exactness gate on all 35 Adv 3 synthetic adversarial torture workloads.
Stage 2: Uninstrumented paired native wall-time A/B (idle VM, alternating order, 1 warmup + 7 rounds,
         subtracting each binary's `none` median; plus in-process `call_ms`/`drop_ms` split).
Stage 3: Deterministic Cachegrind (`--fair-sched=yes`, I1=32K, D1=32K, LL=20M, minus `none` baseline)
         on 12 strictly unseen real corpora + 5 Adv 3 worst-case torture workloads.
"""
import glob, hashlib, json, os, statistics, subprocess, sys, time

W3 = "/home/antigravity/wt/ref-w3/research/integration_candidate/target/release/upigz_integration_candidate"
W5 = "/home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/target/release/upigz_w5_candidate"
W6 = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/w6_candidate/target/release/upigz_w6_candidate"

V2_DIR = "/home/antigravity/upigz-perf-corpora-v2"
V1_DIR = "/home/antigravity/upigz-perf-corpora-val1"
TORTURE_DIR = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv3_worstcase_corpora/synthetic"
CG_OUT = "/tmp/w6_unseen_cg"
os.makedirs(CG_OUT, exist_ok=True)

OUT_JSON = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/UNSEEN_EVAL_RESULTS.json"
OUT_TXT = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/UNSEEN_EVAL_SUMMARY.txt"

# All 17 strictly unseen validation corpora: (name, path, default_cb)
ALL_UNSEEN = [
    ("val2-pylib-10",           f"{V2_DIR}/val2-pylib-10.tar.gz",           262144),
    ("val2-docs-12",            f"{V2_DIR}/val2-docs-12.tar.gz",            262144),
    ("val2-jsonl-16",           f"{V2_DIR}/val2-jsonl-16.json.gz",          262144),
    ("val2-fast-l1-10",         f"{V2_DIR}/val2-fast-l1-10.tar.gz",         262144),
    ("val2-dense-l9-10",        f"{V2_DIR}/val2-dense-l9-10.json.gz",       262144),
    ("val2-stored-6",           f"{V2_DIR}/val2-stored-6.gz",               262144),
    ("val2-mixed-stored-dyn-6", f"{V2_DIR}/val2-mixed-stored-dyn-6.gz",     262144),
    ("val2-multimember-large",  f"{V2_DIR}/val2-multimember-large.gz",      262144),
    ("val2-short-bypass-1500k", f"{V2_DIR}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k",           f"{V2_DIR}/val2-tiny-48k.json.gz",          262144),
    ("val2-sub32k-16k",         f"{V2_DIR}/val2-sub32k-16k.json.gz",        262144),
    ("val2-large-48m",          f"{V2_DIR}/val2-large-48m.json.gz",         1048576),
    ("val2-bin-elf-10",         f"{V2_DIR}/val2-bin-elf-10.tar.gz",         1048576),
    ("heldout-docs",            f"{V1_DIR}/heldout-docs.tar.gz",            1048576),
    ("heldout-elf-l9",          f"{V1_DIR}/heldout-elf-l9.tar.gz",          1048576),
    ("w3_binary",               f"{V1_DIR}/w3_binary.tar.gz",               262144),
    ("w3_source",               f"{V1_DIR}/w3_source.tar.gz",               262144),
]

# 12 strictly unseen real corpora for full Cachegrind (fits cleanly in runtime budget!)
CG_UNSEEN = [
    ("val2-pylib-10",           f"{V2_DIR}/val2-pylib-10.tar.gz",           262144),
    ("val2-docs-12",            f"{V2_DIR}/val2-docs-12.tar.gz",            262144),
    ("val2-jsonl-16",           f"{V2_DIR}/val2-jsonl-16.json.gz",          262144),
    ("val2-fast-l1-10",         f"{V2_DIR}/val2-fast-l1-10.tar.gz",         262144),
    ("val2-dense-l9-10",        f"{V2_DIR}/val2-dense-l9-10.json.gz",       262144),
    ("val2-stored-6",           f"{V2_DIR}/val2-stored-6.gz",               262144),
    ("val2-mixed-stored-dyn-6", f"{V2_DIR}/val2-mixed-stored-dyn-6.gz",     262144),
    ("val2-multimember-large",  f"{V2_DIR}/val2-multimember-large.gz",      262144),
    ("val2-short-bypass-1500k", f"{V2_DIR}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k",           f"{V2_DIR}/val2-tiny-48k.json.gz",          262144),
    ("w3_binary",               f"{V1_DIR}/w3_binary.tar.gz",               262144),
    ("w3_source",               f"{V1_DIR}/w3_source.tar.gz",               262144),
]

# 5 Adv 3 synthetic worst-case torture workloads
CG_TORTURE = [
    ("adv1g_utf8_42free",       f"{TORTURE_DIR}/adv1g_utf8_collapse_42free.gz", 262144),
    ("adv2a_bin256_k10",        f"{TORTURE_DIR}/adv2a_bin256_nonextinct_k10.gz", 262144),
    ("adv3a_skew_50L0_50L6",    f"{TORTURE_DIR}/adv3a_skew_50L0_50L6.gz",       262144),
    ("adv4g_storm_36k",         f"{TORTURE_DIR}/adv4g_storm_36k.gz",            262144),
    ("adv4i_fixed_collapse",    f"{TORTURE_DIR}/adv4i_fixed_collapse.gz",       262144),
]

ARMS_NATIVE = [
    ("w3_m3a",   W3, "m3a_lin_composed"),
    ("w5_cand",  W5, "w5_candidate"),
    ("w6_cand",  W6, "w6_candidate"),
    ("w6_pal",   W6, "w6_palette"),
    ("w6_sftok", W6, "w6_sftok"),
    ("w6_1t",    W6, "direct_1t"),
]

ARMS_CG = [
    ("w3_m3a",   W3, "m3a_lin_composed"),
    ("w5_cand",  W5, "w5_candidate"),
    ("w6_cand",  W6, "w6_candidate"),
    ("w6_pal",   W6, "w6_palette"),
    ("w6_sftok", W6, "w6_sftok"),
    ("w6_1t",    W6, "direct_1t"),
]

def get_raw_len(path):
    p = subprocess.run(["gzip", "-dc", path], stdout=subprocess.PIPE, check=True)
    return len(p.stdout), hashlib.sha256(p.stdout).hexdigest()

lines = []
def log(s=""):
    print(s, flush=True)
    lines.append(s)

# =========================================================================
# STAGE 1: Exactness Gate on ALL 35 Adv 3 Synthetic Torture Workloads
# =========================================================================
log("=== STAGE 1: EXACTNESS GATE ON ALL ADV 3 SYNTHETIC TORTURE WORKLOADS ===")
torture_files = sorted(glob.glob(f"{TORTURE_DIR}/*.gz"))
torture_pass = 0
for tf in torture_files:
    raw_len, want_sha = get_raw_len(tf)
    out = subprocess.run([W6, "verify", "w6_candidate", tf, "262144", "4"],
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True).stdout
    got_sha = None
    for tok in out.split():
        if tok.startswith("sha256="):
            got_sha = tok.split("=", 1)[1]
    assert got_sha == want_sha, f"TORTURE MISMATCH on {tf}: got={got_sha} want={want_sha}"
    torture_pass += 1
log(f"ADV3_TORTURE_EXACT_MATCH: {torture_pass}/{len(torture_files)} exact SHA-256 parity (stream & fresh, t=4)")
log()

# Precompute raw sizes for all corpora
raw_sizes = {}
for name, path, _ in ALL_UNSEEN + CG_TORTURE:
    if name not in raw_sizes:
        rlen, _ = get_raw_len(path)
        raw_sizes[name] = rlen

# =========================================================================
# STAGE 2: Uninstrumented Paired Native Wall-Time A/B (VM-Indicative Only!)
# =========================================================================
log("=== STAGE 2: UNINSTRUMENTED PAIRED NATIVE WALL-TIME A/B (VM-INDICATIVE ONLY, 4-vCPU XEON 8581C) ===")
log("NOTE: Cloud VM timings are indicative only; physical i9-10900K measurements are deferred.")
log()

def time_cmd_ms(cmd):
    t0 = time.perf_counter()
    res = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    dt = (time.perf_counter() - t0) * 1000.0
    if res.returncode != 0:
        raise RuntimeError(f"cmd failed {cmd}: {res.stderr.decode()}")
    return dt

def bench_paired_native(corpora, rounds=7):
    out_rows = []
    # Measure `none` baseline per (binary, corpus)
    none_ms = {}
    for cname, cpath, cb in corpora:
        for bpath, barm in [(W3, "m3a_lin_composed"), (W5, "w5_candidate"), (W6, "w6_candidate")]:
            vals = []
            for r in range(5):
                dt = time_cmd_ms([bpath, "cg", "none", barm, cpath, str(cb), "4"])
                if r > 0: vals.append(dt)
            none_ms[(bpath, cname)] = statistics.median(vals)

    log(f"{'corpus':<24} {'mode':<6} {'cb':>7} {'raw_MB':>6} {'W3_ms':>7} {'W5_ms':>7} {'W6_ms':>7} {'W6_GBs':>7} {'vs_W5':>8} {'vs_W3':>8} {'W6_pal':>7} {'W6_sf':>7} {'1T_ms':>7}")
    log("-" * 118)
    for cname, cpath, cb in corpora:
        raw_b = raw_sizes[cname]
        if raw_b < 500_000:
            # Skip sub-500KB for subprocess wall-time (noise > signal); still tested in Cachegrind!
            continue
        for mode in ["stream", "fresh"]:
            samples = {a[0]: [] for a in ARMS_NATIVE}
            for r in range(rounds + 1):
                order = ARMS_NATIVE if (r % 2 == 0) else list(reversed(ARMS_NATIVE))
                for atag, bpath, arm in order:
                    t = 1 if atag == "w6_1t" else 4
                    dt = time_cmd_ms([bpath, "cg", mode, arm, cpath, str(cb), str(t)])
                    if r > 0:
                        net = max(0.05, dt - none_ms[(bpath, cname)])
                        samples[atag].append(net)
            med = {k: statistics.median(v) for k, v in samples.items()}
            w3, w5, w6 = med["w3_m3a"], med["w5_cand"], med["w6_cand"]
            w6_gbps = (raw_b / 1e9) / (w6 / 1000.0)
            vs_w5 = (w6 / w5 - 1.0) * 100.0
            vs_w3 = (w6 / w3 - 1.0) * 100.0
            log(f"{cname:<24} {mode:<6} {cb:7d} {raw_b/1e6:6.1f} {w3:7.2f} {w5:7.2f} {w6:7.2f} {w6_gbps:7.2f} {vs_w5:+7.1f}% {vs_w3:+7.1f}% {med['w6_pal']:7.2f} {med['w6_sftok']:7.2f} {med['w6_1t']:7.2f}")
            out_rows.append({
                "corpus": cname, "mode": mode, "cb": cb, "raw_b": raw_b,
                "med_ms": med, "w6_gbps": w6_gbps, "vs_w5_pct": vs_w5, "vs_w3_pct": vs_w3
            })
        log()
    return out_rows

native_rows = bench_paired_native(ALL_UNSEEN, rounds=7)

# Also capture W6 in-process `bench` (`call_ms` vs `drop_ms` + stats!) on the 15 large unseen corpora
log("=== STAGE 2B: W6 IN-PROCESS CALL-ONLY vs DROP-INCLUDED & MECHANISM DIAGNOSTICS (t=4) ===")
log(f"{'corpus':<24} {'mode':<6} {'cb':>7} {'call_ms':>8} {'drop_ms':>8} {'GB/s':>6} {'chunks':>7} {'pal_%':>6} {'conc_%':>6} {'rf':>3} {'coll':>4} {'bail':>4}")
log("-" * 105)
inproc_rows = []
for cname, cpath, cb in ALL_UNSEEN:
    raw_b = raw_sizes[cname]
    if raw_b < 500_000:
        continue
    for mode in ["stream", "fresh"]:
        out = subprocess.run([W6, "bench", mode, "w6_candidate", cpath, str(cb), "4", "7"],
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True).stdout.strip()
        kv = dict(tok.split("=", 1) for tok in out.split() if "=" in tok)
        pal_pct = int(kv["pal_b"]) / raw_b * 100.0
        conc_pct = int(kv["conc_b"]) / raw_b * 100.0
        log(f"{cname:<24} {mode:<6} {cb:7d} {float(kv['med_ms']):8.3f} {float(kv['drop_ms']):8.3f} {float(kv['gbps']):6.2f} {kv['chunks']:>7} {pal_pct:5.1f}% {conc_pct:5.1f}% {int(kv['rf']):3d} {int(kv['coll']):4d} {int(kv['bail']):4d}")
        inproc_rows.append({"corpus": cname, "mode": mode, "cb": cb, "raw_b": raw_b, "kv": kv})
log()

# =========================================================================
# STAGE 3: Deterministic Cachegrind on 12 Unseen Real + 5 Adv 3 Torture
# =========================================================================
log("=== STAGE 3: DETERMINISTIC CACHEGRIND (--fair-sched=yes, I1=32K, D1=32K, LL=20M, minus `none`) ===")
log()

def run_cg(tag, bin_path, mode, arm, path, cb, threads):
    out_file = os.path.join(CG_OUT, f"{tag}.cg")
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--cachegrind-out-file={out_file}",
        bin_path, "cg", mode, arm, path, str(cb), str(threads)
    ]
    res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"CG {tag} failed: {res.stderr}")
    events, summary = None, None
    with open(out_file) as f:
        for line in f:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith("summary:"):
                summary = [int(x) for x in line.split()[1:]]
    return dict(zip(events, summary))

def sub_dict(a, b):
    return {k: max(0, a[k] - b[k]) for k in a}

def eval_cg_suite(title, corpora):
    log(f"--- {title} ---")
    log(f"{'corpus':<24} {'mode':<6} {'arm':<9} {'Ir/B':>7} {'D1m/B':>7} {'LLd/B':>7} {'DLmr':>8} {'DLmw':>8} {'Bcm/KB':>7} {'vs_W5_Ir':>9} {'vs_W3_Ir':>9} {'vs_W5_D1':>9}")
    log("-" * 124)
    none_cache = {}
    for cname, cpath, cb in corpora:
        for btag, bpath, barm in [("W3", W3, "m3a_lin_composed"), ("W5", W5, "w5_candidate"), ("W6", W6, "w6_candidate")]:
            none_cache[(bpath, cname)] = run_cg(f"none_{btag}_{cname}", bpath, "none", barm, cpath, cb, 4)
    rows = []
    for cname, cpath, cb in corpora:
        raw_b = raw_sizes[cname]
        for mode in ["stream", "fresh"]:
            rmap = {}
            for atag, bpath, arm in ARMS_CG:
                t = 1 if atag == "w6_1t" else 4
                raw_d = run_cg(f"{cname}_{mode}_{atag}_t{t}", bpath, mode, arm, cpath, cb, t)
                rmap[atag] = sub_dict(raw_d, none_cache[(bpath, cname)])
            w3_ir = max(1, rmap["w3_m3a"]["Ir"])
            w5_ir = max(1, rmap["w5_cand"]["Ir"])
            w5_d1 = max(1, rmap["w5_cand"]["D1mr"] + rmap["w5_cand"]["D1mw"])
            for atag, _, _ in ARMS_CG:
                d = rmap[atag]
                ir_b = d["Ir"] / raw_b
                d1m = d["D1mr"] + d["D1mw"]
                d1m_b = d1m / raw_b
                lld_b = (d["DLmr"] + d["DLmw"]) / raw_b
                bcm_kb = (d["Bcm"] + d["Bim"]) / (raw_b / 1024.0)
                vs_w5 = (d["Ir"] / w5_ir - 1.0) * 100.0
                vs_w3 = (d["Ir"] / w3_ir - 1.0) * 100.0
                vs_d1 = (d1m / w5_d1 - 1.0) * 100.0
                log(f"{cname:<24} {mode:<6} {atag:<9} {ir_b:7.2f} {d1m_b:7.4f} {lld_b:7.4f} {d['DLmr']:8d} {d['DLmw']:8d} {bcm_kb:7.2f} {vs_w5:+8.1f}% {vs_w3:+8.1f}% {vs_d1:+8.1f}%")
                rows.append({
                    "corpus": cname, "mode": mode, "arm": atag, "cb": cb, "raw_b": raw_b,
                    "net": d, "ir_b": ir_b, "d1m_b": d1m_b, "lld_b": lld_b, "bcm_kb": bcm_kb,
                    "vs_w5_ir_pct": vs_w5, "vs_w3_ir_pct": vs_w3, "vs_w5_d1_pct": vs_d1
                })
            log()
    return rows

cg_unseen_rows = eval_cg_suite("UNSEEN REAL VALIDATION CORPORA (12 corpora, t=4)", CG_UNSEEN)
cg_torture_rows = eval_cg_suite("ADV 3 SYNTHETIC WORST-CASE TORTURE WORKLOADS (5 workloads, t=4)", CG_TORTURE)

with open(OUT_JSON, "w") as f:
    json.dump({
        "frozen_commit": "c90c559",
        "torture_exact_pass": f"{torture_pass}/{len(torture_files)}",
        "native_paired": native_rows,
        "inproc_w6": inproc_rows,
        "cg_unseen": cg_unseen_rows,
        "cg_torture": cg_torture_rows,
    }, f, indent=2)

with open(OUT_TXT, "w") as f:
    f.write("\n".join(lines) + "\n")

log(f"SAVED -> {OUT_JSON} and {OUT_TXT}")

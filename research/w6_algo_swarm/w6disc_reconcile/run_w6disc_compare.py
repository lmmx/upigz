#!/usr/bin/env python3
"""Matched stream-mode Cachegrind comparison of frozen W6 dual-IR arms against
w6-discovery (`research/w6-discovery@08209bd`: `w6_stream_ht` FixedCaller and
`w6_candidate` AdaptiveW6).

Uses the exact same Cachegrind flags as `eval/eval_unseen.py`:
  --fair-sched=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64
  --cache-sim=yes --branch-sim=yes
with each binary's own `none` baseline subtracted per corpus.
Also runs a 3-corpus cross-binary sanity check comparing `w6-discovery`'s
in-tree `w5_highthread` against `ref-w5-cc8d`'s `w5_cand`.
"""
import json
import os
import subprocess
import time

W6D = "/home/antigravity/wt/ref-w6disc/research/w6_candidate/target/release/upigz_w6_candidate"
V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"
CAL = "/home/antigravity/upigz-perf-corpora"
TORT = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv3_worstcase_corpora/synthetic"
HERE = os.path.dirname(os.path.abspath(__file__))
CG_OUT = "/tmp/w6_w6disc_cg"
os.makedirs(CG_OUT, exist_ok=True)

CG_UNSEEN = [
    ("val2-pylib-10",           f"{V2}/val2-pylib-10.tar.gz",           262144),
    ("val2-docs-12",            f"{V2}/val2-docs-12.tar.gz",            262144),
    ("val2-jsonl-16",           f"{V2}/val2-jsonl-16.json.gz",          262144),
    ("val2-fast-l1-10",         f"{V2}/val2-fast-l1-10.tar.gz",         262144),
    ("val2-dense-l9-10",        f"{V2}/val2-dense-l9-10.json.gz",       262144),
    ("val2-stored-6",           f"{V2}/val2-stored-6.gz",               262144),
    ("val2-mixed-stored-dyn-6", f"{V2}/val2-mixed-stored-dyn-6.gz",     262144),
    ("val2-multimember-large",  f"{V2}/val2-multimember-large.gz",      262144),
    ("val2-short-bypass-1500k", f"{V2}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k",           f"{V2}/val2-tiny-48k.json.gz",          262144),
    ("w3_binary",               f"{V1}/w3_binary.tar.gz",               262144),
    ("w3_source",               f"{V1}/w3_source.tar.gz",               262144),
]

CG_TORTURE = [
    ("adv1g_utf8_42free",       f"{TORT}/adv1g_utf8_collapse_42free.gz", 262144),
    ("adv2a_bin256_k10",        f"{TORT}/adv2a_bin256_nonextinct_k10.gz", 262144),
    ("adv3a_skew_50L0_50L6",    f"{TORT}/adv3a_skew_50L0_50L6.gz",       262144),
    ("adv4g_storm_36k",         f"{TORT}/adv4g_storm_36k.gz",            262144),
    ("adv4i_fixed_collapse",    f"{TORT}/adv4i_fixed_collapse.gz",       262144),
]

CG_CAL = [
    ("cg_wd-16",                f"{CAL}/cg_wd-16.json.gz",               262144),
    ("cg_source-8",             f"{CAL}/cg_source-8.tar.gz",             262144),
    ("cg_binary-8",             f"{CAL}/cg_binary-8.tar.gz",             262144),
]

SANITY_CORPORA = {"cg_wd-16", "val2-pylib-10", "w3_binary"}


def raw_len(path):
    p = subprocess.run(["gzip", "-dc", path], stdout=subprocess.PIPE, check=True)
    return len(p.stdout)


def run_cg(tag, mode, arm, path, cb, t=4):
    out = os.path.join(CG_OUT, f"{tag}.cg")
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--cachegrind-out-file={out}",
        W6D, "cg", mode, arm, path, str(cb), str(t),
    ]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        return {"error": r.stderr[-600:]}
    ev = sm = None
    with open(out) as f:
        for line in f:
            if line.startswith("events:"):
                ev = line.split()[1:]
            elif line.startswith("summary:"):
                sm = [int(x) for x in line.split()[1:]]
    return dict(zip(ev, sm))


def sub_dict(a, b):
    return {k: max(0, a[k] - b[k]) for k in a}


def main():
    sha = subprocess.run(["sha256sum", W6D], capture_output=True, text=True, check=True).stdout.split()[0]
    res = {
        "w6disc_commit": "08209bd",
        "w6disc_binary": W6D,
        "w6disc_binary_sha256": sha,
        "cg_flags": "--fair-sched=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --cache-sim=yes --branch-sim=yes",
        "unseen": {},
        "torture": {},
        "cal": {},
    }
    t0 = time.time()
    for group_name, corpora in [("unseen", CG_UNSEEN), ("torture", CG_TORTURE), ("cal", CG_CAL)]:
        for name, path, cb in corpora:
            rb = raw_len(path)
            none = run_cg(f"none_{name}", "none", "w6_stream_ht", path, cb, 4)
            ht = run_cg(f"ht_{name}", "stream", "w6_stream_ht", path, cb, 4)
            cand = run_cg(f"cand_{name}", "stream", "w6_candidate", path, cb, 4)
            entry = {
                "cb": cb,
                "raw_b": rb,
                "none": none,
                "w6_stream_ht": ht,
                "w6disc_cand": cand,
                "net_w6_stream_ht": sub_dict(ht, none) if "error" not in ht and "error" not in none else None,
                "net_w6disc_cand": sub_dict(cand, none) if "error" not in cand and "error" not in none else None,
            }
            if name in SANITY_CORPORA:
                w5ht = run_cg(f"w5ht_{name}", "stream", "w5_highthread", path, cb, 4)
                entry["w6disc_w5_highthread"] = w5ht
                entry["net_w6disc_w5_highthread"] = sub_dict(w5ht, none) if "error" not in w5ht and "error" not in none else None
            res[group_name][name] = entry
            print(f"[{group_name}] {name:24s} done {time.time()-t0:6.1f}s ht_Ir/B={entry['net_w6_stream_ht']['Ir']/rb:.2f} cand_Ir/B={entry['net_w6disc_cand']['Ir']/rb:.2f}", flush=True)
    out_path = os.path.join(HERE, "w6disc_raw.json")
    with open(out_path, "w") as f:
        json.dump(res, f, indent=2)
    print(f"wrote {out_path} ({os.path.getsize(out_path)} bytes)")


if __name__ == "__main__":
    main()

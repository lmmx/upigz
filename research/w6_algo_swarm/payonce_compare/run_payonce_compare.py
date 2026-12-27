#!/usr/bin/env python3
"""Fresh-mode comparison of the frozen W6 arms against the pay-once prototype.

The pay-once prototype (`research/fresh-output-pay-once@3eeefa0`, `decode_fresh_pay_once`) is
fresh-only. This script:

  1. Runs its own `parity` mode (byte equality vs W3 `m3a_lin_composed`, t = 1, 2, 4) on the
     17 unseen corpora and all 47 Adv 3 stress workloads.
  2. Runs Cachegrind with exactly the flags used by `eval/eval_unseen.py` (fresh, t = 4, same
     chunk size per corpus) for `pay_once_fresh` and the pay-once binary's `none` baseline, on
     the 12 unseen real corpora, 5 stress workloads and 3 calibration corpora that already have
     W3/W5/W6 rows. It also runs the pay-once binary's in-tree `w3_m3a_lin_composed` arm on three
     corpora to check that numbers from different binaries can be compared.

Nothing here feeds back into any W6 code. W6 is frozen at c90c559.
"""
import json, os, subprocess, sys, time

PO = "/home/antigravity/wt/ref-payonce/research/fresh_output_pay_once/target/release/upigz_fresh_pay_once"
V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"
CAL = "/home/antigravity/upigz-perf-corpora"
TORT = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv3_worstcase_corpora/synthetic"
HERE = os.path.dirname(os.path.abspath(__file__))
CG_OUT = "/tmp/w6_payonce_cg"
os.makedirs(CG_OUT, exist_ok=True)

ALL_UNSEEN = [
    ("val2-pylib-10", f"{V2}/val2-pylib-10.tar.gz", 262144),
    ("val2-docs-12", f"{V2}/val2-docs-12.tar.gz", 262144),
    ("val2-jsonl-16", f"{V2}/val2-jsonl-16.json.gz", 262144),
    ("val2-fast-l1-10", f"{V2}/val2-fast-l1-10.tar.gz", 262144),
    ("val2-dense-l9-10", f"{V2}/val2-dense-l9-10.json.gz", 262144),
    ("val2-stored-6", f"{V2}/val2-stored-6.gz", 262144),
    ("val2-mixed-stored-dyn-6", f"{V2}/val2-mixed-stored-dyn-6.gz", 262144),
    ("val2-multimember-large", f"{V2}/val2-multimember-large.gz", 262144),
    ("val2-short-bypass-1500k", f"{V2}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k", f"{V2}/val2-tiny-48k.json.gz", 262144),
    ("val2-sub32k-16k", f"{V2}/val2-sub32k-16k.json.gz", 262144),
    ("val2-large-48m", f"{V2}/val2-large-48m.json.gz", 1048576),
    ("val2-bin-elf-10", f"{V2}/val2-bin-elf-10.tar.gz", 1048576),
    ("heldout-docs", f"{V1}/heldout-docs.tar.gz", 1048576),
    ("heldout-elf-l9", f"{V1}/heldout-elf-l9.tar.gz", 1048576),
    ("w3_binary", f"{V1}/w3_binary.tar.gz", 262144),
    ("w3_source", f"{V1}/w3_source.tar.gz", 262144),
]
CG_SET = [c for c in ALL_UNSEEN if c[0] in {
    "val2-pylib-10", "val2-docs-12", "val2-jsonl-16", "val2-fast-l1-10", "val2-dense-l9-10",
    "val2-stored-6", "val2-mixed-stored-dyn-6", "val2-multimember-large",
    "val2-short-bypass-1500k", "val2-tiny-48k", "w3_binary", "w3_source"}]
CG_TORT = [
    ("adv1g_utf8_42free", f"{TORT}/adv1g_utf8_collapse_42free.gz", 262144),
    ("adv2a_bin256_k10", f"{TORT}/adv2a_bin256_nonextinct_k10.gz", 262144),
    ("adv3a_skew_50L0_50L6", f"{TORT}/adv3a_skew_50L0_50L6.gz", 262144),
    ("adv4g_storm_36k", f"{TORT}/adv4g_storm_36k.gz", 262144),
    ("adv4i_fixed_collapse", f"{TORT}/adv4i_fixed_collapse.gz", 262144),
]
CG_CAL = [
    ("cg_wd-16", f"{CAL}/cg_wd-16.json.gz", 262144),
    ("cg_source-8", f"{CAL}/cg_source-8.tar.gz", 262144),
    ("cg_binary-8", f"{CAL}/cg_binary-8.tar.gz", 262144),
]


def parity(path, cb):
    p = subprocess.run([PO, "parity", path, "1,2,4", str(cb)], capture_output=True, text=True)
    rows = [json.loads(l) for l in p.stdout.splitlines() if l.startswith("{")]
    return {"rc": p.returncode, "rows": rows, "stderr_tail": p.stderr[-400:]}


def run_cg(tag, arm, mode, path, cb, t=4):
    out = os.path.join(CG_OUT, f"{tag}.cg")
    cmd = ["valgrind", "--tool=cachegrind", "--fair-sched=yes",
           "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
           "--cache-sim=yes", "--branch-sim=yes", f"--cachegrind-out-file={out}",
           PO, "cg", arm, mode, path, str(t), str(cb)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        return {"error": r.stderr[-600:]}
    ev = sm = None
    for line in open(out):
        if line.startswith("events:"):
            ev = line.split()[1:]
        elif line.startswith("summary:"):
            sm = [int(x) for x in line.split()[1:]]
    return dict(zip(ev, sm))


def main():
    res = {"pay_once_commit": "3eeefa0", "pay_once_binary": PO, "parity": {}, "cg": {}}
    sha = subprocess.run(["sha256sum", PO], capture_output=True, text=True).stdout.split()[0]
    res["pay_once_binary_sha256"] = sha
    t0 = time.time()
    tort_all = sorted(f for f in os.listdir(TORT) if f.endswith(".gz"))
    for name, path, cb in ALL_UNSEEN + [(f[:-3], f"{TORT}/{f}", 262144) for f in tort_all]:
        res["parity"][name] = parity(path, cb)
        ok = res["parity"][name]["rc"] == 0 and len(res["parity"][name]["rows"]) == 3
        print(f"parity {name:36s} {'PASS' if ok else 'FAIL'}", flush=True)
    for name, path, cb in CG_SET + CG_TORT + CG_CAL:
        none = run_cg(f"none_{name}", "none", "fresh", path, cb)
        po = run_cg(f"po_{name}", "pay_once_fresh", "fresh", path, cb)
        res["cg"][name] = {"cb": cb, "none": none, "pay_once_fresh": po}
        print(f"cg {name:28s} done {time.time()-t0:7.1f}s", flush=True)
    for name, path, cb in [c for c in CG_SET + CG_CAL if c[0] in ("w3_binary", "val2-pylib-10", "cg_wd-16")]:
        res["cg"][name]["po_bin_w3_m3a"] = run_cg(f"pow3_{name}", "w3_m3a_lin_composed", "fresh", path, cb)
    with open(os.path.join(HERE, "payonce_raw.json"), "w") as f:
        json.dump(res, f, indent=1)
    print("wrote payonce_raw.json")


if __name__ == "__main__":
    main()

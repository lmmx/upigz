#!/usr/bin/env python3
"""Independent audit of raw Cachegrind files in /tmp/w6_unseen_cg/ against
UNSEEN_EVAL_RESULTS.json and UNSEEN_EVAL_SUMMARY.txt, plus determinism
re-runs on 4 unseen cells and independent win/loss tallies.
"""
import json
import os
import re
import subprocess
import sys

REPO = "/home/antigravity/lmmx/upigz"
HERE = os.path.dirname(os.path.abspath(__file__))
CG_DIR = "/tmp/w6_unseen_cg"

W3 = "/home/antigravity/wt/ref-w3/research/integration_candidate/target/release/upigz_integration_candidate"
W5 = "/home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/target/release/upigz_w5_candidate"
W6 = f"{REPO}/research/w6_algo_swarm/w6_candidate/target/release/upigz_w6_candidate"

V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"


def parse_cg(path):
    events = summary = None
    with open(path) as f:
        for line in f:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith("summary:"):
                summary = [int(x) for x in line.split()[1:]]
    if not events or not summary:
        raise ValueError(f"missing events/summary in {path}")
    return dict(zip(events, summary))


def sub_dict(a, b):
    return {k: max(0, a[k] - b[k]) for k in a}


def run_cg(out_path, bin_path, mode, arm, path, cb, t=4):
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--cachegrind-out-file={out_path}",
        bin_path, "cg", mode, arm, path, str(cb), str(t),
    ]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"CG failed: {r.stderr[-400:]}")
    return parse_cg(out_path)


def arm_to_btag(arm):
    if arm == "w3_m3a":
        return "W3"
    if arm == "w5_cand":
        return "W5"
    return "W6"


def main():
    do_rerun = "--rerun" in sys.argv
    un = json.load(open(f"{REPO}/research/w6_algo_swarm/UNSEEN_EVAL_RESULTS.json"))
    summary_txt = open(f"{REPO}/research/w6_algo_swarm/UNSEEN_EVAL_SUMMARY.txt").read()
    files = sorted(os.listdir(CG_DIR))

    # 1. Verify every row in cg_unseen (144) and cg_torture (60) against raw .cg files
    mismatches = []
    max_abs_diff = 0
    checked_json = 0
    for suite_key in ["cg_unseen", "cg_torture"]:
        for row in un[suite_key]:
            corpus = row["corpus"]
            mode = row["mode"]
            arm = row["arm"]
            btag = arm_to_btag(arm)
            t = 1 if arm == "w6_1t" else 4
            none_file = os.path.join(CG_DIR, f"none_{btag}_{corpus}.cg")
            run_file = os.path.join(CG_DIR, f"{corpus}_{mode}_{arm}_t{t}.cg")
            if not os.path.exists(none_file) or not os.path.exists(run_file):
                mismatches.append({"suite": suite_key, "corpus": corpus, "mode": mode, "arm": arm, "error": f"missing_raw_cg: {run_file}"})
                continue
            recomp = sub_dict(parse_cg(run_file), parse_cg(none_file))
            for k, v in recomp.items():
                dv = abs(v - row["net"][k])
                if dv > max_abs_diff:
                    max_abs_diff = dv
                if dv != 0:
                    mismatches.append({"suite": suite_key, "corpus": corpus, "mode": mode, "arm": arm, "metric": k, "raw": v, "json": row["net"][k]})
            checked_json += 1

    # 2. Verify every printed Stage 3 row in UNSEEN_EVAL_SUMMARY.txt (rounding check)
    line_re = re.compile(
        r"^(\S+)\s+(stream|fresh)\s+(\S+)\s+([0-9.]+)\s+([0-9.]+)\s+([0-9.]+)\s+(\d+)\s+(\d+)\s+([0-9.]+)\s+([+-][0-9.]+)%\s+([+-][0-9.]+)%\s+([+-][0-9.]+)%$"
    )
    txt_rows = {}
    for line in summary_txt.splitlines():
        m = line_re.match(line.strip())
        if m:
            txt_rows[(m.group(1), m.group(2), m.group(3))] = {
                "ir_b": float(m.group(4)),
                "d1m_b": float(m.group(5)),
                "lld_b": float(m.group(6)),
                "dlmr": int(m.group(7)),
                "dlmw": int(m.group(8)),
                "bcm_kb": float(m.group(9)),
                "vs_w5_ir": float(m.group(10)),
                "vs_w3_ir": float(m.group(11)),
                "vs_w5_d1": float(m.group(12)),
            }

    idx = {}
    for r in un["cg_unseen"] + un["cg_torture"]:
        idx[(r["corpus"], r["mode"], r["arm"])] = r

    txt_mismatches = []
    max_txt_ir_diff = 0.0
    max_txt_pct_diff = 0.0
    for key, tr in txt_rows.items():
        corpus, mode, arm = key
        r = idx[key]
        rb = r["raw_b"]
        n = r["net"]
        w5 = idx[(corpus, mode, "w5_cand")]["net"]
        w3 = idx[(corpus, mode, "w3_m3a")]["net"]
        ir_b = n["Ir"] / rb
        d1m_b = (n["D1mr"] + n["D1mw"]) / rb
        lld_b = (n["DLmr"] + n["DLmw"]) / rb
        # Note: eval_unseen.py prints `(Bcm + Bim) / (raw_b / 1024.0)` under column header `Bcm/KB`
        bcm_kb = (n["Bcm"] + n["Bim"]) / (rb / 1024.0)
        vs_w5_ir = (n["Ir"] / w5["Ir"] - 1.0) * 100.0
        vs_w3_ir = (n["Ir"] / w3["Ir"] - 1.0) * 100.0
        d1_w5 = (w5["D1mr"] + w5["D1mw"])
        vs_w5_d1 = ((n["D1mr"] + n["D1mw"]) / d1_w5 - 1.0) * 100.0

        di = abs(tr["ir_b"] - ir_b)
        dp = max(abs(tr["vs_w5_ir"] - vs_w5_ir), abs(tr["vs_w3_ir"] - vs_w3_ir), abs(tr["vs_w5_d1"] - vs_w5_d1))
        max_txt_ir_diff = max(max_txt_ir_diff, di)
        max_txt_pct_diff = max(max_txt_pct_diff, dp)
        if di > 0.006 or abs(tr["d1m_b"] - d1m_b) > 0.00006 or abs(tr["lld_b"] - lld_b) > 0.00006 or tr["dlmr"] != n["DLmr"] or tr["dlmw"] != n["DLmw"] or abs(tr["bcm_kb"] - bcm_kb) > 0.006 or dp > 0.06:
            txt_mismatches.append({"key": key, "txt": tr, "recomp_ir": ir_b, "recomp_bcm_kib": bcm_kb, "recomp_vs_w5_ir": vs_w5_ir, "recomp_vs_w3_ir": vs_w3_ir, "recomp_vs_w5_d1": vs_w5_d1})

    # 3. Independent win/loss tallies
    overlap_flagged = {"val2-pylib-10", "w3_source"}
    tallies = {}
    for suite_key in ["cg_unseen_disjoint_10", "cg_unseen", "cg_torture"]:
        tallies[suite_key] = {}
        if suite_key == "cg_unseen_disjoint_10":
            corpora = sorted({r["corpus"] for r in un["cg_unseen"] if r["corpus"] not in overlap_flagged})
        else:
            corpora = sorted({r["corpus"] for r in un[suite_key]})
        for mode in ["stream", "fresh"]:
            tallies[suite_key][mode] = {}
            for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
                tallies[suite_key][mode][arm] = {}
                for base in ["w5_cand", "w3_m3a"]:
                    t = {m: {"win": 0, "loss": 0, "tie": 0, "losses": []} for m in ["Ir", "D1m", "LLd", "DLmr", "DLmw", "Bcm"]}
                    for c in corpora:
                        a = idx[(c, mode, arm)]["net"]
                        b = idx[(c, mode, base)]["net"]
                        vals = {
                            "Ir": (a["Ir"], b["Ir"]),
                            "D1m": (a["D1mr"] + a["D1mw"], b["D1mr"] + b["D1mw"]),
                            "LLd": (a["DLmr"] + a["DLmw"], b["DLmr"] + b["DLmw"]),
                            "DLmr": (a["DLmr"], b["DLmr"]),
                            "DLmw": (a["DLmw"], b["DLmw"]),
                            "Bcm": (a["Bcm"], b["Bcm"]),
                        }
                        for m, (va, vb) in vals.items():
                            if va < vb:
                                t[m]["win"] += 1
                            elif va > vb:
                                t[m]["loss"] += 1
                                t[m]["losses"].append(f"{c} ({(va/vb-1)*100:+.1f}%)")
                            else:
                                t[m]["tie"] += 1
                    tallies[suite_key][mode][arm][base] = t

    # 4. Determinism spot-checks (4 unseen cells)
    spot = []
    if do_rerun:
        rerun_dir = "/tmp/w6_audit_cg_rerun"
        os.makedirs(rerun_dir, exist_ok=True)
        cells = [
            ("val2-pylib-10", "stream", "w6_cand",  W6, "w6_candidate",     f"{V2}/val2-pylib-10.tar.gz", 262144),
            ("val2-jsonl-16", "fresh",  "w6_sftok", W6, "w6_sftok",         f"{V2}/val2-jsonl-16.json.gz", 262144),
            ("w3_binary",     "stream", "w5_cand",  W5, "w5_candidate",     f"{V1}/w3_binary.tar.gz", 262144),
            ("val2-docs-12",  "fresh",  "w3_m3a",   W3, "m3a_lin_composed", f"{V2}/val2-docs-12.tar.gz", 262144),
        ]
        for corpus, mode, arm, bpath, barm, cpath, cb in cells:
            none_r = run_cg(f"{rerun_dir}/none_{corpus}_{arm}.cg", bpath, "none", barm, cpath, cb, 4)
            run_r = run_cg(f"{rerun_dir}/{corpus}_{mode}_{arm}.cg", bpath, mode, barm, cpath, cb, 4)
            net_r = sub_dict(run_r, none_r)
            orig = idx[(corpus, mode, arm)]["net"]
            diffs = {}
            for k in ["Ir", "D1mr", "D1mw", "DLmr", "DLmw", "Bcm"]:
                ov, nv = orig[k], net_r[k]
                pct = ((nv - ov) / ov * 100.0) if ov else 0.0
                diffs[k] = {"orig": ov, "rerun": nv, "diff_pct": round(pct, 4)}
            spot.append({"corpus": corpus, "mode": mode, "arm": arm, "diffs": diffs})

    out = {
        "raw_cg_file_count": len(files),
        "json_rows_checked": checked_json,
        "json_exact_mismatches": mismatches,
        "json_max_abs_diff": max_abs_diff,
        "summary_txt_rows_checked": len(txt_rows),
        "summary_txt_mismatches": txt_mismatches,
        "summary_txt_max_ir_diff": round(max_txt_ir_diff, 6),
        "summary_txt_max_pct_diff": round(max_txt_pct_diff, 6),
        "win_loss_tallies": tallies,
        "determinism_spot_checks": spot,
    }
    with open(f"{HERE}/cachegrind_audit.json", "w") as f:
        json.dump(out, f, indent=2)
    print(f"raw_cg={len(files)} json_checked={checked_json} json_mismatches={len(mismatches)} txt_checked={len(txt_rows)} txt_mismatches={len(txt_mismatches)} spot={len(spot)}")
    print(f"w6_cand vs w5 Ir unseen stream: {tallies['cg_unseen']['stream']['w6_cand']['w5_cand']['Ir']['win']}/12 fresh: {tallies['cg_unseen']['fresh']['w6_cand']['w5_cand']['Ir']['win']}/12")


if __name__ == "__main__":
    main()

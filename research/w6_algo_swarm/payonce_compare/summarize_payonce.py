#!/usr/bin/env python3
"""Summarize fresh-mode t=4 comparison of frozen W6 dual-IR arms against W3, W5,
and pay_once_fresh (3eeefa0). Optionally runs cold-subprocess memory (minflt,
maxrss) measurements via os.wait4 when invoked with --mem.
"""
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = "/home/antigravity/lmmx/upigz"
PO_BIN = "/home/antigravity/wt/ref-payonce/research/fresh_output_pay_once/target/release/upigz_fresh_pay_once"
W6_BIN = f"{REPO}/research/w6_algo_swarm/w6_candidate/target/release/upigz_w6_candidate"
W3_BIN = "/home/antigravity/wt/ref-w3/research/integration_candidate/target/release/upigz_integration_candidate"
W5_BIN = "/home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/target/release/upigz_w5_candidate"

V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"

MEM_CORPORA = [
    ("val2-pylib-10", f"{V2}/val2-pylib-10.tar.gz", 262144),
    ("val2-jsonl-16", f"{V2}/val2-jsonl-16.json.gz", 262144),
    ("heldout-docs",  f"{V1}/heldout-docs.tar.gz",  1048576),
    ("val2-stored-6", f"{V2}/val2-stored-6.gz",     262144),
]

UNSEEN_12 = [
    "val2-pylib-10", "val2-docs-12", "val2-jsonl-16", "val2-fast-l1-10",
    "val2-dense-l9-10", "val2-stored-6", "val2-mixed-stored-dyn-6",
    "val2-multimember-large", "val2-short-bypass-1500k", "val2-tiny-48k",
    "w3_binary", "w3_source",
]
OVERLAP_FLAGGED = {"val2-pylib-10", "w3_source"}
UNSEEN_DISJOINT_10 = [c for c in UNSEEN_12 if c not in OVERLAP_FLAGGED]
TORTURE_5 = [
    "adv1g_utf8_42free", "adv2a_bin256_k10", "adv3a_skew_50L0_50L6",
    "adv4g_storm_36k", "adv4i_fixed_collapse",
]
CAL_3 = ["cg_wd-16", "cg_source-8", "cg_binary-8"]


def sub(a, b):
    return {k: max(0, a[k] - b[k]) for k in a}


def metrics(net, rb):
    return {
        "Ir_B": net["Ir"] / rb,
        "D1m_B": (net["D1mr"] + net["D1mw"]) / rb,
        "LLd_B": (net["DLmr"] + net["DLmw"]) / rb,
        "DLmr": net["DLmr"],
        "DLmw": net["DLmw"],
        "Bcm_KB": net["Bcm"] / (rb / 1000.0),
    }


def wait4_run(cmd):
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    _, status, rusage = os.wait4(p.pid, 0)
    dt_ms = (time.perf_counter() - t0) * 1000.0
    out = p.stdout.read().decode(errors="replace")
    err = p.stderr.read().decode(errors="replace")
    rc = os.waitstatus_to_exitcode(status)
    return {
        "rc": rc,
        "wall_ms": dt_ms,
        "minflt": rusage.ru_minflt,
        "majflt": rusage.ru_majflt,
        "maxrss_kib": rusage.ru_maxrss,
        "stdout": out.strip(),
        "stderr": err.strip(),
    }


def main():
    do_mem = "--mem" in sys.argv
    po = json.load(open(f"{HERE}/payonce_raw.json"))
    un = json.load(open(f"{REPO}/research/w6_algo_swarm/UNSEEN_EVAL_RESULTS.json"))
    cal = json.load(open(f"{REPO}/research/w6_algo_swarm/CALIBRATION_W6_CG.json"))

    fresh = {}
    for r in un["cg_unseen"] + un["cg_torture"]:
        if r["mode"] == "fresh":
            fresh[(r["corpus"], r["arm"])] = (r["raw_b"], r["net"])
    for r in cal:
        if r["mode"] == "fresh":
            fresh[(r["corpus"], r["arm"])] = (r["raw_b"], r["net"])

    sanity = []
    for c in ["cg_wd-16", "val2-pylib-10", "w3_binary"]:
        n = po["cg"][c]["none"]
        pw3 = sub(po["cg"][c]["po_bin_w3_m3a"], n)
        rb, rw3 = fresh[(c, "w3_m3a")]
        sanity.append({
            "corpus": c,
            "po_bin_w3_Ir_B": round(pw3["Ir"] / rb, 4),
            "ref_w3_Ir_B": round(rw3["Ir"] / rb, 4),
            "Ir_diff_pct": round((pw3["Ir"] - rw3["Ir"]) / rw3["Ir"] * 100.0, 3),
            "po_bin_w3_D1m_B": round((pw3["D1mr"] + pw3["D1mw"]) / rb, 5),
            "ref_w3_D1m_B": round((rw3["D1mr"] + rw3["D1mw"]) / rb, 5),
        })

    rows = []
    tallies = {}
    for grp_name, cnames in [("unseen_disjoint_10", UNSEEN_DISJOINT_10), ("unseen_12", UNSEEN_12), ("torture_5", TORTURE_5), ("cal_3", CAL_3)]:
        tallies[grp_name] = {}
        for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
            tallies[grp_name][arm] = {
                base: {m: {"win": 0, "loss": 0, "tie": 0} for m in ["Ir_B", "D1m_B", "LLd_B", "DLmr", "DLmw", "Bcm_KB"]}
                for base in ["pay_once_fresh", "w5_cand", "w3_m3a"]
            }
        for c in cnames:
            n = po["cg"][c]["none"]
            pnet = sub(po["cg"][c]["pay_once_fresh"], n)
            rb, w3 = fresh[(c, "w3_m3a")]
            _, w5 = fresh[(c, "w5_cand")]
            _, wc = fresh[(c, "w6_cand")]
            _, wp = fresh[(c, "w6_pal")]
            _, ws = fresh[(c, "w6_sftok")]
            ms = {
                "w3_m3a": metrics(w3, rb),
                "w5_cand": metrics(w5, rb),
                "pay_once_fresh": metrics(pnet, rb),
                "w6_cand": metrics(wc, rb),
                "w6_pal": metrics(wp, rb),
                "w6_sftok": metrics(ws, rb),
            }
            if grp_name != "unseen_disjoint_10":
                rows.append({"group": grp_name, "corpus": c, "raw_b": rb, "cb": po["cg"][c]["cb"], "overlap_flagged": c in OVERLAP_FLAGGED, "arms": ms})
            for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
                for base in ["pay_once_fresh", "w5_cand", "w3_m3a"]:
                    for m in ["Ir_B", "D1m_B", "LLd_B", "DLmr", "DLmw", "Bcm_KB"]:
                        a = ms[arm][m]
                        b = ms[base][m]
                        if a < b:
                            tallies[grp_name][arm][base][m]["win"] += 1
                        elif a > b:
                            tallies[grp_name][arm][base][m]["loss"] += 1
                        else:
                            tallies[grp_name][arm][base][m]["tie"] += 1

    mem_rows = []
    if do_mem:
        for cname, cpath, cb in MEM_CORPORA:
            # Cold subprocess: pay_once_fresh `single` plus wait4 on W3/W5/W6
            cmds = [
                ("w3_m3a",         [W3_BIN, "cg", "fresh", "m3a_lin_composed", cpath, str(cb), "4"]),
                ("w5_cand",        [W5_BIN, "cg", "fresh", "w5_candidate",     cpath, str(cb), "4"]),
                ("pay_once_fresh", [PO_BIN, "single", "pay_once_fresh", "fresh", cpath, "4", str(cb)]),
                ("w6_cand",        [W6_BIN, "cg", "fresh", "w6_candidate",     cpath, str(cb), "4"]),
                ("w6_sftok",       [W6_BIN, "cg", "fresh", "w6_sftok",         cpath, str(cb), "4"]),
                ("w6_pal",         [W6_BIN, "cg", "fresh", "w6_palette",       cpath, str(cb), "4"]),
                ("none_w6",        [W6_BIN, "cg", "none",  "w6_candidate",     cpath, str(cb), "4"]),
                ("none_po",        [PO_BIN, "cg", "none",  "fresh",            cpath, "4", str(cb)]),
            ]
            for arm, cmd in cmds:
                r = wait4_run(cmd)
                rec = {"corpus": cname, "cb": cb, "arm": arm, "rc": r["rc"], "wall_ms": round(r["wall_ms"], 3), "minflt": r["minflt"], "maxrss_kib": r["maxrss_kib"]}
                if arm == "pay_once_fresh" and r["stdout"].startswith("{"):
                    try:
                        rec["po_single"] = json.loads(r["stdout"])
                    except Exception:
                        pass
                mem_rows.append(rec)

    comp = {
        "pay_once_commit": po["pay_once_commit"],
        "pay_once_binary_sha256": po["pay_once_binary_sha256"],
        "parity_ok": sum(1 for v in po["parity"].values() if v["rc"] == 0 and len(v["rows"]) == 3),
        "parity_total": len(po["parity"]),
        "overlap_flagged": sorted(OVERLAP_FLAGGED),
        "cross_binary_sanity": sanity,
        "tallies": tallies,
        "rows": rows,
        "cold_subprocess_mem": mem_rows,
    }
    with open(f"{HERE}/comparison.json", "w") as f:
        json.dump(comp, f, indent=2)

    lines = []
    lines.append("# Fresh-Mode Comparison: Frozen W6 Dual-IR (`c90c559`) vs W3, W5, and `pay_once_fresh` (`3eeefa0`)")
    lines.append("")
    lines.append(f"- **Pay-once binary SHA-256:** `{po['pay_once_binary_sha256']}` (`3eeefa0`)")
    lines.append(f"- **Pay-once parity vs W3 (`m3a_lin_composed`, t=1,2,4):** `{comp['parity_ok']}/{comp['parity_total']}` PASS (17 unseen + 47 Adv 3 stress workloads)")
    lines.append("- **Cachegrind flags:** `--fair-sched=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --cache-sim=yes --branch-sim=yes` (`fresh`, `t=4`, minus matching binary `none`)")
    lines.append("- **Overlap flag:** `val2-pylib-10` (59.37% tar / 53.30% CDC vs `cg_source-8`) and `w3_source` (61.84% tar / 28.53% CDC vs `source-small`) are excluded from **Strictly Disjoint 10** primary tallies.")
    lines.append("")
    lines.append("## Cross-Binary Sanity (`pay_once` in-tree `w3_m3a` vs `ref-w3` `m3a_lin_composed`)")
    lines.append("")
    lines.append("| Corpus | `po_bin` W3 `Ir/B` | `ref-w3` `Ir/B` | Diff % | `po_bin` `D1m/B` | `ref-w3` `D1m/B` |")
    lines.append("|---|---:|---:|---:|---:|---:|")
    for s in sanity:
        lines.append(f"| `{s['corpus']}` | {s['po_bin_w3_Ir_B']:.3f} | {s['ref_w3_Ir_B']:.3f} | {s['Ir_diff_pct']:+.2f}% | {s['po_bin_w3_D1m_B']:.4f} | {s['ref_w3_D1m_B']:.4f} |")
    lines.append("")

    lines.append("## Primary Win/Loss Tallies — Strictly Disjoint 10 Real Unseen (`fresh`, `t=4`, excl. `val2-pylib-10` & `w3_source`)")
    lines.append("")
    lines.append("| W6 Arm | Baseline | `Ir/B` W-L | `D1m/B` W-L | `LLd/B` W-L | `DLmr` W-L | `DLmw` W-L | `Bcm/KB` W-L |")
    lines.append("|---|---|---:|---:|---:|---:|---:|---:|")
    for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
        for base in ["pay_once_fresh", "w5_cand", "w3_m3a"]:
            t = tallies["unseen_disjoint_10"][arm][base]
            fmt = lambda m: f"{t[m]['win']}-{t[m]['loss']}" + (f"-{t[m]['tie']}" if t[m]['tie'] else "")
            lines.append(f"| `{arm}` | `{base}` | {fmt('Ir_B')} | {fmt('D1m_B')} | {fmt('LLd_B')} | {fmt('DLmr')} | {fmt('DLmw')} | {fmt('Bcm_KB')} |")
    lines.append("")

    for grp_name, label in [
        ("unseen_12", "All 12 Real Corpora (`fresh`, `t=4`; 2 overlapping flagged with `[*]`)"),
        ("torture_5", "Adv 3 Pre-Freeze Stress Workloads (5, NOT holdout, `fresh`, `t=4`)"),
        ("cal_3", "Calibration Corpora (3, `fresh`, `t=4`)"),
    ]:
        lines.append(f"## {label}")
        lines.append("")
        lines.append("| Corpus | `W3` Ir/B | `W5` Ir/B | `PayOnce` Ir/B | `w6_cand` Ir/B | `w6_pal` Ir/B | `w6_sftok` Ir/B | `cand/PO` | `sf/PO` | `pal/PO` | `PO` D1m | `cnd` D1m | `sf` D1m | `PO` LLd | `cnd` LLd | `sf` LLd | `PO` DLmw | `cnd` DLmw | `sf` DLmw |")
        lines.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
        for r in rows:
            if r["group"] != grp_name:
                continue
            a = r["arms"]
            po_ir = a["pay_once_fresh"]["Ir_B"]
            tag = " `[*]`" if r.get("overlap_flagged") else ""
            lines.append(
                f"| `{r['corpus']}`{tag} | {a['w3_m3a']['Ir_B']:.2f} | {a['w5_cand']['Ir_B']:.2f} | {po_ir:.2f} | "
                f"{a['w6_cand']['Ir_B']:.2f} | {a['w6_pal']['Ir_B']:.2f} | {a['w6_sftok']['Ir_B']:.2f} | "
                f"{(a['w6_cand']['Ir_B']/po_ir-1)*100:+.1f}% | {(a['w6_sftok']['Ir_B']/po_ir-1)*100:+.1f}% | {(a['w6_pal']['Ir_B']/po_ir-1)*100:+.1f}% | "
                f"{a['pay_once_fresh']['D1m_B']:.4f} | {a['w6_cand']['D1m_B']:.4f} | {a['w6_sftok']['D1m_B']:.4f} | "
                f"{a['pay_once_fresh']['LLd_B']:.4f} | {a['w6_cand']['LLd_B']:.4f} | {a['w6_sftok']['LLd_B']:.4f} | "
                f"{a['pay_once_fresh']['DLmw']} | {a['w6_cand']['DLmw']} | {a['w6_sftok']['DLmw']} |"
            )
        lines.append("")
        lines.append("### Win/Loss Tallies vs `pay_once_fresh` / `W5` / `W3`")
        lines.append("")
        lines.append("| W6 Arm | Baseline | `Ir/B` W-L | `D1m/B` W-L | `LLd/B` W-L | `DLmr` W-L | `DLmw` W-L | `Bcm/KB` W-L |")
        lines.append("|---|---|---:|---:|---:|---:|---:|---:|")
        for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
            for base in ["pay_once_fresh", "w5_cand", "w3_m3a"]:
                t = tallies[grp_name][arm][base]
                fmt = lambda m: f"{t[m]['win']}-{t[m]['loss']}" + (f"-{t[m]['tie']}" if t[m]['tie'] else "")
                lines.append(f"| `{arm}` | `{base}` | {fmt('Ir_B')} | {fmt('D1m_B')} | {fmt('LLd_B')} | {fmt('DLmr')} | {fmt('DLmw')} | {fmt('Bcm_KB')} |")
        lines.append("")

    if mem_rows:
        lines.append("## Cold-Subprocess Memory Footprint (`os.wait4`, `fresh`, `t=4`, VM-indicative only)")
        lines.append("")
        lines.append("| Corpus | Arm | `minflt` | `maxrss` (KiB) | `wall_ms` |")
        lines.append("|---|---|---:|---:|---:|")
        for r in mem_rows:
            lines.append(f"| `{r['corpus']}` | `{r['arm']}` | {r['minflt']} | {r['maxrss_kib']} | {r['wall_ms']:.2f} |")
        lines.append("")

    with open(f"{HERE}/SUMMARY.md", "w") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {HERE}/SUMMARY.md and {HERE}/comparison.json")


if __name__ == "__main__":
    main()

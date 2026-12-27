#!/usr/bin/env python3
"""Summarize matched stream-mode t=4 comparison of frozen W6 dual-IR arms
(c90c559) against W3 (ca4c8a7c), W5 (cc8d2643), and w6-discovery (08209bd:
`w6_stream_ht` FixedCaller and `w6_candidate` AdaptiveW6).
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = "/home/antigravity/lmmx/upigz"


def m(net, rb):
    return {
        "Ir_B": net["Ir"] / rb,
        "D1m_B": (net["D1mr"] + net["D1mw"]) / rb,
        "LLd_B": (net["DLmr"] + net["DLmw"]) / rb,
        "DLmr": net["DLmr"],
        "DLmw": net["DLmw"],
        "Bcm_KB": (net["Bcm"] + net["Bim"]) / (rb / 1024.0),
    }


def main():
    wd = json.load(open(f"{HERE}/w6disc_raw.json"))
    un = json.load(open(f"{REPO}/research/w6_algo_swarm/UNSEEN_EVAL_RESULTS.json"))
    cal = json.load(open(f"{REPO}/research/w6_algo_swarm/CALIBRATION_W6_CG.json"))

    stream = {}
    for r in un["cg_unseen"] + un["cg_torture"]:
        if r["mode"] == "stream":
            stream[(r["corpus"], r["arm"])] = (r["raw_b"], r["net"])
    for r in cal:
        if r["mode"] == "stream":
            stream[(r["corpus"], r["arm"])] = (r["raw_b"], r["net"])

    sanity = []
    for grp, cname in [("cal", "cg_wd-16"), ("unseen", "val2-pylib-10"), ("unseen", "w3_binary")]:
        e = wd[grp][cname]
        rb = e["raw_b"]
        w6d_w5 = e["net_w6disc_w5_highthread"]
        _, ref_w5 = stream[(cname, "w5_cand")]
        sanity.append({
            "corpus": cname,
            "w6disc_w5ht_Ir_B": round(w6d_w5["Ir"] / rb, 4),
            "ref_w5_Ir_B": round(ref_w5["Ir"] / rb, 4),
            "Ir_diff_pct": round((w6d_w5["Ir"] - ref_w5["Ir"]) / ref_w5["Ir"] * 100.0, 3),
            "w6disc_w5ht_D1m_B": round((w6d_w5["D1mr"] + w6d_w5["D1mw"]) / rb, 5),
            "ref_w5_D1m_B": round((ref_w5["D1mr"] + ref_w5["D1mw"]) / rb, 5),
        })

    OVERLAP_FLAGGED = {"val2-pylib-10", "w3_source"}
    rows = []
    tallies = {}
    for grp_key, label in [
        ("unseen", "All 12 Real Corpora (`stream`, `t=4`; 2 overlapping flagged with `[*]`)"),
        ("torture", "Adv 3 Pre-Freeze Stress Workloads (5, NOT holdout, `stream`, `t=4`)"),
        ("cal", "Calibration Corpora (3, `stream`, `t=4`)"),
    ]:
        tallies[grp_key] = {}
        if grp_key == "unseen":
            tallies["unseen_disjoint_10"] = {}
        for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
            tallies[grp_key][arm] = {
                base: {k: {"win": 0, "loss": 0, "tie": 0} for k in ["Ir_B", "D1m_B", "LLd_B", "DLmr", "DLmw", "Bcm_KB"]}
                for base in ["w6_stream_ht", "w6disc_cand", "w5_cand", "w3_m3a"]
            }
            if grp_key == "unseen":
                tallies["unseen_disjoint_10"][arm] = {
                    base: {k: {"win": 0, "loss": 0, "tie": 0} for k in ["Ir_B", "D1m_B", "LLd_B", "DLmr", "DLmw", "Bcm_KB"]}
                    for base in ["w6_stream_ht", "w6disc_cand", "w5_cand", "w3_m3a"]
                }
        for cname, e in wd[grp_key].items():
            rb = e["raw_b"]
            arms = {
                "w3_m3a": m(stream[(cname, "w3_m3a")][1], rb),
                "w5_cand": m(stream[(cname, "w5_cand")][1], rb),
                "w6_stream_ht": m(e["net_w6_stream_ht"], rb),
                "w6disc_cand": m(e["net_w6disc_cand"], rb),
                "w6_cand": m(stream[(cname, "w6_cand")][1], rb),
                "w6_pal": m(stream[(cname, "w6_pal")][1], rb),
                "w6_sftok": m(stream[(cname, "w6_sftok")][1], rb),
            }
            rows.append({"group": grp_key, "corpus": cname, "raw_b": rb, "cb": e["cb"], "overlap_flagged": cname in OVERLAP_FLAGGED, "arms": arms})
            for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
                for base in ["w6_stream_ht", "w6disc_cand", "w5_cand", "w3_m3a"]:
                    for k in ["Ir_B", "D1m_B", "LLd_B", "DLmr", "DLmw", "Bcm_KB"]:
                        a = arms[arm][k]
                        b = arms[base][k]
                        if a < b:
                            tallies[grp_key][arm][base][k]["win"] += 1
                            if grp_key == "unseen" and cname not in OVERLAP_FLAGGED:
                                tallies["unseen_disjoint_10"][arm][base][k]["win"] += 1
                        elif a > b:
                            tallies[grp_key][arm][base][k]["loss"] += 1
                            if grp_key == "unseen" and cname not in OVERLAP_FLAGGED:
                                tallies["unseen_disjoint_10"][arm][base][k]["loss"] += 1
                        else:
                            tallies[grp_key][arm][base][k]["tie"] += 1
                            if grp_key == "unseen" and cname not in OVERLAP_FLAGGED:
                                tallies["unseen_disjoint_10"][arm][base][k]["tie"] += 1

    with open(f"{HERE}/comparison.json", "w") as f:
        json.dump({
            "w6disc_commit": wd["w6disc_commit"],
            "w6disc_binary_sha256": wd["w6disc_binary_sha256"],
            "overlap_flagged": sorted(OVERLAP_FLAGGED),
            "cross_binary_sanity": sanity,
            "tallies": tallies,
            "rows": rows,
        }, f, indent=2)

    lines = [
        "# Stream-Mode Reconciliation: Frozen W6 Dual-IR (`c90c559`) vs W3, W5, and `w6-discovery` (`08209bd`)",
        "",
        f"- **`w6-discovery` binary SHA-256:** `{wd['w6disc_binary_sha256']}` (`08209bd`)",
        f"- **Cachegrind flags:** `{wd['cg_flags']}` (`stream`, `t=4`, `cb=262144`, minus matching binary `none`)",
        "- **Note:** `w6_stream_ht` uses `FixedCaller` chunk bytes (no small-file bypass); `w6disc_cand` uses `AdaptiveW6` + small-file bypass (explaining `val2-tiny-48k` and `w3_source`).",
        "- **Overlap flag:** `val2-pylib-10` (59.37% tar / 53.30% CDC vs `cg_source-8`) and `w3_source` (61.84% tar / 28.53% CDC vs `source-small`) are excluded from **Strictly Disjoint 10** primary tallies.",
        "",
        "## Cross-Binary Sanity (`w6-discovery` in-tree `w5_highthread` vs `ref-w5-cc8d` `w5_candidate`)",
        "",
        "| Corpus | `w6disc` `w5_ht` Ir/B | `ref-w5` `w5_cand` Ir/B | Diff % | `w6disc` D1m/B | `ref-w5` D1m/B |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for s in sanity:
        lines.append(f"| `{s['corpus']}` | {s['w6disc_w5ht_Ir_B']:.3f} | {s['ref_w5_Ir_B']:.3f} | {s['Ir_diff_pct']:+.2f}% | {s['w6disc_w5ht_D1m_B']:.4f} | {s['ref_w5_D1m_B']:.4f} |")
    lines += [
        "",
        "## Primary Win/Loss Tallies — Strictly Disjoint 10 Real Unseen (`stream`, `t=4`, excl. `val2-pylib-10` & `w3_source`)",
        "",
        "| W6 Arm | Baseline | `Ir/B` W-L | `D1m/B` W-L | `LLd/B` W-L | `DLmr` W-L | `DLmw` W-L | `Bcm/KiB` W-L |",
        "|---|---|---:|---:|---:|---:|---:|---:|",
    ]
    for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
        for base in ["w6_stream_ht", "w6disc_cand", "w5_cand", "w3_m3a"]:
            t = tallies["unseen_disjoint_10"][arm][base]
            fmt = lambda k: f"{t[k]['win']}-{t[k]['loss']}" + (f"-{t[k]['tie']}" if t[k]['tie'] else "")
            lines.append(f"| `{arm}` | `{base}` | {fmt('Ir_B')} | {fmt('D1m_B')} | {fmt('LLd_B')} | {fmt('DLmr')} | {fmt('DLmw')} | {fmt('Bcm_KB')} |")
    lines.append("")

    for grp_key, label in [
        ("unseen", "All 12 Real Corpora (`stream`, `t=4`; 2 overlapping flagged with `[*]`)"),
        ("torture", "Adv 3 Pre-Freeze Stress Workloads (5, NOT holdout, `stream`, `t=4`)"),
        ("cal", "Calibration Corpora (3, `stream`, `t=4`)"),
    ]:
        lines += [
            f"## {label}",
            "",
            "| Corpus | `W3` Ir/B | `W5` Ir/B | `w6_ht` Ir/B | `w6d_cnd` Ir/B | `w6_cand` Ir/B | `w6_pal` Ir/B | `w6_sf` Ir/B | `cnd/ht` | `pal/ht` | `sf/ht` | `ht` D1m | `cnd` D1m | `ht` LLd | `cnd` LLd | `ht` DLmw | `cnd` DLmw | `ht` Bcm | `cnd` Bcm |",
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
        ]
        for r in rows:
            if r["group"] != grp_key:
                continue
            a = r["arms"]
            ht_ir = a["w6_stream_ht"]["Ir_B"]
            tag = " `[*]`" if r.get("overlap_flagged") else ""
            lines.append(
                f"| `{r['corpus']}`{tag} | {a['w3_m3a']['Ir_B']:.2f} | {a['w5_cand']['Ir_B']:.2f} | {ht_ir:.2f} | {a['w6disc_cand']['Ir_B']:.2f} | "
                f"{a['w6_cand']['Ir_B']:.2f} | {a['w6_pal']['Ir_B']:.2f} | {a['w6_sftok']['Ir_B']:.2f} | "
                f"{(a['w6_cand']['Ir_B']/ht_ir-1)*100:+.1f}% | {(a['w6_pal']['Ir_B']/ht_ir-1)*100:+.1f}% | {(a['w6_sftok']['Ir_B']/ht_ir-1)*100:+.1f}% | "
                f"{a['w6_stream_ht']['D1m_B']:.4f} | {a['w6_cand']['D1m_B']:.4f} | "
                f"{a['w6_stream_ht']['LLd_B']:.4f} | {a['w6_cand']['LLd_B']:.4f} | "
                f"{a['w6_stream_ht']['DLmw']} | {a['w6_cand']['DLmw']} | "
                f"{a['w6_stream_ht']['Bcm_KB']:.1f} | {a['w6_cand']['Bcm_KB']:.1f} |"
            )
        lines += [
            "",
            "### Win/Loss Tallies",
            "",
            "| W6 Arm | Baseline | `Ir/B` W-L | `D1m/B` W-L | `LLd/B` W-L | `DLmr` W-L | `DLmw` W-L | `Bcm/KiB` W-L |",
            "|---|---|---:|---:|---:|---:|---:|---:|",
        ]
        for arm in ["w6_cand", "w6_pal", "w6_sftok"]:
            for base in ["w6_stream_ht", "w6disc_cand", "w5_cand", "w3_m3a"]:
                t = tallies[grp_key][arm][base]
                fmt = lambda k: f"{t[k]['win']}-{t[k]['loss']}" + (f"-{t[k]['tie']}" if t[k]['tie'] else "")
                lines.append(f"| `{arm}` | `{base}` | {fmt('Ir_B')} | {fmt('D1m_B')} | {fmt('LLd_B')} | {fmt('DLmr')} | {fmt('DLmw')} | {fmt('Bcm_KB')} |")
        lines.append("")

    with open(f"{HERE}/SUMMARY.md", "w") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {HERE}/SUMMARY.md and {HERE}/comparison.json")


if __name__ == "__main__":
    main()

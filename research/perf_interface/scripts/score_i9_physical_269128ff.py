#!/usr/bin/env python3
"""Zero-refit two-layout readback of physical i9-10900K receipt `269128ff`.

Reads `269128ff:i9-physical/20261227T055836Z.tar.gz` (67,536 fresh-process
samples across ordinary layout `D` and branch-aligned layout `J`, candidate
`m3a_lin_composed` and control `m0_branchless_composed`) and scores BOTH the
preserved CP4 (`63f6fc5a`) and CP9 (`6b02c4e`) frozen forecasts with STRICT
ZERO REFIT across all five distinct boundaries:
  1. `streaming`       (stream_bounded, api_ms)
  2. `fresh_4k_call`   (calloc_4k, api_ms)
  3. `fresh_4k_drop`   (calloc_4k, api_ms + drop_ms)
  4. `fresh_thp_call`  (madv_hugepage, api_ms)
  5. `fresh_thp_drop`  (madv_hugepage, api_ms + drop_ms)

Outputs:
  - research/perf_interface/evidence/w3_i9_physical_269128ff_readout.json
  - research/perf_interface/evidence/w3_i9_physical_269128ff_readout.tsv
"""
from __future__ import annotations

import io
import json
import statistics
import subprocess
import tarfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EV = ROOT / "evidence"
OUT_JSON = EV / "w3_i9_physical_269128ff_readout.json"
OUT_TSV = EV / "w3_i9_physical_269128ff_readout.tsv"

RECEIPT_SHA = "269128ff8ae104b124a3a3f95a8ef0bd325a778e"
CP4_SHA = "63f6fc5a4fa930501717eac370ce07876b886837"
CP9_SHA = "6b02c4ee8e006a8476ddfbaa388c2ecc29035eae"
TAR_PATH = "i9-physical/20261227T055836Z.tar.gz"
TAR_PREFIX = "20261227T055836Z"

RAW_BYTES = {
    "source": 1423360,
    "binary": 17428480,
    "wd-64": 67098931,
    "wd-256": 268385295,
}
CORP_MAP = {
    "source": "w3_source",
    "binary": "w3_binary",
    "wd-64": "wd-64",
    "wd-256": "wd-256",
}
BOUNDARIES = (
    "streaming",
    "fresh_4k_call",
    "fresh_4k_drop",
    "fresh_thp_call",
    "fresh_thp_drop",
)


def load_recon_index(git_sha: str) -> dict[tuple[str, str, str, str, int], dict]:
    raw = subprocess.check_output(
        ["git", "show", f"{git_sha}:research/perf_interface/evidence/reconciliation.json"],
        text=True,
    )
    data = json.loads(raw)
    idx: dict[tuple[str, str, str, str, int], dict] = {}
    for c in data["cells"]:
        if c["impl"] == "w3" and c["arm"] == "m3a_lin_composed":
            idx[(c["corpus"], c["mode"], c["alloc_variant"], c["arm"], c["threads"])] = c
    return idx


def pctile(vals: list[float], q: float) -> float:
    sv = sorted(vals)
    pos = min(len(sv) - 1, max(0, int(len(sv) * q)))
    return sv[pos]


def main() -> int:
    EV.mkdir(parents=True, exist_ok=True)
    cp4_idx = load_recon_index(CP4_SHA)
    cp9_idx = load_recon_index(CP9_SHA)

    print(f"Reading physical i9 receipt {RECEIPT_SHA[:8]}:{TAR_PATH}...")
    tar_bytes = subprocess.check_output(["git", "show", f"{RECEIPT_SHA}:{TAR_PATH}"])

    # Collectors keyed by (boundary, corpus, arm, threads)
    api_grp: dict[tuple, list[float]] = defaultdict(list)
    cpu_grp: dict[tuple, list[float]] = defaultdict(list)
    minflt_grp: dict[tuple, list[int]] = defaultdict(list)
    nivcsw_grp: dict[tuple, list[int]] = defaultdict(list)
    drop_grp: dict[tuple, list[float]] = defaultdict(list)
    rss_grp: dict[tuple, list[int]] = defaultdict(list)
    mhz_grp: dict[tuple, list[float]] = defaultdict(list)
    n_procs: dict[tuple, int] = defaultdict(int)
    total_samples = 0
    all_success = True

    with tarfile.open(fileobj=io.BytesIO(tar_bytes), mode="r:gz") as tf:
        plan = json.loads(tf.extractfile(f"{TAR_PREFIX}/run/plan.json").read())
        layout = json.loads(tf.extractfile(f"{TAR_PREFIX}/run/layout.json").read())
        rep = json.loads(tf.extractfile(f"{TAR_PREFIX}/run/report.json").read())
        commits_txt = tf.extractfile(f"{TAR_PREFIX}/commits.txt").read().decode().strip()
        machine_txt = tf.extractfile(f"{TAR_PREFIX}/machine.txt").read().decode().strip()
        toolchain_txt = tf.extractfile(f"{TAR_PREFIX}/toolchain.txt").read().decode().strip()

        for line in tf.extractfile(f"{TAR_PREFIX}/run/samples.jsonl").read().decode().splitlines():
            r = json.loads(line)
            total_samples += 1
            if r["termination"] != "success":
                all_success = False
                continue
            fn = r["file"]
            corp = fn.replace(".json.gz", "").replace(".tar.gz", "")
            t = int(r["threads"])
            arm = r["arm"]
            panel = r["panel"]
            if panel.startswith("stream-"):
                bnds = ("streaming",)
                is_stream = True
            elif panel.startswith("oneshot-calloc_4k"):
                bnds = ("fresh_4k_call", "fresh_4k_drop")
                is_stream = False
            elif panel.startswith("oneshot-madv_hugepage"):
                bnds = ("fresh_thp_call", "fresh_thp_drop")
                is_stream = False
            else:
                raise ValueError(f"Unknown panel: {panel}")

            mhz_mid = sum(r["mhz"]) / len(r["mhz"]) if r["mhz"] else 0.0
            for bnd in bnds:
                k = (bnd, corp, arm, t)
                n_procs[k] += 1
                rss_grp[k].append(int(r["rss_kb"]))
                mhz_grp[k].append(mhz_mid)
                if is_stream:
                    api_grp[k].extend(float(x) for x in r["api_ms"])
                    cpu_grp[k].extend(float(x) for x in r["cpu_ms"])
                    minflt_grp[k].extend(int(x) for x in r["minflt"])
                    nivcsw_grp[k].extend(int(x) for x in r["nivcsw"])
                    drop_grp[k].append(0.0)
                elif bnd.endswith("_call"):
                    api_grp[k].append(float(r["api_ms"][0]))
                    cpu_grp[k].append(float(r["cpu_ms"][0]))
                    minflt_grp[k].append(int(r["minflt"][0]))
                    nivcsw_grp[k].append(int(r["nivcsw"][0]))
                    drop_grp[k].append(float(r["drop_ms"]))
                else:  # _drop
                    d_ms = float(r["drop_ms"])
                    api_grp[k].append(float(r["api_ms"][0]) + d_ms)
                    cpu_grp[k].append(float(r["cpu_ms"][0]))
                    minflt_grp[k].append(int(r["minflt"][0]))
                    nivcsw_grp[k].append(int(r["nivcsw"][0]))
                    drop_grp[k].append(d_ms)

    # Index report.json layout ratios & A/A checks by (boundary, corpus, threads)
    rep_idx: dict[tuple[str, str, int], dict] = {}
    for c in rep["cells"]:
        if c["mode"] == "stream":
            bnd = "streaming"
        elif c["how"] == "calloc_4k":
            bnd = "fresh_4k_call" if c["metric"] == "api" else "fresh_4k_drop"
        else:
            bnd = "fresh_thp_call" if c["metric"] == "api" else "fresh_thp_drop"
        rep_idx[(bnd, c["corpus"], int(c["threads"]))] = c

    def frozen_lookup(idx: dict, bnd: str, corp: str, t: int):
        fc_corp = CORP_MAP[corp]
        if bnd == "streaming":
            key = (fc_corp, "stream", "streaming_reused", "m3a_lin_composed", t)
            fld = "gbs_call"
        elif bnd.startswith("fresh_4k"):
            key = (fc_corp, "fresh", "fresh_calloc_4k_mid", "m3a_lin_composed", t)
            fld = "gbs_drop" if bnd.endswith("_drop") else "gbs_call"
        else:
            key = (fc_corp, "fresh", "fresh_madv_hugepage", "m3a_lin_composed", t)
            fld = "gbs_drop" if bnd.endswith("_drop") else "gbs_call"
        c = idx.get(key)
        if not c:
            return None
        return {
            "low": c[fld]["low"],
            "central": c[fld]["central"],
            "high": c[fld]["high"],
            "ipc": c["ipc"],
            "w_eff": c["w_eff"],
            "n_chunks": c["n_chunks"],
            "cache_src": c["cache_src"],
        }

    rows = []
    tsv_lines = [
        "boundary\tcorpus\tthreads\tchunk_kib\tarm\tn_procs\tn_calls\tobs_p50_ms\tobs_p10_ms\tobs_p90_ms\tobs_gbs\t"
        "obs_cpu_p50_ms\tobs_minflt_p50\tobs_nivcsw_p50\tobs_drop_p50_ms\tobs_drop_ns_b\tobs_rss_p50_kb\tobs_mhz_p50\t"
        "layout_j_over_d\tcp4_lo\tcp4_cen\tcp4_hi\tcp4_in_band\tcp4_err_pct\t"
        "cp9_lo\tcp9_cen\tcp9_hi\tcp9_in_band\tcp9_err_pct\tprior_w_eff\tprior_n_chunks\tprior_cache_src"
    ]

    for bnd in BOUNDARIES:
        for corp in ("source", "binary", "wd-64", "wd-256"):
            raw_b = RAW_BYTES[corp]
            chunk_kib = int(plan["corpora"][corp]["chunk_kib"])
            for t in (1, 4, 10, 20):
                rc = rep_idx.get((bnd, corp, t))
                for arm in ("cand-D", "cand-J", "same-D", "same-J", "ctrl-D", "ctrl-J"):
                    k = (bnd, corp, arm, t)
                    vs = api_grp.get(k)
                    if not vs:
                        continue
                    med_ms = statistics.median(vs)
                    obs_gbs = raw_b / (med_ms * 1e6)
                    cpu_p50 = statistics.median(cpu_grp[k])
                    flt_p50 = statistics.median(minflt_grp[k])
                    csw_p50 = statistics.median(nivcsw_grp[k])
                    drp_p50 = statistics.median(drop_grp[k])
                    drp_ns_b = drp_p50 * 1e6 / raw_b
                    rss_p50 = statistics.median(rss_grp[k])
                    mhz_p50 = statistics.median(mhz_grp[k])

                    j_over_d = None
                    if rc:
                        if arm in ("cand-D", "cand-J", "same-D", "same-J"):
                            j_over_d = round(rc["layout"]["cand"][0], 5)
                        else:
                            j_over_d = round(rc["layout"]["ctrl"][0], 5)

                    cp4 = frozen_lookup(cp4_idx, bnd, corp, t) if arm in ("cand-D", "cand-J") else None
                    cp9 = frozen_lookup(cp9_idx, bnd, corp, t) if arm in ("cand-D", "cand-J") else None

                    def score(fc):
                        if not fc:
                            return (None, None, None, None, None)
                        in_b = bool(fc["low"] <= obs_gbs <= fc["high"])
                        err = round((fc["central"] - obs_gbs) / max(1e-9, obs_gbs) * 100.0, 2)
                        return (fc["low"], fc["central"], fc["high"], in_b, err)

                    cp4_lo, cp4_c, cp4_hi, cp4_in, cp4_err = score(cp4)
                    cp9_lo, cp9_c, cp9_hi, cp9_in, cp9_err = score(cp9)

                    row = {
                        "boundary": bnd,
                        "corpus": corp,
                        "threads": t,
                        "chunk_kib": chunk_kib,
                        "arm": arm,
                        "n_procs": n_procs[k],
                        "n_calls": len(vs),
                        "obs_p50_ms": round(med_ms, 4),
                        "obs_p10_ms": round(pctile(vs, 0.10), 4),
                        "obs_p90_ms": round(pctile(vs, 0.90), 4),
                        "obs_gbs": round(obs_gbs, 4),
                        "obs_cpu_p50_ms": round(cpu_p50, 4),
                        "obs_minflt_p50": round(flt_p50, 1),
                        "obs_nivcsw_p50": round(csw_p50, 1),
                        "obs_drop_p50_ms": round(drp_p50, 4),
                        "obs_drop_ns_b": round(drp_ns_b, 5),
                        "obs_rss_p50_kb": round(rss_p50, 1),
                        "obs_mhz_p50": round(mhz_p50, 1),
                        "layout_j_over_d": j_over_d,
                        "aa_pass": rc["aa_pass"] if rc else None,
                        "rep_cand_gbs_pooled": round(rc["gb_s"]["cand"], 4) if (rc and arm.startswith("cand")) else None,
                        "rep_ctrl_gbs_pooled": round(rc["gb_s"]["ctrl"], 4) if (rc and arm.startswith("ctrl")) else None,
                        "cp4_low_gbs": cp4_lo,
                        "cp4_central_gbs": cp4_c,
                        "cp4_high_gbs": cp4_hi,
                        "cp4_in_band": cp4_in,
                        "cp4_err_pct": cp4_err,
                        "cp9_low_gbs": cp9_lo,
                        "cp9_central_gbs": cp9_c,
                        "cp9_high_gbs": cp9_hi,
                        "cp9_in_band": cp9_in,
                        "cp9_err_pct": cp9_err,
                        "prior_w_eff": cp9["w_eff"] if cp9 else None,
                        "prior_n_chunks": cp9["n_chunks"] if cp9 else None,
                        "prior_cache_src": cp9["cache_src"] if cp9 else None,
                    }
                    rows.append(row)
                    tsv_lines.append(
                        f"{bnd}\t{corp}\t{t}\t{chunk_kib}\t{arm}\t{row['n_procs']}\t{row['n_calls']}\t"
                        f"{row['obs_p50_ms']}\t{row['obs_p10_ms']}\t{row['obs_p90_ms']}\t{row['obs_gbs']}\t"
                        f"{row['obs_cpu_p50_ms']}\t{row['obs_minflt_p50']}\t{row['obs_nivcsw_p50']}\t"
                        f"{row['obs_drop_p50_ms']}\t{row['obs_drop_ns_b']}\t{row['obs_rss_p50_kb']}\t{row['obs_mhz_p50']}\t"
                        f"{j_over_d}\t{cp4_lo}\t{cp4_c}\t{cp4_hi}\t{cp4_in}\t{cp4_err}\t"
                        f"{cp9_lo}\t{cp9_c}\t{cp9_hi}\t{cp9_in}\t{cp9_err}\t"
                        f"{row['prior_w_eff']}\t{row['prior_n_chunks']}\t{row['prior_cache_src']}"
                    )

    def summarize(arm_name: str, prefix: str) -> dict:
        sub_all = [r for r in rows if r["arm"] == arm_name and r[f"{prefix}_in_band"] is not None]
        by_b = {}
        for bnd in BOUNDARIES:
            sb = [r for r in sub_all if r["boundary"] == bnd]
            hits = sum(1 for r in sb if r[f"{prefix}_in_band"])
            mape = round(sum(abs(r[f"{prefix}_err_pct"]) for r in sb) / max(1, len(sb)), 2)
            signed = round(sum(r[f"{prefix}_err_pct"] for r in sb) / max(1, len(sb)), 2)
            by_b[bnd] = {"hits": hits, "total": len(sb), "mape_pct": mape, "signed_bias_pct": signed}
        tot_hits = sum(1 for r in sub_all if r[f"{prefix}_in_band"])
        tot_mape = round(sum(abs(r[f"{prefix}_err_pct"]) for r in sub_all) / max(1, len(sub_all)), 2)
        return {"hits": tot_hits, "total": len(sub_all), "mape_pct": tot_mape, "by_boundary": by_b}

    cand_d_layout = [
        r["layout_j_over_d"] for r in rows if r["arm"] == "cand-D" and r["layout_j_over_d"] is not None
    ]
    ctrl_d_layout = [
        r["layout_j_over_d"] for r in rows if r["arm"] == "ctrl-D" and r["layout_j_over_d"] is not None
    ]

    payload = {
        "schema": "upigz-w3-i9-physical-269128ff-readout-v1",
        "receipt_commit": RECEIPT_SHA,
        "tarball": TAR_PATH,
        "total_samples": total_samples,
        "all_termination_success": all_success,
        "outcome": rep["outcome"],
        "aa_failures": rep.get("aa_failures", []),
        "layout_branch_alignment_counts": layout,
        "commits": commits_txt,
        "machine": machine_txt,
        "toolchain": toolchain_txt,
        "clock_mhz_report": rep.get("clock_mhz", {}),
        "outside_report": rep.get("outside", {}),
        "core_throttles": rep.get("core_throttles"),
        "package_c_max": rep.get("package_c_max"),
        "refit_on_269128ff": False,
        "cp4_frozen_commit": CP4_SHA,
        "cp9_frozen_commit": CP9_SHA,
        "plan_chunk_kib": {k: int(v["chunk_kib"]) for k, v in plan["corpora"].items()},
        "layout_j_over_d_range": {
            "cand": [min(cand_d_layout), max(cand_d_layout)],
            "ctrl": [min(ctrl_d_layout), max(ctrl_d_layout)],
        },
        "summary_zero_refit": {
            "cand_D_vs_cp4": summarize("cand-D", "cp4"),
            "cand_D_vs_cp9": summarize("cand-D", "cp9"),
            "cand_J_vs_cp4": summarize("cand-J", "cp4"),
            "cand_J_vs_cp9": summarize("cand-J", "cp9"),
        },
        "rows": rows,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")
    OUT_TSV.write_text("\n".join(tsv_lines) + "\n")

    print(f"Saved {OUT_JSON} and {OUT_TSV}")
    print(f"Total samples: {total_samples}, all_success={all_success}, aa_failures={payload['aa_failures']}")
    print(f"Layout J/D cand range: {payload['layout_j_over_d_range']['cand']}, ctrl range: {payload['layout_j_over_d_range']['ctrl']}")
    for k, v in payload["summary_zero_refit"].items():
        print(f"=== {k}: {v['hits']}/{v['total']} in-band, MAPE={v['mape_pct']}% ===")
        for b, bv in v["by_boundary"].items():
            print(f"  {b:15s}: {bv['hits']:2d}/{bv['total']}  MAPE={bv['mape_pct']:6.2f}%  bias={bv['signed_bias_pct']:+6.2f}%")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

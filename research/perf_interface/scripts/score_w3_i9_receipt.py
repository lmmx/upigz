#!/usr/bin/env python3
"""Separately-labelled out-of-sample readout of physical i9-10900K W3 receipt `832366c2`.

Compares the actual bare-metal i9-10900K measurements from:
  `evidence` commit `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba`
  (`i9-qual-overnight/20261227T013206Z.tar.gz`)
against the ORIGINAL CP4 frozen pre-data predictions from:
  `research/cfar-perf-interface@63f6fc5a`
  (`evidence/reconciliation.json` & `i9_calibration/predictions_frozen.json`).

STRICT ZERO-REFIT CONTRACT:
  - Does NOT modify or refit `I9_PARAMS`, `frozen_primitive_prices_v2.json`, or any threshold.
  - Maintains completely distinct boundaries for:
      1. `streaming_reused` (`stream_bounded`)
      2. `fresh_calloc_4k` `call_only` (`call_ms`)
      3. `fresh_calloc_4k` `drop_included` (`drop_inc_ms`)
      4. `fresh_madv_hugepage` `call_only` vs `drop_included`
  - Extracts hardware counter and high-thread tail diagnostics directly from `.perf` and `report.md`.
"""
from __future__ import annotations

import csv
import io
import json
import re
import statistics
import subprocess
import tarfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EV = ROOT / "evidence"
OUT_JSON = EV / "w3_i9_oos_readout.json"
OUT_TSV = EV / "w3_i9_oos_readout.tsv"

RECEIPT_SHA = "832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba"
FROZEN_SHA = "63f6fc5a4fa930501717eac370ce07876b886837"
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


def parse_perf_txt(txt: str) -> dict:
    out: dict[str, float] = {}
    for line in txt.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = [p.strip() for p in line.split(",")]
        if len(parts) < 3:
            continue
        val_s, _unit, name = parts[0], parts[1], parts[2]
        if not val_s or val_s in ("<not supported>", "<not counted>"):
            continue
        try:
            out[name] = float(val_s)
        except ValueError:
            continue
        if len(parts) >= 7:
            try:
                if parts[6] == "GHz":
                    out["ghz"] = float(parts[5])
                elif parts[6] == "insn per cycle":
                    out["ipc"] = float(parts[5])
                elif parts[6] == "CPUs utilized":
                    out["cpus_utilized"] = float(parts[5])
            except ValueError:
                pass
    return out


def fetch_receipt_tar_bytes() -> bytes:
    # Ensure commit is fetched locally (read-only object fetch)
    rc = subprocess.run(
        ["git", "cat-file", "-t", RECEIPT_SHA],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    if rc.returncode != 0:
        subprocess.run(["git", "fetch", "origin", RECEIPT_SHA], check=True)
    return subprocess.check_output(
        ["git", "show", f"{RECEIPT_SHA}:i9-qual-overnight/20261227T013206Z.tar.gz"]
    )


def main() -> int:
    # Load ORIGINAL frozen CP4 predictions directly from git commit 63f6fc5a (never touched!)
    recon_cp4 = json.loads(
        subprocess.check_output(
            ["git", "show", f"{FROZEN_SHA}:research/perf_interface/evidence/reconciliation.json"],
            text=True,
        )
    )
    frozen_idx: dict[tuple[str, str, str, str, int], dict] = {}
    for c in recon_cp4["cells"]:
        if c["impl"] == "w3" and c["arm"] == "m3a_lin_composed":
            frozen_idx[(c["corpus"], c["mode"], c["alloc_variant"], "m3a_lin_composed", c["threads"])] = c

    print(f"Fetching physical i9-10900K receipt {RECEIPT_SHA[:8]}...")
    raw_tar = fetch_receipt_tar_bytes()
    with tarfile.open(fileobj=io.BytesIO(raw_tar), mode="r:gz") as tf:
        outcome_txt = tf.extractfile("20261227T013206Z/run/outcome.txt").read().decode().strip()
        report_json = json.loads(tf.extractfile("20261227T013206Z/run/report.json").read().decode())
        report_md = tf.extractfile("20261227T013206Z/run/report.md").read().decode()

        # Group timed samples cleanly by (track, corpus, arm, alloc_mode, metric, threads)
        grp: dict[tuple, list[float]] = defaultdict(list)
        for track, fn in [("stream", "samples_stream.csv"), ("fresh", "samples_fresh.csv")]:
            rows = list(csv.DictReader(tf.extractfile(f"20261227T013206Z/run/{fn}").read().decode().splitlines()))
            for r in rows:
                if r["arm"] in ("m3a_lin_composed", "m0_branchless_composed"):
                    grp[(track, r["corpus"], r["arm"], r["alloc_mode"], r["metric"], int(r["threads"]))].append(float(r["ms"]))

        # Parse diagnostic perf files for wd-64 & wd-256
        perf_diag = {}
        for pf in sorted(n for n in tf.getnames() if n.endswith(".perf") and "/d1-" in n):
            key = Path(pf).stem
            perf_diag[key] = parse_perf_txt(tf.extractfile(pf).read().decode("utf-8", errors="replace"))

        # Parse median drop_ms per fresh (corpus, arm, alloc_mode, threads) from e33..e36-fresh-*.csv
        drop_grp: dict[tuple, list[float]] = defaultdict(list)
        for fn in sorted(n for n in tf.getnames() if re.search(r"/e3\d-fresh-\d+\.csv$", n)):
            rows = list(csv.DictReader(tf.extractfile(fn).read().decode().splitlines()))
            for r in rows:
                if r["arm"] in ("m3a_lin_composed", "m0_branchless_composed") and r.get("drop_ms"):
                    drop_grp[(r["corpus"], r["arm"], r["alloc_mode"], int(r["threads"]))].append(float(r["drop_ms"]))

    # Extract distinct OOS comparison rows
    oos_rows = []
    tsv_lines = [
        "boundary\tcorpus\tarm\talloc_mode\tthreads\tn\tobs_med_ms\tobs_gbs\tobs_drop_ms\tobs_drop_ns_b\tfrozen_low_gbs\tfrozen_central_gbs\tfrozen_high_gbs\tin_band\tcentral_err_pct\tprior_ipc\tprior_w_eff"
    ]

    def add_row(boundary: str, corp: str, arm: str, alloc_mode: str, t: int, metric: str, frozen_key: tuple | None) -> None:
        track = "stream" if boundary == "streaming" else "fresh"
        vs = grp.get((track, corp, arm, alloc_mode, metric, t), [])
        if not vs:
            return
        med_ms = statistics.median(vs)
        raw_b = RAW_BYTES[corp]
        obs_gbs = raw_b / (med_ms * 1e6)
        sv = sorted(vs)
        p10, p90 = sv[len(sv) // 10], sv[9 * len(sv) // 10]
        drop_vs = drop_grp.get((corp, arm, alloc_mode, t), [])
        drop_ms = statistics.median(drop_vs) if drop_vs else (0.0 if boundary == "streaming" else None)
        drop_ns_b = (drop_ms * 1e6 / raw_b) if (drop_ms is not None) else None

        fc = frozen_idx.get(frozen_key) if frozen_key else None
        lo = cen = hi = err_pct = prior_ipc = prior_weff = None
        in_band = None
        if fc:
            fld = "gbs_drop" if "drop" in boundary else "gbs_call"
            lo = fc[fld]["low"]
            cen = fc[fld]["central"]
            hi = fc[fld]["high"]
            in_band = bool(lo <= obs_gbs <= hi)
            err_pct = round((cen - obs_gbs) / max(1e-6, obs_gbs) * 100.0, 2)
            prior_ipc = fc["ipc"]
            prior_weff = fc["w_eff"]

        row = {
            "boundary": boundary,
            "corpus": corp,
            "arm": arm,
            "alloc_mode": alloc_mode,
            "threads": t,
            "n": len(vs),
            "obs_med_ms": round(med_ms, 3),
            "obs_p10_ms": round(p10, 3),
            "obs_p90_ms": round(p90, 3),
            "obs_gbs": round(obs_gbs, 3),
            "obs_drop_ms": round(drop_ms, 4) if drop_ms is not None else None,
            "obs_drop_ns_b": round(drop_ns_b, 5) if drop_ns_b is not None else None,
            "frozen_low_gbs": lo,
            "frozen_central_gbs": cen,
            "frozen_high_gbs": hi,
            "in_band": in_band,
            "central_err_pct": err_pct,
            "prior_ipc_skylake": prior_ipc,
            "prior_w_eff": prior_weff,
        }
        oos_rows.append(row)
        tsv_lines.append(
            f"{boundary}\t{corp}\t{arm}\t{alloc_mode}\t{t}\t{len(vs)}\t{row['obs_med_ms']}\t{row['obs_gbs']}\t"
            f"{row['obs_drop_ms']}\t{row['obs_drop_ns_b']}\t{lo}\t{cen}\t{hi}\t{in_band}\t{err_pct}\t{prior_ipc}\t{prior_weff}"
        )

    for corp in ("source", "binary", "wd-64", "wd-256"):
        fc_corp = CORP_MAP[corp]
        for t in (1, 4, 10, 20):
            add_row("streaming", corp, "m3a_lin_composed", "stream_bounded", t, "call_ms", (fc_corp, "stream", "streaming_reused", "m3a_lin_composed", t))
            add_row("fresh_4k_call", corp, "m3a_lin_composed", "calloc_4k", t, "call_ms", (fc_corp, "fresh", "fresh_calloc_4k_mid", "m3a_lin_composed", t))
            add_row("fresh_4k_drop", corp, "m3a_lin_composed", "calloc_4k", t, "drop_inc_ms", (fc_corp, "fresh", "fresh_calloc_4k_mid", "m3a_lin_composed", t))
            add_row("fresh_thp_call", corp, "m3a_lin_composed", "madv_hugepage", t, "call_ms", (fc_corp, "fresh", "fresh_madv_hugepage", "m3a_lin_composed", t))
            add_row("fresh_thp_drop", corp, "m3a_lin_composed", "madv_hugepage", t, "drop_inc_ms", (fc_corp, "fresh", "fresh_madv_hugepage", "m3a_lin_composed", t))
            # Control arm m0_branchless_composed (measured readout only, no CP4 frozen row)
            add_row("streaming", corp, "m0_branchless_composed", "stream_bounded", t, "call_ms", None)
            add_row("fresh_4k_call", corp, "m0_branchless_composed", "calloc_4k", t, "call_ms", None)
            add_row("fresh_4k_drop", corp, "m0_branchless_composed", "calloc_4k", t, "drop_inc_ms", None)

    # Compute summary band hit rates for m3a_lin_composed ONLY (no refit)
    m3a_scored = [r for r in oos_rows if r["arm"] == "m3a_lin_composed" and r["in_band"] is not None]
    by_bnd = {}
    for bnd in ("streaming", "fresh_4k_call", "fresh_4k_drop", "fresh_thp_call", "fresh_thp_drop"):
        sub = [r for r in m3a_scored if r["boundary"] == bnd]
        hits = sum(1 for r in sub if r["in_band"])
        mape = round(sum(abs(r["central_err_pct"]) for r in sub) / max(1, len(sub)), 2) if sub else None
        by_bnd[bnd] = {"hits": hits, "total": len(sub), "central_mape_pct": mape}

    # Parse diagnostic tail & explanation tables from report.md (`wd-64` & `wd-256`)
    diag_rows = []
    diag_explanations = []
    for line in report_md.splitlines():
        if re.match(r"^\|\s*(fresh|stream)\s*\|\s*(wd-64|wd-256)\s*\|\s*(default|one-a-core|quarter-chunks)", line):
            parts = [p.strip() for p in line.strip("|").split("|")]
            if len(parts) == 6:
                if parts[3].endswith("%"):
                    diag_explanations.append({
                        "track": parts[0],
                        "corpus": parts[1],
                        "setting": parts[2],
                        "default_tail_pct": float(parts[3].rstrip("%")),
                        "setting_tail_pct": float(parts[4].rstrip("%")),
                        "explanation": parts[5],
                    })
                else:
                    diag_rows.append({
                        "track": parts[0],
                        "corpus": parts[1],
                        "setting": parts[2],
                        "m3a_p50_ms": float(parts[3]),
                        "m3a_tail_p95_over_p50_pct": float(parts[4].rstrip("%")),
                        "steadier_arms_tail_pct": float(parts[5].rstrip("%")),
                    })

    # Clock summary from receipt report.json if available
    clock_info = report_json.get("machine", {}).get("clock_ghz", {}) if isinstance(report_json, dict) else {}
    outside = report_json.get("machine", {}) if isinstance(report_json, dict) else {}

    payload = {
        "schema": "upigz-w3-i9-oos-readout-v1",
        "label": "SEPARATELY LABELLED OUT-OF-SAMPLE PHYSICAL i9-10900K READOUT (832366c2) AGAINST ORIGINAL CP4 FROZEN PREDICTIONS (63f6fc5a) — NO REFIT",
        "receipt_commit": RECEIPT_SHA,
        "receipt_tarball": "i9-qual-overnight/20261227T013206Z.tar.gz",
        "frozen_predictions_commit": FROZEN_SHA,
        "refit_performed": False,
        "qualification_outcome": outcome_txt,
        "band_coverage_by_boundary": by_bnd,
        "total_scored_cells": len(m3a_scored),
        "total_in_band": sum(1 for r in m3a_scored if r["in_band"]),
        "d1_perf_diagnostics": perf_diag,
        "high_thread_tail_diagnostics": diag_rows,
        "high_thread_tail_explanations": diag_explanations,
        "machine_clock_ghz": clock_info,
        "machine_summary": {k: outside.get(k) for k in ("outside_cpus_mean", "outside_cpus_max", "package_c_max", "package_c_median", "core_throttles", "package_throttles") if k in outside},
        "rows": oos_rows,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")
    OUT_TSV.write_text("\n".join(tsv_lines) + "\n")

    print(f"OOS READOUT COMPLETE: {payload['total_in_band']}/{payload['total_scored_cells']} m3a cells inside original CP4 frozen bands (NO REFIT)")
    for bnd, st in by_bnd.items():
        print(f"  {bnd:16s}: {st['hits']:2d}/{st['total']:2d} in-band  central_MAPE={st['central_mape_pct']}%")
    print("\nKey wd-64 / wd-256 m3a_lin_composed OOS rows:")
    for r in oos_rows:
        if r["arm"] == "m3a_lin_composed" and r["corpus"] in ("wd-64", "wd-256") and r["threads"] in (1, 4, 10, 20):
            if r["boundary"] in ("streaming", "fresh_4k_call", "fresh_4k_drop", "fresh_thp_call"):
                print(f"  {r['boundary']:14s} {r['corpus']:6s} t={r['threads']:2d}: obs={r['obs_gbs']:5.2f} GB/s (drop={r['obs_drop_ns_b']}) vs frozen={r['frozen_central_gbs']} [{r['frozen_low_gbs']}, {r['frozen_high_gbs']}] in_band={r['in_band']} err={r['central_err_pct']}%")
    print("\nDiagnostic d1 perf counters (wd-256 / wd-64):")
    for k, v in sorted(perf_diag.items()):
        print(f"  {k:28s}: ipc={v.get('ipc')} ghz={v.get('ghz')} cpus={v.get('cpus_utilized')} ctxsw={v.get('context-switches')} flt={v.get('page-faults')} cm={v.get('cache-misses')}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

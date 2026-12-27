#!/usr/bin/env python3
"""Automated scorer for the preregistered i9-10900K calibration bundle (`i9_calibration`).

Reads a completed calibration tarball directory produced by `run_i9_cal.sh` and
compares against `predictions_frozen.json` without refitting thresholds.
Produces updated provisional hardware parameters for `projectors` and `critpath`.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path


def parse_probe_tsv(txt: str) -> dict:
    out: dict = {"chase": {}, "alloc_drop": {}}
    for line in txt.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split("\t")
        if parts[0] == "ghz":
            out["ghz"] = float(parts[1])
        elif parts[0] == "chase":
            kv = dict(p.split("=", 1) for p in parts[1:])
            out["chase"][int(kv["kib"])] = {"min_ns": float(kv["min_ns"]), "med_ns": float(kv["med_ns"])}
        elif parts[0] == "coherence_pingpong":
            kv = dict(p.split("=", 1) for p in parts[1:])
            out["coherence_ns"] = float(kv["roundtrip_half_ns"])
        elif parts[0] == "alloc_drop":
            kv = dict(p.split("=", 1) for p in parts[1:])
            out["alloc_drop"][int(kv["threads"])] = {
                "mib": int(kv["mib"]),
                "touch_ns_b": float(kv["touch_ns_b"]),
                "drop_ns_b": float(kv["drop_ns_b"]),
                "total_ns_b": float(kv["total_ns_b"]),
            }
    return out


def parse_perf_stat_kv(txt: str) -> dict:
    events: dict[str, float] = {}
    for line in txt.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        cols = line.split(",")
        if len(cols) >= 3:
            val_s, _unit, name = cols[0].strip(), cols[1].strip(), cols[2].strip()
            if val_s in ("", "<not supported>", "<not counted>"):
                continue
            try:
                events[name] = float(val_s)
            except ValueError:
                continue
    return events


def score_bundle(bundle_dir: Path, frozen_path: Path) -> dict:
    frozen = json.loads(frozen_path.read_text())
    probe_file = bundle_dir / "probe_idle.tsv"
    if not probe_file.exists():
        return {"status": "INVALID", "reason": f"missing {probe_file.name}"}

    probe = parse_probe_tsv(probe_file.read_text())
    l3_curve = []
    for k_file in sorted(bundle_dir.glob("probe_l3_k*.tsv")):
        k = int(k_file.stem.replace("probe_l3_k", ""))
        pk = parse_probe_tsv(k_file.read_text())
        if 2048 in pk["chase"]:
            l3_curve.append({"k": k, "l3_2m_med_ns": pk["chase"][2048]["med_ns"], "dram_64m_med_ns": pk["chase"].get(65536, {}).get("med_ns")})

    # Extract perf calibration cells if present
    perf_cells = {}
    for pf in sorted(bundle_dir.glob("perf_*.csv")):
        perf_cells[pf.stem.replace("perf_", "")] = parse_perf_stat_kv(pf.read_text())

    # Check alignment control (`default` vs `jcc32`) when both exist
    alignment_flags = {}
    for cell in list(perf_cells.keys()):
        if cell.endswith("_default"):
            base = cell[: -len("_default")]
            jcc = base + "_jcc32"
            if jcc in perf_cells:
                c_def = perf_cells[cell].get("cycles", 0.0)
                c_jcc = perf_cells[jcc].get("cycles", 0.0)
                if c_def > 0 and c_jcc > 0:
                    ratio = c_jcc / c_def
                    alignment_flags[base] = {
                        "jcc32_over_default_cycles": round(ratio, 4),
                        "sensitive": abs(ratio - 1.0) > 0.085,
                    }

    # Check frozen rules: LLC miss ratio & L3/DRAM exposed latency sanity
    derived = {
        "ghz_1core": probe.get("ghz"),
        "coherence_ns_per_line": probe.get("coherence_ns"),
        "alloc_drop": probe.get("alloc_drop", {}),
        "l3_loaded_curve": l3_curve,
    }
    if 65536 in probe.get("chase", {}):
        derived["dram_64m_med_ns"] = probe["chase"][65536]["med_ns"]
    if 2048 in probe.get("chase", {}):
        derived["l3_2m_med_ns"] = probe["chase"][2048]["med_ns"]

    # Derive dram_exposed if multicore cell exists
    exposures = {}
    for cell_name, ev in perf_cells.items():
        if "LONGEST_LAT_CACHE.MISS" in ev and "cycles" in ev:
            exposures[cell_name] = {
                "llc_miss": ev["LONGEST_LAT_CACHE.MISS"],
                "llc_ref": ev.get("LONGEST_LAT_CACHE.REFERENCE", 0.0),
                "cycles": ev["cycles"],
                "instructions": ev.get("instructions", 0.0),
                "ipc": round(ev.get("instructions", 0.0) / max(1.0, ev["cycles"]), 4),
                "branch_misses": ev.get("branch-misses", 0.0),
            }

    # Compare observed default cells against frozen [low, central, high] prediction bands
    frozen_by_cell = {c["cell"]: c for c in frozen.get("cells", []) if "cell" in c}
    ghz_all = float(frozen.get("hardware_priors", {}).get("ghz_all_core", 4.9))
    ghz_1 = float(frozen.get("hardware_priors", {}).get("ghz_1core", probe.get("ghz", 5.2)))
    wd64_raw_bytes = 67098931.0
    band_checks = {}
    for cell_name, ev in perf_cells.items():
        if not cell_name.endswith("_default"):
            continue
        base = cell_name[: -len("_default")]
        fc = frozen_by_cell.get(base)
        if not fc:
            continue
        cyc = ev.get("cycles", 0.0)
        insns = ev.get("instructions", 0.0)
        obs_ipc = insns / cyc if cyc > 0 else None
        ghz_use = probe.get("ghz") or (ghz_1 if fc.get("threads", 1) <= 1 else ghz_all)
        obs_wall_s = ev.get("duration_time")
        if obs_wall_s is None and cyc > 0 and ghz_use > 0 and fc.get("corpus") == "wd-64":
            obs_wall_s = cyc / (ghz_use * 1e9)
        obs_gbs = (wd64_raw_bytes / obs_wall_s / 1e9) if (obs_wall_s and obs_wall_s > 0 and fc.get("corpus") == "wd-64") else None
        lo = fc.get("gbs_call_low")
        hi = fc.get("gbs_call_high")
        in_band = None
        if obs_gbs is not None and lo is not None and hi is not None:
            in_band = bool(lo <= obs_gbs <= hi)
        band_checks[base] = {
            "dispatch_role": fc.get("dispatch_role"),
            "actual_resolved_path": fc.get("actual_resolved_path"),
            "obs_ipc": round(obs_ipc, 4) if obs_ipc is not None else None,
            "prior_ipc_skylake": fc.get("ipc_prior_skylake"),
            "obs_gbs_implied": round(obs_gbs, 3) if obs_gbs is not None else None,
            "frozen_low_gbs": lo,
            "frozen_central_gbs": fc.get("gbs_call_central"),
            "frozen_high_gbs": hi,
            "in_band": in_band,
            "alignment_sensitive": alignment_flags.get(base, {}).get("sensitive"),
        }

    # Estimate dram_exposed from paired t=6 vs t=7 warm-pool LLC miss & cycle delta when present
    dram_exposed_est = None
    for prefix in ("w5_cand_stream", "w3_m3a_stream"):
        c6 = perf_cells.get(f"{prefix}_t6_default")
        c7 = perf_cells.get(f"{prefix}_t7_default")
        if c6 and c7 and "LONGEST_LAT_CACHE.MISS" in c6 and "LONGEST_LAT_CACHE.MISS" in c7:
            d_miss = c7["LONGEST_LAT_CACHE.MISS"] - c6["LONGEST_LAT_CACHE.MISS"]
            d_cyc = c7.get("cycles", 0.0) - c6.get("cycles", 0.0)
            if d_miss > 0 and d_cyc > 0:
                dram_lat_cyc = (derived.get("dram_64m_med_ns", 82.0) or 82.0) * ghz_all
                dram_exposed_est = {
                    "source_pair": f"{prefix}_t6_vs_t7",
                    "delta_llc_miss": d_miss,
                    "delta_cycles": d_cyc,
                    "exposed_fraction": round(max(0.0, min(1.5, d_cyc / (d_miss * dram_lat_cyc))), 4),
                }
                break

    return {
        "status": "SCORED",
        "frozen_schema": frozen.get("schema"),
        "derived_parameters": derived,
        "perf_summaries": exposures,
        "alignment_checks": alignment_flags,
        "band_checks": band_checks,
        "dram_exposed_estimate": dram_exposed_est,
        "frozen_targets_count": len(frozen.get("cells", [])),
    }


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: score_i9_cal.py BUNDLE_DIR [FROZEN_JSON]", file=sys.stderr)
        return 2
    bundle_dir = Path(sys.argv[1])
    frozen_path = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).parent / "predictions_frozen.json"
    res = score_bundle(bundle_dir, frozen_path)
    print(json.dumps(res, indent=2))
    return 0 if res["status"] == "SCORED" else 1


if __name__ == "__main__":
    raise SystemExit(main())

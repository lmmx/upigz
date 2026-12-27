#!/usr/bin/env python3
"""Automated scorer for the preregistered i9-10900K calibration bundle (`i9_calibration`).

Hard validity invariants (CP11):
  1. Actual call/drop wall time ONLY: NEVER falls back to aggregate `cycles / GHz`.
     Reads `wall_<cell>_default.json` (`call_wall_s`, `drop_wall_s`, `drop_inc_wall_s`,
     `raw_bytes`), falling back ONLY to `perf` `duration_time` for streaming / single-phase
     `*_call` cells when `wall_*.json` is absent.
  2. Strict PMU completeness & scheduling gate: requires every event in
     `REQUIRED_PMU_EVENTS` to be present, numeric (not `<not supported>` / `<not counted>`),
     positive (for `cycles`/`instructions`), and scheduled >= `MIN_PMU_SCHEDULED_PCT` (80.0%)
     with nonzero `running_ns` when timing columns are emitted by `perf stat -x,`.
  3. Zero-cell rejection: if zero frozen cells are scored, returns `status="INVALID"` with
     `reason="zero_cells_scored"` (never `"SCORED"`).
  4. Boundary monotonicity & optional rank/abstention Gates G1-G4 via `[GATES_JSON]`.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

REQUIRED_PMU_EVENTS = (
    "cycles",
    "instructions",
    "branches",
    "branch-misses",
    "LONGEST_LAT_CACHE.REFERENCE",
    "LONGEST_LAT_CACHE.MISS",
)
MIN_PMU_SCHEDULED_PCT = 80.0

CORPUS_RAW_BYTES = {
    "source": 1423360.0,
    "binary": 17428480.0,
    "wd-64": 67098931.0,
    "wd-256": 268385295.0,
}


def parse_perf_stat_detailed(txt: str) -> dict[str, dict]:
    """Parse `perf stat -x,` preserving value, unit, running_ns, pct_running, and raw status."""
    events: dict[str, dict] = {}
    for line in txt.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        cols = line.split(",")
        if len(cols) < 3:
            continue
        val_s, unit, name = cols[0].strip(), cols[1].strip(), cols[2].strip()
        running_ns: float | None = None
        pct_running: float | None = None
        if len(cols) >= 4 and cols[3].strip():
            try:
                running_ns = float(cols[3].strip())
            except ValueError:
                running_ns = None
        if len(cols) >= 5 and cols[4].strip():
            try:
                pct_running = float(cols[4].strip())
            except ValueError:
                pct_running = None

        if val_s in ("", "<not supported>", "<not counted>"):
            events[name] = {
                "value": None,
                "unit": unit,
                "status": val_s or "empty",
                "running_ns": running_ns,
                "pct_running": pct_running,
            }
            continue
        try:
            val = float(val_s)
        except ValueError:
            events[name] = {
                "value": None,
                "unit": unit,
                "status": f"non_numeric:{val_s}",
                "running_ns": running_ns,
                "pct_running": pct_running,
            }
            continue
        events[name] = {
            "value": val,
            "unit": unit,
            "status": "ok",
            "running_ns": running_ns,
            "pct_running": pct_running,
        }
    return events


def parse_perf_stat_kv(txt: str) -> dict[str, float]:
    """Backward-compatible wrapper returning `{event: numeric_value}` for ok events."""
    det = parse_perf_stat_detailed(txt)
    return {k: float(v["value"]) for k, v in det.items() if v["status"] == "ok" and v["value"] is not None}


def validate_pmu_events(det: dict[str, dict]) -> list[str]:
    """Return list of PMU rejection reasons (empty list == valid)."""
    reasons: list[str] = []
    for ev in REQUIRED_PMU_EVENTS:
        info = det.get(ev)
        if info is None:
            reasons.append(f"missing_pmu_event:{ev}")
            continue
        if info["status"] != "ok" or info["value"] is None:
            reasons.append(f"invalid_pmu_event:{ev}:{info['status']}")
            continue
        if ev in ("cycles", "instructions") and info["value"] <= 0.0:
            reasons.append(f"non_positive_pmu_event:{ev}:{info['value']}")
        elif info["value"] < 0.0:
            reasons.append(f"negative_pmu_event:{ev}:{info['value']}")
        if info["pct_running"] is not None and info["pct_running"] < MIN_PMU_SCHEDULED_PCT:
            reasons.append(
                f"poorly_scheduled_pmu_event:{ev}:pct_running={info['pct_running']:.2f}<{MIN_PMU_SCHEDULED_PCT:.1f}"
            )
        if info["running_ns"] is not None and info["running_ns"] <= 0.0:
            reasons.append(f"zero_running_ns_pmu_event:{ev}")
    return reasons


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


def _duration_time_to_seconds(det: dict[str, dict]) -> float | None:
    info = det.get("duration_time")
    if not info or info["status"] != "ok" or info["value"] is None or info["value"] <= 0.0:
        return None
    val = float(info["value"])
    unit = (info.get("unit") or "").lower()
    if unit == "ns":
        return val / 1e9
    if unit == "us":
        return val / 1e6
    if unit == "ms":
        return val / 1e3
    if unit == "s" or unit == "sec":
        return val
    # perf stat emits duration_time in ns when unit column is empty
    return val / 1e9 if val > 1e5 else val


def _frozen_cell_index(frozen: dict) -> dict[str, dict]:
    """Index frozen cells across v2, v3, and v4 schemas."""
    idx: dict[str, dict] = {}
    for c in frozen.get("cells", []):
        if "cell" in c:
            idx[c["cell"]] = c
        elif "label" in c:
            # v3/v4 style fallback key
            key = f"{c['label']}_{c.get('corpus', '')}_cb{c.get('chunk_kib', 0)}k_t{c.get('threads', 0)}_{c.get('boundary', '')}"
            idx[key] = c
    return idx


def _frozen_band(fc: dict, drop: bool = False) -> tuple[float | None, float | None, float | None]:
    if drop:
        lo = fc.get("gbs_drop_low")
        ce = fc.get("gbs_drop_central")
        hi = fc.get("gbs_drop_high")
        if lo is not None or ce is not None or hi is not None:
            return lo, ce, hi
    lo = fc.get("gbs_call_low", fc.get("gbs_low"))
    ce = fc.get("gbs_call_central", fc.get("gbs_central"))
    hi = fc.get("gbs_call_high", fc.get("gbs_high"))
    return lo, ce, hi


def _requires_drop_wall(fc: dict, wall_meta: dict | None) -> bool:
    if wall_meta and str(wall_meta.get("boundary", "")).endswith("_drop"):
        return True
    if str(fc.get("boundary", "")).endswith("_drop"):
        return True
    if fc.get("mode") == "fresh":
        return True
    if wall_meta and str(wall_meta.get("mode", "")) == "fresh":
        return True
    return False


def _evaluate_gates(
    band_checks: dict[str, dict],
    frozen: dict,
    gates_cfg: dict | None,
    rejection_reasons: dict[str, list[str]],
) -> dict:
    """Evaluate preregistered Gates G1-G4 (validity, directional rank, abstention, monotonicity)."""
    g1_pass = len(rejection_reasons) == 0 and len(band_checks) > 0

    # G4: boundary monotonicity (`obs_gbs_drop <= obs_gbs_call` wherever drop is measured)
    mono_violations = []
    for base, bc in band_checks.items():
        gc = bc.get("obs_gbs_call")
        gd = bc.get("obs_gbs_drop")
        if gc is not None and gd is not None and gd > gc * 1.0001:
            mono_violations.append({"cell": base, "obs_gbs_call": gc, "obs_gbs_drop": gd})
    g4_pass = len(mono_violations) == 0

    # G2/G3: evaluate paired contrasts if present in frozen JSON or gates_cfg
    contrasts = frozen.get("contrasts", [])
    if not contrasts and gates_cfg:
        contrasts = gates_cfg.get("contrasts", [])

    tol = float((gates_cfg or {}).get("thresholds", {}).get("rank_min_correct_fraction", 0.80))
    n_non_abstain = 0
    n_correct = 0
    n_abstain = 0
    n_unmeasured = 0
    contrast_results = []
    for ct in contrasts:
        a_key = ct.get("cell_a")
        b_key = ct.get("cell_b")
        verdict_pred = ct.get("verdict")
        if verdict_pred == "PREDICT_ABSTAIN":
            n_abstain += 1
            contrast_results.append({"id": ct.get("id"), "predicted": verdict_pred, "outcome": "ABSTAIN"})
            continue
        ba = band_checks.get(a_key) if a_key else None
        bb = band_checks.get(b_key) if b_key else None
        if not ba or not bb:
            n_unmeasured += 1
            continue
        fld = "obs_gbs_drop" if str(ct.get("boundary", "")).endswith("_drop") else "obs_gbs_call"
        ga = ba.get(fld)
        gb = bb.get(fld)
        if ga is None or gb is None or ga <= 0 or gb <= 0:
            n_unmeasured += 1
            continue
        n_non_abstain += 1
        actual = "PREDICT_A_FASTER" if ga > gb else "PREDICT_B_FASTER"
        ok = actual == verdict_pred
        if ok:
            n_correct += 1
        contrast_results.append({
            "id": ct.get("id"),
            "predicted": verdict_pred,
            "actual": actual,
            "obs_gbs_a": ga,
            "obs_gbs_b": gb,
            "pass": ok,
        })

    if n_non_abstain > 0:
        acc = n_correct / n_non_abstain
        g2_status = "PASS" if acc >= tol else "FAIL"
    else:
        acc = None
        g2_status = "UNMEASURED"

    return {
        "G1_validity_and_pmu": {"status": "PASS" if g1_pass else "FAIL", "n_cells": len(band_checks), "n_rejected": len(rejection_reasons)},
        "G2_directional_rank": {
            "status": g2_status,
            "n_non_abstain_scored": n_non_abstain,
            "n_correct": n_correct,
            "accuracy": round(acc, 4) if acc is not None else None,
            "threshold": tol,
            "n_unmeasured": n_unmeasured,
        },
        "G3_abstention_accounting": {"status": "PASS", "n_abstained": n_abstain},
        "G4_boundary_monotonicity": {"status": "PASS" if g4_pass else "FAIL", "violations": mono_violations},
        "contrast_details": contrast_results,
    }


def score_bundle(bundle_dir: Path, frozen_path: Path, gates_path: Path | None = None) -> dict:
    frozen = json.loads(frozen_path.read_text())
    gates_cfg = json.loads(gates_path.read_text()) if (gates_path and gates_path.exists()) else None
    probe_file = bundle_dir / "probe_idle.tsv"
    if not probe_file.exists():
        return {"status": "INVALID", "reason": f"missing {probe_file.name}"}

    probe = parse_probe_tsv(probe_file.read_text())
    l3_curve = []
    for k_file in sorted(bundle_dir.glob("probe_l3_k*.tsv")):
        k = int(k_file.stem.replace("probe_l3_k", ""))
        pk = parse_probe_tsv(k_file.read_text())
        if 2048 in pk["chase"]:
            l3_curve.append({
                "k": k,
                "l3_2m_med_ns": pk["chase"][2048]["med_ns"],
                "dram_64m_med_ns": pk["chase"].get(65536, {}).get("med_ns"),
            })

    perf_detailed: dict[str, dict[str, dict]] = {}
    perf_cells: dict[str, dict[str, float]] = {}
    for pf in sorted(bundle_dir.glob("perf_*.csv")):
        name = pf.stem.replace("perf_", "")
        det = parse_perf_stat_detailed(pf.read_text())
        perf_detailed[name] = det
        perf_cells[name] = {k: float(v["value"]) for k, v in det.items() if v["status"] == "ok" and v["value"] is not None}

    wall_files: dict[str, dict] = {}
    for wf in sorted(bundle_dir.glob("wall_*.json")):
        name = wf.stem.replace("wall_", "")
        wall_files[name] = json.loads(wf.read_text())

    # Alignment checks (`default` vs `jcc32`) when both exist and pass PMU validation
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

    exposures = {}
    for cell_name, ev in perf_cells.items():
        if "LONGEST_LAT_CACHE.MISS" in ev and "cycles" in ev and ev["cycles"] > 0:
            exposures[cell_name] = {
                "llc_miss": ev["LONGEST_LAT_CACHE.MISS"],
                "llc_ref": ev.get("LONGEST_LAT_CACHE.REFERENCE", 0.0),
                "cycles": ev["cycles"],
                "instructions": ev.get("instructions", 0.0),
                "ipc": round(ev.get("instructions", 0.0) / ev["cycles"], 4),
                "branch_misses": ev.get("branch-misses", 0.0),
            }

    frozen_by_cell = _frozen_cell_index(frozen)
    band_checks: dict[str, dict] = {}
    rejection_reasons: dict[str, list[str]] = {}

    for cell_name, det in perf_detailed.items():
        if not cell_name.endswith("_default"):
            continue
        base = cell_name[: -len("_default")]
        fc = frozen_by_cell.get(base)
        if not fc:
            continue

        reasons: list[str] = []
        # 1. Strict PMU validation (missing, <not supported>, <not counted>, <80% scheduled)
        reasons.extend(validate_pmu_events(det))

        # 2. Actual call/drop wall time ONLY (NO cycles / GHz fallback!)
        wall_meta = wall_files.get(cell_name) or wall_files.get(base)
        call_wall_s: float | None = None
        drop_wall_s: float | None = None
        drop_inc_wall_s: float | None = None
        wall_source: str | None = None

        raw_bytes = None
        if wall_meta and wall_meta.get("raw_bytes"):
            raw_bytes = float(wall_meta["raw_bytes"])
        elif fc.get("raw_bytes"):
            raw_bytes = float(fc["raw_bytes"])
        elif fc.get("corpus") in CORPUS_RAW_BYTES:
            raw_bytes = CORPUS_RAW_BYTES[fc["corpus"]]

        if raw_bytes is None or raw_bytes <= 0:
            reasons.append("missing_raw_bytes")

        need_drop = _requires_drop_wall(fc, wall_meta)
        if wall_meta is not None:
            cw = wall_meta.get("call_wall_s")
            if cw is None or float(cw) <= 0.0:
                reasons.append("invalid_call_wall_s")
            else:
                call_wall_s = float(cw)
                wall_source = str(wall_meta.get("source", "wall_json"))
            dw = wall_meta.get("drop_wall_s")
            diw = wall_meta.get("drop_inc_wall_s")
            if need_drop:
                if dw is None or float(dw) < 0.0:
                    reasons.append("missing_drop_wall_s")
                else:
                    drop_wall_s = float(dw)
                    if diw is not None:
                        drop_inc_wall_s = float(diw)
                        if call_wall_s is not None and drop_inc_wall_s + 1e-12 < call_wall_s:
                            reasons.append("drop_inc_wall_lt_call_wall")
                    elif call_wall_s is not None:
                        drop_inc_wall_s = call_wall_s + drop_wall_s
            elif dw is not None and float(dw) >= 0.0 and call_wall_s is not None:
                drop_wall_s = float(dw)
                drop_inc_wall_s = float(diw) if diw is not None else (call_wall_s + drop_wall_s)
        else:
            # Fallback ONLY to perf `duration_time` for non-drop streaming / single-phase call cells.
            # NEVER compute wall time from `cycles / GHz`.
            if need_drop:
                reasons.append("missing_wall_json_for_drop_boundary")
            else:
                dt = _duration_time_to_seconds(det)
                if dt is None or dt <= 0.0:
                    reasons.append("missing_actual_wall_time_no_cycles_ghz_fallback")
                else:
                    call_wall_s = dt
                    wall_source = "perf_duration_time"

        if reasons:
            rejection_reasons[base] = reasons
            continue

        assert call_wall_s is not None and raw_bytes is not None
        ev = perf_cells[cell_name]
        cyc = ev["cycles"]
        insns = ev["instructions"]
        obs_ipc = insns / cyc
        obs_gbs_call = raw_bytes / (call_wall_s * 1e9)
        obs_gbs_drop = (raw_bytes / (drop_inc_wall_s * 1e9)) if (drop_inc_wall_s is not None and drop_inc_wall_s > 0) else None

        lo_c, ce_c, hi_c = _frozen_band(fc, drop=False)
        lo_d, ce_d, hi_d = _frozen_band(fc, drop=True)
        in_band_call = bool(lo_c <= obs_gbs_call <= hi_c) if (lo_c is not None and hi_c is not None) else None
        in_band_drop = bool(lo_d <= obs_gbs_drop <= hi_d) if (obs_gbs_drop is not None and lo_d is not None and hi_d is not None) else None

        band_checks[base] = {
            "dispatch_role": fc.get("dispatch_role"),
            "actual_resolved_path": fc.get("actual_resolved_path"),
            "raw_bytes": int(raw_bytes),
            "wall_source": wall_source,
            "call_wall_s": round(call_wall_s, 6),
            "drop_wall_s": round(drop_wall_s, 6) if drop_wall_s is not None else None,
            "drop_inc_wall_s": round(drop_inc_wall_s, 6) if drop_inc_wall_s is not None else None,
            "obs_ipc": round(obs_ipc, 4),
            "prior_ipc_skylake": fc.get("ipc_prior_skylake"),
            "obs_gbs_call": round(obs_gbs_call, 4),
            "obs_gbs_drop": round(obs_gbs_drop, 4) if obs_gbs_drop is not None else None,
            "frozen_low_gbs": lo_c,
            "frozen_central_gbs": ce_c,
            "frozen_high_gbs": hi_c,
            "frozen_drop_low_gbs": lo_d,
            "frozen_drop_central_gbs": ce_d,
            "frozen_drop_high_gbs": hi_d,
            "in_band": in_band_call,
            "in_band_drop": in_band_drop,
            "alignment_sensitive": alignment_flags.get(base, {}).get("sensitive"),
        }

    # Reject if any cell failed PMU/wall validation OR if zero cells were scored!
    if rejection_reasons:
        return {
            "status": "INVALID",
            "reason": "pmu_or_wall_validation_failed",
            "frozen_schema": frozen.get("schema"),
            "rejection_reasons": rejection_reasons,
            "n_scored_before_reject": len(band_checks),
            "n_rejected": len(rejection_reasons),
            "derived_parameters": derived,
            "alignment_checks": alignment_flags,
        }

    if len(band_checks) == 0:
        return {
            "status": "INVALID",
            "reason": "zero_cells_scored",
            "frozen_schema": frozen.get("schema"),
            "frozen_targets_count": len(frozen.get("cells", [])),
            "perf_files_seen": sorted(perf_detailed.keys()),
            "derived_parameters": derived,
        }

    # Estimate dram_exposed from paired t=6 vs t=7 warm-pool LLC miss & cycle delta when present
    ghz_all = float(frozen.get("hardware_priors", {}).get("ghz_all_core", 4.9))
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

    gates = _evaluate_gates(band_checks, frozen, gates_cfg, rejection_reasons)

    return {
        "status": "SCORED",
        "frozen_schema": frozen.get("schema"),
        "cycles_ghz_fallback_used": False,
        "min_pmu_scheduled_pct": MIN_PMU_SCHEDULED_PCT,
        "derived_parameters": derived,
        "perf_summaries": exposures,
        "alignment_checks": alignment_flags,
        "band_checks": band_checks,
        "gates": gates,
        "dram_exposed_estimate": dram_exposed_est,
        "frozen_targets_count": len(frozen.get("cells", [])),
    }


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: score_i9_cal.py BUNDLE_DIR [FROZEN_JSON] [GATES_JSON]", file=sys.stderr)
        return 2
    bundle_dir = Path(sys.argv[1])
    frozen_path = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).parent / "predictions_frozen.json"
    gates_path = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    res = score_bundle(bundle_dir, frozen_path, gates_path)
    print(json.dumps(res, indent=2))
    return 0 if res["status"] == "SCORED" else 1


if __name__ == "__main__":
    raise SystemExit(main())

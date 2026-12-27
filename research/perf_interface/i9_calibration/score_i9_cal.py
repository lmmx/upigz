#!/usr/bin/env python3
"""Score measured call/drop walls. Grid bundles require exact coverage and both layouts."""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path

if __package__:
    from .grid import CORPORA, LAYOUTS, boundary, fingerprint, index_cells, plan, validate_contrasts
else:
    from grid import CORPORA, LAYOUTS, boundary, fingerprint, index_cells, plan, validate_contrasts

REQUIRED_PMU_EVENTS = (
    "cycles",
    "instructions",
    "branches",
    "branch-misses",
    "LONGEST_LAT_CACHE.REFERENCE",
    "LONGEST_LAT_CACHE.MISS",
)
MIN_PMU_SCHEDULED_PCT = 80.0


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
        if name in events:
            raise ValueError(f"duplicate perf event {name}")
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

        if (running_ns is not None and not math.isfinite(running_ns)) or (
            pct_running is not None and not math.isfinite(pct_running)
        ):
            raise ValueError(f"nonfinite PMU timing {name}")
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
            if not math.isfinite(val):
                raise ValueError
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
        if info["pct_running"] is None or info["running_ns"] is None or info["pct_running"] > 100.0:
            reasons.append(f"invalid_scheduling_columns:{ev}")
        elif info["pct_running"] < MIN_PMU_SCHEDULED_PCT:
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
    return val / 1e9 if not unit else None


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


def _number(value) -> float | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        n = float(value)
    except (ValueError, TypeError, OverflowError):
        return None
    return n if math.isfinite(n) else None


def _check(row, det, wall, expected, flags):
    reasons = validate_pmu_events(det)
    b = boundary(row)
    fresh = b.startswith("fresh_") or row.get("mode") == "fresh"
    wanted = row.get("raw_bytes") or CORPORA.get(row.get("corpus"), {}).get("raw_bytes")
    call = drop = inc = None
    if wall is not None:
        for key, value in expected.items():
            if wall.get(key) != value:
                reasons.append(f"wall_identity_mismatch:{key}")
        raw = _number(wall.get("raw_bytes", wanted))
        if wanted is not None and raw != wanted:
            reasons.append("raw_bytes_mismatch")
        call = _number(wall.get("call_wall_s"))
        if call is None or call <= 0:
            reasons.append("invalid_call_wall_s")
        source = wall.get("source", "wall_json")
        fresh |= wall.get("mode") == "fresh" or str(wall.get("boundary", "")).startswith("fresh_")
        drop = _number(wall.get("drop_wall_s"))
        if fresh and (drop is None or drop < 0):
            reasons.append("missing_drop_wall_s")
        if wall.get("drop_wall_s") is not None and (drop is None or drop < 0):
            reasons.append("invalid_drop_wall_s")
        if wall.get("drop_inc_wall_s") is not None:
            inc = _number(wall["drop_inc_wall_s"])
            if inc is None or inc <= 0 or drop is None:
                reasons.append("invalid_drop_inc_wall_s")
            elif call is not None:
                if inc + 1e-12 < call:
                    reasons.append("drop_inc_wall_lt_call_wall")
                if not math.isclose(inc, call + drop, rel_tol=1e-9, abs_tol=1e-12 if expected else 1.5e-6):
                    reasons.append("drop_inc_wall_sum_mismatch")
        elif drop is not None and call is not None:
            inc = call + drop
    else:
        raw = _number(wanted)
        # Only historical non-grid streaming data may supply a measured duration this way.
        if fresh:
            reasons.append("missing_wall_json_for_drop_boundary")
        elif expected:
            reasons.append("missing_wall_json")
        else:
            call = _duration_time_to_seconds(det)
            if call is None:
                reasons.append("missing_actual_wall_time_no_cycles_ghz_fallback")
            source = "perf_duration_time"

    if raw is None or raw <= 0 or not raw.is_integer():
        reasons.append("missing_raw_bytes")
    if reasons:
        return None, reasons
    obs = raw / call / 1e9
    obs_drop = raw / inc / 1e9 if inc is not None else None
    lo, mid, hi = _frozen_band(row)
    ld, md, hd = _frozen_band(row, drop=True)
    drop_cell = b.endswith("_drop")
    value = obs_drop if drop_cell else obs
    if drop_cell and "gbs_drop_central" in row:
        lo, mid, hi = ld, md, hd
    if expected and not (0 < lo <= mid <= hi < math.inf):
        raise ValueError("invalid frozen throughput band")
    if not (0 < value < math.inf):
        return None, ["invalid_throughput"]
    return {
        "dispatch_role": row.get("dispatch_role"),
        "actual_resolved_path": row.get("actual_resolved_path", f"{row.get('impl')}/{row.get('arm')}"),
        "boundary": b,
        "raw_bytes": int(raw),
        "wall_source": source,
        "call_wall_s": call,
        "drop_wall_s": drop,
        "drop_inc_wall_s": inc,
        "obs_ipc": round(det["instructions"]["value"] / det["cycles"]["value"], 4),
        "prior_ipc_skylake": row.get("ipc_prior_skylake"),
        "obs_gbs_call": obs,
        "obs_gbs_drop": obs_drop,
        "obs_gbs": value,
        "frozen_low_gbs": lo,
        "frozen_central_gbs": mid,
        "frozen_high_gbs": hi,
        "frozen_drop_low_gbs": ld,
        "frozen_drop_central_gbs": md,
        "frozen_drop_high_gbs": hd,
        "wall_error_pct": 100 * (value / mid - 1) if mid else None,
        "in_band": lo <= value <= hi if lo is not None and hi is not None else None,
        "in_band_drop": (ld <= obs_drop <= hd if obs_drop is not None and ld is not None
                         and hd is not None and (drop_cell or "gbs_drop_central" in row) else None),
        "alignment_sensitive": flags.get("sensitive"),
    }, []


def _evaluate_gates(checks, pairs, threshold):
    violations = [
        key for key, c in checks.items()
        if c["obs_gbs_drop"] is not None and c["obs_gbs_drop"] > c["obs_gbs_call"] * 1.0001
    ]
    called = correct = abstain = missing = 0
    details = []
    for pair in pairs:
        pred = pair["verdict"]
        d = {"id": pair["id"], "predicted": pred}
        details.append(d)
        a, b = checks.get(pair["cell_a"]), checks.get(pair["cell_b"])
        if not a or not b:
            missing += 1
            d["outcome"] = "UNMEASURED"
            continue
        ga, gb = a["obs_gbs"], b["obs_gbs"]
        actual = "PREDICT_A_FASTER" if ga > gb else "PREDICT_B_FASTER" if gb > ga else "TIE"
        d.update(actual=actual, obs_gbs_a=ga, obs_gbs_b=gb, observed_ratio=ga / gb)
        if pred == "PREDICT_ABSTAIN":
            abstain += 1
            d["outcome"] = "ABSTAIN"
        else:
            called += 1
            correct += int(pred == actual)
            d["pass"] = pred == actual
            d["outcome"] = "HIT" if pred == actual else "MISS"
    acc = correct / called if called else None
    return {
        "G1_validity_and_pmu": {"status": "PASS", "n_cells": len(checks), "n_rejected": 0},
        "G2_directional_rank": {
            "status": "UNMEASURED" if acc is None else "PASS" if acc >= threshold else "FAIL",
            "n_non_abstain_scored": called,
            "n_correct": correct,
            "accuracy": round(acc, 4) if acc is not None else None,
            "threshold": threshold,
            "n_unmeasured": missing,
        },
        "G3_abstention_accounting": {"status": "PASS", "n_abstained": abstain},
        "G4_boundary_monotonicity": {"status": "FAIL" if violations else "PASS", "violations": violations},
        "contrast_details": details,
    }


def _derived(bundle_dir):
    probe = parse_probe_tsv((bundle_dir / "probe_idle.tsv").read_text())
    curve = []
    for path in bundle_dir.glob("probe_l3_k*.tsv"):
        p = parse_probe_tsv(path.read_text())["chase"]
        if 2048 in p:
            curve.append({"k": int(path.stem.removeprefix("probe_l3_k")),
                          "l3_2m_med_ns": p[2048]["med_ns"],
                          "dram_64m_med_ns": p.get(65536, {}).get("med_ns")})
    return {
        "ghz_1core": probe.get("ghz"),
        "coherence_ns_per_line": probe.get("coherence_ns"),
        "alloc_drop": probe["alloc_drop"],
        "l3_loaded_curve": sorted(curve, key=lambda x: x["k"]),
        "dram_64m_med_ns": probe["chase"].get(65536, {}).get("med_ns"),
        "l3_2m_med_ns": probe["chase"].get(2048, {}).get("med_ns"),
    }


def _exposure(perf, derived, frozen):
    for prefix in ("w5_cand_stream", "w3_m3a_stream"):
        a, b = (perf.get(f"{prefix}_t{t}_default") for t in (6, 7))
        latency = derived["dram_64m_med_ns"]
        if a and b and latency and latency > 0:
            misses = b["llc_miss"] - a["llc_miss"]
            cycles = b["cycles"] - a["cycles"]
            freq = frozen.get("hardware_priors", {}).get("ghz_all_core", 4.9)
            if misses > 0 and cycles > 0:
                return {"source_pair": f"{prefix}_t6_vs_t7", "delta_llc_miss": misses,
                        "delta_cycles": cycles, "exposed_fraction": cycles / (misses * latency * freq),
                        "diagnostic_only": True}
    return None


def _score(bundle_dir, frozen_path, gates_path):
    frozen = json.loads(frozen_path.read_text())
    gates_cfg = json.loads(gates_path.read_text()) if gates_path is not None else {}
    idx = index_cells(frozen)
    pairs = validate_contrasts(frozen, gates_cfg, idx)
    threshold = gates_cfg.get("thresholds", {}).get("rank_min_correct_fraction", 0.80)
    if not 0 < threshold <= 1:
        raise ValueError("invalid rank threshold")
    if not (bundle_dir / "probe_idle.tsv").exists():
        return {"status": "INVALID", "reason": "missing probe_idle.tsv"}
    derived = _derived(bundle_dir)
    meta_file = bundle_dir / "grid.json"
    meta = json.loads(meta_file.read_text()) if meta_file.exists() else {}
    strict = bool(meta) or frozen.get("schema") in (
        "upigz-i9-cal-frozen-predictions-v4-contrasts", "upigz-i9-cal-frozen-predictions-v5")
    if strict and (meta.get("forecast_sha256") != fingerprint(frozen)
                   or meta.get("kind") not in ("synthetic", "measured")):
        return {"status": "INVALID", "reason": "missing_or_wrong_grid_manifest"}
    perf = {p.stem.removeprefix("perf_"): parse_perf_stat_detailed(p.read_text())
            for p in bundle_dir.glob("perf_*.csv")}
    walls = {p.stem.removeprefix("wall_"): json.loads(p.read_text()) for p in bundle_dir.glob("wall_*.json")}
    expected = {}
    if strict:
        for run, cells in plan(frozen).items():
            for key, b in cells:
                expected[key + "_" + run.layout] = {
                    **run.identity(), "boundary": b, "cell": key,
                    "source": "fixture" if meta["kind"] == "synthetic" else "child_ns",
                    "raw_sha256": CORPORA[run.corpus]["raw_sha256"],
                }
        missing = set(expected) - (perf.keys() & walls.keys())
        extra = (perf.keys() | walls.keys()) - set(expected)
        if missing or extra:
            return {"status": "INVALID", "reason": "incomplete_or_unknown_grid",
                    "missing": sorted(missing), "extra": sorted(extra)}
        # A fresh call and its release-inclusive counterpart must come from one measurement.
        for run, cells in plan(frozen).items():
            names = [key + "_" + run.layout for key, _ in cells]
            for other in names[1:]:
                if perf[other] != perf[names[0]] or any(
                    walls[other].get(k) != walls[names[0]].get(k)
                    for k in ("call_wall_s", "drop_wall_s", "drop_inc_wall_s")
                ):
                    raise ValueError(f"unpaired fresh measurements {other}")
    checks = {layout: {} for layout in LAYOUTS}
    flags, summaries, rejected = {}, {}, {}
    for key, row in idx.items():
        d, j = (perf.get(key + "_" + layout) for layout in LAYOUTS)
        if d and j and not (validate_pmu_events(d) or validate_pmu_events(j)):
            ratio = j["cycles"]["value"] / d["cycles"]["value"]
            flags[key] = {"jcc32_over_default_cycles": round(ratio, 4), "sensitive": abs(ratio - 1) > 0.085}
        for layout in LAYOUTS:
            name = key + "_" + layout
            if name not in perf:
                continue
            det = perf[name]
            wall = walls.get(name, walls.get(key) if layout == "default" and not strict else None)
            check, errors = _check(row, det, wall, expected.get(name, {}), flags.get(key, {}))
            if errors:
                rejected[key if layout == "default" else name] = errors
                continue
            checks[layout][key] = check
            summaries[name] = {
                "llc_miss": det["LONGEST_LAT_CACHE.MISS"]["value"],
                "llc_ref": det["LONGEST_LAT_CACHE.REFERENCE"]["value"],
                "cycles": det["cycles"]["value"],
                "instructions": det["instructions"]["value"],
                "ipc": check["obs_ipc"],
                "branch_misses": det["branch-misses"]["value"],
            }
    if rejected:
        return {"status": "INVALID", "reason": "pmu_or_wall_validation_failed",
                "rejection_reasons": rejected, "n_rejected": len(rejected),
                "n_scored_before_reject": sum(map(len, checks.values()))}
    if not checks["default"]:
        return {"status": "INVALID", "reason": "zero_cells_scored",
                "frozen_targets_count": len(idx), "perf_files_seen": sorted(perf)}
    gates = {k: _evaluate_gates(c, pairs, threshold) for k, c in checks.items() if c}
    for g in gates.values():
        if g["G4_boundary_monotonicity"]["violations"]:
            return {"status": "INVALID", "reason": "nonmonotone_wall", "gates": g}
    return {
        "status": "SCORED",
        "kind": meta.get("kind", "legacy"),
        "frozen_schema": frozen.get("schema"),
        "cycles_ghz_fallback_used": False,
        "min_pmu_scheduled_pct": MIN_PMU_SCHEDULED_PCT,
        "derived_parameters": derived,
        "perf_summaries": summaries,
        "alignment_checks": flags,
        "band_checks": checks["default"],
        "jcc32_band_checks": checks["jcc32"],
        "gates": gates["default"],
        "jcc32_gates": gates.get("jcc32"),
        "dram_exposed_estimate": _exposure(summaries, derived, frozen),
        "frozen_targets_count": len(idx),
    }


def score_bundle(bundle_dir: Path, frozen_path: Path, gates_path: Path | None = None) -> dict:
    try:
        result = _score(bundle_dir, frozen_path, gates_path)
        json.dumps(result, allow_nan=False)
        return result
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, ArithmeticError) as exc:
        return {"status": "INVALID", "reason": "malformed_input", "detail": str(exc)}


def main() -> int:
    if not 2 <= len(sys.argv) <= 4:
        print("usage: score_i9_cal.py BUNDLE_DIR [FROZEN_JSON] [GATES_JSON]", file=sys.stderr)
        return 2
    bundle = Path(sys.argv[1])
    frozen = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).parent / "predictions_frozen.json"
    result = score_bundle(bundle, frozen, Path(sys.argv[3]) if len(sys.argv) > 3 else None)
    print(json.dumps(result, indent=2, allow_nan=False))
    return 0 if result["status"] == "SCORED" else 1


if __name__ == "__main__":
    raise SystemExit(main())

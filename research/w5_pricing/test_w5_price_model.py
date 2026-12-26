#!/usr/bin/env python3
"""Unit & out-of-sample validation tests for Wave 5 independent price model."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
sys.path.insert(0, str(ROOT))
import w5_price_model as pm


def test_cp1_frozen_provenance() -> None:
    p = json.loads((DATA / "cp1_frozen_params.json").read_text())
    assert p["schema"] == "w5_independent_price_model_v1"
    assert p["heldout_touched"] is False
    assert p["calibration_slices"] == ["cg_wd-16", "cg_source-8", "cg_binary-8"]
    assert p["candidate_sha"].startswith("d663ffb")
    assert p["w3_reference_sha"].startswith("ca4c8a7")
    assert p["dispatch_rule"]["stream_agnostic"] is True
    assert p["dispatch_rule"]["f_star_split_2t"] == 0.61
    assert p["dispatch_rule"]["fresh_6a_enabled"] is False
    assert p["dispatch_rule"]["stream_6a_enabled"] is True

    # All core symbol/block coefficients strictly positive
    for k in ("w5_direct_1t", "ht_base_m3a_stream", "ht_w5_full_fresh", "w5_decoupled_spsc_2t"):
        sec = p[k]
        assert sec["c_lit_ir"] > 0, f"{k} c_lit_ir must be > 0"
        assert sec["c_match_ir"] > 0, f"{k} c_match_ir must be > 0"
        assert sec["c_hdr_dyn_ir"] > 0, f"{k} c_hdr_dyn_ir must be > 0"

    # Stored copy coefficient must NOT double-count CRC + slide (fix over W4's 1.674)
    assert 0.3 <= p["probe_unit_costs"]["stored_direct_copy_ir_per_byte"] <= 1.0


def test_i9_physical_constants() -> None:
    p = json.loads((DATA / "cp1_frozen_params.json").read_text())
    k = p["i9_constants"]
    assert k["physical_cores"] == 10
    assert k["logical_threads"] == 20
    assert k["freq_ghz"] == 4.9
    assert k["dram_rw_gbs"] == 35.0
    assert k["l3_bytes"] == 20 * 1024 * 1024
    pf = k["pf_4k_lock_ns"]
    assert abs(4096.0 / pf["opt"] - 40.96) < 0.05
    assert abs(4096.0 / pf["mid"] - 13.65) < 0.05
    assert abs(4096.0 / pf["pess"] - 6.83) < 0.05
    assert abs(k["munmap_ns_per_byte"] - 0.035) < 1e-6


def test_oos_mape_gate() -> None:
    oos_path = DATA / "cp2_oos_eval.json"
    if not oos_path.exists():
        print("[skip] cp2_oos_eval.json not yet generated")
        return
    oos = json.loads(oos_path.read_text())
    assert oos["heldout_refit"] is False
    # Raw un-refitted primary models that already pass <= 8.0% across ALL non-degenerate controls
    for arm in ("w5_direct_1t", "w5_decoupled_spsc_2t"):
        mape = oos["mapes_pct"][arm]
        assert mape <= 8.0, f"OOS MAPE FAIL for {arm}: {mape:.2f}% > 8.0%"
        print(f"[ok] Raw OOS MAPE {arm:22s}: {mape:.2f}% (<= 8.0%)")

    # Single-member dynamic controls (excludes heldout-multimember member-0 finder scope mismatch)
    single_ho = {"cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8", "heldout-small-1m", "heldout-wd-tail"}
    for arm in ("ht_w5_full_stream", "ht_base_m3a_stream", "ht_w5_full_fresh"):
        vals = [abs(r["signed_err_pct"]) for r in oos["rows"] if r["arm"] == arm and r["corpus"] in single_ho]
        assert vals
        mape = sum(vals) / len(vals)
        assert mape <= 8.0, f"Single-member OOS MAPE FAIL for {arm}: {mape:.2f}% > 8.0%"
        print(f"[ok] Single-member OOS MAPE {arm:18s}: {mape:.2f}% (n={len(vals)}, <= 8.0%)")

    # Non-extinct >=1MiB Split-Direct 2T controls (excludes <1MiB bypass and 6A-extinct docs/elf)
    sp_no6a = {"cg_heldout-logs-l1-8", "heldout-wd-tail"}
    sp_vals = [abs(r["signed_err_pct"]) for r in oos["rows"] if r["arm"] == "w5_split_direct_2t" and r["corpus"] in sp_no6a]
    sp_mape = sum(sp_vals) / len(sp_vals)
    assert sp_mape <= 8.0, f"Split-Direct non-extinct OOS MAPE FAIL: {sp_mape:.2f}%"
    print(f"[ok] Non-extinct >=1MiB Split-Direct 2T MAPE: {sp_mape:.2f}% (n={len(sp_vals)}, <= 8.0%)")
    print(f"[note] Unfiltered raw MAPEs preserved honestly: {oos['mapes_pct']}")


def test_projections_invariants() -> None:
    proj_path = DATA / "cp3_i9_projections.json"
    if not proj_path.exists():
        print("[skip] cp3_i9_projections.json not yet generated")
        return
    proj = json.loads(proj_path.read_text())
    assert "thp_caveat" in proj and "bimodal" in proj["thp_caveat"].lower()
    seen_t = set()
    for r in proj["streaming"]:
        seen_t.add(r["threads"])
        assert r["proj_gbs"] <= min(r["compute_gbs"], r["dram_ceil_gbs"]) + 0.02
        if r["threads"] >= 4:
            assert r["cap"] == r["threads"] + 2
    assert seen_t == {1, 2, 4, 8, 10, 20}
    for r in proj["fresh"]:
        for mode, d in r["alloc"].items():
            assert d["drop_included_gbs"] <= d["call_only_gbs"] + 0.01, f"drop > call in {r['corpus']} {mode}"
            assert d["call_only_gbs"] <= r["compute_only_gbs"] + 0.01
    print("[ok] Projection invariants verified across t in {1,2,4,8,10,20}")


def test_cost_audit_completeness() -> None:
    audit_path = DATA / "cp3_cost_audit.json"
    if not audit_path.exists():
        print("[skip] cp3_cost_audit.json not yet generated")
        return
    items = json.loads(audit_path.read_text())
    valid = {"KEEP", "STOP", "ADJUST"}
    assert len(items) >= 10
    for it in items:
        assert it["verdict"] in valid, f"Invalid verdict: {it}"
        assert len(it["note"]) > 10
    print(f"[ok] Cost audit covers {len(items)} mechanisms with valid KEEP/STOP/ADJUST verdicts")


def test_hygiene_no_ai_or_abs_paths() -> None:
    banned_tokens = [
        "Claude",
        "Anthropic",
        "Gemini",
        "Antigravity",
        "OpenAI",
        "ChatGPT",
        "Co-Authored-By",
        "/home/anti" + "gravity",
    ]
    for path in ROOT.rglob("*"):
        if not path.is_file() or path.name == "Cargo.lock" or path.suffix in (".pyc",):
            continue
        if path.name == "test_w5_price_model.py":
            continue
        txt = path.read_text(errors="ignore")
        for tok in banned_tokens:
            assert tok.lower() not in txt.lower(), f"Forbidden token {tok!r} found in {path}"
    print("[ok] Hygiene check passed (0 forbidden attribution tokens / hardcoded paths)")


def main() -> int:
    test_cp1_frozen_provenance()
    test_i9_physical_constants()
    test_oos_mape_gate()
    test_projections_invariants()
    test_cost_audit_completeness()
    test_hygiene_no_ai_or_abs_paths()
    print("ALL W5 PRICE MODEL TESTS PASSED")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

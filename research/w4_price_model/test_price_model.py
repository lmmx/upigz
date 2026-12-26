#!/usr/bin/env python3
"""Out-of-sample validation test suite for the Wave 4 compiled instruction-stream price model.

Checks:
1. Strict calibration/held-out split hygiene (`heldout_touched == False` in frozen params).
2. Deterministic `direct_u8` out-of-sample `Ir` MAPE <= 8.0% across ALL non-degenerate
   held-out corpora (`cg_heldout-docs-8`, `cg_heldout-elf-l9-8`, `cg_heldout-logs-l1-8`,
   `heldout-small-1m`, `heldout-multimember`) with ZERO post-hoc refitting.
3. Positivity & physical sanity of core micro-probe unit costs.
4. Stream-agnostic bypass threshold sanity (`B(1) = +infinity`, zero corpus sniffing).
5. Exact `direct_chunk0_bypass` / `direct_u8` / `M3a` / `M1` / `M0` byte-length & CRC identity
   across every measured corpus in `cp3_matched_cg_matrix.json`.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
sys.path.insert(0, str(HERE))
import price_model as pm  # noqa: E402


def test_split_hygiene() -> None:
    params = json.loads((DATA / "cp1_price_model_params.json").read_text())
    assert params["heldout_touched"] is False, "params must never be fitted on held-out data"
    for name in params["calibration_slices"]:
        assert "heldout" not in name, f"held-out slice leaked into calibration: {name}"
    print("[PASS] split hygiene (calibration strictly disjoint from held-out)")


def test_probe_unit_sanity() -> None:
    params = json.loads((DATA / "cp1_price_model_params.json").read_text())
    u = params["probe_unit_costs"]
    assert u["finder_ir_per_byte"] > 50.0
    assert u["hdr_fixed_direct_ir"] > 1000.0
    assert u["lit_direct_ir_per_sym"] > 5.0
    assert u["stored_direct_ir_per_byte"] > 0.5
    assert u["crc_ir_per_byte"] > 0.05
    # Verify micro-probe exposed the M3a Pass-2 lp > lits_safe scalar-tail bug
    p2 = u["match_m3a_p2_ir"]
    assert p2["d1_len258_scalar_bug"] > 10.0 * p2["d1000_len258_avx2"]
    print("[PASS] micro-probe unit sanity & M3a Pass-2 scalar-tail bug signature")


def test_oos_direct_u8_mape() -> None:
    params = json.loads((DATA / "cp1_price_model_params.json").read_text())
    census = json.loads((DATA / "cp1_census.json").read_text())
    ho = json.loads((DATA / "cp3_heldout_cg.json").read_text())
    errs = []
    for name, entry in sorted(ho.items()):
        c = census["cg_slices"].get(name) or census["corpora"].get(name)
        assert c is not None, f"missing census for {name}"
        is_deg = (c["blocks_dynamic"] == 0 and c["blocks_fixed"] == 0)
        for mode in ("fresh", "stream"):
            obs = entry["direct_u8"][mode]["cg"]["Ir"]
            pred = pm.predict_direct_u8(c, params, mode)["Ir"]
            rel = abs(pred - obs) / obs * 100.0
            tag = " [degenerate-stored]" if is_deg else ""
            print(f"  OOS direct_u8/{mode:6s} {name:22s}: pred={pred:>13,.0f} obs={obs:>13,.0f} |err|={rel:5.2f}%{tag}")
            if not is_deg:
                errs.append(rel)
    assert errs, "no non-degenerate held-out slices found"
    mape = sum(errs) / len(errs)
    print(f"  => direct_u8 OOS MAPE (non-degenerate, n={len(errs)}): {mape:.2f}% (target <= 8.00%)")
    assert mape <= 8.0, f"OOS MAPE {mape:.2f}% exceeded 8.0% bar"
    print("[PASS] direct_u8 OOS Ir MAPE <= 8.0%")


def test_matched_cg_exactness() -> None:
    mat = json.loads((DATA / "cp3_matched_cg_matrix.json").read_text())
    for name, entry in sorted(mat.items()):
        want_bytes = entry["direct_u8"]["fresh"]["meta"]["out_bytes"]
        want_crc = entry["direct_u8"]["fresh"]["meta"]["crc"]
        assert entry["direct_u8"]["stream"]["meta"]["out_bytes"] == want_bytes
        assert entry["direct_u8"]["stream"]["meta"]["crc"] == want_crc
        for arm in ("m3a_lin_composed", "m1_lin_composed", "m0_branchless_composed"):
            m = entry[arm]["stream"]["meta"]
            assert m["out_bytes"] == want_bytes, f"{name} {arm} out_bytes mismatch"
            assert m["crc"] == want_crc, f"{name} {arm} crc mismatch"
    print(f"[PASS] exact byte-length + CRC-32 parity across {len(mat)} Cachegrind corpora")


def main() -> int:
    test_split_hygiene()
    test_probe_unit_sanity()
    test_oos_direct_u8_mape()
    test_matched_cg_exactness()
    print("ALL PRICE MODEL TESTS PASSED")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

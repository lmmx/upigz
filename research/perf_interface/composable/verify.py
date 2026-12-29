"""End-to-end replay verifier for the composable performance interface and Xeon VM controls.

Checks:
  1. Zero drift against base commit f39027c outside research/perf_interface/composable/
     (stable/, independent_i9/, v5/, evidence/, src/, bench/, .just/).
  2. Unchanged frozen CP71 protocol & #39 INVALID preservation via ../stable/verify.py
     (and ../stable/protocol.py under --tests).
  3. Cryptographic binding of CP74_COLLECTOR_SHA256 against git commit CP74_COLLECTOR_REVISION
     and manifest.json revision.
  4. Pinned SHA-256 receipts (receipts.json) for controls/design.json, controls/xeon-vm/*,
     and identifiability.svg.
  5. Complete live replay of controls/xeon_controls.py plan vs design.json.
  6. Exact live replay of controls/xeon_controls.py check controls/xeon-vm.
  7. Exact live replay of xeon_eval.py vs controls/xeon-vm/prospective.json.
  8. Full three-host synthesis invariants via interface.py (HOLD, #39 INVALID, empty
     calibration, 26,280 total records, 0 calibration-eligible, rank 18/18 on Xeon,
     0 true S1 closure failures, consistent 2/4/1/7 tier counts, M3 zero wrong calls
     both retrospectively and prospectively).
  9. Byte-exact replay of chart.py vs identifiability.svg.
 10. Under --tests: full unit, UBSan, and corruption test suites.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable import chart, interface, xeon_eval
    from composable.controls import xeon_controls as xc
    from composable.inventory import canon, require
else:
    from . import chart, interface, xeon_eval
    from .controls import xeon_controls as xc
    from .inventory import canon, require

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
STABLE = HERE.parent / "stable"
RECEIPTS_PATH = HERE / "receipts.json"
XEON_DIR = HERE / "controls" / "xeon-vm"
DESIGN_PATH = HERE / "controls" / "design.json"
SVG_PATH = HERE / "identifiability.svg"

BASE_CP71_REV = "f39027cbe5c703f0cdf65537c7082915602ef541"
FROZEN_TREE_PATHS = (
    "research/perf_interface/stable",
    "research/perf_interface/independent_i9",
    "research/perf_interface/v5",
    "research/perf_interface/evidence",
    "src",
    "bench",
    ".just",
)

RECEIPT_TARGETS = (
    "controls/design.json",
    "controls/xeon-vm/manifest.json",
    "controls/xeon-vm/raw.jsonl",
    "controls/xeon-vm/complete.json",
    "controls/xeon-vm/review.json",
    "controls/xeon-vm/prospective.json",
    "identifiability.svg",
)


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def compute_receipts() -> dict[str, str]:
    return {rel: sha256_file(HERE / rel) for rel in RECEIPT_TARGETS}


def _run_py(cwd: Path, args: list[str], label: str) -> None:
    proc = subprocess.run(
        [sys.executable, "-I", *args],
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if proc.returncode != 0:
        print(proc.stdout, end="")
        raise SystemExit(f"FAILED: {label} (exit {proc.returncode})")
    print(f"{label} OK")


def _verify_git_invariants() -> None:
    # 1. Zero drift in frozen protocol, evidence, decoder, and bench paths vs CP71 base f39027c
    diff_out = subprocess.check_output(
        ["git", "diff", BASE_CP71_REV, "--", *FROZEN_TREE_PATHS],
        cwd=REPO_ROOT,
    )
    require(len(diff_out) == 0, "unexpected diff against CP71 f39027c in frozen protocol/src/bench paths")

    # 2. Verify CP74_COLLECTOR_SHA256 matches the immutable git blob at CP74_COLLECTOR_REVISION
    blob = subprocess.check_output(
        [
            "git",
            "show",
            f"{xc.CP74_COLLECTOR_REVISION}:research/perf_interface/composable/controls/xeon_controls.py",
        ],
        cwd=REPO_ROOT,
    )
    blob_sha = hashlib.sha256(blob).hexdigest()
    require(
        blob_sha == xc.CP74_COLLECTOR_SHA256,
        f"CP74_COLLECTOR_SHA256 mismatch vs git commit {xc.CP74_COLLECTOR_REVISION}",
    )
    manifest = json.loads((XEON_DIR / "manifest.json").read_text(encoding="utf-8"))
    require(
        manifest["revision"] == xc.CP74_COLLECTOR_REVISION
        and manifest["sources"]["xeon_controls.py"] == blob_sha,
        "xeon-vm/manifest.json does not match sealed CP74 collector commit",
    )
    print("git frozen-tree diff & CP74 collector commit binding OK")


def verify(run_tests: bool = False) -> None:
    # 1. Git frozen-tree and CP74 collector binding invariants
    _verify_git_invariants()

    # 2. Verify frozen CP71 stable protocol & #39 INVALID untouched
    stable_args = ["verify.py", "--tests"] if run_tests else ["verify.py"]
    _run_py(STABLE, stable_args, "stable/verify.py" + (" --tests" if run_tests else ""))
    if run_tests:
        _run_py(STABLE, ["protocol.py"], "stable/protocol.py")

    # 3. Check pinned SHA-256 receipts (including identifiability.svg)
    stored_receipts = json.loads(RECEIPTS_PATH.read_text(encoding="utf-8"))
    live_receipts = compute_receipts()
    require(stored_receipts == live_receipts, "receipts.json SHA-256 mismatch")
    print(f"receipts.json ({len(live_receipts)} pinned files) OK")

    # 4. Verify pre-collection design.json completely matches live design_plan()
    stored_design = json.loads(DESIGN_PATH.read_text(encoding="utf-8"))
    live_design = xc.design_plan()
    require(
        stored_design["status"] == "HOLD"
        and stored_design["order_sha256"] == live_design["order_sha256"]
        and stored_design["blocks"] == live_design["blocks"]
        and stored_design["cases"] == live_design["cases"]
        and stored_design["children_per_block"] == live_design["children_per_block"]
        and stored_design["total_children"] == live_design["total_children"]
        and stored_design["by_study"] == live_design["by_study"]
        and stored_design["pre_collection_rank_audit"] == live_design["pre_collection_rank_audit"]
        and set(stored_design["sources"]) == set(live_design["sources"])
        and stored_design["sources"]["xeon_controls.py"] == xc.CP74_COLLECTOR_SHA256,
        "controls/design.json mismatch vs live design_plan()",
    )
    for k, digest in live_design["sources"].items():
        if k != "xeon_controls.py":
            require(stored_design["sources"][k] == digest, f"design.json source drift: {k}")
    print("controls/design.json (rank 18/18, full schema, order_sha256) OK")

    # 5. Exact Xeon control replay & review check
    _run_py(HERE / "controls", ["xeon_controls.py", "check", "xeon-vm"], "controls/xeon_controls.py check")

    # 6. Exact prospective evaluation replay
    stored_prosp = json.loads((XEON_DIR / "prospective.json").read_text(encoding="utf-8"))
    live_prosp = xeon_eval.evaluate_xeon(XEON_DIR)
    require(canon(stored_prosp) == canon(live_prosp), "prospective.json replay mismatch")
    require(live_prosp["xeon_s1_raw_4w_failures"] == 0, "expected 0 true S1 closure failures on Linux 6.18.65")
    print("xeon_eval.py prospective replay OK")

    # 7. Full three-host synthesis & governance invariants
    synth = interface.synthesize_three_host_evidence(XEON_DIR)
    require(
        synth["status"] == "HOLD"
        and synth["audit39_status"] == "INVALID"
        and synth["calibration"] == {},
        "governance HOLD / #39 INVALID / empty calibration violated",
    )
    inv_counts = synth["record_inventory"]
    require(
        inv_counts["recovered_epyc_and_i9_records"] == 19464
        and inv_counts["independent_xeon_vm_records"] == 6816
        and inv_counts["total_records"] == 26280
        and inv_counts["calibration_eligible_records"] == 0,
        "record count / calibration eligibility invariant violated",
    )
    require(
        synth["three_host_tier_counts"]
        == {
            "TIER_1_EXACT_INVARIANT": 2,
            "TIER_2_PORTABLE_SIGN": 4,
            "TIER_3_HOST_LOCAL_IDENTIFIABLE": 1,
            "TIER_4_NON_IDENTIFIABLE_WITHOUT_PHYSICAL": 7,
        },
        "three-host tier count consistency violated",
    )
    xeon_rk = synth["algebraic_rank_comparison"]["xeon_controls_arm_A"]
    require(xeon_rk["rank"] == 18 and xeon_rk["nullity"] == 0, "Xeon rank 18/18 violated")
    m3_retro = synth["retrospective_scorecard"]["M3_ComposableInterface"]
    m3_prosp = synth["prospective_xeon_scorecard"]["M3_ComposableInterface"]
    require(
        m3_retro["wrong"] == 0
        and m3_retro["called_resolved"] == 25
        and m3_prosp["wrong"] == 0
        and m3_prosp["called_on_unresolved_tie"] == 0
        and m3_prosp["called_resolved"] == 18,
        "M3 zero-wrong directional contract violated",
    )
    print("interface.py three-host synthesis (26,280 records, 0 calibration-eligible) OK")

    # 8. Byte-exact SVG replay
    live_svg = chart.render_svg(XEON_DIR)
    stored_svg = SVG_PATH.read_text(encoding="utf-8")
    require(stored_svg == live_svg, "identifiability.svg replay mismatch")
    print("chart.py identifiability.svg byte-exact replay OK")

    # 9. Optional test suites (including UBSan compilation of all 5 C probes & >100 corruptions)
    if run_tests:
        _run_py(HERE, ["test_inventory.py"], "test_inventory.py")
        _run_py(HERE, ["test_models.py"], "test_models.py")
        _run_py(HERE, ["test_interface.py"], "test_interface.py")
        _run_py(HERE / "controls", ["test_controls.py"], "controls/test_controls.py")

    print("Composable interface verified. #39 INVALID preserved. HOLD. No calibration.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tests", action="store_true", help="also run all unit, UBSan, and protocol tests")
    parser.add_argument("--write-receipts", action="store_true", help="write pinned receipts.json and exit")
    args = parser.parse_args()
    if args.write_receipts:
        RECEIPTS_PATH.write_text(json.dumps(compute_receipts(), indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print(f"wrote {RECEIPTS_PATH}")
        return
    verify(run_tests=args.tests)


if __name__ == "__main__":
    main()

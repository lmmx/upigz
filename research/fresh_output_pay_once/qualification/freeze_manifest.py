#!/usr/bin/env python3
"""Generate or verify `qualification_frozen.json` SHA-256 manifest for the
pre-registered `pay_once_fresh` minimal physical qualification package.

Usage:
  python3 -I freeze_manifest.py            # write qualification_frozen.json
  python3 -I freeze_manifest.py --verify   # verify all SHA-256 digests match
"""

import argparse
import hashlib
import json
import os
import sys

QUAL_DIR = os.path.dirname(os.path.abspath(__file__))
CRATE_DIR = os.path.dirname(QUAL_DIR)
MANIFEST_PATH = os.path.join(QUAL_DIR, "qualification_frozen.json")

FROZEN_FILES = [
    "src/pay_once.rs",
    "src/pay_once_kernels.rs",
    "src/lib.rs",
    "tests/parity_and_adversarial.rs",
    "FROZEN_FORECAST.md",
    "frozen_forecast.json",
    "qualification/pay_once_budget.py",
    "qualification/plan_frozen.json",
    "qualification/QUALIFICATION_PROTOCOL.md",
]

REFERENCE_PINS = {
    "cp3_frozen_forecast_commit": "7f1ede6",
    "cp6_resume_commit": "3eeefa0",
    "w3_receipt_commit": "269128ff8ae104b124a3a3f95a8ef0bd325a778e",
    "w3_receipt_tarball_sha256": "e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb",
    "w3_overnight_receipt_commit": "832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba",
    "w3_qualified_candidate_commit": "ce34024c93dd55e741837eebf7268f596785c3df",
    "w3_qualified_tree": "8214dcd680ab678a146ca40c05cb01e6cdfd2cc3",
    "w5_repaired_tree": "2489e911ca014cb21ed9cf23f42ccc74ce19f220",
    "w5_repair_commit": "230aa59",
    "w6_running_tag_commit": "15649f7fc58b0f9084284c0b9db5b4b7fe17ee64",
    "w6_running_tree": "e01e3cb34bc0a8c3971bcacab17685fa069718ba",
    "w6_algo_swarm_commit": "eb2292ec8e8be5d4e2a3edb05acf496627d6436f",
    "cfar_interface_commit": "6b02c4e",
    "cost_model_v3_journal_commit": "bb1093afc54d172e89a337c410ab315fffa6d15d",
    "cargo_tree": "1854a3f087a94d3d653b4b6e5c832e899b262079",
    "toolchain_tree": "2531363066597da03db142233145f41d1ce1d143",
}


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def build_manifest():
    plan = json.load(open(os.path.join(QUAL_DIR, "plan_frozen.json")))
    file_hashes = {}
    for rel in FROZEN_FILES:
        full = os.path.join(CRATE_DIR, rel)
        if not os.path.exists(full):
            sys.exit(f"missing required frozen file: {full}")
        file_hashes[rel] = sha256_file(full)
    return {
        "schema": "upigz-pay-once-qualification-freeze-v1",
        "status": "FROZEN_PRE_PHYSICAL_DATA_NOT_QUEUED_NOT_TAGGED_NOT_DISPATCHED",
        "references": REFERENCE_PINS,
        "files_sha256": file_hashes,
        "corpora": plan["corpora"],
        "plan_summary": {
            "total_cells": plan["total_cells"],
            "aa_intervals_total": plan["aa_intervals_total"],
            "total_rounds": plan["total_rounds"],
            "total_timed_processes": plan["total_timed_processes"],
            "est_hours": plan["est_hours"],
        },
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--verify", action="store_true")
    args = ap.parse_args()

    if args.verify:
        if not os.path.exists(MANIFEST_PATH):
            sys.exit(f"missing manifest: {MANIFEST_PATH}")
        saved = json.load(open(MANIFEST_PATH))
        bad = 0
        for rel, want in saved["files_sha256"].items():
            full = os.path.join(CRATE_DIR, rel)
            got = sha256_file(full) if os.path.exists(full) else "MISSING"
            if got != want:
                print(f"MISMATCH {rel}: got={got} want={want}")
                bad += 1
        if bad:
            sys.exit(f"FAILED: {bad} file digest mismatch(es)")
        print(f"ALL SHA-256 MATCH ({len(saved['files_sha256'])} frozen files)")
        return

    m = build_manifest()
    with open(MANIFEST_PATH, "w") as f:
        json.dump(m, f, indent=2)
        f.write("\n")
    print(f"Wrote {MANIFEST_PATH} ({len(m['files_sha256'])} files hashed)")


if __name__ == "__main__":
    main()

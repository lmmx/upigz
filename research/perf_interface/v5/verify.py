"""Replay the checked-in research artifacts in a new temporary directory without a benchmark run."""
from __future__ import annotations

import argparse
import os
import subprocess
import tempfile
from pathlib import Path

from .audit import audit
from .frozen import DEFAULT, digest, verify
from .inputs import EVIDENCE, ROOT, read
from .observe import need


def identical(expected, actual):
    """Check both the file list and all bytes, including seals and zero-length ledgers."""
    def inventory(p):
        return digest((x for x in p.rglob("*") if x.is_file()), p)
    a, b = map(inventory, (expected, actual))
    bad = sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))
    need(a and not bad, f"mismatch in {expected.name} {bad}")
    print(expected.name, len(a), "files identical", flush=True)


def grids():
    script = ROOT/"i9_calibration/run_i9_cal.sh"
    for extra, result in (([], ROOT/"evidence/i9_grid_dry_run.json"),
                          (["--v5", DEFAULT/"i9/cp11.json"], EVIDENCE/"scorer_dry_run.json")):
        got = subprocess.check_output(["bash", script, "--dry-run", *extra], cwd=ROOT)
        need(got == result.read_bytes(), f"scorer replay differs from {result.name}")
        print(result.name, "identical", flush=True)


def replay(tmp, reprice, scores):
    print("forecast seal", verify(), flush=True)
    if reprice:
        from .freeze import freeze
        freeze(tmp/"frozen")
        identical(DEFAULT, tmp/"frozen")
    audit(tmp/"audit")
    identical(EVIDENCE/"audit", tmp/"audit")
    grids()
    if scores:
        # Receipts live in the local Git object database. No lazy fetch.
        from xml.etree.ElementTree import parse

        from .baseline import compare as compare_cp11
        from .figures import render
        from .readback import compare as compare_ledgers, compare_qualification
        from .residuals import diagnose
        from .score import score

        score(tmp/"scores", selection="published")
        compare_ledgers(tmp/"scores")
        compare_qualification(tmp/"scores")
        compare_cp11(tmp/"scores", tmp/"cp11")
        diagnose(tmp/"scores", tmp/"residuals")
        render(tmp/"scores", tmp/"cp11", tmp/"figures")
        need(read(tmp/"residuals/transfer.json") == dict(status="UNMEASURED", n=0, requires="matched_w3")
             and not (tmp/"residuals/transfer.tsv").exists(), "unexpected transfer evidence")
        for name, count in (("walls", 42), ("vm", 157)):
            plot = parse(tmp/"figures"/(name+".svg"))
            need(len(plot.findall(".//{*}circle")) == count, "incomplete "+name+" figure")
        print("CP11 publications, residuals and published VM and W3 plot checks passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reprice", action="store_true", help="recompute all prices and predictions")
    parser.add_argument("--scores", action="store_true", help="rescore the VM trials and pinned historical archives")
    options = parser.parse_args()
    os.environ["GIT_NO_LAZY_FETCH"] = "1"
    with tempfile.TemporaryDirectory() as td:
        replay(Path(td), **vars(options))

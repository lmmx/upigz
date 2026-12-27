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
        from .chunk_effect import check as check_chunks
        from .clock_effect import check as check_effect
        from .cpu_clock import check as check_clocks
        from .figures import render
        from .portability import export as export_matched
        from .readback import compare as compare_ledgers, compare_qualification, scorecard
        from .residuals import diagnose
        from .scope_clock import check as check_scope
        from .score import score
        from .section_effect import check as check_sections
        from .wall_only import export as export_scaling

        check_clocks(EVIDENCE/"cpu_clock")
        check_scope(EVIDENCE/"scope_clock")
        check_effect(EVIDENCE/"clock_effect")
        check_chunks(EVIDENCE/"chunks")
        check_sections(EVIDENCE/"sections")
        score(tmp/"scores")
        compare_ledgers(tmp/"scores")
        compare_qualification(tmp/"scores")
        compare_cp11(tmp/"scores", tmp/"cp11")
        need(scorecard(tmp/"scores", tmp/"cp11") == read(EVIDENCE/"readback/scorecard.json"),
             "one or more scorecard results changed")
        diagnose(tmp/"scores", tmp/"residuals")
        render(tmp/"scores", tmp/"cp11", tmp/"figures")
        need(read(tmp/"residuals/transfer.json")["all"]["vm_error_pct"]["n"] == 160
             and (tmp/"residuals/transfer.tsv").is_file(), "incomplete transfer evidence")
        export_matched(tmp/"scores", tmp/"matched")
        identical(EVIDENCE/"readback/matched", tmp/"matched")
        export_scaling(tmp/"scaling")
        identical(EVIDENCE/"readback/scaling", tmp/"scaling")
        for name, count in (("walls", 42), ("vm", 157), ("matched_waves", 58)):
            plot = parse(tmp/"figures"/(name+".svg"))
            need(len(plot.findall(".//{*}circle")) == count, "incomplete "+name+" figure")
        print("CP11 publications, residuals, transfer and plot checks passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reprice", action="store_true", help="recompute all prices and predictions")
    parser.add_argument("--scores", action="store_true", help="rescore the VM trials and pinned historical archives")
    options = parser.parse_args()
    os.environ["GIT_NO_LAZY_FETCH"] = "1"
    with tempfile.TemporaryDirectory() as td:
        replay(Path(td), **vars(options))

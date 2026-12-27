#!/usr/bin/env python3
"""Unit and refusal tests for research/qualification/{analyze_qual.py,preflight.py,run_screen.sh}."""

from __future__ import annotations

import gzip
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import analyze_qual as aq  # noqa: E402
import preflight as pf  # noqa: E402


def make_rows(
    track,
    corpus,
    threads,
    cand_ms,
    ctrl_ms,
    aa_drift=1.0,
    rounds=12,
    metric="call_ms",
    alloc_mode=None,
    status=0,
    exact=True,
    madvise_rc=0,
):
    if alloc_mode is None:
        alloc_mode = "stream_bounded" if track == "stream" else "calloc_4k"
    rows = []
    for rnd in range(rounds):
        rows.append({
            "round": rnd, "track": track, "corpus": corpus, "threads": threads,
            "arm": "cand", "alloc_mode": alloc_mode, "metric": metric,
            "ms": cand_ms * (1.0 + 0.005 * ((rnd % 3) - 1)),
            "status": status, "exact": exact, "madvise_rc": madvise_rc,
        })
        rows.append({
            "round": rnd, "track": track, "corpus": corpus, "threads": threads,
            "arm": "ctrl", "alloc_mode": alloc_mode, "metric": metric,
            "ms": ctrl_ms, "status": status, "exact": exact, "madvise_rc": madvise_rc,
        })
        rows.append({
            "round": rnd, "track": track, "corpus": corpus, "threads": threads,
            "arm": "aa1", "alloc_mode": alloc_mode, "metric": metric,
            "ms": cand_ms, "status": status, "exact": exact, "madvise_rc": madvise_rc,
        })
        rows.append({
            "round": rnd, "track": track, "corpus": corpus, "threads": threads,
            "arm": "aa2", "alloc_mode": alloc_mode, "metric": metric,
            "ms": cand_ms * aa_drift, "status": status, "exact": exact, "madvise_rc": madvise_rc,
        })
    return rows


def make_fresh_rows(corpus, threads, cand_ms, ctrl_ms, aa_drift=1.0, rounds=12, alloc_mode="calloc_4k", madvise_rc=0):
    return (
        make_rows("fresh", corpus, threads, cand_ms, ctrl_ms, aa_drift=aa_drift, rounds=rounds,
                  metric="call_ms", alloc_mode=alloc_mode, madvise_rc=madvise_rc)
        + make_rows("fresh", corpus, threads, cand_ms + 1.0, ctrl_ms + 1.0, aa_drift=aa_drift, rounds=rounds,
                    metric="drop_inc_ms", alloc_mode=alloc_mode, madvise_rc=madvise_rc)
    )


def _make_fake_repo(root: Path, gated: bool = True) -> None:
    if gated:
        (root / "build.rs").write_text(
            'fn main() { #[cfg(feature = "isal")] { cc::Build::new().file("csrc/isal_shim.c"); } }\n'
        )
        (root / "Cargo.toml").write_text('[package]\nname = "upigz"\n[features]\nisal = []\n')
    else:
        (root / "build.rs").write_text('fn main() { cc::Build::new().file("csrc/isal_shim.c"); }\n')
        (root / "Cargo.toml").write_text('[package]\nname = "upigz"\n')


class TestQualificationHelpers(unittest.TestCase):
    # --- Existing 7 tests (preserved) ---
    def test_valid_pass_with_clean_aa(self):
        rows = (
            make_rows("stream", "wikidata", 10, 80.0, 100.0, aa_drift=1.01)
            + make_rows("stream", "source", 10, 10.3, 10.0, aa_drift=1.01)
        )
        rows = [r for r in rows if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertTrue(res["aa_gate_pass"])
        self.assertEqual(res["overall"], "VALID_PASS")
        self.assertEqual(res["comparisons"][0]["verdict"], "OK_LE_5PCT")
        self.assertEqual(res["comparisons"][1]["verdict"], "GAIN_BEYOND_NOISE")

    def test_aa_gate_failure_marks_invalid(self):
        rows = [r for r in make_rows("stream", "wikidata", 10, 80.0, 100.0, aa_drift=1.08) if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertFalse(res["aa_gate_pass"])
        self.assertEqual(res["overall"], "INVALID_AA_NOISE_GATE")

    def test_primary_loss_fails(self):
        rows = [r for r in make_fresh_rows("wikidata", 10, 110.0, 100.0, aa_drift=1.0) if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(res["overall"], "VALID_FAIL_PRIMARY_LOSS")

    def test_secondary_over_10pct_holds(self):
        rows = (
            make_fresh_rows("wikidata", 10, 80.0, 100.0, aa_drift=1.0)
            + make_fresh_rows("binary", 10, 115.0, 100.0, aa_drift=1.0)
        )
        rows = [r for r in rows if r["round"] > 0]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(res["overall"], "HOLD_SECONDARY_OVER_10PCT")

    def test_preflight_detects_unconditional_isal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _make_fake_repo(root, gated=False)
            res = pf.check_build_rs_isal_gate(root)
            self.assertEqual(res["status"], "FAIL_UNCONDITIONAL_ISAL")

    def test_preflight_accepts_gated_isal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _make_fake_repo(root, gated=True)
            res = pf.check_build_rs_isal_gate(root)
            self.assertEqual(res["status"], "OK")

    def test_preflight_pinned_corpora_digests_are_hex64(self):
        for key, spec in pf.PINNED_CORPORA.items():
            self.assertEqual(len(spec["sha256"]), 64, key)
            if "raw_sha256" in spec:
                self.assertEqual(len(spec["raw_sha256"]), 64, key)

    # --- New strict refusal tests ---
    def test_analyze_refuses_missing_cells_rounds_and_aa(self):
        rows = [r for r in make_rows("stream", "wd-64", 1, 80.0, 100.0, rounds=5) if r["round"] > 0]
        # Missing expected corpus
        r1 = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2", expected_corpora={"wd-64", "source"})
        self.assertEqual(r1["overall"], "INVALID_MISSING_CELLS")
        # Missing expected thread count
        r2 = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2", expected_threads={1, 4})
        self.assertEqual(r2["overall"], "INVALID_MISSING_CELLS")
        # Wrong round count (4 measured present, 5 expected)
        r3 = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2", expected_rounds=5)
        self.assertEqual(r3["overall"], "INVALID_MISSING_CELLS")
        # Missing A/A arm
        no_aa = [r for r in rows if r["arm"] != "aa2"]
        r4 = aq.evaluate(no_aa, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(r4["overall"], "INVALID_MISSING_CELLS")

    def test_analyze_refuses_mixed_tracks(self):
        rows = [
            r for r in (
                make_rows("stream", "wd-64", 1, 80.0, 100.0, rounds=4)
                + make_fresh_rows("wd-64", 1, 80.0, 100.0, rounds=4)
            )
            if r["round"] > 0
        ]
        res = aq.evaluate(rows, "cand", "ctrl", "aa1", "aa2")
        self.assertEqual(res["overall"], "INVALID_MIXED_TRACKS")

    def test_analyze_refuses_failed_status_non_exact_and_bad_madvise(self):
        base = [r for r in make_fresh_rows("wd-64", 1, 80.0, 100.0, rounds=4, alloc_mode="madv_hugepage") if r["round"] > 0]
        # status != 0
        bad_status = [dict(r) for r in base]
        bad_status[0]["status"] = 1
        self.assertEqual(
            aq.evaluate(bad_status, "cand", "ctrl", "aa1", "aa2")["overall"],
            "INVALID_FAILED_OR_NON_EXACT",
        )
        # exact == False
        bad_exact = [dict(r) for r in base]
        bad_exact[0]["exact"] = False
        self.assertEqual(
            aq.evaluate(bad_exact, "cand", "ctrl", "aa1", "aa2")["overall"],
            "INVALID_FAILED_OR_NON_EXACT",
        )
        # madvise_rc != 0 on madv_hugepage
        bad_madv = [dict(r) for r in base]
        bad_madv[0]["madvise_rc"] = -1
        self.assertEqual(
            aq.evaluate(bad_madv, "cand", "ctrl", "aa1", "aa2")["overall"],
            "INVALID_MADVISE_FAILURE",
        )
        # Invalid alloc_mode
        bad_am = [dict(r) for r in base]
        bad_am[0]["alloc_mode"] = "bogus_page_mode"
        self.assertEqual(
            aq.evaluate(bad_am, "cand", "ctrl", "aa1", "aa2")["overall"],
            "INVALID_ALLOC_MODE",
        )

    def test_preflight_strict_isal_refusal_sets_ok_false(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            corp = Path(td) / "corp"
            root.mkdir()
            corp.mkdir()
            _make_fake_repo(root, gated=False)
            out_json = Path(td) / "pre.json"
            rc = pf.main([
                "--corpora-dir", str(corp),
                "--repo-root", str(root),
                "--require-keys", "",
                "--skip-tools",
                "--json-out", str(out_json),
            ])
            self.assertEqual(rc, 1)
            rep = json.loads(out_json.read_text())
            self.assertFalse(rep["ok"])
            self.assertEqual(rep["build_rs_isal_gate"]["status"], "FAIL_UNCONDITIONAL_ISAL")

    def test_preflight_strict_alloc_modes_and_hugetlb_refusal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            corp = Path(td) / "corp"
            root.mkdir()
            corp.mkdir()
            _make_fake_repo(root, gated=True)
            zero_hp = {"thp_enabled": "[madvise]", "thp_defrag": "[madvise]",
                       "meminfo": {"HugePages_Free": "0", "Hugepagesize": "2048 kB"},
                       "perf_event_paranoid": "1"}
            with mock.patch.object(pf, "collect_mm_info", return_value=zero_hp):
                # Bogus alloc mode -> rc=1
                out1 = Path(td) / "p1.json"
                rc1 = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "", "--skip-tools",
                    "--alloc-modes", "bogus", "--json-out", str(out1),
                ])
                self.assertEqual(rc1, 1)
                self.assertFalse(json.loads(out1.read_text())["ok"])

                # map_hugetlb without --allow-skip-hugetlb when HugePages_Free==0 -> rc=1
                out2 = Path(td) / "p2.json"
                rc2 = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "", "--skip-tools",
                    "--alloc-modes", "calloc_4k,map_hugetlb", "--json-out", str(out2),
                ])
                self.assertEqual(rc2, 1)
                rep2 = json.loads(out2.read_text())
                self.assertFalse(rep2["ok"])
                self.assertEqual(rep2["alloc_modes"]["map_hugetlb"], "UNPROVISIONED_REFUSED")

                # map_hugetlb WITH --allow-skip-hugetlb -> rc=0 and explicitly SKIPPED_UNPROVISIONED
                out3 = Path(td) / "p3.json"
                rc3 = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "", "--skip-tools",
                    "--alloc-modes", "calloc_4k,map_hugetlb",
                    "--allow-skip-hugetlb", "--json-out", str(out3),
                ])
                self.assertEqual(rc3, 0)
                rep3 = json.loads(out3.read_text())
                self.assertTrue(rep3["ok"])
                self.assertEqual(rep3["alloc_modes"]["map_hugetlb"], "SKIPPED_UNPROVISIONED")

    def test_preflight_pin_generated_digest_and_tamper_refusal(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            corp = Path(td) / "corp"
            root.mkdir()
            corp.mkdir()
            _make_fake_repo(root, gated=True)

            raw_bytes = b"simulated pinned wikidata payload\n" * 64
            raw_sha = hashlib.sha256(raw_bytes).hexdigest()
            (corp / "wd-race.json").write_bytes(raw_bytes)
            gz_bytes = gzip.compress(raw_bytes, compresslevel=6, mtime=0)
            gz_sha = hashlib.sha256(gz_bytes).hexdigest()
            (corp / "wd-race.json.gz").write_bytes(gz_bytes)

            patched_corpora = dict(pf.PINNED_CORPORA)
            patched_corpora["wikidata-raw"] = {
                **pf.PINNED_CORPORA["wikidata-raw"],
                "bytes": len(raw_bytes),
                "sha256": raw_sha,
                "raw_bytes": len(raw_bytes),
                "raw_sha256": raw_sha,
            }
            manifest_path = Path(td) / "corpus_manifest.json"
            with mock.patch.dict(pf.PINNED_CORPORA, patched_corpora):
                rc = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "wikidata-raw", "--skip-tools",
                    "--corpus-chunks", "wd-race:1024",
                    "--pin-generated-out", str(manifest_path),
                ])
                self.assertEqual(rc, 0)
                man = json.loads(manifest_path.read_text())
                self.assertEqual(man["corpora"][0]["gz_sha256"], gz_sha)
                self.assertEqual(man["corpora"][0]["raw_sha256"], raw_sha)
                self.assertTrue(man["corpora"][0]["generated"])

                # Verify passes before tampering
                rc_ok = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "wikidata-raw", "--skip-tools",
                    "--verify-manifest", str(manifest_path),
                ])
                self.assertEqual(rc_ok, 0)

                # Tamper generated .gz -> verify-manifest MUST fail!
                tampered = bytearray(gz_bytes)
                tampered[-1] ^= 0xFF
                (corp / "wd-race.json.gz").write_bytes(bytes(tampered))
                rc_bad = pf.main([
                    "--corpora-dir", str(corp), "--repo-root", str(root),
                    "--require-keys", "wikidata-raw", "--skip-tools",
                    "--verify-manifest", str(manifest_path),
                ])
                self.assertEqual(rc_bad, 1)

    def test_run_screen_refuses_failing_bin_and_timeout_budget(self):
        with tempfile.TemporaryDirectory() as td:
            # 1. Failing BIN inside run_screen.sh must exit non-zero and NOT write SHA256SUMS.
            fake_bin = Path(td) / "fail_bin.sh"
            fake_bin.write_text("#!/usr/bin/env bash\nexit 17\n")
            fake_bin.chmod(0o755)
            out_dir = Path(td) / "out_fail"
            env = os.environ.copy()
            env.update({
                "OUT_DIR": str(out_dir),
                "CORPORA_DIR": "/home/antigravity/upigz-corpora",
                "BIN": str(fake_bin),
                "CORPUS_CHUNKS": "source:64",
                "ALLOC_MODES": "calloc_4k",
                "ROUNDS": "3",
                "THREADS": "1",
                "USE_PERF": "0",
                "SKIP_TOOLS": "1",
                "MAX_SECONDS": "60",
            })
            if Path("/home/antigravity/upigz-corpora/source.tar.gz").exists():
                p = subprocess.run(
                    ["bash", str(HERE / "run_screen.sh")],
                    env=env, capture_output=True, text=True,
                )
                self.assertNotEqual(p.returncode, 0)
                self.assertFalse((out_dir / "SHA256SUMS").exists())

            # 2. Combined MAX_SECONDS deadline refusal (MAX_SECONDS=1 with sleeping BIN).
            sleep_bin = Path(td) / "sleep_bin.sh"
            sleep_bin.write_text("#!/usr/bin/env bash\nsleep 5\n")
            sleep_bin.chmod(0o755)
            out_to = Path(td) / "out_timeout"
            env["OUT_DIR"] = str(out_to)
            env["BIN"] = str(sleep_bin)
            env["MAX_SECONDS"] = "1"
            if Path("/home/antigravity/upigz-corpora/source.tar.gz").exists():
                p2 = subprocess.run(
                    ["bash", str(HERE / "run_screen.sh")],
                    env=env, capture_output=True, text=True,
                )
                self.assertNotEqual(p2.returncode, 0)
                self.assertFalse((out_to / "SHA256SUMS").exists())

            # 3. Reusing an existing OUT_DIR must fail immediately.
            existing = Path(td) / "existing"
            existing.mkdir()
            env["OUT_DIR"] = str(existing)
            env["MAX_SECONDS"] = "60"
            p3 = subprocess.run(
                ["bash", str(HERE / "run_screen.sh")],
                env=env, capture_output=True, text=True,
            )
            self.assertNotEqual(p3.returncode, 0)

    def test_preflight_tampered_gz_fails(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            corp = Path(td) / "corp"
            root.mkdir()
            corp.mkdir()
            _make_fake_repo(root, gated=True)
            # Right size, wrong bytes for source.tar.gz
            spec = pf.PINNED_CORPORA["source-gz"]
            (corp / spec["filename"]).write_bytes(b"\x00" * spec["bytes"])
            out_json = Path(td) / "tamper.json"
            rc = pf.main([
                "--corpora-dir", str(corp), "--repo-root", str(root),
                "--require-keys", "source-gz", "--skip-tools",
                "--json-out", str(out_json),
            ])
            self.assertEqual(rc, 1)
            rep = json.loads(out_json.read_text())
            self.assertFalse(rep["ok"])
            self.assertEqual(rep["corpora"]["source-gz"]["status"], "SHA256_MISMATCH")


if __name__ == "__main__":
    unittest.main(verbosity=2)

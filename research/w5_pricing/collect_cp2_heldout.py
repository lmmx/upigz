#!/usr/bin/env python3
"""CP2 Held-Out Out-of-Sample Cachegrind Collector (run ONLY AFTER CP1 is frozen & pushed!).

Asserts `cp1_frozen_params.json` exists with `heldout_touched == False` before running.
Collects real deterministic Comet Lake i9-10900K Cachegrind counters on ALL held-out controls:
  - cg_heldout-docs-8
  - cg_heldout-elf-l9-8
  - cg_heldout-logs-l1-8
  - heldout-small-1m
  - heldout-multimember
  - heldout-stored
  - wd-64 (calibration full-size cross-check)
  - heldout-wd-tail (full-size held-out cross-check)
"""
from __future__ import annotations

import concurrent.futures
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "/tmp/w5-corpus"))
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "/tmp/w5-targets/independent-pricing"))
CAND_BIN = TARGET / "release" / "upigz_w5_candidate"
PRICE_BIN = TARGET / "release" / "upigz_w5_pricing"

CG_FLAGS = [
    "valgrind",
    "--tool=cachegrind",
    "--cache-sim=yes",
    "--I1=32768,8,64",
    "--D1=32768,8,64",
    "--LL=20971520,20,64",
    "--branch-sim=yes",
]

# Full held-out validation matrix + chunk sizes matching w5_candidate/main.rs
HELDOUT_ITEMS = [
    ("cg_heldout-docs-8", "cg_slices", 1024 * 1024, True),
    ("cg_heldout-elf-l9-8", "cg_slices", 1024 * 1024, True),
    ("cg_heldout-logs-l1-8", "cg_slices", 1024 * 1024, True),
    ("heldout-small-1m", "corpora", 256 * 1024, True),
    ("heldout-multimember", "corpora", 64 * 1024, True),
    ("heldout-stored", "corpora", 1024 * 1024, True),
    ("wd-64", "corpora", 1024 * 1024, False),
    ("heldout-wd-tail", "corpora", 1024 * 1024, False),
]


def parse_cg_summary(cg_file: Path) -> dict[str, int]:
    events: list[str] = []
    summary: list[int] = []
    for line in cg_file.read_text().splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:"):
            summary = [int(x) for x in line.split()[1:]]
    if not events or len(events) != len(summary):
        raise RuntimeError(f"Failed to parse CG summary in {cg_file}")
    return dict(zip(events, summary))


def run_cg(cmd: list[str]) -> dict[str, int]:
    with tempfile.NamedTemporaryFile(prefix="w5_cg_ho_", suffix=".out", delete=False) as tf:
        out_path = Path(tf.name)
    try:
        full_cmd = CG_FLAGS + [f"--cachegrind-out-file={out_path}"] + cmd
        proc = subprocess.run(full_cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            raise RuntimeError(f"CG failed rc={proc.returncode} cmd={cmd}\nstderr={proc.stderr}")
        return parse_cg_summary(out_path)
    finally:
        out_path.unlink(missing_ok=True)


def sub_cg(a: dict[str, int], b: dict[str, int]) -> dict[str, int]:
    return {k: a.get(k, 0) - b.get(k, 0) for k in a}


def main() -> int:
    frozen_path = DATA / "cp1_frozen_params.json"
    assert frozen_path.exists(), "REFUSING to collect held-out before cp1_frozen_params.json exists!"
    frozen = json.loads(frozen_path.read_text())
    assert frozen.get("heldout_touched") is False, "Expected CP1 frozen params with heldout_touched=false"

    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())
    jobs = []
    finder_jobs = []
    stats_out: dict = {}

    for cname, section, csz, full_matrix in HELDOUT_ITEMS:
        path = CORPORA / manifest[section][cname]["file"]
        assert path.exists(), f"Missing {path}"
        # Stats (fast, non-CG)
        stats_out[cname] = {}
        for arm, t in [("ht_w5_stream", 1), ("split_2t_6a", 2), ("spsc_2t_16k", 2)]:
            proc = subprocess.run(
                [str(PRICE_BIN), "stats", arm, str(path), str(csz), str(t)],
                capture_output=True,
                text=True,
                check=True,
            )
            stats_out[cname][arm] = json.loads(proc.stdout.strip())
        print(f"[ho_stats] {cname:22s} ht_tok_B/B={stats_out[cname]['ht_w5_stream']['tok_b_per_b']:.4f}")

        # Single-pool clean CG (for exact OOS pricing validation — zero CandidatePools bloat)
        jobs.append((cname, "none", "none", [str(PRICE_BIN), "ablate", "none", "none", str(path), str(csz), "1"]))
        if full_matrix:
            for mode, var, t in [
                ("fresh", "w5_direct_1t", 1),
                ("stream", "w5_direct_1t", 1),
                ("stream", "w5_split_direct_2t", 2),
                ("stream", "w5_decoupled_spsc_2t", 2),
                ("stream", "ht_base_m3a", 1),
                ("stream", "ht_w5_full", 1),
                ("fresh", "ht_w5_full", 1),
                ("fresh", "ht_w5_full_6a", 1),
            ]:
                jobs.append((cname, mode, f"{var}_t{t}", [str(PRICE_BIN), "ablate", mode, var, str(path), str(csz), str(t)]))
            # Finder audit on all held-out controls (strictly separating normal dynamic vs stored/multimember!)
            for fk in ("none", "w3", "repaired"):
                finder_jobs.append((cname, fk, [str(PRICE_BIN), "finder-file", fk, str(path), str(csz), "1"]))
        else:
            # Full-size cross-check (wd-64, heldout-wd-tail): core Wave 5 arms
            for mode, var, t in [
                ("stream", "w5_direct_1t", 1),
                ("stream", "w5_split_direct_2t", 2),
                ("stream", "ht_w5_full", 1),
            ]:
                jobs.append((cname, mode, f"{var}_t{t}", [str(PRICE_BIN), "ablate", mode, var, str(path), str(csz), str(t)]))

    raw_map: dict = {c: {"none": None, "stream": {}, "fresh": {}} for c, _, _, _ in HELDOUT_ITEMS}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        futs = [(c, m, k, ex.submit(run_cg, cmd)) for c, m, k, cmd in jobs]
        for c, m, k, fut in futs:
            cg = fut.result()
            if m == "none":
                raw_map[c]["none"] = cg
            else:
                raw_map[c][m][k] = cg
            print(f"[ho_cg] {c:22s} {m:6s} {k:24s} Ir={cg['Ir']:>13,} DLmw={cg['DLmw']:>9,} Bcm={cg['Bcm']:>9,}")

    ho_cg: dict = {}
    for c, _, csz, _ in HELDOUT_ITEMS:
        base = raw_map[c]["none"]
        ho_cg[c] = {
            "chunk_bytes": csz,
            "none": base,
            "stream": {k: sub_cg(v, base) for k, v in raw_map[c]["stream"].items()},
            "fresh": {k: sub_cg(v, base) for k, v in raw_map[c]["fresh"].items()},
        }

    # Finder audit CG
    f_raw: dict = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        ffuts = [(c, fk, ex.submit(run_cg, cmd)) for c, fk, cmd in finder_jobs]
        for c, fk, fut in ffuts:
            f_raw.setdefault(c, {})[fk] = fut.result()
            print(f"[ho_finder] {c:22s} {fk:10s} Ir={f_raw[c][fk]['Ir']:>13,} Bcm={f_raw[c][fk]['Bcm']:>9,}")
    ho_finder = {
        c: {fk: sub_cg(v, d["none"]) for fk, v in d.items() if fk != "none"}
        for c, d in f_raw.items()
    }

    # Also collect joined upigz_w5_candidate binary CG on the 3 core held-out cg_* slices (t=1 & t=4)
    cand_jobs = []
    for cname in ("cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8"):
        path = CORPORA / manifest["cg_slices"][cname]["file"]
        csz = 1024 * 1024
        cand_jobs.append((cname, "none", "none", [str(CAND_BIN), "cg", "none", "w5_direct_1t", str(path), str(csz), "1"]))
        for arm, t in [
            ("w5_direct_1t", 1),
            ("w5_split_direct_2t", 2),
            ("w5_highthread", 1),
            ("w5_highthread", 4),
            ("w3_m3a_lin_composed", 1),
            ("w3_m3a_matched", 1),
            ("w3_m1_lin_composed", 1),
            ("w3_m0_branchless_composed", 1),
        ]:
            cand_jobs.append((cname, "stream", f"{arm}_t{t}", [str(CAND_BIN), "cg", "stream", arm, str(path), str(csz), str(t)]))

    c_raw: dict = {c: {"none": None, "stream": {}} for c in ("cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8")}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        cfuts = [(c, m, k, ex.submit(run_cg, cmd)) for c, m, k, cmd in cand_jobs]
        for c, m, k, fut in cfuts:
            cg = fut.result()
            if m == "none":
                c_raw[c]["none"] = cg
            else:
                c_raw[c]["stream"][k] = cg
            print(f"[ho_cand] {c:22s} {m:6s} {k:28s} Ir={cg['Ir']:>13,}")

    cand_ho = {
        c: {"none": d["none"], "stream": {k: sub_cg(v, d["none"]) for k, v in d["stream"].items()}}
        for c, d in c_raw.items()
    }

    (DATA / "cp2_heldout_stats.json").write_text(json.dumps(stats_out, indent=2) + "\n")
    (DATA / "cp2_heldout_cg.json").write_text(json.dumps(ho_cg, indent=2) + "\n")
    (DATA / "cp2_heldout_finder_cg.json").write_text(json.dumps(ho_finder, indent=2) + "\n")
    (DATA / "cp2_heldout_candidate_cg.json").write_text(json.dumps(cand_ho, indent=2) + "\n")
    print("[cp2] Held-out collection DONE.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

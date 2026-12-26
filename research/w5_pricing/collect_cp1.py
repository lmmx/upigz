#!/usr/bin/env python3
"""CP1 Calibration-Only Cachegrind Collector for Wave 5 Independent Pricing.

Strictly enforces calibration-only split (NEVER touches any held-out corpus or slice).
Uses exact Comet Lake i9-10900K Cachegrind geometry:
  I1=32768,8,64  D1=32768,8,64  LL=20971520,16,64  --branch-sim=yes
"""
from __future__ import annotations

import concurrent.futures
import json
import os
import re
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

# STRICT calibration slices ONLY
CAL_SLICES = ["cg_wd-16", "cg_source-8", "cg_binary-8"]
CHUNK_BYTES = 1024 * 1024


def parse_cg_summary(cg_file: Path) -> dict[str, int]:
    """Parse Valgrind Cachegrind summary line strictly from cachegrind.out."""
    events: list[str] = []
    summary: list[int] = []
    for line in cg_file.read_text().splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:"):
            summary = [int(x) for x in line.split()[1:]]
    if not events or len(events) != len(summary):
        raise RuntimeError(f"Failed to parse CG summary in {cg_file}: {events} vs {summary}")
    return dict(zip(events, summary))


def run_cg(cmd: list[str]) -> dict[str, int]:
    with tempfile.NamedTemporaryFile(prefix="w5_cg_", suffix=".out", delete=False) as tf:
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


def check_calibration_only(manifest: dict) -> dict[str, Path]:
    paths: dict[str, Path] = {}
    for name in CAL_SLICES:
        meta = manifest["cg_slices"][name]
        assert meta["split"] == "calibration", f"REFUSING non-calibration slice: {name}"
        paths[name] = CORPORA / meta["file"]
        assert paths[name].exists(), f"Missing calibration corpus: {paths[name]}"
    return paths


def collect_probes() -> dict:
    probe_specs = [
        ("none", ["none", "1"]),
        ("ctor_candidate_pools", ["ctor_candidate_pools", "1"]),
        ("ctor_lut16_nib", ["ctor_lut16_nib", "1"]),
        ("ctor_w3_lut16_nib", ["ctor_w3_lut16_nib", "1"]),
        ("ctor_split_scratch", ["ctor_split_scratch", "1"]),
        ("ctor_ht_scratch", ["ctor_ht_scratch", "1"]),
        ("ctor_decoupled_16k", ["ctor_decoupled_16k", "1"]),
        ("ctor_direct_dec", ["ctor_direct_dec", "1"]),
        ("build_opt_w3_overflow_1000", ["build_opt_w3_overflow", "1000"]),
        ("build_opt_inline_overflow_1000", ["build_opt_inline_overflow", "1000"]),
        ("build_opt_w3_nooverflow_1000", ["build_opt_w3_nooverflow", "1000"]),
        ("build_opt_inline_nooverflow_1000", ["build_opt_inline_nooverflow", "1000"]),
        ("replay_pad_off_d1_len258", ["replay_pad_off_d1_len258", "20000"]),
        ("replay_pad_on_d1_len258", ["replay_pad_on_d1_len258", "20000"]),
        ("replay_pad_off_d1000_len258", ["replay_pad_off_d1000_len258", "20000"]),
        ("replay_pad_on_d1000_len258", ["replay_pad_on_d1000_len258", "20000"]),
        ("replay_pad_off_d4_len64", ["replay_pad_off_d4_len64", "40000"]),
        ("replay_pad_on_d4_len64", ["replay_pad_on_d4_len64", "40000"]),
        ("setup_incomp_1m", ["setup_incomp_1m", "1"]),
        ("finder_w3_1m_incomp", ["finder_w3_1m_incomp", "1"]),
        ("finder_repaired_1m_incomp", ["finder_repaired_1m_incomp", "1"]),
        ("finder_repaired_1m_incomp_b16k", ["finder_repaired_1m_incomp_b16k", "1"]),
        ("setup_stored_1m", ["setup_stored_1m", "1"]),
        ("finder_w3_1m_stored", ["finder_w3_1m_stored", "1"]),
        ("finder_repaired_1m_stored", ["finder_repaired_1m_stored", "1"]),
        ("crc_1m_10", ["crc_1m", "10"]),
        ("bounds_check_hdr_10000", ["bounds_check_hdr", "10000"]),
    ]
    raw_res: dict[str, dict[str, int]] = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        futs = {
            name: ex.submit(run_cg, [str(PRICE_BIN), "probe"] + args)
            for name, args in probe_specs
        }
        for name, fut in futs.items():
            raw_res[name] = fut.result()
            print(f"[probe] {name:34s} Ir={raw_res[name]['Ir']:>13,}")

    base = raw_res["none"]
    incomp_base = raw_res["setup_incomp_1m"]
    stored_base = raw_res["setup_stored_1m"]
    deltas: dict[str, dict[str, int]] = {}
    for name, cg in raw_res.items():
        if name.startswith("finder_") and "incomp" in name:
            deltas[name] = sub_cg(cg, incomp_base)
        elif name.startswith("finder_") and "stored" in name:
            deltas[name] = sub_cg(cg, stored_base)
        else:
            deltas[name] = sub_cg(cg, base)
    return {"raw": raw_res, "delta": deltas}


def collect_cal_stats(paths: dict[str, Path]) -> dict:
    arms = [
        ("ht_w5_stream", 1),
        ("ht_base_m3a_stream", 1),
        ("ht_6a_only_stream", 1),
        ("ht_w5_fresh", 1),
        ("ht_w5_fresh_6a", 1),
        ("split_2t_6a", 2),
        ("split_2t_no6a", 2),
        ("spsc_2t_16k", 2),
    ]
    out: dict[str, dict] = {}
    for cname, path in paths.items():
        out[cname] = {}
        for arm, t in arms:
            proc = subprocess.run(
                [str(PRICE_BIN), "stats", arm, str(path), str(CHUNK_BYTES), str(t)],
                capture_output=True,
                text=True,
                check=True,
            )
            out[cname][arm] = json.loads(proc.stdout.strip())
            s = out[cname][arm]
            print(f"[stats] {cname:12s} {arm:20s} tok_B/B={s['tok_b_per_b']:.4f} out={s['out_bytes']}")
    return out


def collect_cal_candidate_cg(paths: dict[str, Path]) -> dict:
    """Measure the ACTUAL joined upigz_w5_candidate binary on calibration slices ONLY."""
    jobs = []
    for cname, path in paths.items():
        jobs.append((cname, "none", "none", 1, [str(CAND_BIN), "cg", "none", "w5_direct_1t", str(path), str(CHUNK_BYTES), "1"]))
        # Fresh & stream core arms
        for arm, t in [
            ("w5_direct_1t", 1),
            ("w5_split_direct_2t", 2),
            ("w5_decoupled_spsc_2t", 2),
            ("w5_highthread", 1),
            ("w5_highthread", 4),
            ("w3_m3a_lin_composed", 1),
            ("w3_m3a_matched", 1),
            ("w3_m1_lin_composed", 1),
            ("w3_m0_branchless_composed", 1),
            ("w3_m0_master", 1),
        ]:
            key = f"{arm}_t{t}"
            jobs.append((cname, "stream", key, t, [str(CAND_BIN), "cg", "stream", arm, str(path), str(CHUNK_BYTES), str(t)]))
        for arm, t in [
            ("w5_direct_1t", 1),
            ("w5_split_direct_2t", 2),
            ("w5_decoupled_spsc_2t", 2),
            ("w5_highthread", 1),
            ("w3_m3a_lin_composed", 1),
        ]:
            key = f"{arm}_t{t}"
            jobs.append((cname, "fresh", key, t, [str(CAND_BIN), "cg", "fresh", arm, str(path), str(CHUNK_BYTES), str(t)]))

    raw_map: dict = {c: {"none": None, "stream": {}, "fresh": {}} for c in CAL_SLICES}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        fut_list = [(c, m, k, t, ex.submit(run_cg, cmd)) for c, m, k, t, cmd in jobs]
        for c, m, k, t, fut in fut_list:
            cg = fut.result()
            if m == "none":
                raw_map[c]["none"] = cg
            else:
                raw_map[c][m][k] = cg
            print(f"[cand_cg] {c:12s} {m:6s} {k:28s} Ir={cg['Ir']:>13,} DLmw={cg['DLmw']:>9,}")

    # Compute delta over `none`
    out: dict = {}
    for c in CAL_SLICES:
        base = raw_map[c]["none"]
        out[c] = {
            "none": base,
            "stream": {k: sub_cg(v, base) for k, v in raw_map[c]["stream"].items()},
            "fresh": {k: sub_cg(v, base) for k, v in raw_map[c]["fresh"].items()},
        }
    return out


def collect_cal_ablate_cg(paths: dict[str, Path]) -> dict:
    """Single-pool clean ablations (no CandidatePools::default() bloat!) on calibration slices."""
    jobs = []
    for cname, path in paths.items():
        jobs.append((cname, "none", "none", [str(PRICE_BIN), "ablate", "none", "none", str(path), str(CHUNK_BYTES), "1"]))
        jobs.append((cname, "none_pools", "none_pools", [str(PRICE_BIN), "ablate", "none_pools", "none", str(path), str(CHUNK_BYTES), "1"]))
        # Stream single-pool ablations
        for var, t in [
            ("w5_direct_1t", 1),
            ("w5_direct_1t_l4_128k", 1),
            ("w5_split_direct_2t", 2),
            ("w5_split_direct_2t_no6a", 2),
            ("w5_split_direct_2t_f57", 2),
            ("w5_decoupled_spsc_2t", 2),
            ("ht_base_m3a", 1),
            ("ht_plus_l2", 1),
            ("ht_plus_l2_pad", 1),
            ("ht_plus_l2_pad_6a", 1),
            ("ht_w5_full", 1),
            ("ht_w5_full_l983", 1),
        ]:
            key = f"{var}_t{t}"
            jobs.append((cname, "stream", key, [str(PRICE_BIN), "ablate", "stream", var, str(path), str(CHUNK_BYTES), str(t)]))
        # Fresh single-pool ablations
        for var, t in [
            ("w5_direct_1t", 1),
            ("ht_base_m3a", 1),
            ("ht_plus_l2", 1),
            ("ht_w5_full", 1),
            ("ht_w5_full_6a", 1),
        ]:
            key = f"{var}_t{t}"
            jobs.append((cname, "fresh", key, [str(PRICE_BIN), "ablate", "fresh", var, str(path), str(CHUNK_BYTES), str(t)]))
        # Finder-only on calibration slices (t=1)
        for fk in ("none", "w3", "repaired", "repaired_b16k"):
            jobs.append((cname, "finder", fk, [str(PRICE_BIN), "finder-file", fk, str(path), str(CHUNK_BYTES), "1"]))

    raw_map: dict = {c: {"none": None, "none_pools": None, "stream": {}, "fresh": {}, "finder": {}} for c in CAL_SLICES}
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        fut_list = [(c, m, k, ex.submit(run_cg, cmd)) for c, m, k, cmd in jobs]
        for c, m, k, fut in fut_list:
            cg = fut.result()
            if m in ("none", "none_pools"):
                raw_map[c][m] = cg
            else:
                raw_map[c][m][k] = cg
            print(f"[ablate] {c:12s} {m:10s} {k:28s} Ir={cg['Ir']:>13,} DLmr={cg['DLmr']:>8,} DLmw={cg['DLmw']:>8,} Bcm={cg['Bcm']:>9,}")

    out: dict = {}
    for c in CAL_SLICES:
        base = raw_map[c]["none"]
        fbase = raw_map[c]["finder"]["none"]
        out[c] = {
            "none": base,
            "none_pools_delta": sub_cg(raw_map[c]["none_pools"], base),
            "stream": {k: sub_cg(v, base) for k, v in raw_map[c]["stream"].items()},
            "fresh": {k: sub_cg(v, base) for k, v in raw_map[c]["fresh"].items()},
            "finder": {k: sub_cg(v, fbase) for k, v in raw_map[c]["finder"].items() if k != "none"},
        }
    return out


def main() -> int:
    DATA.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())
    paths = check_calibration_only(manifest)
    print(f"[cp1] Verified calibration-only slices: {list(paths.keys())}")
    assert CAND_BIN.exists(), f"Missing {CAND_BIN}"
    assert PRICE_BIN.exists(), f"Missing {PRICE_BIN}"

    probes = collect_probes()
    (DATA / "cp1_probes_cg.json").write_text(json.dumps(probes, indent=2) + "\n")

    stats = collect_cal_stats(paths)
    (DATA / "cp1_cal_stats.json").write_text(json.dumps(stats, indent=2) + "\n")

    ablate = collect_cal_ablate_cg(paths)
    (DATA / "cp1_cal_ablate_cg.json").write_text(json.dumps(ablate, indent=2) + "\n")

    cand = collect_cal_candidate_cg(paths)
    (DATA / "cp1_cal_candidate_cg.json").write_text(json.dumps(cand, indent=2) + "\n")

    print("[cp1] DONE — ZERO held-out slices touched.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

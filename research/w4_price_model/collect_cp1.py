#!/usr/bin/env python3
"""Collect CP1 deterministic census, synthetic micro-probe Cachegrind, direct_u8
calibration Cachegrind, and objdump instruction audit.

Usage:
    UPIGZ_CORPORA=... CARGO_TARGET_DIR=... python3 collect_cp1.py
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
CORPORA = Path(os.environ["UPIGZ_CORPORA"])
TARGET_DIR = Path(os.environ["CARGO_TARGET_DIR"])
BIN = TARGET_DIR / "release" / "upigz_w4_price_model"

CG_KEYS = ["Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw", "Bc", "Bcm"]

PROBES = [
    ("crc_only_4m", ["crc_only"]),
    ("finder_scan_1m", ["finder"]),
    ("stored_4m", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("lits_only_dyn_1m", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d1_len16", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d1_len258", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d4_len64", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d16_len64", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d1000_len16", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("match_d1000_len258", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("headers_fixed_4000", ["direct_u8", "m3a_p1", "m3a_p1_p2"]),
    ("headers_dyn_2000", ["direct_u8"]),
]


def chunk_bytes_for(name: str) -> int:
    if "wd" in name or "logs" in name:
        return 1024 * 1024
    if "source" in name or "small" in name or "multimember" in name:
        return 64 * 1024
    return 256 * 1024


def parse_cg(stderr: str) -> dict[str, int]:
    def grab(pat: str) -> int:
        m = re.search(rf"==\d+==\s+{pat}:\s+([0-9,]+)", stderr)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(pat: str) -> tuple[int, int]:
        m = re.search(
            rf"==\d+==\s+{pat}:\s+([0-9,]+)\s+\(\s*([0-9,]+)\s+rd\s+\+\s+([0-9,]+)\s+wr\)",
            stderr,
        )
        if m:
            return int(m.group(2).replace(",", "")), int(m.group(3).replace(",", ""))
        return 0, 0

    ir = grab(r"I refs")
    dr, dw = grab_pair(r"D\s+refs")
    d1mr, d1mw = grab_pair(r"D1\s+misses")
    dlmr, dlmw = grab_pair(r"LLd\s+misses")
    bc = grab(r"Branches")
    bcm = grab(r"Mispredicts")
    return {
        "Ir": ir, "Dr": dr, "Dw": dw,
        "D1mr": d1mr, "D1mw": d1mw,
        "DLmr": dlmr, "DLmw": dlmw,
        "Bc": bc, "Bcm": bcm,
    }


def run_cg(cmd: list[str]) -> tuple[dict[str, int], str, str]:
    full = [
        "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
    ] + cmd
    p = subprocess.run(full, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    return parse_cg(p.stderr), p.stdout.strip(), p.stderr


def objdump_audit(out_path: Path) -> dict:
    p = subprocess.run(
        ["objdump", "-d", "-C", str(BIN)],
        text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True,
    )
    funcs = {}
    cur = None
    for line in p.stdout.splitlines():
        m = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if m:
            name = m.group(1)
            if any(k in name for k in (
                "direct_u8::",
                "fast_bce::Decoder",
                "lut_finder::",
                "m3a::tokens::",
                "resolve_m0::",
                "m1_lin::Pass2Decoder",
            )):
                cur = name
                funcs[cur] = {"insns": 0, "panics": 0, "vmovdqu": 0, "bzhi": 0, "shrx": 0, "cmov": 0, "branches": 0}
            else:
                cur = None
            continue
        if cur is None:
            continue
        if re.match(r"^\s+[0-9a-f]+:", line):
            st = funcs[cur]
            st["insns"] += 1
            if "panic" in line or "slice_end_index_len_fail" in line or "slice_start_index_len_fail" in line or "unwrap_failed" in line:
                st["panics"] += 1
            if "vmovdqu" in line:
                st["vmovdqu"] += 1
            if "bzhi" in line:
                st["bzhi"] += 1
            if "shrx" in line:
                st["shrx"] += 1
            if "cmov" in line:
                st["cmov"] += 1
            if re.search(r"\t(j[a-z]+)\s", line):
                st["branches"] += 1
    rows = sorted(funcs.items(), key=lambda kv: -kv[1]["insns"])
    lines = []
    for name, st in rows[:60]:
        lines.append(
            f"{st['insns']:6d} insns | {st['panics']:3d} panics | {st['vmovdqu']:3d} vmovdqu | "
            f"{st['bzhi']:2d} bzhi | {st['shrx']:2d} shrx | {st['cmov']:2d} cmov | "
            f"{st['branches']:3d} jcc | {name}"
        )
    out_path.write_text("\n".join(lines) + "\n")
    return funcs


def main() -> int:
    DATA.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())

    # 1. Objdump audit
    print("[1/4] objdump audit...")
    obj = objdump_audit(DATA / "cp1_objdump_summary.txt")
    (DATA / "cp1_objdump_stats.json").write_text(json.dumps(obj, indent=2) + "\n")
    print(f"  captured {len(obj)} functions")

    # 2. Structural census (all corpora + cg_slices; calibration vs heldout clearly tagged)
    print("[2/4] deterministic census...")
    census_out = {"corpora": {}, "cg_slices": {}}
    for section in ("corpora", "cg_slices"):
        for name, meta in manifest[section].items():
            path = CORPORA / meta["file"]
            if name == "wd-256":
                # Keep CP1 fast; wd-256 is 256 MiB raw -> skip in byte-by-byte census unless needed
                continue
            cb = chunk_bytes_for(name)
            p = subprocess.run([str(BIN), "census", str(path), str(cb)], text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
            c = json.loads(p.stdout)
            c["split"] = meta["split"]
            c["level"] = meta["level"]
            census_out[section][name] = c
            print(
                f"  [{meta['split']:11s}] {name:20s} gz={c['gz_bytes']:>10,} raw={c['raw_bytes']:>10,} "
                f"blk(s/f/d)={c['blocks_stored']}/{c['blocks_fixed']}/{c['blocks_dynamic']} "
                f"lit={c['lit_syms']:>9,} mat={c['match_syms']:>8,} rew={c['ring_rewinds_r192k']:>4} "
                f"chk={c['chunks_kept']}/{c['chunks_found']}"
            )
    (DATA / "cp1_census.json").write_text(json.dumps(census_out, indent=2) + "\n")

    # 3. Synthetic micro-probe Cachegrind
    print("[3/4] micro-probe Cachegrind...")
    probes_out = {}
    for pname, modes in PROBES:
        base, _, _ = run_cg([str(BIN), "probe", pname, "none"])
        entry = {"base": base, "modes": {}}
        probe_mode = "direct_u8"
        for m in modes:
            run_mode = "direct_u8" if m in ("crc_only", "finder") else m
            raw_cg, stdout, _ = run_cg([str(BIN), "probe", pname, run_mode])
            delta = {k: max(0, raw_cg[k] - base[k]) for k in CG_KEYS}
            entry["modes"][m] = {"meta": json.loads(stdout), "cg": delta}
            print(
                f"  [probe] {pname:20s} {m:10s} Ir={delta['Ir']:>12,} Dr={delta['Dr']:>11,} "
                f"Dw={delta['Dw']:>11,} D1mr={delta['D1mr']:>9,} Bcm={delta['Bcm']:>9,}"
            )
        probes_out[pname] = entry
    (DATA / "cp1_probes_cg.json").write_text(json.dumps(probes_out, indent=2) + "\n")

    # 4. Calibration direct_u8 Cachegrind (cg_wd-16, cg_source-8, cg_binary-8)
    print("[4/4] calibration direct_u8 Cachegrind...")
    cal_cg = {}
    for name in ("cg_wd-16", "cg_source-8", "cg_binary-8"):
        path = CORPORA / manifest["cg_slices"][name]["file"]
        base, _, _ = run_cg([str(BIN), "bench-direct", "none", str(path)])
        cal_cg[name] = {"base": base, "modes": {}}
        for m in ("fresh", "stream"):
            raw_cg, stdout, _ = run_cg([str(BIN), "bench-direct", m, str(path)])
            delta = {k: max(0, raw_cg[k] - base[k]) for k in CG_KEYS}
            cal_cg[name]["modes"][m] = {"meta": json.loads(stdout), "cg": delta}
            print(
                f"  [cal] {name:14s} direct_u8/{m:6s} Ir={delta['Ir']:>12,} Dr={delta['Dr']:>11,} "
                f"Dw={delta['Dw']:>11,} D1mr={delta['D1mr']:>9,} DLmw={delta['DLmw']:>9,} Bcm={delta['Bcm']:>9,}"
            )
    (DATA / "cp1_direct_cal_cg.json").write_text(json.dumps(cal_cg, indent=2) + "\n")
    print("[done] CP1 artifacts written to", DATA)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

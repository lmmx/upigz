#!/usr/bin/env python3
"""Identical-condition Wave 5 vs Wave 3 reproduction harness (CP4 closure edition).

Runs inside one binary (`upigz_w5_candidate`) with identical inputs, padding, CRC/ISIZE,
and chunk sizes (`1 MiB` for steady-state, `256 KiB` for small-1m & W3 source, `64 KiB` for multimember).

Passes `--fair-sched=yes` to every Valgrind Cachegrind run, records parsed `SplitStats`/`RunStats`,
hard-asserts active 2T execution and genuine Barrier vs Pipelined separation, and measures CLI
wall-clock + true child `ru_maxrss` via a minimal standalone child Python launcher (`os.wait4`).

Usage:
    UPIGZ_CORPORA=/tmp/w5-corpus CARGO_TARGET_DIR=/tmp/w5-targets/candidate python3 repro_w5_vs_w3.py
"""
from __future__ import annotations

import csv
import json
import math
import os
import re
import statistics
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE.parent / "data"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "./target/w5-corpus"))
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", "./target"))
BIN = TARGET_DIR / "release" / "upigz_w5_candidate"

T95 = {1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228}

CG_RE = re.compile(
    r"(I\s+refs|D\s+refs|D1\s+misses|LLd\s+misses|Branches|Mispredicts):\s+([0-9,]+)"
    r"(?:\s+\(\s*([0-9,]+)\s+rd\s*\+\s*([0-9,]+)\s+wr\))?"
)
KV_RE = re.compile(r"([a-z0-9_]+)=(\d+)")

# Minimal child launcher with zero heavy imports so os.wait4 ru_maxrss reflects the CLI tool.
MINI_LAUNCHER = (
    "import json,os,subprocess,sys,time;"
    "cmd=sys.argv[1:];"
    "t0=time.perf_counter();"
    "p=subprocess.Popen(cmd,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE);"
    "_,st,ru=os.wait4(p.pid,0);"
    "dt=(time.perf_counter()-t0)*1e3;"
    "err=p.stderr.read().decode('utf-8','replace');"
    "print(json.dumps({'rc':os.WEXITSTATUS(st) if os.WIFEXITED(st) else -1,"
    "'wall_ms':dt,'maxrss_kib':ru.ru_maxrss,'stderr':err[:200]}))"
)


def parse_cg(stderr: str) -> dict[str, int]:
    res: dict[str, int] = {}
    for line in stderr.splitlines():
        m = CG_RE.search(line)
        if not m:
            continue
        k = m.group(1).replace(" ", "")
        res[k] = int(m.group(2).replace(",", ""))
        if m.group(3):
            res[k + "_rd"] = int(m.group(3).replace(",", ""))
            res[k + "_wr"] = int(m.group(4).replace(",", ""))
    return res


def parse_stdout_stats(stdout: str) -> dict[str, int]:
    return {k: int(v) for k, v in KV_RE.findall(stdout)}


def run_cg(mode: str, arm: str, gz_path: Path, chunk_bytes: int, threads: int) -> tuple[dict[str, int], dict[str, int]]:
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
        "--cache-sim=yes", "--branch-sim=yes", "--cachegrind-out-file=/dev/null",
        str(BIN), "cg", mode, arm, str(gz_path), str(chunk_bytes), str(threads),
    ]
    p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg(p.stderr), parse_stdout_stats(p.stdout)


def run_native_stats(mode: str, arm: str, gz_path: Path, chunk_bytes: int, threads: int) -> dict[str, int]:
    p = subprocess.run(
        [str(BIN), "cg", mode, arm, str(gz_path), str(chunk_bytes), str(threads)],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True,
    )
    return parse_stdout_stats(p.stdout)


def gm_ci(vals: list[float]) -> tuple[float, float, float]:
    xs = [math.log(max(v, 1e-9)) for v in vals]
    m = statistics.mean(xs)
    if len(xs) < 2:
        g = math.exp(m)
        return g, g, g
    sd = statistics.stdev(xs)
    t = T95.get(len(xs) - 1, 1.96)
    h = t * sd / math.sqrt(len(xs))
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def collect_objdump() -> None:
    txt = subprocess.run(["objdump", "-d", "-C", str(BIN)], stdout=subprocess.PIPE, text=True, check=True).stdout
    funcs = {}
    cur = None
    st = None
    hdr = re.compile(r"^[0-9a-f]+\s+<(.+)>:$")
    for line in txt.splitlines():
        m = hdr.match(line)
        if m:
            if cur is not None and st["insns"] >= 40:
                if any(k in cur for k in ["upigz_w5_candidate::", "upigz_integration_candidate::fast_bce", "upigz_integration_candidate::m3a::tokens"]):
                    funcs[cur] = st
            cur = m.group(1)
            st = {"insns": 0, "panics": 0, "vmovdqu": 0, "vmovups": 0, "bzhi": 0, "shrx": 0, "cmov": 0, "memcpy": 0, "memset": 0}
            continue
        if st is not None and "\t" in line:
            parts = line.split("\t")
            if len(parts) >= 3:
                op = parts[2].strip()
                st["insns"] += 1
                if "vmovdqu" in op: st["vmovdqu"] += 1
                if "vmovups" in op: st["vmovups"] += 1
                if "bzhi" in op: st["bzhi"] += 1
                if "shrx" in op: st["shrx"] += 1
                if "cmov" in op: st["cmov"] += 1
                if op.startswith("call"):
                    if any(p in op for p in ["panic", "unwrap_failed", "slice_index", "bounds_check"]):
                        st["panics"] += 1
                    if "memcpy" in op: st["memcpy"] += 1
                    if "memset" in op: st["memset"] += 1
    top = sorted(funcs.items(), key=lambda kv: -kv[1]["insns"])[:60]
    (DATA / "cp4_objdump.json").write_text(json.dumps(dict(top), indent=2) + "\n")
    lines = [
        f"{v['insns']:5d} insns | {v['panics']:2d} panics | {v['vmovdqu']:2d} dqu | {v['vmovups']:2d} ups | {v['bzhi']:2d} bzhi | {v['shrx']:2d} shrx | {v['cmov']:2d} cmov | {v['memcpy']:2d} cpy | {k}"
        for k, v in top[:35]
    ]
    (DATA / "cp4_objdump_summary.txt").write_text("\n".join(lines) + "\n")
    print(f"[objdump] wrote {len(top)} symbols")


def check_split_assertions(mode: str, cname: str, arm: str, sstats: dict[str, int], *, vg: bool) -> None:
    if arm not in ("w5_candidate", "w5_split_direct_2t", "w5_split_direct_2t_barrier"):
        return
    if "split_hits" not in sstats:
        return
    sh = sstats["split_hits"]
    bs = sstats.get("barrier_syncs", 0)
    pb = sstats.get("prefix_bytes", 0)
    sa = sstats.get("suffix_a_bytes", 0)
    sb = sstats.get("suffix_b_bytes", 0)
    fp = sstats.get("fp_fallbacks", 0)
    if arm == "w5_split_direct_2t_barrier":
        assert bs == sh, f"Barrier mismatch {mode} {cname} {arm}: barrier_syncs={bs} != split_hits={sh}"
    else:
        assert bs == 0, f"Pipelined barrier_syncs nonzero {mode} {cname} {arm}: {bs}"

    # Hard-assert active 2T on all non-embedded-gz >= 2 MiB corpora; cg_heldout-docs-8 has a genuine
    # nested .gz stored block around 0.61*gz (assert fp_fallbacks >= 1 there); cg_source-8 (1.3 MiB)
    # is verified natively (small slice can race under Valgrind thread startup in stream mode).
    must_split_vg = {"cg_wd-16", "cg_binary-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8", "w3_binary"}
    if cname in must_split_vg or (cname == "cg_source-8" and not vg):
        assert sh >= 1, f"Expected split_hits >= 1 on {mode} {cname} {arm} (vg={vg}): {sstats}"
        assert pb > 0, f"Expected prefix_bytes > 0 on {mode} {cname} {arm}: {sstats}"
        assert (sa + sb) > 0, f"Expected suffix bytes > 0 on {mode} {cname} {arm}: {sstats}"
    elif cname == "cg_heldout-docs-8":
        assert fp >= 1 or sh >= 1, f"Expected fp_fallbacks >= 1 (nested .gz) on {cname}: {sstats}"


def collect_cachegrind() -> None:
    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())
    all_meta = {}
    all_meta.update(manifest["corpora"])
    all_meta.update(manifest["cg_slices"])
    all_meta["w3_source"] = {"file": "source.tar.gz", "raw_bytes": 1423360}
    all_meta["w3_binary"] = {"file": "binary.tar.gz", "raw_bytes": 17428480}

    cg_slices = [
        ("cg_wd-16", 1048576),
        ("cg_source-8", 1048576),
        ("cg_binary-8", 1048576),
        ("cg_heldout-docs-8", 1048576),
        ("cg_heldout-elf-l9-8", 1048576),
        ("cg_heldout-logs-l1-8", 1048576),
        ("heldout-small-1m", 262144),
        ("heldout-multimember", 65536),
        ("heldout-stored", 1048576),
        ("w3_source", 262144),
        ("w3_binary", 1048576),
    ]
    stream_arms = [
        ("w5_candidate", 1),
        ("w3_fast_bce_direct", 1),
        ("w5_candidate", 2),
        ("w5_split_direct_2t_barrier", 2),
        ("w5_decoupled_spsc_2t", 2),
        ("w5_candidate", 4),
        ("w5_highthread_barrier", 4),
        ("w3_m3a_lin_composed", 1),
        ("w3_m3a_lin_composed", 2),
        ("w3_m3a_lin_composed", 4),
        ("w3_m1_lin_composed", 4),
        ("w3_m0_branchless_composed", 4),
        ("w3_m0_master", 4),
    ]
    fresh_arms = [
        ("w5_candidate", 1),
        ("w3_fast_bce_direct", 1),
        ("w5_candidate", 2),
        ("w5_split_direct_2t_barrier", 2),
        ("w5_candidate", 4),
        ("w5_highthread", 4),
        ("w3_m3a_lin_composed", 1),
        ("w3_m3a_lin_composed", 4),
    ]

    out = {
        "geometry": "I1=32768,8,64 D1=32768,8,64 LL=20971520,20,64",
        "fair_sched": True,
        "stream": {},
        "fresh": {},
        "native_2t_receipts": {},
    }
    for cname, csz in cg_slices:
        info = all_meta[cname]
        gz = CORPORA / info["file"]
        raw_b = info["raw_bytes"]
        none_st, _ = run_cg("none", "w5_candidate", gz, csz, 1)
        out["stream"][cname] = {"raw_bytes": raw_b, "chunk_bytes": csz, "arms": {}}
        for arm, t in stream_arms:
            raw_st, sstats = run_cg("stream", arm, gz, csz, t)
            delta = {k: raw_st[k] - none_st.get(k, 0) for k in raw_st}
            delta["ir_per_b"] = round(delta["Irefs"] / raw_b, 4)
            delta["bcm_per_b"] = round(delta["Mispredicts"] / raw_b, 5)
            delta["dlmr_per_b"] = round(delta.get("LLdmisses_rd", 0) / raw_b, 6)
            delta["dlmw_per_b"] = round(delta.get("LLdmisses_wr", 0) / raw_b, 6)
            delta["dram_bb"] = round(64 * (delta.get("LLdmisses_rd", 0) + delta.get("LLdmisses_wr", 0)) / raw_b, 4)
            if sstats:
                delta["stats"] = sstats
            if t == 2:
                check_split_assertions("stream", cname, arm, sstats, vg=True)
            out["stream"][cname]["arms"][f"{arm}_t{t}"] = delta
            extra = ""
            if "split_hits" in sstats:
                extra = f" sh={sstats['split_hits']} bs={sstats.get('barrier_syncs', 0)} fp={sstats.get('fp_fallbacks', 0)}"
            print(f"  CG stream {cname:20s} {arm:26s} t={t}: Ir/B={delta['ir_per_b']:7.3f} Bcm/B={delta['bcm_per_b']:.4f} DRAM={delta['dram_bb']:.3f}{extra}")

        if cname.startswith("cg_") or cname.startswith("w3_"):
            out["fresh"][cname] = {"raw_bytes": raw_b, "chunk_bytes": csz, "arms": {}}
            for arm, t in fresh_arms:
                raw_st, sstats = run_cg("fresh", arm, gz, csz, t)
                delta = {k: raw_st[k] - none_st.get(k, 0) for k in raw_st}
                delta["ir_per_b"] = round(delta["Irefs"] / raw_b, 4)
                delta["bcm_per_b"] = round(delta["Mispredicts"] / raw_b, 5)
                delta["dlmr_per_b"] = round(delta.get("LLdmisses_rd", 0) / raw_b, 6)
                delta["dlmw_per_b"] = round(delta.get("LLdmisses_wr", 0) / raw_b, 6)
                delta["dram_bb"] = round(64 * (delta.get("LLdmisses_rd", 0) + delta.get("LLdmisses_wr", 0)) / raw_b, 4)
                if sstats:
                    delta["stats"] = sstats
                if t == 2:
                    check_split_assertions("fresh", cname, arm, sstats, vg=True)
                out["fresh"][cname]["arms"][f"{arm}_t{t}"] = delta
                extra = ""
                if "split_hits" in sstats:
                    extra = f" sh={sstats['split_hits']} bs={sstats.get('barrier_syncs', 0)} fp={sstats.get('fp_fallbacks', 0)}"
                print(f"  CG fresh  {cname:20s} {arm:26s} t={t}: Ir/B={delta['ir_per_b']:7.3f} Bcm/B={delta['bcm_per_b']:.4f} DRAM={delta['dram_bb']:.3f}{extra}")

    # Native active-2T receipts for cg_source-8, source-32, heldout-docs (and Barrier parity).
    for cname, fname in [
        ("cg_source-8", "cg_source-8.tar.gz"),
        ("source-32", "source-32.tar.gz"),
        ("heldout-docs", "heldout-docs.tar.gz"),
    ]:
        gz = CORPORA / fname
        p_st = run_native_stats("stream", "w5_candidate", gz, 1048576, 2)
        b_st = run_native_stats("stream", "w5_split_direct_2t_barrier", gz, 1048576, 2)
        assert p_st["split_hits"] >= 1 and p_st["prefix_bytes"] > 0 and (p_st["suffix_a_bytes"] + p_st["suffix_b_bytes"]) > 0, p_st
        assert p_st["barrier_syncs"] == 0, p_st
        assert b_st["split_hits"] >= 1 and b_st["barrier_syncs"] == b_st["split_hits"], b_st
        out["native_2t_receipts"][cname] = {"pipelined": p_st, "barrier": b_st}
        print(f"  NATIVE 2T {cname:16s}: pip_sh={p_st['split_hits']} bar_sh={b_st['split_hits']}/bs={b_st['barrier_syncs']}")

    (DATA / "cp4_cachegrind.json").write_text(json.dumps(out, indent=2) + "\n")


def collect_ab() -> None:
    csv_path = DATA / "cp4_bench_ab.csv"
    print("[bench] running indicative shuffled paired A/B (6 rounds, round 0 dropped)...")
    arms_csv = ",".join([
        "w5_candidate",
        "w3_fast_bce_direct",
        "w5_split_direct_2t_barrier",
        "w3_m3a_lin_composed",
        "w3_m1_lin_composed",
        "w3_m0_branchless_composed",
        "w3_m0_master",
    ])
    p = subprocess.run(
        [str(BIN), "bench", str(CORPORA), "6", "1,2,4", arms_csv],
        stdout=subprocess.PIPE, text=True, check=True,
    )
    csv_path.write_text(p.stdout)

    rows = list(csv.DictReader(p.stdout.splitlines()))
    grouped = defaultdict(lambda: defaultdict(dict))
    raw_bytes = {}
    for r in rows:
        rd = int(r["round"])
        if rd == 0:
            continue
        key = (r["mode"], r["corpus"], int(r["threads"]))
        grouped[key][r["arm"]][rd] = (float(r["dec_ms"]), float(r["tot_ms"]))
        raw_bytes[r["corpus"]] = int(r["out_bytes"])

    summary = {"note": "Cloud VM indicative sanity check ONLY; bare-metal i9-10900K decides defaults.", "cells": {}}
    refs = ["w3_fast_bce_direct", "w5_split_direct_2t_barrier", "w3_m3a_lin_composed", "w3_m1_lin_composed", "w3_m0_branchless_composed", "w3_m0_master"]
    for (mode, corp, t), arm_map in sorted(grouped.items()):
        ck = f"{mode}|{corp}|t{t}"
        cell = {"raw_bytes": raw_bytes[corp], "arms": {}, "w5_vs": {}}
        for arm, rmap in arm_map.items():
            call_ms = statistics.median([v[0] for v in rmap.values()])
            tot_ms = statistics.median([v[1] for v in rmap.values()])
            cell["arms"][arm] = {
                "call_ms_med": round(call_ms, 4),
                "call_gbs": round((raw_bytes[corp] / 1e9) / (call_ms / 1e3), 3),
                "tot_ms_med": round(tot_ms, 4),
                "tot_gbs": round((raw_bytes[corp] / 1e9) / (tot_ms / 1e3), 3),
            }
        if "w5_candidate" in arm_map:
            for ref in refs:
                if ref in arm_map:
                    rds = sorted(set(arm_map["w5_candidate"]) & set(arm_map[ref]))
                    ratios = [arm_map["w5_candidate"][rd][0] / max(arm_map[ref][rd][0], 1e-9) for rd in rds]
                    gm, lo, hi = gm_ci(ratios)
                    cell["w5_vs"][ref] = {"gm": round(gm, 4), "ci95": [round(lo, 4), round(hi, 4)]}
        summary["cells"][ck] = cell
    (DATA / "cp4_ab_summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(f"[bench] summarized {len(summary['cells'])} cells")


def collect_cli() -> None:
    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())["corpora"]
    manifest["w3_source"] = {"file": "source.tar.gz", "raw_bytes": 1423360}
    manifest["w3_binary"] = {"file": "binary.tar.gz", "raw_bytes": 17428480}
    targets = ["wd-256", "wd-64", "source-32", "binary-32", "heldout-docs", "heldout-elf-l9", "heldout-logs-l1", "w3_source", "w3_binary"]
    cli = {"note": "Minimal standalone child Python launcher via os.wait4 (zero heavy imports; stdout -> /dev/null). Indicative VM only.", "corpora": {}}
    for cname in targets:
        info = manifest[cname]
        gz = str(CORPORA / info["file"])
        raw_b = info["raw_bytes"]
        csz_kib = "256" if cname == "w3_source" else "1024"
        cli["corpora"][cname] = {}
        tools = [
            ("igzip", ["igzip", "-dc", gz]),
            ("libdeflate-gunzip", ["libdeflate-gunzip", "-dc", gz]),
            ("w5_zcat_stream_1t", [str(BIN), "zcat", gz, "1", csz_kib]),
            ("w5_zcat_stream_2t", [str(BIN), "zcat", gz, "2", csz_kib]),
            ("w5_zcat_stream_4t", [str(BIN), "zcat", gz, "4", csz_kib]),
        ]
        for tname, cmd in tools:
            walls, rss = [], []
            for r in range(4):
                p = subprocess.run([sys.executable, "-c", MINI_LAUNCHER] + cmd, stdout=subprocess.PIPE, text=True, check=True)
                rec = json.loads(p.stdout)
                assert rec["rc"] == 0, f"{tname} failed on {cname}: {rec}"
                if r > 0:
                    walls.append(rec["wall_ms"])
                    rss.append(rec["maxrss_kib"] / 1024.0)
            walls.sort()
            rss.sort()
            cli["corpora"][cname][tname] = {
                "wall_ms_med": round(walls[1], 3),
                "gbs": round((raw_b / 1e9) / (walls[1] / 1e3), 3),
                "maxrss_mib_med": round(rss[1], 2),
            }
            print(f"  CLI {cname:16s} {tname:18s}: {walls[1]:7.2f} ms ({cli['corpora'][cname][tname]['gbs']:.3f} GB/s, rss={rss[1]:.1f} MiB)")
    (DATA / "cp4_cli.json").write_text(json.dumps(cli, indent=2) + "\n")


if __name__ == "__main__":
    DATA.mkdir(parents=True, exist_ok=True)
    collect_objdump()
    collect_cachegrind()
    collect_ab()
    collect_cli()
    print("[repro] ALL DONE.")

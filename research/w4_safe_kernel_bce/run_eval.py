#!/usr/bin/env python3
"""Deterministic evaluation suite for w4_safe_kernel_bce.

Reads UPIGZ_CORPORA and CARGO_TARGET_DIR from environment.
Outputs objdump stats, SHA-256 corpus verification, Cachegrind delta matrix,
calibrated i9-10900K 1T projections, and indicative shuffled paired A/B.
"""

import hashlib
import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
DATA.mkdir(exist_ok=True)

CORPORA_DIR = Path(os.environ.get("UPIGZ_CORPORA", ""))
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", ""))
if not CORPORA_DIR.is_dir() or not TARGET_DIR.is_dir():
    sys.exit("error: set UPIGZ_CORPORA and CARGO_TARGET_DIR environment variables")

BIN = TARGET_DIR / "release" / "w4_safe_kernel_bce"
MANIFEST = json.loads((CORPORA_DIR / "MANIFEST.json").read_text())

T95_DF10 = 2.2281388519649385  # two-sided 95% t critical value, df=10


def run_objdump():
    out = subprocess.check_output(["objdump", "-d", "-C", str(BIN)], text=True)
    targets = [
        ("ctrl_body_u8", "fast_bce::Decoder>::body::<u8>"),
        ("ctrl_tables", "fast_bce::Decoder>::tables"),
        ("l0_base_body", "safe_v2::Decoder<false, false, false>>::body"),
        ("l1_cursor_body", "safe_v2::Decoder<true, false, false>>::body"),
        ("l2_copy_body", "safe_v2::Decoder<false, true, false>>::body"),
        ("l3_tables_body", "safe_v2::Decoder<false, false, true>>::body"),
        ("l12_body", "safe_v2::Decoder<true, true, false>>::body"),
        ("l23_body", "safe_v2::Decoder<false, true, true>>::body"),
        ("composed_body", "safe_v2::Decoder<true, true, true>>::body"),
        ("l0_base_tables", "safe_v2::Decoder<false, false, false>>::tables"),
        ("l3_tables_fn", "safe_v2::Decoder<false, false, true>>::tables"),
        ("copy_overlap_l2", "safe_v2::copy_overlap_l2"),
    ]
    rows = {}
    lines = out.splitlines()
    for label, needle in targets:
        capturing = False
        fn_name = None
        insns = panics = vmovdqu = vmovups = bzhi = shrx = cmov = calls = memset = memcpy = 0
        for line in lines:
            m = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
            if m:
                if capturing:
                    break
                if needle in m.group(1):
                    capturing = True
                    fn_name = m.group(1)
                continue
            if capturing and re.match(r"^\s+[0-9a-f]+:", line):
                insns += 1
                if "vmovdqu" in line:
                    vmovdqu += 1
                if "vmovups" in line:
                    vmovups += 1
                if "\tbzhi" in line:
                    bzhi += 1
                if "\tshrx" in line:
                    shrx += 1
                if "\tcmov" in line:
                    cmov += 1
                if "\tcall" in line:
                    calls += 1
                    if any(w in line for w in ["panic", "slice_index"]):
                        panics += 1
                    if "memset@" in line:
                        memset += 1
                    if "memcpy@" in line:
                        memcpy += 1
        rows[label] = {
            "symbol": fn_name,
            "insns": insns,
            "panics": panics,
            "vmovdqu": vmovdqu,
            "vmovups": vmovups,
            "vmov_total": vmovdqu + vmovups,
            "bzhi": bzhi,
            "shrx": shrx,
            "cmov": cmov,
            "calls": calls,
            "memset": memset,
            "memcpy": memcpy,
        }
    (DATA / "objdump_stats.json").write_text(json.dumps(rows, indent=2))
    print("=== OBJDUMP ===")
    for k, r in rows.items():
        print(
            f"{k:18s} | insns={r['insns']:4d} | panics={r['panics']:2d} | vmov={r['vmov_total']:3d} "
            f"(dqu={r['vmovdqu']:3d},ups={r['vmovups']:2d}) | bzhi={r['bzhi']:2d} | shrx={r['shrx']:2d} "
            f"| cmov={r['cmov']:2d} | calls={r['calls']:2d} | memset={r['memset']} memcpy={r['memcpy']}"
        )


def run_sha_verify():
    modes = ["ctrl_prealloc", "l1", "l2", "l3", "composed", "ring64", "ring128", "ring192"]
    results = []
    for name, info in MANIFEST["corpora"].items():
        path = CORPORA_DIR / info["file"]
        want = info["raw_sha256"]
        raw_bytes = str(info["raw_bytes"])
        for mode in modes:
            p = subprocess.Popen(
                [str(BIN), "dump", mode, str(path), raw_bytes],
                stdout=subprocess.PIPE,
            )
            h = hashlib.sha256()
            nbytes = 0
            while True:
                blk = p.stdout.read(1 << 20)
                if not blk:
                    break
                h.update(blk)
                nbytes += len(blk)
            rc = p.wait()
            got = h.hexdigest()
            ok = (rc == 0 and got == want and nbytes == info["raw_bytes"])
            if not ok:
                raise RuntimeError(f"SHA FAIL corpus={name} mode={mode} rc={rc} bytes={nbytes}/{info['raw_bytes']} got={got} want={want}")
            results.append({"corpus": name, "split": info["split"], "mode": mode, "bytes": nbytes, "ok": True})
    (DATA / "sha_verify.json").write_text(json.dumps(results, indent=2))
    print(f"SHA_VERIFY checks={len(results)} failures=0")


def parse_cg_stderr(text):
    out = {}
    def grab(pat):
        m = re.search(pat, text)
        return [int(g.replace(",", "")) for g in m.groups()] if m else None
    ir = grab(r"I refs:\s+([\d,]+)")
    dr = grab(r"D refs:\s+([\d,]+)\s+\(\s*([\d,]+)\s+rd\s+\+\s*([\d,]+)\s+wr\)")
    d1 = grab(r"D1  misses:\s+([\d,]+)\s+\(\s*([\d,]+)\s+rd\s+\+\s*([\d,]+)\s+wr\)")
    ll = grab(r"LLd misses:\s+([\d,]+)\s+\(\s*([\d,]+)\s+rd\s+\+\s*([\d,]+)\s+wr\)")
    bc = grab(r"Branches:\s+([\d,]+)\s+\(\s*([\d,]+)\s+cond\s+\+\s*([\d,]+)\s+ind\)")
    bm = grab(r"Mispredicts:\s+([\d,]+)\s+\(\s*([\d,]+)\s+cond\s+\+\s*([\d,]+)\s+ind\)")
    out["Ir"] = ir[0]
    out["Dr"] = dr[1]
    out["Dw"] = dr[2]
    out["D1mr"] = d1[1]
    out["D1mw"] = d1[2]
    out["DLmr"] = ll[1]
    out["DLmw"] = ll[2]
    out["Bc"] = bc[0]
    out["Bcm"] = bm[0]
    return out


# Exact symbol counts from CP1 telemetry for Huffman chain floor.
SYMS_BY_SLICE = {
    "cg_wd-16": 1403364 + 568167,
    "cg_source-8": 289522 + 452705,
    "cg_binary-8": 1542875 + 888236,
    "cg_heldout-docs-8": 2015193 + 333038,
    "cg_heldout-elf-l9-8": 1509497 + 498388,
    "cg_heldout-logs-l1-8": 223660 + 848429,
}


def model_cycb(d, raw_bytes, syms):
    cyc_compute = d["Ir"] / 3.2
    cyc_chain = syms * 6.0
    cyc_bcm = d["Bcm"] * 16.5
    d1_l2_rd = max(0, d["D1mr"] - d["DLmr"])
    cyc_mem = d1_l2_rd * 2.5 + d["DLmr"] * 180.0 + d["DLmw"] * 25.0
    return (max(cyc_compute, cyc_chain) + cyc_bcm + cyc_mem) / raw_bytes


def run_cachegrind():
    arms = [
        "none",
        "ctrl_as_shipped",
        "ctrl_prealloc",
        "l0_base",
        "l1_cursor",
        "l2_copy",
        "l3_tables",
        "l12_composed",
        "l23_composed",
        "safe_v2_composed",
        "l23_ring128",
        "l23_ring192",
        "safe_v2_ring128_fusedcrc",
        "safe_v2_ring128_sepcrc",
    ]
    all_res = {}
    for sname, info in MANIFEST["cg_slices"].items():
        path = CORPORA_DIR / info["file"]
        raw_b = info["raw_bytes"]
        syms = SYMS_BY_SLICE[sname]
        all_res[sname] = {"split": info["split"], "raw_bytes": raw_b, "arms": {}}
        none_stats = None
        for arm in arms:
            cmd = [
                "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
                "--cachegrind-out-file=/dev/null",
                str(BIN), "cg", arm, str(path), str(raw_b),
            ]
            res = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
            st = parse_cg_stderr(res.stderr)
            if arm == "none":
                none_stats = st
                all_res[sname]["none"] = st
            else:
                delta = {k: st[k] - none_stats[k] for k in st}
                delta["modeled_cycb"] = round(model_cycb(delta, raw_b, syms), 4)
                all_res[sname]["arms"][arm] = delta
        print(f"CG done: {sname}")
    (DATA / "cachegrind_matrix_final.json").write_text(json.dumps(all_res, indent=2))
    print("=== CACHEGRIND FINAL SUMMARY (vs ctrl_prealloc) ===")
    for sname, block in all_res.items():
        base = block["arms"]["ctrl_prealloc"]
        print(f"\n[{sname}] raw={block['raw_bytes']:,} ({block['split']}) base_cycb={base['modeled_cycb']:.3f}")
        for arm, d in block["arms"].items():
            di = 100.0 * (d["Ir"] - base["Ir"]) / base["Ir"]
            dc = 100.0 * (d["modeled_cycb"] - base["modeled_cycb"]) / base["modeled_cycb"]
            dm1 = 100.0 * ((d["D1mr"] + d["D1mw"]) - (base["D1mr"] + base["D1mw"])) / max(1, base["D1mr"] + base["D1mw"])
            print(
                f"  {arm:24s} | Ir={d['Ir']:11,d} ({di:+6.2f}%) | cyc/B={d['modeled_cycb']:.3f} ({dc:+6.2f}%) "
                f"| D1={d['D1mr']+d['D1mw']:7,d} ({dm1:+6.2f}%) | DLmw={d['DLmw']:7,d} | Bcm={d['Bcm']:9,d}"
            )


def run_ab():
    corpora = ["wd-64", "source-32", "binary-32", "heldout-docs", "heldout-elf-l9", "heldout-logs-l1"]
    arms = "ctrl_as_shipped,ctrl_prealloc,l1_cursor,l2_copy,l3_tables,l23_composed,safe_v2_composed,l23_ring128,l23_ring192"
    summary = {}
    for cname in corpora:
        info = MANIFEST["corpora"][cname]
        path = CORPORA_DIR / info["file"]
        res = subprocess.run(
            [str(BIN), "bench", str(path), str(info["raw_bytes"]), "11", arms],
            stdout=subprocess.PIPE, text=True, check=True,
        )
        rows = {}
        for line in res.stdout.splitlines()[1:]:
            r, arm, ms, _b, _c = line.split(",")
            if int(r) == 0:
                continue  # drop round 0
            rows.setdefault(arm, []).append(float(ms))
        base = rows["ctrl_prealloc"]
        cs = {}
        for arm, vals in rows.items():
            gm_ms = math.exp(sum(math.log(x) for x in vals) / len(vals))
            gbs = (info["raw_bytes"] / 1e9) / (gm_ms / 1000.0)
            ratios = [math.log(v / b) for v, b in zip(vals, base)]
            mu = sum(ratios) / len(ratios)
            sd = math.sqrt(sum((x - mu) ** 2 for x in ratios) / (len(ratios) - 1)) if len(ratios) > 1 else 0.0
            half = T95_DF10 * sd / math.sqrt(len(ratios))
            cs[arm] = {
                "gm_ms": round(gm_ms, 4),
                "gbs": round(gbs, 4),
                "ratio_vs_prealloc": round(math.exp(mu), 4),
                "ci95_lo": round(math.exp(mu - half), 4),
                "ci95_hi": round(math.exp(mu + half), 4),
            }
        summary[cname] = {"split": info["split"], "raw_bytes": info["raw_bytes"], "arms": cs}
        print(f"AB done: {cname}")
    (DATA / "ab_indicative.json").write_text(json.dumps(summary, indent=2))


if __name__ == "__main__":
    steps = sys.argv[1:] if len(sys.argv) > 1 else ["objdump", "sha", "cg", "ab"]
    for st in steps:
        if st == "objdump":
            run_objdump()
        elif st == "sha":
            run_sha_verify()
        elif st == "cg":
            run_cachegrind()
        elif st == "ab":
            run_ab()
        else:
            sys.exit(f"unknown step: {st}")

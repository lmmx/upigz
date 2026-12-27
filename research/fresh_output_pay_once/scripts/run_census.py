#!/usr/bin/env python3
"""Run the complete fresh-output byte-traffic, syscall, Cachegrind, and worker-time census.

Records:
  - data/census_w3_fresh.json: exact stage-by-stage byte/fault/time/RSS census of W3 fresh
    (the exact path retained by W5 cc8d2643 at t>=3) across 14 corpora + chunk-size sweep.
  - data/single_call_arms.json: isolated single-call fresh & separate streaming measurements
    across w5_candidate, w3_m3a_lin_composed, w5_highthread (ablation), w3_m1_lin_composed,
    w5_direct_1t, w5_split_direct_2t with exact FNV-64 parity verification.
  - data/strace_audit.json: exact mmap/munmap/mremap/madvise syscall counts & byte volumes.
  - data/cachegrind_cliff.json: Valgrind Cachegrind at 256 KiB (i9 L2), 2 MiB (i9 10T L3/worker),
    and 20 MiB (i9 full L3) with `cg none` baseline subtracted.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
DATA.mkdir(parents=True, exist_ok=True)
BIN = Path("/home/antigravity/wt/fopo-target/release/upigz_fresh_pay_once")
CORP = Path("/home/antigravity/upigz-corpora")

CENSUS_CASES = [
    ("wd-256", "wd-256.json.gz", 4, 1024 * 1024),
    ("wd-256_q256k", "wd-256.json.gz", 4, 256 * 1024),
    ("wd-64", "wd-64.json.gz", 4, 1024 * 1024),
    ("wd-64_q256k", "wd-64.json.gz", 4, 256 * 1024),
    ("wd-64_t1", "wd-64.json.gz", 1, 1024 * 1024),
    ("wd-64_t10sim", "wd-64.json.gz", 10, 1024 * 1024),
    ("binary", "binary.tar.gz", 4, 1024 * 1024),
    ("source", "source.tar.gz", 4, 256 * 1024),
    ("heldout-wd-tail", "heldout-wd-tail.json.gz", 4, 1024 * 1024),
    ("source-32", "source-32.tar.gz", 4, 1024 * 1024),
    ("binary-32", "binary-32.tar.gz", 4, 1024 * 1024),
    ("heldout-docs", "heldout-docs.tar.gz", 4, 1024 * 1024),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 4, 1024 * 1024),
    ("heldout-stored", "heldout-stored.gz", 4, 1024 * 1024),
    ("heldout-multimember", "heldout-multimember.gz", 4, 64 * 1024),
    ("mm-lead2b-wd64", "mm-lead2b-wd64.gz", 4, 1024 * 1024),
    ("mm-10x-wd", "mm-10x-wd.gz", 4, 1024 * 1024),
    ("mm-bgzf-64k", "mm-bgzf-64k.gz", 4, 64 * 1024),
]

SINGLE_CASES = [
    # (label, file, threads, cb, arms_fresh, arms_stream)
    ("wd-256_t4", "wd-256.json.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"],
     ["w5_candidate", "w3_m3a_lin_composed"]),
    ("wd-64_t4", "wd-64.json.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"],
     ["w5_candidate", "w3_m3a_lin_composed"]),
    ("wd-64_t2", "wd-64.json.gz", 2, 1024 * 1024,
     ["w5_candidate", "w5_split_direct_2t", "w3_m3a_lin_composed"],
     ["w5_candidate"]),
    ("wd-64_t1", "wd-64.json.gz", 1, 1024 * 1024,
     ["w5_candidate", "w5_direct_1t", "w3_m3a_lin_composed"],
     ["w5_candidate"]),
    ("binary_t4", "binary.tar.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"],
     ["w5_candidate", "w3_m3a_lin_composed"]),
    ("mm-lead2b-wd64_t4", "mm-lead2b-wd64.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"],
     []),
    ("mm-10x-wd_t4", "mm-10x-wd.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"],
     []),
    ("heldout-stored_t4", "heldout-stored.gz", 4, 1024 * 1024,
     ["w5_candidate", "w3_m3a_lin_composed", "w5_highthread"],
     []),
]

STRACE_CASES = [
    ("wd-64_w3_m3a_t4", "w3_m3a_lin_composed", "fresh", "wd-64.json.gz", 4, 1024 * 1024),
    ("wd-64_w3_m3a_q256k_t4", "w3_m3a_lin_composed", "fresh", "wd-64.json.gz", 4, 256 * 1024),
    ("wd-64_w3_m1_t4", "w3_m1_lin_composed", "fresh", "wd-64.json.gz", 4, 1024 * 1024),
    ("wd-64_w5_split2t_t2", "w5_split_direct_2t", "fresh", "wd-64.json.gz", 2, 1024 * 1024),
    ("wd-64_w5_direct1t_t1", "w5_direct_1t", "fresh", "wd-64.json.gz", 1, 1024 * 1024),
    ("wd-256_w3_m3a_t4", "w3_m3a_lin_composed", "fresh", "wd-256.json.gz", 4, 1024 * 1024),
    ("mm-lead2b-wd64_w3_m3a_t4", "w3_m3a_lin_composed", "fresh", "mm-lead2b-wd64.gz", 4, 1024 * 1024),
    ("mm-10x-wd_w3_m3a_t4", "w3_m3a_lin_composed", "fresh", "mm-10x-wd.gz", 4, 1024 * 1024),
]

CG_CASES = [
    ("cg_wd-16", "cg_wd-16.json.gz", 4, 1024 * 1024, ["w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed", "w5_direct_1t"]),
    ("cg_wd-16_q256k", "cg_wd-16.json.gz", 4, 256 * 1024, ["w3_m3a_lin_composed", "w3_m1_lin_composed"]),
    ("cg_binary-8", "cg_binary-8.tar.gz", 4, 1024 * 1024, ["w3_m3a_lin_composed", "w5_highthread", "w3_m1_lin_composed"]),
]

CG_LL_CONFIGS = {
    "ll256k": "--I1=32768,8,64 --D1=32768,8,64 --LL=262144,4,64",
    "ll2m": "--I1=32768,8,64 --D1=32768,8,64 --LL=2097152,16,64",
    "ll20m": "--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64",
}


def run_json_cmd(cmd: list[str]) -> dict:
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
    return json.loads(r.stdout.strip().splitlines()[-1])


def parse_strace_summary(stderr: str) -> dict:
    counts = {"mmap_anon": 0, "mmap_anon_bytes": 0, "munmap": 0, "munmap_bytes": 0,
              "mremap": 0, "mremap_old_bytes": 0, "mremap_new_bytes": 0, "mremap_moved": 0,
              "madvise": 0, "madvise_bytes": 0, "brk": 0}
    re_mmap = re.compile(r"mmap\([^,]+,\s*(\d+),.*MAP_ANONYMOUS.*\)\s*=\s*0x")
    re_munmap = re.compile(r"munmap\(0x[0-9a-f]+,\s*(\d+)\)\s*=\s*0")
    re_mremap = re.compile(r"mremap\(0x([0-9a-f]+),\s*(\d+),\s*(\d+),.*\)\s*=\s*0x([0-9a-f]+)")
    re_madv = re.compile(r"madvise\(0x[0-9a-f]+,\s*(\d+),")
    re_brk = re.compile(r"brk\(")
    for line in stderr.splitlines():
        if m := re_mmap.search(line):
            counts["mmap_anon"] += 1
            counts["mmap_anon_bytes"] += int(m.group(1))
        elif m := re_munmap.search(line):
            counts["munmap"] += 1
            counts["munmap_bytes"] += int(m.group(1))
        elif m := re_mremap.search(line):
            counts["mremap"] += 1
            counts["mremap_old_bytes"] += int(m.group(2))
            counts["mremap_new_bytes"] += int(m.group(3))
            if m.group(1) != m.group(4):
                counts["mremap_moved"] += 1
        elif m := re_madv.search(line):
            counts["madvise"] += 1
            counts["madvise_bytes"] += int(m.group(1))
        elif re_brk.search(line):
            counts["brk"] += 1
    return counts


def parse_cg(stderr: str) -> dict:
    def grab(pat: str) -> int:
        m = re.search(pat, stderr)
        return int(m.group(1).replace(",", "")) if m else 0
    return {
        "Ir": grab(r"I\s+refs:\s+([\d,]+)"),
        "Dr": grab(r"D\s+refs:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
        "Dw": grab(r"D\s+refs:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
        "D1mr": grab(r"D1\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
        "D1mw": grab(r"D1\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
        "DLmr": grab(r"LLd\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
        "DLmw": grab(r"LLd\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
        "Bc": grab(r"Branches:\s+([\d,]+)"),
        "Bcm": grab(r"Mispredicts:\s+([\d,]+)"),
    }


def run_cg_one(ll_flags: str, arm: str, mode: str, path: Path, threads: int, cb: int) -> dict:
    t_use = 1 if arm == "w5_direct_1t" else threads
    cmd = [
        "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
        *ll_flags.split(),
        str(BIN), "cg", arm, mode, str(path), str(t_use), str(cb),
    ]
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg(r.stderr)


def main() -> int:
    only = set(sys.argv[1:])

    if not only or "census" in only:
        print("=== 1. Exact W3-retained fresh census ===", flush=True)
        rows = []
        for label, fname, t, cb in CENSUS_CASES:
            p = CORP / fname
            rep = run_json_cmd([str(BIN), "census", label, str(p), str(t), str(cb)])
            rows.append(rep)
            ob = max(1, rep["out_bytes"])
            print(
                f"  {label:20s} out={ob/1e6:6.1f}MB ch={rep['chunks_kept']:3d} "
                f"tok_live={rep['tok_live_bytes']/1e6:5.1f}MB ({rep['tok_live_bytes']/ob:.2f}B/B) "
                f"tok_cap={rep['tok_cap_bytes']/1e6:5.1f}MB realloc~={rep['tok_vec_realloc_copy_est_bytes']/1e6:5.1f}MB "
                f"eager0={rep['out_eager_zero_bytes']/1e6:5.1f}MB "
                f"call={rep['call_total_ms']:6.1f}ms (p1={rep['pass1_ms']:5.1f} p2={rep['pass2_ms']:5.1f} drop_i={rep['drop_intermediates_ms']:4.1f}) "
                f"drop_o={rep['caller_drop_out_ms']:4.1f}ms minflt={rep['call_total_minflt']:6d} "
                f"peakRSS={rep['rss_peak_inside_call_kib']/1024:5.1f}MiB",
                flush=True,
            )
        (DATA / "census_w3_fresh.json").write_text(json.dumps(rows, indent=2) + "\n")

    if not only or "single" in only:
        print("=== 2. Isolated single-call fresh vs separate streaming ===", flush=True)
        out_rows = []
        for label, fname, t, cb, fresh_arms, stream_arms in SINGLE_CASES:
            p = CORP / fname
            ref_fnv = None
            for arm in fresh_arms:
                row = run_json_cmd([str(BIN), "single", arm, "fresh", str(p), str(t), str(cb)])
                row["label"] = label
                if ref_fnv is None:
                    ref_fnv = row["fnv"]
                assert row["fnv"] == ref_fnv, f"FNV mismatch on {label} {arm}: {row['fnv']} != {ref_fnv}"
                out_rows.append(row)
                print(
                    f"  [FRESH ] {label:20s} {arm:20s} call={row['call_ms']:6.1f}ms drop={row['drop_ms']:4.1f}ms "
                    f"minflt={row['call_minflt']:6d} HWM={row['hwm_after_call_kib']/1024:5.1f}MiB",
                    flush=True,
                )
            for arm in stream_arms:
                row = run_json_cmd([str(BIN), "single", arm, "stream", str(p), str(t), str(cb)])
                row["label"] = label
                out_rows.append(row)
                print(
                    f"  [STREAM] {label:20s} {arm:20s} call={row['call_ms']:6.1f}ms drop= 0.0ms "
                    f"minflt={row['call_minflt']:6d} HWM={row['hwm_after_call_kib']/1024:5.1f}MiB",
                    flush=True,
                )
        (DATA / "single_call_arms.json").write_text(json.dumps(out_rows, indent=2) + "\n")

    if not only or "strace" in only:
        print("=== 3. strace syscall audit (mmap/munmap/mremap/madvise) ===", flush=True)
        s_rows = []
        for label, arm, mode, fname, t, cb in STRACE_CASES:
            p = CORP / fname
            cmd = [
                "strace", "-f", "-e", "trace=mmap,munmap,mremap,madvise,brk",
                str(BIN), "single", arm, mode, str(p), str(t), str(cb),
            ]
            r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
            res = json.loads(r.stdout.strip().splitlines()[-1])
            sc = parse_strace_summary(r.stderr)
            rec = {"label": label, "arm": arm, "mode": mode, "threads": t, "chunk_bytes": cb,
                   "out_bytes": res["out_bytes"], "syscalls": sc}
            s_rows.append(rec)
            print(
                f"  {label:28s} mmap={sc['mmap_anon']:4d} ({sc['mmap_anon_bytes']/1e6:6.1f}MB) "
                f"munmap={sc['munmap']:4d} ({sc['munmap_bytes']/1e6:6.1f}MB) "
                f"mremap={sc['mremap']:4d} (moved={sc['mremap_moved']:3d}, new={sc['mremap_new_bytes']/1e6:6.1f}MB) "
                f"madv={sc['madvise']:3d}",
                flush=True,
            )
        (DATA / "strace_audit.json").write_text(json.dumps(s_rows, indent=2) + "\n")

    if not only or "cg" in only:
        print("=== 4. Cachegrind L2 / 2MiB-L3-share / 20MiB-L3 cliff ===", flush=True)
        cg_out = {}
        for label, fname, t, cb, arms in CG_CASES:
            p = CORP / fname
            cg_out[label] = {}
            for ll_name, ll_flags in CG_LL_CONFIGS.items():
                base = run_cg_one(ll_flags, "none", "fresh", p, t, cb)
                cg_out[label][ll_name] = {"none": base, "arms": {}}
                for arm in arms:
                    raw_c = run_cg_one(ll_flags, arm, "fresh", p, t, cb)
                    net = {k: max(0, raw_c[k] - base[k]) for k in raw_c}
                    cg_out[label][ll_name]["arms"][arm] = net
                    print(
                        f"  {label:16s} {ll_name:6s} {arm:20s} "
                        f"Ir={net['Ir']/1e6:6.1f}M Dr={net['Dr']/1e6:5.1f}M Dw={net['Dw']/1e6:5.1f}M "
                        f"DLmr={net['DLmr']*64/1e6:5.1f}MB DLmw={net['DLmw']*64/1e6:5.1f}MB "
                        f"LL_tot={(net['DLmr']+net['DLmw'])*64/1e6:5.1f}MB",
                        flush=True,
                    )
        (DATA / "cachegrind_cliff.json").write_text(json.dumps(cg_out, indent=2) + "\n")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Run deterministic Cachegrind matrix + objdump stats for all 5 Wave 4 Peer 5 arms."""
import json
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = "/tmp/w4-targets/huffman-chain-breaker/release/w4_huffman_chain_breaker"
CORP_DIR = os.environ.get("UPIGZ_CORPORA", ".")

ARMS = ["fast_bce_crc_1t", "v5a_ungated", "v5a_k8", "v5b", "v5c"]
SLICES = [
    ("cg_wd-16", "cg_wd-16.json.gz", 16706190),
    ("cg_source-8", "cg_source-8.tar.gz", 8388608),
    ("cg_binary-8", "cg_binary-8.tar.gz", 8388608),
    ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz", 8388608),
    ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz", 8388608),
    ("cg_heldout-logs-l1-8", "cg_heldout-logs-l1-8.tar.gz", 8388608),
]
CG_FLAGS = [
    "--tool=cachegrind",
    "--cache-sim=yes",
    "--branch-sim=yes",
    "--I1=32768,8,64",
    "--D1=32768,8,64",
    "--LL=16777216,16,64",
]

def parse_cg_file(path):
    events = None
    summary = None
    cur_fn = None
    by_fn = {}
    with open(path) as f:
        for line in f:
            if line.startswith("events: "):
                events = line.strip().split()[1:]
            elif line.startswith("summary: "):
                summary = [int(x) for x in line.strip().split()[1:]]
            elif line.startswith("fn="):
                cur_fn = line[3:].strip()
                if cur_fn not in by_fn:
                    by_fn[cur_fn] = [0] * len(events)
            elif line and line[0].isdigit() and cur_fn is not None:
                nums = [int(x) for x in line.split()]
                t = by_fn[cur_fn]
                for i in range(1, min(len(nums), len(events) + 1)):
                    t[i - 1] += nums[i]
    tot = dict(zip(events, summary))
    ir_i, bcm_i, d1mr_i, d1mw_i = events.index("Ir"), events.index("Bcm"), events.index("D1mr"), events.index("D1mw")
    body_stats = {"Ir": 0, "Bcm": 0, "D1mr": 0, "D1mw": 0}
    build_stats = {"Ir": 0, "Bcm": 0, "D1mr": 0, "D1mw": 0}
    crc_stats = {"Ir": 0, "Bcm": 0, "D1mr": 0, "D1mw": 0}
    for fn, v in by_fn.items():
        if "::body" in fn and ("fast_bce" in fn or "DecoderV5" in fn):
            body_stats["Ir"] += v[ir_i]
            body_stats["Bcm"] += v[bcm_i]
            body_stats["D1mr"] += v[d1mr_i]
            body_stats["D1mw"] += v[d1mw_i]
        elif "w4_huffman_chain_breaker::main" in fn or "build_slow" in fn or "build_lit" in fn or "build_dist" in fn or "dynamic_header" in fn or "tables" in fn:
            build_stats["Ir"] += v[ir_i]
            build_stats["Bcm"] += v[bcm_i]
            build_stats["D1mr"] += v[d1mr_i]
            build_stats["D1mw"] += v[d1mw_i]
        elif "crc32fast" in fn:
            crc_stats["Ir"] += v[ir_i]
            crc_stats["Bcm"] += v[bcm_i]
            crc_stats["D1mr"] += v[d1mr_i]
            crc_stats["D1mw"] += v[d1mw_i]
    return tot, body_stats, build_stats, crc_stats

def collect_objdump():
    nm_out = subprocess.check_output(["nm", "-C", BIN], text=True)
    targets = []
    for line in nm_out.splitlines():
        if any(k in line for k in (
            "fast_bce::Decoder>::body::<u8>",
            "DecoderV5a<false>>::body",
            "DecoderV5a<true>>::body",
            "DecoderV5b>::body",
            "DecoderV5c>::body",
            "build_slow",
        )):
            parts = line.split(None, 2)
            if len(parts) == 3 and parts[1] in ("t", "T"):
                targets.append((int(parts[0], 16), parts[2]))
    dis = subprocess.check_output(["objdump", "-d", "-M", "intel", "--demangle", BIN], text=True)
    stats = {}
    cur = None
    buf = []
    want = {name for _, name in targets}
    def flush(name, lines):
        if not name or not lines:
            return
        insns = 0
        panics = 0
        vmovdqu = 0
        bzhi = 0
        shrx = 0
        cmov = 0
        test_js = 0
        prev_test = False
        for l in lines:
            if "\t" not in l:
                continue
            insns += 1
            if "panic" in l or "core::slice::index" in l or "throw" in l:
                panics += 1
            if "vmovdqu" in l:
                vmovdqu += 1
            if "\tbzhi " in l:
                bzhi += 1
            if "\tshrx " in l:
                shrx += 1
            if "\tcmov" in l:
                cmov += 1
            if prev_test and "\tjs " in l:
                test_js += 1
            prev_test = ("\ttest " in l)
        stats[name] = {
            "insns": insns,
            "panics": panics,
            "vmovdqu": vmovdqu,
            "bzhi": bzhi,
            "shrx": shrx,
            "cmov": cmov,
            "test_js": test_js,
        }
    for line in dis.splitlines():
        m = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if m:
            flush(cur, buf)
            nm = m.group(1)
            cur = nm if nm in want else None
            buf = []
        elif cur is not None:
            buf.append(line)
    flush(cur, buf)
    return stats

def main():
    os.makedirs(os.path.join(ROOT, "data"), exist_ok=True)
    print("=== Collecting objdump stats ===")
    obj = collect_objdump()
    for nm, st in sorted(obj.items()):
        print(f"  {st['insns']:4d} insns | {st['panics']:2d} panics | {st['vmovdqu']:2d} vmovdqu | {st['bzhi']:2d} bzhi | {st['shrx']:2d} shrx | {st['cmov']:2d} cmov | {st['test_js']:2d} test/js | {nm}")
    with open(os.path.join(ROOT, "data/objdump_stats.json"), "w") as f:
        json.dump(obj, f, indent=2)

    print("\n=== Running deterministic Cachegrind matrix (6 slices x 5 arms) ===")
    matrix = {}
    for sname, fname, raw_b in SLICES:
        gz = os.path.join(CORP_DIR, fname)
        sdata = {"raw_bytes": raw_b, "arms": {}}
        base_tot = None
        print(f"\n--- {sname} (raw={raw_b:,}) ---")
        print(f"{'arm':<18} {'Ir/B':>6} {'dIr%':>7} {'D1m/B':>7} {'dD1m%':>7} {'DLm/B':>7} {'dDLm%':>7} {'Bcm/B':>7} {'dBcm%':>7} {'bodyIr/B':>9} {'bldIr/B':>8} {'bldBcm':>8}")
        for arm in ARMS:
            out_f = f"/tmp/cg_w4_{sname}_{arm}.out"
            subprocess.run(
                ["valgrind"] + CG_FLAGS + [f"--cachegrind-out-file={out_f}", BIN, "run", arm, gz, "1"],
                capture_output=True, text=True, check=True,
            )
            tot, body, bld, crc = parse_cg_file(out_f)
            sdata["arms"][arm] = {"total": tot, "body": body, "build_main": bld, "crc": crc}
            if base_tot is None:
                base_tot = tot
            d1m = tot["D1mr"] + tot["D1mw"]
            b_d1m = base_tot["D1mr"] + base_tot["D1mw"]
            dlm = tot["DLmr"] + tot["DLmw"]
            b_dlm = base_tot["DLmr"] + base_tot["DLmw"]
            print(
                f"{arm:<18} {tot['Ir']/raw_b:6.2f} {100*(tot['Ir']-base_tot['Ir'])/base_tot['Ir']:+6.2f}% "
                f"{d1m/raw_b:7.4f} {100*(d1m-b_d1m)/max(1,b_d1m):+6.2f}% "
                f"{dlm/raw_b:7.4f} {100*(dlm-b_dlm)/max(1,b_dlm):+6.2f}% "
                f"{tot['Bcm']/raw_b:7.4f} {100*(tot['Bcm']-base_tot['Bcm'])/max(1,base_tot['Bcm']):+6.2f}% "
                f"{body['Ir']/raw_b:9.2f} {bld['Ir']/raw_b:8.2f} {bld['Bcm']:8,}"
            )
        matrix[sname] = sdata
    out_p = os.path.join(ROOT, "data/cachegrind_matrix.json")
    with open(out_p, "w") as f:
        json.dump(matrix, f, indent=2)
    print(f"\nwrote {out_p}")

if __name__ == "__main__":
    main()

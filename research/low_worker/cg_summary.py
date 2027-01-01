#!/usr/bin/env python3
"""Run valgrind cachegrind and summarize top functions + totals."""

import json
import os
import re
import subprocess
import sys


def parse_cg_annotate(text: str, top_n: int = 18):
    totals = {}
    funcs = []
    in_table = False
    cols = []
    for line in text.splitlines():
        m = re.match(r"^\s*([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+(.+)$", line)
        if "PROGRAM TOTALS" in line:
            nums = [int(x.replace(",", "")) for x in re.findall(r"[\d,]+(?=\s|\(|$)", line.split("PROGRAM TOTALS")[0])]
            if len(nums) >= 13:
                keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
                totals = dict(zip(keys, nums[:13]))
            elif len(nums) >= 11:
                keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm"]
                totals = dict(zip(keys, nums[:11]))
            in_table = True
            continue
        if in_table and m:
            vals = [int(m.group(i).replace(",", "")) for i in range(1, 14)]
            name = m.group(14).strip()
            funcs.append({
                "name": name,
                "Ir": vals[0],
                "Dr": vals[3],
                "Dw": vals[6],
                "D1m": vals[4] + vals[7],
                "LLd": vals[5] + vals[8],
                "Bc": vals[9],
                "Bcm": vals[10],
            })
            if len(funcs) >= top_n:
                break
    if totals:
        totals["D1m"] = totals.get("D1mr", 0) + totals.get("D1mw", 0)
        totals["LLd"] = totals.get("DLmr", 0) + totals.get("DLmw", 0)
    return {"totals": totals, "top_funcs": funcs}


def run_cg(cg_out: str, cmd: list[str], top_n: int = 18):
    if os.path.exists(cg_out):
        os.remove(cg_out)
    subprocess.run(
        ["valgrind", "--tool=cachegrind", "--branch-sim=yes", "--cache-sim=yes",
         f"--cachegrind-out-file={cg_out}", "--"] + cmd,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True,
    )
    ann = subprocess.check_output(
        ["cg_annotate", "--auto=no", "--show-percs=no", cg_out],
        text=True,
    )
    return parse_cg_annotate(ann, top_n=top_n)


def main():
    cg_dir = sys.argv[1]
    out_json = sys.argv[2]
    corpus_dir = sys.argv[3]
    rival_dir = sys.argv[4]
    base_d = sys.argv[5]
    os.makedirs(cg_dir, exist_ok=True)
    results = {}
    targets = []
    for corpus in ("wd-256", "silesia"):
        cpath = os.path.join(corpus_dir, f"{corpus}.gz")
        targets.append((f"base-D:{corpus}:fresh:t1", [base_d, cpath, "1", "fresh", "time"]))
        targets.append((f"base-D:{corpus}:stream:t1", [base_d, cpath, "1", "stream", "time"]))
        targets.append((f"base-D:{corpus}:fresh:t2", [base_d, cpath, "2", "fresh", "time"]))
        targets.append((f"base-D:{corpus}:stream:t2", [base_d, cpath, "2", "stream", "time"]))
        targets.append((f"libdeflate:{corpus}:fresh:t1", [os.path.join(rival_dir, "api-libdeflate"), cpath, "1", "fresh", "time"]))
        targets.append((f"isa-l:{corpus}:stream:t1", [os.path.join(rival_dir, "api-isa-l"), cpath, "1", "stream", "time"]))
        targets.append((f"gzippy:{corpus}:stream:t1", [os.path.join(rival_dir, "api-gzippy"), cpath, "1", "stream", "time"]))
        targets.append((f"gzippy:{corpus}:fresh:t1", [os.path.join(rival_dir, "api-gzippy"), cpath, "1", "fresh", "time"]))
    for key, cmd in targets:
        cg_out = os.path.join(cg_dir, key.replace(":", "_") + ".cg")
        res = run_cg(cg_out, cmd, top_n=15)
        results[key] = res
        t = res["totals"]
        print(
            f"  {key}: Ir={t.get('Ir',0)/1e6:.1f}M Dr={t.get('Dr',0)/1e6:.1f}M "
            f"Dw={t.get('Dw',0)/1e6:.1f}M D1m={t.get('D1m',0)/1e6:.2f}M "
            f"LLd={t.get('LLd',0)/1e6:.2f}M Bc={t.get('Bc',0)/1e6:.1f}M Bcm={t.get('Bcm',0)/1e6:.2f}M",
            flush=True,
        )
    with open(out_json, "w") as f:
        json.dump(results, f, indent=2)
    print(f"Wrote {out_json}")


if __name__ == "__main__":
    main()

"""Project sampled dynamic paths on both ISAs and replay calibration-only memory/branch traffic."""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from .inputs import ROOT, guard, manifest, sha, write
from .observe import Probe, binary, compact, need

PATTERNS = {
    "m3_p1": "integration_candidate::m3a::tokens::TokenDecoder>::body_tokens",
    "m3_replay": "integration_candidate::m3a::tokens::replay_",
    "find3": "lut_finder::find_block_nibble_with_stored_fallback",
    "m0_p1": "fast_bce::Decoder>::body::<u16>",
    "m0_resolve": "resolve_m0::resolve_m0_fastskip_8x",
    "master": "child::fast::Decoder>::body::<u8>",
    "bce": "fast_bce::Decoder>::body::<u8>",
    "direct": "<child::Input>::direct::{closure#0}",
    "f5_p1": "highthread::tokens::TokenDecoder>::body_tokens::<false",
    "ht5_p1": "highthread::tokens::TokenDecoder>::body_tokens::<true",
    "ht5_tail": "highthread::tokens::TokenDecoder>::body_direct_u8",
    "ht5_replay": "highthread::tokens::replay_prefix",
    "dynamic": "repaired_finder::lut_find_block_nibble",
    "stored5": "repaired_finder::find_stored_block_bounded",
    "ht6_p1": "w6_retained::tokens::TokenDecoder>::body_tokens::<true",
    "ht6_tail": "w6_retained::tokens::TokenDecoder>::body_direct_u8",
    "ht6_replay": "w6_retained::tokens::replay_prefix",
    "stored6": "swar_finder::find_stored_block_swar",
    "header6": "swar_finder::scan_member_header_range",
    "f6_p1": "w6_retained::w3_tokens::TokenDecoder>::body_tokens",
    "f6_replay": "w6_retained::w3_tokens::replay_",
}
# Fresh dynamic text, high-entropy and low-entropy services. No registered data.
JOBS = [(name, route) for name in ("source-small", "cal5-index", "cal5-packets")
        for route in ("w3", "w5", "w6", "one")]


def build_fold(bins):
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline",
                    "--lib", "--manifest-path", str(ROOT / "projectors/Cargo.toml")], check=True)
    subprocess.run(["rustc", "-O", "--edition=2021", str(ROOT / "v5/trace.rs"), "--extern",
                    "projectors=" + str(ROOT / "projectors/target/release/libprojectors.rlib"),
                    "-o", str(bins / "fold")], check=True)


def build_chains(bins):
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline",
                    "--lib", "--manifest-path", str(ROOT / "projectors/Cargo.toml")], check=True)
    subprocess.run(["rustc", "-O", "--edition=2021", str(ROOT / "v5/chains.rs"), "--extern",
                    "projectors=" + str(ROOT / "projectors/target/release/libprojectors.rlib"),
                    "-o", str(bins / "chains")], check=True)


def ranges(exe):
    nm = subprocess.check_output(["nm", "-SnC", exe], text=True).splitlines()
    out = []
    for name, p in PATTERNS.items():
        matches = [l.split(maxsplit=3) for l in nm if p in l]
        need(len(matches) == 1, f"symbol {p} missing or not unique")
        a, n, _, _ = matches[0]
        out.append(f"{name} {int(a,16)} {int(a,16)+int(n,16)}")
    return "\n".join(out) + "\n"


def record(bins, data, name, route, dest, debug=None):
    need(name in guard(manifest()), "trace outside training")
    p = Probe(bins, data, name)
    cb = 0 if route == "one" else 65536
    # Never collect a wall clock here. Compare the probe result again after instrumentation.
    obs, _ = p.observe(route, cb)
    with tempfile.TemporaryDirectory() as td, p.command(route, cb) as cmd:
        sym = Path(td) / "ranges"
        sym.write_text(ranges(cmd[0]))
        out = Path(td) / "result"
        vg = ["valgrind", "--tool=lackey", "--trace-mem=yes", "--basic-counts=no",
              "--log-fd=2", "--quiet"]
        if debug:
            vg.append("--extra-debuginfo-path=" + str(debug))
        with out.open("wb") as f, subprocess.Popen(vg + cmd, stdout=f, stderr=subprocess.PIPE) as trace:
            folded = subprocess.run([bins / "fold", cmd[0], sym], stdin=trace.stderr,
                                    capture_output=True, text=True)
            trace.stderr.close()
            if folded.returncode:
                raise RuntimeError(folded.stderr)
            need(trace.wait() == 0, "Lackey failed")
        observed, _ = p.parse(out.read_text(), route, cb, 0)
        need(obs == observed, "trace changed semantics")
        dest.write_text(folded.stdout)


def disasm(exe):
    table = {}
    rows = subprocess.check_output(["objdump", "-dw", "--no-show-raw-insn", exe], text=True)
    for l in rows.splitlines():
        m = re.match(r"\s*([0-9a-f]+):\s+(.+)", l)
        if not m:
            continue
        asm = m[2].split("#")[0].strip()
        if re.match(r"^(?:data16 |cs |nop)", asm):
            asm = "nop"
        # MCA schedules an already-resolved path. Retain every branch instruction,
        # removing only symbolic / absolute targets which are not assembly operands.
        mnem = asm.split()[0]
        if re.match(r"^(?:j\w+|callq?)\s+[0-9a-f]+", asm):
            asm = mnem + " .Lend"
        table[int(m[1], 16)] = asm
    return table


def intel(exe):
    lines = subprocess.check_output(["objdump", "-dw", "--no-show-raw-insn", "-M", "intel", exe], text=True)
    out = {}
    for line in lines.splitlines():
        m = re.match(r"\s*([0-9a-f]+):\s+(.+)", line)
        if m:
            out[int(m[1], 16)] = m[1]+":\t"+m[2]
    return out


def dependencies(chain, instructions, seq, latency, cpu, width, rate):
    latency = iter(latency)
    load, rob = (4, 320) if cpu == "znver4" else (5, 112 if width == 2 else 224)
    rows = []
    for w in seq:
        rows.append(f"{len(w)} {load} {rob} {rate}")
        rows.extend(f"{next(latency)} {instructions[pc]}" for pc in w)
    result = subprocess.run([chain], input="\n".join(rows)+"\n", text=True, capture_output=True, check=True)
    records = [list(map(float, line.split())) for line in result.stdout.splitlines()]
    need(len(records) == len(seq) and all(len(r) == 6 and min(r) >= 0 for r in records), "chains")
    summary = dict(zip(("cycles", "interval", "steps", "addresses", "forwards", "failed_forwards"),
                       [round(sum(group), 4) for group in zip(*records)], strict=True))
    summary["cycles_by_window"] = [r[0] for r in records]
    return summary


def fit_mca(mca, table, seq, cpu, width, code, chain, fusions):
    src = []
    for j, w in enumerate(seq):
        src.append(f"# LLVM-MCA-BEGIN sample{j}")
        src.extend(table[pc].replace(".Lend", f".Lend{j}") for pc in w)
        src.extend((f".Lend{j}:", "# LLVM-MCA-END"))
    result = subprocess.run([mca, "-mtriple=x86_64", "-mcpu=" + cpu, "-dispatch=" + str(width),
                             "--iterations=1", "--noalias=true", "--instruction-info=true",
                             "--resource-pressure=false"], input="\n".join(src) + "\n", capture_output=True,
                            text=True)
    if result.returncode:
        raise ValueError("MCA failed: " + result.stderr[:700])
    rows = []
    for label in ("Instructions", "Total Cycles", "Total uOps", "Block RThroughput"):
        v = re.findall("^" + label + r":\s*([\d.]+)", result.stdout, re.MULTILINE)
        need(len(v) == len(seq), f"no MCA summary for {label}")
        rows.append([float(x) for x in v])
    need(all(v == len(w) for v, w in zip(rows[0], seq)), "MCA dropped instructions")
    latency = re.findall(r"^\s*\d+\s+(\d+)\s+[.\d-]+\s+", result.stdout, re.MULTILINE)
    need(len(latency) == sum(rows[0]), "missing operand latency")
    # The symbolic model dispatches instructions. Convert from model micro-ops
    # with the dynamic count of pairs eligible for macro-fusion.
    rate = width / (sum(rows[2])/sum(rows[0]) - fusions)
    path = dependencies(chain, code, seq, latency, cpu, width, rate)
    return {"instructions": sum(rows[0]), "cycles": sum(rows[1]), "uops": sum(rows[2]),
            "chain": path,
            "resource_cycles": round(sum(rows[3]), 1), "cycles_by_window": rows[1]}


def project(dest, table, mca, code, chain):
    lines = iter(dest.read_text().splitlines())
    summary = json.loads(next(lines))
    slide = int(next(lines).split()[1])
    need(summary["slide_ready"] and slide % 4096 == 0, "bad PIE slide")
    output = {}
    for line in lines:
        op, data = line.split(" ", 1)
        if op == "stage":
            name, ir, cand = data.split()
            rec = dict(ir=int(ir), eligible=int(cand), windows=[], branch=summary["by_stage"].get(name, {}))
            output[name] = rec
        elif op in ("vm", "smt", "i9"):
            rec[op] = json.loads(data)
        elif op == "window":
            rec["windows"].append(json.loads(data))
        else:
            raise ValueError(op)
    for name, rec in output.items():
        seq = rec.pop("windows")
        if not seq:
            continue
        rec["pc_digest"] = sha(compact(seq).encode())
        for key, cpu, width in [("zen", "znver4", 6), ("skl", "skylake", 4), ("sibling", "skylake", 2)]:
            rec[key] = fit_mca(mca, table, seq, cpu, width, code, chain,
                               rec["branch"].get("fused_pairs", 0)/rec["ir"])
    return {"slide": slide, "instructions": summary["insns_in_text"], "profiles": output}


def combine(bins, spool, mca, out, jobs=JOBS):
    exe = binary(bins, "default")
    result = dict(mca=subprocess.check_output([mca, "--version"], text=True).splitlines()[0],
                  valgrind=subprocess.check_output(["valgrind", "--version"], text=True).strip(),
                  kernel_sha256=sha(exe.read_bytes()), rows=[])
    table, code = disasm(exe), intel(exe)
    build_chains(bins)
    for name, route in jobs:
        need(name in guard(manifest()), "unexpected trace")
        print("project", name, route, flush=True)
        f = spool / f"{name}.{route}"
        result["rows"].append(dict(corpus=name, route=route, digest=sha(f.read_bytes()),
                                   **project(f, table, mca, code, bins / "chains")))
    write(out, result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("spool", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--debug", type=Path)
    parser.add_argument("--mca", default=shutil.which("llvm-mca-19") or "llvm-mca")
    parser.add_argument("--project-only", action="store_true")
    args = parser.parse_args()
    args.spool.mkdir(parents=True, exist_ok=True)
    if not args.project_only:
        build_fold(args.bins)
        for name, route in JOBS:
            print("record", name, route, flush=True)
            record(args.bins, args.data, name, route, args.spool / f"{name}.{route}", args.debug)
    combine(args.bins, args.spool, args.mca, args.out)

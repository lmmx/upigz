#!/usr/bin/env python3
"""CP3 deterministic evaluation suite for Wave 5 Low-Thread Composition (1T & 2T).

Runs:
1. objdump -d -C ISA/panic/SIMD audit (saved to data/objdump_stats.json).
2. Deterministic Valgrind Cachegrind matrix (I1=32K, D1=32K, LL=20M) across
   6 cg_* slices + heldout-small-1m + heldout-multimember + heldout-stored.
3. Deterministic Cachegrind f* sweep across {0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67}
   for both split_direct_2t_no6a and split_direct_2t_6a.
4. Deterministic prefix generation + Cachegrind B(2) sweep across
   {32K, 64K, 128K, 256K, 512K, 1M, 2M} (+ heldout-stored).
5. Indicative cloud VM shuffled paired A/B (round 0 dropped, log-GM + 95% t-CI)
   for main matrix, f* sweep, and B(2) sweep.

Never hardcodes /home/antigravity paths; reads UPIGZ_CORPORA and CARGO_TARGET_DIR.
"""

from __future__ import annotations

import csv
import gzip
import json
import math
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "."))
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "/tmp/w5-targets/lowthread-comp"))
BIN = TARGET / "release" / "upigz_w5_lowthread"

CG_ARGS = [
    "valgrind",
    "--tool=cachegrind",
    "--cache-sim=yes",
    "--branch-sim=yes",
    "--I1=32768,8,64",
    "--D1=32768,8,64",
    "--LL=20971520,20,64",
    "--cachegrind-out-file=/dev/null",
]

METRICS = ["Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw", "Bc", "Bcm"]

MANIFEST = {
    "cg_wd-16": ("cg_wd-16.json.gz", 16706190, 6),
    "cg_source-8": ("cg_source-8.tar.gz", 8388608, 6),
    "cg_binary-8": ("cg_binary-8.tar.gz", 8388608, 6),
    "cg_heldout-docs-8": ("cg_heldout-docs-8.tar.gz", 8388608, 6),
    "cg_heldout-elf-l9-8": ("cg_heldout-elf-l9-8.tar.gz", 8388608, 9),
    "cg_heldout-logs-l1-8": ("cg_heldout-logs-l1-8.tar.gz", 8388608, 1),
    "heldout-small-1m": ("heldout-small-1m.tar.gz", 1048576, 6),
    "heldout-multimember": ("heldout-multimember.gz", 2097154, 6),
    "heldout-stored": ("heldout-stored.gz", 4194304, 0),
}

B2_SOURCES = [
    ("wd-64", "wd-64.json.gz", 6),
    ("source-32", "source-32.tar.gz", 6),
    ("binary-32", "binary-32.tar.gz", 6),
    ("heldout-docs", "heldout-docs.tar.gz", 6),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 9),
    ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1),
]

B2_TARGETS = [
    ("0032K", 32 * 1024),
    ("0064K", 64 * 1024),
    ("0128K", 128 * 1024),
    ("0256K", 256 * 1024),
    ("0512K", 512 * 1024),
    ("1024K", 1024 * 1024),
    ("2048K", 2 * 1024 * 1024),
]

F_GRID = [0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67]


def parse_cg(stderr: str) -> dict[str, int]:
    def grab(pat: str) -> int:
        m = re.search(pat, stderr)
        if not m:
            raise RuntimeError(f"missing Cachegrind metric {pat!r}\n{stderr[-800:]}")
        return int(m.group(1).replace(",", ""))

    return {
        "Ir": grab(r"I\s+refs:\s+([0-9,]+)"),
        "Dr": grab(r"D\s+refs:\s+[0-9,]+\s+\(\s*([0-9,]+)\s+rd"),
        "Dw": grab(r"D\s+refs:\s+[0-9,]+\s+\(\s*[0-9,]+\s+rd\s+\+\s+([0-9,]+)\s+wr"),
        "D1mr": grab(r"D1\s+misses:\s+[0-9,]+\s+\(\s*([0-9,]+)\s+rd"),
        "D1mw": grab(r"D1\s+misses:\s+[0-9,]+\s+\(\s*[0-9,]+\s+rd\s+\+\s+([0-9,]+)\s+wr"),
        "DLmr": grab(r"LLd\s+misses:\s+[0-9,]+\s+\(\s*([0-9,]+)\s+rd"),
        "DLmw": grab(r"LLd\s+misses:\s+[0-9,]+\s+\(\s*[0-9,]+\s+rd\s+\+\s+([0-9,]+)\s+wr"),
        "Bc": grab(r"Branches:\s+([0-9,]+)"),
        "Bcm": grab(r"Mispredicts:\s+([0-9,]+)"),
    }


def run_cg(cmd: list[str]) -> dict[str, int]:
    p = subprocess.run(
        CG_ARGS + [str(BIN)] + cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=True,
    )
    return parse_cg(p.stderr)


def delta(row: dict[str, int], base: dict[str, int]) -> dict[str, int]:
    return {k: row[k] - base[k] for k in METRICS}


def modeled_1t_cycb(d: dict[str, int], raw: int) -> float:
    return (
        d["Ir"] / 2.6
        + 18.0 * d["Bcm"]
        + 12.0 * d["D1mr"]
        + 2.0 * d["D1mw"]
        + 180.0 * d["DLmr"]
        + 30.0 * d["DLmw"]
    ) / raw


def dram_bb(d: dict[str, int], raw: int) -> float:
    return 64.0 * (d["DLmr"] + d["DLmw"]) / raw


def collect_objdump() -> dict:
    p = subprocess.run(
        ["objdump", "-d", "-C", str(BIN)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=True,
    )
    funcs = {}
    cur_name = None
    cur_lines: list[str] = []
    hdr_re = re.compile(r"^[0-9a-f]+ <(.+)>:")
    for line in p.stdout.splitlines():
        m = hdr_re.match(line)
        if m:
            if cur_name is not None:
                funcs[cur_name] = cur_lines
            cur_name = m.group(1)
            cur_lines = []
        elif cur_name is not None:
            cur_lines.append(line)
    if cur_name is not None:
        funcs[cur_name] = cur_lines

    patterns = [
        "DirectDecoder::body_u8",
        "DirectDecoder::tables",
        "TokenDecoder::body_tokens",
        "TokenDecoder::body_direct_u8",
        "replay_prefix_bce_inner",
        "replay_prefix_bce_crc_stripe",
        "window_is_concrete_early_exit",
        "copy_overlap_l2",
        "body_tokens_only_slab",
        "replay_slab_bce_crc_sink_inner",
        "replay_slab_into_vec",
        "lut_find_block_nibble",
        "resolve_phi_valid",
    ]
    out = {}
    for pat in patterns:
        matches = [n for n in funcs if pat in n and "upigz_w5_lowthread" in n or (pat in ("lut_find_block_nibble", "resolve_phi_valid") and pat in n)]
        if not matches:
            matches = [n for n in funcs if pat in n]
        for sym in matches[:2]:
            lines = funcs[sym]
            insn_lines = [l for l in lines if re.match(r"^\s+[0-9a-f]+:", l)]
            text = "\n".join(insn_lines)
            out[sym] = {
                "insns": len(insn_lines),
                "panics": len(re.findall(r"call\s+.*panic", text)),
                "vmovdqu": len(re.findall(r"\bvmovdqu\b", text)),
                "vmovups": len(re.findall(r"\bvmovups\b", text)),
                "bzhi": len(re.findall(r"\bbzhi\b", text)),
                "shrx": len(re.findall(r"\bshrx\b", text)),
                "cmov": len(re.findall(r"\bcmov", text)),
                "memcpy": len(re.findall(r"call\s+.*memcpy", text)),
                "memset": len(re.findall(r"call\s+.*memset", text)),
                "calls": len(re.findall(r"\bcall\s+", text)),
            }
    (DATA / "objdump_stats.json").write_text(json.dumps(out, indent=2) + "\n")
    print(f"objdump: captured {len(out)} symbols")
    return out


def generate_b2_prefixes(out_dir: Path) -> list[tuple[str, str, str, int, int, Path]]:
    """Deterministically slice/compress prefixes hitting target compressed byte sizes."""
    out_dir.mkdir(parents=True, exist_ok=True)
    items = []
    for src_name, src_file, level in B2_SOURCES:
        raw = gzip.decompress((CORPORA / src_file).read_bytes())
        for label, target_gz in B2_TARGETS:
            out_path = out_dir / f"{src_name}__{label}.gz"
            if out_path.exists():
                gz_b = out_path.stat().st_size
                raw_b = len(gzip.decompress(out_path.read_bytes()))
                items.append((src_name, label, out_path.stem, gz_b, raw_b, out_path))
                continue
            # Binary search raw prefix length to hit `target_gz` compressed bytes.
            lo = min(len(raw), max(1024, target_gz // 2))
            hi = min(len(raw), target_gz * 10)
            best_blob = None
            best_raw_len = lo
            for _ in range(9):
                mid = (lo + hi) // 2
                blob = gzip.compress(raw[:mid], compresslevel=level, mtime=0)
                if best_blob is None or abs(len(blob) - target_gz) < abs(len(best_blob) - target_gz):
                    best_blob = blob
                    best_raw_len = mid
                if len(blob) < target_gz:
                    lo = mid + 1
                else:
                    hi = max(lo, mid - 1)
            assert best_blob is not None
            out_path.write_bytes(best_blob)
            items.append((src_name, label, out_path.stem, len(best_blob), best_raw_len, out_path))
    print(f"Generated {len(items)} deterministic B(2) prefix files in {out_dir}")
    return items


def t_crit_95(df: int) -> float:
    table = {
        1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
        6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
        11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145, 15: 2.131,
    }
    return table.get(df, 1.96)


def summarize_ab(csv_path: Path, ref_arm: str) -> dict:
    rows = list(csv.DictReader(csv_path.open()))
    # Drop round 0 (warmup).
    rows = [r for r in rows if int(r["round"]) >= 1]
    groups: dict[tuple[str, str], dict[tuple[str, int], float]] = {}
    meta: dict[tuple[str, str], int] = {}
    for r in rows:
        key = (r["mode"], r["corpus"])
        groups.setdefault(key, {})[(r["arm"], int(r["round"]))] = float(r["elapsed_ms"])
        meta[key] = int(r["raw_bytes"])
    summary = {}
    for (mode, corp), vals in sorted(groups.items()):
        raw = meta[(mode, corp)]
        arms = sorted({a for a, _ in vals})
        rounds = sorted({rnd for _, rnd in vals})
        s = {}
        for a in arms:
            ts = [vals[(a, rnd)] for rnd in rounds if (a, rnd) in vals]
            if not ts:
                continue
            lg = [math.log(t) for t in ts]
            gm_ms = math.exp(sum(lg) / len(lg))
            entry = {"gm_ms": round(gm_ms, 3), "gbs": round((raw / 1e9) / (gm_ms / 1e3), 3)}
            if a != ref_arm:
                pairs = [math.log(vals[(a, rnd)] / vals[(ref_arm, rnd)]) for rnd in rounds if (a, rnd) in vals and (ref_arm, rnd) in vals]
                if len(pairs) >= 2:
                    mu = sum(pairs) / len(pairs)
                    var = sum((x - mu) ** 2 for x in pairs) / (len(pairs) - 1)
                    se = math.sqrt(var / len(pairs))
                    tc = t_crit_95(len(pairs) - 1)
                    entry["ratio_vs_ref"] = round(math.exp(mu), 4)
                    entry["ci95"] = [round(math.exp(mu - tc * se), 4), round(math.exp(mu + tc * se), 4)]
            s[a] = entry
        summary[f"{mode}/{corp}"] = s
    return summary


def main() -> None:
    DATA.mkdir(parents=True, exist_ok=True)
    step = sys.argv[1] if len(sys.argv) > 1 else "all"

    if step in ("all", "objdump"):
        collect_objdump()

    if step in ("all", "cg"):
        stream_arms = [
            "direct_1t",
            "direct_1t_sr",
            "direct_1t_l4_128k",
            "direct_1t_prealloc",
            "split_direct_2t_no6a",
            "split_direct_2t_6a",
            "split_direct_2t_barrier",
            "decoupled_spsc_2t_16k",
            "decoupled_spsc_2t_64k",
            "m3a_lin_composed_2t",
        ]
        fresh_arms = [
            "direct_1t",
            "direct_1t_sr",
            "direct_1t_l4_192k",
            "split_direct_2t_no6a",
            "split_direct_2t_6a",
            "decoupled_spsc_2t_16k",
            "decoupled_spsc_2t_64k",
            "m3a_lin_composed_2t",
        ]
        matrix: dict[str, dict] = {"stream": {}, "fresh": {}}
        for corp, (_fn, raw_b, _lvl) in MANIFEST.items():
            print(f"[CG stream] {corp}", flush=True)
            base = run_cg(["cg", corp, "stream", "none"])
            c_out = {"raw_bytes": raw_b, "none": base, "arms": {}}
            for arm in stream_arms:
                # Skip slow m3a_lin_composed_2t on stored? No — run it for completeness (it's ~15s).
                raw_m = run_cg(["cg", corp, "stream", arm])
                dm = delta(raw_m, base)
                dm["modeled_1t_cycb"] = round(modeled_1t_cycb(dm, raw_b), 4)
                dm["dram_bb"] = round(dram_bb(dm, raw_b), 4)
                c_out["arms"][arm] = dm
                print(f"  {arm:24s} Ir/B={dm['Ir']/raw_b:6.3f} Bcm/B={dm['Bcm']/raw_b:6.4f} DLmw={dm['DLmw']:7d} DRAM={dm['dram_bb']:5.3f}", flush=True)
            matrix["stream"][corp] = c_out

            if corp in ("cg_wd-16", "cg_source-8", "cg_binary-8", "cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8", "heldout-small-1m", "heldout-multimember", "heldout-stored"):
                print(f"[CG fresh] {corp}", flush=True)
                base_f = run_cg(["cg", corp, "fresh", "none"])
                cf_out = {"raw_bytes": raw_b, "none": base_f, "arms": {}}
                for arm in fresh_arms:
                    raw_m = run_cg(["cg", corp, "fresh", arm])
                    dm = delta(raw_m, base_f)
                    dm["modeled_1t_cycb"] = round(modeled_1t_cycb(dm, raw_b), 4)
                    dm["dram_bb"] = round(dram_bb(dm, raw_b), 4)
                    cf_out["arms"][arm] = dm
                    print(f"  {arm:24s} Ir/B={dm['Ir']/raw_b:6.3f} Bcm/B={dm['Bcm']/raw_b:6.4f} DLmw={dm['DLmw']:7d} DRAM={dm['dram_bb']:5.3f}", flush=True)
                matrix["fresh"][corp] = cf_out

        (DATA / "cp3_cachegrind.json").write_text(json.dumps(matrix, indent=2) + "\n")
        print(f"Wrote {DATA / 'cp3_cachegrind.json'}")

    if step in ("all", "cg-f"):
        f_out = {}
        f_slices = ["cg_wd-16", "cg_source-8", "cg_binary-8", "cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8"]
        for corp in f_slices:
            raw_b = MANIFEST[corp][1]
            base = run_cg(["cg", corp, "stream", "none"])
            f_out[corp] = {"raw_bytes": raw_b, "no6a": {}, "with6a": {}}
            for arm_key, arm in [("no6a", "split_direct_2t_no6a"), ("with6a", "split_direct_2t_6a")]:
                for f in F_GRID:
                    m = run_cg(["cg-f", corp, "stream", arm, f"{f:.2f}"])
                    dm = delta(m, base)
                    dm["dram_bb"] = round(dram_bb(dm, raw_b), 4)
                    f_out[corp][arm_key][f"{f:.2f}"] = dm
            print(f"[CG f-sweep] {corp} done", flush=True)
        (DATA / "cp3_cg_f_sweep.json").write_text(json.dumps(f_out, indent=2) + "\n")
        print(f"Wrote {DATA / 'cp3_cg_f_sweep.json'}")

    if step in ("all", "cg-b2"):
        prefix_dir = Path(tempfile.gettempdir()) / "w5-b2-prefixes"
        items = generate_b2_prefixes(prefix_dir)
        b2_cg = {}
        for src_name, label, stem, gz_b, raw_b, path in items:
            if src_name not in ("wd-64", "source-32", "binary-32", "heldout-docs", "heldout-elf-l9", "heldout-logs-l1"):
                continue
            base = run_cg(["cg-b2", str(path), "stream", "none"])
            row = {"source": src_name, "label": label, "gz_bytes": gz_b, "raw_bytes": raw_b, "arms": {}}
            for arm in ("direct_1t", "split_direct_2t_no6a", "split_direct_2t_6a", "decoupled_spsc_2t_16k"):
                m = run_cg(["cg-b2", str(path), "stream", arm])
                dm = delta(m, base)
                dm["ir_per_b"] = round(dm["Ir"] / raw_b, 4)
                dm["dram_bb"] = round(dram_bb(dm, raw_b), 4)
                row["arms"][arm] = dm
            b2_cg[stem] = row
            print(f"[CG B(2)] {stem} gz={gz_b} d1={row['arms']['direct_1t']['ir_per_b']:.2f} sd={row['arms']['split_direct_2t_no6a']['ir_per_b']:.2f} sd6a={row['arms']['split_direct_2t_6a']['ir_per_b']:.2f} dec={row['arms']['decoupled_spsc_2t_16k']['ir_per_b']:.2f}", flush=True)
        (DATA / "cp3_cg_b2_sweep.json").write_text(json.dumps(b2_cg, indent=2) + "\n")
        print(f"Wrote {DATA / 'cp3_cg_b2_sweep.json'}")

    if step in ("all", "ab"):
        ab_csv = DATA / "cp3_bench_ab.csv"
        subprocess.run([str(BIN), "bench", "8", str(ab_csv)], check=True)
        summary = summarize_ab(ab_csv, "direct_1t")
        (DATA / "cp3_bench_summary.json").write_text(json.dumps(summary, indent=2) + "\n")

        f_csv = DATA / "cp3_sweep_f.csv"
        subprocess.run([str(BIN), "sweep-f", "6", str(f_csv)], check=True)

        prefix_dir = Path(tempfile.gettempdir()) / "w5-b2-prefixes"
        generate_b2_prefixes(prefix_dir)
        b2_csv = DATA / "cp3_sweep_b2.csv"
        subprocess.run([str(BIN), "sweep-b2", "6", str(prefix_dir), str(b2_csv)], check=True)


if __name__ == "__main__":
    main()

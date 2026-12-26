#!/usr/bin/env python3
"""CP1 price-first audit script for Wave 4 Decoupled Functional Pipeline.

Collects:
  1. Exact token statistics on calibration slices and full calibration corpora.
  2. objdump instruction/panic/vector/BMI2/cmov counts for CP1 hot kernels.
  3. Isolated Valgrind Cachegrind metrics per component on cg_wd-16, cg_source-8, cg_binary-8.
  4. Calibrated i9-10900K analytical cost table across slab sizes (16K / 64K / 128K cmds),
     Vec::push vs pre-sized slab writes, cross-core L2->L3->L2 coherence bytes,
     and max(T_parse, T_replay_crc) vs 1T direct_u8, 2T m3a_lin_composed, and 2T crc_offload.
"""
import json
import os
import re
import subprocess
import sys

BIN = os.environ.get(
    "W4_BIN",
    "/tmp/w4-targets/decoupled-pipeline/release/upigz_w4_decoupled_pipeline",
)
CORPORA = os.environ["UPIGZ_CORPORA"]
OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
os.makedirs(OUT_DIR, exist_ok=True)


def run_stats():
    targets = [
        ("cg_wd-16", "cg_wd-16.json.gz"),
        ("cg_source-8", "cg_source-8.tar.gz"),
        ("cg_binary-8", "cg_binary-8.tar.gz"),
        ("wd-64", "wd-64.json.gz"),
        ("source-32", "source-32.tar.gz"),
        ("binary-32", "binary-32.tar.gz"),
    ]
    res = {}
    for name, fname in targets:
        path = os.path.join(CORPORA, fname)
        out = subprocess.check_output([BIN, "stats", path], text=True).strip()
        d = json.loads(out)
        res[name] = d
        print(
            f"[stats] {name:<12} raw={d['raw_bytes']:>10,} ratio={d['ratio']:.3f} "
            f"blocks={d['blocks']:>4} stored={d['stored_blocks']} "
            f"lits/B={d['lits_per_raw']:.4f} cmds/B={d['cmds_per_raw']:.4f} "
            f"tokB/B={d['tok_bytes_per_raw']:.4f} avg_mlen={d['avg_match_len']:.2f} "
            f"avg_lrun={d['avg_lit_run']:.2f} blk/MiB={d['blocks_per_mib']:.1f}"
        )
    with open(os.path.join(OUT_DIR, "cp1_token_stats.json"), "w") as f:
        json.dump(res, f, indent=2)
    return res


def run_objdump():
    out = subprocess.check_output(
        ["objdump", "-d", "-C", "--no-show-raw-insn", BIN], text=True
    )
    want_substrs = [
        "body_tokens_only_vec",
        "body_tokens_only_slab",
        "TokensOnlyParser>::tables",
        "replay_slab_bce_crc",
        "fast_bce::Decoder>::body::<u8>",
        "fast_bce::Decoder>::decode",
        "body_tokens_fused_lin_bce",
        "replay_u8_fast_bce_direct_crc_stripe",
        "lut_find_block_nibble",
    ]
    cur_fn = None
    stats = {}
    re_hdr = re.compile(r"^[0-9a-f]+ <(.+)>:")
    for line in out.splitlines():
        m = re_hdr.match(line)
        if m:
            fn = m.group(1)
            cur_fn = fn if any(w in fn for w in want_substrs) else None
            if cur_fn and cur_fn not in stats:
                stats[cur_fn] = {
                    "insns": 0,
                    "panics": 0,
                    "vmovdqu": 0,
                    "bzhi": 0,
                    "shrx": 0,
                    "cmov": 0,
                    "branches": 0,
                }
            continue
        if cur_fn is None:
            continue
        s = line.strip()
        if not s or not re.match(r"^[0-9a-f]+:", s):
            continue
        parts = s.split("\t")
        if len(parts) < 2:
            continue
        insn = parts[-1].strip()
        mnem = insn.split()[0] if insn else ""
        st = stats[cur_fn]
        st["insns"] += 1
        if (
            "panic" in insn
            or "slice_index_fail" in insn
            or "slice_end_index_len_fail" in insn
            or "slice_start_index_len_fail" in insn
        ):
            st["panics"] += 1
        if "vmovdqu" in mnem:
            st["vmovdqu"] += 1
        if "bzhi" in mnem:
            st["bzhi"] += 1
        if "shrx" in mnem:
            st["shrx"] += 1
        if mnem.startswith("cmov"):
            st["cmov"] += 1
        if mnem.startswith("j") and mnem != "jmp":
            st["branches"] += 1

    print("\n[objdump] Hot kernel instruction audit:")
    for fn, st in sorted(stats.items(), key=lambda kv: -kv[1]["insns"]):
        short = fn.split("::")[-1]
        if len(fn) > 85:
            short = "..." + fn[-82:]
        else:
            short = fn
        print(
            f"  {st['insns']:>4} insns | {st['panics']:>2} panics | "
            f"{st['vmovdqu']:>2} vmovdqu | {st['bzhi']:>2} bzhi | "
            f"{st['shrx']:>2} shrx | {st['cmov']:>2} cmov | "
            f"{st['branches']:>3} jcc | {short}"
        )
    with open(os.path.join(OUT_DIR, "cp1_objdump.json"), "w") as f:
        json.dump(stats, f, indent=2)
    return stats


def parse_cg_stderr(text):
    def grab(pat):
        m = re.search(pat, text)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(pat):
        m = re.search(pat, text)
        if not m:
            return (0, 0, 0)
        return (
            int(m.group(1).replace(",", "")),
            int(m.group(2).replace(",", "")),
            int(m.group(3).replace(",", "")),
        )

    ir = grab(r"I refs:\s+([\d,]+)")
    d_tot, d_rd, d_wr = grab_pair(r"D refs:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    d1_tot, d1_rd, d1_wr = grab_pair(r"D1\s+misses:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    ll_tot, ll_rd, ll_wr = grab_pair(r"LLd misses:\s+([\d,]+)\s+\(\s*([\d,]+) rd\s+\+\s*([\d,]+) wr\)")
    bc = grab(r"Branches:\s+([\d,]+)")
    bcm = grab(r"Mispredicts:\s+([\d,]+)")
    return {
        "Ir": ir,
        "Dr": d_rd,
        "Dw": d_wr,
        "D1mr": d1_rd,
        "D1mw": d1_wr,
        "DLmr": ll_rd,
        "DLmw": ll_wr,
        "Bc": bc,
        "Bcm": bcm,
    }


def run_cg(mode, path):
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
        BIN,
        "cp1_cg",
        mode,
        path,
    ]
    p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg_stderr(p.stderr)


def sub_cg(a, b):
    return {k: a[k] - b[k] for k in a}


def run_cachegrind(token_stats):
    slices = [
        ("cg_wd-16", "cg_wd-16.json.gz"),
        ("cg_source-8", "cg_source-8.tar.gz"),
        ("cg_binary-8", "cg_binary-8.tar.gz"),
    ]
    modes = [
        "none",
        "direct_u8",
        "direct_u8_crc",
        "direct_u8_prep",
        "crc_only",
        "parse_vec",
        "parse_slab_16k",
        "parse_slab_64k",
        "parse_slab_128k",
        "replay_prep_16k",
        "replay_16k",
        "replay_prep_64k",
        "replay_64k",
        "replay_prep_128k",
        "replay_128k",
        "m3a_finder",
        "m3a_p1",
        "m3a_p2_prep",
        "m3a_p2",
    ]
    raw_cg = {}
    deltas = {}
    for name, fname in slices:
        path = os.path.join(CORPORA, fname)
        raw_bytes = token_stats[name]["raw_bytes"]
        raw_cg[name] = {}
        print(f"\n[cachegrind] {name} (raw={raw_bytes:,} B)")
        for m in modes:
            r = run_cg(m, path)
            raw_cg[name][m] = r
            sys.stdout.write(f"  {m:<16} Ir={r['Ir']:>11,} D1mr={r['D1mr']:>9,} Bcm={r['Bcm']:>9,}\n")
            sys.stdout.flush()

        n0 = raw_cg[name]["none"]
        d = {
            "direct_u8": sub_cg(raw_cg[name]["direct_u8"], n0),
            "direct_u8_crc": sub_cg(raw_cg[name]["direct_u8_crc"], n0),
            "crc_only": sub_cg(raw_cg[name]["crc_only"], raw_cg[name]["direct_u8_prep"]),
            "parse_vec": sub_cg(raw_cg[name]["parse_vec"], n0),
            "parse_slab_16k": sub_cg(raw_cg[name]["parse_slab_16k"], n0),
            "parse_slab_64k": sub_cg(raw_cg[name]["parse_slab_64k"], n0),
            "parse_slab_128k": sub_cg(raw_cg[name]["parse_slab_128k"], n0),
            "replay_16k": sub_cg(raw_cg[name]["replay_16k"], raw_cg[name]["replay_prep_16k"]),
            "replay_64k": sub_cg(raw_cg[name]["replay_64k"], raw_cg[name]["replay_prep_64k"]),
            "replay_128k": sub_cg(raw_cg[name]["replay_128k"], raw_cg[name]["replay_prep_128k"]),
            "m3a_finder": sub_cg(raw_cg[name]["m3a_finder"], n0),
            "m3a_p1": sub_cg(raw_cg[name]["m3a_p1"], n0),
            "m3a_p2": sub_cg(raw_cg[name]["m3a_p2"], raw_cg[name]["m3a_p2_prep"]),
        }
        deltas[name] = d

    with open(os.path.join(OUT_DIR, "cp1_cachegrind_raw.json"), "w") as f:
        json.dump(raw_cg, f, indent=2)
    with open(os.path.join(OUT_DIR, "cp1_cachegrind_deltas.json"), "w") as f:
        json.dump(deltas, f, indent=2)
    return deltas


def main():
    step = sys.argv[1] if len(sys.argv) > 1 else "all"
    if step in ("all", "stats"):
        ts = run_stats()
    else:
        ts = json.load(open(os.path.join(OUT_DIR, "cp1_token_stats.json")))
    if step in ("all", "objdump"):
        run_objdump()
    if step in ("all", "cg"):
        run_cachegrind(ts)


if __name__ == "__main__":
    main()

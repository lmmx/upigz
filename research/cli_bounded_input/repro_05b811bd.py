#!/usr/bin/env python3
"""Reproduce all reviewed failures of research/0-1-5-cli-delivery@05b811bd
against upigz 0.1.6 (and verify v0.1.6 + 05b811bd merges without conflict
while silently bypassing #98 room.rs).
"""

import base64
import gzip
import hashlib
import json
import os
import random
import struct
import subprocess
import time
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

S = Path("/tmp/upigz-cli-016")
CORPUS = S / "corpus"
BIN = S / "bin"
WIT = S / "witness"
WIT.mkdir(parents=True, exist_ok=True)

BASE = str(BIN / "upigz-base-D")
CAND = str(BIN / "upigz-05b811bd")
MERGED = str(BIN / "upigz-016-plus-05b811bd")


def sha12(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()[:12]


def run_cli(exe: str, args: list[str], env_extra=None, shell_cmd=None):
    env = dict(os.environ)
    if env_extra:
        env.update(env_extra)
    if shell_cmd is not None:
        p = subprocess.run(["bash", "-c", shell_cmd], capture_output=True, env=env)
    else:
        p = subprocess.run([exe, *args], capture_output=True, env=env)
    return {
        "rc": p.returncode,
        "out_len": len(p.stdout),
        "out_sha12": sha12(p.stdout),
        "out_crc": zlib.crc32(p.stdout) & 0xFFFFFFFF,
        "stderr": p.stderr.decode("utf-8", errors="replace").strip(),
    }


def member(body: bytes, raw: bytes) -> bytes:
    return (
        b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xff"
        + body
        + struct.pack("<II", zlib.crc32(raw) & 0xFFFFFFFF, len(raw) & 0xFFFFFFFF)
    )


def build_fixed_block(raw: bytes) -> bytes:
    """Single BFINAL=1, BTYPE=01 (fixed Huffman) block of literals > 2 MiB."""
    rev = [None] * 256
    for s in range(256):
        code, n = (0x30 + s, 8) if s < 144 else (0x190 + s - 144, 9)
        rev[s] = (int(bin(code)[2:].zfill(n)[::-1], 2), n)
    out = bytearray()
    bb = 3  # BFINAL=1, BTYPE=1 -> bits 1,1,0
    bc = 3
    for b in raw:
        v, n = rev[b]
        bb |= v << bc
        bc += n
        while bc >= 8:
            out.append(bb & 0xFF)
            bb >>= 8
            bc -= 8
    # EOB symbol 256: 7-bit code 0000000
    bc += 7
    while bc > 0:
        out.append(bb & 0xFF)
        bb >>= 8
        bc -= 8
    return bytes(out)


def build_dynamic_long_block(raw: bytes) -> bytes:
    """Single BFINAL=1, BTYPE=10 (dynamic Huffman) block with flat 8-bit literal codes."""
    # All 257 literal/EOB symbols: actually use 256 9-bit + 1 8-bit? No, simpler:
    # 256 literals at 8 bits (sum = 1.0) leaves nothing for EOB; so:
    # syms 0..=254 (255 syms) at 8 bits (255/256), sym 255 & 256 (EOB) at 9 bits (2/512 = 1/256).
    # Total Kraft sum = 255/256 + 2/512 = 1.0!
    lit_lens = [8] * 255 + [9, 9]
    # Distance code: 1 symbol of length 1 (complete? No, 1/2. Two symbols of length 1 -> 1.0).
    dist_lens = [1, 1]

    def canonical_codes(lens):
        max_len = max(lens)
        bl_count = [0] * (max_len + 1)
        for l in lens:
            if l:
                bl_count[l] += 1
        code = 0
        next_code = [0] * (max_len + 1)
        for bits in range(1, max_len + 1):
            code = (code + bl_count[bits - 1]) << 1
            next_code[bits] = code
        codes = {}
        for sym, l in enumerate(lens):
            if l:
                c = next_code[l]
                next_code[l] += 1
                rev = int(bin(c)[2:].zfill(l)[::-1], 2)
                codes[sym] = (rev, l)
        return codes

    # Precode: we only need code lengths 1, 8, 9 (all 3 symbols, wait: Kraft sum with 3 syms:
    # lengths 1, 2, 2 -> 1/2 + 1/4 + 1/4 = 1.0!).
    # Precode symbols: 8->1b(0), 9->2b(10->rev 01), 1->2b(11->rev 11).
    # Precode order: [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]
    # Last nonzero is index 17 (sym 1), so hclen = 18 (encode hclen - 4 = 14).
    pre_order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]
    pre_lens_map = {8: 1, 9: 2, 1: 2}
    pre_lens = [pre_lens_map.get(s, 0) for s in pre_order]
    pre_codes = canonical_codes([pre_lens_map.get(s, 0) for s in range(19)])
    lit_codes = canonical_codes(lit_lens)

    out = bytearray()
    bb = 0
    bc = 0

    def put(val, nbits):
        nonlocal bb, bc
        bb |= val << bc
        bc += nbits
        while bc >= 8:
            out.append(bb & 0xFF)
            bb >>= 8
            bc -= 8

    put(1, 1)  # BFINAL = 1
    put(2, 2)  # BTYPE = 2 (dynamic)
    put(len(lit_lens) - 257, 5)  # HLIT = 0 (257)
    put(len(dist_lens) - 1, 5)  # HDIST = 1 (2)
    put(18 - 4, 4)  # HCLEN = 14 (18)
    for l in pre_lens[:18]:
        put(l, 3)
    for l in lit_lens + dist_lens:
        v, n = pre_codes[l]
        put(v, n)
    for b in raw:
        v, n = lit_codes[b]
        put(v, n)
    v, n = lit_codes[256]  # EOB
    put(v, n)
    if bc > 0:
        out.append(bb & 0xFF)
    return bytes(out)


def build_stored_pad_witness() -> tuple[Path, bytes]:
    """Craft a valid multi-block gzip stream where a stored block starts inside a chunk
    and its payload ends inside [chunk + lookahead, chunk + lookahead + 16), plus
    a random incompressible stream with many 65535B stored blocks.
    """
    rng = random.Random(5)
    # 1) Crafted stored-block boundary witness (~6 MiB incompressible stored blocks)
    # With chunk=1 MiB, lookahead=192 KiB (clamp(chunk/4, 64K, 192K)):
    # Place stored blocks of 65535 B so total hits multiple chunk boundaries.
    raw = rng.randbytes(4_500_000)
    # Make sure there is a valid dynamic block near 0 so finder splits, then stored blocks.
    c = zlib.compressobj(0, zlib.DEFLATED, -15)
    stored_body = c.compress(raw) + c.flush()
    gz = member(stored_body, raw)
    p = WIT / "stored_boundary.gz"
    p.write_bytes(gz)
    return p, raw


def build_crafted_stored_exact_pad() -> tuple[Path, bytes]:
    """Deterministically trigger 05b811bd's zeroed-PAD read on a stored block.
    At chunk=256 KiB (10T/20T default, or --chunk-kib 256):
      lookahead = (256 KiB / 4).clamp(64 KiB, 192 KiB) = 65536 bytes.
      A max stored block is 5 + 65535 = 65540 bytes > 65536!
      For k=0 (iv_start=10), iv_end = 10 + 262144 = 262154, buf_end = 327690.
      A 65535B stored block starting at byte 262153 (< iv_end) ends at byte 327693 = buf_end + 3!
      tokens.rs::read_stored checks `end <= b.inp.len()` (which includes PAD=16),
      so 05b811bd silently reads 3 zero bytes instead of the file's real bytes!"""
    rng = random.Random(42)
    chunks_raw = []
    body = bytearray()

    def add_stored(data: bytes, bfinal: bool):
        body.append(1 if bfinal else 0)
        n = len(data)
        body.extend(struct.pack("<HH", n, (~n) & 0xFFFF))
        body.extend(data)
        chunks_raw.append(data)

    # First 3 stored blocks of 65535B: 3 * 65540 = 196620 bytes (file offset 196630).
    for _ in range(3):
        add_stored(rng.randbytes(65535), False)
    # Pad up to file offset 262153 (body len = 262143) with one stored block:
    # Remaining = 262143 - 196620 = 65523 => header 5B + payload 65518B.
    add_stored(rng.randbytes(65518), False)
    assert 10 + len(body) == 262153  # iv_end - 1!
    # Now emit the 65535B stored block whose last 3 bytes (non-zero 0xAB) sit at [buf_end..buf_end+3]!
    add_stored(b"\xab" * 65535, False)
    assert 10 + len(body) == 327693  # buf_end + 3 (inside PAD=16!)
    # Extend past 6 MiB so default 10T/20T select chunk=256 KiB.
    for _ in range(100):
        add_stored(rng.randbytes(65535), False)
    add_stored(b"END!", True)
    raw = b"".join(chunks_raw)
    gz = member(bytes(body), raw)
    p = WIT / "stored_exact_pad.gz"
    p.write_bytes(gz)
    return p, raw


def build_stored_mix_28m() -> tuple[Path, bytes]:
    """Same pattern as research/candidate_review/stored.py (mixed random + Silesia)."""
    rng = random.Random(5)
    s_raw = gzip.open(CORPUS / "silesia.gz", "rb").read(20_000_000)
    mix = b"".join(rng.randbytes(700_000) + s_raw[i * 700_000 : (i + 1) * 700_000] for i in range(28))
    gz = gzip.compress(mix, 6, mtime=0)
    p = WIT / "stored_mix.gz"
    p.write_bytes(gz)
    return p, mix


def measure_rchar(exe: str, args: list[str]) -> dict:
    """Measure bytes read using strace (or LD_PRELOAD fallback)."""
    t0 = time.perf_counter()
    if subprocess.run(["which", "strace"], capture_output=True).returncode == 0:
        p = subprocess.run(
            ["strace", "-f", "-e", "trace=read,pread64", "-o", str(WIT / "strace.tmp"), exe, *args],
            capture_output=True,
        )
        dt_ms = (time.perf_counter() - t0) * 1000.0
        total = 0
        for line in (WIT / "strace.tmp").read_text(errors="replace").splitlines():
            if " = " in line:
                rhs = line.rsplit(" = ", 1)[1].split()[0]
                if rhs.isdigit():
                    total += int(rhs)
        return {
            "rc": p.returncode,
            "out_len": len(p.stdout),
            "out_sha12": sha12(p.stdout),
            "bytes_read": total,
            "wall_ms": round(dt_ms, 2),
        }
    # Fallback: compile a tiny LD_PRELOAD read/pread64 byte counter
    cnt_c = WIT / "cnt.c"
    cnt_so = WIT / "cnt.so"
    if not cnt_so.exists():
        cnt_c.write_text(
            '#define _GNU_SOURCE\n'
            '#include <dlfcn.h>\n'
            '#include <unistd.h>\n'
            '#include <stdatomic.h>\n'
            '#include <stdio.h>\n'
            '#include <stdlib.h>\n'
            'static atomic_ullong tot = 0;\n'
            'ssize_t read(int fd, void* b, size_t c) {\n'
            '  static ssize_t (*r)(int, void*, size_t);\n'
            '  if (!r) r = dlsym(RTLD_NEXT, "read");\n'
            '  ssize_t n = r(fd, b, c);\n'
            '  if (n > 0) atomic_fetch_add(&tot, (unsigned long long)n);\n'
            '  return n;\n'
            '}\n'
            'ssize_t pread64(int fd, void* b, size_t c, off64_t o) {\n'
            '  static ssize_t (*r)(int, void*, size_t, off64_t);\n'
            '  if (!r) r = dlsym(RTLD_NEXT, "pread64");\n'
            '  ssize_t n = r(fd, b, c, o);\n'
            '  if (n > 0) atomic_fetch_add(&tot, (unsigned long long)n);\n'
            '  return n;\n'
            '}\n'
            '__attribute__((destructor)) static void dump(void) {\n'
            '  const char* out = getenv("CNT_OUT");\n'
            '  if (out) { FILE* f = fopen(out, "w"); if (f) { fprintf(f, "%llu\\n", (unsigned long long)atomic_load(&tot)); fclose(f); } }\n'
            '}\n'
        )
        subprocess.run(["gcc", "-shared", "-fPIC", "-O2", str(cnt_c), "-ldl", "-o", str(cnt_so)], check=True)
    out_f = WIT / "cnt.out"
    out_f.unlink(missing_ok=True)
    env = {**os.environ, "LD_PRELOAD": str(cnt_so), "CNT_OUT": str(out_f)}
    t0 = time.perf_counter()
    p = subprocess.run([exe, *args], capture_output=True, env=env)
    dt_ms = (time.perf_counter() - t0) * 1000.0
    bread = int(out_f.read_text().strip()) if out_f.exists() else -1
    return {
        "rc": p.returncode,
        "out_len": len(p.stdout),
        "out_sha12": sha12(p.stdout),
        "bytes_read": bread,
        "wall_ms": round(dt_ms, 2),
    }


def main():
    report = {"created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "failures": {}}

    # --- F1: Valid long-block after small member (silent wrong output / duplicate writes) ---
    rng = random.Random(1)
    small_raw = b"hi\n"
    small_gz = gzip.compress(small_raw, mtime=0)
    fixed_raw = base64.b64encode(rng.randbytes(3_000_000))[:3_000_000]
    fixed_gz = small_gz + member(build_fixed_block(fixed_raw), fixed_raw)
    fixed_path = WIT / "fixed.gz"
    fixed_path.write_bytes(fixed_gz)
    # Sanity check against Python gzip
    assert gzip.decompress(fixed_gz) == small_raw + fixed_raw

    dyn_raw = rng.randbytes(2_200_000)
    dyn_gz = small_gz + member(build_dynamic_long_block(dyn_raw), dyn_raw)
    dyn_path = WIT / "dyn_long.gz"
    dyn_path.write_bytes(dyn_gz)
    assert gzip.decompress(dyn_gz) == small_raw + dyn_raw

    f1 = {}
    for name, path in [("fixed_long_block", fixed_path), ("dynamic_long_block", dyn_path)]:
        f1[name] = {}
        for t in (2, 4, 10):
            b = run_cli(BASE, ["-p", str(t), str(path)])
            c = run_cli(CAND, ["-p", str(t), str(path)])
            f1[name][f"t{t}"] = {"base_016": b, "cand_05b811bd": c, "mismatch": b != c}
            print(f"F1 {name} t{t}: mismatch={b!=c} base=({b['rc']},{b['out_len']}) cand=({c['rc']},{c['out_len']},{c['stderr'][:60]})", flush=True)
    report["failures"]["F1_long_block_duplicate_write"] = f1

    # --- F2: Stored-block PAD overrun ---
    p_exact, raw_exact = build_crafted_stored_exact_pad()
    assert gzip.decompress(p_exact.read_bytes()) == raw_exact
    p_mix, raw_mix = build_stored_mix_28m()
    assert gzip.decompress(p_mix.read_bytes()) == raw_mix

    f2 = {}
    for name, path in [("stored_exact_pad", p_exact), ("stored_mix_28m", p_mix)]:
        f2[name] = {}
        for t in (2, 4, 10, 20):
            b = run_cli(BASE, ["-p", str(t), str(path)])
            c = run_cli(CAND, ["-p", str(t), str(path)])
            f2[name][f"t{t}"] = {"base_016": b, "cand_05b811bd": c, "mismatch": b != c}
            print(f"F2 {name} t{t}: mismatch={b!=c} base=({b['rc']},{b['out_crc']:#x}) cand=({c['rc']},{c['out_crc']:#x},{c['stderr'][:60]})", flush=True)
    # Also test exact pad with --chunk-kib 256 at 4T
    b = run_cli(BASE, ["-p", "4", "--chunk-kib", "256", str(p_exact)])
    c = run_cli(CAND, ["-p", "4", "--chunk-kib", "256", str(p_exact)])
    f2["stored_exact_pad"]["t4_c256k"] = {"base_016": b, "cand_05b811bd": c, "mismatch": b != c}
    print(f"F2 stored_exact_pad t4_c256k: mismatch={b!=c} base=({b['rc']},{b['out_crc']:#x}) cand=({c['rc']},{c['out_crc']:#x},{c['stderr'][:60]})", flush=True)
    report["failures"]["F2_stored_block_pad_overrun"] = f2

    # --- F3: 64 KiB BGZF read amplification ---
    m64k = str(CORPUS / "m64k.gz")
    m64k_size = os.path.getsize(m64k)
    r_base = measure_rchar(BASE, ["-p", "4", m64k])
    r_cand = measure_rchar(CAND, ["-p", "4", m64k])
    f3 = {
        "file_bytes": m64k_size,
        "base_016": r_base,
        "cand_05b811bd": r_cand,
        "read_amp_ratio": round(r_cand["bytes_read"] / max(1, r_base["bytes_read"]), 2),
    }
    print(f"F3 m64k t4: file={m64k_size:,} base_read={r_base['bytes_read']:,} ({r_base['wall_ms']}ms) cand_read={r_cand['bytes_read']:,} ({r_cand['wall_ms']}ms) amp={f3['read_amp_ratio']}x", flush=True)
    report["failures"]["F3_bgzf_read_amplification"] = f3

    # --- F4: File changes between reads, shared offset, error order ---
    f4 = {}
    bin_gz = (CORPUS / "binary.tar.gz").read_bytes()
    src_gz = (CORPUS / "source.tar.gz").read_bytes()

    # F4a: grow during read (append second member)
    grow_f = WIT / "grow.gz"
    add_f = WIT / "add.gz"
    grow_f.write_bytes(bin_gz)
    add_f.write_bytes(src_gz)
    b_two = run_cli(BASE, ["-p", "4", str(WIT / "two_expected.gz")] if False else ["-p", "4"], shell_cmd=f"{BASE} -p 4 <(cat {CORPUS}/binary.tar.gz {CORPUS}/source.tar.gz)")
    c_grow = run_cli(CAND, ["-p", "4", str(grow_f)], env_extra={"LD_PRELOAD": str(BIN / "grow.so"), "F": str(grow_f), "ACT": "grow", "ADD": str(add_f)})
    f4["grow_append_member"] = {
        "expected_len_if_grown": b_two["out_len"],
        "member1_only_len": len(gzip.decompress(bin_gz)),
        "cand_05b811bd": c_grow,
        "file_len_after": grow_f.stat().st_size,
        "dropped_appended_member": c_grow["rc"] == 0 and c_grow["out_len"] == len(gzip.decompress(bin_gz)),
    }
    print(f"F4a grow: expected_both={b_two['out_len']} m1_only={len(gzip.decompress(bin_gz))} cand=({c_grow['rc']},{c_grow['out_len']}) dropped={f4['grow_append_member']['dropped_appended_member']}", flush=True)

    # F4b: truncate during read
    cut_f = WIT / "cut.gz"
    cut_f.write_bytes(bin_gz)
    c_cut = run_cli(CAND, ["-p", "4", str(cut_f)], env_extra={"LD_PRELOAD": str(BIN / "grow.so"), "F": str(cut_f), "ACT": "cut"})
    b_cut_after = run_cli(BASE, ["-p", "4", str(cut_f)])
    f4["cut_truncate_during_read"] = {
        "base_016_on_truncated": b_cut_after,
        "cand_05b811bd_during_cut": c_cut,
        "error_mismatch": b_cut_after["stderr"] != c_cut["stderr"],
    }
    print(f"F4b cut: base_err={b_cut_after['stderr']!r} cand_err={c_cut['stderr']!r}", flush=True)

    # F4c: shared file position (/dev/stdin as dup(0), macOS/BSD semantics)
    two_bin = WIT / "two.bin"
    two_bin.write_bytes(src_gz + bin_gz)
    pre_bin = WIT / "pre.bin"
    pre_bin.write_bytes(b"junkjunk" + bin_gz)
    inj_env = f"LD_PRELOAD={BIN}/inj.so DUPSTDIN=1"
    f4["shared_position"] = {}
    for label, cmd_tpl in [
        ("after_junk", f"(head -c 8 >/dev/null; {inj_env} X -c -p4 /dev/stdin) < {pre_bin}"),
        ("after_member1", f"(head -c {len(src_gz)} >/dev/null; {inj_env} X -c -p4 /dev/stdin) < {two_bin}"),
        ("named_twice", f"{inj_env} X -c -p4 /dev/stdin /dev/stdin < {two_bin}"),
    ]:
        b = run_cli(BASE, [], shell_cmd=cmd_tpl.replace("X", BASE))
        c = run_cli(CAND, [], shell_cmd=cmd_tpl.replace("X", CAND))
        f4["shared_position"][label] = {"base_016": b, "cand_05b811bd": c, "mismatch": b != c}
        print(f"F4c {label}: mismatch={b!=c} base=({b['rc']},{b['out_len']}) cand=({c['rc']},{c['out_len']},{c['stderr'][:60]})", flush=True)

    # F4d: error order (EIO on pread64 vs invalid trailer / first bytes)
    bad_tail = WIT / "bad_tail.gz"
    bad_tail.write_bytes(bin_gz[:-8] + b"\xff" * 8)
    b_err = run_cli(BASE, ["-p", "4", str(bad_tail)])
    c_eio = run_cli(CAND, ["-p", "4", str(bad_tail)], env_extra={"LD_PRELOAD": str(BIN / "inj.so"), "INJ": "eio"})
    f4["error_order_eio"] = {"base_016_bad_tail": b_err, "cand_05b811bd_with_eio": c_eio}
    print(f"F4d eio: base_err={b_err['stderr']!r} cand_err={c_eio['stderr']!r} cand_out={c_eio['out_len']}", flush=True)
    report["failures"]["F4_changes_shared_pos_error_order"] = f4

    # --- F5: Constrained-memory thread start composed with #98 (ulimit -v) ---
    # Exact grid matching research/candidate_review/results.txt (96 launches each)
    limits_mb = [200, 260, 340, 450, 600, 900, 1400, 2500]
    jobs = [
        (arm, corp, p, mb, i)
        for arm in ("base_016", "merged_016_plus_05b811bd")
        for corp in ("wd-256.json.gz", "silesia.gz")
        for p in (4, 20)
        for mb in limits_mb
        for i in range(3)
    ]

    def run_limit(job):
        arm, corp, p, mb, i = job
        exe = BASE if arm == "base_016" else MERGED
        cmd = f"ulimit -v {mb * 1024}; LD_PRELOAD={BIN}/cpus20.so exec {exe} -c -p {p} {CORPUS}/{corp} >/dev/null"
        r = subprocess.run(["bash", "-c", cmd], capture_output=True)
        if r.returncode == 0:
            kind = "decoded"
        elif r.returncode in (-6, 134, -11, 139):
            kind = "aborted"
        else:
            kind = "clean_error"
        return arm, corp, p, mb, kind, r.returncode, r.stderr.decode("utf-8", errors="replace").strip()[-80:]

    with ThreadPoolExecutor(2) as ex:
        results = list(ex.map(run_limit, jobs))

    summary = {"base_016": {"decoded": 0, "clean_error": 0, "aborted": 0}, "merged_016_plus_05b811bd": {"decoded": 0, "clean_error": 0, "aborted": 0}}
    aborts = []
    clean_errs = []
    for arm, corp, p, mb, kind, rc, err in results:
        summary[arm][kind] += 1
        if kind == "aborted":
            aborts.append({"arm": arm, "corp": corp, "threads": p, "limit_mib": mb, "rc": rc, "stderr": err})
        elif kind == "clean_error" and len(clean_errs) < 12:
            clean_errs.append({"arm": arm, "corp": corp, "threads": p, "limit_mib": mb, "rc": rc, "stderr": err})
    f5 = {"total_launches_per_arm": len(jobs) // 2, "summary": summary, "abort_samples": aborts[:12], "clean_error_samples": clean_errs}
    print(f"F5 ulimit -v: {summary}", flush=True)
    report["failures"]["F5_ulimit_v_with_pr98"] = f5

    out_path = Path("research/cli_bounded_input/evidence/repro_05b811bd.json")
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"WROTE {out_path}")


if __name__ == "__main__":
    main()

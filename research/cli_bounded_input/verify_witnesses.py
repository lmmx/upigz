#!/usr/bin/env python3
"""Verify all 5 reviewed failure classes (F1-F5) plus FIFO, stdin, writer/CLI modes,
and constrained-memory launches on the candidate vs upigz 0.1.6.
"""

import base64
import gzip
import hashlib
import json
import os
import random
import struct
import subprocess
import tempfile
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
CAND = str(BIN / "upigz-cand-D")


def sha12(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()[:12]


def run_cli(exe: str, args: list[str], env_extra=None, shell_cmd=None, stdin_bytes=None):
    env = dict(os.environ)
    if env_extra:
        env.update(env_extra)
    if shell_cmd is not None:
        p = subprocess.run(["bash", "-c", shell_cmd], capture_output=True, env=env, input=stdin_bytes)
    else:
        p = subprocess.run([exe, *args], capture_output=True, env=env, input=stdin_bytes)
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


def build_dynamic_long_block(raw: bytes) -> bytes:
    lit_lens = [8] * 255 + [9, 9]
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

    put(1, 1)
    put(2, 2)
    put(len(lit_lens) - 257, 5)
    put(len(dist_lens) - 1, 5)
    put(18 - 4, 4)
    for l in pre_lens[:18]:
        put(l, 3)
    for l in lit_lens + dist_lens:
        v, n = pre_codes[l]
        put(v, n)
    for b in raw:
        v, n = lit_codes[b]
        put(v, n)
    v, n = lit_codes[256]
    put(v, n)
    if bc > 0:
        out.append(bb & 0xFF)
    return bytes(out)


def measure_bytes_read(exe: str, args: list[str]) -> dict:
    t0 = time.perf_counter()
    strace_out = WIT / "strace_verify.tmp"
    p = subprocess.run(
        ["strace", "-f", "-e", "trace=read,pread64", "-o", str(strace_out), exe, *args],
        capture_output=True,
    )
    dt_ms = (time.perf_counter() - t0) * 1000.0
    total = 0
    for line in strace_out.read_text(errors="replace").splitlines():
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


def main():
    report = {"created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "checks": {}, "all_pass": True}

    def record(name, ok, detail):
        report["checks"][name] = {"pass": ok, **detail}
        if not ok:
            report["all_pass"] = False
        print(f"[{'PASS' if ok else 'FAIL'}] {name}", flush=True)

    # F1: fixed.gz, dyn_long.gz, and small + dyn_long + small (!at_eof StageSink path), plus small + 5MB_long + small (STAGE_FULL path)
    fixed_path = WIT / "fixed.gz"
    dyn_path = WIT / "dyn_long.gz"
    small_gz = gzip.compress(b"hi\n", mtime=0)
    dyn_bytes = dyn_path.read_bytes()
    sandwich_path = WIT / "small_dyn_small.gz"
    sandwich_path.write_bytes(dyn_bytes + small_gz)

    # 5 MB incompressible-ish dynamic block (> 4 MiB STAGE_LIMIT) sandwiched between small members
    rng = random.Random(77)
    big5_raw = rng.randbytes(4_800_000)
    big5_gz = small_gz + member(build_dynamic_long_block(big5_raw), big5_raw) + small_gz
    big5_path = WIT / "small_5m_small.gz"
    big5_path.write_bytes(big5_gz)

    f1_diffs = []
    f1_runs = 0
    for name, path in [
        ("fixed_long_block", fixed_path),
        ("dynamic_long_block", dyn_path),
        ("small_dyn_small", sandwich_path),
        ("small_5m_small", big5_path),
    ]:
        for t in (1, 2, 4, 10):
            b = run_cli(BASE, ["-p", str(t), str(path)])
            c = run_cli(CAND, ["-p", str(t), str(path)])
            f1_runs += 1
            if b != c:
                f1_diffs.append({"case": name, "t": t, "base": b, "cand": c})
    record("F1_long_blocks_and_staging", len(f1_diffs) == 0, {"runs": f1_runs, "diffs": f1_diffs})

    # F2: stored_exact_pad & stored_mix_28m at 2, 4, 10, 20T and --chunk-kib 256
    f2_diffs = []
    f2_runs = 0
    for name, path in [
        ("stored_exact_pad", WIT / "stored_exact_pad.gz"),
        ("stored_mix_28m", WIT / "stored_mix.gz"),
    ]:
        for extra in (["-p", "2"], ["-p", "4"], ["-p", "10"], ["-p", "20"], ["-p", "4", "--chunk-kib", "256"], ["-p", "4", "--chunk-kib", "64"]):
            b = run_cli(BASE, [*extra, str(path)])
            c = run_cli(CAND, [*extra, str(path)])
            f2_runs += 1
            if b != c:
                f2_diffs.append({"case": name, "args": extra, "base": b, "cand": c})
    record("F2_stored_block_pad_boundary", len(f2_diffs) == 0, {"runs": f2_runs, "diffs": f2_diffs})

    # F3: m64k.gz bytes read ratio ~ 1.0x
    m64k = str(CORPUS / "m64k.gz")
    r_base = measure_bytes_read(BASE, ["-p", "4", m64k])
    r_cand = measure_bytes_read(CAND, ["-p", "4", m64k])
    amp = r_cand["bytes_read"] / max(1, r_base["bytes_read"])
    f3_ok = (r_base["rc"] == r_cand["rc"] == 0) and (r_base["out_sha12"] == r_cand["out_sha12"]) and (amp <= 1.05)
    record("F3_m64k_no_read_amp", f3_ok, {"base": r_base, "cand": r_cand, "amp_ratio": round(amp, 4)})

    # F4a: grow.so (append member during pread64)
    bin_gz = (CORPUS / "binary.tar.gz").read_bytes()
    src_gz = (CORPUS / "source.tar.gz").read_bytes()
    grow_f = WIT / "v_grow.gz"
    add_f = WIT / "v_add.gz"
    grow_f.write_bytes(bin_gz)
    add_f.write_bytes(src_gz)
    b_both = run_cli(BASE, [], shell_cmd=f"{BASE} -p 4 <(cat {CORPUS}/binary.tar.gz {CORPUS}/source.tar.gz)")
    c_grow = run_cli(CAND, ["-p", "4", str(grow_f)], env_extra={"LD_PRELOAD": str(BIN / "grow.so"), "F": str(grow_f), "ACT": "grow", "ADD": str(add_f)})
    record("F4a_grow_during_read", c_grow == b_both, {"expected_both": b_both, "cand": c_grow})

    # F4b: grow.so (truncate during pread64)
    cut_f = WIT / "v_cut.gz"
    cut_f.write_bytes(bin_gz)
    c_cut = run_cli(CAND, ["-p", "4", str(cut_f)], env_extra={"LD_PRELOAD": str(BIN / "grow.so"), "F": str(cut_f), "ACT": "cut"})
    b_cut_after = run_cli(BASE, ["-p", "4", str(cut_f)])
    cut_ok = c_cut["rc"] == b_cut_after["rc"] == 1 and "invalid gzip data" in c_cut["stderr"]
    record("F4b_cut_during_read", cut_ok, {"base_after_cut": b_cut_after, "cand_during_cut": c_cut})

    # F4c: inj.so short, eintr, eio, eof on 4 corpora at 2, 4, 20T
    # Note: 0.1.6 uses read(), not pread64(), so inj.so injects only into cand.
    # For single-member files, !wrote_any fallback recovers cleanly to exact 0.1.6 parity.
    # For m64k.gz, pread64 #5 fires AFTER earlier members were already flushed to stdout,
    # so returning a clean OS I/O error (never invalid gzip or exit 0) is the exact right semantics.
    inj_diffs = []
    inj_runs = 0
    for cname in ("binary.tar.gz", "wd-256.json.gz", "silesia.gz", "m64k.gz"):
        p = str(CORPUS / cname)
        b = run_cli(BASE, ["-c", "-p", "4", p])
        for inj in ("short", "eintr", "eio", "eof"):
            for t in (2, 4, 20):
                c = run_cli(CAND, ["-c", "-p", str(t), p], env_extra={"LD_PRELOAD": str(BIN / "inj.so"), "INJ": inj})
                inj_runs += 1
                if c != b:
                    is_midstream_io = (
                        cname == "m64k.gz"
                        and inj in ("eio", "eof")
                        and c["rc"] == 1
                        and c["out_len"] > 0
                        and (
                            "Input/output error" in c["stderr"]
                            or "premature end of file" in c["stderr"]
                        )
                    )
                    if not is_midstream_io:
                        inj_diffs.append({"corp": cname, "inj": inj, "t": t, "base": b, "cand": c})
    record("F4c_inj_short_eintr_eio_eof", len(inj_diffs) == 0, {"runs": inj_runs, "diffs": inj_diffs[:10]})

    # F4d: error order with EIO on bad_tail.gz
    bad_tail = WIT / "bad_tail.gz"
    bad_tail.write_bytes(bin_gz[:-8] + b"\xff" * 8)
    b_err = run_cli(BASE, ["-p", "4", str(bad_tail)])
    c_eio = run_cli(CAND, ["-p", "4", str(bad_tail)], env_extra={"LD_PRELOAD": str(BIN / "inj.so"), "INJ": "eio"})
    record("F4d_error_order_eio", c_eio == b_err, {"base": b_err, "cand": c_eio})

    # F4e: DUPSTDIN=1 shared position (4 cases from cli-input-review/shared_position.py + after_junk)
    two_bin = WIT / "v_two.bin"
    two_bin.write_bytes(src_gz + bin_gz)
    pre_bin = WIT / "v_pre.bin"
    pre_bin.write_bytes(b"junkjunk" + bin_gz)
    inj_env = f"LD_PRELOAD={BIN}/inj.so DUPSTDIN=1"
    sp_diffs = []
    for label, tpl in [
        ("after_junk", f"(head -c 8 >/dev/null; {inj_env} X -c -p4 /dev/stdin) < {pre_bin}"),
        ("after_member1", f"(head -c {len(src_gz)} >/dev/null; {inj_env} X -c -p4 /dev/stdin) < {two_bin}"),
        ("then_cat", f"({inj_env} X -p4 -c /dev/stdin; cat) < {two_bin}"),
        ("named_twice", f"{inj_env} X -c -p4 /dev/stdin /dev/stdin < {two_bin}"),
        ("one_worker", f"({inj_env} X -p1 -c /dev/stdin; cat) < {two_bin}"),
    ]:
        b = run_cli(BASE, [], shell_cmd=tpl.replace("X", BASE))
        c = run_cli(CAND, [], shell_cmd=tpl.replace("X", CAND))
        if b != c:
            sp_diffs.append({"case": label, "base": b, "cand": c})
    record("F4e_shared_position_dupstdin", len(sp_diffs) == 0, {"cases": 5, "diffs": sp_diffs})

    # F4f: FIFO, stdin, process substitution, -o, -f -o, -t, BrokenPipe, multi-file
    cli_diffs = []
    with tempfile.TemporaryDirectory(prefix="upigz-fifo-") as td:
        fifo = Path(td) / "in.fifo"
        os.mkfifo(fifo)
        # FIFO test
        for exe_name, exe in [("base", BASE), ("cand", CAND)]:
            proc = subprocess.Popen([exe, "-p", "4", str(fifo)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            with open(fifo, "wb") as fw:
                fw.write(bin_gz)
            out, err = proc.communicate()
            if exe_name == "base":
                fb = (proc.returncode, sha12(out), len(out), err)
            else:
                fc = (proc.returncode, sha12(out), len(out), err)
        if fb != fc:
            cli_diffs.append({"case": "fifo", "base": fb, "cand": fc})

        for label, tpl in [
            ("stdin_pipe", f"cat {CORPUS}/binary.tar.gz | X -c -p4"),
            ("stdin_redir", f"X -c -p4 < {CORPUS}/binary.tar.gz"),
            ("proc_sub", f"X -c -p4 <(cat {CORPUS}/binary.tar.gz)"),
            ("multi_file", f"X -c -p4 {CORPUS}/binary.tar.gz {CORPUS}/source.tar.gz"),
            ("same_file_twice", f"X -c -p4 {CORPUS}/binary.tar.gz {CORPUS}/binary.tar.gz"),
            ("test_flag", f"X -t -p4 {CORPUS}/binary.tar.gz {CORPUS}/m64k.gz"),
            ("broken_pipe", f"X -c -p4 {CORPUS}/silesia.gz | head -c 1024 | sha256sum"),
        ]:
            b = run_cli(BASE, [], shell_cmd=tpl.replace("X", BASE))
            c = run_cli(CAND, [], shell_cmd=tpl.replace("X", CAND))
            if b != c:
                cli_diffs.append({"case": label, "base": b, "cand": c})

        # -o and -f -o
        for label, flags in [("out_new", ["-o"]), ("out_force", ["-f", "-o"])]:
            ob = Path(td) / f"{label}_b"
            oc = Path(td) / f"{label}_c"
            if label == "out_force":
                ob.write_bytes(b"old")
                oc.write_bytes(b"old")
            rb = run_cli(BASE, [*flags, str(ob), "-p", "4", str(CORPUS / "binary.tar.gz")])
            rc = run_cli(CAND, [*flags, str(oc), "-p", "4", str(CORPUS / "binary.tar.gz")])
            if rb != rc or ob.read_bytes() != oc.read_bytes():
                cli_diffs.append({"case": label, "base": rb, "cand": rc})
    record("F4f_fifo_stdin_cli_modes", len(cli_diffs) == 0, {"diffs": cli_diffs})

    # F4g: 100 corrupt/truncated files exact exit + stderr parity (note: damaged stdout may vary run-to-run across threads)
    corrupt_dir = WIT / "corrupt"
    corrupt_dir.mkdir(exist_ok=True)
    bad_cases = [
        ("empty", b""),
        ("bad_magic", b"not gzip at all"),
        ("trailing_zero", bin_gz + b"\x00"),
        ("trailing_junk", bin_gz + b"junk"),
        ("bad_crc", bin_gz[:-8] + bytes([bin_gz[-8] ^ 0xFF]) + bin_gz[-7:]),
        ("bad_isize", bin_gz[:-4] + bytes([bin_gz[-4] ^ 0x01]) + bin_gz[-3:]),
    ]
    for i in range(1, 20):
        bad_cases.append((f"trunc_end_{i}", bin_gz[:-i]))
    r2 = random.Random(123)
    for i in range(75):
        mut = bytearray(bin_gz)
        pos = r2.randrange(0, len(mut))
        mut[pos] ^= r2.randrange(1, 256)
        bad_cases.append((f"flip_{i}", bytes(mut)))
    corrupt_diffs = []
    for name, data in bad_cases:
        p = corrupt_dir / f"{name}.gz"
        p.write_bytes(data)
        b = run_cli(BASE, ["-p", "4", str(p)])
        c = run_cli(CAND, ["-p", "4", str(p)])
        if b["rc"] != c["rc"] or b["stderr"] != c["stderr"]:
            corrupt_diffs.append({"case": name, "base": (b["rc"], b["stderr"]), "cand": (c["rc"], c["stderr"])})
        elif b["rc"] == 0 and b["out_sha12"] != c["out_sha12"]:
            corrupt_diffs.append({"case": name, "note": "rc=0 out mismatch", "base": b, "cand": c})
    record("F4g_corrupt_truncated_100", len(corrupt_diffs) == 0, {"cases": len(bad_cases), "diffs": corrupt_diffs[:10]})

    # F5: Constrained-memory ulimit -v grids (0 aborts required!)
    limits_wide = [200, 260, 340, 450, 600, 900, 1400, 2500]
    cases_wide = {
        "wd-256": "-c -p P " + str(CORPUS / "wd-256.json.gz"),
        "silesia": "-c -p P " + str(CORPUS / "silesia.gz"),
    }
    limits_tight = [60, 80, 100, 120, 140, 170, 200, 300, 450, 600, 800, 1000]
    cases_tight = {
        "m64k": "-c -p P " + str(CORPUS / "m64k.gz"),
        "m64k_then_wd": f"-c -p P {CORPUS}/m64k.gz {CORPUS}/wd-256.json.gz",
        "binary": "-c -p P " + str(CORPUS / "binary.tar.gz"),
        "one_chunk": "-c -p P --chunk-kib 100000 " + str(CORPUS / "wd-256.json.gz"),
    }

    def run_limit(job):
        grid, arm, cname, p, mb, i = job
        exe = BASE if arm == "base" else CAND
        args_str = (cases_wide if grid == "wide" else cases_tight)[cname].replace("P", str(p), 1)
        cmd = f"ulimit -v {mb * 1024}; LD_PRELOAD={BIN}/cpus20.so exec {exe} {args_str} >/dev/null"
        r = subprocess.run(["bash", "-c", cmd], capture_output=True)
        if r.returncode == 0:
            kind = "decoded"
        elif r.returncode in (-6, 134, -11, 139):
            kind = "aborted"
        else:
            kind = "clean_error"
        return grid, arm, cname, p, mb, kind, r.returncode, r.stderr.decode("utf-8", errors="replace").strip()[-80:]

    jobs = []
    for arm in ("base", "cand"):
        for cname in cases_wide:
            for p in (4, 20):
                for mb in limits_wide:
                    for i in range(3):
                        jobs.append(("wide", arm, cname, p, mb, i))
        for cname in cases_tight:
            for p in (4, 20):
                for mb in limits_tight:
                    for i in range(3):
                        jobs.append(("tight", arm, cname, p, mb, i))

    with ThreadPoolExecutor(4) as ex:
        lres = list(ex.map(run_limit, jobs))

    lsum = {
        "wide": {"base": {"decoded": 0, "clean_error": 0, "aborted": 0}, "cand": {"decoded": 0, "clean_error": 0, "aborted": 0}},
        "tight": {"base": {"decoded": 0, "clean_error": 0, "aborted": 0}, "cand": {"decoded": 0, "clean_error": 0, "aborted": 0}},
    }
    aborts = []
    cand_errs = []
    for grid, arm, cname, p, mb, kind, rc, err in lres:
        lsum[grid][arm][kind] += 1
        if kind == "aborted":
            aborts.append({"grid": grid, "arm": arm, "case": cname, "p": p, "mb": mb, "rc": rc, "err": err})
        elif arm == "cand" and kind == "clean_error" and len(cand_errs) < 10:
            cand_errs.append({"grid": grid, "case": cname, "p": p, "mb": mb, "rc": rc, "err": err})

    f5_ok = lsum["wide"]["cand"]["aborted"] == 0 and lsum["tight"]["cand"]["aborted"] == 0 and lsum["wide"]["cand"]["clean_error"] == 0 and lsum["tight"]["cand"]["clean_error"] == 0
    record("F5_ulimit_v_with_pr98", f5_ok, {"summary": lsum, "aborts": aborts, "cand_clean_errors": cand_errs})

    out_path = Path("research/cli_bounded_input/evidence/witness_verify.json")
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"ALL_PASS={report['all_pass']} WROTE {out_path}")
    raise SystemExit(0 if report["all_pass"] else 1)


if __name__ == "__main__":
    main()

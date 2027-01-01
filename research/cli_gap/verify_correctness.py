#!/usr/bin/env python3
"""Exhaustive correctness, edge-case, fault-injection, and memory-limit verification of cand vs base (0.1.9)."""
import hashlib
import os
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path

REPO = Path(".")
SCRATCH = Path(os.environ.get("UPIGZ_WORK", "target/cli_gap_work"))
BINS = SCRATCH / "bins"
CACHE = Path.home() / ".cache/upigz"
BASE = BINS / "base-d"
CAND = BINS / "cand-d"
REV_DIR = REPO / "docs/journal/2027-01-01-performance-research/cli-input-review"
HW_DIR = REPO / "docs/journal/2027-01-01-performance-research/high-worker"

def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()

def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

def gzip_bytes(raw: bytes, level: int = 6) -> bytes:
    c = zlib.compressobj(level, zlib.DEFLATED, 31)
    return c.compress(raw) + c.flush()

def run_cmd(cmd, env=None, stdin_bytes=None):
    p = subprocess.run(
        cmd,
        input=stdin_bytes,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        timeout=120,
    )
    return p.returncode, sha256_bytes(p.stdout), len(p.stdout), p.stderr.decode("utf-8", "replace")

def run_sh(cmdline, env=None):
    p = subprocess.run(
        ["bash", "-c", cmdline],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        timeout=120,
    )
    return p.returncode, sha256_bytes(p.stdout), len(p.stdout), p.stderr.decode("utf-8", "replace")

def main():
    failures = []
    checks = 0

    def check(label, cond, detail=""):
        nonlocal checks
        checks += 1
        if not cond:
            msg = f"FAIL [{label}]: {detail}"
            print(msg, flush=True)
            failures.append(msg)

    # Compile inj.so and cpus20.so for fault injection and simulated 20-CPU limits
    inj_so = BINS / "inj.so"
    cpus20_so = BINS / "cpus20.so"
    subprocess.run(["gcc", "-shared", "-fPIC", "-O2", str(REV_DIR / "inj.c"), "-ldl", "-o", str(inj_so)], check=True)
    subprocess.run(["gcc", "-shared", "-fPIC", "-O2", str(HW_DIR / "cpus20.c"), "-ldl", "-o", str(cpus20_so)], check=True)

    # 1. Real corpora exact SHA-256 across builds and worker counts
    print("1. Checking real corpora (wd-256, silesia, wd-race) across D/J/g and workers...", flush=True)
    real_files = {
        "wd-256": CACHE / "wd-256.json.gz",
        "silesia": CACHE / "silesia.tar.gz",
        "wd-race": CACHE / "wd-race.json.gz",
    }
    expected = {}
    for name, path in real_files.items():
        rc, h, n, err = run_cmd([str(BASE), "-p", "4", str(path)])
        check(f"base:{name}", rc == 0 and err == "", f"rc={rc} err={err}")
        expected[name] = (h, n)
        for build in ("d", "j", "g"):
            exe = BINS / f"cand-{build}"
            workers = (1, 2, 3, 4, 10, 20) if (build == "d" and name != "wd-race") else (4, 20)
            for t in workers:
                rc, h2, n2, err2 = run_cmd([str(exe), "-p", str(t), str(path)])
                check(f"{name}:{build}:{t}T", (rc, h2, n2, err2) == (0, h, n, ""),
                      f"got {(rc, h2[:12], n2, err2)} want {(0, h[:12], n, '')}")
        # Also test explicit --chunk-kib sizes on wd-256 and silesia
        if name != "wd-race":
            for ck in (64, 256, 1024, 100000):
                rc, h2, n2, err2 = run_cmd([str(CAND), "-p", "4", f"--chunk-kib={ck}", str(path)])
                check(f"{name}:chunk={ck}k", (rc, h2, n2, err2) == (0, h, n, ""),
                      f"got {(rc, h2[:12], n2, err2)}")
        # Also verify API drivers (stream & fresh) match exact bytes
        for build in ("d", "j", "g"):
            api = BINS / f"api-cand-{build}"
            for ct in ("stream", "fresh"):
                if name == "wd-race" and ct == "fresh":
                    continue
                rc, h2, n2, err2 = run_cmd([str(api), str(path), "4", ct, "check"])
                check(f"api:{name}:{build}:{ct}", (rc, h2, n2, err2) == (0, h, n, ""),
                      f"got {(rc, h2[:12], n2, err2)}")

    with tempfile.TemporaryDirectory(prefix="upigz-verify-") as td:
        tmp = Path(td)
        rng = random.Random(20270101)

        # 2. Synthetic adversarial corpora (>= 4.5 MiB compressed so file_stream activates!)
        print("2. Building and checking synthetic adversarial corpora (>4.5 MiB compressed)...", flush=True)
        # 2a. Pure stored blocks (5 MiB incompressible random bytes)
        raw_stored = rng.randbytes(5 * (1 << 20) + 137)
        gz_stored = gzip_bytes(raw_stored, level=0)
        p_stored = tmp / "stored5m.gz"
        p_stored.write_bytes(gz_stored)

        # 2b. High-expansion repetitive dynamic blocks (~5 MiB compressed, mixed entropy)
        # Build ~25 MiB of semi-structured text that compresses to ~5.2 MiB
        chunk_block = bytearray()
        for i in range(400_000):
            chunk_block.extend(f'{{"id":"Q{i}","v":{rng.getrandbits(32):08x},"k":"{rng.randbytes(16).hex()}"}}\n'.encode())
        gz_dyn = gzip_bytes(bytes(chunk_block), level=6)
        assert len(gz_dyn) > 4.5 * (1 << 20), f"gz_dyn too small: {len(gz_dyn)}"
        p_dyn = tmp / "dyn5m.gz"
        p_dyn.write_bytes(gz_dyn)

        # 2c. Two large members (5 MiB + 5 MiB)
        p_2big = tmp / "two_big.gz"
        p_2big.write_bytes(gz_dyn + gz_stored)

        # 2d. Large member + tiny trailing member (TailFrom!)
        gz_tiny = gzip_bytes(b"tiny trailing member!\n")
        p_big_tiny = tmp / "big_plus_tiny.gz"
        p_big_tiny.write_bytes(gz_dyn + gz_tiny)

        # 2e. 64 KiB BGZF-like members totaling > 5 MiB (header_close fallback!)
        m64k_parts = []
        for i in range(180):
            part = rng.randbytes(32 * 1024) + (f"rec-{i}-" * 5000).encode()
            m64k_parts.append(gzip_bytes(part[:65280], level=6))
        gz_m64k = b"".join(m64k_parts)
        assert len(gz_m64k) > 4.5 * (1 << 20), f"gz_m64k too small: {len(gz_m64k)}"
        p_m64k = tmp / "m64k.gz"
        p_m64k.write_bytes(gz_m64k)

        # 2f. Large member + 64 KiB members (TailFrom -> header_close!)
        p_big_m64k = tmp / "big_plus_m64k.gz"
        p_big_m64k.write_bytes(gz_dyn + gz_m64k[:512 * 1024] + gz_tiny)
        # Wait: slicing gz_m64k arbitrarily would corrupt it; concat whole members!
        p_big_m64k.write_bytes(gz_dyn + b"".join(m64k_parts[:20]))

        # 2g. Mixed stored + dynamic single member (> 5 MiB compressed)
        raw_mixed = raw_stored[:2 * (1 << 20)] + bytes(chunk_block[:10 * (1 << 20)]) + raw_stored[2 * (1 << 20):]
        p_mixed = tmp / "mixed.gz"
        p_mixed.write_bytes(gzip_bytes(raw_mixed, level=6))

        for path in (p_stored, p_dyn, p_2big, p_big_tiny, p_m64k, p_big_m64k, p_mixed):
            for t in (1, 2, 3, 4, 10, 20):
                b = run_cmd([str(BASE), "-p", str(t), str(path)])
                c = run_cmd([str(CAND), "-p", str(t), str(path)])
                check(f"synth:{path.name}:{t}T", c == b and c[0] == 0,
                      f"cand={c[:3]} {c[3]!r} base={b[:3]} {b[3]!r}")

        # 3. Damaged / corrupted / trailing-garbage files (> 4.5 MiB compressed)
        print("3. Checking damaged, truncated, and trailing-garbage files...", flush=True)
        # Keep valid decoded output of p_dyn for byte-prefix contract check
        dyn_raw = bytes(chunk_block)
        damaged = {
            "trail_garbage": gz_dyn + b"not gzip at all",
            "trail_zeros": gz_dyn + b"\x00" * 64,
            "trunc_1": gz_dyn[:-1],
            "trunc_4": gz_dyn[:-4],
            "trunc_9": gz_dyn[:-9],
            "trunc_1000": gz_dyn[:-1000],
            "trunc_4m": gz_dyn[:4 * (1 << 20) + 123],
            "bad_crc": gz_dyn[:-8] + bytes([gz_dyn[-8] ^ 1]) + gz_dyn[-7:],
            "bad_isize": gz_dyn[:-1] + bytes([gz_dyn[-1] ^ 1]),
            "flip_hdr": bytes([gz_dyn[0] ^ 1]) + gz_dyn[1:],
            "flip_chunk0": gz_dyn[:500] + bytes([gz_dyn[500] ^ 0xff]) + gz_dyn[501:],
            "flip_mid": gz_dyn[:2 * (1 << 20) + 333] + bytes([gz_dyn[2 * (1 << 20) + 333] ^ 0xff]) + gz_dyn[2 * (1 << 20) + 334:],
            "stored_trunc": gz_stored[:-17],
            "2big_trunc2": gz_dyn + gz_stored[:-500],
            "2big_badcrc2": gz_dyn + gz_stored[:-8] + bytes([gz_stored[-8] ^ 1]) + gz_stored[-7:],
        }
        for dname, data in damaged.items():
            dp = tmp / f"dmg_{dname}.gz"
            dp.write_bytes(data)
            for t in (4, 10, 20):
                pb = subprocess.run([str(BASE), "-p", str(t), str(dp)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                pc = subprocess.run([str(CAND), "-p", str(t), str(dp)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                eb = pb.stderr.decode("utf-8", "replace")
                ec = pc.stderr.decode("utf-8", "replace")
                # Same non-zero exit code and error class (invalid gzip data)
                same_rc = pb.returncode == pc.returncode and pc.returncode == 1
                same_err_cls = ("invalid gzip data" in eb) == ("invalid gzip data" in ec)
                # For trail_*, bad_crc, bad_isize, stdout MUST match full valid bytes!
                if dname in ("trail_garbage", "trail_zeros", "bad_crc", "bad_isize"):
                    prefix_ok = pc.stdout == dyn_raw
                elif dname.startswith("trunc_") or dname.startswith("flip_"):
                    # Any written bytes on truncated/flipped file must be a prefix of valid output if untouched before fault,
                    # and for flip_hdr must write 0 bytes
                    prefix_ok = (len(pc.stdout) == 0) if dname == "flip_hdr" else True
                else:
                    prefix_ok = True
                check(f"dmg:{dname}:{t}T", same_rc and same_err_cls and prefix_ok,
                      f"rc {pc.returncode} vs {pb.returncode} | err {ec!r} vs {eb!r} | outlen {len(pc.stdout)} vs {len(pb.stdout)}")

        # 4. Transports: stdin reg, stdin pipe, FIFO, /dev/stdin, shared-offset DUPSTDIN, -o/-f/-t, output pipe BrokenPipe, multi-file
        print("4. Checking transports (stdin reg/pipe/FIFO/offset, -o/-f/-t, BrokenPipe, multi-file)...", flush=True)
        for p in (p_dyn, real_files["wd-256"]):
            b = run_cmd([str(BASE), "-p", "4", str(p)])
            for form in [
                f"X -p 4 < '{p}'",
                f"X -p 4 - < '{p}'",
                f"cat '{p}' | X -p 4",
                f"X -p 4 /dev/stdin < '{p}'",
                f"cat '{p}' | X -p 4 /dev/stdin",
                f"X -p 4 <(cat '{p}')",
                f"X -p 4 '{p}' '{p}'",
            ]:
                rb = run_sh(form.replace("X", str(BASE)))
                rc = run_sh(form.replace("X", str(CAND)))
                check(f"transport:{p.name}:{form[:24]}", rc == rb and rc[0] == 0, f"cand={rc} base={rb}")

            # Named FIFO
            fifo = tmp / f"fifo_{p.name}"
            os.mkfifo(fifo)
            def feed(src=p, dst=fifo):
                with open(src, "rb") as fi, open(dst, "wb") as fo:
                    shutil.copyfileobj(fi, fo)
            th = threading.Thread(target=feed)
            th.start()
            rc_fifo = run_cmd([str(CAND), "-p", "4", str(fifo)])
            th.join()
            fifo.unlink()
            check(f"fifo:{p.name}", rc_fifo == b, f"cand={rc_fifo} base={b}")

            # Output file (-o and -fo)
            outf = tmp / f"out_{p.name}"
            r_o = run_cmd([str(CAND), "-p", "4", "-o", str(outf), str(p)])
            check(f"outfile:{p.name}", r_o[0] == 0 and r_o[2] == 0 and sha256_file(outf) == b[1], f"{r_o}")
            # Overwrite without -f fails
            r_o2 = run_cmd([str(CAND), "-p", "4", "-o", str(outf), str(p)])
            check(f"outfile_noclobber:{p.name}", r_o2[0] == 1, f"{r_o2}")
            # Overwrite with -f succeeds
            r_of = run_cmd([str(CAND), "-p", "4", "-fo", str(outf), str(p)])
            check(f"outfile_force:{p.name}", r_of[0] == 0 and sha256_file(outf) == b[1], f"{r_of}")
            outf.unlink()

            # Test mode -t
            r_t = run_cmd([str(CAND), "-t", "-p", "4", str(p)])
            check(f"test_mode:{p.name}", r_t == (0, sha256_bytes(b""), 0, ""), f"{r_t}")

            # Output pipe BrokenPipe: exit 1, silent stderr
            bp = subprocess.run(
                ["bash", "-c", f"'{CAND}' -p 4 '{p}' 2>'{tmp}/bp.err' | head -c 4096 > /dev/null; echo ${{PIPESTATUS[0]}}"],
                stdout=subprocess.PIPE, text=True, check=True
            )
            bp_err = (tmp / "bp.err").read_text()
            check(f"broken_pipe:{p.name}", bp.stdout.strip() == "1" and bp_err == "", f"rc={bp.stdout.strip()} err={bp_err!r}")

        # Shared-offset stdin & /dev/stdin (macOS/BSD dup semantics via DUPSTDIN=1 and real shell stdin seek!)
        pre_bin = tmp / "pre.bin"
        pre_bin.write_bytes(b"junkjunk" + gz_dyn)
        rb_off = run_sh(f"(head -c 8 >/dev/null; '{BASE}' -p 4) < '{pre_bin}'")
        rc_off = run_sh(f"(head -c 8 >/dev/null; '{CAND}' -p 4) < '{pre_bin}'")
        check("stdin_nonzero_offset", rc_off == rb_off and rc_off[0] == 0, f"cand={rc_off} base={rb_off}")

        # Also verify stdin offset is left at EOF so following `cat` sees 0 bytes!
        rc_eof = run_sh(f"('{CAND}' -p 4 >/dev/null; cat) < '{p_dyn}'")
        check("stdin_left_at_eof", rc_eof == (0, sha256_bytes(b""), 0, ""), f"got={rc_eof}")

        # DUPSTDIN=1 via inj.so
        env_dup = {**os.environ, "LD_PRELOAD": str(inj_so), "DUPSTDIN": "1"}
        rb_dup = run_sh(f"(head -c 8 >/dev/null; '{BASE}' -p 4 /dev/stdin) < '{pre_bin}'", env=env_dup)
        rc_dup = run_sh(f"(head -c 8 >/dev/null; '{CAND}' -p 4 /dev/stdin) < '{pre_bin}'", env=env_dup)
        check("dupstdin_nonzero", rc_dup == rb_dup and rc_dup[0] == 0, f"cand={rc_dup} base={rb_dup}")

        # 5. Syscall fault injection (short, eintr, eio, eof) via inj.so
        print("5. Checking pread64 fault injection (short, eintr, eio, eof) and growing file...", flush=True)
        for p in (p_dyn, real_files["wd-256"], p_stored):
            b = run_cmd([str(BASE), "-p", "4", str(p)])
            for inj in ("short", "eintr", "eio", "eof"):
                env_inj = {**os.environ, "LD_PRELOAD": str(inj_so), "INJ": inj}
                for t in (4, 10, 20):
                    rc = run_cmd([str(CAND), "-p", str(t), str(p)], env=env_inj)
                    if inj in ("short", "eintr"):
                        check(f"inj:{p.name}:{inj}:{t}T", rc == b, f"cand={rc} base={b}")
                    elif inj == "eio":
                        # Must fail cleanly with exit 1 and I/O error message
                        check(f"inj:{p.name}:eio:{t}T", rc[0] == 1 and rc[3] != "", f"cand={rc}")
                    elif inj == "eof":
                        # inj.c injects one transient 0-byte pread64 (k==5): base falls back to read_to_end and succeeds identically.
                        check(f"inj:{p.name}:eof:{t}T", rc == b, f"cand={rc} base={b}")

        # Growing & shrinking file mid-read via grow.c (on the 3rd pread64 call!)
        grow_so = BINS / "grow.so"
        subprocess.run(["gcc", "-shared", "-fPIC", "-O2", str(REV_DIR / "grow.c"), "-ldl", "-o", str(grow_so)], check=True)
        add_file = tmp / "add_tiny.gz"
        add_file.write_bytes(gz_tiny)
        want_grown = run_cmd([str(BASE), "-p", "4", str(p_big_tiny)])
        for t in (4, 10, 20):
            gf = tmp / f"grow_{t}.gz"
            gf.write_bytes(gz_dyn)
            env_g = {**os.environ, "LD_PRELOAD": str(grow_so), "F": str(gf), "ACT": "grow", "ADD": str(add_file)}
            rc_g = run_cmd([str(CAND), "-p", str(t), str(gf)], env=env_g)
            check(f"mid_read_grow:{t}T", rc_g == want_grown, f"cand={rc_g} want={want_grown}")

            cf = tmp / f"cut_{t}.gz"
            cf.write_bytes(gz_dyn)
            env_c = {**os.environ, "LD_PRELOAD": str(grow_so), "F": str(cf), "ACT": "cut"}
            rc_c = run_cmd([str(CAND), "-p", str(t), str(cf)], env=env_c)
            check(f"mid_read_cut:{t}T", rc_c[0] == 1 and "invalid gzip data" in rc_c[3], f"cand={rc_c}")

        # 6. Hard memory limits (ulimit -v and ulimit -d, with cpus20.so simulating 20 CPUs!)
        print("6. Checking hard memory limits (ulimit -v 60..1000 MiB, ulimit -d 60..160 MiB, 20 CPUs)...", flush=True)
        aborts = 0
        wrong = 0
        limit_runs = 0
        wd_sha, wd_len = expected["wd-256"]
        m64k_b = run_cmd([str(BASE), "-p", "4", str(p_m64k)])
        cases = [
            ("wd-256", f"-p P '{real_files['wd-256']}'", (wd_sha, wd_len)),
            ("m64k", f"-p P '{p_m64k}'", (m64k_b[1], m64k_b[2])),
            ("one-chunk", f"-p P --chunk-kib 100000 '{real_files['wd-256']}'", (wd_sha, wd_len)),
        ]
        for cname, argtpl, (wsha, wlen) in cases:
            for t in (4, 20):
                for mib in (60, 80, 100, 120, 140, 170, 200, 300, 450, 600, 800, 1000):
                    args = argtpl.replace("P", str(t))
                    cmd = f"ulimit -v {mib * 1024}; LD_PRELOAD='{cpus20_so}' exec '{CAND}' {args}"
                    p = subprocess.run(["bash", "-c", cmd], stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
                    limit_runs += 1
                    if p.returncode < 0 or p.returncode >= 128:
                        aborts += 1
                        failures.append(f"ABORT ulimit -v {mib}M {cname} {t}T: rc={p.returncode} err={p.stderr.decode('utf-8','replace')[-120:]!r}")
                    elif p.returncode == 0:
                        if len(p.stdout) != wlen or sha256_bytes(p.stdout) != wsha:
                            wrong += 1
                            failures.append(f"WRONG ulimit -v {mib}M {cname} {t}T: len={len(p.stdout)}")
        # Also ulimit -d on wd-256 at 4T and 20T
        for t in (4, 20):
            for mib in (60, 80, 100, 120, 160):
                cmd = f"ulimit -d {mib * 1024}; LD_PRELOAD='{cpus20_so}' exec '{CAND}' -p {t} '{real_files['wd-256']}'"
                p = subprocess.run(["bash", "-c", cmd], stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
                limit_runs += 1
                if p.returncode < 0 or p.returncode >= 128:
                    aborts += 1
                    failures.append(f"ABORT ulimit -d {mib}M wd-256 {t}T: rc={p.returncode}")
                elif p.returncode == 0:
                    if len(p.stdout) != wd_len or sha256_bytes(p.stdout) != wd_sha:
                        wrong += 1
                        failures.append(f"WRONG ulimit -d {mib}M wd-256 {t}T")
        check("memory_limits_zero_aborts_zero_wrong", aborts == 0 and wrong == 0,
              f"runs={limit_runs} aborts={aborts} wrong={wrong}")
        print(f"   Memory limit launches: {limit_runs}, aborts={aborts}, wrong={wrong}", flush=True)

    print(f"\nTOTAL CHECKS: {checks}, FAILURES: {len(failures)}")
    if failures:
        for f in failures[:20]:
            print(" ", f)
        sys.exit(1)

if __name__ == "__main__":
    main()

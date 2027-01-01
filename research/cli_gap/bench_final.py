#!/usr/bin/env python3
"""Final paired A/B + A/A benchmark of refined candidate vs exact published 0.1.9.
Covers Layout D, Layout J, and generic (g) builds at 1/2/4/10/20 workers on wd-256, silesia,
and wd-race with matched stream/fresh API controls, cold input, I/O transports, TTFB, and m64k."""
import json
import math
import os
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path

SCRATCH = Path(os.environ.get("UPIGZ_WORK", "target/cli_gap_work"))
BINS = SCRATCH / "bins"
CACHE = Path.home() / ".cache/upigz"
CORPORA = {
    "wd-256": CACHE / "wd-256.json.gz",
    "silesia": CACHE / "silesia.tar.gz",
    "wd-race": CACHE / "wd-race.json.gz",
}

T95 = [12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179,
       2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064,
       2.060, 2.056, 2.052, 2.048, 2.045, 2.042]

def t95(df):
    return T95[df - 1] if 1 <= df <= len(T95) else 1.96

def ci_ratio(cand_vals, base_vals):
    logs = [math.log(c / b) for c, b in zip(cand_vals, base_vals)]
    n = len(logs)
    m = sum(logs) / n
    if n < 2:
        return math.exp(m), math.exp(m), math.exp(m)
    sd = math.sqrt(sum((x - m) ** 2 for x in logs) / (n - 1))
    h = t95(n - 1) * sd / math.sqrt(n)
    return math.exp(m), math.exp(m - h), math.exp(m + h)

def med(xs):
    return statistics.median(xs)

def warm_file(path):
    with open(path, "rb") as f:
        while f.read(1 << 20):
            pass

def evict(path):
    fd = os.open(path, os.O_RDONLY)
    try:
        os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
    finally:
        os.close(fd)

def launch(cmd, out="/dev/null", err_path=None):
    res = subprocess.run(
        [str(BINS / "launch"), str(out), str(err_path), *map(str, cmd)],
        stdout=subprocess.PIPE, text=True, check=True, timeout=180
    )
    status, wall_ns, cpu_us, rss_kib, minflt = map(int, res.stdout.split())
    err = Path(err_path).read_text()
    if status != 0:
        raise RuntimeError(f"cmd failed ({status}): {cmd}\n{err}")
    return wall_ns / 1e6, cpu_us / 1e3, rss_kib / 1024.0, minflt, err

def sample_arm(contract, build, arm, path, threads, err_path):
    real_arm = "base" if arm == "aa" else arm
    if contract == "cli":
        cmd = [BINS / f"{real_arm}-{build}", "-p", str(threads), path]
        w, c, r, f, _ = launch(cmd, "/dev/null", err_path)
        return w, c, r, f
    else:
        cmd = [BINS / f"api-{real_arm}-{build}", path, str(threads), contract, "sample"]
        _, _, r, _, err = launch(cmd, "/dev/null", err_path)
        got = [int(x) for x in err.split()]
        return got[1] / 1e6, got[3] / 1e6, r, got[4]

def run_paired_cell(contract, build, path, threads, rounds, err_path, with_aa=True, cold=False):
    arms = ("base", "cand", "aa") if with_aa else ("base", "cand")
    data = {a: {"w": [], "c": [], "r": [], "f": []} for a in arms}
    if not cold:
        warm_file(path)
    for i in range(rounds + 1):
        order = arms if i % 2 == 0 else tuple(reversed(arms))
        for a in order:
            if cold:
                evict(path)
            w, c, r, f = sample_arm(contract, build, a, path, threads, err_path)
            if i == 0:
                continue
            data[a]["w"].append(w)
            data[a]["c"].append(c)
            data[a]["r"].append(r)
            data[a]["f"].append(f)
    out = {
        "base_ms": med(data["base"]["w"]),
        "cand_ms": med(data["cand"]["w"]),
        "ratio": ci_ratio(data["cand"]["w"], data["base"]["w"]),
        "base_cpu": med(data["base"]["c"]),
        "cand_cpu": med(data["cand"]["c"]),
        "base_rss": med(data["base"]["r"]),
        "cand_rss": med(data["cand"]["r"]),
        "base_flt": med(data["base"]["f"]),
        "cand_flt": med(data["cand"]["f"]),
    }
    if with_aa:
        out["aa_ratio"] = ci_ratio(data["aa"]["w"], data["base"]["w"])
    return out

def main():
    part = sys.argv[1] if len(sys.argv) > 1 else "part1"
    out_file = SCRATCH / f"final_{part}.json"
    results = {}

    with tempfile.TemporaryDirectory(prefix="upigz-final-") as td:
        err_path = Path(td) / "err.txt"

        if part == "part1":
            # Layout D full matrix (1/2/4/10/20T across wd-256, silesia, wd-race; CLI + stream + fresh)
            results["cells"] = {}
            print("=== PART 1: LAYOUT D WARM MATRIX (1/2/4/10/20T, wd-256/silesia/wd-race) ===", flush=True)
            for name in ("wd-256", "silesia", "wd-race"):
                path = CORPORA[name]
                rounds = 8 if name != "wd-race" else 4
                contracts = ("cli", "stream", "fresh") if name != "wd-race" else ("cli", "stream")
                for contract in contracts:
                    workers_list = (4, 20) if contract == "fresh" else (1, 2, 4, 10, 20)
                    for t in workers_list:
                        with_aa = (contract == "cli" and t in (4, 10, 20))
                        r = run_paired_cell(contract, "d", path, t, rounds, err_path, with_aa=with_aa)
                        key = f"d:{name}:{contract}:{t}T"
                        results["cells"][key] = r
                        aa_s = f" | AA {r['aa_ratio'][0]:.3f} [{r['aa_ratio'][1]:.3f},{r['aa_ratio'][2]:.3f}]" if with_aa else ""
                        print(f"  {key:24s} | {r['base_ms']:7.2f} -> {r['cand_ms']:7.2f} ms | "
                              f"{r['ratio'][0]:.3f} [{r['ratio'][1]:.3f},{r['ratio'][2]:.3f}] | "
                              f"RSS {r['base_rss']:5.1f}->{r['cand_rss']:5.1f} | "
                              f"flt {int(r['base_flt']):5d}->{int(r['cand_flt']):5d}{aa_s}", flush=True)

            print("\n=== CLI-MINUS-STREAM GAP (Layout D) ===", flush=True)
            for name in ("wd-256", "silesia", "wd-race"):
                for t in (1, 2, 4, 10, 20):
                    c = results["cells"][f"d:{name}:cli:{t}T"]
                    s = results["cells"][f"d:{name}:stream:{t}T"]
                    bg, cg = c["base_ms"] - s["base_ms"], c["cand_ms"] - s["cand_ms"]
                    print(f"  {name:7s} {t:2d}T | base gap {bg:7.2f} ms -> cand gap {cg:7.2f} ms (delta {cg - bg:+7.2f} ms)", flush=True)

        elif part == "part2":
            # Layout J & Generic (g) matrices + Cold cache + Transports + TTFB + m64k
            results["cells"] = {}
            print("=== PART 2A: LAYOUT J & GENERIC (g) MATRICES ===", flush=True)
            for build in ("j", "g"):
                for name in ("wd-256", "silesia", "wd-race"):
                    path = CORPORA[name]
                    rounds = 6 if name != "wd-race" else 3
                    workers_list = (1, 2, 4, 10, 20) if name != "wd-race" else (4, 20)
                    for contract in ("cli", "stream"):
                        for t in workers_list:
                            with_aa = (contract == "cli" and t in (4, 20) and name != "wd-race")
                            r = run_paired_cell(contract, build, path, t, rounds, err_path, with_aa=with_aa)
                            key = f"{build}:{name}:{contract}:{t}T"
                            results["cells"][key] = r
                            aa_s = f" | AA {r['aa_ratio'][0]:.3f} [{r['aa_ratio'][1]:.3f},{r['aa_ratio'][2]:.3f}]" if with_aa else ""
                            print(f"  {key:24s} | {r['base_ms']:7.2f} -> {r['cand_ms']:7.2f} ms | "
                                  f"{r['ratio'][0]:.3f} [{r['ratio'][1]:.3f},{r['ratio'][2]:.3f}] | "
                                  f"RSS {r['base_rss']:5.1f}->{r['cand_rss']:5.1f}{aa_s}", flush=True)

        elif part == "part3":
            # Cold cache, Transports, TTFB, m64k
            results["cold"] = {}
            print("=== PART 3A: GENUINELY COLD INPUT (POSIX_FADV_DONTNEED, Layout D) ===", flush=True)
            for name in ("wd-256", "silesia", "wd-race"):
                path = CORPORA[name]
                rounds = 7 if name != "wd-race" else 4
                for t in (4, 10, 20):
                    if name == "wd-race" and t == 10:
                        continue
                    r = run_paired_cell("cli", "d", path, t, rounds, err_path, with_aa=(t == 4), cold=True)
                    key = f"cold:d:{name}:{t}T"
                    results["cold"][key] = r
                    aa_s = f" | AA {r['aa_ratio'][0]:.3f} [{r['aa_ratio'][1]:.3f},{r['aa_ratio'][2]:.3f}]" if t == 4 else ""
                    print(f"  {key:20s} | {r['base_ms']:7.2f} -> {r['cand_ms']:7.2f} ms | "
                          f"{r['ratio'][0]:.3f} [{r['ratio'][1]:.3f},{r['ratio'][2]:.3f}] | "
                          f"RSS {r['base_rss']:5.1f}->{r['cand_rss']:5.1f}{aa_s}", flush=True)

            results["ttfb"] = {}
            print("\n=== PART 3B: TTFB (Time to First Output Byte) ===", flush=True)
            for name in ("wd-256", "silesia"):
                path = CORPORA[name]
                warm_file(path)
                for t in (4, 10, 20):
                    bw, cw = [], []
                    for r_i in range(7):
                        for arm in (("base", "cand") if r_i % 2 == 0 else ("cand", "base")):
                            t0 = time.perf_counter()
                            p = subprocess.Popen([str(BINS / f"{arm}-d"), "-p", str(t), str(path)], stdout=subprocess.PIPE)
                            b1 = p.stdout.read(1)
                            ms = (time.perf_counter() - t0) * 1e3
                            assert len(b1) == 1
                            p.stdout.close(); p.wait()
                            if r_i > 0:
                                (bw if arm == "base" else cw).append(ms)
                    key = f"ttfb:{name}:{t}T"
                    results["ttfb"][key] = {"base_ms": med(bw), "cand_ms": med(cw), "ratio": ci_ratio(cw, bw)}
                    print(f"  {key:18s} | {med(bw):6.2f} -> {med(cw):6.2f} ms | {results['ttfb'][key]['ratio'][0]:.3f}", flush=True)

            results["transports"] = {}
            print("\n=== PART 3C: I/O TRANSPORTS (4T, Layout D) ===", flush=True)
            for name in ("wd-256", "silesia"):
                path = CORPORA[name]
                warm_file(path)
                for tmode in ("stdin_reg", "stdin_pipe", "fifo", "out_file", "out_pipe"):
                    bw, cw = [], []
                    for i in range(7):
                        for arm in (("base", "cand") if i % 2 == 0 else ("cand", "base")):
                            exe = BINS / f"{arm}-d"
                            t0 = time.perf_counter()
                            if tmode == "stdin_reg":
                                with open(path, "rb") as fi, open(os.devnull, "wb") as fo:
                                    subprocess.run([str(exe), "-p", "4"], stdin=fi, stdout=fo, check=True)
                            elif tmode == "stdin_pipe":
                                subprocess.run(f"cat '{path}' | '{exe}' -p 4 > /dev/null", shell=True, check=True)
                            elif tmode == "fifo":
                                fifo = Path(td) / f"fifo_{arm}_{i}"
                                os.mkfifo(fifo)
                                def feed(src=path, dst=fifo):
                                    with open(src, "rb") as fi, open(dst, "wb") as fo: shutil.copyfileobj(fi, fo)
                                th = threading.Thread(target=feed); th.start()
                                with open(os.devnull, "wb") as fo:
                                    subprocess.run([str(exe), "-p", "4", str(fifo)], stdout=fo, check=True)
                                th.join(); fifo.unlink()
                            elif tmode == "out_file":
                                outp = Path(td) / f"out_{arm}_{i}"
                                subprocess.run([str(exe), "-p", "4", "-o", str(outp), str(path)], check=True)
                                outp.unlink()
                            elif tmode == "out_pipe":
                                subprocess.run(f"'{exe}' -p 4 '{path}' | cat > /dev/null", shell=True, check=True)
                            ms = (time.perf_counter() - t0) * 1e3
                            if i > 0:
                                (bw if arm == "base" else cw).append(ms)
                    key = f"{name}:4T:{tmode}"
                    r = ci_ratio(cw, bw)
                    results["transports"][key] = {"base_ms": med(bw), "cand_ms": med(cw), "ratio": r}
                    print(f"  {key:24s} | {med(bw):7.2f} -> {med(cw):7.2f} ms | {r[0]:.3f} [{r[1]:.3f},{r[2]:.3f}]", flush=True)

            results["m64k"] = {}
            print("\n=== PART 3D: 64 KiB MULTI-MEMBER GUARD (4T & 20T, Layout D) ===", flush=True)
            rng = random.Random(42)
            parts = []
            for i in range(180):
                c = zlib.compressobj(6, zlib.DEFLATED, 31)
                part_b = rng.randbytes(32 * 1024) + (f"rec-{i}-" * 5000).encode()
                parts.append(c.compress(part_b[:65280]) + c.flush())
            pm = Path(td) / "m64k.gz"
            pm.write_bytes(b"".join(parts))
            for t in (4, 20):
                r = run_paired_cell("cli", "d", pm, t, 10, err_path, with_aa=True)
                results["m64k"][f"m64k:{t}T"] = r
                print(f"  m64k:{t:2d}T | {r['base_ms']:7.2f} -> {r['cand_ms']:7.2f} ms | "
                      f"{r['ratio'][0]:.3f} [{r['ratio'][1]:.3f},{r['ratio'][2]:.3f}] | "
                      f"AA {r['aa_ratio'][0]:.3f} [{r['aa_ratio'][1]:.3f},{r['aa_ratio'][2]:.3f}]", flush=True)

    out_file.write_text(json.dumps(results, indent=2))
    print(f"\nSaved {out_file}", flush=True)

if __name__ == "__main__":
    main()

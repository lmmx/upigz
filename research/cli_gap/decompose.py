#!/usr/bin/env python3
"""Decompose the CLI-minus-stream gap on exact upigz 0.1.9 across files, threads, and I/O modes."""
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

SCRATCH = Path(os.environ.get("UPIGZ_WORK", "target/cli_gap_work"))
BINS = SCRATCH / "bins"
CACHE = Path.home() / ".cache/upigz"
CORPORA = {
    "wd-256": CACHE / "wd-256.json.gz",
    "silesia": CACHE / "silesia.tar.gz",
    "wd-race": CACHE / "wd-race.json.gz",
}
RAW_BYTES = {
    "wd-256": 268385295,
    "silesia": 211947520,  # approximate/tar size; we'll read actual from driver
    "wd-race": 1342125409,
}

def med(xs):
    return statistics.median(xs)

def launch(cmd, out="/dev/null", err_path=None):
    with tempfile.NamedTemporaryFile(delete=False) as ef:
        ep = err_path or ef.name
    try:
        res = subprocess.run(
            [str(BINS / "launch"), str(out), str(ep), *map(str, cmd)],
            stdout=subprocess.PIPE, text=True, check=True
        )
        status, wall_ns, cpu_us, rss_kib, minflt = map(int, res.stdout.split())
        err = Path(ep).read_text()
        if status != 0:
            raise RuntimeError(f"cmd failed ({status}): {cmd}\n{err}")
        return {"wall_ms": wall_ns / 1e6, "cpu_ms": cpu_us / 1e3, "rss_mib": rss_kib / 1024.0, "minflt": minflt, "err": err}
    finally:
        if err_path is None:
            try:
                os.unlink(ep)
            except OSError:
                pass

def parse_kv(s):
    out = {}
    for tok in s.strip().split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            try:
                out[k] = float(v)
            except ValueError:
                out[k] = v
    return out

def evict(path):
    fd = os.open(path, os.O_RDONLY)
    try:
        os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
    finally:
        os.close(fd)

def warm_file(path):
    with open(path, "rb") as f:
        while f.read(1 << 20):
            pass

def main():
    results = {}

    # 0. Process startup overhead
    ver = [launch([BINS / "base-d", "--version"])["wall_ms"] for _ in range(15)]
    print(f"=== Process startup (upigz --version): median {med(ver):.3f} ms (min {min(ver):.3f}) ===")
    results["startup_ms"] = med(ver)

    # 1. Thread pool spawn/join cost
    print("\n=== Thread pool empty spawn+join ===")
    tp = {}
    for t in (2, 4, 8, 10, 20):
        vals = [parse_kv(launch([BINS / "phase_probe", "thread_pool_cost", str(t)])["err"])["spawn_join_ms"] for _ in range(11)]
        tp[t] = med(vals)
        print(f"  T={t:2d}: {med(vals):.3f} ms")
    results["thread_pool_ms"] = tp

    # 2. CLI vs Stream API gap (warm) across corpora and workers
    print("\n=== Warm CLI vs Stream API gap (Layout D, medians) ===")
    gap_table = {}
    for name, path in CORPORA.items():
        warm_file(path)
        rounds = 7 if name != "wd-race" else 3
        for t in (1, 2, 4, 10, 20):
            cli_w, cli_c, cli_r, cli_f = [], [], [], []
            api_w, api_c, api_r, api_f, api_load, api_td = [], [], [], [], [], []
            for r in range(rounds + 1):
                c = launch([BINS / "base-d", "-p", str(t), path])
                a = launch([BINS / "api-base-d", path, str(t), "stream", "sample"])
                if r == 0:
                    continue
                cli_w.append(c["wall_ms"]); cli_c.append(c["cpu_ms"]); cli_r.append(c["rss_mib"]); cli_f.append(c["minflt"])
                got = [int(x) for x in a["err"].split()]
                api_w.append(got[1] / 1e6); api_c.append(got[3] / 1e6); api_r.append(a["rss_mib"]); api_f.append(got[4])
                api_load.append(got[5] / 1e6); api_td.append(got[10] / 1e6)
            gap = med(cli_w) - med(api_w)
            pct = 100.0 * gap / med(cli_w)
            key = f"{name}:{t}T"
            gap_table[key] = {
                "cli_ms": med(cli_w), "stream_ms": med(api_w), "gap_ms": gap, "gap_pct": pct,
                "cli_cpu_ms": med(cli_c), "stream_cpu_ms": med(api_c),
                "cli_rss_mib": med(cli_r), "stream_rss_mib": med(api_r),
                "cli_flt": med(cli_f), "stream_flt": med(api_f),
                "api_serial_load_ms": med(api_load), "api_teardown_ms": med(api_td),
            }
            print(f"  {name:7s} {t:2d}T | CLI {med(cli_w):6.2f} ms | stream {med(api_w):6.2f} ms | gap {gap:6.2f} ms ({pct:4.1f}%) | "
                  f"CPU {med(cli_c):6.1f} vs {med(api_c):6.1f} | RSS {med(cli_r):5.1f} vs {med(api_r):5.1f} | flt {int(med(cli_f))} vs {int(med(api_f))}")
    results["gap_table"] = gap_table

    # 3. Internal Phase Breakdown + Teardown (drop vs forget vs exit)
    print("\n=== Internal Phase Breakdown & Teardown Test (launch wall_ms + internal phases) ===")
    phases_table = {}
    for name, path in CORPORA.items():
        warm_file(path)
        rounds = 7 if name != "wd-race" else 3
        for t in (1, 2, 4, 10, 20):
            modes = ("drop", "forget", "exit") if t in (4, 20) else ("drop",)
            for mode in modes:
                lw, kv_list = [], []
                for r in range(rounds + 1):
                    res = launch([BINS / "phase_probe", "phases", path, str(t), mode])
                    if r == 0:
                        continue
                    lw.append(res["wall_ms"])
                    kv_list.append(parse_kv(res["err"]))
                row = {k: med([d[k] for d in kv_list]) for k in kv_list[0]}
                row["launch_ms"] = med(lw)
                row["proc_overhead_ms"] = row["launch_ms"] - row["total_ms"]
                phases_table[f"{name}:{t}T:{mode}"] = row
                print(f"  {name:7s} {t:2d}T {mode:6s} | launch {row['launch_ms']:6.2f} | open {row['open_ms']:5.2f} (flt {int(row['open_flt']):5d}) | "
                      f"dec {row['dec_ms']:6.2f} (ttfb_dec {row['ttfb_dec_ms']:5.2f}, wr {row['write_ms']:4.2f}) | "
                      f"drop_in {row['drop_in_ms']:4.2f} drop_dec {row['drop_dec_ms']:4.2f} | proc_ovh {row['proc_overhead_ms']:4.2f}")
    results["phases_table"] = phases_table

    # 4. Read Breakdown: Fresh vs Prefaulted (Isolating First-Touch Page Faults + Zeroing vs Copy)
    print("\n=== Input Read Breakdown: Fresh (fault+zero+copy) vs Prefaulted (copy only) ===")
    read_table = {}
    for name in ("wd-256", "silesia", "wd-race"):
        path = CORPORA[name]
        warm_file(path)
        for mode in ("fresh", "prefault"):
            for t in (1, 2, 4, 8):
                for pk in (256, 1024):
                    if t in (2, 8) and pk != 1024:
                        continue
                    vals = [parse_kv(launch([BINS / "phase_probe", "read_breakdown", path, str(t), str(pk), mode])["err"]) for _ in range(7 if name != "wd-race" else 3)]
                    rm = med([v["read_ms"] for v in vals])
                    cm = med([v["cpu_ms"] for v in vals])
                    fl = med([v["flt"] for v in vals])
                    dm = med([v["drop_ms"] for v in vals])
                    read_table[f"{name}:{mode}:{t}T:{pk}K"] = {"read_ms": rm, "cpu_ms": cm, "flt": fl, "drop_ms": dm}
                    print(f"  {name:7s} {mode:8s} {t}T {pk:4d}K | read {rm:6.2f} ms | cpu {cm:6.2f} ms | flt {int(fl):5d} | drop {dm:5.2f} ms")
    results["read_breakdown"] = read_table

    # 5. Cold vs Warm + I/O Transports (stdin regular, stdin pipe, FIFO, output file, output pipe)
    print("\n=== Transport & Cold-Cache Matrix (4T, Layout D) ===")
    trans = {}
    for name in ("wd-256", "silesia"):
        path = CORPORA[name]
        # Warm regular -> /dev/null
        warm_file(path)
        w_reg = med([launch([BINS / "base-d", "-p", "4", path])["wall_ms"] for _ in range(7)])
        # Cold regular -> /dev/null
        c_reg_list = []
        for _ in range(5):
            evict(path)
            c_reg_list.append(launch([BINS / "base-d", "-p", "4", path])["wall_ms"])
        c_reg = med(c_reg_list)
        # Warm stdin redirected from regular file
        warm_file(path)
        stdin_reg_list = []
        for _ in range(7):
            t0 = time.perf_counter()
            with open(path, "rb") as fin, open(os.devnull, "wb") as fout:
                subprocess.run([str(BINS / "base-d"), "-p", "4"], stdin=fin, stdout=fout, check=True)
            stdin_reg_list.append((time.perf_counter() - t0) * 1e3)
        stdin_reg = med(stdin_reg_list)
        # Warm stdin from pipe (cat | upigz)
        stdin_pipe_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            subprocess.run(f"cat '{path}' | '{BINS / 'base-d'}' -p 4 > /dev/null", shell=True, check=True)
            stdin_pipe_list.append((time.perf_counter() - t0) * 1e3)
        stdin_pipe = med(stdin_pipe_list)
        # Regular file -> regular output file (-o)
        out_file_list = []
        tmp_out = SCRATCH / f"tmp_out_{name}.bin"
        for _ in range(5):
            if tmp_out.exists():
                tmp_out.unlink()
            out_file_list.append(launch([BINS / "base-d", "-p", "4", "-o", tmp_out, path])["wall_ms"])
        if tmp_out.exists():
            tmp_out.unlink()
        out_file = med(out_file_list)
        # Regular file -> pipe (upigz | cat > /dev/null)
        out_pipe_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            subprocess.run(f"'{BINS / 'base-d'}' -p 4 '{path}' | cat > /dev/null", shell=True, check=True)
            out_pipe_list.append((time.perf_counter() - t0) * 1e3)
        out_pipe = med(out_pipe_list)
        trans[name] = {
            "warm_reg_devnull": w_reg,
            "cold_reg_devnull": c_reg,
            "warm_stdin_reg": stdin_reg,
            "warm_stdin_pipe": stdin_pipe,
            "warm_reg_outfile": out_file,
            "warm_reg_outpipe": out_pipe,
        }
        print(f"  {name:7s} | warm_reg {w_reg:6.2f} | cold_reg {c_reg:6.2f} | stdin_reg {stdin_reg:6.2f} | "
              f"stdin_pipe {stdin_pipe:6.2f} | out_file {out_file:6.2f} | out_pipe {out_pipe:6.2f}")
    results["transports"] = trans

    (SCRATCH / "decompose_0_1_9.json").write_text(json.dumps(results, indent=2))
    print("\nSaved to", SCRATCH / "decompose_0_1_9.json")

if __name__ == "__main__":
    main()

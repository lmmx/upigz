#!/usr/bin/env python3
"""Profile published upigz 0.1.5 across startup, input, finder, decode, write, and teardown.

Runs on the 4-vCPU VM pinned to CPUs 0-3 and saves evidence/vm_baseline_profile.json.
"""

import json
import re
import statistics
import subprocess
from collections import Counter
from pathlib import Path

S = Path("/tmp/upigz-cli-study")
LAUNCH = str(S / "bin" / "launch")
CLI = str(S / "bin" / "upigz-base-D")
API = str(S / "bin" / "api-base-D")
OUT = Path(__file__).resolve().parent / "evidence" / "vm_baseline_profile.json"


def launch_stats(cmd, out_path="/dev/null", reps=11):
    subprocess.run(["taskset", "-c", "0-3", LAUNCH, out_path, "/dev/null", *cmd], capture_output=True, check=True)
    walls, cpus, rsss, flts, api_rows = [], [], [], [], []
    for _ in range(reps):
        p = subprocess.run(
            ["taskset", "-c", "0-3", LAUNCH, out_path, str(S / "prof.err"), *cmd],
            capture_output=True,
            text=True,
            check=True,
        )
        rc, w, c, rss, flt = map(int, p.stdout.split())
        assert rc == 0, f"failed {cmd}: rc={rc} err={(S / 'prof.err').read_text()}"
        walls.append(w / 1e6)
        cpus.append(c / 1e3)
        rsss.append(rss / 1024.0)
        flts.append(flt)
        err = (S / "prof.err").read_text().strip()
        if err and cmd[0] == API:
            api_rows.append(list(map(int, err.split())))
    res = {
        "wall_ms": round(statistics.median(walls), 3),
        "cpu_ms": round(statistics.median(cpus), 3),
        "rss_mib": round(statistics.median(rsss), 2),
        "minflt": int(statistics.median(flts)),
    }
    if api_rows:
        # [n, call_ns, drop_ns, call_cpu_ns, call_minflt, load_ns, load_cpu_ns,
        #  rss_load, rss_ret, rss_drop, td_ns, td_cpu_ns]
        res["api"] = {
            "out_bytes": api_rows[0][0],
            "call_ms": round(statistics.median(x[1] for x in api_rows) / 1e6, 3),
            "call_cpu_ms": round(statistics.median(x[3] for x in api_rows) / 1e6, 3),
            "call_minflt": int(statistics.median(x[4] for x in api_rows)),
            "load_ms": round(statistics.median(x[5] for x in api_rows) / 1e6, 3),
            "load_cpu_ms": round(statistics.median(x[6] for x in api_rows) / 1e6, 3),
            "rss_load_mib": round(statistics.median(x[7] for x in api_rows) / 1024.0, 2),
            "rss_retained_mib": round(statistics.median(x[8] for x in api_rows) / 1024.0, 2),
            "rss_after_drop_mib": round(statistics.median(x[9] for x in api_rows) / 1024.0, 2),
            "td_ms": round(statistics.median(x[10] for x in api_rows) / 1e6, 3),
            "td_cpu_ms": round(statistics.median(x[11] for x in api_rows) / 1e6, 3),
        }
    return res


def strace_summary(cmd, out_path="/dev/null"):
    trace_file = S / "strace.log"
    with open(out_path, "wb") as out_f:
        subprocess.run(
            [
                "strace",
                "-f",
                "-T",
                "-e",
                "trace=clone,clone3,read,pread64,write,mmap,munmap",
                "-o",
                str(trace_file),
                *cmd,
            ],
            stdout=out_f,
            stderr=subprocess.DEVNULL,
            check=True,
        )
    text = trace_file.read_text(errors="replace")
    counts = Counter()
    times_us = Counter()
    write_sizes = []
    read_sizes = []
    for line in text.splitlines():
        m = re.match(r"^(?:(?:\[pid\s+)?\d+\]?\s+)?(\w+)\((.*)\)\s+=\s+(-?\d+|0x[0-9a-f]+).*<([0-9.]+)>$", line)
        if not m:
            continue
        call, args, ret, dur = m.group(1), m.group(2), m.group(3), float(m.group(4))
        counts[call] += 1
        times_us[call] += dur * 1e6
        if call == "write" and ret.isdigit() and int(ret) > 0:
            # skip tiny stderr/version writes
            if args.startswith("1,"):
                write_sizes.append(int(ret))
        elif call == "read" and ret.isdigit() and int(ret) > 0:
            read_sizes.append(int(ret))

    write_hist = {
        "n_writes": len(write_sizes),
        "total_bytes": sum(write_sizes),
        "le_128k": sum(1 for x in write_sizes if x <= 128 * 1024),
        "128k_to_512k": sum(1 for x in write_sizes if 128 * 1024 < x <= 512 * 1024),
        "512k_to_2m": sum(1 for x in write_sizes if 512 * 1024 < x <= 2 * 1024 * 1024),
        "gt_2m": sum(1 for x in write_sizes if x > 2 * 1024 * 1024),
        "min_bytes": min(write_sizes) if write_sizes else 0,
        "median_bytes": int(statistics.median(write_sizes)) if write_sizes else 0,
        "max_bytes": max(write_sizes) if write_sizes else 0,
    }
    return {
        "syscall_counts": dict(counts),
        "syscall_time_ms_sum_all_threads": {k: round(v / 1000.0, 3) for k, v in times_us.items()},
        "stdout_writes": write_hist,
        "read_calls": len(read_sizes),
        "read_total_bytes": sum(read_sizes),
    }


def main():
    data = {"startup": {}, "phases": {}, "strace": {}, "outputs": {}}

    # 1. Startup overhead
    data["startup"]["version"] = launch_stats([CLI, "--version"], reps=15)
    data["startup"]["tiny_100b_1t"] = launch_stats([CLI, "-p", "1", str(S / "corpus" / "tiny_100b.gz")], reps=15)
    data["startup"]["tiny_100b_4t"] = launch_stats([CLI, "-p", "4", str(S / "corpus" / "tiny_100b.gz")], reps=15)

    # 2. Matched CLI vs stream API phase breakdown
    for name in ("silesia", "wd-256", "small_64k", "small_512k", "concat_bgzf"):
        gz = str(S / "corpus" / f"{name}.gz")
        data["phases"][name] = {}
        for t in (1, 2, 4):
            cli = launch_stats([CLI, "-p", str(t), gz], reps=9 if name in ("silesia", "wd-256") else 11)
            api = launch_stats([API, gz, str(t), "stream", "time"], reps=9 if name in ("silesia", "wd-256") else 11)
            a = api["api"]
            rem_ms = round(cli["wall_ms"] - (a["call_ms"] + a["load_ms"] + a["td_ms"]), 3)
            data["phases"][name][str(t)] = {
                "cli": cli,
                "stream_api": api,
                "cli_minus_call_ms": round(cli["wall_ms"] - a["call_ms"], 3),
                "residual_startup_exit_diff_ms": rem_ms,
                "load_frac_of_cli": round(a["load_ms"] / cli["wall_ms"], 4),
            }
            print(
                f"{name:12s} {t}T | cli={cli['wall_ms']:6.2f}ms ({cli['rss_mib']:5.1f}M,{cli['minflt']:5d}f) "
                f"| call={a['call_ms']:6.2f}ms load={a['load_ms']:5.2f}ms td={a['td_ms']:4.2f}ms rem={rem_ms:+5.2f}ms"
            )

    # 3. Syscall distribution (strace -f)
    for name in ("silesia", "wd-256"):
        gz = str(S / "corpus" / f"{name}.gz")
        data["strace"][f"{name}_4t_devnull"] = strace_summary([CLI, "-p", "4", gz], "/dev/null")
        data["strace"][f"{name}_10t_devnull"] = strace_summary([CLI, "-p", "10", gz], "/dev/null")
        w = data["strace"][f"{name}_4t_devnull"]["stdout_writes"]
        sc = data["strace"][f"{name}_4t_devnull"]["syscall_counts"]
        sc10 = data["strace"][f"{name}_10t_devnull"]["syscall_counts"]
        print(
            f"strace {name} 4T: clone3={sc.get('clone3',0)} read={sc.get('read',0)} "
            f"write={w['n_writes']} (<=128K:{w['le_128k']} 512K-2M:{w['512k_to_2m']} gt2M:{w['gt_2m']} med:{w['median_bytes']//1024}K)"
        )
        print(
            f"strace {name} 10T: clone3={sc10.get('clone3',0)} mmap={sc10.get('mmap',0)} munmap={sc10.get('munmap',0)}"
        )

    # 4. Delivery targets: /dev/null vs file -o vs pipe
    for name in ("silesia", "wd-256"):
        gz = str(S / "corpus" / f"{name}.gz")
        tmp_out = S / f"out-{name}.raw"
        devnull = launch_stats([CLI, "-p", "4", gz], "/dev/null", reps=7)
        file_o = launch_stats([CLI, "-f", "-o", str(tmp_out), "-p", "4", gz], "/dev/null", reps=7)
        tmp_out.unlink(missing_ok=True)
        # pipe to cat > /dev/null
        pipe_res = launch_stats(["/bin/bash", "-c", f"'{CLI}' -p 4 '{gz}' | cat > /dev/null"], "/dev/null", reps=7)
        data["outputs"][name] = {"devnull": devnull, "file_o": file_o, "pipe_cat": pipe_res}
        print(
            f"outputs {name} 4T: /dev/null={devnull['wall_ms']:.2f}ms  -o file={file_o['wall_ms']:.2f}ms  pipe|cat={pipe_res['wall_ms']:.2f}ms"
        )

    # Also measure API-only with --version startup note
    print(f"startup: --version={data['startup']['version']['wall_ms']:.2f}ms tiny_1T={data['startup']['tiny_100b_1t']['wall_ms']:.2f}ms tiny_4T={data['startup']['tiny_100b_4t']['wall_ms']:.2f}ms")

    OUT.write_text(json.dumps(data, indent=2) + "\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Controlled cold-subprocess mirrored-pair VM harness using tiny C `target/launch`
(avoiding Python RSS floor), Linux `/proc/self/status` VmHWM/VmRSS/RssAnon/VmSize
residency collector, strace allocator/clone census, deterministic Valgrind Cachegrind,
CLI Layout D/J non-regression, and RLIMIT_AS fallible-OOM verifier.

Usage:
  python3 bench_stream.py baseline --ref-bin target/bin_0_1_3 [--pairs 3] [--out PATH]
  python3 bench_stream.py ab --ref-bin target/bin_0_1_3 --cand-bin PATH [--pairs 4] [--out PATH]
  python3 bench_stream.py fresh-nonreg --ref-bin target/bin_0_1_3 --cand-bin PATH [--pairs 4] [--out PATH]
  python3 bench_stream.py cli --ref-cli target/upigz_0_1_3 --cand-cli PATH [--pairs 4] [--out PATH]
  python3 bench_stream.py cachegrind --bin PATH --label TAG [--out PATH]
  python3 bench_stream.py strace --bin PATH --label TAG [--out PATH]
  python3 bench_stream.py oom --bin PATH
"""

import argparse
import json
import math
import os
import re
import resource
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
WORKLOAD_DIR = ROOT / "target/workloads"
EVIDENCE_DIR = ROOT / "research/resource_model/evidence"
LAUNCH = ROOT / "target/launch"

CORE_TRAIN = [
    "wd_like_64m",
    "silesia_like_64m",
    "long_match_32m",
    "short_match_32m",
    "single_chunk_4m",
    "stored_mixed_16m",
]
CORE_HELDOUT = [
    "marker_persist_32m",
    "marker_extinct_32m",
    "balanced_32m",
    "imbalanced_32m",
    "multi_chunk_16m",
    "dynamic_only_16m",
]
FRESH_STRESS = [
    "wd_like_128m",
    "mm_lead2b_wd32m",
    "mm_8x_wd32m",
    "stored_32m",
]
STREAM_STRESS = [
    "wd_like_256m",
    "silesia_like_128m",
    "high_ratio_128m",
    "low_ratio_32m",
    "concat_16x_wd64m",
    "concat_4x_mixed64m",
]
ALL_STREAM_WLS = CORE_TRAIN + CORE_HELDOUT + FRESH_STRESS + STREAM_STRESS

# Representative balanced subset for fast iterative A/B (covers train + heldout + ratio extremes + concat + i9 analogs)
ITER_WLS = [
    "wd_like_256m",
    "wd_like_128m",
    "silesia_like_128m",
    "silesia_like_64m",
    "high_ratio_128m",
    "low_ratio_32m",
    "short_match_32m",
    "imbalanced_32m",
    "stored_32m",
    "stored_mixed_16m",
    "concat_16x_wd64m",
    "concat_4x_mixed64m",
    "mm_8x_wd32m",
    "single_chunk_4m",
]

T95 = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
    2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
]


def t_crit(df):
    if df <= 0:
        return 12.706
    return T95[min(df, len(T95)) - 1]


def split_of(wl):
    if wl in CORE_TRAIN:
        return "train"
    if wl in CORE_HELDOUT:
        return "heldout"
    if wl in FRESH_STRESS:
        return "heldout_fresh"
    return "heldout_stream"


def run_via_launch(cmd, env=None):
    """Execute `cmd` via `target/launch` so child `ru_maxrss` is uncontaminated by Python."""
    with tempfile.NamedTemporaryFile(prefix="upigz_err_", delete=False) as tf:
        err_path = tf.name
    try:
        out = subprocess.check_output(
            [str(LAUNCH), "/dev/null", err_path, *cmd],
            text=True,
            env=env,
        ).strip()
        parts = out.split()
        rc = int(parts[0])
        wall_ns = int(parts[1])
        cpu_us = int(parts[2])
        max_rss_kib = int(parts[3])
        minflt = int(parts[4])
        err_txt = Path(err_path).read_text().strip()
        if rc != 0:
            raise RuntimeError(f"cmd exited {rc}: {cmd}\n{err_txt}")
        return rc, wall_ns, cpu_us, max_rss_kib, minflt, err_txt
    finally:
        try:
            os.unlink(err_path)
        except OSError:
            pass


def run_probe(bin_path, gz_path, threads, contract="stream", chunk_kib=0, check_crc=False):
    env = os.environ.copy()
    if check_crc:
        env["UPIGZ_CHECK_CRC"] = "1"
    else:
        env.pop("UPIGZ_CHECK_CRC", None)
    _, wall_ns, cpu_us, max_rss_kib, minflt, err_txt = run_via_launch(
        [str(bin_path), "probe-stream", str(gz_path), str(threads), contract, str(chunk_kib)],
        env=env,
    )
    info = json.loads(err_txt.splitlines()[-1])
    info["wall_s"] = wall_ns / 1e9
    info["call_s"] = info["call_ns"] / 1e9
    info["drop_inc_s"] = info["drop_inc_ns"] / 1e9
    info["cpu_s"] = cpu_us / 1e6
    info["rss_mib"] = max_rss_kib / 1024.0
    info["hwm_mib"] = info["post_dec_hwm_kib"] / 1024.0
    info["retained_mib"] = info["post_dec_rss_kib"] / 1024.0
    info["in_rss_mib"] = info["post_in_rss_kib"] / 1024.0
    info["drop_rss_mib"] = info["post_drop_rss_kib"] / 1024.0
    info["minflt"] = minflt
    return info


def run_cli(cli_path, gz_path, threads):
    _, wall_ns, cpu_us, max_rss_kib, minflt, _ = run_via_launch(
        [str(cli_path), "-p", str(threads), str(gz_path)]
    )
    return {
        "call_s": wall_ns / 1e9,
        "cpu_s": cpu_us / 1e6,
        "rss_mib": max_rss_kib / 1024.0,
        "minflt": minflt,
    }


def paired_ratio_ci(cand_vals, ref_vals):
    logs = [math.log(max(c, 1e-12) / max(r, 1e-12)) for c, r in zip(cand_vals, ref_vals)]
    if len(logs) >= 4 and len(logs) % 2 == 0:
        blocks = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    else:
        blocks = logs
    m = statistics.mean(blocks)
    sd = statistics.stdev(blocks) if len(blocks) > 1 else 0.0
    h = t_crit(len(blocks) - 1) * sd / math.sqrt(len(blocks)) if len(blocks) > 1 else 0.0
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def run_mirrored(arms, pairs):
    for _, fn in arms:
        fn()
    samples = {lbl: [] for lbl, _ in arms}
    for _ in range(pairs):
        for lbl, fn in arms:
            samples[lbl].append(fn())
        for lbl, fn in reversed(arms):
            samples[lbl].append(fn())
    return samples


def verify_crc_parity(ref_bin, cand_bin, workloads, threads_list, contract="stream"):
    checked = 0
    for wl in workloads:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        ref = run_probe(ref_bin, gz, 1, contract, 0, check_crc=True)
        for t in threads_list:
            cand = run_probe(cand_bin, gz, t, contract, 0, check_crc=True)
            if cand["decoded_bytes"] != ref["decoded_bytes"] or cand["crc"] != ref["crc"]:
                raise RuntimeError(
                    f"PARITY FAIL on {wl} {contract} t={t}: "
                    f"ref=({ref['decoded_bytes']}, {ref['crc']}) cand=({cand['decoded_bytes']}, {cand['crc']})"
                )
            checked += 1
    print(f"Preflight CRC-32 parity ({contract}): {checked}/{checked} EXACT.", file=sys.stderr)


def cmd_baseline(args):
    ref_bin = Path(args.ref_bin).resolve()
    wls = ALL_STREAM_WLS if args.all else ITER_WLS
    threads_list = [1, 2, 4, 10, 20]
    rows = []
    print(f"{'workload':18} {'t':>2} | {'GB/s':>6} {'call_ms':>7} | {'HWM':>6} {'inRSS':>6} {'ovh':>6} {'ret':>6} {'minflt':>7}")
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        gz_bytes = gz.stat().st_size
        for t in threads_list:
            # 1 warmup + `pairs` samples
            run_probe(ref_bin, gz, t, "stream", 0)
            samps = [run_probe(ref_bin, gz, t, "stream", 0) for _ in range(args.pairs)]
            dec = samps[0]["decoded_bytes"]
            med_call = statistics.median(s["call_s"] for s in samps)
            med_cpu = statistics.median(s["cpu_s"] for s in samps)
            med_rss = statistics.median(s["rss_mib"] for s in samps)
            med_hwm = statistics.median(s["hwm_mib"] for s in samps)
            med_in = statistics.median(s["in_rss_mib"] for s in samps)
            med_ret = statistics.median(s["retained_mib"] for s in samps)
            med_drop = statistics.median(s["drop_rss_mib"] for s in samps)
            med_flt = statistics.median(s["minflt"] for s in samps)
            med_vmsz = statistics.median(s["post_dec_vmsize_kib"] / 1024.0 for s in samps)
            gbs = (dec / 1e9) / max(med_call, 1e-9)
            ovh = med_hwm - med_in
            print(
                f"{wl:18} {t:2d} | {gbs:6.2f} {med_call*1000:7.1f} | {med_hwm:6.2f} {med_in:6.2f} {ovh:+6.2f} {med_ret:6.2f} {med_flt:7.0f}"
            )
            rows.append({
                "workload": wl,
                "split": split_of(wl),
                "threads": t,
                "compressed_bytes": gz_bytes,
                "decoded_bytes": dec,
                "call_ms": med_call * 1000.0,
                "cpu_ms": med_cpu * 1000.0,
                "gb_s": gbs,
                "ru_maxrss_mib": med_rss,
                "vm_hwm_mib": med_hwm,
                "post_in_rss_mib": med_in,
                "decoder_overhead_mib": ovh,
                "post_dec_retained_mib": med_ret,
                "post_drop_rss_mib": med_drop,
                "vm_size_mib": med_vmsz,
                "minflt": med_flt,
            })
    out = Path(args.out) if args.out else EVIDENCE_DIR / "vm_baseline_stream_0_1_3.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(rows, indent=2) + "\n")
    print(f"\nWrote {len(rows)} baseline rows to {out}")


def cmd_ab(args):
    ref_bin = Path(args.ref_bin).resolve()
    cand_bin = Path(args.cand_bin).resolve()
    wls = ALL_STREAM_WLS if args.all else ITER_WLS
    threads_list = [int(x) for x in args.threads.split(",")]
    contract = args.contract
    verify_crc_parity(ref_bin, cand_bin, wls, threads_list, contract=contract)

    rows = []
    print(
        f"{'workload':18} {'t':>2} | {'ref->cnd GB/s':>13} | {'time_ratio [95% CI]':>24} | "
        f"{'RSS MiB (r->c)':>15} {'dRSS':>7} | {'flt_r':>6} | verdict"
    )
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for t in threads_list:
            arms = [
                ("ref", lambda g=gz, th=t: run_probe(ref_bin, g, th, contract, 0)),
                ("cand", lambda g=gz, th=t: run_probe(cand_bin, g, th, contract, 0)),
            ]
            s = run_mirrored(arms, args.pairs)
            dec = s["ref"][0]["decoded_bytes"]
            r_call = [x["call_s"] for x in s["ref"]]
            c_call = [x["call_s"] for x in s["cand"]]
            r_drop = [x["drop_inc_s"] for x in s["ref"]]
            c_drop = [x["drop_inc_s"] for x in s["cand"]]
            r_cpu = [x["cpu_s"] for x in s["ref"]]
            c_cpu = [x["cpu_s"] for x in s["cand"]]
            r_rss = [x["hwm_mib"] for x in s["ref"]]
            c_rss = [x["hwm_mib"] for x in s["cand"]]
            r_ovh = [x["hwm_mib"] - x["in_rss_mib"] for x in s["ref"]]
            c_ovh = [x["hwm_mib"] - x["in_rss_mib"] for x in s["cand"]]
            r_flt = [x["minflt"] for x in s["ref"]]
            c_flt = [x["minflt"] for x in s["cand"]]

            wr, wlo, whi = paired_ratio_ci(c_call, r_call)
            dr, dlo, dhi = paired_ratio_ci(c_drop, r_drop)
            cr, clo, chi = paired_ratio_ci(c_cpu, r_cpu)
            rr, rlo, rhi = paired_ratio_ci(c_rss, r_rss)
            ref_gbs = (dec / 1e9) / statistics.median(r_call)
            cand_gbs = (dec / 1e9) / statistics.median(c_call)
            med_r_rss = statistics.median(r_rss)
            med_c_rss = statistics.median(c_rss)
            med_r_ovh = statistics.median(r_ovh)
            med_c_ovh = statistics.median(c_ovh)
            flt_ratio = statistics.median(c_flt) / max(statistics.median(r_flt), 1.0)
            verdict = "FASTER" if whi < 1.0 else ("SLOWER" if wlo > 1.0 else "INCONCLUSIVE")
            rss_pct = (med_c_rss / med_r_rss - 1.0) * 100.0
            print(
                f"{wl:18} {t:2d} | {ref_gbs:5.2f}->{cand_gbs:5.2f}   | {wr:.3f}x [{wlo:.3f}, {whi:.3f}]  | "
                f"{med_r_rss:6.1f}->{med_c_rss:6.1f} {rss_pct:+6.1f}% | {flt_ratio:5.2f}x | {verdict}"
            )
            rows.append({
                "workload": wl,
                "split": split_of(wl),
                "contract": contract,
                "threads": t,
                "decoded_bytes": dec,
                "ref_gb_s": ref_gbs,
                "cand_gb_s": cand_gbs,
                "call_ratio": wr,
                "call_lo": wlo,
                "call_hi": whi,
                "drop_ratio": dr,
                "drop_lo": dlo,
                "drop_hi": dhi,
                "cpu_ratio": cr,
                "cpu_lo": clo,
                "cpu_hi": chi,
                "ref_rss_mib": med_r_rss,
                "cand_rss_mib": med_c_rss,
                "rss_ratio": rr,
                "rss_lo": rlo,
                "rss_hi": rhi,
                "ref_overhead_mib": med_r_ovh,
                "cand_overhead_mib": med_c_ovh,
                "ref_minflt": statistics.median(r_flt),
                "cand_minflt": statistics.median(c_flt),
                "verdict": verdict,
            })
    if args.out:
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(rows, indent=2) + "\n")
        print(f"\nWrote A/B receipt to {out}")


def cmd_cli(args):
    ref_cli = Path(args.ref_cli).resolve()
    cand_cli = Path(args.cand_cli).resolve()
    wls = ["wd_like_256m", "silesia_like_128m", "high_ratio_128m", "concat_16x_wd64m", "stored_32m"]
    threads_list = [int(x) for x in args.threads.split(",")]
    rows = []
    print(f"{'workload':18} {'t':>2} | {'time_ratio [95% CI]':>24} | {'RSS MiB (r->c)':>15} {'dRSS':>7} | verdict")
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for t in threads_list:
            arms = [
                ("ref", lambda g=gz, th=t: run_cli(ref_cli, g, th)),
                ("cand", lambda g=gz, th=t: run_cli(cand_cli, g, th)),
            ]
            s = run_mirrored(arms, args.pairs)
            wr, wlo, whi = paired_ratio_ci([x["call_s"] for x in s["cand"]], [x["call_s"] for x in s["ref"]])
            cr, clo, chi = paired_ratio_ci([x["cpu_s"] for x in s["cand"]], [x["cpu_s"] for x in s["ref"]])
            rr, rlo, rhi = paired_ratio_ci([x["rss_mib"] for x in s["cand"]], [x["rss_mib"] for x in s["ref"]])
            med_r = statistics.median(x["rss_mib"] for x in s["ref"])
            med_c = statistics.median(x["rss_mib"] for x in s["cand"])
            verdict = "FASTER" if whi < 1.0 else ("SLOWER" if wlo > 1.0 else "INCONCLUSIVE")
            print(
                f"{wl:18} {t:2d} | {wr:.3f}x [{wlo:.3f}, {whi:.3f}]  | {med_r:6.1f}->{med_c:6.1f} {(med_c/med_r-1)*100:+6.1f}% | {verdict}"
            )
            rows.append({
                "workload": wl,
                "threads": t,
                "call_ratio": wr,
                "call_lo": wlo,
                "call_hi": whi,
                "cpu_ratio": cr,
                "ref_rss_mib": med_r,
                "cand_rss_mib": med_c,
                "rss_ratio": rr,
                "rss_lo": rlo,
                "rss_hi": rhi,
                "verdict": verdict,
            })
    if args.out:
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(rows, indent=2) + "\n")
        print(f"\nWrote CLI A/B receipt to {out}")


def cmd_strace(args):
    bin_path = Path(args.bin).resolve()
    cases = [
        ("wd_like_128m", 4, "stream"),
        ("wd_like_128m", 10, "stream"),
        ("wd_like_128m", 20, "stream"),
        ("silesia_like_64m", 10, "stream"),
        ("silesia_like_64m", 20, "stream"),
        ("high_ratio_128m", 20, "stream"),
        ("concat_16x_wd64m", 10, "stream"),
        ("wd_like_128m", 4, "fresh"),
    ]
    rows = []
    for wl, t, contract in cases:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        with tempfile.NamedTemporaryFile(prefix="st_", delete=False) as tf:
            log_path = tf.name
        try:
            subprocess.run(
                [
                    "strace", "-f", "-e", "trace=mmap,mremap,munmap,clone,clone3",
                    "-o", log_path,
                    str(bin_path), "probe-stream", str(gz), str(t), contract, "0",
                ],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            lines = Path(log_path).read_text().splitlines()
            mmaps = [l for l in lines if " mmap(" in l and "MAP_ANONYMOUS" in l]
            heap_mmaps = [l for l in mmaps if "MAP_STACK" not in l and "PROT_NONE" not in l]
            heap_bytes = 0
            for l in heap_mmaps:
                m = re.search(r"mmap\([^,]+,\s*(\d+),", l)
                if m:
                    heap_bytes += int(m.group(1))
            mremaps = sum(1 for l in lines if " mremap(" in l)
            munmaps = sum(1 for l in lines if " munmap(" in l)
            clones = sum(
                1 for l in lines
                if (" clone(" in l or " clone3(" in l) and "ENOSYS" not in l and "=" in l
            )
            row = {
                "label": args.label,
                "workload": wl,
                "threads": t,
                "contract": contract,
                "heap_mmaps": len(heap_mmaps),
                "heap_mmap_mib": round(heap_bytes / 1048576.0, 2),
                "mremaps": mremaps,
                "munmaps": munmaps,
                "clones": clones,
            }
            print(
                f"{wl:18} {contract:6} t={t:2d} | heap_mmaps={len(heap_mmaps):3d} ({row['heap_mmap_mib']:6.1f} MiB) "
                f"| mremap={mremaps:3d} munmap={munmaps:3d} clone={clones:2d}"
            )
            rows.append(row)
        finally:
            try:
                os.unlink(log_path)
            except OSError:
                pass
    if args.out:
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(rows, indent=2) + "\n")
        print(f"\nWrote strace receipt to {out}")


def cmd_cachegrind(args):
    bin_path = Path(args.bin).resolve()
    cases = [
        ("multi_chunk_16m", 4, "stream"),
        ("multi_chunk_16m", 10, "stream"),
        ("dynamic_only_16m", 4, "stream"),
        ("stored_mixed_16m", 4, "stream"),
        ("single_chunk_4m", 4, "stream"),
        ("multi_chunk_16m", 4, "fresh"),
    ]
    rows = []
    for wl, t, contract in cases:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        with tempfile.NamedTemporaryFile(prefix="cg_", delete=False) as tf:
            cg_out = tf.name
        try:
            subprocess.run(
                [
                    "valgrind", "--tool=cachegrind", "--fair-sched=yes",
                    "--cache-sim=yes", "--branch-sim=yes",
                    f"--cachegrind-out-file={cg_out}",
                    str(bin_path), "run-fresh", str(gz), str(t), contract, "0",
                ],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            summary = {}
            events = []
            for line in Path(cg_out).read_text().splitlines():
                if line.startswith("events:"):
                    events = line.split()[1:]
                elif line.startswith("summary:"):
                    vals = [int(x) for x in line.split()[1:]]
                    summary = dict(zip(events, vals))
            row = {
                "label": args.label,
                "workload": wl,
                "threads": t,
                "contract": contract,
                "Ir": summary.get("Ir", 0),
                "Dr": summary.get("Dr", 0),
                "Dw": summary.get("Dw", 0),
                "D1mr": summary.get("D1mr", 0),
                "D1mw": summary.get("D1mw", 0),
                "DLmr": summary.get("DLmr", 0),
                "DLmw": summary.get("DLmw", 0),
                "Bc": summary.get("Bc", 0),
                "Bcm": summary.get("Bcm", 0),
            }
            print(
                f"{wl:18} {contract:6} t={t:2d} | Ir={row['Ir']/1e6:6.2f}M Dw={row['Dw']/1e6:5.2f}M "
                f"DLm={(row['DLmr']+row['DLmw'])/1e6:5.3f}M Bcm={row['Bcm']/1e6:5.3f}M"
            )
            rows.append(row)
        finally:
            try:
                os.unlink(cg_out)
            except OSError:
                pass
    if args.out:
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(rows, indent=2) + "\n")
        print(f"\nWrote cachegrind receipt to {out}")


def cmd_oom(args):
    """Test RLIMIT_AS fallible OOM handling on CLI `upigz` for streaming under tight address limits."""
    cli = Path(args.bin).resolve()
    cases = [
        ("wd_like_128m", [35, 50, 75, 100, 150], [1, 4, 10, 20]),
        ("high_ratio_128m", [25, 40, 60, 100], [1, 4, 10]),
        ("silesia_like_64m", [45, 60, 90, 140], [1, 4, 10]),
    ]
    total = 0
    aborts = 0
    for wl, limits_mib, threads_list in cases:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for lim in limits_mib:
            for t in threads_list:
                total += 1
                def set_lim(b=lim * 1024 * 1024):
                    resource.setrlimit(resource.RLIMIT_AS, (b, b))
                r = subprocess.run(
                    [str(cli), "-p", str(t), str(gz)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                    preexec_fn=set_lim,
                )
                if r.returncode < 0:
                    aborts += 1
                    print(f"ABORT! {wl} lim={lim}MiB t={t} rc={r.returncode} err={r.stderr.decode(errors='replace').strip()}")
                else:
                    status = "OK" if r.returncode == 0 else f"ERR({r.returncode}): {r.stderr.decode(errors='replace').strip()[:60]}"
                    if lim <= 60 and t in (1, 10):
                        print(f"  {wl:18} lim={lim:3d}MiB t={t:2d} -> {status}")
    print(f"\nRLIMIT_AS OOM matrix: {total - aborts}/{total} clean (aborts={aborts}).")
    if aborts > 0:
        sys.exit(1)


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("baseline")
    p.add_argument("--ref-bin", required=True)
    p.add_argument("--pairs", type=int, default=3)
    p.add_argument("--all", action="store_true")
    p.add_argument("--out")

    p = sub.add_parser("ab")
    p.add_argument("--ref-bin", required=True)
    p.add_argument("--cand-bin", required=True)
    p.add_argument("--contract", default="stream")
    p.add_argument("--threads", default="1,4,10,20")
    p.add_argument("--pairs", type=int, default=4)
    p.add_argument("--all", action="store_true")
    p.add_argument("--out")

    p = sub.add_parser("cli")
    p.add_argument("--ref-cli", required=True)
    p.add_argument("--cand-cli", required=True)
    p.add_argument("--threads", default="1,4,10,20")
    p.add_argument("--pairs", type=int, default=4)
    p.add_argument("--out")

    p = sub.add_parser("strace")
    p.add_argument("--bin", required=True)
    p.add_argument("--label", required=True)
    p.add_argument("--out")

    p = sub.add_parser("cachegrind")
    p.add_argument("--bin", required=True)
    p.add_argument("--label", required=True)
    p.add_argument("--out")

    p = sub.add_parser("oom")
    p.add_argument("--bin", required=True)

    args = ap.parse_args()
    if args.cmd == "baseline":
        cmd_baseline(args)
    elif args.cmd == "ab":
        cmd_ab(args)
    elif args.cmd == "cli":
        cmd_cli(args)
    elif args.cmd == "strace":
        cmd_strace(args)
    elif args.cmd == "cachegrind":
        cmd_cachegrind(args)
    elif args.cmd == "oom":
        cmd_oom(args)


if __name__ == "__main__":
    main()

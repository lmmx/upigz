#!/usr/bin/env python3
"""Evaluate opt-in `pay_once_fresh` against frozen_forecast.json and CP2 baselines.

Strictly serialized: never runs Valgrind Cachegrind concurrently with wall-clock timing.
Keeps streaming (`stream_reused`) strictly separate from fresh-output evaluation.
"""

import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path("/home/antigravity/lmmx/upigz/research/fresh_output_pay_once")
DATA = ROOT / "data"
CORP = Path("/home/antigravity/upigz-corpora")
BIN = Path("/home/antigravity/wt/fopo-target/release/upigz_fresh_pay_once")

ALL_CORPORA = [
    ("wd-256", CORP / "wd-256.json.gz"),
    ("wd-64", CORP / "wd-64.json.gz"),
    ("binary", CORP / "binary.tar.gz"),
    ("source", CORP / "source.tar.gz"),
    ("source-32", CORP / "source-32.tar.gz"),
    ("binary-32", CORP / "binary-32.tar.gz"),
    ("heldout-wd-tail", CORP / "heldout-wd-tail.json.gz"),
    ("heldout-docs", CORP / "heldout-docs.tar.gz"),
    ("heldout-elf-l9", CORP / "heldout-elf-l9.tar.gz"),
    ("heldout-logs-l1", CORP / "heldout-logs-l1.tar.gz"),
    ("heldout-small-1m", CORP / "heldout-small-1m.tar.gz"),
    ("heldout-multimember", CORP / "heldout-multimember.gz"),
    ("heldout-stored", CORP / "heldout-stored.gz"),
    ("cg_wd-16", CORP / "cg_wd-16.json.gz"),
    ("cg_source-8", CORP / "cg_source-8.tar.gz"),
    ("cg_binary-8", CORP / "cg_binary-8.tar.gz"),
    ("cg_heldout-docs-8", CORP / "cg_heldout-docs-8.tar.gz"),
    ("cg_heldout-elf-l9-8", CORP / "cg_heldout-elf-l9-8.tar.gz"),
    ("cg_heldout-logs-l1-8", CORP / "cg_heldout-logs-l1-8.tar.gz"),
    ("mm-lead2b-wd64", CORP / "mm-lead2b-wd64.gz"),
    ("mm-10x-wd", CORP / "mm-10x-wd.gz"),
    ("mm-bgzf-64k", CORP / "mm-bgzf-64k.gz"),
]


def run_cmd(cmd, capture=True):
    p = subprocess.run(cmd, text=True, capture_output=capture, check=True)
    return p.stdout, p.stderr


def stage_parity():
    print("=== Stage 1: Full Corpus Byte-Exact Parity (22 corpora x t=1,2,4,10 = 88 cells) ===", flush=True)
    rows = []
    for name, path in ALL_CORPORA:
        if not path.exists():
            print(f"SKIP missing {path}", flush=True)
            continue
        out, _ = run_cmd([str(BIN), "parity", str(path), "1,2,4,10", str(1024 * 1024)])
        for line in out.strip().splitlines():
            rec = json.loads(line)
            rec["corpus"] = name
            rows.append(rec)
        print(f"  PASS {name} (t=1,2,4,10)", flush=True)
    (DATA / "prototype_parity.json").write_text(json.dumps(rows, indent=2))
    print(f"Total corpus parity cells PASSED: {len(rows)}", flush=True)
    return rows


def stage_single_memory():
    print("\n=== Stage 2: Isolated Fresh-Subprocess Memory, Faults & RSS Audit ===", flush=True)
    cases = [
        ("wd-256", CORP / "wd-256.json.gz", 4, 1024 * 1024),
        ("wd-256", CORP / "wd-256.json.gz", 10, 1024 * 1024),
        ("wd-64", CORP / "wd-64.json.gz", 4, 1024 * 1024),
        ("wd-64", CORP / "wd-64.json.gz", 2, 1024 * 1024),
        ("binary", CORP / "binary.tar.gz", 4, 1024 * 1024),
        ("source", CORP / "source.tar.gz", 4, 1024 * 1024),
        ("heldout-docs", CORP / "heldout-docs.tar.gz", 4, 1024 * 1024),
        ("heldout-elf-l9", CORP / "heldout-elf-l9.tar.gz", 4, 1024 * 1024),
        ("heldout-logs-l1", CORP / "heldout-logs-l1.tar.gz", 4, 1024 * 1024),
        ("heldout-stored", CORP / "heldout-stored.gz", 4, 1024 * 1024),
        ("heldout-multimember", CORP / "heldout-multimember.gz", 4, 1024 * 1024),
        ("mm-lead2b-wd64", CORP / "mm-lead2b-wd64.gz", 4, 1024 * 1024),
        ("mm-10x-wd", CORP / "mm-10x-wd.gz", 4, 1024 * 1024),
        ("mm-bgzf-64k", CORP / "mm-bgzf-64k.gz", 4, 1024 * 1024),
    ]
    rows = []
    for name, path, t, cb in cases:
        arms = ["pay_once_fresh", "w3_m3a_lin_composed"]
        if name == "wd-64" and t == 2:
            arms.append("w5_split_direct_2t")
        for arm in arms:
            out, _ = run_cmd([str(BIN), "single", arm, "fresh", str(path), str(t), str(cb)])
            rec = json.loads(out.strip())
            rec["corpus"] = name
            rows.append(rec)
            print(
                f"  {name:20s} t={t:2d} {arm:20s} call={rec['call_ms']:7.2f}ms drop={rec['drop_ms']:6.2f}ms "
                f"minflt={rec['call_minflt']:6d} HWM={rec['hwm_after_call_kib']/1024.0:6.1f}MiB "
                f"path={rec.get('po_path','-')}",
                flush=True,
            )

    # Separate streaming control (never counted as fresh-output gain).
    stream_rows = []
    for name, path in [
        ("wd-256", CORP / "wd-256.json.gz"),
        ("wd-64", CORP / "wd-64.json.gz"),
        ("binary", CORP / "binary.tar.gz"),
    ]:
        out, _ = run_cmd([str(BIN), "single", "w5_candidate", "stream", str(path), "4", str(1024 * 1024)])
        rec = json.loads(out.strip())
        rec["corpus"] = name
        stream_rows.append(rec)
        print(f"  [STREAM CONTROL SEPARATE] {name:10s} t=4 w5_candidate call={rec['call_ms']:7.2f}ms minflt={rec['call_minflt']}", flush=True)

    payload = {"fresh": rows, "stream_control_separate": stream_rows}
    (DATA / "prototype_single_memory.json").write_text(json.dumps(payload, indent=2))
    return payload


def parse_strace_log(text):
    stats = {
        "mmap_anon_cnt": 0,
        "mmap_anon_bytes": 0,
        "mmap_anon_ge128k_cnt": 0,
        "mmap_anon_ge128k_bytes": 0,
        "munmap_cnt": 0,
        "munmap_bytes": 0,
        "mremap_cnt": 0,
        "mremap_moved_cnt": 0,
        "mremap_new_bytes": 0,
        "madvise_cnt": 0,
        "madvise_dontneed_cnt": 0,
        "madvise_dontneed_bytes": 0,
        "brk_cnt": 0,
    }
    for line in text.splitlines():
        m = re.search(r"mmap\(([^,]+),\s*(\d+),\s*([^,]+),\s*([^,]+),\s*(-?\d+),", line)
        if m and "MAP_ANONYMOUS" in m.group(4) and int(m.group(5)) == -1:
            sz = int(m.group(2))
            stats["mmap_anon_cnt"] += 1
            stats["mmap_anon_bytes"] += sz
            if sz >= 128 * 1024:
                stats["mmap_anon_ge128k_cnt"] += 1
                stats["mmap_anon_ge128k_bytes"] += sz
            continue
        m = re.search(r"munmap\([^,]+,\s*(\d+)\)", line)
        if m:
            stats["munmap_cnt"] += 1
            stats["munmap_bytes"] += int(m.group(1))
            continue
        m = re.search(r"mremap\((0x[0-9a-f]+),\s*(\d+),\s*(\d+),.*\)\s*=\s*(0x[0-9a-f]+)", line)
        if m:
            stats["mremap_cnt"] += 1
            stats["mremap_new_bytes"] += int(m.group(3))
            if m.group(1) != m.group(4):
                stats["mremap_moved_cnt"] += 1
            continue
        m = re.search(r"madvise\([^,]+,\s*(\d+),\s*([^)]+)\)", line)
        if m:
            stats["madvise_cnt"] += 1
            if "MADV_DONTNEED" in m.group(2):
                stats["madvise_dontneed_cnt"] += 1
                stats["madvise_dontneed_bytes"] += int(m.group(1))
            continue
        if "brk(" in line:
            stats["brk_cnt"] += 1
    return stats


def stage_strace():
    print("\n=== Stage 3: strace Allocation Syscall Audit (pay_once_fresh) ===", flush=True)
    cases = [
        ("wd-256", CORP / "wd-256.json.gz", 4),
        ("wd-64", CORP / "wd-64.json.gz", 4),
        ("wd-64_t2", CORP / "wd-64.json.gz", 2),
        ("mm-lead2b-wd64", CORP / "mm-lead2b-wd64.gz", 4),
        ("mm-10x-wd", CORP / "mm-10x-wd.gz", 4),
        ("heldout-stored", CORP / "heldout-stored.gz", 4),
    ]
    rows = []
    for label, path, t in cases:
        p = subprocess.run(
            [
                "strace",
                "-f",
                "-e",
                "trace=mmap,munmap,mremap,madvise,brk",
                str(BIN),
                "single",
                "pay_once_fresh",
                "fresh",
                str(path),
                str(t),
                str(1024 * 1024),
            ],
            text=True,
            capture_output=True,
            check=True,
        )
        st = parse_strace_log(p.stderr)
        st["case"] = label
        st["arm"] = "pay_once_fresh"
        st["threads"] = t
        rows.append(st)
        print(
            f"  {label:16s} t={t} mmap_ge128k={st['mmap_anon_ge128k_cnt']:2d} ({st['mmap_anon_ge128k_bytes']/1e6:6.1f}MB) "
            f"munmap={st['munmap_cnt']:2d} ({st['munmap_bytes']/1e6:6.1f}MB) "
            f"mremap={st['mremap_cnt']:2d} (moved={st['mremap_moved_cnt']:2d})",
            flush=True,
        )
    (DATA / "prototype_strace.json").write_text(json.dumps(rows, indent=2))
    return rows


def run_cachegrind(arm, mode, path, threads, cb, ll_spec):
    out_file = Path(f"/tmp/cg_po_{os.getpid()}.out")
    if out_file.exists():
        out_file.unlink()
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--fair-sched=yes",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--I1=32768,8,64",
        "--D1=32768,8,64",
        f"--LL={ll_spec}",
        f"--cachegrind-out-file={out_file}",
        str(BIN),
        "cg",
        arm,
        mode,
        str(path),
        str(threads),
        str(cb),
    ]
    p = subprocess.run(cmd, text=True, capture_output=True, check=True)
    txt = out_file.read_text()
    out_file.unlink(missing_ok=True)
    events = None
    summary = None
    for line in txt.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:"):
            summary = [int(x) for x in line.split()[1:]]
    assert events and summary and len(events) == len(summary), "failed to parse cachegrind"
    return dict(zip(events, summary))


def stage_cachegrind():
    print("\n=== Stage 4: Valgrind Cachegrind (256 KiB L2, 2 MiB L3-share, 8 MiB 4T-share, 20 MiB L3) ===", flush=True)
    ll_configs = [
        ("256k_L2", "262144,4,64"),
        ("2m_L3share", "2097152,16,64"),
        ("8m_4t_share", "8388608,16,64"),
        ("20m_L3full", "20971520,20,64"),
    ]
    corpora = [
        ("cg_wd-16", CORP / "cg_wd-16.json.gz", 16_706_190),
        ("cg_binary-8", CORP / "cg_binary-8.tar.gz", 8_388_608),
    ]
    rows = []
    for cname, path, out_bytes in corpora:
        for ll_name, ll_spec in ll_configs:
            base = run_cachegrind("none", "fresh", path, 4, 1024 * 1024, ll_spec)
            for arm_name in ("pay_once_fresh", "w3_m3a_lin_composed"):
                raw_m = run_cachegrind(arm_name, "fresh", path, 4, 1024 * 1024, ll_spec)
                net = {k: max(0, raw_m[k] - base.get(k, 0)) for k in raw_m}
                dlmr_mb = net["DLmr"] * 64.0 / 1e6
                dlmw_mb = net["DLmw"] * 64.0 / 1e6
                rec = {
                    "corpus": cname,
                    "out_bytes": out_bytes,
                    "ll_config": ll_name,
                    "arm": arm_name,
                    "fair_sched": True,
                    "threads": 4,
                    "Ir": net["Ir"],
                    "Ir_per_B": net["Ir"] / out_bytes,
                    "Dr": net["Dr"],
                    "Dw": net["Dw"],
                    "D1mr": net["D1mr"],
                    "D1mw": net["D1mw"],
                    "DLmr": net["DLmr"],
                    "DLmw": net["DLmw"],
                    "DLmr_MB": round(dlmr_mb, 3),
                    "DLmw_MB": round(dlmw_mb, 3),
                    "DL_RW_MB": round(dlmr_mb + dlmw_mb, 3),
                    "Bc": net.get("Bc", 0),
                    "Bcm": net.get("Bcm", 0),
                }
                rows.append(rec)
                print(
                    f"  {cname:12s} {ll_name:11s} {arm_name:20s} Ir={net['Ir']/1e6:6.2f}M ({rec['Ir_per_B']:5.2f}/B) "
                    f"Dw={net['Dw']/1e6:5.2f}M DL_R={dlmr_mb:5.2f}MB DL_W={dlmw_mb:5.2f}MB "
                    f"DL_RW={dlmr_mb+dlmw_mb:5.2f}MB Bcm={net.get('Bcm',0)/1e6:5.3f}M",
                    flush=True,
                )
    (DATA / "prototype_cachegrind.json").write_text(json.dumps(rows, indent=2))
    return rows


def t_crit_95(df):
    table = {1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228}
    return table.get(df, 2.0)


def summarize_paired(rounds, key_a, key_b):
    logs = [math.log(r[key_b] / r[key_a]) for r in rounds]
    n = len(logs)
    mean = sum(logs) / n
    var = sum((x - mean) ** 2 for x in logs) / (n - 1) if n > 1 else 0.0
    se = math.sqrt(var / n) if n > 1 else 0.0
    tval = t_crit_95(n - 1) if n > 1 else 0.0
    lo = math.exp(mean - tval * se)
    hi = math.exp(mean + tval * se)
    gm = math.exp(mean)
    med_a = sorted(r[key_a] for r in rounds)[n // 2]
    med_b = sorted(r[key_b] for r in rounds)[n // 2]
    return {
        "n": n,
        "a_med_ms": round(med_a, 3),
        "b_med_ms": round(med_b, 3),
        "geomean_ratio": round(gm, 4),
        "ci95_lo": round(lo, 4),
        "ci95_hi": round(hi, 4),
    }


def stage_paired_ab():
    print("\n=== Stage 5: Indicative VM Paired Shuffled Fresh A/B (call_ms & drop_inc_ms separate) ===", flush=True)
    pairs = [
        ("wd-256_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "wd-256.json.gz", 4, 1024 * 1024, 7, 101),
        ("wd-64_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "wd-64.json.gz", 4, 1024 * 1024, 9, 102),
        ("wd-64_t2_vs_w3", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "wd-64.json.gz", 2, 1024 * 1024, 9, 103),
        ("wd-64_t2_vs_w5_s2t", "w5_split_direct_2t", "pay_once_fresh", CORP / "wd-64.json.gz", 2, 1024 * 1024, 9, 104),
        ("binary_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "binary.tar.gz", 4, 1024 * 1024, 9, 105),
        ("source_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "source.tar.gz", 4, 1024 * 1024, 9, 106),
        ("heldout-docs_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "heldout-docs.tar.gz", 4, 1024 * 1024, 9, 107),
        ("heldout-stored_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "heldout-stored.gz", 4, 1024 * 1024, 9, 108),
        ("mm-lead2b-wd64_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "mm-lead2b-wd64.gz", 4, 1024 * 1024, 9, 109),
        ("mm-10x-wd_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "mm-10x-wd.gz", 4, 1024 * 1024, 9, 110),
        ("mm-bgzf-64k_t4_cb64k", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "mm-bgzf-64k.gz", 4, 64 * 1024, 5, 111),
        ("mm-bgzf-64k_t4", "w3_m3a_lin_composed", "pay_once_fresh", CORP / "mm-bgzf-64k.gz", 4, 1024 * 1024, 7, 112),
    ]
    results = []
    for label, arm_a, arm_b, path, t, cb, n_rounds, seed in pairs:
        out, _ = run_cmd(
            [str(BIN), "paired", arm_a, arm_b, str(path), str(t), str(cb), str(n_rounds), str(seed)]
        )
        rounds = [json.loads(line) for line in out.strip().splitlines()]
        call_sum = summarize_paired(rounds, "a_call_ms", "b_call_ms")
        drop_sum = summarize_paired(rounds, "a_drop_inc_ms", "b_drop_inc_ms")
        rec = {
            "label": label,
            "baseline_arm": arm_a,
            "candidate_arm": arm_b,
            "threads": t,
            "chunk_bytes": cb,
            "call": call_sum,
            "drop_inc": drop_sum,
            "rounds": rounds,
        }
        results.append(rec)
        print(
            f"  {label:22s} call: {call_sum['a_med_ms']:7.2f} -> {call_sum['b_med_ms']:7.2f}ms "
            f"ratio={call_sum['geomean_ratio']:.4f} [{call_sum['ci95_lo']:.4f},{call_sum['ci95_hi']:.4f}] | "
            f"drop_inc ratio={drop_sum['geomean_ratio']:.4f}",
            flush=True,
        )
    (DATA / "prototype_paired_ab.json").write_text(json.dumps(results, indent=2))
    return results


def stage_scorecard(mem_payload, strace_rows, cg_rows, ab_rows):
    print("\n=== Stage 6: Strict Scorecard vs frozen_forecast.json ===", flush=True)
    ff = json.loads((ROOT / "frozen_forecast.json").read_text())
    checks = []

    def add(group, name, observed, rule, passed):
        checks.append({"group": group, "metric": name, "observed": observed, "rule": rule, "pass": bool(passed)})
        tag = "PASS" if passed else "MISS"
        print(f"  [{tag}] {group} | {name:32s} obs={observed} rule={rule}", flush=True)

    cg_idx = {(r["corpus"], r["ll_config"], r["arm"]): r for r in cg_rows}
    mem_idx = {(r["corpus"], r["threads"], r["arm"]): r for r in mem_payload["fresh"]}
    st_idx = {r["case"]: r for r in strace_rows}
    ab_idx = {r["label"]: r for r in ab_rows}

    dg = ff["deterministic_gates"]
    cg_wd_256 = cg_idx[("cg_wd-16", "256k_L2", "pay_once_fresh")]
    cg_wd_2m = cg_idx[("cg_wd-16", "2m_L3share", "pay_once_fresh")]
    cg_wd_2m_w3 = cg_idx[("cg_wd-16", "2m_L3share", "w3_m3a_lin_composed")]
    cg_bin_2m = cg_idx[("cg_binary-8", "2m_L3share", "pay_once_fresh")]
    cg_bin_2m_w3 = cg_idx[("cg_binary-8", "2m_L3share", "w3_m3a_lin_composed")]

    ir_ratio_wd = cg_wd_2m["Ir"] / dg["cg_wd_16_t4"]["w3_ir"]
    dw_ratio_wd = cg_wd_2m["Dw"] / dg["cg_wd_16_t4"]["w3_dw"]
    add("R2_CG", "cg_wd-16 Ir ratio", round(ir_ratio_wd, 4), f"<= {dg['cg_wd_16_t4']['gate_ir_ratio_max']}", ir_ratio_wd <= dg["cg_wd_16_t4"]["gate_ir_ratio_max"])
    add("R2_CG", "cg_wd-16 Dw ratio", round(dw_ratio_wd, 4), f"<= {dg['cg_wd_16_t4']['gate_dw_ratio_max']}", dw_ratio_wd <= dg["cg_wd_16_t4"]["gate_dw_ratio_max"])
    add("R2_CG", "cg_wd-16 256K L2 R+W (MB)", cg_wd_256["DL_RW_MB"], f"<= {dg['cg_wd_16_t4']['gate_ll256k_mb_max']}", cg_wd_256["DL_RW_MB"] <= dg["cg_wd_16_t4"]["gate_ll256k_mb_max"])
    add("R2_CG", "cg_wd-16 2M L3 R+W (MB)", cg_wd_2m["DL_RW_MB"], f"<= {dg['cg_wd_16_t4']['gate_ll2m_mb_max']}", cg_wd_2m["DL_RW_MB"] <= dg["cg_wd_16_t4"]["gate_ll2m_mb_max"])
    add("R2_CG_MATCHED", "cg_wd-16 2M L3 fair-sched ratio", round(cg_wd_2m["DL_RW_MB"] / cg_wd_2m_w3["DL_RW_MB"], 4), "<= 0.85", (cg_wd_2m["DL_RW_MB"] / cg_wd_2m_w3["DL_RW_MB"]) <= 0.85)

    ir_ratio_bin = cg_bin_2m["Ir"] / dg["cg_binary_8_t4"]["w3_ir"]
    lo, hi = dg["cg_binary_8_t4"]["pred_ir_ratio"]
    add("R2_CG", "cg_binary-8 Ir ratio", round(ir_ratio_bin, 4), f"in [{lo}, {hi}]", lo <= ir_ratio_bin <= hi)
    lo, hi = dg["cg_binary_8_t4"]["pred_ll2m_mb"]
    add("R2_CG", "cg_binary-8 2M L3 R+W (MB)", cg_bin_2m["DL_RW_MB"], f"in [{lo}, {hi}]", lo <= cg_bin_2m["DL_RW_MB"] <= hi)
    add("R2_CG_MATCHED", "cg_binary-8 2M L3 fair-sched ratio", round(cg_bin_2m["DL_RW_MB"] / cg_bin_2m_w3["DL_RW_MB"], 4), "<= 0.78", (cg_bin_2m["DL_RW_MB"] / cg_bin_2m_w3["DL_RW_MB"]) <= 0.78)
    add("R2_CG_MATCHED", "cg_binary-8 Bcm vs W3", cg_bin_2m["Bcm"], f"<= {cg_bin_2m_w3['Bcm']}", cg_bin_2m["Bcm"] <= cg_bin_2m_w3["Bcm"])

    m_256 = mem_idx[("wd-256", 4, "pay_once_fresh")]
    m_64 = mem_idx[("wd-64", 4, "pay_once_fresh")]
    m_lead = mem_idx[("mm-lead2b-wd64", 4, "pay_once_fresh")]
    m_10x = mem_idx[("mm-10x-wd", 4, "pay_once_fresh")]
    m_st = mem_idx[("heldout-stored", 4, "pay_once_fresh")]

    hwm_256 = round(m_256["hwm_after_call_kib"] / 1024.0, 2)
    add("R2_MEM", "wd-256 t4 minflt", m_256["call_minflt"], f"<= {dg['wd_256_t4']['gate_minflt_max']}", m_256["call_minflt"] <= dg["wd_256_t4"]["gate_minflt_max"])
    add("R2_MEM", "wd-256 t4 HWM (MiB)", hwm_256, f"<= {dg['wd_256_t4']['gate_hwm_mib_max']}", hwm_256 <= dg["wd_256_t4"]["gate_hwm_mib_max"])
    add("R2_MEM", "wd-256 t4 strace mremap", st_idx["wd-256"]["mremap_cnt"], f"<= {dg['wd_256_t4']['gate_mremap_max']}", st_idx["wd-256"]["mremap_cnt"] <= dg["wd_256_t4"]["gate_mremap_max"])
    add("R2_MEM", "wd-256 t4 strace munmap", st_idx["wd-256"]["munmap_cnt"], f"<= {dg['wd_256_t4']['pred_munmap_max']}", st_idx["wd-256"]["munmap_cnt"] <= dg["wd_256_t4"]["pred_munmap_max"])
    lo, hi = dg["wd_64_t4"]["pred_minflt"]
    add("R2_MEM", "wd-64 t4 minflt", m_64["call_minflt"], f"in [{lo}, {hi}]", lo <= m_64["call_minflt"] <= hi)
    add("R2_MEM", "mm-lead2b-wd64 t4 minflt", m_lead["call_minflt"], f"<= {dg['mm_lead2b_wd64_t4']['gate_minflt_max']}", m_lead["call_minflt"] <= dg["mm_lead2b_wd64_t4"]["gate_minflt_max"])
    lo, hi = dg["mm_10x_wd_t4"]["pred_minflt"]
    add("R2_MEM", "mm-10x-wd t4 minflt", m_10x["call_minflt"], f"in [{lo}, {hi}]", lo <= m_10x["call_minflt"] <= hi)
    add("R2_MEM", "mm-10x-wd t4 strace mremap", st_idx["mm-10x-wd"]["mremap_cnt"], f"<= {dg['mm_10x_wd_t4']['gate_mremap_max']}", st_idx["mm-10x-wd"]["mremap_cnt"] <= dg["mm_10x_wd_t4"]["gate_mremap_max"])
    lo, hi = dg["heldout_stored_t4"]["pred_minflt"]
    add("R2_MEM", "heldout-stored t4 minflt", m_st["call_minflt"], f"in [{lo}, {hi}]", lo <= m_st["call_minflt"] <= hi)

    r3_rules = [
        ("wd-256_t4", 0.93),
        ("wd-64_t4", 0.93),
        ("wd-64_t2_vs_w3", 0.85),
        ("wd-64_t2_vs_w5_s2t", 0.85),
        ("binary_t4", 0.93),
        ("heldout-docs_t4", 0.93),
        ("heldout-stored_t4", 0.15),
        ("mm-lead2b-wd64_t4", 0.55),
        ("mm-10x-wd_t4", 0.25),
        ("mm-bgzf-64k_t4_cb64k", 0.02),
        ("mm-bgzf-64k_t4", 0.02),
        ("source_t4", 1.05),
    ]
    for label, max_r in r3_rules:
        r = ab_idx[label]["call"]["geomean_ratio"]
        add("R3_VM", f"{label} call ratio", r, f"<= {max_r}", r <= max_r)

    lead_vs_64 = ab_idx["mm-lead2b-wd64_t4"]["call"]["b_med_ms"] / ab_idx["wd-64_t4"]["call"]["b_med_ms"]
    add("R2_MEM", "mm-lead2b / wd-64 ratio", round(lead_vs_64, 4), f"<= {dg['mm_lead2b_wd64_t4']['gate_vs_wd64_ratio_max']}", lead_vs_64 <= dg["mm_lead2b_wd64_t4"]["gate_vs_wd64_ratio_max"])

    scorecard = {
        "total_checks": len(checks),
        "passed": sum(1 for c in checks if c["pass"]),
        "failed": sum(1 for c in checks if not c["pass"]),
        "checks": checks,
    }
    (DATA / "scorecard.json").write_text(json.dumps(scorecard, indent=2))
    print(f"\nScorecard summary: {scorecard['passed']}/{scorecard['total_checks']} passed", flush=True)
    return scorecard


def main():
    DATA.mkdir(parents=True, exist_ok=True)
    stage_parity()
    mem = stage_single_memory()
    st = stage_strace()
    cg = stage_cachegrind()
    ab = stage_paired_ab()
    stage_scorecard(mem, st, cg, ab)


if __name__ == "__main__":
    main()

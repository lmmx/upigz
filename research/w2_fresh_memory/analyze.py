#!/usr/bin/env python3
"""Summarize raw w2_fresh_memory CSV outputs into JSON and Markdown tables,
and derive updated i9-10900K fresh-output memory floors for 3-5 and 8-10 GB/s."""

from __future__ import annotations

import csv
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

T95_DF10 = 2.228138851986277
FOUR_KIB = 4096
TWO_MIB = 2 * 1024 * 1024

# External anchor: lmmx/mibz2 i9-10900K measurement (cited in Wave 1 COST-MODEL.md)
I9_FREQ_GHZ = 4.9
I9_CORES = 10
I9_EFF_CORES_10T = 8.88  # Wave 1 cost-model sync_overhead = 0.014
I9_DDR4_BW_MID = 35.0    # GB/s mixed R+W dual-channel DDR4-2933/3200
I9_DDR4_BW_LOW = 32.0
I9_DDR4_BW_HIGH = 38.0
MIBZ2_KERN_CYC_4K = 3049.0
MIBZ2_USER_CYC_4K = 892.0
MIBZ2_TOT_CYC_4K = MIBZ2_KERN_CYC_4K + MIBZ2_USER_CYC_4K  # 3941 cyc / 4 KiB
MIBZ2_US_PER_4K = MIBZ2_TOT_CYC_4K / (I9_FREQ_GHZ * 1000.0)  # 0.804 us / 4 KiB
MIBZ2_KERN_US_PER_4K = MIBZ2_KERN_CYC_4K / (I9_FREQ_GHZ * 1000.0)  # 0.622 us / 4 KiB


def t95(n: int) -> float:
    if n == 11:
        return T95_DF10
    if n >= 2:
        # Rough fallback; suite always uses n=11.
        return 2.228 if n < 15 else 2.093
    return 0.0


def gm_ci(vals: list[float]) -> dict[str, float]:
    n = len(vals)
    logs = [math.log(max(v, 1e-9)) for v in vals]
    mean = sum(logs) / n
    var = sum((x - mean) ** 2 for x in logs) / (n - 1) if n > 1 else 0.0
    half = t95(n) * math.sqrt(var / n) if n > 1 else 0.0
    return {
        "n": n,
        "gm": math.exp(mean),
        "ci_lo": math.exp(mean - half),
        "ci_hi": math.exp(mean + half),
        "median": statistics.median(vals),
        "min": min(vals),
        "max": max(vals),
    }


def main() -> None:
    data_dir = Path("research/w2_fresh_memory/data")
    raw_csv = data_dir / "raw_rounds.csv"
    rss_csv = data_dir / "isolated_rss.csv"
    zcat_csv = data_dir / "zcat_rounds.csv"

    groups: dict[tuple[str, int, int, str], list[dict[str, float]]] = defaultdict(list)
    for csv_file in [raw_csv, data_dir / "deflate_s4_t24.csv"]:
        if not csv_file.exists():
            continue
        with csv_file.open() as f:
            for row in csv.DictReader(f):
                if int(row["round"]) == 0:
                    continue  # drop warmup round 0
                key = (row["workload"], int(row["scale"]), int(row["threads"]), row["arm"])
                groups[key].append({k: float(v) for k, v in row.items() if k not in ("workload", "arm")})

    summary: dict[str, object] = {"workloads": {}, "isolated_rss": {}, "zcat": {}}
    wl_out: dict[str, dict[str, object]] = {}

    for (wl, scale, threads, arm), rows in sorted(groups.items()):
        exact_bytes = rows[0]["exact_bytes"]
        call_ms = [r["call_wall_ms"] for r in rows]
        drop_ms = [r["drop_wall_ms"] for r in rows]
        tot_ms = [r["total_wall_ms"] for r in rows]
        usr_ms = [r["call_user_ms"] for r in rows]
        sys_ms = [r["call_sys_ms"] for r in rows]
        drop_sys_ms = [r["drop_sys_ms"] for r in rows]
        flt = [r["call_minflt"] for r in rows]
        drop_flt = [r["drop_minflt"] for r in rows]
        thp = [r["anon_huge_delta_kb"] for r in rows]
        touch_ms = [r["touch_wall_ms"] for r in rows]
        touch_sys = [r["touch_sys_ms"] for r in rows]
        touch_usr = [r["touch_user_ms"] for r in rows]
        touch_flt = [r["touch_minflt"] for r in rows]
        write_ms = [r["write_wall_ms"] for r in rows]
        pages_4k = math.ceil(exact_bytes / FOUR_KIB)

        c = gm_ci(call_ms)
        t = gm_ci(tot_ms)
        tc = gm_ci(touch_ms) if any(v > 0 for v in touch_ms) else None
        entry = {
            "workload": wl,
            "scale": scale,
            "threads": threads,
            "arm": arm,
            "exact_bytes": int(exact_bytes),
            "pages_4k": pages_4k,
            "call_wall_ms": c,
            "call_gbs": exact_bytes / (c["gm"] * 1e6),
            "call_gbs_lo": exact_bytes / (c["ci_hi"] * 1e6),
            "call_gbs_hi": exact_bytes / (c["ci_lo"] * 1e6),
            "drop_wall_ms": gm_ci(drop_ms),
            "drop_sys_ms_med": statistics.median(drop_sys_ms),
            "drop_minflt_mean": statistics.mean(drop_flt),
            "drop_ns_per_4k": (statistics.median(drop_ms) * 1e6) / pages_4k,
            "total_wall_ms": t,
            "total_gbs": exact_bytes / (t["gm"] * 1e6),
            "call_user_ms_med": statistics.median(usr_ms),
            "call_sys_ms_med": statistics.median(sys_ms),
            "call_minflt_mean": statistics.mean(flt),
            "anon_huge_delta_kb_med": statistics.median(thp),
            "touch_wall_ms": tc,
            "touch_ns_per_4k": (tc["gm"] * 1e6 / pages_4k) if tc else None,
            "touch_gbs": (exact_bytes / (tc["gm"] * 1e6)) if tc else None,
            "touch_user_ms_med": statistics.median(touch_usr) if tc else None,
            "touch_sys_ms_med": statistics.median(touch_sys) if tc else None,
            "touch_minflt_mean": statistics.mean(touch_flt) if tc else None,
            "write_wall_ms_med": statistics.median(write_ms) if any(v > 0 for v in write_ms) else None,
            "write_gbs_med": (exact_bytes / (statistics.median(write_ms) * 1e6))
            if any(v > 0 for v in write_ms)
            else None,
            "madvise_rc": int(rows[0]["madvise_rc"]),
            "thp_aligned": bool(int(rows[0]["thp_aligned"])),
        }
        wl_out.setdefault(f"{wl}_s{scale}_t{threads}", {})[arm] = entry

    summary["workloads"] = wl_out

    # Compute paired log-ratio CI vs fresh_calloc_direct and streaming_recycled for key slices
    paired_ratios: dict[str, dict[str, dict[str, float]]] = {}
    for bucket in ["memcpy_s4_t4", "memcpy_s1_t4", "deflate_s4_t4", "deflate_s1_t1"]:
        for ref_arm in ["fresh_calloc_direct", "fresh_calloc_slab", "streaming_recycled"]:
            wl, s_str, t_str = bucket.split("_")
            scale = int(s_str[1:])
            threads = int(t_str[1:])
            if (wl, scale, threads, ref_arm) not in groups:
                continue
            ref_by_r = {int(r["round"]): r["call_wall_ms"] for r in groups[(wl, scale, threads, ref_arm)]}
            for (gwl, gs, gt, arm), rows in groups.items():
                if (gwl, gs, gt) != (wl, scale, threads) or arm == ref_arm:
                    continue
                ratios = [r["call_wall_ms"] / ref_by_r[int(r["round"])] for r in rows if int(r["round"]) in ref_by_r]
                if len(ratios) >= 2:
                    paired_ratios.setdefault(bucket, {})[f"{arm}_vs_{ref_arm}"] = gm_ci(ratios)
    summary["paired_ratios"] = paired_ratios

    # Isolated RSS
    with rss_csv.open() as f:
        for row in csv.DictReader(f):
            key = f"{row['workload']}_s{row['scale']}_t{row['threads']}_{row['arm']}"
            summary["isolated_rss"][key] = {
                "maxrss_mib": int(row["maxrss_kb"]) / 1024.0,
                "minflt": int(row["minflt"]),
                "anon_huge_mib": int(row["anon_huge_delta_kb"]) / 1024.0,
                "call_wall_ms": float(row["call_wall_ms"]),
                "call_user_ms": float(row["call_user_ms"]),
                "call_sys_ms": float(row["call_sys_ms"]),
                "drop_wall_ms": float(row["drop_wall_ms"]),
                "drop_sys_ms": float(row["drop_sys_ms"]),
            }

    # Zcat rounds (prefer clean tiny-parent CSV for uncontaminated maxrss)
    zcat_use = data_dir / "zcat_clean_rss.csv"
    if not zcat_use.exists():
        zcat_use = zcat_csv
    zgroups: dict[str, list[dict[str, float]]] = defaultdict(list)
    with zcat_use.open() as f:
        for row in csv.DictReader(f):
            if int(row["round"]) == 0:
                continue
            zgroups[row["arm"]].append(
                {k: float(v) for k, v in row.items() if k != "arm"}
            )
    wd256_bytes = 268385295.0
    for arm, rows in sorted(zgroups.items()):
        w = gm_ci([r["wall_ms"] for r in rows])
        summary["zcat"][arm] = {
            "wall_ms": w,
            "mbs": wd256_bytes / (w["gm"] * 1e3),
            "mbs_lo": wd256_bytes / (w["ci_hi"] * 1e3),
            "mbs_hi": wd256_bytes / (w["ci_lo"] * 1e3),
            "user_ms_med": statistics.median([r["user_ms"] for r in rows]),
            "sys_ms_med": statistics.median([r["sys_ms"] for r in rows]),
            "minflt_mean": statistics.mean([r["minflt"] for r in rows]),
            "maxrss_mib_med": statistics.median([r["maxrss_kb"] for r in rows]) / 1024.0,
        }

    # Derive VM touch scaling (4 KiB and THP) across 1 -> 2 -> 4 threads on scale=4 (1.07 GB)
    touch_scaling: dict[str, object] = {}
    for arm_base in ["touch_4k_par", "touch_thp_par", "touch_thp_2m_par"]:
        pts = {}
        for t in [1, 2, 4]:
            e = wl_out.get(f"touch_s4_t{t}", {}).get(arm_base)
            if e:
                pts[str(t)] = {
                    "touch_wall_ms": e["touch_wall_ms"]["gm"],
                    "touch_gbs": e["touch_gbs"],
                    "ns_per_4k": e["touch_ns_per_4k"],
                    "sys_ms": e["touch_sys_ms_med"],
                    "usr_ms": e["touch_user_ms_med"],
                    "minflt": e["touch_minflt_mean"],
                    "drop_ms": e["drop_wall_ms"]["median"],
                    "drop_ns_per_4k": e["drop_ns_per_4k"],
                    "anon_huge_mib": e["anon_huge_delta_kb_med"] / 1024.0,
                }
        if "1" in pts and "4" in pts:
            speedup_4t = pts["1"]["touch_wall_ms"] / pts["4"]["touch_wall_ms"]
            touch_scaling[arm_base] = {"points": pts, "speedup_1_to_4": speedup_4t}
    summary["touch_scaling_s4"] = touch_scaling

    # Derive i9-10900K anchor extrapolation (clearly marked as EXTRAPOLATED!)
    vm_4k_1 = wl_out["touch_s4_t1"]["touch_4k_par"]
    vm_4k_4 = wl_out["touch_s4_t4"]["touch_4k_par"]
    vm_thp_1 = wl_out["touch_s4_t1"]["touch_thp_par"]
    vm_thp_4 = wl_out["touch_s4_t4"]["touch_thp_par"]
    vm_4k_drop_ns = statistics.median([vm_4k_1["drop_ns_per_4k"], vm_4k_4["drop_ns_per_4k"]])
    vm_thp_drop_ns = statistics.median([vm_thp_1["drop_ns_per_4k"], vm_thp_4["drop_ns_per_4k"]])
    vm_thp_speedup_vs_4k_1t = vm_4k_1["touch_ns_per_4k"] / vm_thp_1["touch_ns_per_4k"]
    vm_thp_speedup_vs_4k_4t = vm_4k_4["touch_ns_per_4k"] / vm_thp_4["touch_ns_per_4k"]
    vm_4k_scaling_1_to_4 = vm_4k_1["touch_ns_per_4k"] / vm_4k_4["touch_ns_per_4k"]

    # i9-10900K pure page-fault CPU cost anchored by mibz2 (3049 kern + 892 user = 3941 cyc / 4 KiB)
    # At 4.9 GHz, 3941 cyc = 0.804 us / 4 KiB = 5.09 GB/s per core pure fault+zero!
    i9_1core_fault_gbs = FOUR_KIB / (MIBZ2_US_PER_4K * 1e-3 * 1e6)  # ~5.09 GB/s
    i9_10core_ideal_fault_gbs = i9_1core_fault_gbs * I9_EFF_CORES_10T
    # Extrapolated using VM 1->4T scaling ratio for kernel contention:
    # (Parallel fault efficiency e_4 = speedup_1_to_4 / 4)
    eff_4t_4k = vm_4k_scaling_1_to_4 / 4.0
    # Effective drop ns/4KiB scaled from VM clock? Show raw VM drop_ns AND i9-scaled band!
    summary["i9_extrapolation"] = {
        "anchor_mibz2": {
            "kern_cyc_4k": MIBZ2_KERN_CYC_4K,
            "user_cyc_4k": MIBZ2_USER_CYC_4K,
            "total_cyc_4k": MIBZ2_TOT_CYC_4K,
            "us_per_4k_at_4_9ghz": MIBZ2_US_PER_4K,
            "cyc_per_byte": MIBZ2_TOT_CYC_4K / FOUR_KIB,
            "ns_per_byte_1core": MIBZ2_US_PER_4K * 1000.0 / FOUR_KIB,
            "single_core_pure_fault_gbs": i9_1core_fault_gbs,
            "ten_core_ideal_fault_gbs": i9_10core_ideal_fault_gbs,
            "drop_vm_4k_ns_per_4k": vm_4k_drop_ns,
            "drop_vm_thp_ns_per_4k": vm_thp_drop_ns,
            "vm_4k_scaling_1_to_4": vm_4k_scaling_1_to_4,
            "vm_4k_parallel_eff_4t": eff_4t_4k,
            "vm_thp_speedup_vs_4k_1t": vm_thp_speedup_vs_4k_1t,
            "vm_thp_speedup_vs_4k_4t": vm_thp_speedup_vs_4k_4t,
        },
        "target_budgets_10t": [],
    }

    for target_gbs in [3.0, 4.0, 5.0, 8.0, 9.0, 10.0]:
        total_cpu_cyc_b = I9_EFF_CORES_10T * I9_FREQ_GHZ / target_gbs
        pf_cpu_cyc_b_4k = MIBZ2_TOT_CYC_4K / FOUR_KIB  # 0.962 cyc/B
        pf_cores_4k = target_gbs / i9_1core_fault_gbs
        pf_rate_4k_mps = target_gbs * 1e9 / FOUR_KIB / 1e6
        ns_per_4k_wall = 1000.0 / pf_rate_4k_mps
        # THP scales total fault+zero overhead by VM's measured 4T THP ratio (conservative note!)
        pf_cpu_cyc_b_thp = pf_cpu_cyc_b_4k / vm_thp_speedup_vs_4k_1t
        dram_budget_b_b = I9_DDR4_BW_MID / target_gbs
        summary["i9_extrapolation"]["target_budgets_10t"].append(
            {
                "target_gbs": target_gbs,
                "wall_ns_per_b": 1.0 / target_gbs,
                "total_cpu_cyc_b": total_cpu_cyc_b,
                "pf_4k_cpu_cyc_b": pf_cpu_cyc_b_4k,
                "pf_4k_pct_of_10t_cpu": 100.0 * pf_cpu_cyc_b_4k / total_cpu_cyc_b,
                "pf_4k_cores_burned": pf_cores_4k,
                "pf_4k_faults_per_sec_M": pf_rate_4k_mps,
                "pf_4k_ns_per_fault_budget": ns_per_4k_wall,
                "pf_thp_est_cyc_b_from_vm_1t_ratio": pf_cpu_cyc_b_thp,
                "dram_budget_b_b_at_35gbs": dram_budget_b_b,
                "remaining_aux_dram_after_1_5_out_and_0_15_in": dram_budget_b_b - 1.50 - 0.15,
            }
        )

    out_path = data_dir / "summary.json"
    out_path.write_text(json.dumps(summary, indent=2) + "\n")
    print(f"Wrote {out_path}")

    print("\n=== I9-10900K ANCHOR SUMMARY (EXTRAPOLATED) ===")
    a = summary["i9_extrapolation"]["anchor_mibz2"]
    print(f"mibz2 anchor: {a['total_cyc_4k']:.0f} cyc/4KiB = {a['us_per_4k_at_4_9ghz']:.3f} us/4KiB = {a['single_core_pure_fault_gbs']:.2f} GB/s per core")
    print(f"VM 4K 1->4T scaling: {a['vm_4k_scaling_1_to_4']:.2f}x (eff={a['vm_4k_parallel_eff_4t']:.2f})")
    print(f"VM THP vs 4K speedup: 1T={a['vm_thp_speedup_vs_4k_1t']:.2f}x, 4T={a['vm_thp_speedup_vs_4k_4t']:.2f}x")
    print(f"VM munmap/drop median: 4K={a['drop_vm_4k_ns_per_4k']:.1f} ns/4KiB, THP={a['drop_vm_thp_ns_per_4k']:.1f} ns/4KiB")
    for row in summary["i9_extrapolation"]["target_budgets_10t"]:
        print(
            f"Target {row['target_gbs']:4.1f} GB/s: tot_cpu={row['total_cpu_cyc_b']:5.2f} cyc/B, "
            f"pf4k={row['pf_4k_cpu_cyc_b']:.2f} cyc/B ({row['pf_4k_pct_of_10t_cpu']:4.1f}%, {row['pf_4k_cores_burned']:.2f} cores), "
            f"faults={row['pf_4k_faults_per_sec_M']:.2f}M/s ({row['pf_4k_ns_per_fault_budget']:.0f} ns/flt), "
            f"DRAM_bud={row['dram_budget_b_b_at_35gbs']:.2f} B/B (aux={row['remaining_aux_dram_after_1_5_out_and_0_15_in']:.2f})"
        )


if __name__ == "__main__":
    main()

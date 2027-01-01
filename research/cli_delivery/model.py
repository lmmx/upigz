#!/usr/bin/env python3
"""Prospective CLI delivery cost model for upigz 0.1.5 -> M1 / M2.

Uses ONLY pre-implementation baseline measurements (evidence/physical_gap.json,
evidence/vm_baseline_profile.json, evidence/micro_io_vm.json) to freeze predicted
CLI wall-time ratios, throughput, and peak RSS deltas BEFORE any edit to src/.
"""

import json
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parent / "evidence"
OUT = EVIDENCE / "cli_forecasts_frozen.json"

RAW_BYTES = {
    "silesia": 211957760,
    "wd-256": 268385295,
    "wd-race": 1342125409,
    "small_64k": 65536,
    "small_512k": 524288,
}
GZ_BYTES = {
    "silesia": 68238516,
    "wd-256": 40095641,
    "wd-race": 194936431,
    "small_64k": 11531,
    "small_512k": 89431,
}


def main():
    phys = json.loads((EVIDENCE / "physical_gap.json").read_text())
    vm = json.loads((EVIDENCE / "vm_baseline_profile.json").read_text())
    mio = json.loads((EVIDENCE / "micro_io_vm.json").read_text())

    # Measured VM savings from micro_io_vm.json (serial Input::open -> M1 / M2)
    # Note: M2 replaces whole-file read_to_end with reused ~1.1 MiB read_at buffers overlapped
    # with Pass-1/Pass-2 decode and removes the separate find_chunks thread::scope barrier.
    # Conservative residual exposed cost of M2:
    # - first-chunk header + Horizon peek + read_at: ~0.4-0.8 ms (VM) / ~0.3-0.5 ms (i9)
    # - per-chunk read_at CPU overlapped across workers: total CPU ~0.16 ms/MB (VM) / ~0.08 ms/MB (i9)
    #   (from page cache memcpy into L2/L3-hot buffer, vs 0.60 ms/MB VM / 0.325 ms/MB i9 with faults)
    # - exposed wall penalty from overlapped read_at CPU / T_eff: (cpu_m2 / T_eff) + peek_ms
    # - saved input unmap/exit_group teardown: ~0.05 ms/MB (VM) / ~0.025 ms/MB (i9)
    # - saved separate find_chunks thread::scope spawn/join barrier (multi-thread): ~0.3-1.0 ms (i9 at 10-20T)

    vm_cells = []
    for corpus in ("silesia", "wd-256"):
        cb_mb = GZ_BYTES[corpus] / 1e6
        ub = RAW_BYTES[corpus]
        serial_ms = mio[corpus]["serial_read"]["wall_ms"]
        m1_4t_ms = mio[corpus]["m1_par_4t"]["wall_ms"]
        m2_4t_cpu = mio[corpus]["m2_4t_1m_128k"]["read_cpu_ms"]
        m2_2t_cpu = mio[corpus]["m2_2t_1m_128k"]["read_cpu_ms"]
        m2_rss_drop = mio[corpus]["serial_read"]["rss_mib"] - mio[corpus]["m2_4t_1m_128k"]["rss_mib"]
        # subtract ~1 MiB per worker actually retained in scratch during decode
        for t in (1, 2, 4):
            base_cli = vm["phases"][corpus][str(t)]["cli"]["wall_ms"]
            base_load = vm["phases"][corpus][str(t)]["stream_api"]["api"]["load_ms"]
            base_rss = vm["phases"][corpus][str(t)]["cli"]["rss_mib"]
            if t == 1:
                # 1T stays on Input::open + decode_direct_to (untouched)
                vm_cells.append({
                    "workload": corpus,
                    "threads": t,
                    "candidate": "M2_file_stream",
                    "split": "guard",
                    "predicted_ratio": 1.000,
                    "predicted_saved_ms": 0.0,
                    "predicted_rss_delta_mib": 0.0,
                    "note": "1T keeps Input::open + direct.rs unchanged",
                })
                continue
            # M1 prediction: only reduces load_ms by serial - m1_par
            m1_save = max(0.0, serial_ms - (mio[corpus]["m1_par_2t"]["wall_ms"] if t == 2 else m1_4t_ms))
            # M2 prediction: removes base_load + input unmap (~0.04 ms/MB), adds first-chunk peek (0.6 ms)
            # + overlapped read_at wall fraction (~0.5 * m2_cpu / t) + finder barrier saving (0.3 ms)
            m2_cpu = m2_2t_cpu if t == 2 else m2_4t_cpu
            # On 4-vCPU VM, read_at CPU (~12-18 ms total) divided over effective decode concurrency
            # plus 5% boundary/extra-copy safety margin
            m2_added_ms = 0.6 + (m2_cpu * 0.70 / t)
            m2_teardown_saved = 0.04 * cb_mb + 0.3
            m2_saved = base_load + m2_teardown_saved - m2_added_ms
            pred_cand = base_cli - m2_saved
            vm_cells.append({
                "workload": corpus,
                "threads": t,
                "candidate": "M2_file_stream",
                "split": "primary",
                "base_cli_ms": round(base_cli, 2),
                "predicted_cand_ms": round(pred_cand, 2),
                "predicted_saved_ms": round(m2_saved, 2),
                "predicted_ratio": round(pred_cand / base_cli, 4),
                "predicted_throughput_gain_pct": round(100.0 * (base_cli / pred_cand - 1.0), 1),
                "predicted_rss_delta_mib": round(-(cb_mb * 0.95 - (1.15 * t)), 1),
                "m1_predicted_ratio": round((base_cli - m1_save) / base_cli, 4),
            })

    # Small-input guards: below chunk size, falls back cleanly -> ratio ~1.00
    for corpus in ("small_64k", "small_512k"):
        for t in (1, 4):
            vm_cells.append({
                "workload": corpus,
                "threads": t,
                "candidate": "M2_file_stream",
                "split": "guard",
                "predicted_ratio": 1.000,
                "predicted_saved_ms": 0.0,
                "predicted_rss_delta_mib": 0.0,
                "note": "Below multi-chunk threshold; falls back to Input::read_from_file + decode_to",
            })

    # Physical i9-10900K prospective projections (from qual_0_1_5_rerun & compete_0_1_5)
    # Scaling assumptions (stated explicitly, not tuned after candidate data):
    # - i9 page-cache memcpy without anon faults: ~0.08 ms/MB CPU (vs 0.325 ms/MB with anon faults)
    #   (VM measured 0.16 ms/MB m2_1t vs 0.60 ms/MB serial_read -> ~3.7x-4.0x ratio)
    # - i9 effective decode concurrency T_eff from qual_0_1_5_rerun CPUs busy (stream):
    #   4T -> 3.8, 10T -> 9.3, 20T -> 15.6
    # - Input anonymous VMA teardown (exit_group/munmap): ~0.025 ms/MB (part of rem)
    # - Separate find_chunks thread::scope barrier eliminated: ~0.2 ms (4T), ~0.6 ms (10T), ~1.2 ms (20T)
    # - Added first-chunk peek + header + tail overhead: ~0.5 ms
    i9_cells = []
    for corpus in ("silesia", "wd-256"):
        cb_mb = GZ_BYTES[corpus] / 1e6
        ub = RAW_BYTES[corpus]
        qrows = {r["threads"]: r for r in phys["qual_0_1_5_rerun"][corpus]["rows"]}
        for t in (1, 4, 10, 20):
            qr = qrows[t]
            base_cli = qr["cli_wall_ms"]
            base_load = qr["load_ms"]
            if t == 1:
                i9_cells.append({
                    "workload": corpus,
                    "threads": t,
                    "candidate": "M2_file_stream",
                    "split": "guard",
                    "base_cli_ms": round(base_cli, 2),
                    "predicted_cand_ms": round(base_cli, 2),
                    "predicted_ratio": 1.000,
                    "predicted_throughput_gain_pct": 0.0,
                    "predicted_rss_delta_mib": 0.0,
                })
                continue
            t_eff = {4: 3.8, 10: 9.3, 20: 15.6}[t]
            barrier_save = {4: 0.2, 10: 0.6, 20: 1.2}[t]
            teardown_save = 0.025 * cb_mb
            m2_cpu_i9 = 0.085 * cb_mb
            m2_added = 0.5 + (m2_cpu_i9 / t_eff)
            # conservative range: [0.75 * m2_saved, 1.05 * m2_saved]
            saved = base_load + teardown_save + barrier_save - m2_added
            pred_cand = base_cli - saved
            # M2 peak RSS drops whole compressed file (gz_bytes) minus small per-worker in_buf (~1.1 MiB * active)
            # Wait: 0.1.5 already keeps p1s/toks/outs; at 20T with 256 KiB chunks, local_in is ~0.35 MiB/worker!
            in_buf_mb = 0.35 * t if (t >= 10 and cb_mb >= 6.0) else 1.15 * t
            rss_delta = -(GZ_BYTES[corpus] / (1024 * 1024) - in_buf_mb)
            i9_cells.append({
                "workload": corpus,
                "threads": t,
                "candidate": "M2_file_stream",
                "split": "primary",
                "base_cli_ms": round(base_cli, 2),
                "base_cli_gbps": round(ub / base_cli / 1e6, 3),
                "predicted_cand_ms": round(pred_cand, 2),
                "predicted_cand_gbps": round(ub / pred_cand / 1e6, 3),
                "predicted_saved_ms": round(saved, 2),
                "predicted_ratio": round(pred_cand / base_cli, 4),
                "predicted_throughput_gain_pct": round(100.0 * (base_cli / pred_cand - 1.0), 1),
                "predicted_rss_delta_mib": round(rss_delta, 1),
            })

    # wd-race projection from compete_0_1_5 (no qual rows; infer load ~ 0.325 ms/MB)
    cb_mb = GZ_BYTES["wd-race"] / 1e6
    ub = RAW_BYTES["wd-race"]
    compete_rows = {
        (r["arm"], r["threads"]): r
        for r in phys["compete_0_1_5"]["wd-race"]["rows"]
    }
    for t in (4, 10, 20):
        cr = compete_rows[("upigz", t)]
        base_cli = cr["cli_ms"]
        est_load = 0.325 * cb_mb
        t_eff = {4: 3.4, 10: 9.0, 20: 15.0}[t]
        barrier_save = {4: 0.2, 10: 0.6, 20: 1.2}[t]
        teardown_save = 0.025 * cb_mb
        m2_cpu_i9 = 0.085 * cb_mb
        m2_added = 0.5 + (m2_cpu_i9 / t_eff)
        saved = est_load + teardown_save + barrier_save - m2_added
        pred_cand = base_cli - saved
        in_buf_mb = 0.35 * t if t >= 10 else 1.15 * t
        rss_delta = -(GZ_BYTES["wd-race"] / (1024 * 1024) - in_buf_mb)
        i9_cells.append({
            "workload": "wd-race",
            "threads": t,
            "candidate": "M2_file_stream",
            "split": "heldout",
            "base_cli_ms": round(base_cli, 2),
            "base_cli_gbps": round(ub / base_cli / 1e6, 3),
            "predicted_cand_ms": round(pred_cand, 2),
            "predicted_cand_gbps": round(ub / pred_cand / 1e6, 3),
            "predicted_saved_ms": round(saved, 2),
            "predicted_ratio": round(pred_cand / base_cli, 4),
            "predicted_throughput_gain_pct": round(100.0 * (base_cli / pred_cand - 1.0), 1),
            "predicted_rss_delta_mib": round(rss_delta, 1),
        })

    payload = {
        "schema": "upigz-forecast-cells/v1",
        "quantity": "ratio",
        "baseline": "upigz 0.1.5 (commit 3ef810b / tag v0.1.5)",
        "mechanism": "M2: bounded-input overlapped file streaming via FileExt::read_at + fused single thread::scope",
        "falsification_rule": {
            "vm_primary_min_cli_gain_pct": 10.0,
            "vm_guard_max_regression_pct": 5.0,
            "note": "Require >=10-15% CLI throughput gain (ratio <= 0.909-0.870) on silesia and wd-256 at 4T on VM in both Layouts D and J, lower peak RSS, and zero parity/error/pipe/small-input/API regressions.",
        },
        "vm_cells": vm_cells,
        "i9_cells": i9_cells,
    }
    OUT.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"wrote {OUT}")
    print("\n=== FROZEN VM FORECASTS (M2 vs 0.1.5 CLI) ===")
    for c in vm_cells:
        if c["split"] == "primary":
            print(
                f"  {c['workload']:8s} {c['threads']}T: {c['base_cli_ms']:6.2f} -> {c['predicted_cand_ms']:6.2f}ms "
                f"(ratio={c['predicted_ratio']:.4f}, +{c['predicted_throughput_gain_pct']:4.1f}% tput, "
                f"RSS {c['predicted_rss_delta_mib']:+.1f} MiB) [vs M1 ratio={c['m1_predicted_ratio']:.4f}]"
            )
    print("\n=== FROZEN i9-10900K FORECASTS (M2 vs 0.1.5 CLI) ===")
    for c in i9_cells:
        if c["split"] != "guard":
            print(
                f"  {c['workload']:8s} {c['threads']:2d}T: {c['base_cli_ms']:6.2f} -> {c['predicted_cand_ms']:6.2f}ms "
                f"({c['base_cli_gbps']:.3f} -> {c['predicted_cand_gbps']:.3f} GB/s, "
                f"ratio={c['predicted_ratio']:.4f}, +{c['predicted_throughput_gain_pct']:4.1f}% tput, "
                f"RSS {c['predicted_rss_delta_mib']:+.1f} MiB)"
            )


if __name__ == "__main__":
    main()

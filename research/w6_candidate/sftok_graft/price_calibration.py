#!/usr/bin/env python3
"""Calibration-only isolated constructor vs replay pricing and end-to-end screening for SF-TOK graft."""

import gzip
import json
import os
import re
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

REPO = Path("/home/antigravity/lmmx/upigz")
BIN = REPO / "research/w6_candidate/target/release/upigz_w6_candidate"
CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
OUT_DIR = REPO / "research/w6_candidate/sftok_graft"
RAW_CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/sftok_cal_cg"
)

CORPORA = [
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz"),
    ("cg_source-8", CAL_DIR / "cg_source-8.tar.gz"),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz"),
]

LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}

PRICE_MODES = [
    "none",
    "ctor_bridge",
    "ctor_rf_direct",
    "ctor_rf_slab",
    "total_bridge",
    "total_rf_direct",
    "total_rf_slab",
]

E2E_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_sftok_last_direct",
    "w6_stream_ht_sftok_last_slab",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_sftok_slab",
    "w6_stream_ht_sftok_all_direct",
    "w6_stream_ht_sftok_all_slab",
]

EVENTS_ORDER = [
    "Ir", "I1mr", "ILmr",
    "Dr", "D1mr", "DLmr",
    "Dw", "D1mw", "DLmw",
    "Bc", "Bcm", "Bi", "Bim",
]


def parse_cg(cg_path: Path) -> dict:
    events = None
    summary = None
    with open(cg_path, "r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("events: "):
                events = line.strip().split()[1:]
            elif line.startswith("summary: "):
                summary = [int(x) for x in line.strip().split()[1:]]
    if events is None or summary is None:
        raise RuntimeError(f"failed to parse cachegrind file {cg_path}")
    d = dict(zip(events, summary))
    for req in ("Ir", "Dr", "Dw", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise RuntimeError(f"missing event {req} in {cg_path} (got {events})")
    return d


def run_cg(cmd: list[str], ll_spec: str, cg_out: Path) -> tuple[dict, str]:
    full = [
        "valgrind",
        "--tool=cachegrind",
        "--fair-sched=yes",
        "--cache-sim=yes",
        "--branch-sim=yes",
        f"--LL={ll_spec}",
        f"--cachegrind-out-file={cg_out}",
        "-q",
    ] + cmd
    p = subprocess.run(full, capture_output=True, text=True, check=True)
    return parse_cg(cg_out), p.stdout.strip()


def diff_cg(a: dict, b: dict) -> dict:
    return {k: a.get(k, 0) - b.get(k, 0) for k in EVENTS_ORDER}


def norm_cg(d: dict, raw_bytes: int) -> dict:
    kib = raw_bytes / 1024.0
    out = {}
    for k in ("Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw", "I1mr", "ILmr"):
        out[f"{k}_per_B"] = d.get(k, 0) / raw_bytes
    out["Bcm_per_KiB"] = (d.get("Bcm", 0) + d.get("Bim", 0)) / kib
    out["LLd_per_B"] = (d.get("DLmr", 0) + d.get("DLmw", 0)) / raw_bytes
    return out


def parse_kv_line(line: str) -> dict:
    out = {}
    for tok in line.split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            try:
                out[k] = int(v)
            except ValueError:
                try:
                    out[k] = float(v)
                except ValueError:
                    out[k] = v
    return out


def get_raw_size(gz_path: Path) -> int:
    # Use gzip -dc | wc -c to be exact even for >4GB or multi-member
    p = subprocess.run(["gzip", "-dc", str(gz_path)], capture_output=True, check=True)
    return len(p.stdout)


def time_cmd_ms(cmd: list[str]) -> tuple[float, int, int]:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    if status != 0:
        err = p.stderr.read().decode("utf-8", "replace")
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {err}")
    p.stderr.close()
    ms = (t1 - t0) / 1e6
    ctxsw = ru.ru_nvcsw + ru.ru_nivcsw
    minflt = ru.ru_minflt
    return ms, ctxsw, minflt


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)

    raw_sizes = {}
    for name, path in CORPORA:
        raw_sizes[name] = get_raw_size(path)
        print(f"corpus {name}: gz={path.stat().st_size} raw={raw_sizes[name]}")

    results = {
        "binary": str(BIN),
        "raw_sizes": raw_sizes,
        "part_a_isolated": {},
        "part_b_e2e": {},
        "part_b_stats": {},
        "part_c_wall_ms": {},
    }

    # Part A: Isolated Constructor vs Replay Pricing
    print("\n=== Part A: Isolated Constructor vs Replay Pricing ===")
    for name, path in CORPORA:
        raw_b = raw_sizes[name]
        results["part_a_isolated"][name] = {}
        for cb in (262144, 1048576):
            cb_key = str(cb)
            results["part_a_isolated"][name][cb_key] = {}
            for ll_name, ll_spec in LL_CONFIGS.items():
                raw_runs = {}
                meta = {}
                for mode in PRICE_MODES:
                    cg_file = RAW_CG_DIR / f"partA_{name}_cb{cb}_{ll_name}_{mode}.cg"
                    counts, stdout = run_cg(
                        [str(BIN), "price-sftok", mode, str(path), str(cb)],
                        ll_spec,
                        cg_file,
                    )
                    raw_runs[mode] = counts
                    if ll_name == "LL20M":
                        meta[mode] = parse_kv_line(stdout)

                # Derived components
                ctor_bridge = diff_cg(raw_runs["ctor_bridge"], raw_runs["none"])
                ctor_rf_direct = diff_cg(raw_runs["ctor_rf_direct"], raw_runs["none"])
                ctor_rf_slab = diff_cg(raw_runs["ctor_rf_slab"], raw_runs["none"])
                rep_bridge = diff_cg(raw_runs["total_bridge"], raw_runs["ctor_bridge"])
                rep_rf_direct = diff_cg(raw_runs["total_rf_direct"], raw_runs["ctor_rf_direct"])
                rep_rf_slab = diff_cg(raw_runs["total_rf_slab"], raw_runs["ctor_rf_slab"])
                tot_bridge = diff_cg(raw_runs["total_bridge"], raw_runs["none"])
                tot_rf_direct = diff_cg(raw_runs["total_rf_direct"], raw_runs["none"])
                tot_rf_slab = diff_cg(raw_runs["total_rf_slab"], raw_runs["none"])

                results["part_a_isolated"][name][cb_key][ll_name] = {
                    "ctor_bridge": {"abs": ctor_bridge, "norm": norm_cg(ctor_bridge, raw_b)},
                    "ctor_rf_direct": {"abs": ctor_rf_direct, "norm": norm_cg(ctor_rf_direct, raw_b)},
                    "ctor_rf_slab": {"abs": ctor_rf_slab, "norm": norm_cg(ctor_rf_slab, raw_b)},
                    "replay_bridge": {"abs": rep_bridge, "norm": norm_cg(rep_bridge, raw_b)},
                    "replay_rf_direct": {"abs": rep_rf_direct, "norm": norm_cg(rep_rf_direct, raw_b)},
                    "replay_rf_slab": {"abs": rep_rf_slab, "norm": norm_cg(rep_rf_slab, raw_b)},
                    "total_bridge": {"abs": tot_bridge, "norm": norm_cg(tot_bridge, raw_b)},
                    "total_rf_direct": {"abs": tot_rf_direct, "norm": norm_cg(tot_rf_direct, raw_b)},
                    "total_rf_slab": {"abs": tot_rf_slab, "norm": norm_cg(tot_rf_slab, raw_b)},
                }
                if ll_name == "LL20M":
                    results["part_a_isolated"][name][cb_key]["meta"] = meta
                    tb = tot_bridge["Ir"]
                    td = tot_rf_direct["Ir"]
                    ts = tot_rf_slab["Ir"]
                    pct_d = (td - tb) / tb * 100.0 if tb else 0.0
                    pct_s = (ts - tb) / tb * 100.0 if tb else 0.0
                    mb = meta["total_bridge"]
                    mr = meta["total_rf_direct"]
                    print(
                        f"  {name} cb={cb} LL20M: ok={mb.get('ok_chunks')} "
                        f"ext_bridge={mb.get('extinct')}(st={mb.get('extinct_stored')}) "
                        f"ext_rf={mr.get('extinct')}(st={mr.get('extinct_stored')}) | "
                        f"ctor Ir/B b={ctor_bridge['Ir']/raw_b:.2f} d={ctor_rf_direct['Ir']/raw_b:.2f} s={ctor_rf_slab['Ir']/raw_b:.2f} | "
                        f"rep Ir/B b={rep_bridge['Ir']/raw_b:.2f} d={rep_rf_direct['Ir']/raw_b:.2f} s={rep_rf_slab['Ir']/raw_b:.2f} | "
                        f"tot d={pct_d:+.2f}% s={pct_s:+.2f}%"
                    )

    # Part B: End-to-End Calibration Screening
    print("\n=== Part B: End-to-End Calibration Screening ===")
    combos = [
        (1048576, 4),
        (1048576, 10),
        (262144, 4),
    ]
    for name, path in CORPORA:
        raw_b = raw_sizes[name]
        results["part_b_e2e"][name] = {}
        results["part_b_stats"][name] = {}
        for cb, t in combos:
            key = f"cb{cb}_t{t}"
            results["part_b_e2e"][name][key] = {}
            results["part_b_stats"][name][key] = {}

            # Native --stats run (fast)
            for arm in E2E_ARMS:
                p = subprocess.run(
                    [str(BIN), "cg", "stream", arm, str(path), str(cb), str(t), "--stats"],
                    capture_output=True, text=True, check=True,
                )
                results["part_b_stats"][name][key][arm] = parse_kv_line(p.stdout.strip())

            # Cachegrind for LL20M and LL256K
            for ll_name, ll_spec in LL_CONFIGS.items():
                none_cg = RAW_CG_DIR / f"partB_{name}_{key}_{ll_name}_none.cg"
                none_counts, _ = run_cg(
                    [str(BIN), "cg", "none", "w6_stream_ht", str(path), str(cb), str(t)],
                    ll_spec,
                    none_cg,
                )
                results["part_b_e2e"][name][key][ll_name] = {}
                for arm in E2E_ARMS:
                    cg_file = RAW_CG_DIR / f"partB_{name}_{key}_{ll_name}_{arm}.cg"
                    counts, _ = run_cg(
                        [str(BIN), "cg", "stream", arm, str(path), str(cb), str(t)],
                        ll_spec,
                        cg_file,
                    )
                    net = diff_cg(counts, none_counts)
                    results["part_b_e2e"][name][key][ll_name][arm] = {
                        "abs": net,
                        "norm": norm_cg(net, raw_b),
                    }
            # Print concise summary for LL20M & LL256K DLmw
            base_ir = results["part_b_e2e"][name][key]["LL20M"]["w6_stream_ht"]["abs"]["Ir"]
            base_dlmw256 = results["part_b_e2e"][name][key]["LL256K"]["w6_stream_ht"]["abs"]["DLmw"]
            parts = []
            for arm in E2E_ARMS[1:]:
                short = arm.replace("w6_stream_ht_sftok_", "")
                ir = results["part_b_e2e"][name][key]["LL20M"][arm]["abs"]["Ir"]
                dlmw = results["part_b_e2e"][name][key]["LL256K"][arm]["abs"]["DLmw"]
                st = results["part_b_stats"][name][key][arm]
                dir_pct = (ir - base_ir) / base_ir * 100.0
                dmw_pct = (dlmw - base_dlmw256) / base_dlmw256 * 100.0 if base_dlmw256 else 0.0
                parts.append(f"{short}:{dir_pct:+.2f}%Ir/{dmw_pct:+.1f}%DLmw256(rf={st.get('rf_chunks')},na={st.get('notify_all')})")
            print(f"  {name} {key}: base={base_ir/raw_b:.2f}Ir/B | " + " | ".join(parts))

    # Part C: Quick Idle-VM Calibration Wall-Time Check (cb=1048576, t=4 and t=10)
    print("\n=== Part C: Idle-VM Calibration Wall-Time Check ===")
    load1 = os.getloadavg()[0]
    print(f"load1={load1:.2f}")
    rounds = 7
    for name, path in CORPORA:
        results["part_c_wall_ms"][name] = {}
        for t in (4, 10):
            key = f"cb1048576_t{t}"
            # none baseline
            none_samples = [time_cmd_ms([str(BIN), "cg", "none", "w6_stream_ht", str(path), "1048576", str(t)])[0] for _ in range(5)]
            # warmup
            for arm in E2E_ARMS:
                time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
            samples = {arm: [] for arm in E2E_ARMS}
            for r in range(rounds):
                order = E2E_ARMS if r % 2 == 0 else list(reversed(E2E_ARMS))
                for arm in order:
                    ms, ctx, flt = time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
                    samples[arm].append({"total_ms": ms, "ctxsw": ctx, "minflt": flt})
            med_none = statistics.median(none_samples)
            out_t = {"none_med_ms": med_none, "arms": {}}
            parts = []
            for arm in E2E_ARMS:
                vals = [x["total_ms"] for x in samples[arm]]
                med = statistics.median(vals)
                q = statistics.quantiles(vals, n=4)
                iqr = q[2] - q[0]
                out_t["arms"][arm] = {
                    "med_total_ms": med,
                    "iqr_ms": iqr,
                    "med_net_ms": med - med_none,
                    "samples": samples[arm],
                }
                short = "base" if arm == "w6_stream_ht" else arm.replace("w6_stream_ht_sftok_", "")
                parts.append(f"{short}={med:.2f}ms")
            results["part_c_wall_ms"][name][key] = out_t
            print(f"  {name} {key} (none={med_none:.2f}ms): " + " ".join(parts))

    json_path = OUT_DIR / "calibration_pricing.json"
    with open(json_path, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)
    print(f"\nWrote {json_path}")


if __name__ == "__main__":
    main()

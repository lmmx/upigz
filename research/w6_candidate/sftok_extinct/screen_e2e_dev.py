#!/usr/bin/env python3
"""Phase 2 end-to-end calibration + dev screening of Probe384k and S1Inline vs w6_stream_ht and w5_highthread."""

import hashlib
import json
import os
import statistics
import subprocess
import time
from pathlib import Path

REPO = Path("/home/antigravity/lmmx/upigz")
BIN = REPO / "research/w6_candidate/target/release/upigz_w6_candidate"
CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
DEV_DIR = Path("/home/antigravity/upigz-sftok-dev")
OUT_JSON = REPO / "research/w6_candidate/sftok_extinct/phase2_e2e_screening.json"
RAW_CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/sftok_ext_e2e_dev_cg"
)

CORPORA = [
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz"),
    ("cg_source-8", CAL_DIR / "cg_source-8.tar.gz"),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz"),
    ("dev_mixed_sd", DEV_DIR / "dev_mixed_sd.gz"),
    ("dev_bin_like_l6", DEV_DIR / "dev_bin_like_l6.gz"),
    ("dev_bin_like_l9", DEV_DIR / "dev_bin_like_l9.gz"),
    ("dev_sparse_long_dist", DEV_DIR / "dev_sparse_long_dist.gz"),
    ("dev_dyn_16m", DEV_DIR / "dev_dyn_16m.json.gz"),
    ("dev_stored_6m", DEV_DIR / "dev_stored_6m.gz"),
    ("dev_multimember_8m", DEV_DIR / "dev_multimember_8m.gz"),
]

ARMS = [
    "w5_highthread",
    "w6_stream_ht",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_last",
    "w6_stream_ht_s1i_sel",
    "w6_stream_ht_s1i_all",
]

WALL_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_last",
    "w6_stream_ht_s1i_all",
]

LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}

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
        raise RuntimeError(f"failed to parse {cg_path}")
    d = dict(zip(events, summary))
    for req in ("Ir", "Dr", "Dw", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise RuntimeError(f"missing {req} in {cg_path}")
    return d


def run_cg(cmd: list[str], ll_spec: str, cg_out: Path) -> dict:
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
    subprocess.run(full, capture_output=True, text=True, check=True)
    return parse_cg(cg_out)


def diff_cg(a: dict, b: dict) -> dict:
    return {k: a.get(k, 0) - b.get(k, 0) for k in EVENTS_ORDER}


def norm_cg(d: dict, raw_b: int) -> dict:
    kib = raw_b / 1024.0
    out = {f"{k}_per_B": d.get(k, 0) / raw_b for k in ("Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw")}
    out["Bcm_per_KiB"] = (d.get("Bcm", 0) + d.get("Bim", 0)) / kib
    out["LLd_per_B"] = (d.get("DLmr", 0) + d.get("DLmw", 0)) / raw_b
    return out


def parse_kv(line: str) -> dict:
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


def time_cmd_ms(cmd: list[str]) -> tuple[float, int, int]:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    if status != 0:
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {p.stderr.read().decode('utf-8','replace')}")
    p.stderr.close()
    return (t1 - t0) / 1e6, ru.ru_nvcsw + ru.ru_nivcsw, ru.ru_minflt


def main():
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)
    results = {"raw_sizes": {}, "parity": {"checks": 0, "failures": 0}, "cg": {}, "stats": {}, "wall": {}}

    # 1. SHA-256 Parity Gate across all 10 corpora x 8 new/base arms x t in {1,2,4,10} x stream
    print("=== 1. Calibration + Dev SHA-256 Parity ===")
    checks = 0
    fails = 0
    for name, path in CORPORA:
        raw = subprocess.run(["gzip", "-dc", str(path)], capture_output=True, check=True).stdout
        results["raw_sizes"][name] = len(raw)
        want = hashlib.sha256(raw).hexdigest()
        for arm in ARMS[1:]:
            for t in (1, 2, 4, 10):
                out = subprocess.run(
                    [str(BIN), "sha", "stream", arm, str(path), "1048576", str(t)],
                    capture_output=True, text=True, check=True,
                ).stdout.strip()
                _, got_sha, got_n = out.split()
                checks += 1
                if got_sha != want or int(got_n) != len(raw):
                    print(f"PARITY_FAIL {name} {arm} t={t}")
                    fails += 1
    results["parity"] = {"checks": checks, "failures": fails}
    print(f"PARITY checks={checks} failures={fails}")
    assert fails == 0

    # 2. Cachegrind + --stats at t=4 and t=10
    print("\n=== 2. End-to-End Cachegrind Screening (LL20M + LL256K) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        results["cg"][tkey] = {}
        results["stats"][tkey] = {}
        for name, path in CORPORA:
            raw_b = results["raw_sizes"][name]
            results["stats"][tkey][name] = {}
            for arm in ARMS:
                sp = subprocess.run(
                    [str(BIN), "cg", "stream", arm, str(path), "1048576", str(t), "--stats"],
                    capture_output=True, text=True, check=True,
                )
                results["stats"][tkey][name][arm] = parse_kv(sp.stdout.strip())
            results["cg"][tkey][name] = {}
            for ll_name, ll_spec in LL_CONFIGS.items():
                none_c = run_cg(
                    [str(BIN), "cg", "none", "w6_stream_ht", str(path), "1048576", str(t)],
                    ll_spec, RAW_CG_DIR / f"{tkey}_{name}_{ll_name}_none.cg",
                )
                results["cg"][tkey][name][ll_name] = {}
                for arm in ARMS:
                    c = run_cg(
                        [str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)],
                        ll_spec, RAW_CG_DIR / f"{tkey}_{name}_{ll_name}_{arm}.cg",
                    )
                    net = diff_cg(c, none_c)
                    results["cg"][tkey][name][ll_name][arm] = {"abs": net, "norm": norm_cg(net, raw_b)}
            b20 = results["cg"][tkey][name]["LL20M"]["w6_stream_ht"]["norm"]["Ir_per_B"]
            b256 = results["cg"][tkey][name]["LL256K"]["w6_stream_ht"]["norm"]["DLmw_per_B"]
            w5_20 = results["cg"][tkey][name]["LL20M"]["w5_highthread"]["norm"]["Ir_per_B"]
            parts = []
            for arm in ("w6_stream_ht_sftok_direct", "w6_stream_ht_probe384k_last", "w6_stream_ht_probe384k_all", "w6_stream_ht_s1i_all"):
                short = arm.replace("w6_stream_ht_", "")
                ir = results["cg"][tkey][name]["LL20M"][arm]["norm"]["Ir_per_B"]
                dl = results["cg"][tkey][name]["LL256K"][arm]["norm"]["DLmw_per_B"]
                st = results["stats"][tkey][name][arm]
                parts.append(f"{short}:{(ir/b20-1)*100:+.2f}%Ir/{(dl/b256-1)*100:+.1f}%DLmw256(rf={st['rf_chunks']},ext={st['extinct']},na={st['notify_all']})")
            print(f"  t={t:2d} {name:20s} w6={b20:5.2f}(w5={w5_20:5.2f}) | " + " | ".join(parts))

    # 3. Indicative VM Wall-Time A/B (1w + 7r alternating, t=4 and t=10)
    print("\n=== 3. Indicative Idle-VM Wall-Time A/B (1w+7r, 4-vCPU Xeon 8581C) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        results["wall"][tkey] = {}
        for name, path in CORPORA:
            load1 = os.getloadavg()[0]
            none_s = [time_cmd_ms([str(BIN), "cg", "none", "w6_stream_ht", str(path), "1048576", str(t)])[0] for _ in range(5)]
            for arm in WALL_ARMS:
                time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
            samples = {arm: [] for arm in WALL_ARMS}
            for r in range(7):
                order = WALL_ARMS if r % 2 == 0 else list(reversed(WALL_ARMS))
                for arm in order:
                    ms, ctx, flt = time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
                    samples[arm].append({"total_ms": ms, "ctxsw": ctx, "minflt": flt})
            med_none = statistics.median(none_s)
            entry = {"load1": load1, "none_med_ms": med_none, "arms": {}}
            parts = []
            for arm in WALL_ARMS:
                vals = [x["total_ms"] for x in samples[arm]]
                med = statistics.median(vals)
                q = statistics.quantiles(vals, n=4)
                entry["arms"][arm] = {
                    "med_total_ms": med,
                    "iqr_ms": q[2] - q[0],
                    "med_net_ms": med - med_none,
                    "samples": samples[arm],
                }
                short = "w6" if arm == "w6_stream_ht" else arm.replace("w6_stream_ht_", "")
                parts.append(f"{short}={med:.2f}ms")
            results["wall"][tkey][name] = entry
            print(f"  t={t:2d} {name:20s} (load={load1:.2f}, none={med_none:.2f}): " + " ".join(parts))

    OUT_JSON.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()

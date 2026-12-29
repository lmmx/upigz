#!/usr/bin/env python3
"""Phase 1 Diagnostic Pricing on cal + dev ONLY (research/w6-sftok-parplay).

Covers:
1. BackTracePhi decay profiles (live, active_pos, work_steps)
2. Isolated Cachegrind pricing (LL20M + LL256K) across ctor / phi / all stages
3. Full cal + dev SHA-256 parity gate (t in {1,2,4,10} x {stream,fresh} x 7 new arms)
4. End-to-end --matched-pool Dual-LL Cachegrind + --stats (t=4 & t=10)
5. Idle-VM (load1 < 0.6) serial 1w+9r cold-subprocess wall-time A/B
"""

import concurrent.futures
import hashlib
import json
import os
import statistics
import subprocess
import time
from pathlib import Path

ROOT = Path("/home/antigravity/lmmx/upigz")
BIN = ROOT / "research/w6_candidate/target/release/upigz_w6_candidate"
CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
DEV_DIR = Path("/home/antigravity/upigz-sftok-dev")
OUT_JSON = ROOT / "research/w6_candidate/sftok_parplay/phase1_parplay_dev.json"
CG_DIR = Path("/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/cg_parplay_p1")
CB = "1048576"

ALL_CORPORA = [
    ("cal_wd-2", CAL_DIR / "cal_wd-2.json.gz"),
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz"),
    ("cg_source-8", CAL_DIR / "cg_source-8.tar.gz"),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz"),
    ("source-small", CAL_DIR / "source-small.tar.gz"),
    ("dev_mixed_sd", DEV_DIR / "dev_mixed_sd.gz"),
    ("dev_bin_like_l6", DEV_DIR / "dev_bin_like_l6.gz"),
    ("dev_bin_like_l9", DEV_DIR / "dev_bin_like_l9.gz"),
    ("dev_sparse_long_dist", DEV_DIR / "dev_sparse_long_dist.gz"),
    ("dev_dyn_16m", DEV_DIR / "dev_dyn_16m.json.gz"),
    ("dev_stored_6m", DEV_DIR / "dev_stored_6m.gz"),
    ("dev_multimember_8m", DEV_DIR / "dev_multimember_8m.gz"),
    ("dev_dyn_big_60m", DEV_DIR / "dev_dyn_big_60m.json.gz"),
    ("dev_late_extinct", DEV_DIR / "dev_late_extinct.gz"),
    ("dev_dyn_20ch", DEV_DIR / "dev_dyn_20ch.gz"),
]
CMAP = dict(ALL_CORPORA)

DECAY_CORPORA = ["cg_wd-16", "cg_source-8", "dev_dyn_16m", "dev_dyn_big_60m", "dev_dyn_20ch", "dev_late_extinct", "dev_mixed_sd"]
ISO_CORPORA = ["cg_wd-16", "cg_source-8", "cg_binary-8", "dev_dyn_16m", "dev_late_extinct", "dev_mixed_sd", "dev_bin_like_l6"]
ISO_MODES = ["bridge", "rf_none", "probe_384k", "probe_384k_bt", "probe_384k_bt_budget", "probe_384k_fwdphi", "probe_384k_bt_late", "probe_384k_s1late"]

NEW_ARMS = [
    "w6_stream_ht_probe384k_half",
    "w6_stream_ht_probe384k_twothirds",
    "w6_stream_ht_probe384k_bt",
    "w6_stream_ht_probe384k_bt_budget",
    "w6_stream_ht_probe384k_fwdphi",
    "w6_stream_ht_probe384k_bt_late",
    "w6_stream_ht_probe384k_s1late",
]

E2E_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_probe384k_half",
    "w6_stream_ht_probe384k_twothirds",
    "w6_stream_ht_probe384k_bt",
    "w6_stream_ht_probe384k_bt_budget",
    "w6_stream_ht_probe384k_fwdphi",
    "w6_stream_ht_probe384k_bt_late",
    "w6_stream_ht_probe384k_s1late",
]

E2E_T4_CORPORA = ["cg_wd-16", "cg_source-8", "cg_binary-8", "dev_dyn_16m", "dev_dyn_big_60m", "dev_dyn_20ch", "dev_late_extinct", "dev_mixed_sd", "dev_stored_6m"]
E2E_T10_CORPORA = ["dev_dyn_big_60m", "dev_dyn_20ch", "dev_late_extinct", "cg_binary-8", "dev_stored_6m"]

WALL_CORPORA = ["dev_dyn_big_60m", "dev_dyn_20ch", "dev_late_extinct", "cg_wd-16", "cg_binary-8", "dev_stored_6m"]
WALL_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_probe384k_half",
    "w6_stream_ht_probe384k_twothirds",
    "w6_stream_ht_probe384k_bt",
    "w6_stream_ht_probe384k_bt_budget",
    "w6_stream_ht_probe384k_fwdphi",
    "w6_stream_ht_probe384k_bt_late",
]

LL_CONFIGS = {"LL20M": "20971520,20,64", "LL256K": "262144,8,64"}
EVENTS_ORDER = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]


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


def run_cg(cmd: list[str], ll_spec: str, out_f: Path) -> dict:
    full = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--LL={ll_spec}", f"--cachegrind-out-file={out_f}", "-q",
    ] + cmd
    subprocess.run(full, capture_output=True, text=True, check=True)
    return parse_cg(out_f)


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


def diff_cg(a: dict, b: dict) -> dict:
    return {k: a.get(k, 0) - b.get(k, 0) for k in EVENTS_ORDER}


def wait_idle(thresh: float = 0.6, max_wait_s: int = 90) -> float:
    t0 = time.time()
    load = os.getloadavg()[0]
    while load >= thresh and (time.time() - t0) < max_wait_s:
        time.sleep(3)
        load = os.getloadavg()[0]
    return load


def time_cmd_ms(cmd: list[str]) -> tuple[float, int, int]:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    if status != 0:
        err = p.stderr.read().decode("utf-8", "replace")
        p.stderr.close()
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {err}")
    p.stderr.close()
    return (t1 - t0) / 1e6, ru.ru_nvcsw + ru.ru_nivcsw, ru.ru_minflt


def main():
    CG_DIR.mkdir(parents=True, exist_ok=True)
    res = {"raw_sizes": {}, "decay": {}, "isolated": {}, "parity": {}, "e2e_stats": {}, "e2e_cg": {}, "wall": {}}

    # Compute raw sizes & SHAs once
    want_sha = {}
    for name, p in ALL_CORPORA:
        raw = subprocess.run(["gzip", "-dc", str(p)], capture_output=True, check=True).stdout
        res["raw_sizes"][name] = len(raw)
        want_sha[name] = hashlib.sha256(raw).hexdigest()

    # 1. Decay profiles
    print("=== 1. BackTracePhi Decay Profiles ===")
    for name in DECAY_CORPORA:
        p = CMAP[name]
        sp = subprocess.run([str(BIN), "diagnose-parplay", CB, str(p)], capture_output=True, text=True, check=True)
        rows = []
        for line in sp.stdout.splitlines():
            if line.startswith("DECAY "):
                kv = parse_kv(line)
                rows.append(kv)
        res["decay"][name] = rows
        conc = sum(1 for r in rows if r.get("concrete") == 1)
        avg_steps = statistics.mean(r["steps"] for r in rows) if rows else 0
        avg_walk = statistics.mean(r["walked"] for r in rows) if rows else 0
        print(f"  {name:20s}: rf_chunks={len(rows):2d} concrete={conc:2d} avg_walked={avg_walk:9.0f} avg_steps={avg_steps:9.0f}")

    # 2. Parity Gate (all 15 cal+dev x 7 new arms x t in {1,2,4,10} x {stream,fresh})
    print("\n=== 2. Parity Gate (cal + dev, 7 new arms) ===")
    p_jobs = [
        (name, p, bnd, arm, t)
        for name, p in ALL_CORPORA
        for bnd in ("stream", "fresh")
        for arm in NEW_ARMS
        for t in (1, 2, 4, 10)
    ]

    def do_p(job):
        name, p, bnd, arm, t = job
        out = subprocess.run([str(BIN), "sha", bnd, arm, str(p), CB, str(t)], capture_output=True, text=True, check=True).stdout.strip()
        _, got_sha, got_n = out.split()
        return (got_sha == want_sha[name] and int(got_n) == res["raw_sizes"][name]), job

    checks = 0
    fails = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        for ok, job in ex.map(do_p, p_jobs):
            checks += 1
            if not ok:
                fails += 1
                print(f"PARITY_FAIL {job}")
    res["parity"] = {"checks": checks, "failures": fails}
    print(f"PARITY checks={checks} failures={fails}")
    assert fails == 0

    # 3. Isolated Pricing (LL20M + LL256K, stages ctor/phi/all)
    print("\n=== 3. Isolated Pricing (ctor / phi / all) ===")
    iso_tasks = []
    iso_meta = {}
    for name in ISO_CORPORA:
        p = CMAP[name]
        for m in ISO_MODES:
            sp = subprocess.run([str(BIN), "price-parplay", m, CB, "all", str(p)], capture_output=True, text=True, check=True)
            iso_meta[(name, m)] = parse_kv(sp.stdout.strip())
            for stage in ("ctor", "phi", "all"):
                for ll_name, ll_spec in LL_CONFIGS.items():
                    iso_tasks.append((name, p, m, stage, ll_name, ll_spec))

    # Empty noop for isolated subtraction
    iso_noop = {}
    for ll_name, ll_spec in LL_CONFIGS.items():
        iso_noop[ll_name] = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(CMAP["cg_wd-16"]), CB, "4"], ll_spec, CG_DIR / f"iso_noop_{ll_name}.cg")

    iso_raw = {}
    def do_iso(task):
        name, p, m, stage, ll_name, ll_spec = task
        f = CG_DIR / f"iso_{name}_{m}_{stage}_{ll_name}.cg"
        if f.exists() and f.stat().st_size > 100:
            c = parse_cg(f)
        else:
            c = run_cg([str(BIN), "price-parplay", m, CB, stage, str(p)], ll_spec, f)
        return (name, m, stage, ll_name), c

    t0 = time.time()
    done = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        for key, c in ex.map(do_iso, iso_tasks):
            iso_raw[key] = c
            done += 1
            if done % 60 == 0 or done == len(iso_tasks):
                print(f"  ISO CG: {done}/{len(iso_tasks)} ({time.time() - t0:.1f}s)")

    for name in ISO_CORPORA:
        rb = res["raw_sizes"][name]
        res["isolated"][name] = {}
        for m in ISO_MODES:
            res["isolated"][name][m] = {"meta": iso_meta[(name, m)], "ll": {}}
            for ll_name in LL_CONFIGS:
                res["isolated"][name][m]["ll"][ll_name] = {}
                for stage in ("ctor", "phi", "all"):
                    net = diff_cg(iso_raw[(name, m, stage, ll_name)], iso_noop[ll_name])
                    res["isolated"][name][m]["ll"][ll_name][stage] = {
                        "Ir": net["Ir"], "DLmw": net["DLmw"], "DLmr": net["DLmr"],
                        "Ir_per_B": net["Ir"] / rb, "DLmw_per_B": net["DLmw"] / rb,
                    }
        b_tot = res["isolated"][name]["bridge"]["ll"]["LL20M"]["all"]["Ir"]
        b_dl = res["isolated"][name]["bridge"]["ll"]["LL256K"]["all"]["DLmw"]
        parts = []
        for m in ("rf_none", "probe_384k", "probe_384k_bt", "probe_384k_bt_budget", "probe_384k_fwdphi", "probe_384k_bt_late", "probe_384k_s1late"):
            mt = res["isolated"][name][m]["ll"]["LL20M"]["all"]["Ir"]
            mp = res["isolated"][name][m]["ll"]["LL20M"]["phi"]["Ir"] - res["isolated"][name][m]["ll"]["LL20M"]["ctor"]["Ir"]
            md = res["isolated"][name][m]["ll"]["LL256K"]["all"]["DLmw"]
            meta = res["isolated"][name][m]["meta"]
            parts.append(f"{m}={(mt/b_tot-1)*100:+.1f}%Ir(phi={mp/rb:+.2f})/DL={(md/b_dl-1)*100:+.1f}%(ext={meta['ext']},le={meta['late_ext']},ab={meta['bt_ab']})")
        print(f"  {name:18s}: " + "  ".join(parts[:4]))
        print(f"  {'':18s}  " + "  ".join(parts[4:]))

    # 4. End-to-end --matched-pool Dual-LL Cachegrind + --stats
    print("\n=== 4. End-to-End --matched-pool Cachegrind + --stats ===")
    e2e_sets = [("t4", 4, E2E_T4_CORPORA), ("t10", 10, E2E_T10_CORPORA)]
    e2e_tasks = []
    for tkey, t, clist in e2e_sets:
        res["e2e_stats"][tkey] = {}
        res["e2e_cg"][tkey] = {}
        for name in clist:
            p = CMAP[name]
            res["e2e_stats"][tkey][name] = {}
            res["e2e_cg"][tkey][name] = {"LL20M": {}, "LL256K": {}}
            for arm in E2E_ARMS:
                sp = subprocess.run([str(BIN), "cg", "stream", arm, str(p), CB, str(t), "--matched-pool", "--stats"], capture_output=True, text=True, check=True)
                res["e2e_stats"][tkey][name][arm] = parse_kv(sp.stdout.strip())
            for ll_name, ll_spec in LL_CONFIGS.items():
                e2e_tasks.append((tkey, name, p, t, ll_name, ll_spec, "none-matched", "w6_stream_ht"))
                for arm in E2E_ARMS:
                    e2e_tasks.append((tkey, name, p, t, ll_name, ll_spec, "stream", arm))

    e2e_raw = {}
    def do_e2e(task):
        tkey, name, p, t, ll_name, ll_spec, mode, arm = task
        f = CG_DIR / f"e2e_{tkey}_{name}_{ll_name}_{mode}_{arm}.cg"
        cmd = [str(BIN), "cg", mode, arm, str(p), CB, str(t)]
        if mode == "stream":
            cmd.append("--matched-pool")
        c = run_cg(cmd, ll_spec, f)
        return task, c

    t0 = time.time()
    done = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        for task, c in ex.map(do_e2e, e2e_tasks):
            tkey, name, p, t, ll_name, ll_spec, mode, arm = task
            e2e_raw[(tkey, name, ll_name, mode, arm)] = c
            done += 1
            if done % 50 == 0 or done == len(e2e_tasks):
                print(f"  E2E CG: {done}/{len(e2e_tasks)} ({time.time() - t0:.1f}s)")

    for tkey, t, clist in e2e_sets:
        print(f"--- E2E {tkey} (vs w6_stream_ht) ---")
        for name in clist:
            rb = res["raw_sizes"][name]
            for ll_name in LL_CONFIGS:
                nc = e2e_raw[(tkey, name, ll_name, "none-matched", "w6_stream_ht")]
                for arm in E2E_ARMS:
                    net = diff_cg(e2e_raw[(tkey, name, ll_name, "stream", arm)], nc)
                    res["e2e_cg"][tkey][name][ll_name][arm] = {"abs": net, "norm_Ir": net["Ir"] / rb, "norm_DLmw": net["DLmw"] / rb}
            b20 = res["e2e_cg"][tkey][name]["LL20M"]["w6_stream_ht"]["abs"]["Ir"]
            b256 = res["e2e_cg"][tkey][name]["LL256K"]["LL256K" if False else "w6_stream_ht"]["abs"]["DLmw"]
            row = []
            for a, sh in [
                ("w6_stream_ht_probe384k_sel", "sel"),
                ("w6_stream_ht_probe384k_half", "half"),
                ("w6_stream_ht_probe384k_all", "all"),
                ("w6_stream_ht_probe384k_bt", "bt"),
                ("w6_stream_ht_probe384k_bt_budget", "btB"),
                ("w6_stream_ht_probe384k_fwdphi", "fwd"),
                ("w6_stream_ht_probe384k_bt_late", "btL"),
            ]:
                ir = (res["e2e_cg"][tkey][name]["LL20M"][a]["abs"]["Ir"] / b20 - 1) * 100
                dl = (res["e2e_cg"][tkey][name]["LL256K"][a]["abs"]["DLmw"] / b256 - 1) * 100
                st = res["e2e_stats"][tkey][name][a]
                row.append(f"{sh}={ir:+.2f}%/{dl:+.1f}%(rw={st['rf_waits']},ph={st['phi_hits']},le={st['late_ext']})")
            print(f"  {name:18s}: " + "  ".join(row[:4]))
            print(f"  {'':18s}  " + "  ".join(row[4:]))

    # 5. Idle-VM Wall-Time A/B (1w + 9r, serial, --matched-pool)
    print("\n=== 5. Idle-VM --matched-pool Wall-Time A/B (1w + 9r, serial) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        res["wall"][tkey] = {}
        for name in WALL_CORPORA:
            p = CMAP[name]
            l1 = wait_idle(0.6, max_wait_s=90)
            all_arms = ["none-matched"] + WALL_ARMS
            cmds = {}
            for a in all_arms:
                if a == "none-matched":
                    cmds[a] = [str(BIN), "cg", "none-matched", "w6_stream_ht", str(p), CB, str(t)]
                else:
                    cmds[a] = [str(BIN), "cg", "stream", a, str(p), CB, str(t), "--matched-pool"]
            for a in all_arms:
                time_cmd_ms(cmds[a])
            samples = {a: [] for a in all_arms}
            for r in range(9):
                order = all_arms[r % len(all_arms):] + all_arms[:r % len(all_arms)]
                for a in order:
                    ms, _, _ = time_cmd_ms(cmds[a])
                    samples[a].append(ms)
            none_med = statistics.median(samples["none-matched"])
            entry = {"load1": round(l1, 2), "none_ms": round(none_med, 3), "arms": {}}
            for a in WALL_ARMS:
                tot = statistics.median(samples[a])
                entry["arms"][a] = {"total_ms": round(tot, 3), "net_ms": round(tot - none_med, 3)}
            res["wall"][tkey][name] = entry
            w6n = entry["arms"]["w6_stream_ht"]["net_ms"]
            parts = [
                f"{sh}={(entry['arms'][a]['net_ms']/w6n-1)*100:+.1f}%"
                for a, sh in [
                    ("w6_stream_ht_probe384k_sel", "sel"),
                    ("w6_stream_ht_probe384k_half", "half"),
                    ("w6_stream_ht_probe384k_twothirds", "2/3"),
                    ("w6_stream_ht_probe384k_all", "all"),
                    ("w6_stream_ht_probe384k_bt", "bt"),
                    ("w6_stream_ht_probe384k_bt_budget", "btB"),
                    ("w6_stream_ht_probe384k_fwdphi", "fwd"),
                    ("w6_stream_ht_probe384k_bt_late", "btL"),
                ]
            ]
            print(f"  [{tkey}] {name:18s} l1={l1:.2f} none={none_med:.2f} w6={w6n:.2f} | " + " ".join(parts))

    OUT_JSON.write_text(json.dumps(res, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()

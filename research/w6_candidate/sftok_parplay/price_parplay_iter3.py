#!/usr/bin/env python3
"""Phase 3 (CP1c-Iter3) Verification on cal + dev ONLY (research/w6-sftok-parplay).

Composes ehalf_late (Probe384kEvenHalf + HandoffPriority + L2-lit) and
sel_late (Probe384kSelective + HandoffPriority + L2-lit) and checks:
1. Parity gate: 15 cal+dev x {ehalf_late, sel_late} x t in {1,2,4,10} x {stream,fresh} (240/240).
2. fresh NI check: Dual-LL CG (LL20M) on cg_wd-16 & cg_binary-8 (t=4) vs w6_stream_ht.
3. --matched-pool Dual-LL CG (LL20M + LL256K) + --stats: t=4 (10 corpora), t=10 (6 corpora).
4. Idle-VM (load1 < 0.6) serial 1w+9r --matched-pool wall-time A/B (t=4 & t=10).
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
OUT_JSON = ROOT / "research/w6_candidate/sftok_parplay/phase3_ehalf_late_dev.json"
CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/cg_parplay_p3"
)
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

NEW_ARMS = [
    "w6_stream_ht_probe384k_ehalf_late",
    "w6_stream_ht_probe384k_sel_late",
]

E2E_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_sel_late",
    "w6_stream_ht_probe384k_ehalf",
    "w6_stream_ht_probe384k_ehalf_late",
    "w6_stream_ht_probe384k_if1_late",
]

SHORT = {
    "w6_stream_ht_probe384k_sel": "sel",
    "w6_stream_ht_probe384k_sel_late": "selL",
    "w6_stream_ht_probe384k_ehalf": "ehalf",
    "w6_stream_ht_probe384k_ehalf_late": "ehalfL",
    "w6_stream_ht_probe384k_if1_late": "if1L",
}

E2E_T4_CORPORA = [
    "cg_wd-16",
    "cg_source-8",
    "cg_binary-8",
    "dev_bin_like_l6",
    "dev_dyn_16m",
    "dev_dyn_big_60m",
    "dev_dyn_20ch",
    "dev_late_extinct",
    "dev_mixed_sd",
    "dev_stored_6m",
]
E2E_T10_CORPORA = [
    "cg_wd-16",
    "dev_dyn_big_60m",
    "dev_dyn_20ch",
    "dev_late_extinct",
    "cg_binary-8",
    "dev_stored_6m",
]
WALL_CORPORA = [
    "dev_dyn_big_60m",
    "dev_dyn_20ch",
    "dev_late_extinct",
    "cg_wd-16",
    "cg_binary-8",
    "dev_stored_6m",
]
FRESH_NI_CORPORA = ["cg_wd-16", "cg_binary-8"]
FRESH_NI_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_ehalf_late",
    "w6_stream_ht_probe384k_sel_late",
    "w6_stream_ht_probe384k_if1_late",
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
    if out_f.exists() and out_f.stat().st_size > 100:
        return parse_cg(out_f)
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
    res = {"raw_sizes": {}, "parity": {}, "fresh_ni": {}, "e2e_stats": {}, "e2e_cg": {}, "wall": {}}

    want_sha = {}
    for name, p in ALL_CORPORA:
        raw = subprocess.run(["gzip", "-dc", str(p)], capture_output=True, check=True).stdout
        res["raw_sizes"][name] = len(raw)
        want_sha[name] = hashlib.sha256(raw).hexdigest()

    # 1. Parity Gate (15 cal+dev x 2 new arms x t in {1,2,4,10} x {stream,fresh} = 240)
    print("=== 1. Parity Gate (cal + dev, 2 new arms) ===")
    p_jobs = [
        (name, p, bnd, arm, t)
        for name, p in ALL_CORPORA
        for bnd in ("stream", "fresh")
        for arm in NEW_ARMS
        for t in (1, 2, 4, 10)
    ]

    def do_p(job):
        name, p, bnd, arm, t = job
        out = subprocess.run(
            [str(BIN), "sha", bnd, arm, str(p), CB, str(t)],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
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

    # 2. fresh NI check (LL20M, t=4)
    print("\n=== 2. fresh Non-Interference Check (LL20M, t=4) ===")
    for name in FRESH_NI_CORPORA:
        p = CMAP[name]
        rb = res["raw_sizes"][name]
        nc = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(p), CB, "4"], LL_CONFIGS["LL20M"], CG_DIR / f"fresh_{name}_none.cg")
        res["fresh_ni"][name] = {}
        vals = {}
        for arm in FRESH_NI_ARMS:
            c = run_cg([str(BIN), "cg", "fresh", arm, str(p), CB, "4"], LL_CONFIGS["LL20M"], CG_DIR / f"fresh_{name}_{arm}.cg")
            net = diff_cg(c, nc)
            vals[arm] = net["Ir"]
            res["fresh_ni"][name][arm] = {"Ir": net["Ir"], "Ir_per_B": net["Ir"] / rb}
        base = vals["w6_stream_ht"]
        parts = [f"{SHORT[a]}={(vals[a]/base-1)*100:+.4f}%" for a in FRESH_NI_ARMS[1:]]
        print(f"  {name:14s}: w6={base/rb:.4f} Ir/B | " + "  ".join(parts))

    # 3. End-to-end --matched-pool Dual-LL Cachegrind + --stats
    print("\n=== 3. End-to-End --matched-pool Cachegrind + --stats ===")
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
                sp = subprocess.run(
                    [str(BIN), "cg", "stream", arm, str(p), CB, str(t), "--matched-pool", "--stats"],
                    capture_output=True, text=True, check=True,
                )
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
            if done % 56 == 0 or done == len(e2e_tasks):
                print(f"  E2E CG: {done}/{len(e2e_tasks)} ({time.time() - t0:.1f}s)")

    for tkey, t, clist in e2e_sets:
        print(f"\n--- E2E {tkey} (vs w6_stream_ht) ---")
        for name in clist:
            rb = res["raw_sizes"][name]
            for ll_name in LL_CONFIGS:
                nc = e2e_raw[(tkey, name, ll_name, "none-matched", "w6_stream_ht")]
                for arm in E2E_ARMS:
                    net = diff_cg(e2e_raw[(tkey, name, ll_name, "stream", arm)], nc)
                    res["e2e_cg"][tkey][name][ll_name][arm] = {
                        "abs": net,
                        "norm_Ir": net["Ir"] / rb,
                        "norm_DLmw": net["DLmw"] / rb,
                    }
            b20 = res["e2e_cg"][tkey][name]["LL20M"]["w6_stream_ht"]["abs"]["Ir"]
            b256 = res["e2e_cg"][tkey][name]["LL256K"]["w6_stream_ht"]["abs"]["DLmw"]
            row = []
            for a in E2E_ARMS[1:]:
                ir = (res["e2e_cg"][tkey][name]["LL20M"][a]["abs"]["Ir"] / b20 - 1) * 100
                dl = (res["e2e_cg"][tkey][name]["LL256K"][a]["abs"]["DLmw"] / b256 - 1) * 100
                st = res["e2e_stats"][tkey][name][a]
                row.append(
                    f"{SHORT[a]}={ir:+.2f}%/{dl:+.1f}%(rf={st.get('rf_chunks',0)},rw={st.get('rf_waits',0)},cv={st.get('cv_waits',0)},le={st.get('late_ext',0)})"
                )
            print(f"  {name:18s}: " + "  ".join(row))

    # 4. Idle-VM Wall-Time A/B (1w + 9r, serial, --matched-pool)
    print("\n=== 4. Idle-VM --matched-pool Wall-Time A/B (1w + 9r, serial) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        res["wall"][tkey] = {}
        for name in WALL_CORPORA:
            p = CMAP[name]
            l1 = wait_idle(0.6, max_wait_s=90)
            all_arms = ["none-matched"] + E2E_ARMS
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
            for a in E2E_ARMS:
                tot = statistics.median(samples[a])
                entry["arms"][a] = {
                    "total_ms": round(tot, 3),
                    "net_ms": round(tot - none_med, 3),
                    "p25_ms": round(sorted(samples[a])[2] - none_med, 3),
                    "p75_ms": round(sorted(samples[a])[6] - none_med, 3),
                }
            res["wall"][tkey][name] = entry
            w6n = entry["arms"]["w6_stream_ht"]["net_ms"]
            parts = [
                f"{SHORT[a]}={(entry['arms'][a]['net_ms']/w6n-1)*100:+.1f}%"
                for a in E2E_ARMS[1:]
            ]
            print(f"  [{tkey}] {name:18s} l1={l1:.2f} none={none_med:.2f} w6={w6n:.2f} | " + " ".join(parts))

    OUT_JSON.write_text(json.dumps(res, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()

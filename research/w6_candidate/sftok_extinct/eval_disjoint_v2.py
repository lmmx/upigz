#!/usr/bin/env python3
"""Frozen zero-refit evaluation of CP2-Freeze (e3b13fe) on brand-new disjoint-v2 corpora.

Enforces:
- Exact source freeze: git diff e3b13fee075682ce87f54b06a7a1110b8e6be089 -- research/w6_candidate/src == empty
- Exact binary SHA-256: 54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f
- CLEAN-only corpora from disjoint_v2_overlap_audit.json
- Full SHA-256 parity gate (t in {1,2,4,10} x {stream,fresh} x evaluated arms)
- Dual-LL Cachegrind (LL20M + LL256K, --fair-sched=yes --cache-sim=yes --branch-sim=yes)
- Idle-VM (load1 < 0.6) serial 1w+9r alternating cold-subprocess wall-time A/B
- Zero-refit verbatim scoring of FROZEN_FORECAST_V2.md rules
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
FREEZE_SHA = "e3b13fee075682ce87f54b06a7a1110b8e6be089"
EXPECTED_BIN_SHA = "54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f"
AUDIT_JSON = ROOT / "research/w6_candidate/sftok_extinct/disjoint_v2_overlap_audit.json"
OUT_JSON = ROOT / "research/w6_candidate/sftok_extinct/disjoint_v2_eval_results.json"
OUT_TXT = ROOT / "research/w6_candidate/sftok_extinct/disjoint_v2_eval_summary.txt"
RAW_CG_DIR = Path("/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/cg_dv2")

CB = "1048576"

PARITY_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_all",
]

CG_ARMS = [
    "w5_highthread",
    "w6_stream_ht",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_all",
]

FRESH_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_all",
]

WALL_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_all",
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

T10_SUBSET = ["dv2-vim-10", "dv2-llvm-elf-16", "dv2-mixed-sd-10", "dv2-stored-8", "dv2-big-dyn-multiwave"]
FRESH_SUBSET = ["dv2-vim-10", "dv2-llvm-elf-16", "dv2-mixed-sd-10"]
WALL_T4_SUBSET = [
    "dv2-vim-10", "dv2-man-10", "dv2-perl-10", "dv2-cmake-10",
    "dv2-llvm-elf-16", "dv2-fonts-12", "dv2-mixed-sd-10",
    "dv2-stored-8", "dv2-big-dyn-multiwave",
]
WALL_T10_SUBSET = ["dv2-big-dyn-multiwave", "dv2-vim-10", "dv2-llvm-elf-16"]

# Corpus class labels locked purely by source modality (before looking at candidate results)
BINARY_MIXED_NAMES = {"dv2-llvm-elf-16", "dv2-llvm-elf-l9-12", "dv2-fonts-12", "dv2-mixed-sd-10"}
NONDYN_NAMES = {"dv2-stored-8", "dv2-multimember-10"}
DYNAMIC_NAMES = {"dv2-vim-10", "dv2-man-10", "dv2-perl-10", "dv2-cmake-10", "dv2-nmap-10", "dv2-big-dyn-multiwave"}


def verify_freeze() -> str:
    diff = subprocess.run(
        ["git", "diff", FREEZE_SHA, "--", "research/w6_candidate/src"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    if diff.strip():
        raise RuntimeError(f"SOURCE FREEZE VIOLATED:\n{diff}")
    h = hashlib.sha256(BIN.read_bytes()).hexdigest()
    if h != EXPECTED_BIN_SHA:
        raise RuntimeError(f"BINARY SHA MISMATCH: got {h}, want {EXPECTED_BIN_SHA}")
    print(f"FREEZE_OK commit={FREEZE_SHA[:7]} bin_sha256={h}")
    return h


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
    for req in ("Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise RuntimeError(f"missing {req} in {cg_path}")
    return d


def run_cg(cmd: list[str], ll_spec: str, cg_out: Path) -> dict:
    full = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--LL={ll_spec}", f"--cachegrind-out-file={cg_out}", "-q",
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
        err = p.stderr.read().decode("utf-8", "replace")
        p.stderr.close()
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {err}")
    p.stderr.close()
    return (t1 - t0) / 1e6, ru.ru_nvcsw + ru.ru_nivcsw, ru.ru_minflt


def wait_idle(thresh: float = 0.6, max_wait_s: int = 90) -> float:
    t0 = time.time()
    load = os.getloadavg()[0]
    while load >= thresh and (time.time() - t0) < max_wait_s:
        time.sleep(3)
        load = os.getloadavg()[0]
    return load


def iqr_ms(vals: list[float]) -> float:
    if len(vals) < 4:
        return 0.0
    qs = statistics.quantiles(vals, n=4)
    return qs[2] - qs[0]


def main():
    bin_sha = verify_freeze()
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)
    audit = json.loads(AUDIT_JSON.read_text(encoding="utf-8"))

    clean_corpora = [
        (name, Path(info["path"]), info["raw_bytes"])
        for name, info in audit["disjoint_v2"].items()
        if info["status"] == "CLEAN"
    ]
    print(f"Using {len(clean_corpora)} CLEAN disjoint-v2 corpora.")
    assert len(clean_corpora) >= 10, f"expected >= 10 clean corpora, got {len(clean_corpora)}"

    results = {
        "freeze_sha": FREEZE_SHA,
        "binary_sha256": bin_sha,
        "host_note": "4-vCPU Xeon 8581C cloud VM (wall times indicative only)",
        "corpora": {name: {"path": str(p), "raw_bytes": rb, "gz_bytes": p.stat().st_size} for name, p, rb in clean_corpora},
        "parity": {},
        "stats": {},
        "cg": {},
        "fresh_ni": {},
        "wall": {},
        "scoring": {},
    }

    # 1. Parity Gate: all CLEAN x t in {1,2,4,10} x {stream,fresh} x PARITY_ARMS
    print("\n=== 1. Parity Gate ===")
    expected_sha = {}
    for name, p, rb in clean_corpora:
        raw = subprocess.run(["gzip", "-dc", str(p)], capture_output=True, check=True).stdout
        assert len(raw) == rb
        expected_sha[name] = hashlib.sha256(raw).hexdigest()

    parity_jobs = []
    for name, p, rb in clean_corpora:
        for bnd in ("stream", "fresh"):
            for arm in PARITY_ARMS:
                for t in (1, 2, 4, 10):
                    parity_jobs.append((name, p, rb, bnd, arm, t))

    def do_parity(job):
        name, p, rb, bnd, arm, t = job
        out = subprocess.run(
            [str(BIN), "sha", bnd, arm, str(p), CB, str(t)],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        _, got_sha, got_n = out.split()
        ok = (got_sha == expected_sha[name] and int(got_n) == rb)
        return ok, job, got_sha, got_n

    p_checks = 0
    p_fails = 0
    p_fail_list = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        for ok, job, got_sha, got_n in ex.map(do_parity, parity_jobs):
            p_checks += 1
            if not ok:
                p_fails += 1
                p_fail_list.append(f"{job[0]}|{job[3]}|{job[4]}|t{job[5]} got={got_sha} n={got_n}")
                print(f"PARITY_FAIL {p_fail_list[-1]}")
    results["parity"] = {"checks": p_checks, "failures": p_fails, "fail_list": p_fail_list}
    print(f"PARITY checks={p_checks} failures={p_fails}")

    # 2. Stats + Dual-LL Cachegrind
    print("\n=== 2. Dual-LL Cachegrind + --stats ===")
    cg_tasks = []
    stats_tasks = []
    t_sets = [
        ("t4", 4, [c for c in clean_corpora]),
        ("t10", 10, [c for c in clean_corpora if c[0] in T10_SUBSET]),
    ]
    for tkey, t, clist in t_sets:
        results["stats"][tkey] = {}
        results["cg"][tkey] = {}
        for name, p, rb in clist:
            results["stats"][tkey][name] = {}
            results["cg"][tkey][name] = {"LL20M": {}, "LL256K": {}}
            for arm in CG_ARMS:
                stats_tasks.append((tkey, name, p, t, arm))
            for ll_name, ll_spec in LL_CONFIGS.items():
                cg_tasks.append((tkey, name, p, rb, t, ll_name, ll_spec, "none", "w6_stream_ht"))
                for arm in CG_ARMS:
                    cg_tasks.append((tkey, name, p, rb, t, ll_name, ll_spec, "stream", arm))

    # Fresh noninterference CG tasks (LL20M, t=4)
    fresh_list = [c for c in clean_corpora if c[0] in FRESH_SUBSET]
    for name, p, rb in fresh_list:
        results["fresh_ni"][name] = {}
        for arm in FRESH_ARMS:
            cg_tasks.append(("fresh_t4", name, p, rb, 4, "LL20M", LL_CONFIGS["LL20M"], "fresh", arm))

    # Run --stats serially (fast)
    for tkey, name, p, t, arm in stats_tasks:
        sp = subprocess.run(
            [str(BIN), "cg", "stream", arm, str(p), CB, str(t), "--stats"],
            capture_output=True, text=True, check=True,
        )
        results["stats"][tkey][name][arm] = parse_kv(sp.stdout.strip())
    print(f"Stats collected: {len(stats_tasks)} runs.")

    # Run Cachegrind with 3 parallel workers (counts are load-independent)
    raw_cg_cache = {}
    def do_cg(task):
        tkey, name, p, rb, t, ll_name, ll_spec, bnd, arm = task
        key_str = f"{tkey}_{name}_{ll_name}_{bnd}_{arm}"
        out_f = RAW_CG_DIR / f"{key_str}.cg"
        c = run_cg([str(BIN), "cg", bnd, arm, str(p), CB, str(t)], ll_spec, out_f)
        return task, c

    t_cg0 = time.time()
    done_cg = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        for task, c in ex.map(do_cg, cg_tasks):
            tkey, name, p, rb, t, ll_name, ll_spec, bnd, arm = task
            raw_cg_cache[(tkey, name, ll_name, bnd, arm)] = c
            done_cg += 1
            if done_cg % 25 == 0 or done_cg == len(cg_tasks):
                print(f"  CG progress: {done_cg}/{len(cg_tasks)} ({time.time() - t_cg0:.1f}s)")

    # Subtract none baseline and normalize
    for tkey, t, clist in t_sets:
        for name, p, rb in clist:
            for ll_name in LL_CONFIGS:
                none_c = raw_cg_cache[(tkey, name, ll_name, "none", "w6_stream_ht")]
                for arm in CG_ARMS:
                    net = diff_cg(raw_cg_cache[(tkey, name, ll_name, "stream", arm)], none_c)
                    results["cg"][tkey][name][ll_name][arm] = {"abs": net, "norm": norm_cg(net, rb)}

    for name, p, rb in fresh_list:
        none_c = raw_cg_cache[("t4", name, "LL20M", "none", "w6_stream_ht")]
        for arm in FRESH_ARMS:
            net = diff_cg(raw_cg_cache[("fresh_t4", name, "LL20M", "fresh", arm)], none_c)
            results["fresh_ni"][name][arm] = {"abs": net, "norm": norm_cg(net, rb)}

    # 3. Idle-VM Serial Paired Interleaved Cold-Subprocess Wall-Time A/B (1w + 9r)
    print("\n=== 3. Idle-VM Wall-Time A/B (1w + 9r, serial) ===")
    wall_sets = [
        ("t4", 4, [c for c in clean_corpora if c[0] in WALL_T4_SUBSET]),
        ("t10", 10, [c for c in clean_corpora if c[0] in WALL_T10_SUBSET]),
    ]
    for tkey, t, clist in wall_sets:
        results["wall"][tkey] = {}
        for name, p, rb in clist:
            l1 = wait_idle(0.6, max_wait_s=90)
            all_arms = ["none"] + WALL_ARMS
            cmds = {
                a: [str(BIN), "cg", "none" if a == "none" else "stream", "w6_stream_ht" if a == "none" else a, str(p), CB, str(t)]
                for a in all_arms
            }
            # 1 warmup
            for a in all_arms:
                time_cmd_ms(cmds[a])
            samples = {a: [] for a in all_arms}
            ctxsw = {a: [] for a in all_arms}
            minflt = {a: [] for a in all_arms}
            # 9 interleaved rounds, rotating order each round
            for r in range(9):
                order = all_arms[r % len(all_arms):] + all_arms[:r % len(all_arms)]
                for a in order:
                    ms, cs, mf = time_cmd_ms(cmds[a])
                    samples[a].append(ms)
                    ctxsw[a].append(cs)
                    minflt[a].append(mf)
            none_med = statistics.median(samples["none"])
            entry = {"load1_start": round(l1, 2), "none_ms": round(none_med, 3), "none_iqr": round(iqr_ms(samples["none"]), 3), "arms": {}}
            for a in WALL_ARMS:
                tot_med = statistics.median(samples[a])
                entry["arms"][a] = {
                    "total_ms": round(tot_med, 3),
                    "net_ms": round(tot_med - none_med, 3),
                    "iqr_ms": round(iqr_ms(samples[a]), 3),
                    "ctxsw_med": statistics.median(ctxsw[a]),
                    "minflt_med": statistics.median(minflt[a]),
                    "samples_ms": [round(x, 3) for x in samples[a]],
                }
            results["wall"][tkey][name] = entry
            w6_net = entry["arms"]["w6_stream_ht"]["net_ms"]
            sel_net = entry["arms"]["w6_stream_ht_probe384k_sel"]["net_ms"]
            last_net = entry["arms"]["w6_stream_ht_probe384k_last"]["net_ms"]
            all_net = entry["arms"]["w6_stream_ht_probe384k_all"]["net_ms"]
            print(
                f"  [{tkey}] {name:22s} load1={l1:.2f} none={none_med:.2f} "
                f"w6={w6_net:.2f} sel={sel_net:.2f}({(sel_net/w6_net-1)*100:+.1f}%) "
                f"last={last_net:.2f}({(last_net/w6_net-1)*100:+.1f}%) "
                f"all={all_net:.2f}({(all_net/w6_net-1)*100:+.1f}%)"
            )

    # 4. Zero-Refit Rule Scoring per FROZEN_FORECAST_V2.md
    print("\n=== 4. Zero-Refit Scoring (FROZEN_FORECAST_V2.md) ===")
    summary_lines = [
        f"CP2-Freeze: {FREEZE_SHA}",
        f"Binary SHA-256: {bin_sha}",
        f"Parity: {p_checks - p_fails}/{p_checks} PASS (failures={p_fails})",
        "",
    ]

    def score_arm(arm: str) -> dict:
        single_na_ok = True
        for name, p, rb in clean_corpora:
            st = results["stats"]["t4"][name][arm]
            if name != "dv2-multimember-10":
                if st.get("notify_all") != 1 or st.get("direct_c0") != 1:
                    single_na_ok = False
        hard_gate = (p_fails == 0) and single_na_ok

        def deltas(name):
            m20 = results["cg"]["t4"][name]["LL20M"]
            m256 = results["cg"]["t4"][name]["LL256K"]
            w6_ir = m20["w6_stream_ht"]["norm"]["Ir_per_B"]
            w5_ir = m20["w5_highthread"]["norm"]["Ir_per_B"]
            w6_dl = m256["w6_stream_ht"]["norm"]["DLmw_per_B"]
            a_ir = m20[arm]["norm"]["Ir_per_B"]
            a_dl = m256[arm]["norm"]["DLmw_per_B"]
            s_ir = m20["w6_stream_ht_sftok_direct"]["norm"]["Ir_per_B"]
            return (
                (a_ir / w6_ir - 1.0) * 100.0,
                (a_dl / w6_dl - 1.0) * 100.0,
                (a_ir / w5_ir - 1.0) * 100.0,
                (s_ir / w6_ir - 1.0) * 100.0,
            )

        dyn_names = [n for n, _, _ in clean_corpora if n in DYNAMIC_NAMES]
        bm_names = [n for n, _, _ in clean_corpora if n in BINARY_MIXED_NAMES]
        nd_names = [n for n, _, _ in clean_corpora if n in NONDYN_NAMES]

        dyn_ir = [deltas(n)[0] for n in dyn_names]
        dyn_dl = [deltas(n)[1] for n in dyn_names]
        dyn_vs_w5 = [deltas(n)[2] for n in dyn_names]
        dyn_med_ir = statistics.median(dyn_ir)
        dyn_win_ir = sum(1 for x in dyn_ir if x < 0.0) / len(dyn_ir)
        dyn_win_dl = sum(1 for x in dyn_dl if x < 0.0) / len(dyn_dl)
        dyn_beat_w5 = all(x < 0.0 for x in dyn_vs_w5)
        rule1 = (dyn_med_ir <= -3.0 and dyn_win_ir >= 0.8 and dyn_win_dl >= 0.8 and dyn_beat_w5)

        bm_ir = {n: deltas(n)[0] for n in bm_names}
        bm_dl = {n: deltas(n)[1] for n in bm_names}
        bm_sftok = {n: deltas(n)[3] for n in bm_names}
        worst_bm_arm = max(bm_ir.values())
        worst_bm_sftok = max(bm_sftok.values())
        rule2 = (
            all(v <= 1.5 for v in bm_ir.values())
            and all(v <= 5.0 for v in bm_dl.values())
            and (worst_bm_arm < worst_bm_sftok)
        )

        nd_ir = {n: deltas(n)[0] for n in nd_names}
        nd_dl = {n: deltas(n)[1] for n in nd_names}
        rule3 = all(v <= 1.5 for v in nd_ir.values()) and all(v <= 5.0 for v in nd_dl.values())

        fresh_deltas = {}
        for n in results["fresh_ni"]:
            base = results["fresh_ni"][n]["w6_stream_ht"]["norm"]["Ir_per_B"]
            val = results["fresh_ni"][n][arm]["norm"]["Ir_per_B"]
            fresh_deltas[n] = (val / base - 1.0) * 100.0
        rule4 = all(abs(v) <= 0.2 for v in fresh_deltas.values())

        dyn_wall_deltas = {}
        for n in dyn_names:
            if n in results["wall"]["t4"]:
                w6n = results["wall"]["t4"][n]["arms"]["w6_stream_ht"]["net_ms"]
                an = results["wall"]["t4"][n]["arms"][arm]["net_ms"]
                dyn_wall_deltas[n] = (an / w6n - 1.0) * 100.0
        dyn_wall_med = statistics.median(dyn_wall_deltas.values())
        mw_wall = dyn_wall_deltas.get("dv2-big-dyn-multiwave", 0.0)
        rule5 = (dyn_wall_med <= 5.0 and mw_wall <= 5.0)

        # Verdict mapping per FROZEN_FORECAST_V2.md
        stop_trigger = (
            (not hard_gate)
            or worst_bm_arm > 3.5
            or max(nd_ir.values()) > 3.0
            or dyn_med_ir > -1.0
        )
        if stop_trigger:
            verdict = "STOP"
        elif hard_gate and rule1 and rule2 and rule3 and rule4 and rule5:
            verdict = "SURVIVE"
        elif hard_gate and rule2 and rule3 and rule4:
            verdict = "CONDITIONAL"
        else:
            verdict = "CONDITIONAL_OR_STOP_CHECK"

        return {
            "verdict": verdict,
            "hard_gate": hard_gate,
            "single_na_ok": single_na_ok,
            "rule1_dyn": {"pass": rule1, "med_ir_pct": round(dyn_med_ir, 3), "win_ir_frac": dyn_win_ir, "win_dl_frac": dyn_win_dl, "beat_w5_all": dyn_beat_w5, "per_corpus_ir": {n: round(deltas(n)[0], 3) for n in dyn_names}, "per_corpus_dl": {n: round(deltas(n)[1], 3) for n in dyn_names}},
            "rule2_bm": {"pass": rule2, "worst_arm_ir_pct": round(worst_bm_arm, 3), "worst_sftok3233_ir_pct": round(worst_bm_sftok, 3), "ir": {k: round(v, 3) for k, v in bm_ir.items()}, "dl": {k: round(v, 3) for k, v in bm_dl.items()}},
            "rule3_nd": {"pass": rule3, "ir": {k: round(v, 3) for k, v in nd_ir.items()}, "dl": {k: round(v, 3) for k, v in nd_dl.items()}},
            "rule4_fresh": {"pass": rule4, "ir": {k: round(v, 4) for k, v in fresh_deltas.items()}},
            "rule5_wall": {"pass": rule5, "dyn_med_net_pct": round(dyn_wall_med, 2), "multiwave_t4_net_pct": round(mw_wall, 2), "per_corpus": {k: round(v, 2) for k, v in dyn_wall_deltas.items()}},
        }

    for arm in ("w6_stream_ht_probe384k_sel", "w6_stream_ht_probe384k_last"):
        sc = score_arm(arm)
        results["scoring"][arm] = sc
        line = (
            f"{arm}: VERDICT={sc['verdict']} "
            f"Hard={sc['hard_gate']} R1={sc['rule1_dyn']['pass']}(med={sc['rule1_dyn']['med_ir_pct']:+.2f}%) "
            f"R2={sc['rule2_bm']['pass']}(worst={sc['rule2_bm']['worst_arm_ir_pct']:+.2f}% vs sftok={sc['rule2_bm']['worst_sftok3233_ir_pct']:+.2f}%) "
            f"R3={sc['rule3_nd']['pass']} R4={sc['rule4_fresh']['pass']} "
            f"R5={sc['rule5_wall']['pass']}(med={sc['rule5_wall']['dyn_med_net_pct']:+.1f}%, mw={sc['rule5_wall']['multiwave_t4_net_pct']:+.1f}%)"
        )
        print(" ", line)
        summary_lines.append(line)

    # Also print compact per-corpus table
    summary_lines.append("")
    summary_lines.append("Corpus t=4 (vs w6_stream_ht: Ir/B / DLmw_256K):")
    for name, _, _ in clean_corpora:
        m20 = results["cg"]["t4"][name]["LL20M"]
        m256 = results["cg"]["t4"][name]["LL256K"]
        w6_ir = m20["w6_stream_ht"]["norm"]["Ir_per_B"]
        w6_dl = m256["w6_stream_ht"]["norm"]["DLmw_per_B"]
        parts = []
        for a, sh in [
            ("w6_stream_ht_sftok_direct", "sftok"),
            ("w6_stream_ht_probe384k_last", "p_last"),
            ("w6_stream_ht_probe384k_sel", "p_sel"),
            ("w6_stream_ht_probe384k_all", "p_all"),
            ("w6_stream_ht_s1i_all", "s1i"),
        ]:
            ir = (m20[a]["norm"]["Ir_per_B"] / w6_ir - 1) * 100
            dl = (m256[a]["norm"]["DLmw_per_B"] / w6_dl - 1) * 100
            parts.append(f"{sh}={ir:+.2f}%/{dl:+.1f}%")
        summary_lines.append(f"  {name:22s}: w6={w6_ir:.2f} | " + "  ".join(parts))

    OUT_JSON.write_text(json.dumps(results, indent=2), encoding="utf-8")
    OUT_TXT.write_text("\n".join(summary_lines) + "\n", encoding="utf-8")
    print(f"\nWrote {OUT_JSON} and {OUT_TXT}")


if __name__ == "__main__":
    main()

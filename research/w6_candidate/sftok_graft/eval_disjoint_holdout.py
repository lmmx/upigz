#!/usr/bin/env python3
"""Frozen holdout evaluation of SF-TOK graft (b3c16ce) against w6_stream_ht on 16 truly disjoint corpora."""

import hashlib
import json
import os
import statistics
import subprocess
import time
from pathlib import Path

REPO = Path("/home/antigravity/lmmx/upigz")
BIN = REPO / "research/w6_candidate/target/release/upigz_w6_candidate"
OUT_DIR = REPO / "research/w6_candidate/sftok_graft"
AUDIT_JSON = OUT_DIR / "disjoint_overlap_audit.json"
RAW_CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/sftok_holdout_cg"
)

FREEZE_SHA = "b3c16cefac0eab5410f9d32456f3053a8ffa6aed"
FREEZE_BIN_SHA256 = "a9727b7c1c4332f119f2242983f706c206c3a8fd0ac8a3df8d4a0c5fcbeaea0a"

ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_sftok_direct",
    "w6_stream_ht_sftok_last_direct",
]

LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}

CG_T4 = [
    ("val2-docs-12", "dynamic"),
    ("val2-jsonl-16", "dynamic"),
    ("val2-dense-l9-10", "dynamic"),
    ("val2-fast-l1-10", "dynamic"),
    ("disjoint-py312-10", "dynamic"),
    ("w3_binary", "binary"),
    ("heldout-elf-l9", "binary"),
    ("val2-mixed-stored-dyn-6", "mixed"),
    ("val2-stored-6", "stored"),
    ("val2-multimember-large", "multimember"),
    ("val2-short-bypass-1500k", "bypass"),
    ("val2-tiny-48k", "tiny"),
]

CG_T10 = [
    "val2-docs-12",
    "val2-jsonl-16",
    "disjoint-py312-10",
    "w3_binary",
    "val2-stored-6",
    "val2-multimember-large",
]

CG_FRESH = ["val2-docs-12", "val2-stored-6", "w3_binary"]

WALL_T4 = [
    "val2-docs-12",
    "val2-jsonl-16",
    "val2-dense-l9-10",
    "val2-fast-l1-10",
    "disjoint-py312-10",
    "w3_binary",
    "heldout-elf-l9",
    "val2-mixed-stored-dyn-6",
    "val2-stored-6",
    "val2-multimember-large",
]

WALL_T10 = ["val2-docs-12", "val2-jsonl-16", "disjoint-py312-10", "w3_binary"]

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
            raise RuntimeError(f"missing {req} in {cg_path} (events={events})")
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


def time_cmd_ms(cmd: list[str]) -> tuple[float, int, int]:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    if status != 0:
        err = p.stderr.read().decode("utf-8", "replace")
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {err}")
    p.stderr.close()
    return (t1 - t0) / 1e6, ru.ru_nvcsw + ru.ru_nivcsw, ru.ru_minflt


def wait_for_idle(max_wait_s: int = 90) -> float:
    t0 = time.time()
    while True:
        load1 = os.getloadavg()[0]
        if load1 < 0.6 or (time.time() - t0) >= max_wait_s:
            return load1
        time.sleep(3)


def main():
    # 0. Verify frozen source & binary identity
    diff = subprocess.run(
        ["git", "diff", FREEZE_SHA, "--", "research/w6_candidate/src"],
        cwd=REPO, capture_output=True, text=True, check=True,
    ).stdout
    assert diff == "", f"source modified since freeze!\n{diff[:500]}"
    bin_sha = hashlib.sha256(BIN.read_bytes()).hexdigest()
    assert bin_sha == FREEZE_BIN_SHA256, f"binary SHA mismatch: {bin_sha} != {FREEZE_BIN_SHA256}"
    print(f"FREEZE_VERIFIED sha={FREEZE_SHA[:7]} bin_sha256={bin_sha}")

    audit = json.loads(AUDIT_JSON.read_text(encoding="utf-8"))
    holdouts = {k: v for k, v in audit["holdouts"].items() if v["status"] == "CLEAN"}
    assert len(holdouts) == 16, f"expected 16 clean holdouts, got {len(holdouts)}"
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)

    results = {
        "freeze_sha": FREEZE_SHA,
        "binary_sha256": bin_sha,
        "excluded_overlaps": [k for k, v in audit["holdouts"].items() if v["status"] != "CLEAN"],
        "parity": {"checks": 0, "failures": 0, "details": []},
        "cg_t4": {},
        "cg_t10": {},
        "cg_fresh": {},
        "stats_t4": {},
        "stats_t10": {},
        "wall_t4": {},
        "wall_t10": {},
    }

    # 1. Parity Gate: 16 x 3 x 4 x 2 = 384 checks
    print("\n=== 1. Holdout SHA-256 Parity Gate (384 checks) ===")
    checks = 0
    fails = 0
    for name in sorted(holdouts.keys()):
        p = Path(holdouts[name]["path"])
        raw = subprocess.run(["gzip", "-dc", str(p)], capture_output=True, check=True).stdout
        want = hashlib.sha256(raw).hexdigest()
        want_n = len(raw)
        for arm in ARMS:
            for t in (1, 2, 4, 10):
                for mode in ("stream", "fresh"):
                    out = subprocess.run(
                        [str(BIN), "sha", mode, arm, str(p), "1048576", str(t)],
                        capture_output=True, text=True, check=True,
                    ).stdout.strip()
                    tag, got_sha, got_n = out.split()
                    assert tag == "SHA"
                    checks += 1
                    if got_sha != want or int(got_n) != want_n:
                        fails += 1
                        results["parity"]["details"].append(
                            f"FAIL {name} {arm} {mode} t={t}: got={got_sha}({got_n}) want={want}({want_n})"
                        )
                        print(results["parity"]["details"][-1])
    results["parity"]["checks"] = checks
    results["parity"]["failures"] = fails
    print(f"HOLDOUT_PARITY checks={checks} failures={fails}")
    assert checks == 384 and fails == 0

    # 2. Cachegrind t=4 (12 disjoint corpora, LL20M + LL256K) + --stats
    print("\n=== 2. Cachegrind t=4 (12 disjoint corpora, LL20M + LL256K) ===")
    for name, cls in CG_T4:
        p = Path(holdouts[name]["path"])
        raw_b = holdouts[name]["raw_bytes"]
        results["stats_t4"][name] = {}
        for arm in ARMS:
            sp = subprocess.run(
                [str(BIN), "cg", "stream", arm, str(p), "1048576", "4", "--stats"],
                capture_output=True, text=True, check=True,
            )
            results["stats_t4"][name][arm] = parse_kv_line(sp.stdout.strip())

        results["cg_t4"][name] = {"class": cls, "raw_bytes": raw_b, "ll": {}}
        for ll_name, ll_spec in LL_CONFIGS.items():
            none_c = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(p), "1048576", "4"], ll_spec, RAW_CG_DIR / f"t4_{name}_{ll_name}_none.cg")
            results["cg_t4"][name]["ll"][ll_name] = {}
            for arm in ARMS:
                c = run_cg([str(BIN), "cg", "stream", arm, str(p), "1048576", "4"], ll_spec, RAW_CG_DIR / f"t4_{name}_{ll_name}_{arm}.cg")
                net = diff_cg(c, none_c)
                results["cg_t4"][name]["ll"][ll_name][arm] = {"abs": net, "norm": norm_cg(net, raw_b)}
        b20 = results["cg_t4"][name]["ll"]["LL20M"]["w6_stream_ht"]["norm"]
        d20 = results["cg_t4"][name]["ll"]["LL20M"]["w6_stream_ht_sftok_direct"]["norm"]
        l20 = results["cg_t4"][name]["ll"]["LL20M"]["w6_stream_ht_sftok_last_direct"]["norm"]
        b256 = results["cg_t4"][name]["ll"]["LL256K"]["w6_stream_ht"]["norm"]
        d256 = results["cg_t4"][name]["ll"]["LL256K"]["w6_stream_ht_sftok_direct"]["norm"]
        l256 = results["cg_t4"][name]["ll"]["LL256K"]["w6_stream_ht_sftok_last_direct"]["norm"]
        st = results["stats_t4"][name]["w6_stream_ht_sftok_direct"]
        sb = results["stats_t4"][name]["w6_stream_ht"]
        ir_d = (d20["Ir_per_B"] / b20["Ir_per_B"] - 1) * 100
        ir_l = (l20["Ir_per_B"] / b20["Ir_per_B"] - 1) * 100
        dmw_d = (d256["DLmw_per_B"] / b256["DLmw_per_B"] - 1) * 100 if b256["DLmw_per_B"] else 0.0
        dmw_l = (l256["DLmw_per_B"] / b256["DLmw_per_B"] - 1) * 100 if b256["DLmw_per_B"] else 0.0
        print(
            f"  {name:24s} [{cls:11s}] base={b20['Ir_per_B']:6.2f}Ir/B | "
            f"direct: {ir_d:+6.2f}%Ir {dmw_d:+5.1f}%DLmw256 (rf={st['rf_chunks']},ext={st['extinct']}/{sb['extinct']},na={st['notify_all']}) | "
            f"last: {ir_l:+6.2f}%Ir {dmw_l:+5.1f}%DLmw256"
        )

    # 3. Cachegrind t=10 (6 representative disjoint corpora)
    print("\n=== 3. Cachegrind t=10 (6 representative disjoint corpora) ===")
    for name in CG_T10:
        p = Path(holdouts[name]["path"])
        raw_b = holdouts[name]["raw_bytes"]
        results["stats_t10"][name] = {}
        for arm in ARMS:
            sp = subprocess.run(
                [str(BIN), "cg", "stream", arm, str(p), "1048576", "10", "--stats"],
                capture_output=True, text=True, check=True,
            )
            results["stats_t10"][name][arm] = parse_kv_line(sp.stdout.strip())
        results["cg_t10"][name] = {"raw_bytes": raw_b, "ll": {}}
        for ll_name, ll_spec in LL_CONFIGS.items():
            none_c = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(p), "1048576", "10"], ll_spec, RAW_CG_DIR / f"t10_{name}_{ll_name}_none.cg")
            results["cg_t10"][name]["ll"][ll_name] = {}
            for arm in ARMS:
                c = run_cg([str(BIN), "cg", "stream", arm, str(p), "1048576", "10"], ll_spec, RAW_CG_DIR / f"t10_{name}_{ll_name}_{arm}.cg")
                net = diff_cg(c, none_c)
                results["cg_t10"][name]["ll"][ll_name][arm] = {"abs": net, "norm": norm_cg(net, raw_b)}
        b20 = results["cg_t10"][name]["ll"]["LL20M"]["w6_stream_ht"]["norm"]
        d20 = results["cg_t10"][name]["ll"]["LL20M"]["w6_stream_ht_sftok_direct"]["norm"]
        l20 = results["cg_t10"][name]["ll"]["LL20M"]["w6_stream_ht_sftok_last_direct"]["norm"]
        b256 = results["cg_t10"][name]["ll"]["LL256K"]["w6_stream_ht"]["norm"]
        d256 = results["cg_t10"][name]["ll"]["LL256K"]["w6_stream_ht_sftok_direct"]["norm"]
        st = results["stats_t10"][name]["w6_stream_ht_sftok_direct"]
        print(
            f"  {name:24s} t=10 base={b20['Ir_per_B']:6.2f}Ir/B | "
            f"direct: {(d20['Ir_per_B']/b20['Ir_per_B']-1)*100:+6.2f}%Ir {(d256['DLmw_per_B']/b256['DLmw_per_B']-1)*100:+5.1f}%DLmw256 (rf={st['rf_chunks']},na={st['notify_all']}) | "
            f"last: {(l20['Ir_per_B']/b20['Ir_per_B']-1)*100:+6.2f}%Ir"
        )

    # 4. fresh noninterference check (3 corpora, t=4, LL20M)
    print("\n=== 4. Fresh Noninterference Check (t=4, LL20M) ===")
    for name in CG_FRESH:
        p = Path(holdouts[name]["path"])
        raw_b = holdouts[name]["raw_bytes"]
        none_c = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(p), "1048576", "4"], LL_CONFIGS["LL20M"], RAW_CG_DIR / f"fresh_{name}_none.cg")
        results["cg_fresh"][name] = {}
        for arm in ARMS:
            c = run_cg([str(BIN), "cg", "fresh", arm, str(p), "1048576", "4"], LL_CONFIGS["LL20M"], RAW_CG_DIR / f"fresh_{name}_{arm}.cg")
            net = diff_cg(c, none_c)
            results["cg_fresh"][name][arm] = {"abs": net, "norm": norm_cg(net, raw_b)}
        bi = results["cg_fresh"][name]["w6_stream_ht"]["abs"]["Ir"]
        di = results["cg_fresh"][name]["w6_stream_ht_sftok_direct"]["abs"]["Ir"]
        li = results["cg_fresh"][name]["w6_stream_ht_sftok_last_direct"]["abs"]["Ir"]
        print(f"  {name:24s} fresh direct={(di/bi-1)*100:+.4f}% last={(li/bi-1)*100:+.4f}%")

    # 5. Idle-VM Paired Interleaved Cold-Subprocess Wall-Time A/B
    print("\n=== 5. Idle-VM Wall-Time A/B (1 warmup + 9 alternating rounds; indicative 4-vCPU Xeon 8581C) ===")
    def run_wall_suite(names: list[str], t: int, dst: dict):
        for name in names:
            p = Path(holdouts[name]["path"])
            load1 = wait_for_idle(60)
            none_s = [time_cmd_ms([str(BIN), "cg", "none", "w6_stream_ht", str(p), "1048576", str(t)])[0] for _ in range(7)]
            for arm in ARMS:
                time_cmd_ms([str(BIN), "cg", "stream", arm, str(p), "1048576", str(t)])
            samples = {arm: [] for arm in ARMS}
            for r in range(9):
                order = ARMS if r % 2 == 0 else list(reversed(ARMS))
                for arm in order:
                    ms, ctx, flt = time_cmd_ms([str(BIN), "cg", "stream", arm, str(p), "1048576", str(t)])
                    samples[arm].append({"total_ms": ms, "ctxsw": ctx, "minflt": flt})
            med_none = statistics.median(none_s)
            none_q = statistics.quantiles(none_s, n=4)
            entry = {
                "load1_start": load1,
                "none_med_ms": med_none,
                "none_iqr_ms": none_q[2] - none_q[0],
                "none_samples_ms": none_s,
                "arms": {},
            }
            for arm in ARMS:
                vals = [x["total_ms"] for x in samples[arm]]
                med = statistics.median(vals)
                q = statistics.quantiles(vals, n=4)
                entry["arms"][arm] = {
                    "med_total_ms": med,
                    "iqr_total_ms": q[2] - q[0],
                    "med_net_ms": med - med_none,
                    "med_ctxsw": statistics.median([x["ctxsw"] for x in samples[arm]]),
                    "med_minflt": statistics.median([x["minflt"] for x in samples[arm]]),
                    "samples": samples[arm],
                }
            dst[name] = entry
            b = entry["arms"]["w6_stream_ht"]
            d = entry["arms"]["w6_stream_ht_sftok_direct"]
            l = entry["arms"]["w6_stream_ht_sftok_last_direct"]
            print(
                f"  t={t:2d} {name:24s} (load={load1:.2f}, none={med_none:.2f}ms): "
                f"base={b['med_total_ms']:.2f}ms(net {b['med_net_ms']:.2f}) | "
                f"direct={d['med_total_ms']:.2f}ms(net {d['med_net_ms']:.2f}, {(d['med_total_ms']/b['med_total_ms']-1)*100:+.1f}%tot/{(d['med_net_ms']/b['med_net_ms']-1)*100:+.1f}%net) | "
                f"last={l['med_total_ms']:.2f}ms(net {l['med_net_ms']:.2f})"
            )

    run_wall_suite(WALL_T4, 4, results["wall_t4"])
    run_wall_suite(WALL_T10, 10, results["wall_t10"])

    # 6. Score Frozen Pre-Holdout Rules Verbatim
    print("\n=== 6. Frozen STOP/SURVIVE Scoring ===")
    dyn_names = [n for n, c in CG_T4 if c == "dynamic"]
    nd_names = [n for n, c in CG_T4 if c in ("stored", "multimember")]
    all_names = [n for n, _ in CG_T4]

    def deltas_for(arm: str, names: list[str], ll: str, metric: str) -> list[float]:
        out = []
        for n in names:
            bv = results["cg_t4"][n]["ll"][ll]["w6_stream_ht"]["norm"][metric]
            av = results["cg_t4"][n]["ll"][ll][arm]["norm"][metric]
            out.append((av / bv - 1.0) * 100.0 if bv else 0.0)
        return out

    scoring = {}
    for arm in ("w6_stream_ht_sftok_direct", "w6_stream_ht_sftok_last_direct"):
        dyn_ir = deltas_for(arm, dyn_names, "LL20M", "Ir_per_B")
        dyn_dmw = deltas_for(arm, dyn_names, "LL256K", "DLmw_per_B")
        nd_ir = deltas_for(arm, nd_names, "LL20M", "Ir_per_B")
        nd_dmw = deltas_for(arm, nd_names, "LL256K", "DLmw_per_B")
        all_ir = deltas_for(arm, all_names, "LL20M", "Ir_per_B")
        all_dmw = deltas_for(arm, all_names, "LL256K", "DLmw_per_B")
        fresh_ir = [
            (results["cg_fresh"][n][arm]["abs"]["Ir"] / results["cg_fresh"][n]["w6_stream_ht"]["abs"]["Ir"] - 1.0) * 100.0
            for n in CG_FRESH
        ]
        dyn_wall_net = [
            (results["wall_t4"][n]["arms"][arm]["med_net_ms"] / results["wall_t4"][n]["arms"]["w6_stream_ht"]["med_net_ms"] - 1.0) * 100.0
            for n in dyn_names
        ]
        dyn_wall_tot = [
            (results["wall_t4"][n]["arms"][arm]["med_total_ms"] / results["wall_t4"][n]["arms"]["w6_stream_ht"]["med_total_ms"] - 1.0) * 100.0
            for n in dyn_names
        ]

        r1_med_ir = statistics.median(dyn_ir)
        r1_win_ir = sum(1 for x in dyn_ir if x < 0)
        r1_win_dmw = sum(1 for x in dyn_dmw if x < 0)
        r1_pass = (r1_med_ir <= -3.0) and (r1_win_ir >= 4) and (r1_win_dmw >= 4)
        r2_pass = (max(nd_ir) <= 1.5) and (max(nd_dmw) <= 5.0)
        r3_pass = (max(all_ir) <= 3.5) and (max(all_dmw) <= 5.0)
        r4_pass = all(abs(x) <= 0.2 for x in fresh_ir)
        r5_pass = statistics.median(dyn_wall_net) <= 5.0

        if not r1_pass or max(nd_ir) > 3.0:
            verdict = "STOP"
        elif r1_pass and r2_pass and r3_pass and r4_pass and r5_pass:
            verdict = "SURVIVE"
        else:
            verdict = "CONDITIONAL"

        scoring[arm] = {
            "verdict": verdict,
            "r1_dyn_ir_pct": dict(zip(dyn_names, dyn_ir)),
            "r1_dyn_dmw256_pct": dict(zip(dyn_names, dyn_dmw)),
            "r1_med_dyn_ir_pct": r1_med_ir,
            "r1_win_ir": f"{r1_win_ir}/{len(dyn_names)}",
            "r1_win_dmw256": f"{r1_win_dmw}/{len(dyn_names)}",
            "r1_pass": r1_pass,
            "r2_nd_ir_pct": dict(zip(nd_names, nd_ir)),
            "r2_nd_dmw256_pct": dict(zip(nd_names, nd_dmw)),
            "r2_pass": r2_pass,
            "r3_max_ir_pct": max(all_ir),
            "r3_max_dmw256_pct": max(all_dmw),
            "r3_pass": r3_pass,
            "r4_fresh_ir_pct": dict(zip(CG_FRESH, fresh_ir)),
            "r4_pass": r4_pass,
            "r5_med_dyn_wall_net_pct": statistics.median(dyn_wall_net),
            "r5_med_dyn_wall_tot_pct": statistics.median(dyn_wall_tot),
            "r5_pass": r5_pass,
        }
        print(
            f"  {arm}: VERDICT={verdict} | "
            f"R1={r1_pass} (med {r1_med_ir:+.2f}%, wins Ir={r1_win_ir}/5 DLmw256={r1_win_dmw}/5) | "
            f"R2={r2_pass} (max {max(nd_ir):+.2f}%Ir/{max(nd_dmw):+.1f}%DLmw256) | "
            f"R3={r3_pass} (max {max(all_ir):+.2f}%Ir/{max(all_dmw):+.1f}%DLmw256) | "
            f"R4={r4_pass} | R5={r5_pass} (med wall net {statistics.median(dyn_wall_net):+.1f}%, tot {statistics.median(dyn_wall_tot):+.1f}%)"
        )

    results["scoring"] = scoring
    out_json = OUT_DIR / "disjoint_eval_results.json"
    with open(out_json, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)

    # Also write compact text summary
    summary_lines = [
        f"SF-TOK Graft Frozen Disjoint Holdout Evaluation Summary",
        f"Freeze SHA: {FREEZE_SHA}",
        f"Binary SHA-256: {bin_sha}",
        f"Excluded overlaps: {', '.join(results['excluded_overlaps'])}",
        f"Parity: {checks}/{checks} PASS ({fails} failures)",
        "",
    ]
    for arm, sc in scoring.items():
        summary_lines.append(
            f"{arm}: VERDICT={sc['verdict']} R1={sc['r1_pass']}(med {sc['r1_med_dyn_ir_pct']:+.2f}%) "
            f"R2={sc['r2_pass']} R3={sc['r3_pass']}(max {sc['r3_max_ir_pct']:+.2f}%Ir) "
            f"R4={sc['r4_pass']} R5={sc['r5_pass']}(med wall net {sc['r5_med_dyn_wall_net_pct']:+.1f}%)"
        )
    out_txt = OUT_DIR / "disjoint_eval_summary.txt"
    out_txt.write_text("\n".join(summary_lines) + "\n", encoding="utf-8")
    print(f"\nWrote {out_json} and {out_txt}")


if __name__ == "__main__":
    main()

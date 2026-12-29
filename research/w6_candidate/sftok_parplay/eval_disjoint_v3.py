#!/usr/bin/env python3
"""Frozen zero-refit evaluation on CLEAN disjoint-v3 corpora (CP2-Freeze cdc03ed).

Asserts:
- zero edits to research/w6_candidate/src/ since CP2-Freeze (cdc03ed)
- exact release binary SHA-256: 8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e

Evaluates FROZEN_FORECAST_V3.md rules verbatim:
- Hard Exactness Gate: all CLEAN x t in {1,2,4,10,16} x {stream,fresh} x 6 W6 arms
  plus notify_all == num_members and direct_c0 == num_members invariants.
- fresh NI check (LL20M, t=4) on 3 CLEAN corpora (dynamic, binary, stored).
- --matched-pool Dual-LL CG (LL20M + LL256K) + --stats:
    t=4: all CLEAN corpora x 6 W6 arms (+ w5_highthread on non-extinct dynamic)
    t=10: multi-chunk + guard corpora x 6 W6 arms
    t=16: dv3-big-dyn-multiwave, dv3-late-extinct-12, dv3-barely-comp-12,
          dv3-gradle-bin-14, dv3-stored-8 x 6 W6 arms
- Idle-VM (load1 < 0.6) serial 1w+9r --matched-pool wall-time A/B (t=4 & t=10).
- Programmatic verbatim Rule 1-5 & Verdict scoring for primary (ehalf_late)
  and control (sel_late), plus ablation summaries (ehalf, if1_late, sel).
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
FREEZE_COMMIT = "cdc03ed89c4c410bb876575fc892d9c5971d90a9"
WANT_BIN_SHA = "8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e"
DV3_DIR = Path("/home/antigravity/upigz-disjoint-v3")
AUDIT_JSON = ROOT / "research/w6_candidate/sftok_parplay/disjoint_v3_overlap_audit.json"
OUT_JSON = ROOT / "research/w6_candidate/sftok_parplay/disjoint_v3_eval.json"
CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/cg_disjoint_v3"
)
CB = "1048576"

ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_ehalf_late",
    "w6_stream_ht_probe384k_sel_late",
    "w6_stream_ht_probe384k_ehalf",
    "w6_stream_ht_probe384k_if1_late",
    "w6_stream_ht_probe384k_sel",
]
SHORT = {
    "w6_stream_ht": "w6",
    "w6_stream_ht_probe384k_ehalf_late": "ehalfL",
    "w6_stream_ht_probe384k_sel_late": "selL",
    "w6_stream_ht_probe384k_ehalf": "ehalf",
    "w6_stream_ht_probe384k_if1_late": "if1L",
    "w6_stream_ht_probe384k_sel": "sel",
}

LL_CONFIGS = {"LL20M": "20971520,20,64", "LL256K": "262144,8,64"}
EVENTS_ORDER = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]

T16_SET = {
    "dv3-big-dyn-multiwave.gz",
    "dv3-late-extinct-12.gz",
    "dv3-barely-comp-12.gz",
    "dv3-gradle-bin-14.tar.gz",
    "dv3-stored-8.gz",
}
T10_FORCE_SET = {
    "dv3-stored-8.gz",
    "dv3-multimember-10.gz",
    "dv3-late-extinct-12.gz",
    "dv3-barely-comp-12.gz",
    "dv3-gradle-bin-14.tar.gz",
}
WALL_T10_SET = {
    "dv3-big-dyn-multiwave.gz",
    "dv3-late-extinct-12.gz",
    "dv3-barely-comp-12.gz",
    "dv3-stored-8.gz",
}
FRESH_NI_SET = {
    "dv3-i18n-10.tar.gz",
    "dv3-gradle-bin-14.tar.gz",
    "dv3-stored-8.gz",
}


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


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


def score_arm(arm: str, res: dict, clean_specs: list[dict]) -> dict:
    """Evaluate FROZEN_FORECAST_V3.md Rules 1-5 verbatim for `arm`."""
    dyn_cls = {"dynamic", "dynamic-multiwave"}
    r2_cls = {"binary", "mixed-sd", "late-extinct", "barely-comp-dyn"}
    r3_cls = {"stored", "multimember"}

    dyn_names = [s["file"] for s in clean_specs if s["class"] in dyn_cls]
    r2_names = [s["file"] for s in clean_specs if s["class"] in r2_cls]
    r3_names = [s["file"] for s in clean_specs if s["class"] in r3_cls]

    def ir_pct(tkey: str, name: str, a: str) -> float:
        b = res["e2e_cg"][tkey][name]["LL20M"]["w6_stream_ht"]["abs"]["Ir"]
        v = res["e2e_cg"][tkey][name]["LL20M"][a]["abs"]["Ir"]
        return (v / b - 1.0) * 100.0

    def dl_pct(tkey: str, name: str, a: str) -> float:
        b = res["e2e_cg"][tkey][name]["LL256K"]["w6_stream_ht"]["abs"]["DLmw"]
        v = res["e2e_cg"][tkey][name]["LL256K"][a]["abs"]["DLmw"]
        return (v / b - 1.0) * 100.0

    def wall_pct(tkey: str, name: str, a: str) -> float:
        b = res["wall"][tkey][name]["arms"]["w6_stream_ht"]["net_ms"]
        v = res["wall"][tkey][name]["arms"][a]["net_ms"]
        return (v / b - 1.0) * 100.0

    # Hard gate
    hard_pass = (
        res["parity"]["failures"] == 0
        and res["invariants"]["failures"] == 0
    )

    # Rule 1
    dyn_t4_ir = {n: ir_pct("t4", n, arm) for n in dyn_names}
    dyn_t4_dl = {n: dl_pct("t4", n, arm) for n in dyn_names}
    dyn_t4_vs_w5 = {}
    for n in dyn_names:
        v = res["e2e_cg"]["t4"][n]["LL20M"][arm]["abs"]["Ir"]
        w5 = res["w5_t4"][n]["abs"]["Ir"]
        dyn_t4_vs_w5[n] = (v / w5 - 1.0) * 100.0
    med_dyn_t4_ir = statistics.median(dyn_t4_ir.values()) if dyn_t4_ir else 0.0
    ir_win_frac = sum(1 for x in dyn_t4_ir.values() if x < 0.0) / max(len(dyn_t4_ir), 1)
    dl_win_frac = sum(1 for x in dyn_t4_dl.values() if x < 0.0) / max(len(dyn_t4_dl), 1)
    beats_w5_all = all(x < 0.0 for x in dyn_t4_vs_w5.values())

    dyn_t10_multi = [
        n for n in dyn_names
        if n in res["e2e_cg"]["t10"] and res["e2e_stats"]["t10"][n]["w6_stream_ht"].get("chunks_kept", 0) >= 4
    ]
    dyn_t10_ir = {n: ir_pct("t10", n, arm) for n in dyn_t10_multi}
    med_dyn_t10_ir = statistics.median(dyn_t10_ir.values()) if dyn_t10_ir else 0.0

    r1_pass = (
        med_dyn_t4_ir <= -3.0
        and ir_win_frac >= 0.80
        and dl_win_frac >= 0.80
        and beats_w5_all
        and (len(dyn_t10_ir) == 0 or med_dyn_t10_ir <= -3.0)
    )

    # Rule 2
    r2_ir = {n: ir_pct("t4", n, arm) for n in r2_names}
    r2_dl = {n: dl_pct("t4", n, arm) for n in r2_names}
    r2_bounds_ok = all(r2_ir[n] <= 1.5 and r2_dl[n] <= 5.0 for n in r2_names)
    late_name = "dv3-late-extinct-12.gz"
    late_check = None
    if late_name in r2_names:
        st_arm = res["e2e_stats"]["t4"][late_name][arm]
        st_eh = res["e2e_stats"]["t4"][late_name]["w6_stream_ht_probe384k_ehalf"]
        ir_eh = ir_pct("t4", late_name, "w6_stream_ht_probe384k_ehalf")
        late_check = {
            "arm_ir_pct": round(r2_ir[late_name], 4),
            "ehalf_ir_pct": round(ir_eh, 4),
            "arm_rf_waits": st_arm.get("rf_waits", 0),
            "ehalf_rf_waits": st_eh.get("rf_waits", 0),
            "arm_late_ext": st_arm.get("late_ext", 0),
            "improves_over_ehalf": (
                r2_ir[late_name] < ir_eh
                and st_arm.get("rf_waits", 0) < st_eh.get("rf_waits", 0)
                and st_arm.get("late_ext", 0) >= 1
            ),
        }
    # For primary (ehalf_late), Rule 2 strictly requires late_check.improves_over_ehalf
    r2_pass = r2_bounds_ok and (
        arm != "w6_stream_ht_probe384k_ehalf_late"
        or (late_check is not None and late_check["improves_over_ehalf"])
    )

    # Rule 3
    r3_t4_ir = {n: ir_pct("t4", n, arm) for n in r3_names}
    r3_t4_dl = {n: dl_pct("t4", n, arm) for n in r3_names}
    r3_t10_ir = {n: ir_pct("t10", n, arm) for n in r3_names if n in res["e2e_cg"]["t10"]}
    r3_t10_dl = {n: dl_pct("t10", n, arm) for n in r3_names if n in res["e2e_cg"]["t10"]}
    stored_rf0 = all(
        res["e2e_stats"][tk][n][arm].get("rf_chunks", 0) == 0
        for tk in ("t4", "t10")
        for n in r3_names
        if n == "dv3-stored-8.gz" and n in res["e2e_stats"][tk]
    )
    r3_pass = (
        all(r3_t4_ir[n] <= 1.5 and r3_t4_dl[n] <= 5.0 for n in r3_names)
        and all(r3_t10_ir[n] <= 1.5 and r3_t10_dl[n] <= 5.0 for n in r3_t10_ir)
        and stored_rf0
    )

    # Rule 4
    fresh_deltas = {}
    for n, dvals in res["fresh_ni"].items():
        base = dvals["w6_stream_ht"]["Ir"]
        fresh_deltas[n] = (dvals[arm]["Ir"] / base - 1.0) * 100.0
    r4_pass = all(abs(x) <= 0.2 for x in fresh_deltas.values())

    # Rule 5
    dyn_wall_t4 = {n: wall_pct("t4", n, arm) for n in dyn_names if n in res["wall"]["t4"]}
    med_dyn_wall_t4 = statistics.median(dyn_wall_t4.values()) if dyn_wall_t4 else 0.0
    mw_name = "dv3-big-dyn-multiwave.gz"
    mw_wall_t4 = dyn_wall_t4.get(mw_name, 0.0)
    r5_pass = med_dyn_wall_t4 <= 5.0 and mw_wall_t4 <= 5.0

    # STOP overrides per FROZEN_FORECAST_V3.md
    stop_reasons = []
    if not hard_pass:
        stop_reasons.append("hard_gate_fail")
    for n, v in r2_ir.items():
        if v > 3.5:
            stop_reasons.append(f"r2_ir>{3.5}%:{n}={v:+.3f}%")
    for n, v in {**r3_t4_ir, **r3_t10_ir}.items():
        if v > 3.0:
            stop_reasons.append(f"r3_ir>{3.0}%:{n}={v:+.3f}%")
    if med_dyn_t4_ir > -1.0:
        stop_reasons.append(f"dyn_t4_med>{-1.0}%:{med_dyn_t4_ir:+.3f}%")

    if stop_reasons:
        verdict = "STOP"
    elif r1_pass and r2_pass and r3_pass and r4_pass and r5_pass:
        verdict = "SURVIVE"
    elif r2_pass and r3_pass and r4_pass:
        verdict = "CONDITIONAL"
    else:
        verdict = "CONDITIONAL"

    return {
        "arm": arm,
        "verdict": verdict,
        "stop_reasons": stop_reasons,
        "hard_gate_pass": hard_pass,
        "rule1": {
            "pass": r1_pass,
            "dyn_t4_med_ir_pct": round(med_dyn_t4_ir, 4),
            "dyn_t4_ir_pct": {k: round(v, 4) for k, v in dyn_t4_ir.items()},
            "dyn_t4_dl_pct": {k: round(v, 4) for k, v in dyn_t4_dl.items()},
            "dyn_t4_vs_w5_ir_pct": {k: round(v, 4) for k, v in dyn_t4_vs_w5.items()},
            "ir_win_frac": round(ir_win_frac, 4),
            "dl_win_frac": round(dl_win_frac, 4),
            "beats_w5_all": beats_w5_all,
            "dyn_t10_multi_med_ir_pct": round(med_dyn_t10_ir, 4),
            "dyn_t10_multi_ir_pct": {k: round(v, 4) for k, v in dyn_t10_ir.items()},
        },
        "rule2": {
            "pass": r2_pass,
            "bounds_ok": r2_bounds_ok,
            "ir_pct": {k: round(v, 4) for k, v in r2_ir.items()},
            "dl_pct": {k: round(v, 4) for k, v in r2_dl.items()},
            "late_check": late_check,
        },
        "rule3": {
            "pass": r3_pass,
            "t4_ir_pct": {k: round(v, 4) for k, v in r3_t4_ir.items()},
            "t4_dl_pct": {k: round(v, 4) for k, v in r3_t4_dl.items()},
            "t10_ir_pct": {k: round(v, 4) for k, v in r3_t10_ir.items()},
            "t10_dl_pct": {k: round(v, 4) for k, v in r3_t10_dl.items()},
            "stored_rf0": stored_rf0,
        },
        "rule4": {
            "pass": r4_pass,
            "fresh_ni_pct": {k: round(v, 5) for k, v in fresh_deltas.items()},
        },
        "rule5": {
            "pass": r5_pass,
            "dyn_t4_med_wall_pct": round(med_dyn_wall_t4, 2),
            "dyn_t4_wall_pct": {k: round(v, 2) for k, v in dyn_wall_t4.items()},
            "multiwave_t4_wall_pct": round(mw_wall_t4, 2),
        },
    }


def main():
    # Pre-check assertions
    diff_src = subprocess.run(
        ["git", "diff", f"{FREEZE_COMMIT}..HEAD", "--", "research/w6_candidate/src/"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    assert diff_src == "", f"src/ changed since freeze commit!\n{diff_src}"
    got_sha = sha256_file(BIN)
    assert got_sha == WANT_BIN_SHA, f"binary SHA mismatch: {got_sha} != {WANT_BIN_SHA}"
    print(f"FREEZE_CHECK PASS commit={FREEZE_COMMIT[:12]} bin_sha={got_sha}")

    audit = json.loads(AUDIT_JSON.read_text())
    clean_specs = [c for c in audit["corpora"] if c["status"] == "CLEAN"]
    excluded = [c["file"] for c in audit["corpora"] if c["status"] != "CLEAN"]
    print(f"CLEAN corpora: {len(clean_specs)} (excluded: {excluded})")

    CG_DIR.mkdir(parents=True, exist_ok=True)
    res = {
        "freeze_commit": FREEZE_COMMIT,
        "binary_sha256": got_sha,
        "clean_corpora": [c["file"] for c in clean_specs],
        "excluded_corpora": excluded,
        "classes": {c["file"]: c["class"] for c in clean_specs},
        "raw_sizes": {},
        "parity": {},
        "invariants": {},
        "fresh_ni": {},
        "e2e_stats": {},
        "w5_t4": {},
        "e2e_cg": {},
        "wall": {},
        "scores": {},
    }

    want_sha = {}
    for c in clean_specs:
        fn = c["file"]
        p = DV3_DIR / fn
        raw = subprocess.run(["gzip", "-dc", str(p)], capture_output=True, check=True).stdout
        res["raw_sizes"][fn] = len(raw)
        want_sha[fn] = hashlib.sha256(raw).hexdigest()

    # Quick stats check first (notify_all, direct_c0, chunks, late_ext)
    print("\n=== 1. Quick --stats & Invariant Check (t in {4,10,16}) ===")
    inv_checks = 0
    inv_fails = 0
    inv_log = []
    for t in (4, 10, 16):
        tkey = f"t{t}"
        res["e2e_stats"][tkey] = {}
        for c in clean_specs:
            fn = c["file"]
            if t == 16 and fn not in T16_SET:
                continue
            p = DV3_DIR / fn
            res["e2e_stats"][tkey][fn] = {}
            for arm in ARMS:
                sp = subprocess.run(
                    [str(BIN), "cg", "stream", arm, str(p), CB, str(t), "--matched-pool", "--stats"],
                    capture_output=True, text=True, check=True,
                )
                st = parse_kv(sp.stdout.strip())
                res["e2e_stats"][tkey][fn][arm] = st
                inv_checks += 1
                nm = st.get("members", 1)
                if st.get("notify_all", -1) != nm or st.get("direct_c0", -1) != nm:
                    inv_fails += 1
                    inv_log.append(f"INV_FAIL {tkey} {fn} {arm}: members={nm} na={st.get('notify_all')} c0={st.get('direct_c0')}")
                    print(inv_log[-1])
            s0 = res["e2e_stats"][tkey][fn]["w6_stream_ht"]
            se = res["e2e_stats"][tkey][fn]["w6_stream_ht_probe384k_ehalf_late"]
            if t == 4:
                print(
                    f"  [t4] {fn:26s} mem={s0.get('members')} chunks_kept={s0.get('chunks_kept'):2d} "
                    f"w6_ext={s0.get('extinct'):2d} | ehalfL: rf={se.get('rf_chunks'):2d} "
                    f"rw={se.get('rf_waits'):2d} le={se.get('late_ext'):2d} bt={se.get('bt_calls'):2d} cv={se.get('cv_waits'):2d}"
                )
    res["invariants"] = {"checks": inv_checks, "failures": inv_fails, "log": inv_log}
    print(f"INVARIANTS checks={inv_checks} failures={inv_fails}")

    # 2. Hard Exactness Gate: all CLEAN x t in {1,2,4,10,16} x {stream,fresh} x 6 W6 arms
    print("\n=== 2. Hard Exactness Parity Gate ===")
    p_jobs = [
        (c["file"], DV3_DIR / c["file"], bnd, arm, t)
        for c in clean_specs
        for bnd in ("stream", "fresh")
        for arm in ARMS
        for t in (1, 2, 4, 10, 16)
    ]

    def do_p(job):
        fn, p, bnd, arm, t = job
        out = subprocess.run(
            [str(BIN), "sha", bnd, arm, str(p), CB, str(t)],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        _, got_s, got_n = out.split()
        return (got_s == want_sha[fn] and int(got_n) == res["raw_sizes"][fn]), job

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

    # 3. fresh NI check (LL20M, t=4)
    print("\n=== 3. fresh Non-Interference Check (LL20M, t=4) ===")
    for c in clean_specs:
        fn = c["file"]
        if fn not in FRESH_NI_SET:
            continue
        p = DV3_DIR / fn
        rb = res["raw_sizes"][fn]
        nc = run_cg([str(BIN), "cg", "none", "w6_stream_ht", str(p), CB, "4"], LL_CONFIGS["LL20M"], CG_DIR / f"fresh_{fn}_none.cg")
        res["fresh_ni"][fn] = {}
        for arm in ARMS:
            cg = run_cg([str(BIN), "cg", "fresh", arm, str(p), CB, "4"], LL_CONFIGS["LL20M"], CG_DIR / f"fresh_{fn}_{arm}.cg")
            net = diff_cg(cg, nc)
            res["fresh_ni"][fn][arm] = {"Ir": net["Ir"], "Ir_per_B": net["Ir"] / rb}
        base = res["fresh_ni"][fn]["w6_stream_ht"]["Ir"]
        parts = [f"{SHORT[a]}={(res['fresh_ni'][fn][a]['Ir']/base-1)*100:+.4f}%" for a in ARMS[1:]]
        print(f"  {fn:26s}: " + "  ".join(parts))

    # 4. --matched-pool Dual-LL CG (t=4, t=10, t=16) + w5_highthread on dynamic t=4
    print("\n=== 4. End-to-End --matched-pool Dual-LL Cachegrind ===")
    t10_corpora = [
        c["file"] for c in clean_specs
        if c["file"] in T10_FORCE_SET or res["e2e_stats"]["t4"][c["file"]]["w6_stream_ht"].get("chunks_kept", 0) >= 4
    ]
    t16_corpora = [c["file"] for c in clean_specs if c["file"] in T16_SET]
    t4_corpora = [c["file"] for c in clean_specs]
    dyn_corpora = [c["file"] for c in clean_specs if c["class"] in {"dynamic", "dynamic-multiwave"}]

    e2e_sets = [("t4", 4, t4_corpora), ("t10", 10, t10_corpora), ("t16", 16, t16_corpora)]
    e2e_tasks = []
    for tkey, t, clist in e2e_sets:
        res["e2e_cg"][tkey] = {}
        for fn in clist:
            p = DV3_DIR / fn
            res["e2e_cg"][tkey][fn] = {"LL20M": {}, "LL256K": {}}
            for ll_name, ll_spec in LL_CONFIGS.items():
                e2e_tasks.append((tkey, fn, p, t, ll_name, ll_spec, "none-matched", "w6_stream_ht"))
                for arm in ARMS:
                    e2e_tasks.append((tkey, fn, p, t, ll_name, ll_spec, "stream", arm))

    # w5_highthread tasks on dynamic t=4 (vs plain none)
    w5_tasks = []
    for fn in dyn_corpora:
        p = DV3_DIR / fn
        w5_tasks.append(("w5", fn, p, 4, "LL20M", LL_CONFIGS["LL20M"], "none", "w5_highthread"))
        w5_tasks.append(("w5", fn, p, 4, "LL20M", LL_CONFIGS["LL20M"], "stream", "w5_highthread"))

    all_cg_tasks = e2e_tasks + w5_tasks
    cg_raw = {}

    def do_cg(task):
        tkey, fn, p, t, ll_name, ll_spec, mode, arm = task
        f = CG_DIR / f"{tkey}_{fn}_{ll_name}_{mode}_{arm}.cg"
        cmd = [str(BIN), "cg", mode, arm, str(p), CB, str(t)]
        if tkey != "w5" and mode == "stream":
            cmd.append("--matched-pool")
        c = run_cg(cmd, ll_spec, f)
        return task, c

    t0 = time.time()
    done = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        for task, c in ex.map(do_cg, all_cg_tasks):
            tkey, fn, p, t, ll_name, ll_spec, mode, arm = task
            cg_raw[(tkey, fn, ll_name, mode, arm)] = c
            done += 1
            if done % 60 == 0 or done == len(all_cg_tasks):
                print(f"  E2E CG: {done}/{len(all_cg_tasks)} ({time.time() - t0:.1f}s)")

    for fn in dyn_corpora:
        rb = res["raw_sizes"][fn]
        net = diff_cg(cg_raw[("w5", fn, "LL20M", "stream", "w5_highthread")], cg_raw[("w5", fn, "LL20M", "none", "w5_highthread")])
        res["w5_t4"][fn] = {"abs": net, "norm_Ir": net["Ir"] / rb}

    for tkey, t, clist in e2e_sets:
        print(f"\n--- E2E {tkey} (vs w6_stream_ht) ---")
        for fn in clist:
            rb = res["raw_sizes"][fn]
            for ll_name in LL_CONFIGS:
                nc = cg_raw[(tkey, fn, ll_name, "none-matched", "w6_stream_ht")]
                for arm in ARMS:
                    net = diff_cg(cg_raw[(tkey, fn, ll_name, "stream", arm)], nc)
                    res["e2e_cg"][tkey][fn][ll_name][arm] = {
                        "abs": net,
                        "norm_Ir": net["Ir"] / rb,
                        "norm_DLmw": net["DLmw"] / rb,
                    }
            b20 = res["e2e_cg"][tkey][fn]["LL20M"]["w6_stream_ht"]["abs"]["Ir"]
            b256 = res["e2e_cg"][tkey][fn]["LL256K"]["w6_stream_ht"]["abs"]["DLmw"]
            row = []
            for a in ARMS[1:]:
                ir = (res["e2e_cg"][tkey][fn]["LL20M"][a]["abs"]["Ir"] / b20 - 1) * 100
                dl = (res["e2e_cg"][tkey][fn]["LL256K"][a]["abs"]["DLmw"] / b256 - 1) * 100
                st = res["e2e_stats"][tkey][fn][a]
                row.append(
                    f"{SHORT[a]}={ir:+.2f}%/{dl:+.1f}%(rf={st.get('rf_chunks',0)},rw={st.get('rf_waits',0)},le={st.get('late_ext',0)},bt={st.get('bt_calls',0)})"
                )
            print(f"  {fn:26s}: " + "  ".join(row[:3]))
            print(f"  {'':26s}  " + "  ".join(row[3:]))

    # 5. Idle-VM Wall-Time A/B (1w + 9r, serial, --matched-pool)
    print("\n=== 5. Idle-VM --matched-pool Wall-Time A/B (1w + 9r, serial) ===")
    wall_t4 = sorted(set(dyn_corpora) | {
        "dv3-barely-comp-12.gz",
        "dv3-late-extinct-12.gz",
        "dv3-mixed-sd-10.gz",
        "dv3-gradle-bin-14.tar.gz",
        "dv3-stored-8.gz",
    })
    wall_t10 = sorted(WALL_T10_SET)
    for t, wlist in ((4, wall_t4), (10, wall_t10)):
        tkey = f"t{t}"
        res["wall"][tkey] = {}
        for fn in wlist:
            if fn not in res["raw_sizes"]:
                continue
            p = DV3_DIR / fn
            l1 = wait_idle(0.6, max_wait_s=90)
            all_arms = ["none-matched"] + ARMS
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
            for a in ARMS:
                tot = statistics.median(samples[a])
                entry["arms"][a] = {
                    "total_ms": round(tot, 3),
                    "net_ms": round(tot - none_med, 3),
                    "p25_ms": round(sorted(samples[a])[2] - none_med, 3),
                    "p75_ms": round(sorted(samples[a])[6] - none_med, 3),
                }
            res["wall"][tkey][fn] = entry
            w6n = entry["arms"]["w6_stream_ht"]["net_ms"]
            parts = [f"{SHORT[a]}={(entry['arms'][a]['net_ms']/w6n-1)*100:+.1f}%" for a in ARMS[1:]]
            print(f"  [{tkey}] {fn:26s} l1={l1:.2f} none={none_med:.2f} w6={w6n:.2f} | " + " ".join(parts))

    # 6. Verbatim Rule Scoring
    print("\n=== 6. Verbatim FROZEN_FORECAST_V3.md Verdicts ===")
    for arm in ARMS[1:]:
        sc = score_arm(arm, res, clean_specs)
        res["scores"][arm] = sc
        print(
            f"  {arm:36s} => {sc['verdict']:11s} "
            f"[HG={sc['hard_gate_pass']} R1={sc['rule1']['pass']}(t4={sc['rule1']['dyn_t4_med_ir_pct']:+.2f}%,t10={sc['rule1']['dyn_t10_multi_med_ir_pct']:+.2f}%) "
            f"R2={sc['rule2']['pass']} R3={sc['rule3']['pass']} R4={sc['rule4']['pass']} "
            f"R5={sc['rule5']['pass']}(med={sc['rule5']['dyn_t4_med_wall_pct']:+.1f}%,mw={sc['rule5']['multiwave_t4_wall_pct']:+.1f}%)] "
            + (f"stop={sc['stop_reasons']}" if sc["stop_reasons"] else "")
        )

    OUT_JSON.write_text(json.dumps(res, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()

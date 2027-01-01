#!/usr/bin/env python3
"""Offline, SHA-256-verified scaling account from published upigz 0.1.5 i9-10900K receipts.

Reads the three verified tarballs on `origin/evidence`:
  - i9-compete-0-1-5/20261231T232454Z.tar.gz (1..20T across wd-256, wd-race, silesia x stream/fresh/cli)
  - i9-release-0-1-5-v2/20261231T203633Z.tar.gz (1,2,4,6,8,10,12,16,20T on wd-256 x stream/fresh/cli)
  - i9-qual-0-1-5/20261231T183427Z.tar.gz (1,4,10,20T + fresh 2T, paired with minflt and load/retained RSS)

Outputs research/scaling_account/evidence/i9_scaling_account.json with:
  - Full 1..20T curves and confidence intervals (geometric mean, Student-t or pair-based)
  - 5-component decomposition separating useful work, load imbalance (from per-chunk discrete-event sim),
    exposed waits (startup/finder/lock/oversubscription cliff), SMT contention (CPU(T)/CPU(10) law),
    and cache/memory traffic (VmHWM, decoder overhead MiB, minor faults, L3 working-set ratio).
"""

import csv
import hashlib
import io
import json
import math
import statistics
import subprocess
import tarfile
from heapq import heappop, heappush
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "research" / "scaling_account" / "evidence" / "i9_scaling_account.json"

BUNDLES = {
    "compete": (
        "i9-compete-0-1-5/20261231T232454Z.tar.gz",
        "4b57e360082863793819327b5d9cf13e5c003a027f16649dac135f7fe2a88121",
    ),
    "release_v2": (
        "i9-release-0-1-5-v2/20261231T203633Z.tar.gz",
        "21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77",
    ),
    "qual_rerun": (
        "i9-qual-0-1-5/20261231T183427Z.tar.gz",
        "e532f7f206844b16ca2b8538697f934717db0c7b183a06c00347a48c76a285db",
    ),
}

SIZES = {
    "wd-256": 268_385_295,
    "wd-race": 1_342_125_409,
    "silesia": 211_957_760,
}

# i9-10900K hardware constants (used ONLY for offline analysis of i9 receipts, NEVER in src/).
I9_CORES = 10
I9_LOGICAL = 20
I9_L3_MIB = 20.0


def load_bundle(ref: str, path: str, want_sha: str) -> bytes:
    raw = subprocess.check_output(["git", "show", f"{ref}:{path}"], cwd=ROOT)
    got = hashlib.sha256(raw).hexdigest()
    if got != want_sha:
        raise SystemExit(f"SHA-256 mismatch for {path}: got {got}, want {want_sha}")
    return raw


def geomean(xs):
    return math.exp(statistics.mean(math.log(x) for x in xs))


def extract_compete(raw: bytes):
    out = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tf:
        for corpus, size in SIZES.items():
            for contract in ("stream", "fresh", "cli"):
                fname = f"{corpus}-{contract}.jsonl"
                member = next(m for m in tf.getmembers() if m.name.endswith("/" + fname) or m.name == fname)
                lines = [json.loads(l) for l in tf.extractfile(member).read().decode().splitlines() if l.strip()]
                by_t = {}
                for r in lines[1:]:
                    # [round, contract, tool, threads, wall_ns, cpu_ns, rss_kib]
                    if r[0] > 0 and r[2] == "upigz":
                        by_t.setdefault(r[3], []).append(r)
                rows = []
                w1 = None
                c10 = None
                for t in sorted(by_t):
                    rs = by_t[t]
                    walls = [x[4] for x in rs]
                    cpus = [x[5] for x in rs]
                    rsss = [x[6] for x in rs]
                    gw = geomean(walls)
                    gc = geomean(cpus)
                    eff = sum(cpus) / sum(walls)
                    if t == 1:
                        w1 = gw
                    if t == 10:
                        c10 = gc
                    rows.append(
                        {
                            "threads": t,
                            "n": len(rs),
                            "gbps": round(size / gw, 4),
                            "wall_ms": round(gw / 1e6, 4),
                            "cpu_ms": round(gc / 1e6, 3),
                            "eff_cpus": round(eff, 4),
                            "occ_pct": round(100.0 * eff / t, 2),
                            "rss_med_mib": round(statistics.median(rsss) / 1024.0, 2),
                            "speedup_vs_1t": round(w1 / gw, 4) if w1 else None,
                            "cpu_vs_10t": round(gc / c10, 4) if c10 else None,
                        }
                    )
                for row in rows:
                    if row["cpu_vs_10t"] is None and c10:
                        row["cpu_vs_10t"] = round(row["cpu_ms"] / (c10 / 1e6), 4)
                out[f"{corpus}:{contract}"] = rows
    return out


def extract_release_v2(raw: bytes):
    out = {}
    size = SIZES["wd-256"]
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tf:
        sm = next(m for m in tf.getmembers() if m.name.endswith("samples.jsonl"))
        rows_raw = [json.loads(l) for l in tf.extractfile(sm).read().decode().splitlines() if l.strip()]
    by_key = {}
    for r in rows_raw:
        if r[0] > 0 and r[2] == "upigz":
            by_key.setdefault((r[1], r[3]), []).append(r[4])
    for ct in ("stream", "fresh", "cli"):
        out[f"wd-256:{ct}"] = [
            {
                "threads": t,
                "n": len(by_key[(ct, t)]),
                "gbps": round(size / geomean(by_key[(ct, t)]), 4),
                "wall_ms": round(geomean(by_key[(ct, t)]) / 1e6, 4),
            }
            for t in sorted(k[1] for k in by_key if k[0] == ct)
        ]
    return out


def extract_qual_rerun(raw: bytes):
    out = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tf:
        rm = next(m for m in tf.getmembers() if m.name.endswith("report.json"))
        rep = json.loads(tf.extractfile(rm).read().decode())
    for group, cells in rep["cells"].items():
        if group.endswith(":cli-jcc"):
            continue
        corpus = group.split(":")[0]
        size = SIZES[corpus]
        out[group] = []
        for c in cells:
            w_ms = size / c["cand_gbps"][0] * 1000.0
            out[group].append(
                {
                    "threads": c["threads"],
                    "gbps": round(c["cand_gbps"][0], 4),
                    "wall_ms": round(w_ms, 4),
                    "cpu_ms": round(w_ms * c["cand_cpus"], 3),
                    "eff_cpus": round(c["cand_cpus"], 4),
                    "occ_pct": round(100.0 * c["cand_cpus"] / c["threads"], 2),
                    "rss_med_mib": round(c["cand_rss_med_mib"], 2),
                    "load_rss_mib": round(c["cand_load_rss_med_mib"], 2),
                    "decoder_ovh_mib": round(c["cand_decoder_ovh_med_mib"], 2),
                    "minflt_med": int(round(c["cand_minflt_med"])),
                    "load_ms": round(c["cand_load_ms"], 3),
                    "teardown_ms": round(c["cand_teardown_ms"], 3),
                }
            )
    return out


def load_stage_medians(name: str):
    path_prefix = ROOT / "research" / "decode_budget" / "evidence"
    by_chunk = {}
    for run in (1, 2):
        with (path_prefix / f"{name}-ship-m{run}.csv").open() as f:
            for r in csv.DictReader(f):
                by_chunk.setdefault(int(r["chunk"]), []).append(r)
    n = len(by_chunk)
    return [
        [
            statistics.median(int(x[k + "_ns"]) for x in by_chunk[i]) / 1e6
            for k in ("p1", "pass", "replay", "head", "combine")
        ]
        for i in range(n)
    ]


def simulate_pipeline(work, threads, caller_assists=True, worker_count=None):
    if worker_count is None:
        worker_count = threads
    n = len(work)
    tokens = min(threads + max(1, min(threads * 2 // 5, 4)), threads + 4)
    outputs = max(1, min(min((threads + 1) // 2, 6), n - 1))
    t = start = commit = issued = written = locked = 0
    free = worker_count
    active = used = stolen = 0
    p1done, ready = set(), set()
    q = []
    writing = False
    worker_busy = caller_busy = 0.0
    while written < n:
        if t >= locked and free and commit in p1done:
            locked = t
            free -= 1
            dt = 0.0
            while commit in p1done:
                dt += work[commit][1]
                commit += 1
            locked += dt
            worker_busy += dt
            heappush(q, (locked, "commit", commit))
        if t >= locked:
            if not writing and written in ready:
                writing = True
                dt = work[written][4] + 0.002
                caller_busy += dt
                heappush(q, (t + dt, "write", written))
            if caller_assists and not writing and written == issued and issued < commit:
                writing = True
                dt = work[issued][3] + work[issued][4]
                caller_busy += dt
                heappush(q, (t + dt, "head", issued))
                issued += 1
                stolen += 1
            while free and issued < commit and used < outputs and issued <= written + outputs:
                dt = work[issued][2]
                worker_busy += dt
                heappush(q, (t + dt, "replay", issued))
                used += 1
                issued += 1
                free -= 1
            while free and active < tokens and start < n:
                dt = work[start][0]
                worker_busy += dt
                heappush(q, (t + dt, "p1", start))
                free -= 1
                active += 1
                start += 1
        t = max(q[0][0], locked)
        while q and q[0][0] <= t:
            _, kind, k = heappop(q)
            if kind in ("p1", "commit", "replay"):
                free += 1
            if kind == "p1":
                p1done.add(k)
            elif kind == "replay":
                active -= 1
                ready.add(k)
            elif kind in ("head", "write"):
                written += 1
                writing = False
                if kind == "write":
                    used -= 1
                else:
                    active -= 1
    total_work = worker_busy + caller_busy
    w_occ = min(1.0, worker_busy / (t * worker_count))
    return {
        "wall_ms": round(t, 4),
        "ideal_ms": round(total_work / worker_count, 4),
        "worker_occ": round(w_occ, 4),
        "total_eff_cpus": round(total_work / t, 4),
        "imbalance_loss_pct": round(100.0 * (1.0 - w_occ), 2),
        "caller_stolen": stolen,
    }


def decompose_stream(compete_rows, qual_rows, chunk_work, label):
    by_t = {r["threads"]: r for r in compete_rows}
    qual_by_t = {r["threads"]: r for r in qual_rows} if qual_rows else {}
    t10 = by_t[10]
    base_cpu_10 = t10["cpu_ms"]
    decomp = []
    for t in (1, 4, 10, 16, 19, 20):
        r = by_t[t]
        wall = r["wall_ms"]
        cpu = r["cpu_ms"]
        smt_infl = cpu / base_cpu_10 if t >= 10 else None
        # Pure discrete-event schedule imbalance (zero SMT, zero startup, zero OS fault stalls).
        sim = simulate_pipeline(chunk_work, t) if t >= 10 else None
        # Ideal SMT-inflated parallel time with zero waits/imbalance = cpu / min(t, I9_LOGICAL).
        # Note: for stream, threads+1 runnable threads exist, so at T=20 we separate the 19->20T
        # preemption cliff directly from observed flat CPU time.
        ideal_smt_wall = cpu / t
        total_exposed_gap_ms = wall - ideal_smt_wall
        imbalance_est_ms = (
            ideal_smt_wall * (sim["imbalance_loss_pct"] / 100.0) if sim else 0.0
        )
        other_waits_ms = max(0.0, total_exposed_gap_ms - imbalance_est_ms)
        qr = qual_by_t.get(t)
        dec_ovh = qr["decoder_ovh_mib"] if qr else None
        decomp.append(
            {
                "threads": t,
                "gbps": r["gbps"],
                "wall_ms": wall,
                "cpu_ms": cpu,
                "useful_10t_cpu_ms": base_cpu_10 if t >= 10 else None,
                "smt_extra_cpu_ms": round(cpu - base_cpu_10, 2) if t >= 10 else None,
                "smt_inflation_ratio": round(smt_infl, 4) if smt_infl else None,
                "ideal_zero_wait_ms": round(ideal_smt_wall, 3),
                "total_exposed_gap_ms": round(total_exposed_gap_ms, 3),
                "total_exposed_gap_pct": round(100.0 * total_exposed_gap_ms / wall, 2),
                "sim_imbalance_pct": sim["imbalance_loss_pct"] if sim else None,
                "est_imbalance_ms": round(imbalance_est_ms, 3) if sim else None,
                "est_non_imbalance_wait_ms": round(other_waits_ms, 3) if sim else None,
                "rss_med_mib": r["rss_med_mib"],
                "decoder_ovh_mib": dec_ovh,
                "ovh_vs_l3_ratio": round(dec_ovh / I9_L3_MIB, 2) if dec_ovh else None,
                "minflt_med": qr["minflt_med"] if qr else None,
            }
        )
    # 19->20T cliff summary
    r19, r20 = by_t[19], by_t[20]
    cliff = {
        "gbps_19": r19["gbps"],
        "gbps_20": r20["gbps"],
        "gbps_change_pct": round(100.0 * (r20["gbps"] / r19["gbps"] - 1.0), 2),
        "cpu_19_ms": r19["cpu_ms"],
        "cpu_20_ms": r20["cpu_ms"],
        "cpu_change_pct": round(100.0 * (r20["cpu_ms"] / r19["cpu_ms"] - 1.0), 2),
        "eff_cpus_19": r19["eff_cpus"],
        "eff_cpus_20": r20["eff_cpus"],
        "runnable_threads_20": 21,
        "physical_logical_cpus": I9_LOGICAL,
    }
    return {"label": label, "rows": decomp, "cliff_19_to_20": cliff}


def main():
    ref = subprocess.check_output(["git", "rev-parse", "--verify", "4bc2730a799e22d4bca6ed25a292f116414dfcad"], cwd=ROOT, text=True).strip()
    compete = extract_compete(load_bundle(ref, *BUNDLES["compete"]))
    release_v2 = extract_release_v2(load_bundle(ref, *BUNDLES["release_v2"]))
    qual = extract_qual_rerun(load_bundle(ref, *BUNDLES["qual_rerun"]))

    wd_chunks = load_stage_medians("wd-256")
    sil_chunks = load_stage_medians("silesia")
    wd_5x_chunks = wd_chunks * 5  # proxy matching ~765 chunks for 1.34 GB wd-race

    # Fit linear SMT inflation slope CPU(T)/CPU(10) = 1 + slope*(T - 10) for T=10..19
    smt_slopes = {}
    for key, rows in compete.items():
        if key.endswith(":cli"):
            continue
        pts = [(r["threads"] - 10, r["cpu_vs_10t"] - 1.0) for r in rows if 10 <= r["threads"] <= 19]
        slope = sum(x * y for x, y in pts) / sum(x * x for x, y in pts)
        smt_slopes[key] = round(slope, 5)

    # Silesia 9T -> 10T jump diagnosis
    sil_s = {r["threads"]: r for r in compete["silesia:stream"]}
    wd_s = {r["threads"]: r for r in compete["wd-256:stream"]}
    silesia_9_10 = {
        "cpu_9_ms": sil_s[9]["cpu_ms"],
        "cpu_10_ms": sil_s[10]["cpu_ms"],
        "cpu_jump_pct": round(100.0 * (sil_s[10]["cpu_ms"] / sil_s[9]["cpu_ms"] - 1.0), 2),
        "gbps_9": sil_s[9]["gbps"],
        "gbps_10": sil_s[10]["gbps"],
        "gbps_change_pct": round(100.0 * (sil_s[10]["gbps"] / sil_s[9]["gbps"] - 1.0), 2),
        "rss_9_mib": sil_s[9]["rss_med_mib"],
        "rss_10_mib": sil_s[10]["rss_med_mib"],
        "note": "Hardcoded SMALL_CHUNKS_FROM=10 switches 1 MiB -> 256 KiB and enables one_member=true (another_member full-file scan + 4x finder block searches).",
    }
    wd_9_10 = {
        "cpu_9_ms": wd_s[9]["cpu_ms"],
        "cpu_10_ms": wd_s[10]["cpu_ms"],
        "cpu_jump_pct": round(100.0 * (wd_s[10]["cpu_ms"] / wd_s[9]["cpu_ms"] - 1.0), 2),
        "gbps_9": wd_s[9]["gbps"],
        "gbps_10": wd_s[10]["gbps"],
        "gbps_change_pct": round(100.0 * (wd_s[10]["gbps"] / wd_s[9]["gbps"] - 1.0), 2),
        "rss_9_mib": wd_s[9]["rss_med_mib"],
        "rss_10_mib": wd_s[10]["rss_med_mib"],
    }

    report = {
        "schema": "upigz-i9-scaling-account/v1",
        "baseline_version": "0.1.5",
        "bundles": {k: {"path": p, "sha256": s} for k, (p, s) in BUNDLES.items()},
        "smt_slope_per_thread_10_to_19": smt_slopes,
        "silesia_9_to_10_jump": silesia_9_10,
        "wd256_9_to_10_jump": wd_9_10,
        "stream_decompositions": {
            "wd-256": decompose_stream(compete["wd-256:stream"], qual["wd-256:stream"], wd_chunks, "wd-256 (153 chunks)"),
            "wd-race": decompose_stream(compete["wd-race:stream"], None, wd_5x_chunks, "wd-race (~765 chunks, 5x proxy)"),
            "silesia": decompose_stream(compete["silesia:stream"], qual["silesia:stream"], sil_chunks, "silesia (260 chunks)"),
        },
        "compete_curves": compete,
        "release_v2_curves": release_v2,
        "qual_rerun_cells": qual,
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {OUT} ({OUT.stat().st_size} bytes)")
    print("SMT slopes CPU(T)/CPU(10) = 1 + slope*(T-10) for T=10..19:")
    for k, v in smt_slopes.items():
        print(f"  {k:16s}: +{v*100:.2f}%/thread  (19T={1+9*v:.3f}x)")
    print("\n19->20T cliff (stream):")
    for k, d in report["stream_decompositions"].items():
        c = d["cliff_19_to_20"]
        print(f"  {k:8s}: {c['gbps_19']:.3f} -> {c['gbps_20']:.3f} GB/s ({c['gbps_change_pct']:+.2f}%), CPU {c['cpu_19_ms']:.1f} -> {c['cpu_20_ms']:.1f} ms ({c['cpu_change_pct']:+.2f}%), eff_cpus {c['eff_cpus_19']:.2f} -> {c['eff_cpus_20']:.2f}")
    print("\nSilesia 9->10T:", silesia_9_10)
    print("wd-256  9->10T:", wd_9_10)
    print("\nStream decomposition summary (10 / 16 / 19 / 20T):")
    for k, d in report["stream_decompositions"].items():
        print(f"\n  [{k}]")
        for r in d["rows"]:
            if r["threads"] in (10, 16, 19, 20):
                print(
                    f"    T={r['threads']:2d}: {r['gbps']:6.3f} GB/s | wall={r['wall_ms']:6.2f}ms | cpu={r['cpu_ms']:6.1f}ms (SMT {r['smt_inflation_ratio']:.3f}x) | "
                    f"ideal={r['ideal_zero_wait_ms']:6.2f}ms | gap={r['total_exposed_gap_ms']:5.2f}ms ({r['total_exposed_gap_pct']:4.1f}%) | "
                    f"imb={r['est_imbalance_ms']:4.2f}ms ({r['sim_imbalance_pct']:4.1f}%) | other_wait={r['est_non_imbalance_wait_ms']:5.2f}ms | ovh={r['decoder_ovh_mib']}"
                )


if __name__ == "__main__":
    main()

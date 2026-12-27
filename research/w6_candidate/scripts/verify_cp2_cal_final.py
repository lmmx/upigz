#!/usr/bin/env python3
"""W6-CP2 Final calibration-only verification of Peer W6-1 adjusted w6_candidate.

STRICT DOUBLE ZERO-LEAKAGE GUARD:
  - Blocks ALL 25 validation/heldout names and SHA-256 digests from
    corpus_split.json (v1) and corpus_split_v2.json (v2).
  - Runs ONLY the 5 calibration corpora + 3 freshly generated synthetic streams.
"""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
import os
import random
import subprocess
import tempfile
import threading
import time
import zlib
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
PI = REPO / "research" / "perf_interface"
EV = ROOT / "evidence"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")
BIN = ROOT / "target" / "release" / "upigz_w6_candidate"

ALLOWED_CAL_NAMES = {"cg_wd-16", "cg_source-8", "cg_binary-8", "source-small", "cal_wd-2"}
CAL_FILES = [
    ("cg_wd-16", CORP / "cg_wd-16.json.gz", 1024 * 1024),
    ("cg_source-8", CORP / "cg_source-8.tar.gz", 1024 * 1024),
    ("cg_binary-8", CORP / "cg_binary-8.tar.gz", 1024 * 1024),
    ("source-small", CORP / "source-small.tar.gz", 64 * 1024),
    ("cal_wd-2", CORP / "cal_wd-2.json.gz", 256 * 1024),
]

STREAM_ARMS = ["w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_stream_ht", "w6_candidate"]
FRESH_ARMS = ["w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_fresh_w3_swar", "w6_candidate"]


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_leakage_guard() -> tuple[set[str], set[str]]:
    blocked_names: set[str] = set()
    blocked_hashes: set[str] = set()
    for sf in ("corpus_split.json", "corpus_split_v2.json"):
        data = json.loads((PI / sf).read_text())
        for k, e in data["corpora"].items():
            sp = str(e.get("split", "")).lower()
            if "val" in sp or "held" in sp:
                blocked_names.add(k)
                for hk in ("gz_sha256", "sha256"):
                    if e.get(hk):
                        blocked_hashes.add(e[hk])
    return blocked_names, blocked_hashes


def verify_cal_only(name: str, path: Path, bn: set[str], bh: set[str]) -> str:
    assert name in ALLOWED_CAL_NAMES and name not in bn
    h = sha256_file(path)
    assert h not in bh
    return h


def make_synthetic_corpora(tmpdir: Path) -> list[tuple[str, Path, int]]:
    out = []
    rng = random.Random(20261227)
    st_raw = rng.randbytes(3 * 1024 * 1024)
    st_p = tmpdir / "synth_stored_3m.gz"
    with st_p.open("wb") as f:
        c = zlib.compressobj(level=0, wbits=16 + 15)
        f.write(c.compress(st_raw) + c.flush())
    out.append(("synth_stored_3m", st_p, 1024 * 1024))

    mm_p = tmpdir / "synth_multimember_2m.gz"
    with mm_p.open("wb") as f:
        for i in range(16):
            if i % 3 == 0:
                chunk, lvl = rng.randbytes(128 * 1024), 0
            elif i % 3 == 1:
                pat = f'{{"idx":{i},"msg":"calibration_multimember_payload_0123456789abcdef"}}\n'.encode()
                chunk, lvl = (pat * (128 * 1024 // len(pat) + 1))[: 128 * 1024], 6
            else:
                pat = b"const_block_line_abcdefghijklmnopqrstuvwxyz_0123456789\n"
                chunk, lvl = (pat * (128 * 1024 // len(pat) + 1))[: 128 * 1024], 1
            c = zlib.compressobj(level=lvl, wbits=16 + 15)
            f.write(c.compress(chunk) + c.flush())
    out.append(("synth_multimember_2m", mm_p, 1024 * 1024))

    dyn_p = tmpdir / "synth_dyn_16m.gz"
    words = [f"field_{k}:val_{k*17%97:02d}" for k in range(256)]
    buf = bytearray()
    with dyn_p.open("wb") as f:
        c = zlib.compressobj(level=6, wbits=16 + 15)
        for i in range(1_300_000):
            w = words[rng.randrange(256)]
            if i % 5 == 0:
                buf.extend(f'{{"id":{i},"k":"{w}","x":{rng.getrandbits(24):06x}}}\n'.encode())
            else:
                buf.extend(f"{w}={rng.getrandbits(16):04x};".encode())
            if len(buf) >= 2 * 1024 * 1024:
                f.write(c.compress(bytes(buf)))
                buf.clear()
        if buf:
            f.write(c.compress(bytes(buf)))
        f.write(c.flush())
    out.append(("synth_dyn_16m", dyn_p, 1024 * 1024))
    return out


def parse_stats(stdout: str) -> dict:
    for line in stdout.splitlines():
        if line.startswith("STATS "):
            d = {}
            for tok in line.split()[1:]:
                if "=" in tok:
                    k, v = tok.split("=", 1)
                    try:
                        d[k] = int(v)
                    except ValueError:
                        try:
                            d[k] = float(v)
                        except ValueError:
                            d[k] = v
            return d
    return {}


def parse_cg_summary(line: str) -> dict:
    nums = [int(x.replace(",", "")) for x in line.split()[1:]]
    keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
    return {keys[i]: nums[i] for i in range(min(len(keys), len(nums)))}


def run_cg(args: list[str], ll_spec: str) -> tuple[dict, dict]:
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        cmd = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", f"--LL={ll_spec}",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
            str(BIN),
        ] + args
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True, timeout=60)
        cg = {}
        with cg_out.open() as f:
            for line in f:
                if line.startswith("summary:"):
                    cg = parse_cg_summary(line)
                    break
        return cg, parse_stats(p.stdout)


def run_cg_pair(job: tuple[str, Path, int, str, str, int]) -> dict:
    cname, cpath, cb, mode, arm, t = job
    args = ["cg", mode, arm, str(cpath), str(cb), str(t), "--stats"]
    c256, st = run_cg(args, "262144,8,64")
    c20m, _ = run_cg(args, "20971520,20,64")
    return {
        "corpus": cname, "mode": mode, "arm": arm, "t": t, "cb": cb,
        "gz_bytes": cpath.stat().st_size,
        "cg_ll256k": c256, "cg_ll20m": c20m, "stats": st,
    }


def run_wait4(args: list[str]) -> dict:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen([str(BIN)] + args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    timed_out = threading.Event()
    timer = threading.Timer(30.0, lambda: (timed_out.set(), p.kill()))
    timer.start()
    try:
        _, status, rusage = os.wait4(p.pid, 0)
    finally:
        timer.cancel()
    t1 = time.perf_counter_ns()
    if timed_out.is_set():
        raise RuntimeError(f"TIMEOUT: {args}")
    out, err = p.communicate()
    if status != 0:
        raise RuntimeError(f"FAIL ({status}): {args}\n{err}")
    return {
        "wall_ms": (t1 - t0) / 1e6,
        "user_ms": rusage.ru_utime * 1000.0,
        "sys_ms": rusage.ru_stime * 1000.0,
        "nvcsw": rusage.ru_nvcsw,
        "nivcsw": rusage.ru_nivcsw,
        "stats": parse_stats(out),
    }


def median_wait4(args: list[str], runs: int = 5) -> dict:
    samples = [run_wait4(args) for _ in range(runs)]
    mw = median(s["wall_ms"] for s in samples)
    pick = min(samples, key=lambda s: abs(s["wall_ms"] - mw))
    return {
        "wall_ms_med": mw,
        "ctxsw_med": median(s["nvcsw"] + s["nivcsw"] for s in samples),
        "nvcsw_med": median(s["nvcsw"] for s in samples),
        "nivcsw_med": median(s["nivcsw"] for s in samples),
        "stats": pick["stats"],
    }


def pct(new: float, old: float) -> str:
    return "n/a" if old == 0 else f"{(new - old) / old * 100.0:+.2f}%"


def main() -> None:
    t0 = time.perf_counter()
    bn, bh = build_leakage_guard()
    cal_hashes = {n: verify_cal_only(n, p, bn, bh) for n, p, _ in CAL_FILES}
    with tempfile.TemporaryDirectory(prefix="w6_cp2_final_") as td:
        synths = make_synthetic_corpora(Path(td))
        all_inputs = list(CAL_FILES) + synths
        compact_t4 = [CAL_FILES[0], CAL_FILES[1], CAL_FILES[2], synths[0], synths[1]]
        cg_jobs = []
        for cname, cpath, cb in compact_t4:
            for arm in STREAM_ARMS:
                cg_jobs.append((cname, cpath, cb, "stream", arm, 4))
            for arm in FRESH_ARMS:
                cg_jobs.append((cname, cpath, cb, "fresh", arm, 4))
        for cname, cpath, cb in [CAL_FILES[0], synths[2]]:
            for arm in STREAM_ARMS:
                cg_jobs.append((cname, cpath, cb, "stream", arm, 10))
            for arm in FRESH_ARMS:
                cg_jobs.append((cname, cpath, cb, "fresh", arm, 10))
        print(f"LEAKAGE_GUARD PASS cal={len(CAL_FILES)} synth={len(synths)} cg_jobs={len(cg_jobs)}", flush=True)
        cg_rows = []
        with ThreadPoolExecutor(max_workers=4) as ex:
            futs = [ex.submit(run_cg_pair, j) for j in cg_jobs]
            for i, f in enumerate(as_completed(futs), 1):
                cg_rows.append(f.result())
                if i % 20 == 0 or i == len(cg_jobs):
                    print(f"  CG {i}/{len(cg_jobs)} ({time.perf_counter() - t0:.1f}s)", flush=True)
        cg_rows.sort(key=lambda r: (r["corpus"], r["mode"], r["t"], r["arm"]))

        w4_rows = []
        for cname, cpath, cb in all_inputs:
            for t in (4, 10, 20):
                for arm in STREAM_ARMS:
                    m = median_wait4(["cg", "stream", arm, str(cpath), str(cb), str(t), "--stats"], runs=5)
                    w4_rows.append({"corpus": cname, "mode": "stream", "arm": arm, "t": t, "cb": cb, "repeat": 1, **m})
                for arm in FRESH_ARMS:
                    m = median_wait4(["cg", "fresh", arm, str(cpath), str(cb), str(t), "--stats"], runs=5)
                    w4_rows.append({"corpus": cname, "mode": "fresh", "arm": arm, "t": t, "cb": cb, "repeat": 1, **m})
            print(f"  wait4 done: {cname} ({time.perf_counter() - t0:.1f}s)", flush=True)

        repeat5_rows = []
        for cname, cpath, cb in [CAL_FILES[0], synths[2], synths[1]]:
            for t in (4, 10, 20):
                for arm in ("w5_highthread", "w6_stream_ht", "w6_candidate"):
                    m = median_wait4(["cg", "stream", arm, str(cpath), str(cb), str(t), "--stats", "--repeat", "5"], runs=5)
                    repeat5_rows.append({"corpus": cname, "mode": "stream", "arm": arm, "t": t, "cb": cb, "repeat": 5, **m})
        print(f"  repeat=5 done ({time.perf_counter() - t0:.1f}s)", flush=True)

    payload = {
        "schema": "upigz-w6-cp2-final-cal-check-v1",
        "calibration_only": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "calibration_sha256": cal_hashes,
        "cachegrind_rows": cg_rows,
        "wait4_rows": w4_rows,
        "repeat5_rows": repeat5_rows,
    }
    (EV / "cp2_final_cal_check.json").write_text(json.dumps(payload, indent=2) + "\n")
    lines = ["kind\tcorpus\tmode\tarm\tt\tcb\trepeat\tIr_20M\tDLmr_256K\tDLmw_256K\tDLmr_20M\tDLmw_20M\tBcm\twall_ms\tctxsw\tnotify_all\tspawned\tskew"]
    for r in cg_rows:
        c256, c20m, st = r["cg_ll256k"], r["cg_ll20m"], r["stats"]
        lines.append("\t".join(str(x) for x in [
            "cg", r["corpus"], r["mode"], r["arm"], r["t"], r["cb"], 1,
            c20m["Ir"], c256["DLmr"], c256["DLmw"], c20m["DLmr"], c20m["DLmw"], c20m["Bcm"],
            "", "", st.get("notify_all", ""), st.get("spawned_max", ""), st.get("skew", ""),
        ]))
    for r in w4_rows + repeat5_rows:
        st = r["stats"]
        lines.append("\t".join(str(x) for x in [
            "w4" if r["repeat"] == 1 else "w4_r5", r["corpus"], r["mode"], r["arm"], r["t"], r["cb"], r["repeat"],
            "", "", "", "", "", "", f"{r['wall_ms_med']:.3f}", f"{r['ctxsw_med']:.1f}",
            st.get("notify_all", ""), st.get("spawned_max", ""), st.get("skew", ""),
        ]))
    (EV / "cp2_final_cal_check.tsv").write_text("\n".join(lines) + "\n")

    cg_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in cg_rows}
    w4_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in w4_rows}
    print("\n=== CP2 FINAL CHECK (stream vs w5_highthread; fresh vs w3_m3a_lin_composed) ===")
    print("corpus\tmode\tt\tarm\tdIr\tdDLmr_256K\tdDLmw_256K\tdDLmw_20M\tdctxsw\tdwall\tnotify_all\tspawned")
    for (cname, mode, arm, t), r in sorted(cg_idx.items()):
        if arm not in ("w6_stream_ht", "w6_fresh_w3_swar", "w6_candidate"):
            continue
        base_arm = "w5_highthread" if mode == "stream" else "w3_m3a_lin_composed"
        b = cg_idx.get((cname, mode, base_arm, t))
        w = w4_idx.get((cname, mode, arm, t))
        bw = w4_idx.get((cname, mode, base_arm, t))
        st = r["stats"]
        print("\t".join([
            cname, mode, str(t), arm,
            pct(r["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]),
            pct(r["cg_ll256k"]["DLmr"], b["cg_ll256k"]["DLmr"]),
            pct(r["cg_ll256k"]["DLmw"], b["cg_ll256k"]["DLmw"]),
            pct(r["cg_ll20m"]["DLmw"], b["cg_ll20m"]["DLmw"]),
            pct(w["ctxsw_med"], bw["ctxsw_med"]) if (w and bw) else "",
            pct(w["wall_ms_med"], bw["wall_ms_med"]) if (w and bw) else "",
            str(st.get("notify_all", "")),
            str(st.get("spawned_max", "")),
        ]))
    print("\n=== CP2 REPEAT=5 CHECK (vs w5_highthread) ===")
    r5_idx = {(r["corpus"], r["arm"], r["t"]): r for r in repeat5_rows}
    for (cname, arm, t), r in sorted(r5_idx.items()):
        if arm == "w5_highthread":
            continue
        b = r5_idx[(cname, "w5_highthread", t)]
        print(f"{cname}\tt={t}\t{arm}\twall={r['wall_ms_med']:.2f}ms ({pct(r['wall_ms_med'], b['wall_ms_med'])})\tctxsw={r['ctxsw_med']:.1f} ({pct(r['ctxsw_med'], b['ctxsw_med'])})")
    print(f"DONE in {time.perf_counter() - t0:.1f}s")


if __name__ == "__main__":
    main()

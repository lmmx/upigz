#!/usr/bin/env python3
"""W6-CP2 Calibration-only mechanism pricing harness.

STRICT DOUBLE ZERO-LEAKAGE GUARD:
  - Loads BOTH `research/perf_interface/corpus_split.json` (v1) AND
    `research/perf_interface/corpus_split_v2.json` (v2).
  - Refuses to read ANY file whose name OR SHA-256 matches ANY validation (v1)
    or validation_v2 (v2) entry.
  - Uses ONLY the 5 calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`,
    `source-small`, `cal_wd-2`) + 3 freshly generated synthetic stress streams.

Deterministic Valgrind Cachegrind jobs run in parallel (`max_workers=4`);
native `os.wait4` timing/ctxsw and `--repeat 5` runs execute strictly sequentially.
"""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
import os
import random
import subprocess
import tempfile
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
FROZEN_V2 = PI / "evidence" / "frozen_primitive_prices_v2.json"

ALLOWED_CAL_NAMES = {
    "cg_wd-16",
    "cg_source-8",
    "cg_binary-8",
    "source-small",
    "cal_wd-2",
}
CAL_FILES = [
    ("cg_wd-16", CORP / "cg_wd-16.json.gz", 1024 * 1024),
    ("cg_source-8", CORP / "cg_source-8.tar.gz", 1024 * 1024),
    ("cg_binary-8", CORP / "cg_binary-8.tar.gz", 1024 * 1024),
    ("source-small", CORP / "source-small.tar.gz", 64 * 1024),
    ("cal_wd-2", CORP / "cal_wd-2.json.gz", 256 * 1024),
]

STREAM_ARMS = [
    "w3_m3a_lin_composed",
    "w5_highthread",
    "w6_m1",
    "w6_m2",
    "w6_m2c",
    "w6_m3a",
    "w6_m3b",
    "w6_m4",
    "w6_m4_b0",
    "w6_m4_b4k",
    "w6_m5",
    "w6_m6a",
    "w6_candidate",
]

FRESH_ARMS = [
    "w3_m3a_lin_composed",
    "w5_highthread",
    "w6_m1",
    "w6_m3a",
    "w6_m3b",
    "w6_m6b",
    "w6_m7",
    "w6_candidate",
]

T10_STREAM_ARMS = [
    "w3_m3a_lin_composed",
    "w5_highthread",
    "w6_m1",
    "w6_m2",
    "w6_m3a",
    "w6_m3b",
    "w6_m5",
    "w6_m6a",
    "w6_candidate",
]


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_leakage_guard() -> tuple[set[str], set[str]]:
    blocked_names: set[str] = set()
    blocked_hashes: set[str] = set()
    for split_file in ("corpus_split.json", "corpus_split_v2.json"):
        data = json.loads((PI / split_file).read_text())
        entries = data.get("corpora", data.get("entries", data))
        iterable = entries.items() if isinstance(entries, dict) else [(e.get("name", ""), e) for e in entries]
        for key, e in iterable:
            if not isinstance(e, dict):
                continue
            sp = str(e.get("split", "")).lower()
            if "val" in sp or "held" in sp:
                nm = e.get("name") or key
                if nm:
                    blocked_names.add(nm)
                for hk in ("gz_sha256", "sha256"):
                    if e.get(hk):
                        blocked_hashes.add(e[hk])
    return blocked_names, blocked_hashes


def verify_cal_only(name: str, path: Path, blocked_names: set[str], blocked_hashes: set[str]) -> str:
    assert name in ALLOWED_CAL_NAMES, f"LEAKAGE_GUARD: {name} not in calibration allowlist"
    assert name not in blocked_names, f"LEAKAGE_GUARD: {name} matches blocked validation name"
    h = sha256_file(path)
    assert h not in blocked_hashes, f"LEAKAGE_GUARD: {name} SHA-256 {h} matches blocked validation file"
    return h


def make_synthetic_corpora(tmpdir: Path) -> list[tuple[str, Path, int]]:
    out: list[tuple[str, Path, int]] = []
    # 1. 3 MiB incompressible stored stream (exercises W6-M4 stored-block SWAR)
    rng = random.Random(20261227)
    st_raw = rng.randbytes(3 * 1024 * 1024)
    st_p = tmpdir / "synth_stored_3m.gz"
    with st_p.open("wb") as f:
        comp = zlib.compressobj(level=0, wbits=16 + 15)
        f.write(comp.compress(st_raw) + comp.flush())
    out.append(("synth_stored_3m", st_p, 1024 * 1024))

    # 2. 2 MiB multi-member stream (16 x 128 KiB mixed levels; exercises parallel member scan & worker cap)
    mm_p = tmpdir / "synth_multimember_2m.gz"
    with mm_p.open("wb") as f:
        for i in range(16):
            if i % 3 == 0:
                chunk = rng.randbytes(128 * 1024)
                lvl = 0
            elif i % 3 == 1:
                pat = f'{{"idx":{i},"msg":"calibration_multimember_payload_0123456789abcdef"}}\n'.encode()
                chunk = (pat * (128 * 1024 // len(pat) + 1))[: 128 * 1024]
                lvl = 6
            else:
                pat = b"const_block_line_abcdefghijklmnopqrstuvwxyz_0123456789\n"
                chunk = (pat * (128 * 1024 // len(pat) + 1))[: 128 * 1024]
                lvl = 1
            comp = zlib.compressobj(level=lvl, wbits=16 + 15)
            f.write(comp.compress(chunk) + comp.flush())
    out.append(("synth_multimember_2m", mm_p, 1024 * 1024))

    # 3. ~9 MiB .gz dynamic stress (>= 8 MiB W6_LARGE_GZ_BYTES threshold, ~1,100,000 iterations)
    dyn_p = tmpdir / "synth_dyn_16m.gz"
    words = [f"field_{k}:val_{k*17%97:02d}" for k in range(256)]
    buf = bytearray()
    with dyn_p.open("wb") as f:
        comp = zlib.compressobj(level=6, wbits=16 + 15)
        for i in range(1_300_000):
            w = words[rng.randrange(256)]
            if i % 5 == 0:
                buf.extend(f'{{"id":{i},"k":"{w}","x":{rng.getrandbits(24):06x}}}\n'.encode())
            else:
                buf.extend(f"{w}={rng.getrandbits(16):04x};".encode())
            if len(buf) >= 2 * 1024 * 1024:
                f.write(comp.compress(bytes(buf)))
                buf.clear()
        if buf:
            f.write(comp.compress(bytes(buf)))
        f.write(comp.flush())
    out.append(("synth_dyn_16m", dyn_p, 1024 * 1024))
    return out


def parse_stats(stdout: str) -> dict:
    for line in stdout.splitlines():
        if line.startswith("STATS "):
            d: dict[str, object] = {}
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


def parse_cg_summary(txt: str) -> dict:
    for line in txt.splitlines():
        if line.startswith("summary:"):
            nums = [int(x.replace(",", "")) for x in line.split()[1:]]
            keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
            return {keys[i]: nums[i] for i in range(min(len(keys), len(nums)))}
    return {}


def run_cachegrind(args: list[str], ll_spec: str) -> tuple[dict, dict]:
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        cmd = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", f"--LL={ll_spec}",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
            str(BIN),
        ] + args
        try:
            p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True, timeout=60)
        except subprocess.TimeoutExpired as e:
            raise RuntimeError(f"CACHEGRIND TIMEOUT (60s): {args}\nstderr={e.stderr}") from e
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
    cg256, st = run_cachegrind(args, "262144,8,64")
    cg20m, _ = run_cachegrind(args, "20971520,20,64")
    return {
        "corpus": cname,
        "mode": mode,
        "arm": arm,
        "t": t,
        "cb": cb,
        "gz_bytes": cpath.stat().st_size,
        "cg_ll256k": cg256,
        "cg_ll20m": cg20m,
        "stats": st,
    }


def run_wait4(args: list[str]) -> dict:
    import threading
    t0 = time.perf_counter_ns()
    p = subprocess.Popen([str(BIN)] + args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    timed_out = threading.Event()
    def _kill():
        timed_out.set()
        try:
            p.kill()
        except OSError:
            pass
    timer = threading.Timer(30.0, _kill)
    timer.start()
    try:
        _, status, rusage = os.wait4(p.pid, 0)
    finally:
        timer.cancel()
    t1 = time.perf_counter_ns()
    if timed_out.is_set():
        raise RuntimeError(f"WAIT4 TIMEOUT (30s): {args}")
    out, err = p.communicate()
    if status != 0:
        raise RuntimeError(f"cmd failed ({status}): {args}\n{err}")
    st = parse_stats(out)
    return {
        "wall_ms": (t1 - t0) / 1e6,
        "user_ms": rusage.ru_utime * 1000.0,
        "sys_ms": rusage.ru_stime * 1000.0,
        "nvcsw": rusage.ru_nvcsw,
        "nivcsw": rusage.ru_nivcsw,
        "stats": st,
    }


def median_wait4(args: list[str], runs: int = 5) -> dict:
    samples = [run_wait4(args) for _ in range(runs)]
    med_wall = median(s["wall_ms"] for s in samples)
    pick = min(samples, key=lambda s: abs(s["wall_ms"] - med_wall))
    return {
        "wall_ms_med": med_wall,
        "user_ms_med": median(s["user_ms"] for s in samples),
        "sys_ms_med": median(s["sys_ms"] for s in samples),
        "nvcsw_med": median(s["nvcsw"] for s in samples),
        "nivcsw_med": median(s["nivcsw"] for s in samples),
        "ctxsw_med": median(s["nvcsw"] + s["nivcsw"] for s in samples),
        "stats": pick["stats"],
    }


def pct(new: float, old: float) -> str:
    if old == 0:
        return "n/a"
    return f"{(new - old) / old * 100.0:+.2f}%"


def print_summary(cg_rows: list[dict], w4_rows: list[dict]) -> None:
    cg_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in cg_rows}
    w4_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in w4_rows}
    print("\n=== MECHANISM DELTA SUMMARY (vs w5_highthread for stream; vs w3_m3a_lin_composed for fresh) ===")
    print("corpus\tmode\tt\tarm\tdIr_20M\tdDLmr_256K\tdDLmw_256K\tdDLmr_20M\tdDLmw_20M\tdctxsw\tdwall\tnotify_all\tskew")
    for (cname, mode, arm, t), r in sorted(cg_idx.items()):
        base_arm = "w5_highthread" if mode == "stream" else "w3_m3a_lin_composed"
        b = cg_idx.get((cname, mode, base_arm, t))
        if not b or arm == base_arm:
            continue
        w = w4_idx.get((cname, mode, arm, t))
        bw = w4_idx.get((cname, mode, base_arm, t))
        dctx = pct(w["ctxsw_med"], bw["ctxsw_med"]) if (w and bw) else ""
        dwall = pct(w["wall_ms_med"], bw["wall_ms_med"]) if (w and bw) else ""
        st = r["stats"]
        print("\t".join([
            cname, mode, str(t), arm,
            pct(r["cg_ll20m"].get("Ir", 0), b["cg_ll20m"].get("Ir", 0)),
            pct(r["cg_ll256k"].get("DLmr", 0), b["cg_ll256k"].get("DLmr", 0)),
            pct(r["cg_ll256k"].get("DLmw", 0), b["cg_ll256k"].get("DLmw", 0)),
            pct(r["cg_ll20m"].get("DLmr", 0), b["cg_ll20m"].get("DLmr", 0)),
            pct(r["cg_ll20m"].get("DLmw", 0), b["cg_ll20m"].get("DLmw", 0)),
            dctx, dwall,
            str(st.get("notify_all", "")),
            str(st.get("skew", "")),
        ]))


def main() -> None:
    t_all = time.perf_counter()
    blocked_names, blocked_hashes = build_leakage_guard()
    cal_hashes = {}
    for name, path, _ in CAL_FILES:
        cal_hashes[name] = verify_cal_only(name, path, blocked_names, blocked_hashes)

    frozen_v2 = json.loads(FROZEN_V2.read_text())
    mp = frozen_v2["measured_primitives"]

    with tempfile.TemporaryDirectory(prefix="w6_synth_") as td:
        synth_files = make_synthetic_corpora(Path(td))
        all_inputs = list(CAL_FILES) + synth_files
        synth_sizes = {n: p.stat().st_size for n, p, _ in synth_files}
        cal_sizes = {n: p.stat().st_size for n, p, _ in CAL_FILES}
        print(f"LEAKAGE_GUARD PASS cal={len(CAL_FILES)} synth={len(synth_files)} blocked_names={len(blocked_names)} blocked_hashes={len(blocked_hashes)}")
        print(f"Synth sizes (bytes): {synth_sizes}")

        # Build parallel Cachegrind job list (max_workers=4)
        compact_t4 = [
            ("cg_wd-16", CORP / "cg_wd-16.json.gz", 1024 * 1024),
            ("cg_source-8", CORP / "cg_source-8.tar.gz", 1024 * 1024),
            ("cg_binary-8", CORP / "cg_binary-8.tar.gz", 1024 * 1024),
            synth_files[0],  # synth_stored_3m
            synth_files[1],  # synth_multimember_2m
        ]
        cg_jobs: list[tuple[str, Path, int, str, str, int]] = []
        for cname, cpath, cb in compact_t4:
            for arm in STREAM_ARMS:
                cg_jobs.append((cname, cpath, cb, "stream", arm, 4))
            for arm in FRESH_ARMS:
                cg_jobs.append((cname, cpath, cb, "fresh", arm, 4))

        for cname, cpath, cb in [compact_t4[0], synth_files[2]]:  # cg_wd-16 & synth_dyn_16m
            for arm in T10_STREAM_ARMS:
                cg_jobs.append((cname, cpath, cb, "stream", arm, 10))
            for arm in FRESH_ARMS:
                cg_jobs.append((cname, cpath, cb, "fresh", arm, 10))

        # Low-thread parity check (t=1, 2)
        parity_jobs: list[tuple[str, Path, int, str, str, int]] = []
        for cname, cpath, cb in [CAL_FILES[0], CAL_FILES[3]]:
            for t in (1, 2):
                for mode in ("stream", "fresh"):
                    for arm in ("w5_candidate", "w6_candidate"):
                        parity_jobs.append((cname, cpath, cb, mode, arm, t))

        print(f"Running {len(cg_jobs)} Cachegrind (256K+20M) + {len(parity_jobs)} parity jobs across 4 workers...")
        cg_rows: list[dict] = []
        parity_rows: list[dict] = []
        with ThreadPoolExecutor(max_workers=4) as ex:
            futs_cg = [ex.submit(run_cg_pair, j) for j in cg_jobs]
            futs_par = {
                ex.submit(run_cachegrind, ["cg", j[3], j[4], str(j[1]), str(j[2]), str(j[5]), "--stats"], "20971520,20,64"): j
                for j in parity_jobs
            }
            done_cg = 0
            for fut in as_completed(futs_cg):
                cg_rows.append(fut.result())
                done_cg += 1
                if done_cg % 10 == 0 or done_cg == len(cg_jobs):
                    print(f"  CG progress: {done_cg}/{len(cg_jobs)} ({time.perf_counter() - t_all:.1f}s)", flush=True)
            for fut, j in futs_par.items():
                cg20m, st = fut.result()
                parity_rows.append({
                    "corpus": j[0], "mode": j[3], "arm": j[4], "t": j[5], "cb": j[2],
                    "cg_ll20m": cg20m, "stats": st,
                })

        # Deterministic ordering
        cg_rows.sort(key=lambda r: (r["corpus"], r["mode"], r["t"], r["arm"]))
        parity_rows.sort(key=lambda r: (r["corpus"], r["mode"], r["t"], r["arm"]))

        # Strictly sequential native os.wait4 + --stats matrix at t in {4, 10, 20}
        w4_rows = []
        for cname, cpath, cb in all_inputs:
            for t in (4, 10, 20):
                for arm in STREAM_ARMS:
                    m = median_wait4(["cg", "stream", arm, str(cpath), str(cb), str(t), "--stats"], runs=5)
                    w4_rows.append({"corpus": cname, "mode": "stream", "arm": arm, "t": t, "cb": cb, "repeat": 1, **m})
                for arm in FRESH_ARMS:
                    m = median_wait4(["cg", "fresh", arm, str(cpath), str(cb), str(t), "--stats"], runs=5)
                    w4_rows.append({"corpus": cname, "mode": "fresh", "arm": arm, "t": t, "cb": cb, "repeat": 1, **m})
            print(f"  wait4 done: {cname} ({time.perf_counter() - t_all:.1f}s)")

        # W6-M2c persistent pool vs W6-M2 scoped steady-state (--repeat 5), strictly sequential
        repeat_rows = []
        for cname, cpath, cb in [compact_t4[0], synth_files[2], synth_files[1]]:
            for t in (4, 10, 20):
                for arm in ("w5_highthread", "w6_m2", "w6_m2c", "w6_candidate"):
                    m = median_wait4(["cg", "stream", arm, str(cpath), str(cb), str(t), "--stats", "--repeat", "5"], runs=5)
                    repeat_rows.append({"corpus": cname, "mode": "stream", "arm": arm, "t": t, "cb": cb, "repeat": 5, **m})
        print(f"  repeat=5 done ({time.perf_counter() - t_all:.1f}s)")

    payload = {
        "schema": "upigz-w6-cp2-calibration-pricing-v1",
        "calibration_only": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "calibration_sha256": cal_hashes,
        "calibration_sizes": cal_sizes,
        "synth_sizes": synth_sizes,
        "frozen_v2_measured_primitives": mp,
        "cachegrind_rows": cg_rows,
        "wait4_rows": w4_rows,
        "repeat5_rows": repeat_rows,
        "lowthread_parity_rows": parity_rows,
    }
    out_json = EV / "cp2_calibration_pricing.json"
    out_json.write_text(json.dumps(payload, indent=2) + "\n")

    out_tsv = EV / "cp2_calibration_pricing.tsv"
    lines = ["kind\tcorpus\tmode\tarm\tt\tcb\trepeat\tIr_20M\tD1mr_256K\tDLmr_256K\tDLmw_256K\tDLmr_20M\tDLmw_20M\tBcm\twall_ms\tctxsw\tnotify_all\tcv_waits\tcv_wakes\taffinity_hits\tspawned\tfinder_us\tc0_us\tskew"]
    for r in cg_rows:
        c256, c20m, st = r["cg_ll256k"], r["cg_ll20m"], r["stats"]
        lines.append("\t".join(str(x) for x in [
            "cg", r["corpus"], r["mode"], r["arm"], r["t"], r["cb"], 1,
            c20m.get("Ir", ""), c256.get("D1mr", ""), c256.get("DLmr", ""), c256.get("DLmw", ""),
            c20m.get("DLmr", ""), c20m.get("DLmw", ""), c20m.get("Bcm", ""),
            "", "", st.get("notify_all", ""), st.get("cv_waits", ""), st.get("cv_wakes", ""),
            st.get("affinity_hits", ""), st.get("spawned_max", ""), st.get("finder_us", ""),
            st.get("c0_us", ""), st.get("skew", ""),
        ]))
    for r in w4_rows + repeat_rows:
        st = r["stats"]
        lines.append("\t".join(str(x) for x in [
            "w4" if r["repeat"] == 1 else "w4_r5",
            r["corpus"], r["mode"], r["arm"], r["t"], r["cb"], r["repeat"],
            "", "", "", "", "", "", "",
            f"{r['wall_ms_med']:.3f}", f"{r['ctxsw_med']:.1f}",
            st.get("notify_all", ""), st.get("cv_waits", ""), st.get("cv_wakes", ""),
            st.get("affinity_hits", ""), st.get("spawned_max", ""), st.get("finder_us", ""),
            st.get("c0_us", ""), st.get("skew", ""),
        ]))
    out_tsv.write_text("\n".join(lines) + "\n")
    print_summary(cg_rows, w4_rows)
    print(f"\nWROTE {out_json} ({len(cg_rows)} cg, {len(w4_rows)} w4, {len(repeat_rows)} r5, {len(parity_rows)} parity) in {time.perf_counter() - t_all:.1f}s")


if __name__ == "__main__":
    main()

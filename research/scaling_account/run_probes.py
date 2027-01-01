#!/usr/bin/env python3
"""Builds and runs offline diagnostic probes on a disposable copy of exact upigz 0.1.5.

Never modifies repository `src/`, `Cargo.toml`, or `Cargo.lock`.
Measures:
  1. Chunk cost & finder breakdown (`another_member` vs `find_block`, per-chunk p1/pass/replay/head)
     across chunk sizes {128 KiB, 256 KiB, 512 KiB, 1 MiB} on wd-256, silesia, source, binary
     (and wd-race if present).
  2. Live stage occupancy & wait attribution in `pipeline()` (mutex_wait, condvar_wait split by
     tok_cap / out_cap / commit_order / tail_drain, worker Start/GoOn/Replay/drain, caller
     Write/HeadReplay, Phase 0 find_chunks, and scope teardown) across 1/4/10/16/20T and
     controlled N vs N+1 `taskset` runs on the VM.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
CACHE = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "upigz" / "scaling-0.1.5"
WORK = Path(os.environ.get("TMPDIR", "/tmp")) / "upigz-scaling-probes"
EV = HERE / "evidence"


def build_chunk_probe():
    d = WORK / "chunk_probe_crate"
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True)
    for item in ("Cargo.toml", "Cargo.lock", "src"):
        src = ROOT / item
        dst = d / item
        if src.is_dir():
            shutil.copytree(src, dst)
        else:
            shutil.copy2(src, dst)

    # Copy probe module inside src/decode/ and expose a tiny wrapper in src/lib.rs.
    shutil.copy2(HERE / "chunk_probe.rs", d / "src" / "decode" / "chunk_probe.rs")
    mod_rs = (d / "src" / "decode" / "mod.rs").read_text()
    mod_rs += "\npub mod chunk_probe;\n"
    (d / "src" / "decode" / "mod.rs").write_text(mod_rs)

    lib_rs = (d / "src" / "lib.rs").read_text()
    lib_rs += "\npub fn __probe_chunks(path: &str, chunk: usize, one_member: bool, rounds: usize) { decode::chunk_probe::run_chunk_probe(path, chunk, one_member, rounds); }\n"
    (d / "src" / "lib.rs").write_text(lib_rs)

    bin_dir = d / "src" / "bin"
    bin_dir.mkdir(exist_ok=True)
    (bin_dir / "chunk_probe.rs").write_text(
        """fn main() {
    let args: Vec<_> = std::env::args().collect();
    upigz::__probe_chunks(&args[1], args[2].parse().unwrap(), args[3] == "1", args[4].parse().unwrap());
}
"""
    )
    env = os.environ.copy()
    env["RUSTFLAGS"] = "-C target-cpu=x86-64-v3"
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--bin", "chunk_probe", "--target-dir", str(WORK / "target-probe")],
        cwd=d,
        env=env,
        check=True,
    )
    return WORK / "target-probe" / "release" / "chunk_probe"


def summarize_chunk_probe(lines, name, chunk_bytes):
    objs = [json.loads(l) for l in lines if l.strip()]
    meta = next(o for o in objs if o["type"] == "meta")
    chunks = [o for o in objs if o["type"] == "chunk"]
    n = len(chunks)

    def stats(key, scale=1.0):
        vals = sorted(c[key] * scale for c in chunks)
        mean = statistics.mean(vals)
        sd = statistics.stdev(vals) if len(vals) > 1 else 0.0
        return {
            "sum": round(sum(vals), 4),
            "mean": round(mean, 4),
            "median": round(statistics.median(vals), 4),
            "cv": round(sd / mean, 4) if mean else 0.0,
            "p90": round(vals[min(n - 1, int(0.90 * n))], 4),
            "p99": round(vals[min(n - 1, int(0.99 * n))], 4),
            "max": round(vals[-1], 4),
            "max_over_mean": round(vals[-1] / mean, 3) if mean else 0.0,
        }

    p1 = stats("p1_ns", 1e-6)
    ps = stats("pass_ns", 1e-6)
    rp = stats("rp_ns", 1e-6)
    hd = stats("hd_ns", 1e-6)
    outs = stats("out", 1.0 / 1024.0)
    blks = stats("blocks", 1.0)
    tot_ms = [((c["p1_ns"] + c["pass_ns"] + c["rp_ns"]) * 1e-6) for c in chunks]
    tot_sorted = sorted(tot_ms)
    tot_mean = statistics.mean(tot_sorted)
    tot_sd = statistics.stdev(tot_sorted) if n > 1 else 0.0
    return {
        "corpus": name,
        "chunk_bytes": chunk_bytes,
        "comp_bytes": meta["comp_bytes"],
        "decoded_bytes": meta["decoded_bytes"],
        "found_chunks": meta["found_chunks"],
        "kept_chunks": meta["kept_chunks"],
        "fp_recoveries": meta["fp_recoveries"],
        "finder_no_om_ms": round(meta["finder_no_om_ns"] * 1e-6, 4),
        "finder_with_om_ms": round(meta["finder_with_om_ns"] * 1e-6, 4),
        "another_member_overhead_ms": round(meta["om_overhead_ns"] * 1e-6, 4),
        "p1_ms": p1,
        "pass_ms": ps,
        "replay_ms": rp,
        "head_ms": hd,
        "total_chunk_ms": {
            "sum": round(sum(tot_sorted), 4),
            "mean": round(tot_mean, 4),
            "median": round(statistics.median(tot_sorted), 4),
            "cv": round(tot_sd / tot_mean, 4) if tot_mean else 0.0,
            "p90": round(tot_sorted[min(n - 1, int(0.90 * n))], 4),
            "p99": round(tot_sorted[min(n - 1, int(0.99 * n))], 4),
            "max": round(tot_sorted[-1], 4),
            "max_over_mean": round(tot_sorted[-1] / tot_mean, 3) if tot_mean else 0.0,
        },
        "out_kib": outs,
        "blocks": blks,
    }


def run_chunks():
    bin_path = build_chunk_probe()
    results = []
    # Check wd-256, silesia, source.tar.gz, binary.tar.gz at 128K, 256K, 512K, 1M
    targets = [
        ("wd-256", CACHE / "wd-256.gz", [128 << 10, 256 << 10, 512 << 10, 1024 << 10], 3),
        ("silesia", CACHE / "silesia.gz", [128 << 10, 256 << 10, 512 << 10, 1024 << 10], 3),
        ("binary", CACHE / "binary.tar.gz", [256 << 10, 1024 << 10], 3),
        ("source", CACHE / "source.tar.gz", [256 << 10], 3),
    ]
    wd_race = CACHE / "wd-race.gz"
    if wd_race.exists():
        targets.append(("wd-race", wd_race, [256 << 10, 1024 << 10], 1))
    for name, path, sizes, rounds in targets:
        if not path.exists():
            print(f"SKIP {name} (missing {path})")
            continue
        for sz in sizes:
            print(f"Probing {name} chunk={sz // 1024}K ...", flush=True)
            out = subprocess.check_output(
                [str(bin_path), str(path), str(sz), "1", str(rounds)],
                text=True,
            )
            s = summarize_chunk_probe(out.splitlines(), name, sz)
            results.append(s)
            print(
                f"  kept={s['kept_chunks']:4d} fp={s['fp_recoveries']:2d} | "
                f"finder={s['finder_no_om_ms']:5.2f}ms (+om={s['another_member_overhead_ms']:5.2f}ms) | "
                f"p1={s['p1_ms']['sum']:6.1f}ms pass={s['pass_ms']['sum']:5.2f}ms rp={s['replay_ms']['sum']:6.1f}ms | "
                f"cv={s['total_chunk_ms']['cv']:.3f} max/mean={s['total_chunk_ms']['max_over_mean']:.2f}x",
                flush=True,
            )
    EV.mkdir(parents=True, exist_ok=True)
    out_file = EV / "chunk_distributions_0_1_5.json"
    out_file.write_text(json.dumps({"schema": "upigz-chunk-distributions/v1", "results": results}, indent=2) + "\n")
    print(f"Wrote {out_file}")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("cmd", choices=["chunks"])
    args = p.parse_args()
    if args.cmd == "chunks":
        run_chunks()

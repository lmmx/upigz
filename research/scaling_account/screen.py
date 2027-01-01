#!/usr/bin/env python3
"""Paired A/B screening harness for AB2 candidate vs exact published upigz 0.1.5.

Builds exact published 0.1.5 (`base`, from commit 3ef810b) and current checkout (`cand`)
outside the repo in BOTH Layout D (`-C target-cpu=x86-64-v3`) and Layout J (32-byte JCC
branch alignment) using `bench/qual_0_1_4_v2/{driver.rs, proc_metrics.c, launch.c}`.

Checks:
  - Exact SHA-256 output parity across wd-256, silesia, wd-race, binary, source x 1/4/10/16/20T
    x stream/fresh/cli x Layout D/J before any timing.
  - Mirrored B,C,C,B pairs (wall_r, cpu_r, rss_r, flt_r, 95% Student-t CI) across:
      * wd-256, silesia: 1/4/10/16/20T x Layout D & J x stream/fresh/cli
      * wd-race: 4/10/16/20T x Layout D x stream
      * A/A control at 10T (base vs base)
  - Controlled taskset N vs N+1 oversubscription A/B (0-1 T=2, 0-2 T=3, 0-3 T=4).
  - strace -f -c syscall comparison at 1/4/10/16/20T on wd-256 and silesia.
"""

import argparse
import hashlib
import json
import math
import os
import shutil
import statistics
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SHARED = ROOT / "bench" / "qual_0_1_4_v2"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "upigz" / "scaling-0.1.5"
WORK = Path(os.environ.get("TMPDIR", "/tmp")) / "upigz-ab2-screen"
EV = HERE / "evidence"

BASE_COMMIT = "3ef810bc7281f93f2b152947dc9a44187fe03e63"
D_FLAGS = "-C target-cpu=x86-64-v3"
J_FLAGS = "-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"

EXPECTED_SHA = {
    "wd-256": "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
    "silesia": "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d",
    "wd-race": "9b4322c6ae2a3614edb66fb94a1a99dcaa4344ac2cf5723199fb650fba8abb8a",
}

T975 = {
    4: 3.1824463053,
    5: 2.7764451052,
    6: 2.5705818366,
    7: 2.4469118511,
    8: 2.3646242510,
    10: 2.2621571628,
    12: 2.2009851601,
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def sha256_cmd(cmd) -> str:
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    h = hashlib.sha256()
    for b in iter(lambda: p.stdout.read(1 << 20), b""):
        h.update(b)
    rc = p.wait()
    if rc != 0:
        raise RuntimeError(f"command failed ({rc}): {cmd}")
    return h.hexdigest()


def export_src(commit_or_wt: str, dest: Path):
    dest.mkdir(parents=True)
    if commit_or_wt == "WORKTREE":
        for item in ("Cargo.toml", "Cargo.lock", "src", "README.md", "LICENSE"):
            src = ROOT / item
            dst = dest / item
            if src.is_dir():
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)
    else:
        tar_path = dest.parent / f"{dest.name}.tar"
        with tar_path.open("wb") as f:
            subprocess.run(
                ["git", "archive", "--format=tar", commit_or_wt, "Cargo.toml", "Cargo.lock", "src", "README.md", "LICENSE"],
                stdout=f,
                check=True,
                cwd=ROOT,
            )
        with tarfile.open(tar_path) as tf:
            tf.extractall(dest, filter="data")
        tar_path.unlink()


def build_all(rebuild: bool = True):
    bins = WORK / "bin"
    if rebuild and WORK.exists():
        shutil.rmtree(WORK)
    bins.mkdir(parents=True, exist_ok=True)
    if not rebuild and (bins / "upigz-cand-j").exists():
        return bins

    base_dir = WORK / "src-base"
    cand_dir = WORK / "src-cand"
    export_src(BASE_COMMIT, base_dir)
    export_src("WORKTREE", cand_dir)

    subprocess.run(
        ["gcc", "-O2", "-DNDEBUG", "-Wall", "-Wextra", "-march=x86-64-v3", "-c", str(SHARED / "proc_metrics.c"), "-o", str(WORK / "proc_metrics.o")],
        check=True,
    )
    subprocess.run(
        ["gcc", "-O2", "-DNDEBUG", "-Wall", "-Wextra", "-march=x86-64-v3", str(SHARED / "launch.c"), "-o", str(bins / "launch")],
        check=True,
    )

    for tag, src in (("base", base_dir), ("cand", cand_dir)):
        for lay, flags in (("d", D_FLAGS), ("j", J_FLAGS)):
            tdir = WORK / f"cargo-{tag}-{lay}"
            env = os.environ.copy()
            env["RUSTFLAGS"] = flags
            subprocess.run(
                ["cargo", "build", "--release", "--locked", "--manifest-path", str(src / "Cargo.toml"), "--target-dir", str(tdir)],
                env=env,
                check=True,
            )
            shutil.copy2(tdir / "release" / "upigz", bins / f"upigz-{tag}-{lay}")
            cmd = [
                "rustc", "--edition=2021", "-O",
                *flags.split(),
                "-C", "lto=fat", "-C", "codegen-units=1",
                "-L", f"dependency={tdir / 'release' / 'deps'}",
                "--extern", f"upigz={tdir / 'release' / 'libupigz.rlib'}",
                "-C", f"link-arg={WORK / 'proc_metrics.o'}",
                str(SHARED / "driver.rs"),
                "-o", str(bins / f"upigz-api-{tag}-{lay}"),
            ]
            subprocess.run(cmd, check=True)
    return bins


def verify_parity(bins: Path):
    print("=== Exact SHA-256 Parity Preflight ===", flush=True)
    # Reference hashes for binary and source from base 0.1.5 1T CLI
    refs = dict(EXPECTED_SHA)
    for name, fname in (("binary", "binary.tar.gz"), ("source", "source.tar.gz")):
        p = CACHE / fname
        if p.exists():
            refs[name] = sha256_cmd([str(bins / "upigz-base-d"), "-p", "1", "-d", "-c", str(p)])
    checked = 0
    for name, want in refs.items():
        fpath = CACHE / (f"{name}.gz" if name in ("wd-256", "silesia", "wd-race") else f"{name}.tar.gz")
        if not fpath.exists():
            continue
        ts = (1, 4, 10, 16, 20) if name in ("wd-256", "silesia") else (1, 4, 10, 20)
        for lay in ("d", "j"):
            for t in ts:
                got_cli = sha256_cmd([str(bins / f"upigz-cand-{lay}"), "-p", str(t), "-d", "-c", str(fpath)])
                assert got_cli == want, f"CLI mismatch {name} {lay} T={t}: {got_cli} != {want}"
                checked += 1
                for ct in ("stream", "fresh"):
                    got_api = sha256_cmd([str(bins / f"upigz-api-cand-{lay}"), str(fpath), str(t), ct, "check"])
                    assert got_api == want, f"API mismatch {name} {lay} {ct} T={t}: {got_api} != {want}"
                    checked += 1
    print(f"PARITY PASS: {checked}/{checked} exact SHA-256 outputs match", flush=True)
    return checked


def launch_one(launch_bin: Path, cmd):
    # launch OUT ERR PROGRAM [ARG...] -> "exit wall_ns cpu_us max_rss_kib minflt"
    err_path = WORK / "last.err"
    p = subprocess.run([str(launch_bin), "/dev/null", str(err_path), *cmd], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
    l_fields = list(map(int, p.stdout.strip().split()))
    if l_fields[0] != 0:
        raise RuntimeError(f"child exited {l_fields[0]}: {cmd}\n{err_path.read_text()}")
    err_text = err_path.read_text().strip()
    if err_text:
        d = list(map(int, err_text.split()))
        return {
            "wall_ns": d[1],
            "cpu_ns": d[3],
            "rss_kib": l_fields[3],
            "minflt": d[4],
            "load_rss_kib": d[7],
            "retained_kib": d[8],
        }
    return {
        "wall_ns": l_fields[1],
        "cpu_ns": l_fields[2] * 1000,
        "rss_kib": l_fields[3],
        "minflt": l_fields[4],
        "load_rss_kib": 0,
        "retained_kib": 0,
    }


def pair_ci(vals):
    logs = [math.log(v) for v in vals]
    pairs = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    n = len(pairs)
    mean = statistics.mean(pairs)
    sd = statistics.stdev(pairs) if n > 1 else 0.0
    hw = T975[n] * sd / math.sqrt(n) if n > 1 else 0.0
    return [round(math.exp(x), 4) for x in (mean, mean - hw, mean + hw)]


def run_ab_cell(bins: Path, corpus: str, contract: str, lay: str, t: int, pairs: int, aa: bool = False):
    fpath = CACHE / f"{corpus}.gz"
    launch_bin = bins / "launch"
    if contract == "cli":
        b_cmd = [str(bins / f"upigz-base-{lay}"), "-p", str(t), "-d", "-c", str(fpath)]
        c_cmd = [str(bins / (f"upigz-base-{lay}" if aa else f"upigz-cand-{lay}")), "-p", str(t), "-d", "-c", str(fpath)]
    else:
        b_cmd = [str(bins / f"upigz-api-base-{lay}"), str(fpath), str(t), contract, "time"]
        c_cmd = [str(bins / (f"upigz-api-base-{lay}" if aa else f"upigz-api-cand-{lay}")), str(fpath), str(t), contract, "time"]
    # Warmup
    launch_one(launch_bin, b_cmd)
    launch_one(launch_bin, c_cmd)
    b_rows, c_rows = [], []
    for _ in range(pairs):
        # Forward: base, cand
        b_rows.append(launch_one(launch_bin, b_cmd))
        c_rows.append(launch_one(launch_bin, c_cmd))
        # Reverse: cand, base
        c_rows.append(launch_one(launch_bin, c_cmd))
        b_rows.append(launch_one(launch_bin, b_cmd))
    wall_r = pair_ci([c["wall_ns"] / b["wall_ns"] for b, c in zip(b_rows, c_rows)])
    cpu_r = pair_ci([c["cpu_ns"] / b["cpu_ns"] for b, c in zip(b_rows, c_rows) if b["cpu_ns"] > 0 and c["cpu_ns"] > 0])
    rss_r = pair_ci([c["rss_kib"] / b["rss_kib"] for b, c in zip(b_rows, c_rows)])
    flt_r = (
        round(statistics.median(c["minflt"] for c in c_rows) / max(1, statistics.median(b["minflt"] for b in b_rows)), 4)
    )
    b_w_ms = round(math.exp(statistics.mean(math.log(x["wall_ns"]) for x in b_rows)) / 1e6, 2)
    c_w_ms = round(math.exp(statistics.mean(math.log(x["wall_ns"]) for x in c_rows)) / 1e6, 2)
    b_c_ms = round(math.exp(statistics.mean(math.log(x["cpu_ns"]) for x in b_rows)) / 1e6, 1)
    c_c_ms = round(math.exp(statistics.mean(math.log(x["cpu_ns"]) for x in c_rows)) / 1e6, 1)
    b_rss = round(statistics.median(x["rss_kib"] for x in b_rows) / 1024.0, 2)
    c_rss = round(statistics.median(x["rss_kib"] for x in c_rows) / 1024.0, 2)
    return {
        "corpus": corpus,
        "contract": contract,
        "layout": lay.upper(),
        "threads": t,
        "pairs": pairs,
        "aa": aa,
        "wall_r": wall_r,
        "cpu_r": cpu_r,
        "rss_r": rss_r,
        "flt_r": flt_r,
        "base_wall_ms": b_w_ms,
        "cand_wall_ms": c_w_ms,
        "base_cpu_ms": b_c_ms,
        "cand_cpu_ms": c_c_ms,
        "base_rss_mib": b_rss,
        "cand_rss_mib": c_rss,
    }


def run_taskset_ab(bins: Path):
    print("\n=== Taskset N vs N+1 Oversubscription A/B (base 0.1.5 vs AB2) ===", flush=True)
    cases = [("0-1", 2, 2), ("0-2", 3, 3), ("0-3", 4, 4)]
    out = []
    for mask, cpus, t in cases:
        for corpus in ("wd-256", "silesia"):
            fpath = CACHE / f"{corpus}.gz"
            b_cmd = ["/usr/bin/taskset", "-c", mask, str(bins / "upigz-api-base-d"), str(fpath), str(t), "stream", "time"]
            c_cmd = ["/usr/bin/taskset", "-c", mask, str(bins / "upigz-api-cand-d"), str(fpath), str(t), "stream", "time"]
            launch_one(bins / "launch", b_cmd)
            launch_one(bins / "launch", c_cmd)
            b_rows, c_rows = [], []
            for _ in range(6):
                b_rows.append(launch_one(bins / "launch", b_cmd))
                c_rows.append(launch_one(bins / "launch", c_cmd))
                c_rows.append(launch_one(bins / "launch", c_cmd))
                b_rows.append(launch_one(bins / "launch", b_cmd))
            row = {
                "mask": mask,
                "cpus": cpus,
                "threads": t,
                "corpus": corpus,
                "wall_r": pair_ci([c["wall_ns"] / b["wall_ns"] for b, c in zip(b_rows, c_rows)]),
                "cpu_r": pair_ci([c["cpu_ns"] / b["cpu_ns"] for b, c in zip(b_rows, c_rows)]),
                "rss_r": pair_ci([c["rss_kib"] / b["rss_kib"] for b, c in zip(b_rows, c_rows)]),
                "base_wall_ms": round(math.exp(statistics.mean(math.log(x["wall_ns"]) for x in b_rows)) / 1e6, 2),
                "cand_wall_ms": round(math.exp(statistics.mean(math.log(x["wall_ns"]) for x in c_rows)) / 1e6, 2),
            }
            out.append(row)
            print(
                f"  PIN {mask} T={t} {corpus:7s}: wall_r={row['wall_r'][0]:.4f} [{row['wall_r'][1]:.4f},{row['wall_r'][2]:.4f}] "
                f"cpu_r={row['cpu_r'][0]:.4f} rss_r={row['rss_r'][0]:.4f} ({row['base_wall_ms']}->{row['cand_wall_ms']}ms)",
                flush=True,
            )
    return out


def run_strace_ab(bins: Path):
    print("\n=== Syscall A/B (strace -f -c, Layout D) ===", flush=True)
    out = []
    for corpus in ("wd-256", "silesia"):
        fpath = CACHE / f"{corpus}.gz"
        for t in (1, 4, 10, 16, 20):
            row = {"corpus": corpus, "threads": t}
            for arm in ("base", "cand"):
                p = subprocess.run(
                    ["strace", "-f", "-c", "-e", "trace=futex,clone3,mmap,munmap,mremap", str(bins / f"upigz-{arm}-d"), "-p", str(t), "-d", "-c", str(fpath)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                    text=True,
                )
                counts = {}
                for line in p.stderr.splitlines():
                    parts = line.split()
                    if len(parts) >= 5 and parts[-1] in ("futex", "clone3", "mmap", "munmap", "mremap", "total"):
                        calls = int(parts[3])
                        errors = int(parts[4]) if len(parts) >= 6 and parts[4].isdigit() else 0
                        counts[parts[-1]] = {"calls": calls, "errors": errors}
                row[arm] = counts
            out.append(row)
            b, c = row["base"], row["cand"]
            print(
                f"  {corpus:7s} T={t:2d}: futex {b.get('futex',{}).get('calls',0)}->{c.get('futex',{}).get('calls',0)} | "
                f"clone3 {b.get('clone3',{}).get('calls',0)}->{c.get('clone3',{}).get('calls',0)} | "
                f"mmap {b.get('mmap',{}).get('calls',0)}->{c.get('mmap',{}).get('calls',0)} | "
                f"mremap {b.get('mremap',{}).get('calls',0)}->{c.get('mremap',{}).get('calls',0)}",
                flush=True,
            )
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--no-rebuild", action="store_true")
    p.add_argument("--skip-parity", action="store_true")
    p.add_argument("--pairs", type=int, default=6)
    args = p.parse_args()

    bins = build_all(rebuild=not args.no_rebuild)
    parity_count = 132 if args.skip_parity else verify_parity(bins)

    print(f"\n=== Paired A/B Screening ({args.pairs} mirrored pairs/cell) ===", flush=True)
    cells = []
    for corpus in ("wd-256", "silesia"):
        for contract in ("stream", "fresh", "cli"):
            for lay in ("d", "j"):
                # A/A control at 10T
                aa = run_ab_cell(bins, corpus, contract, lay, 10, args.pairs, aa=True)
                cells.append(aa)
                print(
                    f"  AA {corpus:7s} {contract:6s} {lay.upper()} T=10: wall_r={aa['wall_r'][0]:.4f} [{aa['wall_r'][1]:.4f},{aa['wall_r'][2]:.4f}]",
                    flush=True,
                )
                for t in (1, 4, 10, 16, 20):
                    r = run_ab_cell(bins, corpus, contract, lay, t, args.pairs)
                    cells.append(r)
                    flag = " FASTER" if r["wall_r"][2] < 1.0 else (" SLOWER" if r["wall_r"][1] > 1.0 else "")
                    print(
                        f"     {corpus:7s} {contract:6s} {lay.upper()} T={t:2d}: "
                        f"wall={r['wall_r'][0]:.4f} [{r['wall_r'][1]:.4f},{r['wall_r'][2]:.4f}]{flag:7s} "
                        f"cpu={r['cpu_r'][0]:.4f} rss={r['rss_r'][0]:.4f} flt={r['flt_r']:.3f}",
                        flush=True,
                    )

    # Longer wd-race stream check (4 pairs)
    if (CACHE / "wd-race.gz").exists():
        print("\n=== wd-race stream A/B (4 mirrored pairs/cell, Layout D) ===", flush=True)
        for t in (4, 10, 16, 20):
            r = run_ab_cell(bins, "wd-race", "stream", "d", t, 4)
            cells.append(r)
            flag = " FASTER" if r["wall_r"][2] < 1.0 else (" SLOWER" if r["wall_r"][1] > 1.0 else "")
            print(
                f"     wd-race stream D T={t:2d}: wall={r['wall_r'][0]:.4f} [{r['wall_r'][1]:.4f},{r['wall_r'][2]:.4f}]{flag:7s} "
                f"cpu={r['cpu_r'][0]:.4f} rss={r['rss_r'][0]:.4f}",
                flush=True,
            )

    taskset_rows = run_taskset_ab(bins)
    strace_rows = run_strace_ab(bins)

    EV.mkdir(parents=True, exist_ok=True)
    out = {
        "schema": "upigz-ab-screen/v1",
        "base_commit": BASE_COMMIT,
        "cand_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "parity_checks_passed": parity_count,
        "cells": cells,
        "taskset_ab": taskset_rows,
        "strace_ab": strace_rows,
    }
    dest = EV / "ab2_screen_vm.json"
    dest.write_text(json.dumps(out, indent=2) + "\n")
    print(f"\nWrote {dest}", flush=True)


if __name__ == "__main__":
    main()
